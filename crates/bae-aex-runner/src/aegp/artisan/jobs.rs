//! Apply a single operation to the renderer owned by this process.
use super::{Session, ae};
use crate::general::service;
use bae_aex_host::canvas::{Draw, Transform};
use bae_aex_host::ipc::Reply;
use bae_aex_host::service::Op;
use bae_model::Bytes;
use serde_json::Value;
use std::path::Path;

enum Error {
    Cancelled,
    Failed(String),
}
impl From<String> for Error {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}
fn invalid() -> Error {
    Error::Failed("invalid renderer request".into())
}

fn failure(code: i32) -> Error {
    if code == ae::PF_Interrupt_CANCEL as i32 {
        Error::Cancelled
    } else {
        Error::Failed(format!("renderer failed ({code})"))
    }
}

fn read<T: serde::de::DeserializeOwned>(data: &Value) -> Result<T, Error> {
    bae_model::read_json(data.as_str().ok_or_else(invalid)?.as_bytes()).map_err(|_| invalid())
}

/// Run on the runner's main thread. A failed operation retires the instance.
pub fn run(session: &mut Option<Box<Session>>, plugin: &Path, job: &str) -> Reply {
    match execute(session, plugin, job) {
        Ok(()) => Reply::Done,
        Err(reason) => {
            *session = None;
            match reason {
                Error::Cancelled => Reply::Cancelled,
                Error::Failed(message) => Reply::Failed(message),
            }
        }
    }
}

fn execute(session: &mut Option<Box<Session>>, plugin: &Path, job: &str) -> Result<(), Error> {
    let op = match job {
        "scene/open" if session.is_none() => Op::Read,
        "scene/dialog" | "scene/transform" if session.is_some() => Op::Read,
        "scene/frame" if session.is_some() => Op::Frame,
        _ => return Err(invalid()),
    };
    let (data, lease) = service(op, job, Value::Null).map_err(failure)?;
    let result = if job == "scene/open" {
        let (expected, flat): (Bytes, Bytes) = read(&data)?;
        *session = Some(Box::new(Session::open(plugin, &expected, flat.into_vec())?));
        Value::Null
    } else {
        let s = session.as_mut().ok_or_else(invalid)?;
        match job {
            "scene/frame" => {
                let mut memory = lease.ok_or_else(invalid)?;
                let draw = Draw::unpack(read(&data)?).ok_or_else(invalid)?;
                s.draw(draw, &mut memory).map_err(failure)?;
                memory.submit(Value::Null).map_err(failure)?;
                return Ok(());
            }
            "scene/dialog" => {
                let options = s.dialog(data.as_bool().ok_or_else(invalid)?)?;
                serde_json::to_value(options.map(Bytes::from)).map_err(|_| invalid())?
            }
            "scene/transform" => {
                let query = Transform::unpack(read(&data)?).ok_or_else(invalid)?;
                let matrix = s.transform(query).map_err(failure)?;
                serde_json::to_value(Transform::matrix_bytes(matrix)).map_err(|_| invalid())?
            }
            _ => return Err(invalid()),
        }
    };
    service(Op::Command, job, result).map_err(failure)?;
    Ok(())
}
