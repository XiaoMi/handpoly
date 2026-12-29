use serde::{Deserialize, Serialize};

use crate::serde_helpers::{decode_base64, encode_base64};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub dut: String,
    pub hw_id: String,
    pub online: bool,
    pub configured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceList {
    pub devices: Vec<Device>,
}

impl DeviceList {
    #[must_use]
    pub fn new(devices: Vec<Device>) -> Self {
        Self { devices }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    #[must_use]
    pub fn sorted(mut self) -> Self {
        self.devices
            .sort_by(|left, right| left.dut.cmp(&right.dut).then(left.hw_id.cmp(&right.hw_id)));
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Bytes(String);

impl Bytes {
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
pub struct DeviceStatusParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dut: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MpRuntimeStatus {
    pub heartbeat: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceStatusEntry {
    pub dut: String,
    pub hw_id: String,
    pub online: bool,
    pub configured: bool,
    pub reachable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mp_runtime: Option<MpRuntimeStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceStatusResult {
    pub devices: Vec<DeviceStatusEntry>,
}

impl DeviceStatusResult {
    #[must_use]
    pub fn sorted(mut self) -> Self {
        self.devices
            .sort_by(|left, right| left.dut.cmp(&right.dut).then(left.hw_id.cmp(&right.hw_id)));
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProvisionParams {
    pub hw_id: String,
    pub path: String,
    pub data: Bytes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProvisionResult {
    pub hw_id: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceReadParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceReadResult {
    pub hw_id: String,
    pub path: String,
    pub data: Bytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallSource {
    Local,
    Board,
}

impl CallSource {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            CallSource::Local => "local",
            CallSource::Board => "board",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum CallArg {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl CallArg {
    #[must_use]
    pub fn render_python(&self) -> String {
        match self {
            CallArg::Null => "None".to_owned(),
            CallArg::Bool(true) => "True".to_owned(),
            CallArg::Bool(false) => "False".to_owned(),
            CallArg::Int(value) => value.to_string(),
            CallArg::Float(value) => serde_json::Number::from_f64(*value)
                .map_or_else(|| value.to_string(), |number| number.to_string()),
            CallArg::Str(value) => {
                let mut rendered = String::with_capacity(value.len() + 2);
                rendered.push('\'');
                for character in value.chars() {
                    match character {
                        '\\' => rendered.push_str("\\\\"),
                        '\'' => rendered.push_str("\\'"),
                        '\n' => rendered.push_str("\\n"),
                        '\r' => rendered.push_str("\\r"),
                        '\t' => rendered.push_str("\\t"),
                        control if (control as u32) < 0x20 || control as u32 == 0x7f => {
                            rendered.push_str(&format!("\\x{:02x}", control as u32));
                        }
                        character => rendered.push(character),
                    }
                }
                rendered.push('\'');
                rendered
            }
        }
    }
}

impl<'de> Deserialize<'de> for CallArg {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value {
            serde_json::Value::Null => Ok(CallArg::Null),
            serde_json::Value::Bool(value) => Ok(CallArg::Bool(value)),
            serde_json::Value::Number(number) => {
                if let Some(value) = number.as_i64() {
                    Ok(CallArg::Int(value))
                } else {
                    Ok(CallArg::Float(number.as_f64().unwrap_or_default()))
                }
            }
            serde_json::Value::String(value) => Ok(CallArg::Str(value)),
            serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
                Err(serde::de::Error::custom(
                    "a call argument must be a JSON scalar (null, boolean, number or string)",
                ))
            }
        }
    }
}

#[must_use]
pub fn render_call_expression(function: &str, args: &[CallArg]) -> String {
    let rendered = args
        .iter()
        .map(CallArg::render_python)
        .collect::<Vec<_>>()
        .join(", ");
    format!("{function}({rendered})")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceRunParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    pub function: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<CallArg>,
    #[serde(deserialize_with = "crate::serde_helpers::absolute_path")]
    pub cwd: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceRunResult {
    pub hw_id: String,
    pub function: String,
    pub source: CallSource,
    pub document: String,
    pub script: String,
    pub stdout: String,
    pub truncated: bool,
    pub injected: bool,
}

#[cfg(test)]
mod tests;
