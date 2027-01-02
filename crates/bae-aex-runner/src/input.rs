//! The analysis worker pulls one job at a time. Only fresh pictures need
//! conversion. Feature handles and callback tables stay in this process.
use crate::{aegp::tracker, general, interrupt};
use bae_aex_host::input::TrackFrame;
use bae_aex_host::ipc::Reply;
use bae_aex_host::service::Op;
use serde_json::Value;
use std::path::PathBuf;

/// The host starts this mode on a separate background connection.
pub fn run() -> u8 {
    general::turn().works(true);
    while let Ok((job, _)) = general::service(Op::Read, "input/next", Value::Null) {
        let Ok((name, data)) = serde_json::from_value::<(String, Value)>(job) else {
            break;
        };
        let reply = match execute(&name, data) {
            Ok(()) => Reply::Done,
            Err(error) if error.is_empty() => Reply::Cancelled,
            Err(error) => Reply::Failed(error),
        };
        if !general::turn().say(&reply) || name == "close" {
            break;
        }
    }
    let _ = tracker::close();
    0
}

fn execute(name: &str, data: Value) -> Result<(), String> {
    let value = match name {
        "keys" => crate::host::key_column(data).ok_or("unsupported key column")?,
        "open" => {
            let (plugin, key, options): (PathBuf, String, _) =
                serde_json::from_value(data).map_err(|_| "invalid tracker request")?;
            tracker::open(&plugin, &key, options)?;
            Value::Null
        }
        "options" => serde_json::to_value(tracker::options()?).map_err(|e| e.to_string())?,
        "close" => {
            tracker::close()?;
            Value::Null
        }
        "track" => return analyze(data),
        _ => return Err("unsupported input request".into()),
    };
    general::service(Op::Command, "input/result", value)
        .map(drop)
        .map_err(|_| "input result refused".into())
}

fn analyze(data: Value) -> Result<(), String> {
    let (frame, fresh): (TrackFrame, Vec<(usize, u32)>) =
        serde_json::from_value(data).map_err(|_| "invalid point layout")?;
    let (_, Some(mut lease)) = general::service(Op::Frame, "input/pictures", Value::Null)
        .map_err(|_| "no input pictures")?
    else {
        return Err("missing input memory".into());
    };
    let (signal, pixels) = lease.split_last_mut().ok_or("empty pictures")?;
    if !fresh.is_empty() {
        let ranges = frame.layout().ok_or("invalid picture dimensions")?;
        for (i, field) in fresh {
            let range = ranges.get(i).ok_or("invalid tracker picture")?;
            let picture = pixels
                .get_mut(range.clone())
                .ok_or("incomplete tracker picture")?;
            convert(picture, frame.pictures[i][0] as usize * 4, field);
        }
    }
    let points = interrupt::during(Some(signal), || {
        let result = tracker::track(frame, pixels);
        if interrupt::abort() != 0 {
            Err(String::new())
        } else {
            result
        }
    })?;
    lease
        .submit(serde_json::to_value(points).map_err(|e| e.to_string())?)
        .map(drop)
        .map_err(|_| "tracker result refused".into())
}

// Reconstruct missing lines from the two nearest rows of the requested
// field before premultiplying. Every source row is left intact in this pass.
fn convert(pixels: &mut [u8], row: usize, field: u32) {
    let height = pixels.len() / row;
    if height > 1 && matches!(field, 1 | 2) {
        for y in (field as usize % 2..height).step_by(2) {
            let before = if y == 0 { 1 } else { y - 1 };
            let after = if y + 1 == height { y - 1 } else { y + 1 };
            for x in 0..row {
                let a = pixels[before * row + x] as u16;
                let b = pixels[after * row + x] as u16;
                pixels[y * row + x] = (a + b).div_ceil(2) as u8;
            }
        }
    }
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *pixel;
        let premul = |v: u8| ((u16::from(v) * u16::from(a) + 127) / 255) as u8;
        *pixel = [a, premul(r), premul(g), premul(b)];
    }
}

#[test]
fn external_tracker_fields_use_matching_rows_at_both_edges() {
    let raw = [0, 0, 0, 255, 50, 0, 0, 255, 80, 0, 0, 255, 90, 0, 0, 255];
    for (field, expected) in [
        (1, [0, 40, 80, 80]),
        (2, [50, 50, 70, 90]),
        (0, [0, 50, 80, 90]),
    ] {
        let mut dst = raw;
        convert(&mut dst, 4, field);
        assert_eq!([dst[1], dst[5], dst[9], dst[13]], expected);
    }
    let mut dst = [255, 128, 64, 128, 9, 10, 11, 0, 1, 2, 3, 255];
    convert(&mut dst, 12, 2);
    assert_eq!(dst, [128, 128, 64, 32, 0, 0, 0, 0, 255, 1, 2, 3]);
}
