use serde::ser::SerializeMap as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::device::CallSource;
use crate::document::{ChannelEntryFile, Download};
use crate::serde_helpers::{decode_base64, encode_base64};

pub const METHOD_CHANNEL_LIST: &str = "channel.list";

pub const METHOD_CHANNEL_READ: &str = "channel.read";

pub const METHOD_CHANNEL_ATTACH: &str = "channel.attach";

pub const METHOD_CHANNEL_SEND: &str = "channel.send";

pub const METHOD_CHANNEL_LEND: &str = "channel.lend";

pub const METHOD_CHANNEL_RELEASE: &str = "channel.release";

pub const NOTIFICATION_CHANNEL_DATA: &str = "channel.data";

pub const NOTIFICATION_CHANNEL_LEASE: &str = "channel.lease";

pub const NOTIFICATION_CHANNEL_INPUT_REFUSED: &str = "channel.inputRefused";

pub const NOTIFICATION_CHANNEL_INPUT: &str = "channel.input";

pub const NOTIFICATION_CHANNEL_INPUT_END: &str = "channel.inputEnd";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CanonicalChannel {
    word: [u8; 16],
    len: u8,
    number: u16,
}

impl CanonicalChannel {
    #[must_use]
    pub const fn new(word: &'static str, number: u16) -> Self {
        if !Self::const_valid_word(word) {
            panic!(
                "a locator word is one to sixteen lowercase ASCII letters, digits or \
                 underscores beginning with a letter"
            );
        }
        let bytes = word.as_bytes();
        let mut storage = [0_u8; 16];
        let mut index = 0;
        while index < bytes.len() {
            storage[index] = bytes[index];
            index += 1;
        }
        Self {
            word: storage,
            len: bytes.len() as u8,
            number,
        }
    }

    const fn const_valid_word(word: &str) -> bool {
        let bytes = word.as_bytes();
        if bytes.is_empty() || bytes.len() > 16 {
            return false;
        }
        let mut index = 0;
        while index < bytes.len() {
            let byte = bytes[index];
            let ok = if index == 0 {
                byte.is_ascii_lowercase()
            } else {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
            };
            if !ok {
                return false;
            }
            index += 1;
        }
        true
    }

    fn from_parts(word: &str, number: u16) -> Self {
        let bytes = word.as_bytes();
        let mut storage = [0_u8; 16];
        storage[..bytes.len()].copy_from_slice(bytes);
        Self {
            word: storage,
            len: bytes.len() as u8,
            number,
        }
    }

    #[must_use]
    pub fn word(&self) -> &str {
        std::str::from_utf8(&self.word[..usize::from(self.len)]).expect("a locator word is ASCII")
    }

    #[must_use]
    pub const fn number(&self) -> u16 {
        self.number
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (word, digits) = text.split_once(':')?;
        if !is_locator_word(word) || !is_locator_digits(digits) {
            return None;
        }
        let number = digits.parse::<u16>().ok()?;
        Some(Self::from_parts(word, number))
    }
}

impl Ord for CanonicalChannel {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.word()
            .cmp(other.word())
            .then_with(|| self.number.cmp(&other.number))
    }
}

impl PartialOrd for CanonicalChannel {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl std::fmt::Display for CanonicalChannel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}", self.word(), self.number)
    }
}

impl Serialize for CanonicalChannel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for CanonicalChannel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        CanonicalChannel::parse(&text).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "invalid channel locator `{text}`: expected `<word>:<n>` with a lowercase-ASCII \
                 word and a 16-bit decimal number without leading zeros"
            ))
        })
    }
}

fn is_locator_word(word: &str) -> bool {
    let bytes = word.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 16
        && bytes.iter().enumerate().all(|(index, byte)| {
            if index == 0 {
                byte.is_ascii_lowercase()
            } else {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_'
            }
        })
}

fn is_locator_digits(digits: &str) -> bool {
    !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && !(digits.len() > 1 && digits.starts_with('0'))
}

#[must_use]
pub fn is_reserved_channel_name(value: &str) -> bool {
    value.split_once(':').is_some_and(|(word, digits)| {
        is_locator_word(word)
            && !digits.is_empty()
            && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

#[must_use]
pub fn is_usable_channel_alias(value: &str) -> bool {
    !value.is_empty()
        && !value
            .chars()
            .any(|character| character.is_ascii_whitespace())
        && !is_reserved_channel_name(value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelTail {
    All,
    Bytes(u64),
}

impl ChannelTail {
    pub fn parse(text: &str) -> Result<Self, TailParseError> {
        if text.is_empty() {
            return Err(TailParseError::new("the value is empty"));
        }
        if text == "all" {
            return Ok(ChannelTail::All);
        }
        let (digits, multiplier) = match text.as_bytes().last() {
            Some(b'k') => (&text[..text.len() - 1], 1024_u64),
            Some(b'M') => (&text[..text.len() - 1], 1024_u64 * 1024),
            Some(byte) if byte.is_ascii_alphabetic() => {
                return Err(TailParseError::new(
                    "only `k` (1024) and `M` (1 MiB) suffixes are accepted",
                ));
            }
            _ => (text, 1_u64),
        };
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(TailParseError::new(
                "a byte count must be non-negative ASCII digits",
            ));
        }
        let count: u64 = digits
            .parse()
            .map_err(|_| TailParseError::new("the byte count does not fit in 64 bits"))?;
        let bytes = count
            .checked_mul(multiplier)
            .ok_or_else(|| TailParseError::new("the byte count does not fit in 64 bits"))?;
        Ok(ChannelTail::Bytes(bytes))
    }
}

impl std::fmt::Display for ChannelTail {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChannelTail::All => formatter.write_str("all"),
            ChannelTail::Bytes(count) => write!(formatter, "{count}"),
        }
    }
}

impl Serialize for ChannelTail {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for ChannelTail {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        ChannelTail::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TailParseError {
    reason: &'static str,
}

impl TailParseError {
    const fn new(reason: &'static str) -> Self {
        Self { reason }
    }

    #[must_use]
    pub const fn reason(self) -> &'static str {
        self.reason
    }
}

impl std::fmt::Display for TailParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "invalid tail: {}", self.reason)
    }
}

impl std::error::Error for TailParseError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelTransport {
    Uart,
}

impl ChannelTransport {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            ChannelTransport::Uart => "uart",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelState {
    Capturing,
    Offline,
    Lent,
}

impl ChannelState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            ChannelState::Capturing => "capturing",
            ChannelState::Offline => "offline",
            ChannelState::Lent => "lent",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChannelData(String);

impl ChannelData {
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self(encode_base64(bytes))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn decode(&self) -> Option<Vec<u8>> {
        decode_base64(self.0.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelListParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dut: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelEntry {
    pub dut: String,
    pub channel: CanonicalChannel,
    pub alias: Option<String>,
    #[serde(default)]
    pub port: Option<String>,
    pub transport: ChannelTransport,
    pub state: ChannelState,
    #[serde(default)]
    pub tx_bytes_per_sec: Option<u64>,
    #[serde(default)]
    pub rx_bytes_per_sec: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelList {
    pub channels: Vec<ChannelEntry>,
}

impl ChannelList {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            channels: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelReadParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dut: Option<String>,
    pub channel: String,
    pub tail: ChannelTail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelReadResult {
    pub dut: String,
    pub channel: CanonicalChannel,
    pub data: ChannelData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelAttachParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dut: Option<String>,
    pub channel: String,
    pub tail: ChannelTail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelAttachAck {
    pub dut: String,
    pub channel: CanonicalChannel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelSendParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dut: Option<String>,
    pub channel: String,
    pub data: ChannelData,
    pub append_line_ending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelSendResult {
    pub dut: String,
    pub channel: CanonicalChannel,
    pub sent: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelLendParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dut: Option<String>,
    #[serde(default, deserialize_with = "requested_channels")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<Vec<String>>,
    pub holder: String,
    #[serde(deserialize_with = "crate::serde_helpers::absolute_path")]
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

fn requested_channels<'de, D>(deserializer: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    match Option::<Vec<String>>::deserialize(deserializer)? {
        None => Err(serde::de::Error::custom(
            "`channels` must be omitted for automatic download mode or name at least one \
             channel for a direct group",
        )),
        Some(channels) if channels.is_empty() => Err(serde::de::Error::custom(
            "`channels` is empty: a direct group names at least one channel, and an \
             automatic download omits the member",
        )),
        Some(channels) => Ok(Some(channels)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelLeasePort {
    pub channel: CanonicalChannel,
    pub port: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelLendResult {
    pub lease: String,
    pub hw_id: String,
    pub dut: String,
    pub channels: Vec<ChannelLeasePort>,
    pub document: LendDocument,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LendDocument {
    pub source: CallSource,
    pub target: String,
    pub download: Download,
    pub image_base: Option<String>,
    pub channels: Vec<ChannelEntryFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelReleaseParams {
    pub lease: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelReleaseResult {
    pub lease: String,
    pub channels: Vec<CanonicalChannel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelDataParams {
    pub dut: String,
    pub channel: CanonicalChannel,
    pub data: ChannelData,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelLeasePhase {
    Lent { holder: String },
    Released,
    Resumed,
}

impl ChannelLeasePhase {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            ChannelLeasePhase::Lent { .. } => "lent",
            ChannelLeasePhase::Released => "released",
            ChannelLeasePhase::Resumed => "resumed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelLeaseParams {
    pub dut: String,
    pub channel: CanonicalChannel,
    pub phase: ChannelLeasePhase,
}

impl Serialize for ChannelLeaseParams {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut params = serializer.serialize_map(None)?;
        params.serialize_entry("dut", &self.dut)?;
        params.serialize_entry("channel", &self.channel)?;
        params.serialize_entry("phase", self.phase.as_str())?;
        if let ChannelLeasePhase::Lent { holder } = &self.phase {
            params.serialize_entry("holder", holder)?;
        }
        params.end()
    }
}

impl<'de> Deserialize<'de> for ChannelLeaseParams {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            dut: String,
            channel: CanonicalChannel,
            phase: String,
            #[serde(default)]
            holder: Option<String>,
        }
        let wire = Wire::deserialize(deserializer)?;
        let phase = match (wire.phase.as_str(), wire.holder) {
            ("lent", Some(holder)) => ChannelLeasePhase::Lent { holder },
            ("lent", None) => return Err(serde::de::Error::missing_field("holder")),
            ("released", None) => ChannelLeasePhase::Released,
            ("resumed", None) => ChannelLeasePhase::Resumed,
            ("released" | "resumed", Some(_)) => {
                return Err(serde::de::Error::custom(
                    "`holder` belongs to the `lent` phase only",
                ))
            }
            (unknown, _) => {
                return Err(serde::de::Error::custom(format!(
                    "unknown lease phase `{unknown}`: use `lent`, `released` or `resumed`"
                )))
            }
        };
        Ok(Self {
            dut: wire.dut,
            channel: wire.channel,
            phase,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelInputRefusedParams {
    pub dut: String,
    pub channel: CanonicalChannel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelInputParams {
    pub data: ChannelData,
}

#[cfg(test)]
mod tests;
