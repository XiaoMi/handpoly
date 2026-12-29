use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hand_contracts::{
    is_reserved_channel_name, is_usable_channel_alias, CanonicalChannel, ChannelTransport,
    EVIDENCE_TAIL_BYTES,
};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::channel::attribution::is_printable_ascii;
use crate::channel::config::{ChannelEntryFile, REPL_CHANNEL};
use crate::discovery::DiscoveryError;
use crate::discovery::{HAND_PID, HAND_VID};
use crate::paths::readable;

pub use hand_contracts::{Download, SuccessEvidence, Target};

#[derive(Debug, Clone)]
pub struct Plugin {
    document: PathBuf,
    version: Option<String>,
    model: String,
    script: PathBuf,
    channels: Vec<ChannelEntryFile>,
    carriers: Vec<CarrierEntry>,
    download: Option<Download>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub version: Option<String>,
    pub model: String,
    pub script: String,
    pub channels: Vec<ChannelEntryFile>,
    pub carriers: Vec<CarrierEntry>,
    pub download: Option<Download>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CarrierEntry {
    pub channel: String,
    #[serde(flatten)]
    pub device: CarrierDevice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "device", rename_all = "lowercase")]
pub enum CarrierDevice {
    Attached {
        vid: u16,
        pid: u16,
        interface: u8,
        serial: Option<String>,
    },
    Board {
        peripheral: CarrierPeripheral,
        tx: u8,
        rx: u8,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CarrierPeripheral {
    Uart,
}

impl CarrierPeripheral {
    #[must_use]
    pub fn transport(self) -> ChannelTransport {
        match self {
            Self::Uart => ChannelTransport::Uart,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uart => "uart",
        }
    }
}

struct ParsedDocument {
    version: Option<String>,
    model: String,
    declared_script: String,
    script: PathBuf,
    channels: Vec<ChannelEntryFile>,
    carriers: Option<Value>,
    download: Option<Value>,
}

pub fn validate_manifest(document: &Path, text: &str) -> Result<Manifest, DiscoveryError> {
    let parsed = parse_document(document, text)?;
    let directory = document.parent().unwrap_or_else(|| Path::new(""));
    let (carriers, download) = check_rest(document, directory, &parsed)?;
    Ok(Manifest {
        version: parsed.version,
        model: parsed.model,
        script: parsed.declared_script,
        channels: parsed.channels,
        carriers,
        download,
    })
}

impl Plugin {
    pub fn load(document: &Path) -> Result<Self, DiscoveryError> {
        Self::load_document(document, false)
            .map(|plugin| plugin.expect("a load that refuses an absent script answers a document"))
    }

    fn load_document(
        document: &Path,
        allow_absent_script: bool,
    ) -> Result<Option<Self>, DiscoveryError> {
        let text =
            fs::read_to_string(document).map_err(|error| document_error(document, &error))?;
        let parsed = parse_document(document, &text)?;
        let script = parsed.script.clone();
        let source = match read_script(document, &script)? {
            Some(source) => source,
            None if allow_absent_script => return Ok(None),
            None => return Err(missing_script(document, &script)),
        };
        let script_directory = script.parent().unwrap_or_else(|| Path::new(""));
        if let Some((statement, provider)) = sibling_import(&source, script_directory) {
            return Err(DiscoveryError::config_invalid(format!(
                "the plugin script {} declared by {} imports `{statement}`, which {} provides \
                 beside it: a package carries the manifest and the script, so it must resolve its \
                 imports there",
                readable(&script),
                readable(document),
                readable(&provider)
            )));
        }
        let directory = document.parent().unwrap_or_else(|| Path::new(""));
        let (carriers, download) = check_rest(document, directory, &parsed)?;
        Ok(Some(Self {
            document: document.to_path_buf(),
            version: parsed.version,
            model: parsed.model,
            script,
            channels: parsed.channels,
            carriers,
            download,
        }))
    }

    #[must_use]
    pub fn document(&self) -> &Path {
        &self.document
    }

    #[must_use]
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    #[must_use]
    pub fn script(&self) -> &Path {
        &self.script
    }

    #[must_use]
    pub fn channels(&self) -> &[ChannelEntryFile] {
        &self.channels
    }

    #[must_use]
    pub fn download(&self) -> Option<&Download> {
        self.download.as_ref()
    }

    #[must_use]
    pub fn carriers(&self) -> &[CarrierEntry] {
        &self.carriers
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub model: String,
}

#[derive(Debug, Clone)]
pub enum Resolved {
    Local(Plugin),
    Board,
}

pub fn resolve(cwd: &Path, published: &Published) -> Result<Resolved, DiscoveryError> {
    let document = cwd.join(".hand").join("plugin.json");
    match fs::metadata(&document) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Resolved::Board),
        Err(error) => Err(document_error(&document, &error)),
        Ok(_) => {
            let plugin = Plugin::load(&document)?;
            if plugin.model() == published.model {
                Ok(Resolved::Local(plugin))
            } else {
                Err(DiscoveryError::config_invalid(format!(
                    "the plugin document {} declares model `{}`, but the board's published \
                     package declares model `{}`: one directory holds one product's document",
                    readable(&document),
                    plugin.model(),
                    published.model
                )))
            }
        }
    }
}

struct Envelope(Value);

impl<'de> Deserialize<'de> for Envelope {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(EnvelopeVisitor)
    }
}

struct EnvelopeVisitor;

impl<'de> Visitor<'de> for EnvelopeVisitor {
    type Value = Envelope;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
        Ok(Envelope(Value::Bool(value)))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
        Ok(Envelope(Value::Number(value.into())))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(Envelope(Value::Number(value.into())))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E> {
        Ok(Envelope(
            serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number),
        ))
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(Envelope(Value::String(value.to_owned())))
    }

    fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
        Ok(Envelope(Value::String(value)))
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Envelope(Value::Null))
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(Envelope(Value::Null))
    }

    fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Deserialize::deserialize(deserializer)
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut values = Vec::new();
        while let Some(Envelope(value)) = sequence.next_element()? {
            values.push(value);
        }
        Ok(Envelope(Value::Array(values)))
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut object = serde_json::Map::new();
        let mut names: HashSet<String> = HashSet::new();
        while let Some(name) = map.next_key::<String>()? {
            if !names.insert(name.clone()) {
                return Err(de::Error::custom(format!("duplicate member `{name}`")));
            }
            let Envelope(value) = map.next_value()?;
            object.insert(name, value);
        }
        Ok(Envelope(Value::Object(object)))
    }
}

#[derive(Debug, Deserialize)]
struct Document {
    #[serde(default)]
    version: Option<String>,
    model: String,
    script: String,
    #[serde(default)]
    channels: Vec<ChannelEntryFile>,
    #[serde(default)]
    carriers: Present,
    #[serde(default)]
    download: Present,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachedCarrierFile {
    channel: String,
    vid: u16,
    pid: u16,
    interface: u8,
    #[serde(default)]
    serial: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoardCarrierFile {
    channel: String,
    peripheral: String,
    tx: i64,
    rx: i64,
}

#[derive(Debug, Default)]
struct Present(Option<Value>);

impl<'de> Deserialize<'de> for Present {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Value::deserialize(deserializer).map(|value| Self(Some(value)))
    }
}

#[derive(Debug, Deserialize)]
struct TargetFile {
    #[serde(default)]
    name: Present,
    #[serde(default)]
    channel: Present,
    #[serde(default)]
    command: Option<Vec<String>>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    pre_download: Option<String>,
    #[serde(default)]
    post_download: Option<String>,
    /// Kept as the value that was read so an absent `success` and an explicit
    /// `null` stay apart: a `null` that read as absent would switch off the guard
    /// its author believed they had enabled.
    #[serde(default)]
    success: Present,
}

fn check_download(
    document: &Path,
    directory: &Path,
    declared: Option<Value>,
    channels: &[ChannelEntryFile],
) -> Result<Option<Download>, DiscoveryError> {
    let Some(declared) = declared else {
        return Ok(None);
    };
    let Value::Object(members) = declared else {
        return Err(invalid(
            document,
            "the `download` member must be one JSON object",
        ));
    };
    let Some(targets) = members.get("targets") else {
        return Err(invalid(
            document,
            "the `download` block declares no `targets`: it declares a non-empty array of \
             complete targets",
        ));
    };
    let Value::Array(elements) = targets else {
        return Err(invalid(
            document,
            "the `download` block's `targets` must be an array of target objects",
        ));
    };
    if elements.is_empty() {
        return Err(invalid(
            document,
            "the `download` block's `targets` is empty: it declares at least one target",
        ));
    }
    let targets = check_download_targets(document, directory, elements, channels)?;
    Ok(Some(Download { targets }))
}

fn check_download_targets(
    document: &Path,
    directory: &Path,
    elements: &[Value],
    channels: &[ChannelEntryFile],
) -> Result<Vec<Target>, DiscoveryError> {
    let mut drafts = Vec::with_capacity(elements.len());
    let mut names: HashSet<String> = HashSet::new();
    for (index, element) in elements.iter().enumerate() {
        let Value::Object(members) = element else {
            return Err(invalid(
                document,
                format!(
                    "the `download` block's `targets` element {index} is not a JSON object: \
                     each element is one target"
                ),
            ));
        };
        let subject = element_subject(members, index);
        let draft: TargetFile = serde_json::from_value(Value::Object(members.clone()))
            .map_err(|error| invalid(document, format!("the {subject} is not valid: {error}")))?;
        let name = check_download_target_name(document, index, draft.name.0.as_ref())?;
        if !names.insert(name.clone()) {
            return Err(invalid(
                document,
                format!(
                    "the `download` block's `targets` repeat the name `{name}`: a name \
                     identifies one target"
                ),
            ));
        }
        drafts.push((name, draft));
    }
    drafts
        .into_iter()
        .map(|(name, draft)| check_download_target(document, directory, &name, draft, channels))
        .collect()
}

fn element_subject(members: &serde_json::Map<String, Value>, index: usize) -> String {
    entry_subject(members, index, "name", "download target")
}

fn entry_subject(
    members: &serde_json::Map<String, Value>,
    index: usize,
    member: &str,
    label: &str,
) -> String {
    match members.get(member).and_then(Value::as_str) {
        Some(name) if usable_target_name(name) => format!("{label} `{name}`"),
        _ => format!("{label} at index {index}"),
    }
}

fn usable_target_name(name: &str) -> bool {
    !name.is_empty()
        && !name
            .chars()
            .any(|character| character.is_ascii_whitespace())
}

fn check_download_target_name(
    document: &Path,
    index: usize,
    declared: Option<&Value>,
) -> Result<String, DiscoveryError> {
    let Some(declared) = declared else {
        return Err(invalid(
            document,
            format!(
                "the `download` block's `targets` element {index} declares no `name`: each \
                 target is named"
            ),
        ));
    };
    let Value::String(name) = declared else {
        return Err(invalid(
            document,
            format!(
                "the `download` block's `targets` element {index} declares a `name` that is not \
                 a string"
            ),
        ));
    };
    if !usable_target_name(name) {
        return Err(invalid(
            document,
            format!(
                "the `download` block's `targets` element {index} declares an invalid `name` \
                 `{name}`: it is a non-empty string without ASCII whitespace"
            ),
        ));
    }
    Ok(name.clone())
}

fn check_download_target(
    document: &Path,
    directory: &Path,
    name: &str,
    target: TargetFile,
    channels: &[ChannelEntryFile],
) -> Result<Target, DiscoveryError> {
    let subject = format!("download target `{name}`");
    let channel = check_download_channel(document, &subject, &target.channel, channels)?;
    let command = target.command.ok_or_else(|| {
        invalid(
            document,
            format!("the {subject} declares no `command`: each target names one"),
        )
    })?;
    check_download_command(document, &subject, &command, channel.is_some())?;
    let image = match target.image.as_deref() {
        Some(image) => Some(check_download_image(document, &subject, directory, image)?),
        None => None,
    };
    for (member, name) in [
        ("pre_download", target.pre_download.as_deref()),
        ("post_download", target.post_download.as_deref()),
    ] {
        if let Some(name) = name {
            check_download_hook(document, &subject, member, name)?;
        }
    }
    let success = check_download_success(document, &subject, &target.success)?;
    Ok(Target {
        name: name.to_owned(),
        channel,
        command,
        image,
        pre_download: target.pre_download,
        post_download: target.post_download,
        success,
    })
}

fn check_download_channel(
    document: &Path,
    subject: &str,
    declared: &Present,
    channels: &[ChannelEntryFile],
) -> Result<Option<String>, DiscoveryError> {
    let Some(declared) = declared.0.as_ref() else {
        return Ok(None);
    };
    let Value::String(channel) = declared else {
        return Err(invalid(
            document,
            format!(
                "the {subject} declares a `channel` that is not a string: {declared}, and a \
                 target either omits the member to use no HAND UART or names one channel"
            ),
        ));
    };
    if CanonicalChannel::parse(channel).is_some() {
        return Ok(Some(channel.clone()));
    }
    if !is_usable_channel_alias(channel) {
        return Err(invalid(
            document,
            format!(
                "the {subject} names `{channel}`, which is not a usable channel alias: it must \
                 be non-empty, contain no ASCII whitespace and not be of the form \
                 serial:<digits> or swd:<digits>"
            ),
        ));
    }
    match channels
        .iter()
        .find(|entry| entry.alias.as_deref() == Some(channel.as_str()))
    {
        Some(_) => Ok(Some(channel.clone())),
        None => Err(invalid(
            document,
            format!(
                "the {subject} names `{channel}`, which is neither a valid channel locator nor an \
                 alias this document's channels declare"
            ),
        )),
    }
}

fn check_download_command(
    document: &Path,
    subject: &str,
    command: &[String],
    uart: bool,
) -> Result<(), DiscoveryError> {
    let Some(program) = command.first() else {
        return Err(invalid(
            document,
            format!("the {subject}'s command is empty: it is a non-empty array of strings"),
        ));
    };
    if program.is_empty()
        || program
            .chars()
            .all(|character| character.is_ascii_whitespace())
    {
        return Err(invalid(
            document,
            format!(
                "the {subject}'s command's first element is empty: it names the program to run"
            ),
        ));
    }
    for (index, element) in command.iter().enumerate() {
        check_download_placeholders(document, subject, element, index == 0, uart)?;
    }
    Ok(())
}

const TOOL_DIR: &str = "tool_dir";

fn check_download_placeholders(
    document: &Path,
    subject: &str,
    element: &str,
    first: bool,
    uart: bool,
) -> Result<(), DiscoveryError> {
    let bytes = element.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'{' => {
                let Some(offset) = element[index + 1..].find('}') else {
                    return Err(invalid(
                        document,
                        format!("the {subject}'s `{{` in `{element}` never closes"),
                    ));
                };
                let close = index + 1 + offset;
                let name = &element[index + 1..close];
                if name.contains('{') {
                    return Err(invalid(
                        document,
                        format!("the {subject}'s `{{` in `{element}` never closes"),
                    ));
                }
                if name == TOOL_DIR && first {
                    return Err(invalid(
                        document,
                        format!(
                            "the {subject}'s `{{tool_dir}}` in `{element}` is an argument \
                             placeholder: the first element names the program, so `{{tool_dir}}` \
                             may appear only in the second and later elements"
                        ),
                    ));
                }
                let admitted = if first {
                    matches!(name, "port" | "baud_rate" | "image")
                } else {
                    matches!(name, "port" | "baud_rate" | "image" | TOOL_DIR)
                };
                if !admitted {
                    return Err(invalid(
                        document,
                        format!(
                            "the {subject}'s `{{{name}}}` is not one of {}",
                            if first {
                                "port, baud_rate and image"
                            } else {
                                "port, baud_rate, image and tool_dir"
                            }
                        ),
                    ));
                }
                if !uart && matches!(name, "port" | "baud_rate") {
                    return Err(invalid(
                        document,
                        format!(
                            "the {subject}'s `{{{name}}}` in `{element}` needs a declared \
                             `channel`: this target uses no HAND UART, so it has no port or \
                             baud rate to render"
                        ),
                    ));
                }
                index = close + 1;
            }
            b'}' => {
                return Err(invalid(
                    document,
                    format!("the {subject}'s `}}` in `{element}` closes nothing"),
                ))
            }
            _ => index += 1,
        }
    }
    Ok(())
}

fn check_download_image(
    document: &Path,
    subject: &str,
    directory: &Path,
    image: &str,
) -> Result<PathBuf, DiscoveryError> {
    if image.is_empty()
        || image
            .chars()
            .all(|character| character.is_ascii_whitespace())
    {
        return Err(invalid(
            document,
            format!("the {subject}'s `image` is empty: it is a path relative to the document"),
        ));
    }
    let declared = Path::new(image);
    if declared.is_absolute() {
        return Err(invalid(
            document,
            format!(
                "the {subject}'s image {} must be a path relative to the document",
                readable(declared)
            ),
        ));
    }
    Ok(directory.join(declared))
}

fn check_download_hook(
    document: &Path,
    subject: &str,
    member: &str,
    name: &str,
) -> Result<(), DiscoveryError> {
    let mut characters = name.chars();
    let starts = characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_');
    let shaped =
        starts && characters.all(|character| character.is_ascii_alphanumeric() || character == '_');
    if shaped {
        return Ok(());
    }
    Err(invalid(
        document,
        format!(
            "the {subject}'s `{member}` `{name}` is not a function name: it must match \
             [A-Za-z_][A-Za-z0-9_]*"
        ),
    ))
}

/// Judge one target's declared `success` evidence, answering what its run enforces.
///
/// An absent member answers `None`, which is the whole of "this target is not
/// verified": a document that declares no evidence keeps the exit status as the only
/// fact that decides its run, exactly as before the member existed. Present, the
/// value is judged for shape only - whether the programmer really prints the text
/// belongs to the run that captures its output - and an object that names no stream
/// is refused rather than read as a verification that verifies nothing.
fn check_download_success(
    document: &Path,
    subject: &str,
    declared: &Present,
) -> Result<Option<SuccessEvidence>, DiscoveryError> {
    let Some(value) = declared.0.as_ref() else {
        return Ok(None);
    };
    let Value::Object(members) = value else {
        return Err(invalid(
            document,
            format!(
                "the {subject}'s `success` is not an object: it carries `stdout`, `stderr` or \
                 both"
            ),
        ));
    };
    let mut evidence = SuccessEvidence {
        stdout: None,
        stderr: None,
    };
    for (member, slot) in [
        ("stdout", &mut evidence.stdout),
        ("stderr", &mut evidence.stderr),
    ] {
        let Some(found) = members.get(member) else {
            continue;
        };
        let Some(text) = found.as_str() else {
            return Err(invalid(
                document,
                format!("the {subject}'s `success` member `{member}` is not a string"),
            ));
        };
        if text.is_empty()
            || text
                .chars()
                .all(|character| character.is_ascii_whitespace())
        {
            return Err(invalid(
                document,
                format!(
                    "the {subject}'s `success` member `{member}` is blank: an empty text matches \
                     every output, so it would report success for a run that printed nothing"
                ),
            ));
        }
        if text.len() > EVIDENCE_TAIL_BYTES {
            return Err(invalid(
                document,
                format!(
                    "the {subject}'s `success` member `{member}` is {} bytes, longer than the \
                     {EVIDENCE_TAIL_BYTES}-byte tail the run searches, so no run could ever \
                     carry it there",
                    text.len()
                ),
            ));
        }
        *slot = Some(text.to_owned());
    }
    if evidence.stdout.is_none() && evidence.stderr.is_none() {
        return Err(invalid(
            document,
            format!(
                "the {subject}'s `success` names neither `stdout` nor `stderr`: a target that \
                 declares evidence demands the text at least one stream carries"
            ),
        ));
    }
    Ok(Some(evidence))
}

fn parse_document(document: &Path, text: &str) -> Result<ParsedDocument, DiscoveryError> {
    let Envelope(tree) = serde_json::from_str(text).map_err(|error| {
        DiscoveryError::config_invalid(format!(
            "cannot parse the plugin document {}: {error}",
            readable(document)
        ))
    })?;
    let Value::Object(object) = tree else {
        return Err(DiscoveryError::config_invalid(format!(
            "the plugin document is one JSON object, but {} is not an object",
            readable(document)
        )));
    };
    let parsed: Document = match serde_json::from_value(Value::Object(object)) {
        Ok(parsed) => parsed,
        Err(_) => serde_json::from_str(text).map_err(|error| {
            DiscoveryError::config_invalid(format!(
                "cannot parse the plugin document {}: {error}",
                readable(document)
            ))
        })?,
    };
    if parsed.version.as_deref() == Some("") {
        return Err(invalid(
            document,
            "the plugin document declares an empty `version`: it is a non-empty string",
        ));
    }
    if parsed.model.is_empty()
        || parsed
            .model
            .chars()
            .any(|character| character.is_ascii_whitespace())
    {
        return Err(invalid(
            document,
            format!(
                "invalid plugin model `{}`: it must be non-empty and contain no ASCII \
                 whitespace",
                parsed.model
            ),
        ));
    }
    let declared = Path::new(&parsed.script);
    if declared.is_absolute() {
        return Err(invalid(
            document,
            format!(
                "the plugin document declares an absolute `script` path {}: `script` is a \
                 path relative to the document",
                readable(declared)
            ),
        ));
    }
    let directory = document.parent().unwrap_or_else(|| Path::new(""));
    let joined = directory.join(declared);
    Ok(ParsedDocument {
        version: parsed.version,
        model: parsed.model,
        declared_script: parsed.script,
        script: joined,
        channels: parsed.channels,
        carriers: parsed.carriers.0,
        download: parsed.download.0,
    })
}

fn check_rest(
    document: &Path,
    directory: &Path,
    parsed: &ParsedDocument,
) -> Result<(Vec<CarrierEntry>, Option<Download>), DiscoveryError> {
    check_channels(document, &parsed.channels)?;
    let carriers = check_carriers(document, parsed.carriers.clone())?;
    check_board_carrier_channels(document, &carriers, &parsed.channels)?;
    let download = check_download(
        document,
        directory,
        parsed.download.clone(),
        &parsed.channels,
    )?;
    Ok((carriers, download))
}

fn check_carriers(
    document: &Path,
    declared: Option<Value>,
) -> Result<Vec<CarrierEntry>, DiscoveryError> {
    let Some(declared) = declared else {
        return Ok(Vec::new());
    };
    let Value::Array(elements) = declared else {
        return Err(invalid(
            document,
            "the `carriers` member must be an array of carrier entries",
        ));
    };
    let mut carriers = Vec::with_capacity(elements.len());
    let mut declared_channels: BTreeSet<CanonicalChannel> = BTreeSet::new();
    for (index, element) in elements.iter().enumerate() {
        let Value::Object(members) = element else {
            return Err(invalid(
                document,
                format!(
                    "the `carriers` element {index} is not a JSON object: each element is one \
                     carrier entry"
                ),
            ));
        };
        let subject = carrier_subject(members, index);
        let device = device_member(document, &subject, members)?;
        let mut members = members.clone();
        members.remove("device");
        let carrier = match device {
            CarrierDevice::Attached { .. } => {
                let file: AttachedCarrierFile = serde_json::from_value(Value::Object(members))
                    .map_err(|error| {
                        invalid(document, format!("the {subject} is not valid: {error}"))
                    })?;
                if file.vid == 0 || file.pid == 0 {
                    return Err(invalid(
                        document,
                        format!(
                            "the {subject} declares a zero USB vendor id (0x{:04x}) or product id \
                             (0x{:04x}): both name the device the board carries",
                            file.vid, file.pid
                        ),
                    ));
                }
                if file.vid == HAND_VID && file.pid == HAND_PID {
                    return Err(invalid(
                        document,
                        format!(
                            "the {subject} declares 0x{HAND_VID:04x}:0x{HAND_PID:04x}, which is the \
                             board's own USB identity: a carrier names a device attached to the board, \
                             not the board itself"
                        ),
                    ));
                }
                if let Some(serial) = &file.serial {
                    if !is_printable_ascii(serial) {
                        return Err(invalid(
                            document,
                            format!(
                                "the {subject} declares a `serial` {serial:?} that is not printable ASCII"
                            ),
                        ));
                    }
                }
                CarrierEntry {
                    channel: file.channel,
                    device: CarrierDevice::Attached {
                        vid: file.vid,
                        pid: file.pid,
                        interface: file.interface,
                        serial: file.serial,
                    },
                }
            }
            CarrierDevice::Board { peripheral, .. } => {
                let file: BoardCarrierFile = serde_json::from_value(Value::Object(members))
                    .map_err(|error| {
                        invalid(document, format!("the {subject} is not valid: {error}"))
                    })?;
                if file.peripheral != peripheral.as_str() {
                    return Err(invalid(
                        document,
                        format!(
                            "the {subject} declares `peripheral` `{}`, which this version does not \
                             define: the firmware instantiates `{}`",
                            file.peripheral,
                            peripheral.as_str()
                        ),
                    ));
                }
                for (role, pin) in [("tx", file.tx), ("rx", file.rx)] {
                    if !(0..=255).contains(&pin) {
                        return Err(invalid(
                            document,
                            format!(
                                "the {subject} declares `{role}` {pin}, which is not a pin: a pin \
                                 is an integer from 0 to 255"
                            ),
                        ));
                    }
                }
                CarrierEntry {
                    channel: file.channel,
                    device: CarrierDevice::Board {
                        peripheral,
                        tx: u8::try_from(file.tx).expect("the range check above bounded the pin"),
                        rx: u8::try_from(file.rx).expect("the range check above bounded the pin"),
                    },
                }
            }
        };
        let channel = check_carrier_channel(document, &subject, &carrier.channel)?;
        if !declared_channels.insert(channel) {
            return Err(invalid(
                document,
                format!(
                    "the {subject} names `{}`, which another carrier entry already \
                     declares: a channel locator names at most one carrier",
                    carrier.channel
                ),
            ));
        }
        carriers.push(carrier);
    }
    Ok(carriers)
}

fn device_member(
    document: &Path,
    subject: &str,
    members: &serde_json::Map<String, Value>,
) -> Result<CarrierDevice, DiscoveryError> {
    let Some(declared) = members.get("device") else {
        return Err(invalid(
            document,
            format!("the {subject} declares no `device`: each entry names `attached` or `board`"),
        ));
    };
    let Value::String(name) = declared else {
        return Err(invalid(
            document,
            format!(
                "the {subject} declares a `device` that is not a string: {declared}, and the \
                 member names `attached` or `board`"
            ),
        ));
    };
    match name.as_str() {
        "attached" => Ok(CarrierDevice::Attached {
            vid: 0,
            pid: 0,
            interface: 0,
            serial: None,
        }),
        "board" => Ok(CarrierDevice::Board {
            peripheral: CarrierPeripheral::Uart,
            tx: 0,
            rx: 0,
        }),
        other => Err(invalid(
            document,
            format!(
                "the {subject} declares `device` `{other}`, which is not a device kind: an \
                 entry names `attached` or `board`"
            ),
        )),
    }
}

fn check_carrier_channel(
    document: &Path,
    subject: &str,
    declared: &str,
) -> Result<CanonicalChannel, DiscoveryError> {
    CanonicalChannel::parse(declared).ok_or_else(|| {
        invalid(
            document,
            format!(
                "the {subject} declares `{declared}`, which is not a channel locator: expected a \
                 locator of the form `word:number`, where `word` is a channel word and \
                 `number` is a decimal number without leading zeros"
            ),
        )
    })
}

fn check_board_carrier_channels(
    document: &Path,
    carriers: &[CarrierEntry],
    channels: &[ChannelEntryFile],
) -> Result<(), DiscoveryError> {
    for carrier in carriers {
        let CarrierDevice::Board { peripheral, .. } = &carrier.device else {
            continue;
        };
        let Some(entry) = channels
            .iter()
            .find(|entry| entry.channel == carrier.channel)
        else {
            continue;
        };
        let channel = CanonicalChannel::parse(&carrier.channel)
            .expect("check_carriers checked every carrier locator");
        crate::channel::config::judge_members(document, channel, peripheral.transport(), entry)?;
        crate::channel::config::judge_flow_control(document, channel, true, entry)?;
    }
    Ok(())
}

fn carrier_subject(members: &serde_json::Map<String, Value>, index: usize) -> String {
    entry_subject(members, index, "channel", "carrier entry for")
}

pub(crate) fn document_error(document: &Path, error: &std::io::Error) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "cannot read the plugin document {}: {error}",
        readable(document)
    ))
}

pub(crate) fn script_error(
    document: &Path,
    script: &Path,
    error: &std::io::Error,
) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "cannot read the plugin script {} declared by {}: {error}",
        readable(script),
        readable(document)
    ))
}

fn read_script(document: &Path, script: &Path) -> Result<Option<String>, DiscoveryError> {
    let metadata = match fs::metadata(script) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(script_error(document, script, &error)),
    };
    if !metadata.is_file() {
        return Err(DiscoveryError::config_invalid(format!(
            "the plugin script {} declared by {} is not a regular file",
            readable(script),
            readable(document)
        )));
    }
    fs::read_to_string(script)
        .map(Some)
        .map_err(|error| script_error(document, script, &error))
}

fn missing_script(document: &Path, script: &Path) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "cannot read the plugin script {} declared by {}: the file does not exist",
        readable(script),
        readable(document)
    ))
}

fn check_channels(document: &Path, channels: &[ChannelEntryFile]) -> Result<(), DiscoveryError> {
    let mut declared: BTreeSet<CanonicalChannel> = BTreeSet::new();
    let mut aliases: HashMap<&str, &str> = HashMap::new();
    for entry in channels {
        let channel = CanonicalChannel::parse(&entry.channel).ok_or_else(|| {
            invalid(
                document,
                format!(
                    "invalid channel locator `{}`: expected a locator of the form `word:number`, \
                     where `word` is a channel word and `number` is a decimal number without \
                     leading zeros",
                    entry.channel
                ),
            )
        })?;
        if !declared.insert(channel) {
            return Err(invalid(
                document,
                format!("channel `{channel}` is declared more than once"),
            ));
        }
        let Some(alias) = entry.alias.as_deref() else {
            continue;
        };
        if names_repl_channel(alias) {
            return Err(refuse_repl_alias(document, alias));
        }
        validate_alias(document, &entry.channel, alias)?;
        if let Some(previous) = aliases.insert(alias, &entry.channel) {
            return Err(invalid(
                document,
                format!(
                    "channel alias `{alias}` is configured more than once: {previous} and \
                     {0} both claim it",
                    entry.channel
                ),
            ));
        }
    }
    Ok(())
}

fn refuse_repl_alias(document: &Path, alias: &str) -> DiscoveryError {
    invalid(
        document,
        format!(
            "channel alias `{alias}` names the board's REPL `{REPL_CHANNEL}`: the document \
             may not rename it"
        ),
    )
}

fn names_repl_channel(alias: &str) -> bool {
    CanonicalChannel::parse(alias) == Some(REPL_CHANNEL)
}

fn validate_alias(document: &Path, channel: &str, alias: &str) -> Result<(), DiscoveryError> {
    if is_usable_channel_alias(alias) {
        return Ok(());
    }
    if !is_reserved_channel_name(alias) {
        return Err(invalid(
            document,
            format!(
                "invalid channel alias `{alias}` on {channel}: it must be non-empty and contain \
                 no ASCII whitespace"
            ),
        ));
    }
    Err(invalid(
        document,
        format!(
            "invalid channel alias `{alias}` on {channel}: names of the form \
             serial:<digits> or swd:<digits> are reserved for canonical channels"
        ),
    ))
}

fn sibling_import(source: &str, directory: &Path) -> Option<(String, PathBuf)> {
    for statement in source.lines().map(str::trim) {
        for module in imported_modules(statement) {
            if let Some(provider) = provides(directory, module) {
                return Some((statement.to_owned(), provider));
            }
        }
    }
    None
}

fn imported_modules(statement: &str) -> Vec<&str> {
    if let Some(rest) = statement.strip_prefix("import ") {
        return rest
            .split(',')
            .filter_map(|item| item.split_whitespace().next())
            .collect();
    }
    let Some(rest) = statement.strip_prefix("from ") else {
        return Vec::new();
    };
    let Some((module, names)) = rest.split_once(" import ") else {
        return Vec::new();
    };
    let module = module.trim();
    if module.chars().all(|character| character == '.') {
        return names
            .split(',')
            .map(|name| {
                name.trim()
                    .trim_matches(|character| character == '(' || character == ')')
            })
            .filter(|name| !name.is_empty() && *name != "*")
            .collect();
    }
    vec![module]
}

fn provides(directory: &Path, module: &str) -> Option<PathBuf> {
    let dots = module
        .chars()
        .take_while(|character| *character == '.')
        .count();
    let rest = &module[dots..];
    if rest.is_empty() {
        return None;
    }
    let base = if dots == 0 {
        directory.to_path_buf()
    } else {
        directory.ancestors().nth(dots - 1)?.to_path_buf()
    };
    let mut candidate = base;
    for segment in rest.split('.') {
        if segment.is_empty() {
            return None;
        }
        candidate.push(segment);
    }
    let module_file = candidate.with_extension("py");
    if module_file.is_file() {
        return Some(module_file);
    }
    let package = candidate.join("__init__.py");
    package.is_file().then_some(package)
}

fn invalid(document: &Path, detail: impl std::fmt::Display) -> DiscoveryError {
    DiscoveryError::config_invalid(format!("{detail} in {}", readable(document)))
}

#[cfg(test)]
mod tests;
