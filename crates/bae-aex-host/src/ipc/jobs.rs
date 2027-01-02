//! An operation on a dedicated general plug-in process. Only this operation's
//! input and one reply are available while its request is in flight.
use super::{Path, Reply, Request, Runner, RunnerError, Shm};
use crate::canvas::{Draw, Transform};
use crate::service::{Op, UNAVAILABLE};
use bae_model::Bytes;
use serde_json::Value;
use std::sync::{Arc, Mutex};

fn invalid() -> RunnerError {
    RunnerError::Failed("invalid renderer response".into())
}

fn encode(data: &impl serde::Serialize) -> Result<Value, RunnerError> {
    serde_json::to_string(data)
        .map(Value::String)
        .map_err(|_| invalid())
}

pub(super) type Session = Arc<Mutex<Option<Operation>>>;

pub(super) struct Operation {
    path: &'static str,
    frame: bool,
    input: Option<Value>,
    output: Option<Value>,
    memory: Option<Shm>,
}

impl Operation {
    fn serve(
        &mut self,
        call: crate::service::Call,
        returned: Option<Shm>,
    ) -> crate::service::Response {
        if call.path != self.path {
            return Err(UNAVAILABLE);
        }
        let read = if self.frame { Op::Frame } else { Op::Read };
        if call.op == read {
            return Ok((self.input.take().ok_or(UNAVAILABLE)?, self.memory.take()));
        }
        if self.input.is_some()
            || self.output.is_some()
            || self.frame != returned.is_some()
            || !matches!(
                (self.frame, call.op),
                (false, Op::Command) | (true, Op::Submit(_))
            )
        {
            return Err(UNAVAILABLE);
        }
        self.output = Some(call.data);
        self.memory = returned;
        Ok((Value::Null, None))
    }
}

impl Runner {
    fn scene_job(
        &mut self,
        path: &'static str,
        data: Value,
        frame: bool,
    ) -> Result<Value, RunnerError> {
        let request = Request::Stay {
            plugin: self.plugin.clone().ok_or_else(invalid)?,
            effect: None,
            owner: 0,
            job: Some(path.into()),
        };
        // A service owns one serial worker. Keep it across draws, but
        // publish only the current transaction, with no locks held over IPC.
        if self.scene.is_none() {
            let session = Session::default();
            self.scene = Some(session.clone());
            self.set_service("scene", move |call, returned| {
                session
                    .lock()
                    .map_err(|_| UNAVAILABLE)?
                    .as_mut()
                    .ok_or(UNAVAILABLE)?
                    .serve(call, returned)
            });
        }
        let session = self.scene.as_ref().unwrap().clone();
        *session.lock().map_err(|_| invalid())? = Some(Operation {
            path,
            frame,
            input: Some(data),
            output: None,
            memory: if frame { self.shm.take() } else { None },
        });
        let reply = if self.for_user && path == "scene/dialog" {
            self.loads(&request)
        } else if frame {
            self.send(&request).and_then(|_| self.receive_frame(true))
        } else {
            self.exchange_frame(&request)
        };
        // A direct GPU buffer can still refer to the mapping after a crash.
        // Restore ownership on every exit. Only a submitted frame is readable.
        let slot = session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(invalid)?;
        if frame {
            self.shm = slot.memory.or_else(|| self.services.reclaim(path));
        }
        if !matches!(reply?, Reply::Done) {
            return Err(invalid());
        }
        slot.output.ok_or_else(invalid)
    }

    /// Start exactly the renderer selected from this plug-in's registration.
    pub fn open_artisan(
        &mut self,
        plugin: &Path,
        renderer: &crate::stay::Artisan,
        flat: Bytes,
    ) -> Result<(), RunnerError> {
        if self.plugin.as_deref() != Some(plugin) {
            return Err(invalid());
        }
        self.scene_job(
            "scene/open",
            encode(&(Bytes::from(renderer.identity()), flat))?,
            false,
        )?;
        Ok(())
    }

    /// Only a process launched by a user action can show a native dialog.
    pub fn artisan_dialog(&mut self, about: bool) -> Result<Option<Vec<u8>>, RunnerError> {
        if !self.for_user {
            return Err(RunnerError::Failed(
                "plug-in dialog requires a user action".into(),
            ));
        }
        let value = self.scene_job("scene/dialog", Value::Bool(about), false)?;
        serde_json::from_value::<Option<Bytes>>(value)
            .map(|v| v.map(Bytes::into_vec))
            .map_err(|_| invalid())
    }

    /// Draw into the mapping whose inputs the caller prepared.
    pub fn draw_artisan(&mut self, draw: Draw, memory: u64) -> Result<(), RunnerError> {
        let layout = draw.layout().ok_or_else(invalid)?;
        let shm = self
            .shm
            .as_mut()
            .filter(|s| memory == self.shm_id && s.map.len() >= layout.len)
            .ok_or_else(|| RunnerError::Failed("stale renderer mapping".into()))?;
        shm.map[layout.output].fill(0);
        *shm.map.last_mut().ok_or_else(invalid)? = 0;
        let data = encode(&draw.pack())?;
        self.scene_job("scene/frame", data, true)?;
        Ok(())
    }

    /// Resolve a transform using this composition's actual renderer.
    pub fn artisan_transform(&mut self, query: Transform) -> Result<[[f64; 4]; 4], RunnerError> {
        let value = self.scene_job("scene/transform", encode(&query.pack())?, false)?;
        let bytes: Bytes = serde_json::from_value(value).map_err(|_| invalid())?;
        Transform::read_matrix(&bytes)
            .filter(|m| m.iter().flatten().all(|n| n.is_finite()))
            .ok_or_else(invalid)
    }
}
