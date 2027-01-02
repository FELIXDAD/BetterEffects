//! Host operations shared by suites. Routes are registered for a single
//! runner. Paths are object keys, never files, scripts or command lines.

use crate::general::{Answer, General};
use bae_ipc::shm::Shm;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// Transport refusal. A registered handler supplies the operation's own error.
pub const UNAVAILABLE: i32 = 515;

/// The same operations serve every suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// Read data already available to this runner.
    Read,
    /// Execute an allowed existing application command.
    Command,
    /// Subscribe to a change announced via the existing Now notifications.
    Subscribe,
    /// Borrow host-owned storage for an image.
    Frame,
    /// Borrow host-owned storage for samples.
    Sound,
    /// Hand back the last buffer to its original endpoint, exactly once.
    Submit(u64),
}

/// One request. The handler validates its schema and object permissions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    /// Operation selected by the calling suite.
    pub op: Op,
    /// Relative object key, beginning with the registered domain.
    pub path: String,
    /// Operation-specific parameters, validated by the handler.
    pub data: Value,
}

/// Only an image or sample request can return a mapping.
pub type Response = Result<(Value, Option<Shm>), i32>;
type Handle = Box<dyn FnMut(Call, Option<Shm>) -> Response + Send>;

const LIMIT: Duration = Duration::from_secs(3);

/// One lazy, serial worker per registered domain. The calling thread is the
/// runner's IPC worker. Do not accumulate commands behind a stuck handler,
/// or let a late response (in particular a mapping) answer a different call.
fn bounded(domain: &'static str, handle: Handle) -> Handle {
    let (request, work) = channel();
    let (send, results) = channel();
    let mut start = Some((handle, work, send));
    let mut busy = false;
    Box::new(move |call, memory| {
        if busy {
            drop(results.try_recv().map_err(|_| UNAVAILABLE)?);
            busy = false;
        }
        let begin = Instant::now();
        if let Some((mut handle, work, send)) = start.take() {
            std::thread::Builder::new()
                .name("bae-aex-service".into())
                .spawn(move || {
                    for (call, memory) in work {
                        if send.send(handle(call, memory)).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|_| UNAVAILABLE)?;
        }
        request.send((call, memory)).map_err(|_| UNAVAILABLE)?;
        match results.recv_timeout(LIMIT.saturating_sub(begin.elapsed())) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Disconnected) => Err(UNAVAILABLE),
            Err(RecvTimeoutError::Timeout) => {
                busy = true;
                tracing::warn!("plug-in service {domain} did not respond within 3s");
                Err(UNAVAILABLE)
            }
        }
    })
}

#[derive(Default)]
pub(crate) struct Services {
    routes: Vec<(&'static str, Handle)>,
    serial: u64,
    outstanding: Option<(String, Shm)>,
}

impl Services {
    pub(crate) fn set(&mut self, domain: &'static str, handle: Handle) {
        self.routes.retain(|(key, _)| *key != domain);
        if self
            .outstanding
            .as_ref()
            .is_some_and(|(path, _)| path.split_once('/').is_some_and(|(key, _)| key == domain))
        {
            self.outstanding = None;
        }
        self.routes.push((domain, bounded(domain, handle)));
    }

    pub(crate) fn for_runner(&mut self, pid: u32, call: Call) -> Answer {
        if call.path.starts_with("app/") {
            // The input-render guard belongs to this IPC thread. Checking it
            // on a service thread would cause a control to repaint forever.
            if crate::windows::suppresses_refresh(&call) {
                return Answer(0, Value::Null, None);
            }
            if !self.routes.iter().any(|(key, _)| *key == "app") {
                self.set(
                    "app",
                    Box::new(move |call, _| crate::windows::apply(pid, call)),
                );
            }
        }
        if call.path.starts_with("registry/")
            && !self.routes.iter().any(|(key, _)| *key == "registry")
        {
            self.set(
                "registry",
                Box::new(|call, _| {
                    let data = General::installed().ok_or(UNAVAILABLE)?.answer(&call)?;
                    Ok((data, None))
                }),
            );
        }
        self.answer(call)
    }

    pub(crate) fn answer(&mut self, call: Call) -> Answer {
        self.try_call(call).unwrap_or_else(|code| {
            Answer(
                if code == 0 { UNAVAILABLE } else { code },
                Value::Null,
                None,
            )
        })
    }

    fn try_call(&mut self, call: Call) -> Result<Answer, i32> {
        let path = &call.path;
        if path.len() > 1024
            || path.contains(['\\', ':', '\0'])
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
        {
            return Err(UNAVAILABLE);
        }
        let (domain, _) = path.split_once('/').ok_or(UNAVAILABLE)?;
        let (_, serve) = self
            .routes
            .iter_mut()
            .find(|(key, _)| *key == domain)
            .ok_or(UNAVAILABLE)?;
        let memory = match call.op {
            Op::Submit(token) => {
                if token != self.serial || self.outstanding.as_ref().is_none_or(|(p, _)| p != path)
                {
                    return Err(UNAVAILABLE);
                }
                self.outstanding.take().map(|(_, storage)| storage)
            }
            _ => None,
        };
        let loan = matches!(call.op, Op::Frame | Op::Sound).then(|| path.clone());
        let (data, returned) = serve(call, memory)?;
        let spec = match (loan, returned) {
            (None, None) => None,
            (Some(path), Some(memory)) if !memory.map.is_empty() => {
                self.serial = self.serial.checked_add(1).ok_or(UNAVAILABLE)?;
                let spec = memory.spec();
                self.outstanding = Some((path, memory));
                Some((self.serial, spec))
            }
            _ => return Err(UNAVAILABLE),
        };
        Ok(Answer(0, data, spec))
    }

    /// Revoke a failed operation without unmapping storage still referenced by the GPU.
    pub(crate) fn reclaim(&mut self, path: &str) -> Option<Shm> {
        self.outstanding.take_if(|(p, _)| p == path).map(|(_, m)| m)
    }

    /// Only a route that reserves the final byte for cancellation may use it.
    pub(crate) fn signal_frame(&mut self) -> bool {
        let Some((path, memory)) = &mut self.outstanding else {
            return false;
        };
        if !matches!(path.as_str(), "input/pictures" | "scene/frame") {
            return false;
        }
        memory.signal();
        true
    }

    #[cfg(unix)]
    pub(crate) fn memory(&self) -> Option<&Shm> {
        self.outstanding.as_ref().map(|(_, shm)| shm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(op: Op, path: &str) -> Call {
        Call {
            op,
            path: path.into(),
            data: Value::Null,
        }
    }
    #[test]
    fn cancellation_cannot_change_the_last_sample_of_an_unrelated_loan() {
        let mut host = Services::default();
        for (path, cancellable) in [
            ("scene/frame", true),
            ("input/pictures", true),
            ("item/sound", false),
            ("input/channels", false),
            ("scene/other", false),
        ] {
            let mut memory = Shm::create(32).unwrap();
            memory.map[31] = 123;
            host.outstanding = Some((path.into(), memory));
            assert_eq!(host.signal_frame(), cancellable);
            assert!(host.reclaim("other/frame").is_none());
            let memory = host.reclaim(path).unwrap();
            assert_eq!(memory.map[31], if cancellable { 1 } else { 123 });
            assert!(!host.signal_frame());
        }
    }

    #[test]
    fn service_timeout_refuses_work_until_the_late_result_is_discarded() {
        let (resume, wait) = channel();
        let mut host = Services::default();
        host.set(
            "slow",
            Box::new(move |c, _| {
                if c.path == "slow/first" {
                    wait.recv().unwrap();
                    return Ok((Value::Bool(false), None));
                }
                Ok((Value::Bool(true), None))
            }),
        );
        host.set("other", Box::new(|_, _| Err(20)));
        let refused = Answer(515, Value::Null, None);
        let start = Instant::now();
        assert_eq!(host.answer(call(Op::Read, "slow/first")), refused);
        assert!(start.elapsed() >= LIMIT);
        assert_eq!(host.answer(call(Op::Command, "slow/second")), refused);
        assert!(start.elapsed() < LIMIT + Duration::from_secs(2));
        assert_eq!(
            host.answer(call(Op::Read, "other/object")),
            Answer(20, Value::Null, None)
        );
        resume.send(()).unwrap();
        let until = Instant::now() + LIMIT;
        loop {
            let answer = host.answer(call(Op::Read, "slow/third"));
            if answer != refused {
                assert_eq!(answer, Answer(0, Value::Bool(true), None));
                break;
            }
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
    }

    #[test]
    fn service_rejects_bad_routes_and_preserves_real_failures() {
        let mut host = Services::default();
        host.set(
            "test",
            Box::new(|c, _| match c.op {
                Op::Command => Err(20),
                _ => Ok((Value::Bool(true), None)),
            }),
        );
        for path in [
            "test",
            "test/../x",
            "test/",
            "/test/a",
            "test/C:\\x",
            "other/x",
            "test//x",
            "test/./a",
        ] {
            assert_eq!(
                host.try_call(call(Op::Read, path)),
                Err(UNAVAILABLE),
                "{path}"
            );
        }
        assert_eq!(
            host.answer(call(Op::Command, "test/1")),
            Answer(20, Value::Null, None)
        );
        assert_eq!(host.try_call(call(Op::Frame, "test/1")), Err(UNAVAILABLE));
        assert_eq!(
            host.answer(call(Op::Subscribe, "test/1")),
            Answer(0, Value::Bool(true), None)
        );
    }

    #[test]
    fn service_submits_only_the_latest_loan_once_to_the_original_target() {
        let mut host = Services::default();
        host.set(
            "test",
            Box::new(|c, m| match c.op {
                Op::Frame | Op::Sound => {
                    let mut m = Shm::create(32).unwrap();
                    m.map[0] = 42;
                    Ok((Value::Null, Some(m)))
                }
                Op::Submit(_) => Ok((Value::from(m.unwrap().map[0]), None)),
                _ => Err(UNAVAILABLE),
            }),
        );
        let path = "test/4";
        for op in [Op::Frame, Op::Sound] {
            let other = host.serial;
            let Answer(0, _, Some((n, _))) = host.answer(call(op, path)) else {
                panic!()
            };
            assert_ne!(other, n);
        }
        let submit = Op::Submit(host.serial);
        assert_eq!(host.try_call(call(Op::Submit(1), path)), Err(UNAVAILABLE));
        assert_eq!(host.try_call(call(submit, "test/5")), Err(UNAVAILABLE));
        assert_eq!(
            host.answer(call(submit, path)),
            Answer(0, Value::from(42), None)
        );
        assert_eq!(host.try_call(call(submit, path)), Err(UNAVAILABLE));
    }
}
