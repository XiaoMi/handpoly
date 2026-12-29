use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Cursor, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hand_control_link::cbor::{self, Value};
use hand_control_link::frame::{self, FrameReader, MAX_BODY_BYTES, MAX_FRAME_BYTES};
use hand_control_link::link::{Counters, Error as LinkError, Link};
use hand_control_link::message::{
    ChannelDeclaration, Decoded, DescribeResult, Endpoint, EndpointDevice, Entry, ErrorKind,
    GetResult, ListResult, MpRuntime, PingResult, PutResult, RemoveResult, Request, Response,
    ResponseBody, StreamFrame, StreamFrameKind, StreamFrames, StreamOpenResult, Transport,
    UartParity, UartSettings, WireError, BLOCK_BYTES, METHOD_BOARD_DESCRIBE, METHOD_FS_GET,
    METHOD_FS_LIST, METHOD_FS_PUT, METHOD_FS_REMOVE, METHOD_PING,
};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(hand_test_support::fixtures::control_link_fixtures().join(name))
        .expect("fixture is readable")
}

fn fixture_payload(name: &str) -> Vec<u8> {
    let frame = fixture(name);
    hand_control_link::cobs::decode(&frame[1..frame.len() - 1]).expect("body is COBS")
}

fn pinned_result() -> PingResult {
    PingResult {
        protocol: 1,
        firmware: "0.1.0+fixture".into(),
        hw_id: "DD8FF4B190955835".into(),
        uptime: 4_296_201_863,
        mp_runtime: MpRuntime { heartbeat: 4242 },
    }
}

fn pinned_describe() -> DescribeResult {
    DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".into(),
        channels: vec![
            ChannelDeclaration {
                channel: "serial:0".into(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 0,
                    vid: Some(6790),
                    pid: Some(21973),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "swd:0".into(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Board,
                    interface: 4,
                    vid: None,
                    pid: None,
                    serial: None,
                },
            },
        ],
    }
}

fn pinned_file() -> Vec<u8> {
    (0..8000).map(|index| (index % 256) as u8).collect()
}

fn pinned_entries() -> Vec<Entry> {
    vec![
        Entry {
            path: "/product/actions.py".into(),
            size: 8000,
        },
        Entry {
            path: "/product/alias".into(),
            size: 120,
        },
    ]
}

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

fn result_frame(id: u32, result: Value) -> Vec<u8> {
    frame::encode(&Response::result(id, result).encode()).expect("result fits")
}

fn pong_frame(id: u32) -> Vec<u8> {
    result_frame(id, pinned_result().to_value())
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
    .expect("error fits")
}

fn short_link<S>(stream: &S) -> Link<S>
where
    S: Read + Write + Clone,
{
    Link::with_budget(stream.clone(), Duration::from_millis(20))
}

fn read_frames(bytes: &[u8]) -> Vec<Result<Vec<u8>, frame::Error>> {
    let mut reader = FrameReader::new(Cursor::new(bytes));
    let mut frames = Vec::new();
    loop {
        match reader.next_frame() {
            Ok(Some(payload)) => frames.push(Ok(payload)),
            Ok(None) => return frames,
            Err(error) => frames.push(Err(error)),
        }
    }
}

struct BoardState {
    files: BTreeMap<String, Vec<u8>>,
    pending: Option<Pending>,
    answers: VecDeque<Vec<u8>>,
    written: Vec<u8>,
    requests: Vec<Request>,
    puts: usize,
    fail_put_at: Option<usize>,
    complete_early: bool,
    truncate_get: bool,
    offset_lie: bool,
    listing_capacity: usize,
    reverse_listing: bool,
    in_place: bool,
    awaiting: usize,
    max_awaiting: usize,
}

struct Pending {
    path: String,
    size: u64,
    data: Vec<u8>,
}

#[derive(Clone)]
struct Board {
    state: Arc<Mutex<BoardState>>,
}

impl Board {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(BoardState {
                files: BTreeMap::new(),
                pending: None,
                answers: VecDeque::new(),
                written: Vec::new(),
                requests: Vec::new(),
                puts: 0,
                fail_put_at: None,
                complete_early: false,
                truncate_get: false,
                offset_lie: false,
                listing_capacity: usize::MAX,
                reverse_listing: false,
                in_place: false,
                awaiting: 0,
                max_awaiting: 0,
            })),
        }
    }

    fn fail_put_at(&self, index: usize) {
        self.state.lock().unwrap().fail_put_at = Some(index);
    }

    fn complete_early(&self) {
        self.state.lock().unwrap().complete_early = true;
    }

    fn truncate_get(&self) {
        self.state.lock().unwrap().truncate_get = true;
    }

    fn misreport_next_offset(&self) {
        self.state.lock().unwrap().offset_lie = true;
    }

    fn listing_capacity(&self, entries: usize) {
        self.state.lock().unwrap().listing_capacity = entries;
    }

    fn reverse_listing(&self) {
        self.state.lock().unwrap().reverse_listing = true;
    }

    fn in_place(&self) {
        self.state.lock().unwrap().in_place = true;
    }

    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.state.lock().unwrap().files.get(path).cloned()
    }

    fn requests(&self) -> Vec<Request> {
        self.state.lock().unwrap().requests.clone()
    }

    fn max_awaiting(&self) -> usize {
        self.state.lock().unwrap().max_awaiting
    }
}

impl BoardState {
    fn answer(&mut self, request: &Request) -> Response {
        let id = request.id;
        match request.method.as_str() {
            METHOD_PING => Response::result(id, pinned_result().to_value()),
            METHOD_BOARD_DESCRIBE => Response::result(id, pinned_describe().to_value()),
            METHOD_FS_PUT => self.answer_put(id, request),
            METHOD_FS_GET => self.answer_get(id, request),
            METHOD_FS_LIST => self.answer_list(id, request),
            METHOD_FS_REMOVE => self.answer_remove(id, request),
            other => Response::error(
                id,
                WireError {
                    kind: ErrorKind::UnsupportedMethod,
                    message: format!("{other}: unsupported method"),
                },
            ),
        }
    }

    fn answer_put(&mut self, id: u32, request: &Request) -> Response {
        let index = self.puts;
        self.puts += 1;
        if self.fail_put_at == Some(index) {
            self.fail_put_at = None;
            return Response::error(
                id,
                WireError {
                    kind: ErrorKind::InvalidParams,
                    message: "put: the block was refused".into(),
                },
            );
        }

        let Some(params) = request.params.as_ref() else {
            return invalid(id, "put: `params` must be a map");
        };
        let (Some(path), Some(size), Some(offset), Some(data)) = (
            text_param(params, "path"),
            unsigned_param(params, "size"),
            unsigned_param(params, "offset"),
            bytes_param(params, "data"),
        ) else {
            return invalid(
                id,
                "put: `path`, `size`, `offset` and `data` must be present and well typed",
            );
        };
        if data.len() > BLOCK_BYTES {
            return invalid(id, "put: `data` exceeds one block");
        }
        if offset + data.len() as u64 > size {
            return invalid(id, "put: the block passes `size`");
        }

        if offset == 0 {
            if self.in_place {
                self.files.remove(&path);
            }
            self.pending = Some(Pending {
                path: path.clone(),
                size,
                data: Vec::new(),
            });
        }
        let queued = match self.pending.as_mut() {
            Some(pending)
                if pending.path == path
                    && pending.size == size
                    && pending.data.len() as u64 == offset =>
            {
                pending
            }
            _ => return invalid(id, "put: the block is out of order"),
        };
        queued.data.extend_from_slice(&data);
        let next_offset = queued.data.len() as u64;
        let complete = self.complete_early || next_offset == size;
        if next_offset == size {
            let pending = self.pending.take().expect("a transfer in progress");
            self.files.insert(pending.path, pending.data);
        }
        Response::result(
            id,
            PutResult {
                next_offset,
                complete,
            }
            .to_value(),
        )
    }

    fn answer_get(&mut self, id: u32, request: &Request) -> Response {
        let Some(params) = request.params.as_ref() else {
            return invalid(id, "get: `params` must be a map");
        };
        let (Some(path), Some(offset), Some(len)) = (
            text_param(params, "path"),
            unsigned_param(params, "offset"),
            unsigned_param(params, "len"),
        ) else {
            return invalid(
                id,
                "get: `path`, `offset` and `len` must be present and well typed",
            );
        };
        if len == 0 || len > BLOCK_BYTES as u64 {
            return invalid(id, format!("get: `len` must be 1 through {BLOCK_BYTES}"));
        }

        let Some(file) = self.files.get(&path) else {
            return Response::error(
                id,
                WireError {
                    kind: ErrorKind::PathUnknown,
                    message: format!("{path}: no such file"),
                },
            );
        };
        let size = file.len();
        let offset = offset as usize;
        if offset > size {
            return invalid(id, "get: `offset` is past the end of the file");
        }
        let mut data = file[offset..(offset + len as usize).min(size)].to_vec();
        if self.truncate_get && !data.is_empty() {
            data.pop();
        }
        let mut next_offset = (offset + data.len()) as u64;
        if self.offset_lie {
            next_offset += 1;
        }
        Response::result(
            id,
            GetResult {
                data,
                size: size as u64,
                next_offset,
            }
            .to_value(),
        )
    }

    fn answer_list(&mut self, id: u32, request: &Request) -> Response {
        let prefix = request
            .params
            .as_ref()
            .and_then(|params| match params.get("prefix") {
                Some(Value::Text(prefix)) => Some(prefix.clone()),
                _ => None,
            });
        let mut entries: Vec<Entry> = self
            .files
            .iter()
            .filter(|(path, _)| {
                prefix
                    .as_ref()
                    .is_none_or(|prefix| path.starts_with(prefix.as_str()))
            })
            .map(|(path, data)| Entry {
                path: path.clone(),
                size: data.len() as u64,
            })
            .collect();
        entries.truncate(self.listing_capacity);
        if self.reverse_listing {
            entries.reverse();
        }
        Response::result(id, ListResult { entries }.to_value())
    }

    fn answer_remove(&mut self, id: u32, request: &Request) -> Response {
        let Some(path) = request
            .params
            .as_ref()
            .and_then(|params| text_param(params, "path"))
        else {
            return invalid(id, "remove: `path` must be a text string");
        };
        self.files.remove(&path);
        Response::result(id, RemoveResult.to_value())
    }
}

impl Read for Board {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut state = self.state.lock().unwrap();
        let Some(chunk) = state.answers.pop_front() else {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "no answer"));
        };
        state.awaiting = 0;
        let length = chunk.len().min(buffer.len());
        buffer[..length].copy_from_slice(&chunk[..length]);
        if length < chunk.len() {
            state.answers.push_front(chunk[length..].to_vec());
        }
        Ok(length)
    }
}

impl Write for Board {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let mut state = self.state.lock().unwrap();
        state.written.extend_from_slice(buffer);
        for frame in take_frames(&mut state.written) {
            let payload = hand_control_link::cobs::decode(&frame[1..frame.len() - 1])
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
            let value = cbor::decode(&payload)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
            let request = Request::decode(&value)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;

            state.awaiting += 1;
            state.max_awaiting = state.max_awaiting.max(state.awaiting);
            let answer = state.answer(&request);
            state.requests.push(request);
            state
                .answers
                .push_back(frame::encode(&answer.encode()).expect("an answer fits one frame"));
        }
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn take_frames(pending: &mut Vec<u8>) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    while let Some(start) = pending.iter().position(|&byte| byte == 0) {
        let Some(close) = pending[start + 1..].iter().position(|&byte| byte == 0) else {
            break;
        };
        let end = start + 1 + close;
        frames.push(pending[start..=end].to_vec());
        pending.drain(..=end);
    }
    frames
}

fn invalid(id: u32, message: impl Into<String>) -> Response {
    Response::error(
        id,
        WireError {
            kind: ErrorKind::InvalidParams,
            message: message.into(),
        },
    )
}

fn text_param(params: &Value, key: &str) -> Option<String> {
    match params.get(key) {
        Some(Value::Text(text)) => Some(text.clone()),
        _ => None,
    }
}

fn unsigned_param(params: &Value, key: &str) -> Option<u64> {
    match params.get(key) {
        Some(Value::Int(number)) if *number >= 0 => u64::try_from(*number).ok(),
        _ => None,
    }
}

fn bytes_param(params: &Value, key: &str) -> Option<Vec<u8>> {
    match params.get(key) {
        Some(Value::Bytes(bytes)) => Some(bytes.clone()),
        _ => None,
    }
}

fn unsigned_of(value: Option<&Value>) -> u64 {
    match value {
        Some(Value::Int(number)) if *number >= 0 => *number as u64,
        other => panic!("an unsigned member, got {other:?}"),
    }
}

fn bytes_of(value: Option<&Value>) -> Vec<u8> {
    match value {
        Some(Value::Bytes(bytes)) => bytes.clone(),
        other => panic!("a byte string, got {other:?}"),
    }
}

fn params_of(request: &Request) -> &Value {
    request.params.as_ref().expect("the request carries params")
}

fn request_params(entries: Vec<(&str, Value)>) -> Option<Value> {
    if entries.is_empty() {
        return None;
    }
    Some(Value::Map(
        entries
            .into_iter()
            .map(|(key, value)| (Value::Text(key.to_string()), value))
            .collect(),
    ))
}

fn put_params(path: &str, size: u64, offset: u64, data: &[u8]) -> Option<Value> {
    request_params(vec![
        ("path", Value::Text(path.to_string())),
        ("size", Value::Int(i128::from(size))),
        ("offset", Value::Int(i128::from(offset))),
        ("data", Value::Bytes(data.to_vec())),
    ])
}

fn get_params(path: &str, offset: i128, len: i128) -> Option<Value> {
    request_params(vec![
        ("path", Value::Text(path.to_string())),
        ("offset", Value::Int(offset)),
        ("len", Value::Int(len)),
    ])
}

fn wire_kind(result: Result<Value, LinkError>) -> ErrorKind {
    match result {
        Err(LinkError::Wire(wire)) => wire.kind,
        other => panic!("expected a wire error, got {other:?}"),
    }
}

/// One row per canonical request vector: the pinned request must encode to
/// exactly the fixture's bytes, delimiters included.
#[test]
fn canonical_request_vectors_encode_from_their_pinned_values() {
    let file = pinned_file();
    for (case, request, name) in [
        ("ping.req.bin", Request::ping(1), "ping.req.bin"),
        (
            "describe.req.bin",
            Request::board_describe(1),
            "describe.req.bin",
        ),
        (
            "put.req.bin",
            Request::fs_put(1, "/product/actions.py", 8000, 0, &file[..BLOCK_BYTES]),
            "put.req.bin",
        ),
        (
            "get.req.bin",
            Request::fs_get(2, "/product/actions.py", 4096, 3904),
            "get.req.bin",
        ),
        ("list.req.bin", Request::fs_list(3, None), "list.req.bin"),
        (
            "remove.req.bin",
            Request::fs_remove(4, "/product/actions.py"),
            "remove.req.bin",
        ),
        (
            "stream-open.req.bin",
            Request::stream_open(2, 0),
            "stream-open.req.bin",
        ),
        (
            "stream-configure.req.bin",
            Request::stream_configure(
                3,
                0,
                &UartSettings {
                    baud_rate: 115_200,
                    data_bits: 8,
                    parity: UartParity::None,
                    stop_bits: 1,
                },
            ),
            "stream-configure.req.bin",
        ),
    ] {
        let encoded = frame::encode(&request.encode()).expect("the request fits one frame");
        assert_eq!(encoded, fixture(name), "case {case}: the canonical bytes");
    }

    let encoded = fixture("put.req.bin");
    assert!(
        encoded.len() <= MAX_FRAME_BYTES,
        "case put.req.bin: {} bytes exceeds the frame limit",
        encoded.len()
    );
    let payload = fixture_payload("put.req.bin");
    let value = cbor::decode(&payload).expect("the request payload decodes");
    let params = value.get("params").expect("params member");
    let Some(Value::Bytes(data)) = params.get("data") else {
        panic!("case put.req.bin: `data` is a byte string");
    };
    assert_eq!(
        data.len(),
        BLOCK_BYTES,
        "case put.req.bin: the `data` member carries one block"
    );
    assert_eq!(
        data.as_slice(),
        &pinned_file()[..BLOCK_BYTES],
        "case put.req.bin: the bytes are the pinned file's first block"
    );
}

/// One row per canonical result vector: the pinned response must encode to the
/// fixture's bytes, and the vector's result member must decode to that value.
#[test]
fn canonical_result_vectors_encode_and_decode_from_their_pinned_values() {
    let put = PutResult {
        next_offset: 4096,
        complete: false,
    };
    let get = GetResult {
        data: pinned_file()[BLOCK_BYTES..].to_vec(),
        size: 8000,
        next_offset: 8000,
    };
    let listing = ListResult {
        entries: pinned_entries(),
    };
    for (case, response, name, expected_len) in [
        (
            "pong.res.bin",
            Response::result(1, pinned_result().to_value()),
            "pong.res.bin",
            Some(113),
        ),
        (
            "describe.res.bin",
            Response::result(1, pinned_describe().to_value()),
            "describe.res.bin",
            None,
        ),
        (
            "put.res.bin",
            Response::result(1, put.to_value()),
            "put.res.bin",
            None,
        ),
        (
            "get.res.bin",
            Response::result(2, get.to_value()),
            "get.res.bin",
            None,
        ),
        (
            "list.res.bin",
            Response::result(3, listing.to_value()),
            "list.res.bin",
            None,
        ),
        (
            "remove.res.bin",
            Response::result(4, RemoveResult.to_value()),
            "remove.res.bin",
            None,
        ),
        (
            "stream-open.res.bin",
            Response::result(
                2,
                StreamOpenResult {
                    transport: Transport::Uart,
                    frames: StreamFrames::Bytes,
                }
                .to_value(),
            ),
            "stream-open.res.bin",
            Some(44),
        ),
        (
            "stream-configure.res.bin",
            Response::result(3, Value::Map(vec![])),
            "stream-configure.res.bin",
            None,
        ),
    ] {
        let encoded = frame::encode(&response.encode()).expect("the response fits one frame");
        if let Some(expected) = expected_len {
            assert_eq!(encoded.len(), expected, "case {case}: the frame length");
        }
        assert_eq!(encoded, fixture(name), "case {case}: the canonical bytes");
    }

    let result_member = |name: &str| {
        let payload = fixture_payload(name);
        let value = cbor::decode(&payload).expect("the result payload decodes");
        value.get("result").expect("result member").clone()
    };
    assert_eq!(
        DescribeResult::decode(&result_member("describe.res.bin")),
        Ok(pinned_describe()),
        "case describe.res.bin: the result member decodes"
    );
    assert_eq!(
        PutResult::decode(&result_member("put.res.bin")),
        Ok(put),
        "case put.res.bin: the result member decodes"
    );
    assert_eq!(
        GetResult::decode(&result_member("get.res.bin")),
        Ok(get),
        "case get.res.bin: the result member decodes"
    );
    assert_eq!(
        ListResult::decode(&result_member("list.res.bin")),
        Ok(listing),
        "case list.res.bin: the result member decodes"
    );
    assert_eq!(
        StreamOpenResult::decode(&result_member("stream-open.res.bin")),
        Ok(StreamOpenResult {
            transport: Transport::Uart,
            frames: StreamFrames::Bytes,
        }),
        "case stream-open.res.bin: the result member decodes"
    );
}

/// The canonical stream frame vector is exactly the bytes a `stream.data` frame
/// encodes to, and it routes as a stream frame, not as a response: no `id`, so
/// it can never complete a request.
#[test]
fn the_stream_data_frame_vector_encodes_and_routes_by_its_stream_member() {
    let pinned = StreamFrame {
        stream: 0,
        kind: StreamFrameKind::Data,
        data: b"abc".to_vec(),
    };
    let encoded =
        frame::encode(&cbor::encode(&pinned.to_value())).expect("the frame fits one frame");
    assert_eq!(encoded, fixture("stream-data.bin"), "the canonical bytes");

    let payload = fixture_payload("stream-data.bin");
    let value = cbor::decode(&payload).expect("the frame payload decodes");
    assert_eq!(
        StreamFrame::decode(&value),
        Some(pinned),
        "the payload decodes to the stream frame"
    );
    match Response::decode(&value) {
        Ok(Decoded::Stream(frame)) => {
            assert_eq!(frame.stream, 0, "the frame names its stream");
            assert_eq!(frame.data, b"abc".to_vec(), "the frame carries the bytes");
        }
        other => panic!("expected a routed stream frame, got {other:?}"),
    }
    assert_eq!(value.get("id"), None, "the frame carries no `id`");
}

/// The two canonical error vectors decode to the board failure they pin, and the
/// `path-invalid` one is also reproducible from its pinned values.
#[test]
fn canonical_error_vectors_decode_to_the_board_failure() {
    let path_invalid = Response::error(
        5,
        WireError {
            kind: ErrorKind::PathInvalid,
            message: "path: /product//alias has an empty segment".into(),
        },
    );
    for (case, name, pinned, id, kind, message) in [
        (
            "error.res.bin",
            "error.res.bin",
            None,
            1_u32,
            ErrorKind::InvalidParams,
            "params: expected a map",
        ),
        (
            "path-invalid.res.bin",
            "path-invalid.res.bin",
            Some(path_invalid),
            5,
            ErrorKind::PathInvalid,
            "path: /product//alias has an empty segment",
        ),
    ] {
        if let Some(response) = pinned {
            let encoded = frame::encode(&response.encode()).expect("the error fits");
            assert_eq!(encoded, fixture(name), "case {case}: the canonical bytes");
        }
        let payload = fixture_payload(name);
        let value = cbor::decode(&payload).expect("the error payload decodes");
        let decoded = Response::decode(&value).expect("response decodes");
        let Decoded::Response(response) = decoded else {
            panic!("case {case}: the vector carries an addressed response");
        };
        assert_eq!(response.id, id, "case {case}: the correlated id");
        let ResponseBody::Error(error) = response.body else {
            panic!("case {case}: the vector carries an error");
        };
        assert_eq!(error.kind, kind, "case {case}: the board's kind");
        assert_eq!(error.message, message, "case {case}: the board's message");
    }
}

/// The negative vector is only decoded, and its indefinite-length `method` is
/// outside the permitted subset.
#[test]
fn the_negative_vector_is_a_malformed_frame() {
    let payload = fixture_payload("invalid-indefinite.bin");
    assert!(cbor::decode(&payload).is_err());
}

/// One row per stream shape: every frame is delivered in order, an empty frame
/// delivers nothing, and a frame fault is reported once before the reader
/// resynchronises on the next delimiter.
#[test]
fn the_frame_reader_reports_by_case() {
    #[derive(Debug)]
    enum Expect {
        Payload(Vec<u8>),
        Oversized,
        Cobs,
    }

    let mut two = pong_frame(1);
    two.extend_from_slice(&pong_frame(2));
    let mut empty = vec![0x00, 0x00];
    empty.extend_from_slice(&pong_frame(1));
    let mut oversized = vec![0x00];
    oversized.extend(std::iter::repeat_n(0x01, MAX_BODY_BYTES + 1));
    oversized.push(0x00);
    oversized.extend_from_slice(&pong_frame(1));
    let mut bad_cobs = vec![0x00, 0x05, 0x01, 0x00];
    bad_cobs.extend_from_slice(&pong_frame(1));

    for (case, stream, expected) in [
        (
            "two frames in one read",
            two,
            vec![
                Expect::Payload(fixture_payload("pong.res.bin")),
                Expect::Payload(Response::result(2, pinned_result().to_value()).encode()),
            ],
        ),
        (
            "an empty frame is ignored",
            empty,
            vec![Expect::Payload(
                Response::result(1, pinned_result().to_value()).encode(),
            )],
        ),
        (
            "an oversized frame",
            oversized,
            vec![
                Expect::Oversized,
                Expect::Payload(Response::result(1, pinned_result().to_value()).encode()),
            ],
        ),
        (
            "a bad COBS frame",
            bad_cobs,
            vec![
                Expect::Cobs,
                Expect::Payload(Response::result(1, pinned_result().to_value()).encode()),
            ],
        ),
    ] {
        let frames = read_frames(&stream);
        assert_eq!(
            frames.len(),
            expected.len(),
            "case {case}: the number of frames"
        );
        for (index, (frame, expected)) in frames.into_iter().zip(expected).enumerate() {
            match (expected, frame) {
                (Expect::Payload(payload), Ok(body)) => assert_eq!(
                    body,
                    payload,
                    "case {case}, frame {}: the delivered payload",
                    index + 1
                ),
                (Expect::Oversized, Err(frame::Error::Oversized)) => {}
                (Expect::Cobs, Err(frame::Error::Cobs(_))) => {}
                (expected, other) => panic!(
                    "case {case}, frame {}: expected {expected:?}, got {other:?}",
                    index + 1
                ),
            }
        }
    }
}

/// A missed budget leaves the link usable, and an answer to the abandoned
/// request is discarded and counted instead of completing the next request.
#[test]
fn a_timeout_leaves_the_link_usable_and_a_late_answer_is_counted() {
    for (case, late) in [("a silent peer", false), ("a late answer", true)] {
        let channel = Channel::new();
        let mut link = short_link(&channel);
        assert!(
            matches!(link.request("ping", None), Err(LinkError::Timeout(_))),
            "case {case}: the exchange misses its budget"
        );
        if late {
            channel.push(&pong_frame(1));
        }
        channel.push(&pong_frame(2));
        assert!(
            link.request("ping", None).is_ok(),
            "case {case}: the next request is exchanged normally"
        );
        let expected = if late {
            Counters {
                ignored: 0,
                stale: 1,
            }
        } else {
            Counters {
                ignored: 0,
                stale: 0,
            }
        };
        assert_eq!(
            link.counters(),
            expected,
            "case {case}: the frames the link discarded and counted"
        );
    }
}

/// A board failure and a payload outside the permitted subset are reported as
/// their own errors, and the link exchanges the next request normally.
#[test]
fn a_wire_error_or_a_malformed_frame_leaves_the_link_usable() {
    #[derive(Debug)]
    enum Expect {
        Wire(ErrorKind, &'static str),
        MalformedFrame,
    }

    for (case, staged, expected) in [
        (
            "the board's error answer",
            vec![error_frame(
                1,
                ErrorKind::InvalidParams,
                "params: expected a map",
            )],
            Expect::Wire(ErrorKind::InvalidParams, "params: expected a map"),
        ),
        (
            "the negative vector",
            vec![fixture("invalid-indefinite.bin")],
            Expect::MalformedFrame,
        ),
    ] {
        let channel = Channel::new();
        for frame in staged {
            channel.push(&frame);
        }
        let mut link = short_link(&channel);
        match (expected, link.request("ping", None)) {
            (Expect::Wire(kind, message), Err(LinkError::Wire(error))) => {
                assert_eq!(error.kind, kind, "case {case}: the board's kind");
                assert_eq!(
                    error.message, message,
                    "case {case}: the board's message survives"
                );
            }
            (Expect::MalformedFrame, Err(LinkError::MalformedFrame(_))) => {}
            (expected, other) => panic!("case {case}: expected {expected:?}, got {other:?}"),
        }
        channel.push(&pong_frame(2));
        assert!(
            link.request("ping", None).is_ok(),
            "case {case}: the next request is exchanged normally"
        );
        assert!(
            !channel.written().is_empty(),
            "case {case}: the request reached the board"
        );
    }
}

/// A frame that arrives in two reads is delivered as one message.
#[test]
fn half_frame_completed_by_a_second_read_delivers_one_message() {
    let channel = Channel::new();
    let answer = pong_frame(1);
    channel.push(&answer[..answer.len() / 2]);
    channel.push(&answer[answer.len() / 2..]);
    let mut link = short_link(&channel);

    let result = link.request("ping", None).expect("split frame completes");
    assert_eq!(result, pinned_result().to_value());
}

/// A file uploaded in blocks reads back byte for byte, and the requests carry
/// the block offsets and lengths the method defines - including the one
/// zero-length block of a blank file.
#[test]
fn a_file_round_trips_in_blocks_by_case() {
    let multi: Vec<u8> = (0..8000).map(|index| (index % 251) as u8).collect();
    for (case, path, data, expected_offsets, expected_lengths) in [
        (
            "a multi-block file",
            "/product/actions.py",
            multi.clone(),
            vec![0_u64, 4096],
            vec![BLOCK_BYTES, 8000 - BLOCK_BYTES],
        ),
        (
            "a blank file",
            "/product/empty",
            Vec::new(),
            vec![0],
            vec![0],
        ),
    ] {
        let board = Board::new();
        let mut link = short_link(&board);
        link.put_file(path, &data).expect("upload");
        assert_eq!(
            board.file(path).as_deref(),
            Some(data.as_slice()),
            "case {case}: the board holds the bytes"
        );
        assert_eq!(
            link.get_file(path).expect("read back"),
            data,
            "case {case}: the file reads back"
        );

        let requests = board.requests();
        let puts: Vec<&Request> = requests
            .iter()
            .filter(|request| request.method == METHOD_FS_PUT)
            .collect();
        assert_eq!(
            puts.len(),
            expected_offsets.len(),
            "case {case}: the block count"
        );
        let offsets: Vec<u64> = puts
            .iter()
            .map(|request| unsigned_of(params_of(request).get("offset")))
            .collect();
        assert_eq!(offsets, expected_offsets, "case {case}: the block offsets");
        let lengths: Vec<usize> = puts
            .iter()
            .map(|request| bytes_of(params_of(request).get("data")).len())
            .collect();
        assert_eq!(lengths, expected_lengths, "case {case}: the block lengths");
    }
}

/// The link checks the grammar before it sends, so a refused path costs no
/// request; a listing prefix is a byte prefix, not a path, so it is not checked.
#[test]
fn the_link_validates_a_path_before_sending() {
    enum Call {
        Put(&'static str),
        Get(&'static str),
        Remove(&'static str),
    }

    for (case, call) in [
        ("fs.put", Call::Put("/product/")),
        ("fs.get", Call::Get("product/actions.py")),
        ("fs.remove", Call::Remove("/product/")),
    ] {
        let board = Board::new();
        let mut link = short_link(&board);
        let result = match call {
            Call::Put(path) => link.put_file(path, b"x"),
            Call::Get(path) => link.get_file(path).map(|_| ()),
            Call::Remove(path) => link.remove(path),
        };
        assert!(
            matches!(result, Err(LinkError::PathInvalid(_))),
            "case {case}: the grammar refuses the path"
        );
        assert!(
            board.requests().is_empty(),
            "case {case}: nothing reached the board"
        );
    }

    let board = Board::new();
    let mut link = short_link(&board);
    assert_eq!(
        link.list(Some("/product/")).expect("listing"),
        Vec::new(),
        "case fs.list: a slash-terminated prefix is accepted"
    );
}

/// One row per `fs.put` rule the board enforces: the offending block is refused
/// as `invalid-params`, whatever preceded it in the transfer.
#[test]
fn put_block_rules_refuse_by_case() {
    for (case, staged, refused) in [
        (
            "a block out of order",
            vec![],
            put_params("/product/actions.py", 8000, 4096, &[0x11; 100]),
        ),
        (
            "a block larger than one block",
            vec![],
            put_params("/product/actions.py", 8192, 0, &vec![0x66; BLOCK_BYTES + 1]),
        ),
        (
            "a block that passes the declared size",
            vec![],
            put_params("/product/actions.py", 50, 0, &[0x77; 100]),
        ),
        (
            "a size change mid-transfer",
            vec![put_params(
                "/product/actions.py",
                8000,
                0,
                &vec![0x11; BLOCK_BYTES],
            )],
            put_params(
                "/product/actions.py",
                5000,
                BLOCK_BYTES as u64,
                &[0x22; 100],
            ),
        ),
    ] {
        let board = Board::new();
        let mut link = short_link(&board);
        for accepted in staged {
            link.request(METHOD_FS_PUT, accepted)
                .expect("the staged block is accepted");
        }
        assert_eq!(
            wire_kind(link.request(METHOD_FS_PUT, refused)),
            ErrorKind::InvalidParams,
            "case {case}: the block is refused as invalid-params"
        );
    }
}

/// One row per `fs.get` rule the board enforces: the read is refused as
/// `invalid-params`, whether the offset or the length is at fault.
#[test]
fn get_block_rules_refuse_by_case() {
    for (case, offset, len) in [
        ("an offset past the end", 7_i128, 1_i128),
        (
            "a length longer than one block",
            0,
            (BLOCK_BYTES + 1) as i128,
        ),
        ("a zero length", 0, 0),
        ("a negative offset", -1, 1),
    ] {
        let board = Board::new();
        let mut link = short_link(&board);
        link.put_file("/product/actions.py", b"script")
            .expect("upload");

        assert_eq!(
            wire_kind(link.request(
                METHOD_FS_GET,
                get_params("/product/actions.py", offset, len)
            )),
            ErrorKind::InvalidParams,
            "case {case}: the read is refused as invalid-params"
        );
    }
}

/// One row per listing rule: a listing carries only the entries one frame can
/// hold, a prefix filters by bytes, and the board's path order is kept.
#[test]
fn a_listing_reports_what_the_board_carries() {
    enum Setup {
        Plain,
        OneEntry,
        Reversed,
    }

    for (case, setup, files, prefix, expected) in [
        (
            "a listing carries what one frame holds",
            Setup::OneEntry,
            vec![
                ("/product/actions.py", &b"script"[..]),
                ("/product/alias", &b"name"[..]),
            ],
            None,
            vec![("/product/actions.py", 6_u64)],
        ),
        (
            "a prefix filters by bytes",
            Setup::Plain,
            vec![
                ("/product/actions.py", &b"script"[..]),
                ("/board/alias", &b"name"[..]),
            ],
            Some("/product/"),
            vec![("/product/actions.py", 6)],
        ),
        (
            "the board's order is kept",
            Setup::Reversed,
            vec![
                ("/product/actions.py", &b"script"[..]),
                ("/product/alias", &b"name"[..]),
            ],
            None,
            vec![("/product/alias", 4), ("/product/actions.py", 6)],
        ),
    ] {
        let board = Board::new();
        match setup {
            Setup::Plain => {}
            Setup::OneEntry => board.listing_capacity(1),
            Setup::Reversed => board.reverse_listing(),
        }
        let mut link = short_link(&board);
        for (path, data) in files {
            link.put_file(path, data).expect("upload");
        }
        let entries = link.list(prefix).expect("listing");
        let rows: Vec<(&str, u64)> = entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.size))
            .collect();
        assert_eq!(rows, expected, "case {case}: the listing");
    }
}

/// One row per reply that contradicts the contract: the client reports a
/// contract failure naming the member at fault, because caller input cannot
/// cause it.
#[test]
fn a_reply_that_contradicts_the_board_contract_is_refused() {
    enum Setup {
        ShortGet,
        OffsetLie,
        CompleteEarly,
    }

    enum Call {
        Get,
        Put,
    }

    for (case, setup, call, fragment, publishes_nothing) in [
        (
            "a read that stops short of size",
            Setup::ShortGet,
            Call::Get,
            "short",
            false,
        ),
        (
            "a next_offset that does not follow the bytes",
            Setup::OffsetLie,
            Call::Get,
            "next_offset",
            false,
        ),
        (
            "complete before the whole file",
            Setup::CompleteEarly,
            Call::Put,
            "complete",
            true,
        ),
    ] {
        let board = Board::new();
        match setup {
            Setup::ShortGet => board.truncate_get(),
            Setup::OffsetLie => board.misreport_next_offset(),
            Setup::CompleteEarly => board.complete_early(),
        }
        let mut link = short_link(&board);
        let result = match call {
            Call::Get => {
                link.put_file("/product/actions.py", b"script")
                    .expect("upload");
                link.get_file("/product/actions.py").map(|_| ())
            }
            Call::Put => link.put_file("/product/actions.py", &vec![0x88; 8000]),
        };
        match result {
            Err(LinkError::Contract(message)) => assert!(
                message.contains(fragment),
                "case {case}: the refusal names `{fragment}`: {message}"
            ),
            other => panic!("case {case}: expected a contract failure, got {other:?}"),
        }
        if publishes_nothing {
            assert_eq!(
                board.file("/product/actions.py"),
                None,
                "case {case}: a reply that lies about `complete` publishes nothing"
            );
        }
    }
}

/// A read of a path that holds no published file answers `path-unknown`,
/// whether the path never held one or its file was removed; removing a path
/// that holds nothing succeeds.
#[test]
fn an_absent_file_answers_path_unknown() {
    for (case, path, uploaded) in [
        ("a path that never held a file", "/product/none", false),
        ("a removed file", "/product/actions.py", true),
    ] {
        let board = Board::new();
        let mut link = short_link(&board);
        if uploaded {
            link.put_file(path, b"script").expect("upload");
            link.remove(path).expect("remove a published file");
            assert_eq!(
                board.file(path),
                None,
                "case {case}: the file is no longer on the board"
            );
            link.remove(path)
                .expect("removing a path that holds nothing succeeds");
        }
        assert!(
            matches!(link.get_file(path), Err(LinkError::Wire(wire)) if wire.kind == ErrorKind::PathUnknown),
            "case {case}: the read answers path-unknown"
        );
    }
}

/// A method outside the version-1 set is refused, `diag` included.
#[test]
fn a_method_outside_the_set_is_refused() {
    for method in ["fs.chmod", "diag"] {
        let board = Board::new();
        let mut link = short_link(&board);
        assert_eq!(
            wire_kind(link.request(method, None)),
            ErrorKind::UnsupportedMethod,
            "case {method:?}: the method is refused as unsupported"
        );
    }
}

/// A transfer that has not received its last block publishes nothing: the path
/// is neither readable nor listed, and an already published file is untouched.
#[test]
fn an_incomplete_transfer_is_invisible() {
    let published_path = "/product/actions.py";
    for (case, published, pending, blocks) in [
        ("two of three blocks", false, published_path, 2_usize),
        ("a second file mid-transfer", true, "/product/pending.py", 1),
    ] {
        let board = Board::new();
        let mut link = short_link(&board);
        if published {
            link.put_file(published_path, b"script")
                .expect("publish a file");
        }
        for index in 0..blocks {
            let params = put_params(
                pending,
                9000,
                (index * BLOCK_BYTES) as u64,
                &vec![0x33; BLOCK_BYTES],
            );
            let result = link
                .request(METHOD_FS_PUT, params)
                .expect("the block is accepted");
            let answer = PutResult::decode(&result).expect("a put result");
            assert!(
                !answer.complete,
                "case {case}: block {} cannot complete 9000 bytes",
                index + 1
            );
        }

        assert_eq!(
            wire_kind(link.request(METHOD_FS_GET, get_params(pending, 0, 10))),
            ErrorKind::PathUnknown,
            "case {case}: the staged path is not readable"
        );
        let paths: Vec<String> = link
            .list(None)
            .expect("listing")
            .into_iter()
            .map(|entry| entry.path)
            .collect();
        if published {
            assert_eq!(
                paths,
                vec![published_path.to_owned()],
                "case {case}: only the published file is listed"
            );
        } else {
            assert!(paths.is_empty(), "case {case}: nothing is listed");
        }
    }
}

/// Dropping a link part-way through a transfer is the host detaching. On a board
/// that keeps the old file until the rewrite completes, the previously published
/// bytes and their listing are unchanged; on a board that writes in place the
/// path is left unknown and nothing is listed.
#[test]
fn a_detaching_host_publishes_nothing_new() {
    let path = "/product/actions.py";
    for (case, in_place) in [
        ("a board that keeps the old file", false),
        ("a board that writes in place", true),
    ] {
        let board = Board::new();
        if in_place {
            board.in_place();
        }
        {
            let mut link = short_link(&board);
            link.put_file(path, b"old").expect("publish the old bytes");
            let staged = put_params(path, 8000, 0, &vec![0x44; BLOCK_BYTES]);
            link.request(METHOD_FS_PUT, staged)
                .expect("the first block is accepted");
        }

        let mut link = short_link(&board);
        if in_place {
            assert_eq!(
                wire_kind(link.request(METHOD_FS_GET, get_params(path, 0, 10))),
                ErrorKind::PathUnknown,
                "case {case}: in-place writing lost the previous bytes when the rewrite started"
            );
            assert!(
                link.list(None).expect("listing").is_empty(),
                "case {case}: an incomplete rewrite publishes nothing"
            );
        } else {
            assert_eq!(
                link.get_file(path).expect("read back"),
                b"old".as_slice(),
                "case {case}: the previously published bytes are unchanged"
            );
            assert_eq!(
                link.list(None).expect("listing"),
                vec![Entry {
                    path: path.into(),
                    size: 3,
                }],
                "case {case}: the published entry is unchanged"
            );
        }
    }
}

#[test]
fn starting_over_discards_the_incomplete_transfer() {
    let board = Board::new();
    let mut link = short_link(&board);
    let path = "/product/actions.py";

    let started = put_params(path, 8000, 0, &vec![0x41; BLOCK_BYTES]);
    link.request(METHOD_FS_PUT, started)
        .expect("the first block is accepted");

    link.put_file(path, b"bbbb")
        .expect("the restarted transfer completes");
    assert_eq!(link.get_file(path).expect("read back"), b"bbbb".as_slice());
}

/// A refused block ends its transfer without ending the session: the link keeps
/// working, ids rise by one and are never reused, and only one request is
/// outstanding at a time.
#[test]
fn transfer_keeps_the_session() {
    let board = Board::new();
    board.fail_put_at(2);
    let mut link = short_link(&board);
    let data = vec![0x42; 9000];

    let failure = link
        .put_file("/product/actions.py", &data)
        .expect_err("the third block is refused");
    assert!(matches!(
        failure,
        LinkError::Wire(wire) if wire.kind == ErrorKind::InvalidParams
    ));
    assert_eq!(
        board.file("/product/actions.py"),
        None,
        "an abandoned transfer publishes nothing"
    );

    link.put_file("/product/alias", &data[..100])
        .expect("the same link keeps working");
    assert_eq!(
        link.get_file("/product/alias").expect("read back"),
        &data[..100]
    );

    let requests = board.requests();
    let ids: Vec<u32> = requests.iter().map(|request| request.id).collect();
    assert_eq!(
        ids,
        (1..=ids.len() as u32).collect::<Vec<_>>(),
        "ids rise by one and are never reused"
    );
    assert_eq!(
        board.max_awaiting(),
        1,
        "one request is outstanding at a time"
    );
}
