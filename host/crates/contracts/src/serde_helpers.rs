//! Private helpers the channel and device shapes share.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde::{Deserialize, Deserializer};

/// The standard (padded) base64 text `bytes` encodes to on the wire.
pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// The exact bytes `text` encodes, or `None` when it is not valid base64.
pub(crate) fn decode_base64(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text).ok()
}

/// Deserialize an absolute path spelling, rejecting a relative one.
///
/// The daemon reads `.hand/plugin.json` under this directory, so a relative
/// spelling would resolve against whatever directory the daemon happens to run
/// in; refusing it at decode time keeps that accident from deciding anything.
pub(crate) fn absolute_path<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    if std::path::Path::new(&value).is_absolute() {
        Ok(value)
    } else {
        Err(serde::de::Error::custom(
            "`cwd` must be the requesting command's absolute working directory",
        ))
    }
}
