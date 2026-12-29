use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use crate::cbor::{self, Value};
use crate::frame::{self, FrameReader};
use crate::message::{
    DecodeError, Decoded, DescribeResult, Entry, GetResult, ListResult, PingResult, PutResult,
    RemoveResult, Request, Response, ResponseBody, StreamFrame, StreamOpenResult,
    StreamWriteResult, UartSettings, WireError, BLOCK_BYTES, METHOD_BOARD_DESCRIBE, METHOD_PING,
};
use crate::path::{self, InvalidPath};

pub const DEFAULT_BUDGET: Duration = Duration::from_secs(1);

const POLL_INTERVAL: Duration = Duration::from_millis(1);

pub trait StreamSink: Send + Sync {
    fn stream_frame(&self, frame: &StreamFrame);
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    pub ignored: u64,
    pub stale: u64,
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    MalformedFrame(String),
    InvalidParams(String),
    Contract(String),
    Timeout(Duration),
    Wire(WireError),
    PathInvalid(InvalidPath),
    IdsExhausted,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(error) => write!(f, "control link I/O: {error}"),
            Error::MalformedFrame(message) => write!(f, "malformed frame: {message}"),
            Error::InvalidParams(message) => f.write_str(message),
            Error::Contract(message) => write!(f, "board reply: {message}"),
            Error::Timeout(budget) => write!(f, "no response within {} ms", budget.as_millis()),
            Error::Wire(error) => write!(f, "{}: {}", error.kind, error.message),
            Error::PathInvalid(error) => write!(f, "path: {error}"),
            Error::IdsExhausted => f.write_str("the link has no request id left"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(error) => Some(error),
            Error::PathInvalid(error) => Some(error),
            _ => None,
        }
    }
}

pub struct Link<S: Read + Write> {
    frames: FrameReader<S>,
    budget: Duration,
    next_id: u32,
    counters: Counters,
    sink: Option<std::sync::Arc<dyn StreamSink>>,
}

impl<S: Read + Write> Link<S> {
    pub fn new(stream: S) -> Self {
        Self::with_budget(stream, DEFAULT_BUDGET)
    }

    pub fn with_budget(stream: S, budget: Duration) -> Self {
        Self {
            frames: FrameReader::new(stream),
            budget,
            next_id: 1,
            counters: Counters::default(),
            sink: None,
        }
    }

    pub fn set_stream_sink(&mut self, sink: Option<std::sync::Arc<dyn StreamSink>>) {
        self.sink = sink;
    }

    pub fn budget(&self) -> Duration {
        self.budget
    }

    pub fn counters(&self) -> Counters {
        self.counters
    }

    pub fn request(&mut self, method: &str, params: Option<Value>) -> Result<Value, Error> {
        let id = self.allocate_id()?;
        self.exchange(Request {
            id,
            method: method.to_string(),
            params,
        })
    }

    fn typed(&mut self, make: impl FnOnce(u32) -> Request) -> Result<Value, Error> {
        let id = self.allocate_id()?;
        self.exchange(make(id))
    }

    fn exchange(&mut self, request: Request) -> Result<Value, Error> {
        let id = request.id;
        let frame = frame::encode(&request.encode()).map_err(frame_error)?;
        self.frames.get_mut().write_all(&frame).map_err(Error::Io)?;

        let deadline = Instant::now() + self.budget;
        loop {
            if Instant::now() >= deadline {
                return Err(Error::Timeout(self.budget));
            }

            match self.frames.next_frame() {
                Ok(Some(payload)) => {
                    let value = cbor::decode(&payload)
                        .map_err(|error| Error::MalformedFrame(error.to_string()))?;
                    match Response::decode(&value).map_err(message_error)? {
                        Decoded::Stream(frame) => {
                            if let Some(sink) = &self.sink {
                                sink.stream_frame(&frame);
                            }
                        }
                        Decoded::Unaddressable => {
                            self.counters.ignored = self.counters.ignored.saturating_add(1);
                        }
                        Decoded::Response(response) if response.id != id => {
                            self.counters.stale = self.counters.stale.saturating_add(1);
                        }
                        Decoded::Response(response) => match response.body {
                            ResponseBody::Result(result) => return Ok(result),
                            ResponseBody::Error(error) => return Err(Error::Wire(error)),
                        },
                    }
                }
                Ok(None) => pause(deadline),
                Err(frame::Error::Io(error)) if retryable(&error) => pause(deadline),
                Err(frame::Error::Io(error)) => return Err(Error::Io(error)),
                Err(error) => return Err(Error::MalformedFrame(error.to_string())),
            }
        }
    }

    pub fn idle(&mut self, bound: Duration) -> Result<(), Error> {
        let deadline = Instant::now() + bound;
        loop {
            if Instant::now() >= deadline {
                return Ok(());
            }
            match self.frames.next_frame() {
                Ok(Some(payload)) => {
                    let value = cbor::decode(&payload)
                        .map_err(|error| Error::MalformedFrame(error.to_string()))?;
                    match Response::decode(&value).map_err(message_error)? {
                        Decoded::Stream(frame) => {
                            if let Some(sink) = &self.sink {
                                sink.stream_frame(&frame);
                            }
                        }
                        Decoded::Unaddressable => {
                            self.counters.ignored = self.counters.ignored.saturating_add(1);
                        }
                        Decoded::Response(_) => {
                            self.counters.stale = self.counters.stale.saturating_add(1);
                        }
                    }
                }
                Ok(None) => continue,
                Err(frame::Error::Io(error)) if retryable(&error) => continue,
                Err(frame::Error::Io(error)) => return Err(Error::Io(error)),
                Err(error) => return Err(Error::MalformedFrame(error.to_string())),
            }
        }
    }

    pub fn ping(&mut self) -> Result<PingResult, Error> {
        let result = self.request(METHOD_PING, None)?;
        PingResult::decode(&result).map_err(message_error)
    }

    pub fn describe(&mut self) -> Result<DescribeResult, Error> {
        let result = self.request(METHOD_BOARD_DESCRIBE, None)?;
        DescribeResult::decode(&result).map_err(message_error)
    }

    pub fn put_file(&mut self, path: &str, data: &[u8]) -> Result<(), Error> {
        path::validate(path).map_err(Error::PathInvalid)?;
        let size = data.len();
        let mut offset = 0;

        loop {
            let end = (offset + BLOCK_BYTES).min(size);
            let answer = self.fs_put(path, size as u64, offset as u64, &data[offset..end])?;

            if answer.complete {
                if answer.next_offset != size as u64 {
                    return Err(Error::Contract(
                        "fs.put: `complete` arrived before the whole file did".into(),
                    ));
                }
                return Ok(());
            }

            let next = usize::try_from(answer.next_offset)
                .map_err(|_| Error::Contract("fs.put: `next_offset` is out of range".into()))?;
            if next <= offset || next >= size {
                return Err(Error::Contract(
                    "fs.put: `next_offset` does not point at another block".into(),
                ));
            }
            offset = next;
        }
    }

    pub fn get_file(&mut self, path: &str) -> Result<Vec<u8>, Error> {
        path::validate(path).map_err(Error::PathInvalid)?;
        let mut offset = 0u64;
        let mut len = BLOCK_BYTES as u64;
        let mut block = self.fs_get(path, offset, len)?;
        let size = block.size;
        let mut data = Vec::new();

        loop {
            if block.size != size {
                return Err(Error::Contract(
                    "fs.get: `size` changed within one read".into(),
                ));
            }
            if block.next_offset != offset + block.data.len() as u64 {
                return Err(Error::Contract(
                    "fs.get: `next_offset` does not follow the bytes returned".into(),
                ));
            }
            data.extend_from_slice(&block.data);
            if data.len() as u64 > size {
                return Err(Error::Contract(
                    "fs.get: the reply passed the file's `size`".into(),
                ));
            }
            offset = block.next_offset;
            if offset == size {
                return Ok(data);
            }
            if (block.data.len() as u64) < len {
                return Err(Error::Contract(
                    "fs.get: a short reply arrived before the end of the file".into(),
                ));
            }
            len = (size - offset).min(BLOCK_BYTES as u64);
            block = self.fs_get(path, offset, len)?;
        }
    }

    pub fn list(&mut self, prefix: Option<&str>) -> Result<Vec<Entry>, Error> {
        let result = self.typed(|id| Request::fs_list(id, prefix))?;
        ListResult::decode(&result)
            .map(|listing| listing.entries)
            .map_err(message_error)
    }

    pub fn remove(&mut self, path: &str) -> Result<(), Error> {
        path::validate(path).map_err(Error::PathInvalid)?;
        let result = self.typed(|id| Request::fs_remove(id, path))?;
        RemoveResult::decode(&result).map_err(message_error)?;
        Ok(())
    }

    pub fn stream_open(&mut self, stream: u16) -> Result<StreamOpenResult, Error> {
        let result = self.typed(|id| Request::stream_open(id, stream))?;
        StreamOpenResult::decode(&result).map_err(message_error)
    }

    pub fn stream_close(&mut self, stream: u16) -> Result<(), Error> {
        let result = self.typed(|id| Request::stream_close(id, stream))?;
        RemoveResult::decode(&result).map_err(message_error)?;
        Ok(())
    }

    pub fn stream_configure(&mut self, stream: u16, settings: &UartSettings) -> Result<(), Error> {
        let result = self.typed(|id| Request::stream_configure(id, stream, settings))?;
        RemoveResult::decode(&result).map_err(message_error)?;
        Ok(())
    }

    pub fn stream_write(&mut self, stream: u16, data: &[u8]) -> Result<u32, Error> {
        let result = self.typed(|id| Request::stream_write(id, stream, data))?;
        StreamWriteResult::decode(&result)
            .map_err(message_error)
            .map(|accepted| accepted.accepted)
    }

    fn fs_put(
        &mut self,
        path: &str,
        size: u64,
        offset: u64,
        data: &[u8],
    ) -> Result<PutResult, Error> {
        let result = self.typed(|id| Request::fs_put(id, path, size, offset, data))?;
        PutResult::decode(&result).map_err(message_error)
    }

    fn fs_get(&mut self, path: &str, offset: u64, len: u64) -> Result<GetResult, Error> {
        let result = self.typed(|id| Request::fs_get(id, path, offset, len))?;
        GetResult::decode(&result).map_err(message_error)
    }

    fn allocate_id(&mut self) -> Result<u32, Error> {
        if self.next_id == 0 {
            return Err(Error::IdsExhausted);
        }
        let id = self.next_id;
        self.next_id = id.checked_add(1).unwrap_or(0);
        Ok(id)
    }
}

fn frame_error(error: frame::Error) -> Error {
    match error {
        frame::Error::Io(error) => Error::Io(error),
        other => Error::MalformedFrame(other.to_string()),
    }
}

fn message_error(error: DecodeError) -> Error {
    match error {
        DecodeError::Malformed(message) => Error::MalformedFrame(message.to_string()),
        DecodeError::InvalidParams(message) => Error::InvalidParams(message),
    }
}

fn retryable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

fn pause(deadline: Instant) {
    let remaining = deadline.saturating_duration_since(Instant::now());
    std::thread::sleep(remaining.min(POLL_INTERVAL));
}

#[cfg(test)]
mod tests {
    use super::{Counters, Error, Link, DEFAULT_BUDGET};
    use crate::cbor::{self, Value};
    use crate::frame::{self, FrameReader};
    use crate::message::{ErrorKind, PingResult, Request, Response, WireError};
    use std::collections::VecDeque;
    use std::io::{self, Cursor, Read, Write};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct State {
        chunks: VecDeque<Vec<u8>>,
        written: Vec<u8>,
    }

    #[derive(Clone)]
    struct Channel {
        state: Arc<Mutex<State>>,
    }

    impl Channel {
        fn new() -> Self {
            Self {
                state: Arc::new(Mutex::new(State {
                    chunks: VecDeque::new(),
                    written: Vec::new(),
                })),
            }
        }

        fn push(&self, bytes: &[u8]) {
            self.state.lock().unwrap().chunks.push_back(bytes.to_vec());
        }

        fn written(&self) -> Vec<u8> {
            self.state.lock().unwrap().written.clone()
        }
    }

    impl Read for Channel {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let mut state = self.state.lock().unwrap();
            let Some(chunk) = state.chunks.pop_front() else {
                return Err(io::Error::new(io::ErrorKind::WouldBlock, "no input"));
            };
            let length = chunk.len().min(buffer.len());
            buffer[..length].copy_from_slice(&chunk[..length]);
            if length < chunk.len() {
                state.chunks.push_front(chunk[length..].to_vec());
            }
            Ok(length)
        }
    }

    impl Write for Channel {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            self.state.lock().unwrap().written.extend_from_slice(buffer);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn ping_value() -> Value {
        PingResult {
            protocol: 0,
            firmware: "0.1.0+fixture".into(),
            hw_id: "DD8FF4B190955835".into(),
            uptime: 4_296_201_863,
            mp_runtime: crate::message::MpRuntime { heartbeat: 4242 },
        }
        .to_value()
    }

    fn result_frame(id: u32) -> Vec<u8> {
        frame::encode(&Response::result(id, ping_value()).encode()).expect("fits")
    }

    fn error_frame(id: u32, kind: ErrorKind, message: &str) -> Vec<u8> {
        frame::encode(
            &Response::error(
                id,
                WireError {
                    kind,
                    message: message.to_string(),
                },
            )
            .encode(),
        )
        .expect("fits")
    }

    fn event_frame() -> Vec<u8> {
        let value = Value::Map(vec![
            (Value::Text("event".into()), Value::Text("tick".into())),
            (Value::Text("data".into()), Value::Null),
        ]);
        frame::encode(&cbor::encode(&value)).expect("fits")
    }

    fn stream_frame(stream: u16, data: &[u8]) -> Vec<u8> {
        frame::encode(&cbor::encode(
            &crate::message::StreamFrame {
                stream,
                kind: crate::message::StreamFrameKind::Data,
                data: data.to_vec(),
            }
            .to_value(),
        ))
        .expect("fits")
    }

    #[derive(Clone, Default)]
    struct RecordingSink(Arc<Mutex<Vec<crate::message::StreamFrame>>>);

    impl crate::link::StreamSink for RecordingSink {
        fn stream_frame(&self, frame: &crate::message::StreamFrame) {
            self.0.lock().unwrap().push(frame.clone());
        }
    }

    fn written_requests(bytes: &[u8]) -> Vec<Request> {
        let mut reader = FrameReader::new(Cursor::new(bytes));
        let mut requests = Vec::new();
        while let Some(payload) = reader.next_frame().expect("written frame") {
            let value = cbor::decode(&payload).expect("request payload");
            requests.push(Request::decode(&value).expect("request"));
        }
        requests
    }

    fn short_link(channel: &Channel) -> Link<Channel> {
        Link::with_budget(channel.clone(), Duration::from_millis(20))
    }

    /// A new link uses the default one-second budget, has discarded no frame
    /// yet, and allocates ids from `1` upward without reusing them.
    #[test]
    fn a_new_link_starts_with_the_default_budget_and_rising_ids() {
        let channel = Channel::new();
        channel.push(&result_frame(1));
        channel.push(&result_frame(2));
        let mut link = Link::new(channel.clone());
        assert_eq!(
            link.budget(),
            DEFAULT_BUDGET,
            "case a new link: the configured budget"
        );
        assert_eq!(
            link.counters(),
            Counters::default(),
            "case a new link: no frame has been discarded"
        );
        assert!(
            link.request("ping", None).is_ok(),
            "case the first request: it completes"
        );
        assert!(
            link.request("ping", None).is_ok(),
            "case the second request: it completes"
        );

        let ids: Vec<u32> = written_requests(&channel.written())
            .into_iter()
            .map(|request| request.id)
            .collect();
        assert_eq!(
            ids,
            vec![1, 2],
            "case two requests: ids rise from one and are never reused"
        );
    }

    /// A frame that arrives in two reads is delivered as one payload, and every
    /// frame that cannot be paired with the outstanding request is discarded and
    /// counted instead of failing the exchange.
    #[test]
    fn a_split_frame_is_delivered_and_unpairable_frames_are_counted() {
        let answer = result_frame(1);
        let split = answer.len() / 2;
        for (case, timeout_first, staged, expected, expected_ids) in [
            (
                "frame split across two reads",
                false,
                vec![answer[..split].to_vec(), answer[split..].to_vec()],
                Counters::default(),
                vec![1_u32],
            ),
            (
                "a late answer to an abandoned request",
                true,
                vec![result_frame(1), result_frame(2)],
                Counters {
                    ignored: 0,
                    stale: 1,
                },
                vec![1, 2],
            ),
            (
                "an event-shaped frame",
                false,
                vec![event_frame(), result_frame(1)],
                Counters {
                    ignored: 1,
                    stale: 0,
                },
                vec![1],
            ),
            (
                "id zero and an unrelated id",
                false,
                vec![result_frame(0), result_frame(99), result_frame(1)],
                Counters {
                    ignored: 1,
                    stale: 1,
                },
                vec![1],
            ),
        ] {
            let channel = Channel::new();
            let mut link = short_link(&channel);
            if timeout_first {
                assert!(
                    matches!(link.request("ping", None), Err(Error::Timeout(_))),
                    "case {case}: the abandoned request times out"
                );
            }
            for chunk in staged {
                channel.push(&chunk);
            }
            assert!(
                link.request("ping", None).is_ok(),
                "case {case}: the answer completes the request"
            );
            assert_eq!(
                link.counters(),
                expected,
                "case {case}: the frames the link discarded and counted"
            );

            let ids: Vec<u32> = written_requests(&channel.written())
                .into_iter()
                .map(|request| request.id)
                .collect();
            assert_eq!(
                ids, expected_ids,
                "case {case}: ids rise from one and are never reused"
            );
        }
    }

    #[derive(Debug, Clone, Copy)]
    enum Outcome {
        Ping,
        Timeout,
        Wire,
        InvalidParams,
    }

    fn check_exchange(
        case: &str,
        step: usize,
        result: Result<PingResult, Error>,
        expected: Outcome,
    ) {
        match (expected, result) {
            (Outcome::Ping, Ok(result)) => assert_eq!(
                result.uptime, 4_296_201_863,
                "case {case}, exchange {step}: the ping result decodes"
            ),
            (Outcome::Timeout, Err(Error::Timeout(budget))) => assert_eq!(
                budget,
                Duration::from_millis(20),
                "case {case}, exchange {step}: the exchange missed its budget"
            ),
            (Outcome::Wire, Err(Error::Wire(error))) => {
                assert_eq!(
                    error.kind,
                    ErrorKind::InvalidParams,
                    "case {case}, exchange {step}: the board's kind"
                );
                assert_eq!(
                    error.message, "params: expected a map",
                    "case {case}, exchange {step}: the board's message survives"
                );
            }
            (Outcome::InvalidParams, Err(Error::InvalidParams(_))) => {}
            (expected, other) => {
                panic!("case {case}, exchange {step}: expected {expected:?}, got {other:?}")
            }
        }
    }

    /// One row per exchange outcome: a missed budget, a board error and a refused
    /// result are each reported as their own failure, and the link stays usable
    /// for the next exchange.
    #[test]
    fn each_exchange_outcome_is_reported_and_leaves_the_link_usable() {
        let mut missing_uptime = ping_value();
        if let Value::Map(entries) = &mut missing_uptime {
            entries.retain(|(key, _)| key != &Value::Text("uptime".into()));
        }
        let missing_uptime_frame =
            frame::encode(&Response::result(2, missing_uptime).encode()).expect("fits");

        for (case, staged, after_first, expected) in [
            (
                "a silent peer",
                vec![],
                vec![result_frame(2)],
                [Outcome::Timeout, Outcome::Ping],
            ),
            (
                "a wire error",
                vec![error_frame(
                    1,
                    ErrorKind::InvalidParams,
                    "params: expected a map",
                )],
                vec![result_frame(2)],
                [Outcome::Wire, Outcome::Ping],
            ),
            (
                "a result missing a member",
                vec![result_frame(1), missing_uptime_frame.clone()],
                vec![],
                [Outcome::Ping, Outcome::InvalidParams],
            ),
        ] {
            let channel = Channel::new();
            for chunk in staged {
                channel.push(&chunk);
            }
            let mut link = short_link(&channel);
            let mut exchanges = expected.into_iter();
            let first = exchanges.next().expect("the first exchange");
            check_exchange(case, 1, link.ping(), first);
            for chunk in after_first {
                channel.push(&chunk);
            }
            let second = exchanges.next().expect("the second exchange");
            check_exchange(case, 2, link.ping(), second);
        }
    }

    /// A stream frame arriving between a request and its answer is handed to the
    /// sink in arrival order, never completes the request, and is not counted as
    /// an ignored frame; the request still completes on its own answer.
    #[test]
    fn a_stream_frame_between_a_request_and_its_answer_reaches_the_sink() {
        let channel = Channel::new();
        let mut link = short_link(&channel);
        let sink = RecordingSink::default();
        link.set_stream_sink(Some(std::sync::Arc::new(sink.clone())));
        channel.push(&stream_frame(0, b"abc"));
        channel.push(&result_frame(1));
        assert!(
            link.ping().is_ok(),
            "case the request: its own answer still completes it"
        );
        let routed = sink.0.lock().unwrap().clone();
        assert_eq!(
            routed.len(),
            1,
            "case one frame: exactly one reached the sink"
        );
        assert_eq!(
            routed[0],
            crate::message::StreamFrame {
                stream: 0,
                kind: crate::message::StreamFrameKind::Data,
                data: b"abc".to_vec(),
            },
            "case the routed frame: the bytes and stream survive"
        );
        assert_eq!(
            link.counters(),
            Counters::default(),
            "case the counters: a routed frame is not an ignored one"
        );

        let channel = Channel::new();
        let mut link = short_link(&channel);
        channel.push(&stream_frame(7, b"xyz"));
        channel.push(&result_frame(1));
        assert!(link.ping().is_ok(), "case no sink: the request completes");
    }

    /// Several stream frames and a late answer all route in arrival order while
    /// the exchange keeps waiting for its own id.
    #[test]
    fn stream_frames_route_in_arrival_order_across_one_exchange() {
        let channel = Channel::new();
        let mut link = short_link(&channel);
        let sink = RecordingSink::default();
        link.set_stream_sink(Some(std::sync::Arc::new(sink.clone())));
        channel.push(&stream_frame(1, b"one"));
        channel.push(&result_frame(99));
        channel.push(&stream_frame(1, b"two"));
        channel.push(&event_frame());
        channel.push(&stream_frame(2, b"three"));
        channel.push(&result_frame(1));
        assert!(link.ping().is_ok());
        let routed: Vec<Vec<u8>> = sink
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|frame| frame.data.clone())
            .collect();
        assert_eq!(
            routed,
            [b"one".to_vec(), b"two".to_vec(), b"three".to_vec()],
            "case arrival order: frames route exactly as the board sent them"
        );
        assert_eq!(
            link.counters(),
            Counters {
                ignored: 1,
                stale: 1,
            },
            "case the counters: the unaddressable and stale frames still count"
        );
    }

    /// The four stream methods send their method names and take their answers.
    #[test]
    fn the_stream_methods_exchange_their_requests_and_results() {
        let channel = Channel::new();
        let mut link = short_link(&channel);

        let open_result = crate::message::StreamOpenResult {
            transport: crate::message::Transport::Uart,
            frames: crate::message::StreamFrames::Bytes,
        }
        .to_value();
        channel.push(&frame::encode(&Response::result(1, open_result).encode()).expect("fits"));
        assert!(
            link.stream_open(0).is_ok(),
            "case stream.open: it completes"
        );

        channel.push(&result_frame(2));
        assert!(
            link.stream_close(0).is_ok(),
            "case stream.close: it completes"
        );

        channel.push(&result_frame(3));
        assert!(
            link.stream_configure(
                0,
                &crate::message::UartSettings {
                    baud_rate: 115_200,
                    data_bits: 8,
                    parity: crate::message::UartParity::None,
                    stop_bits: 1,
                }
            )
            .is_ok(),
            "case stream.configure: it completes"
        );

        let write_result = crate::message::StreamWriteResult { accepted: 3 }.to_value();
        channel.push(&frame::encode(&Response::result(4, write_result).encode()).expect("fits"));
        assert_eq!(
            link.stream_write(0, b"abc")
                .expect("stream.write completes"),
            3,
            "case stream.write: the accepted count is the answer"
        );

        let requests = written_requests(&channel.written());
        let methods: Vec<&str> = requests.iter().map(|r| r.method.as_str()).collect();
        assert_eq!(
            methods,
            [
                "stream.open",
                "stream.close",
                "stream.configure",
                "stream.write"
            ],
            "case the methods: one request per call, in call order"
        );
        assert_eq!(
            requests[3]
                .to_value()
                .get("params")
                .and_then(|p| p.get("data").cloned()),
            Some(Value::Bytes(b"abc".to_vec())),
            "case stream.write: the request carries the bytes"
        );
    }
}
