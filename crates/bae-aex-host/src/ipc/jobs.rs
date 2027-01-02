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

impl Runner {
    fn scene_job(
        &mut self,
        path: &'static str,
        data: Value,
        memory: Option<Shm>,
    ) -> Result<Value, RunnerError> {
        let request = Request::Stay {
            plugin: self.plugin.clone().ok_or_else(invalid)?,
            effect: None,
            owner: 0,
            job: Some(path.into()),
        };
        let frame = memory.is_some();
        let mut input = Some((data, memory));
        let result = Arc::new(Mutex::new(None));
        let output = result.clone();
        self.set_service("scene", move |call, returned| {
            if call.path != path {
                return Err(UNAVAILABLE);
            }
            if call.op == if frame { Op::Frame } else { Op::Read } {
                return input.take().ok_or(UNAVAILABLE);
            }
            if input.is_some()
                || !matches!(
                    (frame, call.op),
                    (false, Op::Command) | (true, Op::Submit(_))
                )
            {
                return Err(UNAVAILABLE);
            }
            let mut slot = output.lock().map_err(|_| UNAVAILABLE)?;
            if slot.is_some() || frame != returned.is_some() {
                return Err(UNAVAILABLE);
            }
            *slot = Some((call.data, returned));
            Ok((Value::Null, None))
        });
        let reply = if self.for_user && path == "scene/dialog" {
            self.loads(&request)
        } else {
            self.exchange_frame(&request)
        };
        // Revoke the input and any unsubmitted frame, even after a crash.
        self.set_service("scene", |_, _| Err(UNAVAILABLE));
        if !matches!(reply?, Reply::Done) {
            return Err(invalid());
        }
        let (data, returned) = result
            .lock()
            .map_err(|_| invalid())?
            .take()
            .ok_or_else(invalid)?;
        if frame {
            self.shm = returned;
        }
        Ok(data)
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
            None,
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
        let value = self.scene_job("scene/dialog", Value::Bool(about), None)?;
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
        let memory = self.shm.take();
        self.scene_job("scene/frame", data, memory)?;
        Ok(())
    }

    /// Resolve a transform using this composition's actual renderer.
    pub fn artisan_transform(&mut self, query: Transform) -> Result<[[f64; 4]; 4], RunnerError> {
        let value = self.scene_job("scene/transform", encode(&query.pack())?, None)?;
        let bytes: Bytes = serde_json::from_value(value).map_err(|_| invalid())?;
        Transform::read_matrix(&bytes)
            .filter(|m| m.iter().flatten().all(|n| n.is_finite()))
            .ok_or_else(invalid)
    }
}
