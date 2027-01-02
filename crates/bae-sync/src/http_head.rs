//! Bounded HTTP/1 request headers common to the local MCP listener and the
//! collaboration server. The callers own their body limits, transport,
//! origin rules and authentication. Never log the input or a parse error
//! containing it.
use std::io::{self, BufRead, Read};

pub struct Head<'a> {
    pub method: &'a str,
    pub target: &'a str,
    /// Keep duplicates so the team endpoint can reject ambiguous framing.
    pub headers: Vec<(String, String)>,
}

/// Stop at the first blank line. Limit reads even if no newline ever arrives.
pub fn read(reader: &mut dyn BufRead, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut input = reader.take(limit as u64);
    let mut bytes = Vec::new();
    loop {
        let start = bytes.len();
        match input.read_until(b'\n', &mut bytes)? {
            0 if start == 0 => return Ok(None),
            0 => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "incomplete HTTP headers",
                ));
            }
            _ if matches!(&bytes[start..], b"\n" | b"\r\n") => return Ok(Some(bytes)),
            _ => {}
        }
    }
}

pub fn parse(input: &[u8]) -> Option<Head<'_>> {
    let mut lines = std::str::from_utf8(input).ok()?.lines();
    let mut first = lines.next()?.split_ascii_whitespace();
    let method = first.next()?;
    let target = first.next()?;
    if !matches!(first.next()?, "HTTP/1.1" | "HTTP/1.0") || first.next().is_some() {
        return None;
    }
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            return Some(Head {
                method,
                target,
                headers,
            });
        }
        let (key, value) = line.split_once(':')?;
        if key.is_empty() || !key.bytes().all(|c| c.is_ascii_graphic()) {
            return None;
        }
        headers.push((key.to_ascii_lowercase(), value.trim().to_owned()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_header_reader_keeps_the_body_and_duplicate_fields_separate() {
        let header = b"POST /v1/team HTTP/1.1\r\nContent-Length: 2\r\ncontent-length: 3\r\n\r\n";
        let bytes = [&header[..], b"{}"].concat();
        let mut input = bytes.as_slice();
        let data = read(&mut input, header.len()).unwrap().unwrap();
        let request = parse(&data).unwrap();
        assert_eq!(request.headers.len(), 2);
        assert!(
            request
                .headers
                .iter()
                .all(|(name, _)| name == "content-length")
        );
        assert_eq!(input, b"{}");
        assert!(read(&mut bytes.as_slice(), header.len() - 1).is_err());
        assert!(read(&mut b"GET / HTTP/1.1\r\n".as_slice(), 100).is_err());
        assert!(parse(b"GET / SPDY/3\r\n\r\n").is_none());
        assert!(parse(b"GET / HTTP/1.1\r\nnot a header\r\n\r\n").is_none());
    }
}
