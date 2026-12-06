//! Framing for the JSON-RPC protocols the editor speaks.
//!
//! Three clients sit on this module: the agent endpoint over ACP, the language
//! server over LSP, and the debug adapter over DAP. They do not agree on the
//! wire format:
//!
//! - the agent endpoint speaks newline-delimited JSON, and falls back to
//!   LSP-style `Content-Length` framing when that is what it was sent;
//! - the language server and the debug adapter only use `Content-Length`.
//!
//! What they do agree on is the shape of a frame: a header that says how long
//! the payload is, and then the payload. A `Content-Length` is in **bytes**,
//! not characters: a message with Chinese text in it is longer than its
//! character count.
//!
//! A reader is either fixed to one framing, or it detects the framing the
//! peer used from its first frame. Detection is for the agent endpoint, whose
//! answer depends on what the client sent.

/// The framing used to encode frames on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framing {
    /// One JSON object per line.
    Ndjson,
    /// A `Content-Length` header followed by the payload.
    ContentLength,
}

/// A frame decoder.
///
/// [`FrameReader::new`] detects the framing from the first frame;
/// [`FrameReader::content_length`] only reads `Content-Length` frames, which
/// is what the language server and the debug adapter send.
#[derive(Debug, Default)]
pub struct FrameReader {
    buffer: Vec<u8>,
    framing: Option<Framing>,
}

impl FrameReader {
    /// A reader that detects whether the peer writes one JSON object per line
    /// or a `Content-Length` frame.
    pub fn new() -> Self {
        Self::default()
    }

    /// A reader that only accepts `Content-Length` frames.
    pub fn content_length() -> Self {
        Self {
            buffer: Vec::new(),
            framing: Some(Framing::ContentLength),
        }
    }

    /// The framing detected so far, if any frame has been decoded.
    pub fn framing(&self) -> Option<Framing> {
        self.framing
    }

    /// Feeds bytes into the reader and returns every complete frame.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(chunk);
        let mut frames = Vec::new();

        loop {
            if self.framing.is_none() {
                match self.detect() {
                    Some(framing) => self.framing = Some(framing),
                    // Not enough bytes to tell yet.
                    None => break,
                }
            }
            match self.read_frame() {
                Some(Some(frame)) => frames.push(frame),
                // A malformed header block was dropped; keep reading.
                Some(None) => continue,
                None => break,
            }
        }

        frames
    }

    /// Decides which framing the peer is using.
    ///
    /// A message that starts with `{` is one JSON object on a line. A message
    /// that starts with a header — `Name: value` — is a `Content-Length`
    /// frame. The name is not required to be `Content-Length` itself: a peer
    /// may put another header in front of it, and a reader that only knew the
    /// one name would read that other header as a line of JSON and lose the
    /// stream.
    fn detect(&self) -> Option<Framing> {
        // A header block is longer than the name of one header; sixty-four
        // bytes hold the first header line of any peer this client meets.
        let preview_len = self.buffer.len().min(64);
        let preview = String::from_utf8_lossy(&self.buffer[..preview_len]).to_string();
        let trimmed = preview.trim_start();

        if trimmed.starts_with('{') {
            return Some(Framing::Ndjson);
        }

        let first_line = trimmed.split('\n').next().unwrap_or("");
        let name = first_line
            .split(':')
            .next()
            .unwrap_or("")
            .trim_end_matches('\r');
        let is_header_name = !name.is_empty()
            && name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-');
        // A header name is a run of letters, digits and dashes. A line of
        // JSON never looks like one, and `{` was ruled out above. The line
        // has to be complete — a colon, or the end of it in sight — before
        // the framing is decided on it.
        if is_header_name && (first_line.contains(':') || preview.contains('\n')) {
            return Some(Framing::ContentLength);
        }

        // Neither a header nor JSON yet: wait for more bytes, unless a
        // newline shows the peer is sending something unparseable.
        if !self.buffer.contains(&b'\n') {
            return None;
        }
        Some(Framing::Ndjson)
    }

    /// Reads one frame. `Some(None)` means a malformed frame was dropped.
    fn read_frame(&mut self) -> Option<Option<String>> {
        match self.framing {
            Some(Framing::ContentLength) => self.read_content_length_frame(),
            _ => self.read_line_frame(),
        }
    }

    fn read_line_frame(&mut self) -> Option<Option<String>> {
        let newline = self.buffer.iter().position(|byte| *byte == b'\n')?;
        let line: Vec<u8> = self.buffer.drain(..=newline).collect();
        let text = String::from_utf8_lossy(&line[..line.len() - 1])
            .trim()
            .to_owned();
        if text.is_empty() {
            return Some(None);
        }
        Some(Some(text))
    }

    fn read_content_length_frame(&mut self) -> Option<Option<String>> {
        let header_end = find_header_end(&self.buffer)?;
        let (header_len, body_start) = header_end;

        let header = String::from_utf8_lossy(&self.buffer[..header_len]).to_string();
        let length = parse_content_length(&header);

        let Some(length) = length else {
            // A malformed header block cannot be framed; drop it so the
            // connection does not stay stuck.
            self.buffer.drain(..body_start);
            return Some(None);
        };

        if self.buffer.len() < body_start + length {
            return None;
        }
        let payload: Vec<u8> = self
            .buffer
            .drain(..body_start + length)
            .skip(body_start)
            .collect();
        let text = String::from_utf8_lossy(&payload).trim().to_owned();
        if text.is_empty() {
            return Some(None);
        }
        Some(Some(text))
    }
}

/// Encodes a message in the given framing.
pub fn serialize(message: &str, framing: Framing) -> Vec<u8> {
    match framing {
        Framing::Ndjson => format!("{message}\n").into_bytes(),
        Framing::ContentLength => {
            format!("Content-Length: {}\r\n\r\n{}", message.len(), message).into_bytes()
        }
    }
}

/// Finds the end of a `Content-Length` header block.
///
/// Returns the header length (excluding the separator) and the offset where
/// the payload starts. The protocol writes the separator as `\r\n\r\n`, but a
/// peer that writes its headers with a bare line feed is read as well.
fn find_header_end(buffer: &[u8]) -> Option<(usize, usize)> {
    let windows = find_bytes(buffer, b"\r\n\r\n").map(|at| (at, at + 4));
    let unix = find_bytes(buffer, b"\n\n").map(|at| (at, at + 2));
    match (windows, unix) {
        (Some(windows), Some(unix)) => Some(if windows.0 <= unix.0 { windows } else { unix }),
        (Some(found), None) | (None, Some(found)) => Some(found),
        (None, None) => None,
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Reads the `Content-Length` value out of a header block.
///
/// A line that is not a header — the trailing line, or anything else a peer
/// put in the block — is skipped, not taken as the end of the block: the
/// length is somewhere in there.
fn parse_content_length(header: &str) -> Option<usize> {
    for line in header.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            return value.trim().parse::<usize>().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_newline_delimited_frames() {
        let mut reader = FrameReader::new();
        let frames = reader.push(b"{\"a\":1}\n{\"b\":2}\n");
        assert_eq!(
            frames,
            vec!["{\"a\":1}".to_string(), "{\"b\":2}".to_string()]
        );
        assert_eq!(reader.framing(), Some(Framing::Ndjson));
    }

    #[test]
    fn waits_for_a_complete_line() {
        let mut reader = FrameReader::new();
        assert!(reader.push(b"{\"a\":").is_empty());
        let frames = reader.push(b"1}\n");
        assert_eq!(frames, vec!["{\"a\":1}".to_string()]);
    }

    #[test]
    fn reads_content_length_frames() {
        let mut reader = FrameReader::new();
        let payload = "{\"a\":1}";
        let mut chunk = format!("Content-Length: {}\r\n\r\n", payload.len()).into_bytes();
        chunk.extend_from_slice(payload.as_bytes());

        let frames = reader.push(&chunk);
        assert_eq!(frames, vec![payload.to_string()]);
        assert_eq!(reader.framing(), Some(Framing::ContentLength));
    }

    #[test]
    fn a_fixed_reader_reads_content_length_frames() {
        let mut reader = FrameReader::content_length();
        let payload = "{\"a\":1}";
        let mut chunk = format!("Content-Length: {}\r\n\r\n", payload.len()).into_bytes();
        chunk.extend_from_slice(payload.as_bytes());

        assert_eq!(reader.push(&chunk), vec![payload.to_string()]);
        assert_eq!(reader.framing(), Some(Framing::ContentLength));
    }

    #[test]
    fn counts_content_length_in_bytes_not_characters() {
        let mut reader = FrameReader::new();
        let payload = "{\"text\":\"中文\"}";
        let byte_len = payload.len();
        let mut chunk = format!("Content-Length: {byte_len}\r\n\r\n").into_bytes();
        chunk.extend_from_slice(payload.as_bytes());

        assert_eq!(reader.push(&chunk), vec![payload.to_string()]);
    }

    #[test]
    fn waits_for_the_full_content_length_payload() {
        let mut reader = FrameReader::new();
        let payload = "{\"a\":1}";
        let mut chunk = format!("Content-Length: {}\r\n\r\n", payload.len()).into_bytes();
        chunk.extend_from_slice(&payload.as_bytes()[..3]);

        assert!(reader.push(&chunk).is_empty());
        let frames = reader.push(&payload.as_bytes()[3..]);
        assert_eq!(frames, vec![payload.to_string()]);
    }

    #[test]
    fn reads_a_block_that_puts_another_header_first() {
        // A peer may send any header before the length. Reading that header
        // as a line of JSON would lose the rest of the stream.
        let mut reader = FrameReader::new();
        let payload = "{\"a\":1}";
        let mut chunk = b"Content-Type: application/json\r\n".to_vec();
        chunk.extend_from_slice(format!("Content-Length: {}\r\n\r\n", payload.len()).as_bytes());
        chunk.extend_from_slice(payload.as_bytes());

        assert_eq!(reader.push(&chunk), vec![payload.to_string()]);
        assert_eq!(reader.framing(), Some(Framing::ContentLength));
    }

    #[test]
    fn reads_a_block_whose_headers_end_with_line_feeds() {
        let mut reader = FrameReader::new();
        let payload = "{\"a\":1}";
        let chunk = format!("Content-Length: {}\n\n{}", payload.len(), payload);

        assert_eq!(reader.push(chunk.as_bytes()), vec![payload.to_string()]);
    }

    #[test]
    fn a_header_line_without_a_colon_does_not_hide_the_length() {
        let mut reader = FrameReader::new();
        let payload = "{\"a\":1}";
        let mut chunk = b"X-Note\r\n".to_vec();
        chunk.extend_from_slice(format!("Content-Length: {}\r\n\r\n", payload.len()).as_bytes());
        chunk.extend_from_slice(payload.as_bytes());

        assert_eq!(reader.push(&chunk), vec![payload.to_string()]);
    }

    #[test]
    fn serializes_in_both_framings() {
        assert_eq!(
            serialize("{\"a\":1}", Framing::Ndjson),
            b"{\"a\":1}\n".to_vec()
        );
        assert_eq!(
            serialize("{\"a\":1}", Framing::ContentLength),
            b"Content-Length: 7\r\n\r\n{\"a\":1}".to_vec()
        );
    }

    #[test]
    fn drops_a_malformed_header_block_instead_of_stalling() {
        let mut reader = FrameReader::new();
        let payload = "{\"a\":1}";
        let mut chunk = b"Content-Length: abc\r\n\r\n".to_vec();
        chunk.extend_from_slice(format!("Content-Length: {}\r\n\r\n", payload.len()).as_bytes());
        chunk.extend_from_slice(payload.as_bytes());

        // The malformed block is dropped, the framing stays content-length,
        // and the next well-formed frame is still read.
        assert_eq!(reader.push(&chunk), vec![payload.to_string()]);
    }
}
