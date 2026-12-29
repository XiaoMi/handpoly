use crate::cbor::{self, Value};

pub const METHOD_PING: &str = "ping";

pub const METHOD_BOARD_DESCRIBE: &str = "board.describe";

pub const METHOD_FS_PUT: &str = "fs.put";

pub const METHOD_FS_GET: &str = "fs.get";

pub const METHOD_FS_LIST: &str = "fs.list";

pub const METHOD_FS_REMOVE: &str = "fs.remove";

pub const METHOD_STREAM_OPEN: &str = "stream.open";

pub const METHOD_STREAM_CLOSE: &str = "stream.close";

pub const METHOD_STREAM_CONFIGURE: &str = "stream.configure";

pub const METHOD_STREAM_WRITE: &str = "stream.write";

pub const FRAME_STREAM_DATA: &str = "stream.data";

pub const FRAME_STREAM_RECORD: &str = "stream.record";

pub const BLOCK_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    UnsupportedMethod,
    InvalidParams,
    MalformedFrame,
    PathInvalid,
    PathUnknown,
    StoreFull,
}

impl ErrorKind {
    pub const ALL: [ErrorKind; 6] = [
        ErrorKind::UnsupportedMethod,
        ErrorKind::InvalidParams,
        ErrorKind::MalformedFrame,
        ErrorKind::PathInvalid,
        ErrorKind::PathUnknown,
        ErrorKind::StoreFull,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::UnsupportedMethod => "unsupported-method",
            ErrorKind::InvalidParams => "invalid-params",
            ErrorKind::MalformedFrame => "malformed-frame",
            ErrorKind::PathInvalid => "path-invalid",
            ErrorKind::PathUnknown => "path-unknown",
            ErrorKind::StoreFull => "store-full",
        }
    }

    pub fn from_wire(text: &str) -> Option<Self> {
        match text {
            "unsupported-method" => Some(ErrorKind::UnsupportedMethod),
            "invalid-params" => Some(ErrorKind::InvalidParams),
            "malformed-frame" => Some(ErrorKind::MalformedFrame),
            "path-invalid" => Some(ErrorKind::PathInvalid),
            "path-unknown" => Some(ErrorKind::PathUnknown),
            "store-full" => Some(ErrorKind::StoreFull),
            _ => None,
        }
    }
}

impl std::fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    Malformed(&'static str),
    InvalidParams(String),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Malformed(message) => f.write_str(message),
            DecodeError::InvalidParams(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for DecodeError {}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub id: u32,
    pub method: String,
    pub params: Option<Value>,
}

impl Request {
    pub fn ping(id: u32) -> Self {
        Self {
            id,
            method: METHOD_PING.to_string(),
            params: None,
        }
    }

    pub fn board_describe(id: u32) -> Self {
        Self {
            id,
            method: METHOD_BOARD_DESCRIBE.to_string(),
            params: None,
        }
    }

    pub fn fs_put(id: u32, path: &str, size: u64, offset: u64, data: &[u8]) -> Self {
        Self {
            id,
            method: METHOD_FS_PUT.to_string(),
            params: Some(Value::Map(vec![
                (Value::Text("path".into()), Value::Text(path.to_string())),
                (Value::Text("size".into()), Value::Int(i128::from(size))),
                (Value::Text("offset".into()), Value::Int(i128::from(offset))),
                (Value::Text("data".into()), Value::Bytes(data.to_vec())),
            ])),
        }
    }

    pub fn fs_get(id: u32, path: &str, offset: u64, len: u64) -> Self {
        Self {
            id,
            method: METHOD_FS_GET.to_string(),
            params: Some(Value::Map(vec![
                (Value::Text("path".into()), Value::Text(path.to_string())),
                (Value::Text("offset".into()), Value::Int(i128::from(offset))),
                (Value::Text("len".into()), Value::Int(i128::from(len))),
            ])),
        }
    }

    pub fn fs_list(id: u32, prefix: Option<&str>) -> Self {
        Self {
            id,
            method: METHOD_FS_LIST.to_string(),
            params: prefix.map(|prefix| {
                Value::Map(vec![(
                    Value::Text("prefix".into()),
                    Value::Text(prefix.to_string()),
                )])
            }),
        }
    }

    pub fn fs_remove(id: u32, path: &str) -> Self {
        Self {
            id,
            method: METHOD_FS_REMOVE.to_string(),
            params: Some(Value::Map(vec![(
                Value::Text("path".into()),
                Value::Text(path.to_string()),
            )])),
        }
    }

    pub fn stream_open(id: u32, stream: u16) -> Self {
        Self {
            id,
            method: METHOD_STREAM_OPEN.to_string(),
            params: Some(Value::Map(vec![(
                Value::Text("stream".into()),
                Value::Int(i128::from(stream)),
            )])),
        }
    }

    pub fn stream_close(id: u32, stream: u16) -> Self {
        Self {
            id,
            method: METHOD_STREAM_CLOSE.to_string(),
            params: Some(Value::Map(vec![(
                Value::Text("stream".into()),
                Value::Int(i128::from(stream)),
            )])),
        }
    }

    pub fn stream_configure(id: u32, stream: u16, settings: &UartSettings) -> Self {
        Self {
            id,
            method: METHOD_STREAM_CONFIGURE.to_string(),
            params: Some(settings.to_params(stream)),
        }
    }

    pub fn stream_write(id: u32, stream: u16, data: &[u8]) -> Self {
        Self {
            id,
            method: METHOD_STREAM_WRITE.to_string(),
            params: Some(Value::Map(vec![
                (Value::Text("stream".into()), Value::Int(i128::from(stream))),
                (Value::Text("data".into()), Value::Bytes(data.to_vec())),
            ])),
        }
    }

    pub fn to_value(&self) -> Value {
        let mut entries = vec![
            (Value::Text("id".into()), Value::Int(i128::from(self.id))),
            (
                Value::Text("method".into()),
                Value::Text(self.method.clone()),
            ),
        ];
        if let Some(params) = &self.params {
            entries.push((Value::Text("params".into()), params.clone()));
        }
        Value::Map(entries)
    }

    pub fn encode(&self) -> Vec<u8> {
        cbor::encode(&self.to_value())
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(DecodeError::Malformed("request is not a map"));
        }

        let id = match value.get("id") {
            Some(Value::Int(id)) if (1..=i128::from(u32::MAX)).contains(id) => *id as u32,
            _ => return Err(DecodeError::Malformed("request has no usable id")),
        };

        let method = match value.get("method") {
            Some(Value::Text(method)) => method.clone(),
            _ => return Err(invalid("request: `method` must be a text string")),
        };

        let params = match value.get("params") {
            None => None,
            Some(params @ Value::Map(_)) => Some(params.clone()),
            Some(_) => return Err(invalid("params: expected a map")),
        };

        Ok(Self { id, method, params })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ResponseBody {
    Result(Value),
    Error(WireError),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub id: u32,
    pub body: ResponseBody,
}

impl Response {
    pub fn result(id: u32, result: Value) -> Self {
        Self {
            id,
            body: ResponseBody::Result(result),
        }
    }

    pub fn error(id: u32, error: WireError) -> Self {
        Self {
            id,
            body: ResponseBody::Error(error),
        }
    }

    pub fn to_value(&self) -> Value {
        let mut entries = vec![(Value::Text("id".into()), Value::Int(i128::from(self.id)))];
        match &self.body {
            ResponseBody::Result(result) => {
                entries.push((Value::Text("result".into()), result.clone()));
            }
            ResponseBody::Error(error) => {
                let error = Value::Map(vec![
                    (
                        Value::Text("kind".into()),
                        Value::Text(error.kind.as_str().into()),
                    ),
                    (
                        Value::Text("message".into()),
                        Value::Text(error.message.clone()),
                    ),
                ]);
                entries.push((Value::Text("error".into()), error));
            }
        }
        Value::Map(entries)
    }

    pub fn encode(&self) -> Vec<u8> {
        cbor::encode(&self.to_value())
    }

    pub fn decode(value: &Value) -> Result<Decoded, DecodeError> {
        if value.entries().is_none() {
            return Err(DecodeError::Malformed("response is not a map"));
        }

        let id = match value.get("id") {
            Some(Value::Int(id)) if (1..=i128::from(u32::MAX)).contains(id) => *id as u32,
            _ => return Ok(decode_unaddressed(value)),
        };

        if let Some(error) = value.get("error") {
            let kind = match error.get("kind") {
                Some(Value::Text(kind)) => ErrorKind::from_wire(kind)
                    .ok_or(DecodeError::Malformed("error kind is not one of the six"))?,
                _ => return Err(DecodeError::Malformed("error: `kind` must be text")),
            };
            let message = match error.get("message") {
                Some(Value::Text(message)) => message.clone(),
                _ => return Err(DecodeError::Malformed("error: `message` must be text")),
            };
            return Ok(Decoded::Response(Response::error(
                id,
                WireError { kind, message },
            )));
        }

        if let Some(result) = value.get("result") {
            return Ok(Decoded::Response(Response::result(id, result.clone())));
        }

        Ok(Decoded::Unaddressable)
    }
}

pub fn decode_unaddressed(value: &Value) -> Decoded {
    match StreamFrame::decode(value) {
        Some(frame) => Decoded::Stream(frame),
        None => Decoded::Unaddressable,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decoded {
    Response(Response),
    Stream(StreamFrame),
    Unaddressable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PingResult {
    pub protocol: u32,
    pub firmware: String,
    pub hw_id: String,
    pub uptime: u64,
    pub mp_runtime: MpRuntime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MpRuntime {
    pub heartbeat: u32,
}

impl PingResult {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (
                Value::Text("protocol".into()),
                Value::Int(i128::from(self.protocol)),
            ),
            (
                Value::Text("firmware".into()),
                Value::Text(self.firmware.clone()),
            ),
            (Value::Text("hw_id".into()), Value::Text(self.hw_id.clone())),
            (
                Value::Text("uptime".into()),
                Value::Int(i128::from(self.uptime)),
            ),
            (
                Value::Text("mp_runtime".into()),
                Value::Map(vec![(
                    Value::Text("heartbeat".into()),
                    Value::Int(i128::from(self.mp_runtime.heartbeat)),
                )]),
            ),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        let protocol = u32::try_from(
            unsigned(value.get("protocol"))
                .ok_or_else(|| invalid("result: `protocol` must be an unsigned integer"))?,
        )
        .map_err(|_| invalid("result: `protocol` is out of range"))?;

        let firmware = text(value.get("firmware"))
            .ok_or_else(|| invalid("result: `firmware` must be a text string"))?
            .to_string();

        let hw_id = text(value.get("hw_id"))
            .ok_or_else(|| invalid("result: `hw_id` must be a text string"))?
            .to_string();

        let uptime = unsigned(value.get("uptime"))
            .ok_or_else(|| invalid("result: `uptime` must be an unsigned integer"))?;

        let runtime = value
            .get("mp_runtime")
            .ok_or_else(|| invalid("result: `mp_runtime` must be a map"))?;
        if runtime.entries().is_none() {
            return Err(invalid("result: `mp_runtime` must be a map"));
        }
        let heartbeat = u32::try_from(unsigned(runtime.get("heartbeat")).ok_or_else(|| {
            invalid("result: `mp_runtime.heartbeat` must be an unsigned integer")
        })?)
        .map_err(|_| invalid("result: `mp_runtime.heartbeat` is out of range"))?;

        Ok(Self {
            protocol,
            firmware,
            hw_id,
            uptime,
            mp_runtime: MpRuntime { heartbeat },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Transport {
    Uart,
}

impl Transport {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Transport::Uart => "uart",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EndpointDevice {
    Board,
    Attached,
}

impl EndpointDevice {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            EndpointDevice::Board => "board",
            EndpointDevice::Attached => "attached",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    Usb {
        device: EndpointDevice,
        interface: u8,
        vid: Option<u16>,
        pid: Option<u16>,
        serial: Option<String>,
    },
    Control {
        stream: u16,
    },
}

impl Endpoint {
    pub fn to_value(&self) -> Value {
        match self {
            Endpoint::Usb {
                device,
                interface,
                vid,
                pid,
                serial,
            } => {
                let mut entries = vec![
                    (Value::Text("type".into()), Value::Text("usb".into())),
                    (
                        Value::Text("device".into()),
                        Value::Text(device.as_str().into()),
                    ),
                    (
                        Value::Text("interface".into()),
                        Value::Int(i128::from(*interface)),
                    ),
                ];
                if *device == EndpointDevice::Attached {
                    if let Some(vid) = vid {
                        entries.push((Value::Text("vid".into()), Value::Int(i128::from(*vid))));
                    }
                    if let Some(pid) = pid {
                        entries.push((Value::Text("pid".into()), Value::Int(i128::from(*pid))));
                    }
                    if let Some(serial) = serial {
                        entries.push((Value::Text("serial".into()), Value::Text(serial.clone())));
                    }
                }
                Value::Map(entries)
            }
            Endpoint::Control { stream } => Value::Map(vec![
                (Value::Text("type".into()), Value::Text("control".into())),
                (
                    Value::Text("stream".into()),
                    Value::Int(i128::from(*stream)),
                ),
            ]),
        }
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("endpoint: `endpoint` must be a map"));
        }
        require_key_order(
            value,
            &[
                "type",
                "device",
                "interface",
                "vid",
                "pid",
                "serial",
                "stream",
            ],
            "endpoint",
        )?;
        let kind = text(value.get("type"))
            .ok_or_else(|| invalid("endpoint: `type` must be a text string"))?;
        match kind {
            "usb" => {
                if value.get("stream").is_some() {
                    return Err(invalid("endpoint: a `usb` endpoint carries no `stream`"));
                }
                let device = match text(value.get("device")) {
                    Some("board") => EndpointDevice::Board,
                    Some("attached") => EndpointDevice::Attached,
                    _ => return Err(invalid("endpoint: `device` must be `board` or `attached`")),
                };
                let interface = declaration_u8("interface", value.get("interface"))?;
                let (vid, pid, serial) = match device {
                    EndpointDevice::Board => {
                        for member in ["vid", "pid", "serial"] {
                            if value.get(member).is_some() {
                                return Err(invalid(format!(
                                    "endpoint: a `board` device carries no `{member}`"
                                )));
                            }
                        }
                        (None, None, None)
                    }
                    EndpointDevice::Attached => {
                        let vid = declaration_u16("vid", value.get("vid"))?;
                        let pid = declaration_u16("pid", value.get("pid"))?;
                        let serial = match value.get("serial") {
                            None => None,
                            Some(item) => Some(
                                text(Some(item))
                                    .ok_or_else(|| {
                                        invalid("endpoint: `serial` must be a text string")
                                    })?
                                    .to_string(),
                            ),
                        };
                        (Some(vid), Some(pid), serial)
                    }
                };
                Ok(Endpoint::Usb {
                    device,
                    interface,
                    vid,
                    pid,
                    serial,
                })
            }
            "control" => {
                for member in ["device", "interface", "vid", "pid", "serial"] {
                    if value.get(member).is_some() {
                        return Err(invalid(format!(
                            "endpoint: a `control` endpoint carries no `{member}`"
                        )));
                    }
                }
                let stream = declaration_u16("stream", value.get("stream"))?;
                Ok(Endpoint::Control { stream })
            }
            other => Err(invalid(format!(
                "endpoint: `type` must be `usb` or `control`, not `{other}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelDeclaration {
    pub channel: String,
    pub transport: Transport,
    pub endpoint: Endpoint,
}

impl ChannelDeclaration {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (
                Value::Text("channel".into()),
                Value::Text(self.channel.clone()),
            ),
            (
                Value::Text("transport".into()),
                Value::Text(self.transport.as_str().into()),
            ),
            (Value::Text("endpoint".into()), self.endpoint.to_value()),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("declaration must be a map"));
        }
        require_key_order(value, &["channel", "transport", "endpoint"], "declaration")?;
        let channel = text(value.get("channel"))
            .ok_or_else(|| invalid("declaration: `channel` must be a text string"))?
            .to_string();
        let transport = match text(value.get("transport")) {
            Some("uart") => Transport::Uart,
            Some(other) => {
                return Err(invalid(format!(
                    "declaration `{channel}`: `transport` must be one this version defines, \
                     not `{other}`"
                )));
            }
            None => {
                return Err(invalid(
                    "declaration: `transport` must be a text string".to_owned(),
                ));
            }
        };
        let endpoint_value = value
            .get("endpoint")
            .ok_or_else(|| invalid("declaration: `endpoint` must be a map"))?;
        let endpoint = Endpoint::decode(endpoint_value)?;
        Ok(Self {
            channel,
            transport,
            endpoint,
        })
    }
}

fn require_key_order(value: &Value, names: &[&str], what: &str) -> Result<(), DecodeError> {
    let Some(entries) = value.entries() else {
        return Ok(());
    };
    let mut seen: Option<usize> = None;
    for (key, _) in entries {
        let Value::Text(key) = key else {
            continue;
        };
        let Some(position) = names.iter().position(|name| name == key) else {
            continue;
        };
        if seen.is_some_and(|previous| position <= previous) {
            return Err(invalid(format!(
                "{what}: keys must appear in the order {names:?}"
            )));
        }
        seen = Some(position);
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribeRefusal {
    pub channel: String,
    pub reason: String,
}

impl DescribeRefusal {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (
                Value::Text("channel".into()),
                Value::Text(self.channel.clone()),
            ),
            (
                Value::Text("reason".into()),
                Value::Text(self.reason.clone()),
            ),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("refusal must be a map"));
        }
        let channel = text(value.get("channel"))
            .ok_or_else(|| invalid("refusal: `channel` must be a text string"))?
            .to_string();
        let reason = text(value.get("reason"))
            .ok_or_else(|| invalid("refusal: `reason` must be a text string"))?
            .to_string();
        Ok(Self { channel, reason })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribeResult {
    pub board: String,
    pub channels: Vec<ChannelDeclaration>,
    pub refused: Vec<DescribeRefusal>,
}

impl DescribeResult {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (Value::Text("board".into()), Value::Text(self.board.clone())),
            (
                Value::Text("channels".into()),
                Value::Array(
                    self.channels
                        .iter()
                        .map(ChannelDeclaration::to_value)
                        .collect(),
                ),
            ),
            (
                Value::Text("refused".into()),
                Value::Array(self.refused.iter().map(DescribeRefusal::to_value).collect()),
            ),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("result must be a map"));
        }
        let board = text(value.get("board"))
            .ok_or_else(|| invalid("result: `board` must be a text string"))?
            .to_string();
        let Some(Value::Array(items)) = value.get("channels") else {
            return Err(invalid("result: `channels` must be an array"));
        };
        let channels = items
            .iter()
            .map(ChannelDeclaration::decode)
            .collect::<Result<Vec<_>, _>>()?;
        let Some(Value::Array(refusals)) = value.get("refused") else {
            return Err(invalid("result: `refused` must be an array"));
        };
        let refused = refusals
            .iter()
            .map(DescribeRefusal::decode)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            board,
            channels,
            refused,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PutResult {
    pub next_offset: u64,
    pub complete: bool,
}

impl PutResult {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (
                Value::Text("next_offset".into()),
                Value::Int(i128::from(self.next_offset)),
            ),
            (Value::Text("complete".into()), Value::Bool(self.complete)),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("result must be a map"));
        }
        let next_offset = unsigned(value.get("next_offset"))
            .ok_or_else(|| invalid("result: `next_offset` must be an unsigned integer"))?;
        let complete = match value.get("complete") {
            Some(Value::Bool(complete)) => *complete,
            _ => return Err(invalid("result: `complete` must be a boolean")),
        };
        Ok(Self {
            next_offset,
            complete,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetResult {
    pub data: Vec<u8>,
    pub size: u64,
    pub next_offset: u64,
}

impl GetResult {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (Value::Text("data".into()), Value::Bytes(self.data.clone())),
            (
                Value::Text("size".into()),
                Value::Int(i128::from(self.size)),
            ),
            (
                Value::Text("next_offset".into()),
                Value::Int(i128::from(self.next_offset)),
            ),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("result must be a map"));
        }
        let data = match value.get("data") {
            Some(Value::Bytes(data)) => data.clone(),
            _ => return Err(invalid("result: `data` must be a byte string")),
        };
        let size = unsigned(value.get("size"))
            .ok_or_else(|| invalid("result: `size` must be an unsigned integer"))?;
        let next_offset = unsigned(value.get("next_offset"))
            .ok_or_else(|| invalid("result: `next_offset` must be an unsigned integer"))?;
        Ok(Self {
            data,
            size,
            next_offset,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub size: u64,
}

impl Entry {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (Value::Text("path".into()), Value::Text(self.path.clone())),
            (
                Value::Text("size".into()),
                Value::Int(i128::from(self.size)),
            ),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("entry must be a map"));
        }
        let path = text(value.get("path"))
            .ok_or_else(|| invalid("entry: `path` must be a text string"))?
            .to_string();
        let size = unsigned(value.get("size"))
            .ok_or_else(|| invalid("entry: `size` must be an unsigned integer"))?;
        Ok(Self { path, size })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListResult {
    pub entries: Vec<Entry>,
}

impl ListResult {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![(
            Value::Text("entries".into()),
            Value::Array(self.entries.iter().map(Entry::to_value).collect()),
        )])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("result must be a map"));
        }
        let Some(Value::Array(items)) = value.get("entries") else {
            return Err(invalid("result: `entries` must be an array"));
        };
        let entries = items
            .iter()
            .map(Entry::decode)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { entries })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemoveResult;

impl RemoveResult {
    pub fn to_value(&self) -> Value {
        Value::Map(Vec::new())
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        match value.entries() {
            Some(_) => Ok(Self),
            None => Err(invalid("result must be a map")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamFrames {
    Bytes,
    Records,
}

impl StreamFrames {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            StreamFrames::Bytes => "bytes",
            StreamFrames::Records => "records",
        }
    }

    pub fn from_wire(text: &str) -> Option<Self> {
        match text {
            "bytes" => Some(StreamFrames::Bytes),
            "records" => Some(StreamFrames::Records),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamOpenResult {
    pub transport: Transport,
    pub frames: StreamFrames,
}

impl StreamOpenResult {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (
                Value::Text("transport".into()),
                Value::Text(self.transport.as_str().into()),
            ),
            (
                Value::Text("frames".into()),
                Value::Text(self.frames.as_str().into()),
            ),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("result must be a map"));
        }
        let transport = match text(value.get("transport")) {
            Some("uart") => Transport::Uart,
            _ => {
                return Err(invalid(
                    "result: `transport` must be one this version defines",
                ))
            }
        };
        let frames = text(value.get("frames"))
            .and_then(StreamFrames::from_wire)
            .ok_or_else(|| invalid("result: `frames` must be `bytes` or `records`"))?;
        Ok(Self { transport, frames })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamWriteResult {
    pub accepted: u32,
}

impl StreamWriteResult {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![(
            Value::Text("accepted".into()),
            Value::Int(i128::from(self.accepted)),
        )])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("result must be a map"));
        }
        let accepted = u32::try_from(
            unsigned(value.get("accepted"))
                .ok_or_else(|| invalid("result: `accepted` must be an unsigned integer"))?,
        )
        .map_err(|_| invalid("result: `accepted` is out of range"))?;
        Ok(Self { accepted })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UartSettings {
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: UartParity,
    pub stop_bits: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UartParity {
    None,
    Odd,
    Even,
}

impl UartParity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            UartParity::None => "none",
            UartParity::Odd => "odd",
            UartParity::Even => "even",
        }
    }
}

impl UartSettings {
    pub fn to_params(&self, stream: u16) -> Value {
        Value::Map(vec![
            (Value::Text("stream".into()), Value::Int(i128::from(stream))),
            (
                Value::Text("baud_rate".into()),
                Value::Int(i128::from(self.baud_rate)),
            ),
            (
                Value::Text("data_bits".into()),
                Value::Int(i128::from(self.data_bits)),
            ),
            (
                Value::Text("parity".into()),
                Value::Text(self.parity.as_str().into()),
            ),
            (
                Value::Text("stop_bits".into()),
                Value::Int(i128::from(self.stop_bits)),
            ),
        ])
    }

    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (
                Value::Text("baud_rate".into()),
                Value::Int(i128::from(self.baud_rate)),
            ),
            (
                Value::Text("data_bits".into()),
                Value::Int(i128::from(self.data_bits)),
            ),
            (
                Value::Text("parity".into()),
                Value::Text(self.parity.as_str().into()),
            ),
            (
                Value::Text("stop_bits".into()),
                Value::Int(i128::from(self.stop_bits)),
            ),
        ])
    }

    pub fn decode(value: &Value) -> Result<Self, DecodeError> {
        if value.entries().is_none() {
            return Err(invalid("settings must be a map"));
        }
        let baud_rate = u32::try_from(
            unsigned(value.get("baud_rate"))
                .ok_or_else(|| invalid("settings: `baud_rate` must be an unsigned integer"))?,
        )
        .map_err(|_| invalid("settings: `baud_rate` is out of range"))?;
        let data_bits = u8::try_from(
            unsigned(value.get("data_bits"))
                .ok_or_else(|| invalid("settings: `data_bits` must be an unsigned integer"))?,
        )
        .map_err(|_| invalid("settings: `data_bits` is out of range"))?;
        let parity = match text(value.get("parity")) {
            Some("none") => UartParity::None,
            Some("odd") => UartParity::Odd,
            Some("even") => UartParity::Even,
            _ => {
                return Err(invalid(
                    "settings: `parity` must be `none`, `odd` or `even`",
                ))
            }
        };
        let stop_bits = u8::try_from(
            unsigned(value.get("stop_bits"))
                .ok_or_else(|| invalid("settings: `stop_bits` must be an unsigned integer"))?,
        )
        .map_err(|_| invalid("settings: `stop_bits` is out of range"))?;
        Ok(Self {
            baud_rate,
            data_bits,
            parity,
            stop_bits,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamFrameKind {
    Data,
    Record,
}

impl StreamFrameKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            StreamFrameKind::Data => FRAME_STREAM_DATA,
            StreamFrameKind::Record => FRAME_STREAM_RECORD,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamFrame {
    pub stream: u16,
    pub kind: StreamFrameKind,
    pub data: Vec<u8>,
}

impl StreamFrame {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (
                Value::Text("method".into()),
                Value::Text(self.kind.as_str().into()),
            ),
            (
                Value::Text("stream".into()),
                Value::Int(i128::from(self.stream)),
            ),
            (Value::Text("data".into()), Value::Bytes(self.data.clone())),
        ])
    }

    pub fn decode(value: &Value) -> Option<Self> {
        value.entries()?;
        let method = text(value.get("method"))?;
        let kind = match method {
            FRAME_STREAM_DATA => StreamFrameKind::Data,
            FRAME_STREAM_RECORD => StreamFrameKind::Record,
            _ => return None,
        };
        let stream = u16::try_from(unsigned(value.get("stream"))?).ok()?;
        let data = match value.get("data") {
            Some(Value::Bytes(data)) => data.clone(),
            _ => return None,
        };
        Some(Self { stream, kind, data })
    }
}

fn declaration_unsigned(member: &str, value: Option<&Value>) -> Result<u64, DecodeError> {
    unsigned(value).ok_or_else(|| {
        invalid(format!(
            "declaration: `{member}` must be an unsigned integer"
        ))
    })
}

fn declaration_u8(member: &str, value: Option<&Value>) -> Result<u8, DecodeError> {
    u8::try_from(declaration_unsigned(member, value)?)
        .map_err(|_| invalid(format!("declaration: `{member}` is out of range")))
}

fn declaration_u16(member: &str, value: Option<&Value>) -> Result<u16, DecodeError> {
    u16::try_from(declaration_unsigned(member, value)?)
        .map_err(|_| invalid(format!("declaration: `{member}` is out of range")))
}

fn invalid(message: impl Into<String>) -> DecodeError {
    DecodeError::InvalidParams(message.into())
}

fn unsigned(value: Option<&Value>) -> Option<u64> {
    match value {
        Some(Value::Int(integer)) if *integer >= 0 => u64::try_from(*integer).ok(),
        _ => None,
    }
}

fn text(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::Text(text)) => Some(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
