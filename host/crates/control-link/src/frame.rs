//! Frame delimiting and the 4608-byte bound.
//!
//! A frame is `0x00`, the COBS-encoded payload, `0x00`. Both delimiters count
//! toward the bound, consecutive delimiters are an empty frame that is never
//! delivered, and a fault fails only the frame it occurs in: the reader has
//! resynchronised on the closing delimiter before it reports the error.
//!
//! The bound is sized by one file-transfer block rather than by a round number:
//! a 4096-byte `data` member costs at most 17 COBS code bytes, the CBOR envelope
//! around it stays under 200 bytes even with a 128-byte path, and both
//! delimiters add two more, so one block needs roughly 4300 bytes. 4608 is the
//! next multiple of 256, which leaves headroom for envelope growth while a
//! second block can never fit.

use std::io::{self, Read, Write};

use crate::cobs;

/// Largest frame, delimiters included.
pub const MAX_FRAME_BYTES: usize = 4608;

/// Largest COBS body a legal frame can carry.
pub const MAX_BODY_BYTES: usize = MAX_FRAME_BYTES - 2;

const READ_BUFFER_BYTES: usize = 512;

/// A fault that makes one frame unusable.
#[derive(Debug)]
pub enum Error {
    /// The frame, delimiters included, exceeds [`MAX_FRAME_BYTES`].
    Oversized,
    /// The frame body is not valid COBS.
    Cobs(cobs::Error),
    /// The stream ended after an opening delimiter and before a closing one.
    MissingDelimiter,
    /// The underlying reader or writer failed.
    Io(io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Oversized => write!(f, "frame exceeds {MAX_FRAME_BYTES} bytes"),
            Error::Cobs(error) => write!(f, "frame body: {error}"),
            Error::MissingDelimiter => f.write_str("stream ended inside a frame"),
            Error::Io(error) => write!(f, "frame I/O: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Cobs(error) => Some(error),
            Error::Io(error) => Some(error),
            Error::Oversized | Error::MissingDelimiter => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Io(error)
    }
}

/// Encode one complete frame around `payload`.
pub fn encode(payload: &[u8]) -> Result<Vec<u8>, Error> {
    let body = cobs::encode(payload);
    if body.len() > MAX_BODY_BYTES {
        return Err(Error::Oversized);
    }

    let mut frame = Vec::with_capacity(body.len() + 2);
    frame.push(0);
    frame.extend_from_slice(&body);
    frame.push(0);
    Ok(frame)
}

/// Write one complete frame around `payload`.
pub fn write<W: Write>(writer: &mut W, payload: &[u8]) -> Result<(), Error> {
    let frame = encode(payload)?;
    writer.write_all(&frame)?;
    Ok(())
}

/// A stream splitter that yields one payload per frame.
///
/// Progress inside a frame is kept across calls, so an interrupted read (a
/// serial timeout, for example) resumes the same frame instead of discarding
/// the bytes already received.
pub struct FrameReader<R> {
    reader: R,
    buffer: [u8; READ_BUFFER_BYTES],
    position: usize,
    length: usize,
    in_frame: bool,
    body: Vec<u8>,
    oversized: bool,
}

impl<R: Read> FrameReader<R> {
    /// Wrap a byte stream.
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            buffer: [0; READ_BUFFER_BYTES],
            position: 0,
            length: 0,
            in_frame: false,
            body: Vec::new(),
            oversized: false,
        }
    }

    /// Access the wrapped stream, for writing a request on the same link.
    pub fn get_mut(&mut self) -> &mut R {
        &mut self.reader
    }

    /// Return the next payload, or `None` when the stream ends at a frame
    /// boundary.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, Error> {
        loop {
            if !self.in_frame {
                // A well-formed stream has nothing between frames, so any
                // byte before the opening delimiter is discarded.
                match self.read_byte()? {
                    None => return Ok(None),
                    Some(0) => {
                        self.in_frame = true;
                        self.body.clear();
                        self.oversized = false;
                    }
                    Some(_) => continue,
                }
            }

            loop {
                match self.read_byte()? {
                    None => return Err(Error::MissingDelimiter),
                    Some(0) => {
                        self.in_frame = false;
                        break;
                    }
                    Some(byte) => {
                        if self.body.len() < MAX_BODY_BYTES {
                            self.body.push(byte);
                        } else {
                            self.oversized = true;
                        }
                    }
                }
            }

            // Consecutive delimiters delimit an empty frame: it is consumed
            // and never delivered.
            if self.body.is_empty() && !self.oversized {
                continue;
            }
            if self.oversized {
                return Err(Error::Oversized);
            }
            let body = std::mem::take(&mut self.body);
            return cobs::decode(&body).map(Some).map_err(Error::Cobs);
        }
    }

    fn read_byte(&mut self) -> Result<Option<u8>, Error> {
        if self.position == self.length {
            loop {
                match self.reader.read(&mut self.buffer) {
                    Ok(0) => return Ok(None),
                    Ok(length) => {
                        self.position = 0;
                        self.length = length;
                        break;
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(Error::Io(error)),
                }
            }
        }

        let byte = self.buffer[self.position];
        self.position += 1;
        Ok(Some(byte))
    }
}

#[cfg(test)]
mod tests {
    use super::{encode, Error, FrameReader, MAX_BODY_BYTES, MAX_FRAME_BYTES};
    use crate::cbor::{self, Value};
    use crate::cobs;
    use std::io::{self, Cursor, Read};

    struct Chunked {
        chunks: Vec<Vec<u8>>,
        next: usize,
        offset: usize,
    }

    impl Chunked {
        fn new(chunks: &[&[u8]]) -> Self {
            Self {
                chunks: chunks.iter().map(|chunk| chunk.to_vec()).collect(),
                next: 0,
                offset: 0,
            }
        }
    }

    impl Read for Chunked {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            while self.next < self.chunks.len() {
                let chunk = &self.chunks[self.next];
                if self.offset == chunk.len() {
                    self.next += 1;
                    self.offset = 0;
                    continue;
                }
                let start = self.offset;
                let end = (start + buffer.len()).min(chunk.len());
                buffer[..end - start].copy_from_slice(&chunk[start..end]);
                self.offset = end;
                return Ok(end - start);
            }
            Ok(0)
        }
    }

    fn framed(payload: &[u8]) -> Vec<u8> {
        encode(payload).expect("payload fits")
    }

    /// One row per delivery shape: the reader yields one payload per frame, in
    /// order, however the bytes were split, and an empty frame is consumed
    /// without being delivered.
    #[test]
    fn the_reader_delivers_one_payload_per_frame_in_order() {
        let mut at_the_limit = vec![0x00];
        at_the_limit.extend(std::iter::repeat_n(0x01, MAX_BODY_BYTES));
        at_the_limit.push(0x00);
        assert_eq!(
            at_the_limit.len(),
            MAX_FRAME_BYTES,
            "case a frame at the size limit: the frame is exactly the bound"
        );
        at_the_limit.extend_from_slice(&framed(b"next"));

        let mut two_frames = framed(b"first");
        two_frames.extend_from_slice(&framed(b"second"));
        let mut empty_then_payload = vec![0x00, 0x00];
        empty_then_payload.extend_from_slice(&framed(b"payload"));
        let split_stream = framed(b"split frame payload");
        let split = split_stream.len() / 2;

        for (case, chunks, expected) in [
            (
                "an interior zero",
                vec![framed(&[0x10, 0x00, 0x20])],
                vec![vec![0x10, 0x00, 0x20]],
            ),
            (
                "two frames in one read",
                vec![two_frames],
                vec![b"first".to_vec(), b"second".to_vec()],
            ),
            (
                "an empty frame is skipped",
                vec![empty_then_payload],
                vec![b"payload".to_vec()],
            ),
            (
                "a frame split across reads",
                vec![
                    split_stream[..split].to_vec(),
                    split_stream[split..].to_vec(),
                ],
                vec![b"split frame payload".to_vec()],
            ),
            (
                "a frame at the size limit",
                vec![at_the_limit],
                vec![vec![0x00; MAX_BODY_BYTES - 1], b"next".to_vec()],
            ),
        ] {
            let slices: Vec<&[u8]> = chunks.iter().map(Vec::as_slice).collect();
            let mut reader = FrameReader::new(Chunked::new(&slices));
            let mut delivered = Vec::new();
            while let Some(payload) = reader.next_frame().expect("the stream is well formed") {
                delivered.push(payload);
            }
            assert_eq!(delivered, expected, "case {case}: the delivered payloads");
        }
    }

    /// A frame fault is reported once and the reader has resynchronised on the
    /// next delimiter by then; a stream that ends inside a frame is its own
    /// fault, because no closing delimiter ever arrives.
    #[test]
    fn a_frame_fault_is_reported_and_the_reader_resynchronises() {
        #[derive(Debug)]
        enum Expect {
            Oversized,
            Cobs,
            MissingDelimiter,
        }

        let mut oversized = vec![0x00];
        oversized.extend(std::iter::repeat_n(0x01, MAX_BODY_BYTES + 1));
        oversized.push(0x00);
        oversized.extend_from_slice(&framed(b"after"));
        let mut bad_code_byte = vec![0x00, 0x05, 0x01, 0x00];
        bad_code_byte.extend_from_slice(&framed(b"good"));
        let unfinished = framed(b"unfinished");

        for (case, stream, expected, next) in [
            (
                "an oversized frame",
                oversized,
                Expect::Oversized,
                Some(b"after".to_vec()),
            ),
            (
                "a bad code byte",
                bad_code_byte,
                Expect::Cobs,
                Some(b"good".to_vec()),
            ),
            (
                "a stream ending inside a frame",
                unfinished[..unfinished.len() - 1].to_vec(),
                Expect::MissingDelimiter,
                None,
            ),
        ] {
            let mut reader = FrameReader::new(Cursor::new(stream));
            let error = reader.next_frame().expect_err("the frame is refused");
            assert!(
                matches!(
                    (expected, error),
                    (Expect::Oversized, Error::Oversized)
                        | (Expect::Cobs, Error::Cobs(_))
                        | (Expect::MissingDelimiter, Error::MissingDelimiter)
                ),
                "case {case}: the frame is refused with its own fault"
            );
            if let Some(next) = next {
                assert_eq!(
                    reader.next_frame().expect("the next frame is readable"),
                    Some(next),
                    "case {case}: the reader resynchronised on the next delimiter"
                );
            }
        }
    }

    /// The body an all-non-zero payload of `length` bytes encodes to: one COBS
    /// code byte per `MAX_BLOCK` data bytes, plus one for the final block.
    const fn coded_body(length: usize) -> usize {
        length + length / cobs::MAX_BLOCK + 1
    }

    /// The writer accepts the largest payload that fits and refuses the payload
    /// one byte larger, so the bound is enforced before a frame is written.
    #[test]
    fn the_writer_refuses_a_payload_that_would_exceed_the_frame_bound() {
        let at_limit = (0..=MAX_BODY_BYTES)
            .rev()
            .find(|length| coded_body(*length) <= MAX_BODY_BYTES)
            .expect("the empty payload fits");
        assert_eq!(
            coded_body(at_limit),
            MAX_BODY_BYTES,
            "case at the limit: the block fills the body"
        );

        for (case, length, accepted) in [
            ("the largest payload that fits", at_limit, true),
            ("one byte past the bound", at_limit + 1, false),
        ] {
            let encoded = encode(&vec![0xAA; length]);
            assert_eq!(
                encoded.is_ok(),
                accepted,
                "case {case}: the writer's verdict"
            );
            if let Ok(frame) = encoded {
                assert_eq!(
                    frame.len(),
                    MAX_FRAME_BYTES,
                    "case {case}: the frame is exactly the bound"
                );
            }
        }
    }

    /// A `fs.put` request as the message layer shapes it.
    ///
    /// The frame bound is a property of the framing layer alone, so this helper
    /// composes the payload without the typed builders: what has to hold is that
    /// the bytes of one block-sized request fit, whatever builds them.
    fn put_request_payload(path: &str, data: &[u8]) -> Vec<u8> {
        cbor::encode(&Value::Map(vec![
            (Value::Text("id".into()), Value::Int(1)),
            (Value::Text("method".into()), Value::Text("fs.put".into())),
            (
                Value::Text("params".into()),
                Value::Map(vec![
                    (Value::Text("path".into()), Value::Text(path.into())),
                    (Value::Text("size".into()), Value::Int(8000)),
                    (Value::Text("offset".into()), Value::Int(0)),
                    (Value::Text("data".into()), Value::Bytes(data.to_vec())),
                ]),
            ),
        ]))
    }

    fn data_len(payload: &[u8]) -> usize {
        let value = cbor::decode(payload).expect("request payload is one map");
        let params = value.get("params").expect("params member");
        let Value::Bytes(data) = params.get("data").expect("data member") else {
            panic!("data is a byte string");
        };
        data.len()
    }

    /// A block-sized `fs.put` request fits one frame with the longest path the
    /// grammar allows, and it still fits with one byte of data over a block -
    /// which is why that refusal is the method's rule, not the frame bound's.
    #[test]
    fn a_block_sized_request_fits_one_frame_even_one_byte_over_a_block() {
        let longest = format!("/{}", "a".repeat(127));
        assert_eq!(longest.len(), 128, "case the longest path: 128 bytes");
        for (case, path, expected_len, over_a_block) in [
            (
                "a block with the longest path",
                longest.as_str(),
                4096_usize,
                false,
            ),
            (
                "one byte of data over a block",
                "/product/actions.py",
                4097,
                true,
            ),
        ] {
            let payload = put_request_payload(path, &vec![0xAA; expected_len]);
            assert_eq!(
                data_len(&payload),
                expected_len,
                "case {case}: the `data` member carries {expected_len} bytes"
            );
            if over_a_block {
                assert!(
                    cobs::encode(&payload).len() <= MAX_BODY_BYTES,
                    "case {case}: the body stays within the COBS bound"
                );
            }
            assert!(
                framed(&payload).len() <= MAX_FRAME_BYTES,
                "case {case}: the request fits one frame"
            );
        }
    }
}
