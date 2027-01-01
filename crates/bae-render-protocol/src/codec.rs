//! Version checks, JSON payload encoders and bounded length-prefixed frames.

use std::io::{Read, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{FrameError, ProtocolError, ValidationError};
use crate::event::RenderEvent;
use crate::ids::ProtocolVersion;
use crate::request::{BatchRequest, CancelCommand};

/// Maximum control frame size. Pixels and prepared project snapshots never
/// travel in these frames, so a small bound keeps allocations predictable.
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// Writes one frame: `u32` little-endian payload length, then payload bytes.
/// Oversized or empty payloads are rejected before anything is written.
pub fn write_frame<W: Write>(writer: &mut W, payload: &[u8]) -> Result<(), FrameError> {
    write_frame_with_limit(writer, payload, MAX_FRAME_BYTES)
}

/// [`write_frame`] with a caller-selected bound.
pub fn write_frame_with_limit<W: Write>(
    writer: &mut W,
    payload: &[u8],
    limit: usize,
) -> Result<(), FrameError> {
    if payload.is_empty() {
        return Err(FrameError::EmptyFrame);
    }
    if payload.len() > limit {
        return Err(FrameError::FrameTooLarge {
            length: payload.len(),
            limit,
        });
    }
    let length = u32::try_from(payload.len()).map_err(|_| FrameError::FrameTooLarge {
        length: payload.len(),
        limit,
    })?;
    writer
        .write_all(&length.to_le_bytes())
        .map_err(FrameError::Io)?;
    writer.write_all(payload).map_err(FrameError::Io)?;
    writer.flush().map_err(FrameError::Io)
}

/// Reads one frame. Clean EOF before a header returns `Ok(None)`; a partial
/// header/payload returns [`FrameError::Truncated`]. A declared length above
/// the bound is rejected before allocating its payload.
pub fn read_frame<R: Read>(reader: &mut R) -> Result<Option<Vec<u8>>, FrameError> {
    read_frame_with_limit(reader, MAX_FRAME_BYTES)
}

/// [`read_frame`] with a caller-selected bound.
pub fn read_frame_with_limit<R: Read>(
    reader: &mut R,
    limit: usize,
) -> Result<Option<Vec<u8>>, FrameError> {
    let mut header = [0_u8; 4];
    let mut read = 0;
    while read < header.len() {
        match reader.read(&mut header[read..]) {
            Ok(0) if read == 0 => return Ok(None),
            Ok(0) => {
                return Err(FrameError::Truncated {
                    expected: header.len(),
                    actual: read,
                });
            }
            Ok(count) => read += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(FrameError::Io(error)),
        }
    }
    let length = u32::from_le_bytes(header) as usize;
    if length == 0 {
        return Err(FrameError::EmptyFrame);
    }
    if length > limit {
        return Err(FrameError::FrameTooLarge { length, limit });
    }
    let mut payload = vec![0_u8; length];
    let mut read = 0;
    while read < length {
        match reader.read(&mut payload[read..]) {
            Ok(0) => {
                return Err(FrameError::Truncated {
                    expected: length,
                    actual: read,
                });
            }
            Ok(count) => read += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(FrameError::Io(error)),
        }
    }
    Ok(Some(payload))
}

fn ensure_version(payload: &[u8]) -> Result<(), ProtocolError> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::Frame(FrameError::FrameTooLarge {
            length: payload.len(),
            limit: MAX_FRAME_BYTES,
        }));
    }
    let value: serde_json::Value = serde_json::from_slice(payload).map_err(ProtocolError::Json)?;
    let version = value
        .get("protocol")
        .ok_or(ProtocolError::MissingVersion)?
        .as_u64()
        .and_then(|value| u16::try_from(value).ok())
        .ok_or(ProtocolError::InvalidVersionField)?;
    let found = ProtocolVersion(version);
    if !found.is_supported() {
        return Err(ProtocolError::Validation(
            ValidationError::UnsupportedVersion {
                found: found.get(),
                supported: ProtocolVersion::CURRENT.get(),
            },
        ));
    }
    Ok(())
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, ProtocolError> {
    let payload = serde_json::to_vec(value).map_err(ProtocolError::Json)?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::Frame(FrameError::FrameTooLarge {
            length: payload.len(),
            limit: MAX_FRAME_BYTES,
        }));
    }
    Ok(payload)
}

fn decode<T: DeserializeOwned + Validate>(payload: &[u8]) -> Result<T, ProtocolError> {
    ensure_version(payload)?;
    let value: T = serde_json::from_slice(payload).map_err(ProtocolError::Json)?;
    value.validate().map_err(ProtocolError::Validation)?;
    Ok(value)
}

trait Validate {
    fn validate(&self) -> Result<(), ValidationError>;
}

impl Validate for BatchRequest {
    fn validate(&self) -> Result<(), ValidationError> {
        BatchRequest::validate(self)
    }
}

impl Validate for CancelCommand {
    fn validate(&self) -> Result<(), ValidationError> {
        CancelCommand::validate(self)
    }
}

impl Validate for RenderEvent {
    fn validate(&self) -> Result<(), ValidationError> {
        RenderEvent::validate(self)
    }
}

/// Encodes a validated request as one JSON payload (without the length header).
pub fn encode_request(request: &BatchRequest) -> Result<Vec<u8>, ProtocolError> {
    request.validate().map_err(ProtocolError::Validation)?;
    encode(request)
}

/// Decodes and validates a request payload. The version is checked before the
/// full typed decode.
pub fn decode_request(payload: &[u8]) -> Result<BatchRequest, ProtocolError> {
    decode(payload)
}

/// Encodes a validated cancellation command as a JSON payload.
pub fn encode_cancel(command: &CancelCommand) -> Result<Vec<u8>, ProtocolError> {
    command.validate().map_err(ProtocolError::Validation)?;
    encode(command)
}

/// Decodes and validates a cancellation payload.
pub fn decode_cancel(payload: &[u8]) -> Result<CancelCommand, ProtocolError> {
    decode(payload)
}

/// Encodes a validated render event as a JSON payload.
pub fn encode_event(event: &RenderEvent) -> Result<Vec<u8>, ProtocolError> {
    event.validate().map_err(ProtocolError::Validation)?;
    encode(event)
}

/// Decodes and validates a render-event payload.
pub fn decode_event(payload: &[u8]) -> Result<RenderEvent, ProtocolError> {
    decode(payload)
}

/// Writes one length-prefixed request frame.
pub fn write_request<W: Write>(
    writer: &mut W,
    request: &BatchRequest,
) -> Result<(), ProtocolError> {
    write_frame(writer, &encode_request(request)?).map_err(ProtocolError::Frame)
}

/// Reads one request frame; clean EOF is `Ok(None)`.
pub fn read_request<R: Read>(reader: &mut R) -> Result<Option<BatchRequest>, ProtocolError> {
    match read_frame(reader).map_err(ProtocolError::Frame)? {
        Some(payload) => Ok(Some(decode_request(&payload)?)),
        None => Ok(None),
    }
}

/// Writes one length-prefixed cancellation frame.
pub fn write_cancel<W: Write>(
    writer: &mut W,
    command: &CancelCommand,
) -> Result<(), ProtocolError> {
    write_frame(writer, &encode_cancel(command)?).map_err(ProtocolError::Frame)
}

/// Reads one cancellation frame; clean EOF is `Ok(None)`.
pub fn read_cancel<R: Read>(reader: &mut R) -> Result<Option<CancelCommand>, ProtocolError> {
    match read_frame(reader).map_err(ProtocolError::Frame)? {
        Some(payload) => Ok(Some(decode_cancel(&payload)?)),
        None => Ok(None),
    }
}

/// Writes one length-prefixed event frame.
pub fn write_event<W: Write>(writer: &mut W, event: &RenderEvent) -> Result<(), ProtocolError> {
    write_frame(writer, &encode_event(event)?).map_err(ProtocolError::Frame)
}

/// Reads one event frame; clean EOF is `Ok(None)`.
pub fn read_event<R: Read>(reader: &mut R) -> Result<Option<RenderEvent>, ProtocolError> {
    match read_frame(reader).map_err(ProtocolError::Frame)? {
        Some(payload) => Ok(Some(decode_event(&payload)?)),
        None => Ok(None),
    }
}
