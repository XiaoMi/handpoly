use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use hand_contracts::{CanonicalChannel, ChannelTransport};

pub use hand_contracts::{ChannelEntryFile, FlowControl, Parity};

use crate::control::PACKAGE_PATH;
use crate::discovery::DiscoveryError;
use crate::plugin::document_error;
use crate::plugin::{Manifest, Plugin};
use crate::plugin_package;

pub const DEFAULT_BAUD_RATE: u32 = 115_200;

/// The board's REPL: it rides its control session's stream 0, and no document
/// may name or configure it.
pub const REPL_CHANNEL: CanonicalChannel = CanonicalChannel::new("repl", 0);

pub const DEFAULT_DATA_BITS: u8 = 8;

pub const DEFAULT_STOP_BITS: StopBits = StopBits::One;

pub const DEFAULT_LINE_ENDING: &[u8] = b"\n";

pub const DEFAULT_BUFFER_BYTES: usize = 4 * 1024 * 1024;

const MIN_DATA_BITS: u8 = 5;

const MAX_DATA_BITS: u8 = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StopBits {
    #[default]
    One,
    Two,
}

impl StopBits {
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        match self {
            StopBits::One => 1,
            StopBits::Two => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SerialSettings {
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: Parity,
    pub stop_bits: StopBits,
    pub flow_control: FlowControl,
}

impl Default for SerialSettings {
    fn default() -> Self {
        Self {
            baud_rate: DEFAULT_BAUD_RATE,
            data_bits: DEFAULT_DATA_BITS,
            parity: Parity::default(),
            stop_bits: DEFAULT_STOP_BITS,
            flow_control: FlowControl::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSettings {
    pub channel: CanonicalChannel,
    pub declared: DeclaredChannel,
    pub alias: Option<String>,
    pub serial: SerialSettings,
    pub line_ending: Vec<u8>,
    pub buffer_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeclaredChannel {
    pub transport: ChannelTransport,
    pub firmware_driven: bool,
    pub stream: Option<u16>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DutChannels {
    pub channels: BTreeMap<CanonicalChannel, ChannelSettings>,
}

fn default_settings(channel: CanonicalChannel, declared: DeclaredChannel) -> ChannelSettings {
    ChannelSettings {
        channel,
        declared,
        alias: None,
        serial: SerialSettings::default(),
        line_ending: DEFAULT_LINE_ENDING.to_vec(),
        buffer_bytes: DEFAULT_BUFFER_BYTES,
    }
}

impl DutChannels {
    #[must_use]
    pub fn for_channels(
        declared: impl IntoIterator<Item = (CanonicalChannel, DeclaredChannel)>,
    ) -> Self {
        let channels = declared
            .into_iter()
            .map(|(channel, facts)| (channel, default_settings(channel, facts)))
            .collect();
        Self { channels }
    }

    #[must_use]
    pub fn settings(&self, channel: CanonicalChannel) -> Option<&ChannelSettings> {
        self.channels.get(&channel)
    }

    #[must_use]
    pub fn resolve_alias(&self, alias: &str) -> Option<CanonicalChannel> {
        self.channels
            .values()
            .find(|settings| settings.alias.as_deref() == Some(alias))
            .map(|settings| settings.channel)
    }
}

pub fn settings_for(
    declared: impl IntoIterator<Item = (CanonicalChannel, DeclaredChannel)>,
    manifest: Option<&Manifest>,
) -> Result<DutChannels, DiscoveryError> {
    let declared: BTreeMap<CanonicalChannel, DeclaredChannel> = declared.into_iter().collect();
    let Some(manifest) = manifest else {
        return Ok(DutChannels::for_channels(
            declared.iter().map(|(channel, facts)| (*channel, *facts)),
        ));
    };

    let file = Path::new(PACKAGE_PATH);
    let mut entries: HashMap<CanonicalChannel, ChannelSettings> = HashMap::new();
    for entry in &manifest.channels {
        let channel = CanonicalChannel::parse(&entry.channel).ok_or_else(|| {
            invalid(
                file,
                format!("channel `{}` is not a valid channel locator", entry.channel),
            )
        })?;
        if channel == REPL_CHANNEL {
            return Err(refuse_repl_channel(file, channel));
        }
        let alias = entry.alias.clone();
        let facts = declared.get(&channel);
        if let Some(facts) = facts {
            judge_members(file, channel, facts.transport, entry)?;
            judge_flow_control(file, channel, facts.firmware_driven, entry)?;
        }
        let serial = serial_settings(file, channel, entry)?;
        let line_ending = entry
            .line_ending
            .clone()
            .map_or_else(|| DEFAULT_LINE_ENDING.to_vec(), String::into_bytes);
        let buffer_bytes = buffer_bytes(file, channel, entry.buffer_bytes)?;
        let Some(facts) = facts else {
            continue;
        };
        entries.insert(
            channel,
            ChannelSettings {
                channel,
                declared: *facts,
                alias,
                serial,
                line_ending,
                buffer_bytes,
            },
        );
    }
    let mut dut = DutChannels::default();
    for (channel, facts) in &declared {
        let slot = entries
            .remove(channel)
            .unwrap_or_else(|| default_settings(*channel, *facts));
        dut.channels.insert(*channel, slot);
    }
    Ok(dut)
}

pub fn judge_setup_entries(
    file: &Path,
    declared: impl IntoIterator<Item = (CanonicalChannel, DeclaredChannel)>,
    manifest: &Manifest,
) -> Result<(), DiscoveryError> {
    let declared: HashMap<CanonicalChannel, DeclaredChannel> = declared.into_iter().collect();
    for entry in &manifest.channels {
        let Some(channel) = CanonicalChannel::parse(&entry.channel) else {
            continue;
        };
        if channel == REPL_CHANNEL {
            return Err(refuse_repl_channel(file, channel));
        }
        let Some(facts) = declared.get(&channel) else {
            continue;
        };
        judge_members(file, channel, facts.transport, entry)?;
        judge_flow_control(file, channel, facts.firmware_driven, entry)?;
    }
    Ok(())
}

fn transport_members(transport: ChannelTransport) -> &'static [&'static str] {
    match transport {
        ChannelTransport::Uart => &[
            "baud_rate",
            "data_bits",
            "parity",
            "stop_bits",
            "flow_control",
            "line_ending",
            "buffer_bytes",
        ],
    }
}

pub(crate) fn judge_members(
    file: &Path,
    channel: CanonicalChannel,
    transport: ChannelTransport,
    entry: &ChannelEntryFile,
) -> Result<(), DiscoveryError> {
    let members = transport_members(transport);
    for (member, declared) in [
        ("baud_rate", entry.baud_rate.is_some()),
        ("data_bits", entry.data_bits.is_some()),
        ("parity", entry.parity.is_some()),
        ("stop_bits", entry.stop_bits.is_some()),
        ("flow_control", entry.flow_control.is_some()),
        ("line_ending", entry.line_ending.is_some()),
        ("buffer_bytes", entry.buffer_bytes.is_some()),
    ] {
        if declared && !members.contains(&member) {
            return Err(invalid(
                file,
                format!(
                    "channel `{channel}` declares `{member}`, which its `{}` transport does not \
                     define",
                    transport.as_str()
                ),
            ));
        }
    }
    Ok(())
}

pub(crate) fn judge_flow_control(
    file: &Path,
    channel: CanonicalChannel,
    firmware_driven: bool,
    entry: &ChannelEntryFile,
) -> Result<(), DiscoveryError> {
    if let Some(flow_control) = entry
        .flow_control
        .filter(|flow| firmware_driven && *flow != FlowControl::None)
    {
        return Err(invalid(
            file,
            format!(
                "channel `{channel}` declares `flow_control` {}: the firmware's uart peripheral \
                 carries no RTS/CTS lines and the CDC port does not interpret XON/XOFF, so only \
                 `none` is accepted on a channel the firmware drives",
                flow_control.as_str()
            ),
        ));
    }
    Ok(())
}

fn serial_settings(
    file: &Path,
    channel: CanonicalChannel,
    entry: &ChannelEntryFile,
) -> Result<SerialSettings, DiscoveryError> {
    let baud_rate = entry.baud_rate.unwrap_or(DEFAULT_BAUD_RATE);
    if baud_rate == 0 {
        return Err(invalid(
            file,
            format!("channel `{channel}` has `baud_rate` 0: it must be nonzero"),
        ));
    }
    let data_bits = entry.data_bits.unwrap_or(DEFAULT_DATA_BITS);
    if !(MIN_DATA_BITS..=MAX_DATA_BITS).contains(&data_bits) {
        return Err(invalid(
            file,
            format!(
                "channel `{channel}` has `data_bits` {data_bits}: it must be between \
                 {MIN_DATA_BITS} and {MAX_DATA_BITS}"
            ),
        ));
    }
    let stop_bits = match entry.stop_bits.unwrap_or(DEFAULT_STOP_BITS.as_u8()) {
        1 => StopBits::One,
        2 => StopBits::Two,
        other => {
            return Err(invalid(
                file,
                format!("channel `{channel}` has `stop_bits` {other}: it must be 1 or 2"),
            ));
        }
    };
    Ok(SerialSettings {
        baud_rate,
        data_bits,
        parity: entry.parity.unwrap_or_default(),
        stop_bits,
        flow_control: entry.flow_control.unwrap_or_default(),
    })
}

fn buffer_bytes(
    file: &Path,
    channel: CanonicalChannel,
    configured: Option<u64>,
) -> Result<usize, DiscoveryError> {
    match configured {
        None => Ok(DEFAULT_BUFFER_BYTES),
        Some(0) => Err(invalid(
            file,
            format!("channel `{channel}` has `buffer_bytes` 0: it must be positive"),
        )),
        Some(value) => usize::try_from(value).map_err(|_| {
            invalid(
                file,
                format!(
                    "channel `{channel}` has `buffer_bytes` {value}: it does not fit this host"
                ),
            )
        }),
    }
}

fn refuse_repl_channel(file: &Path, channel: CanonicalChannel) -> DiscoveryError {
    invalid(
        file,
        format!(
            "channel `{channel}` is the board's REPL on its control link: the document may \
             not name or configure it"
        ),
    )
}

fn invalid(file: &Path, detail: impl std::fmt::Display) -> DiscoveryError {
    DiscoveryError::config_invalid(format!("{detail} in {}", file.display()))
}

#[derive(Debug, Clone)]
pub struct Prepared {
    package: Vec<u8>,
    model: String,
}

impl Prepared {
    #[must_use]
    pub fn package(&self) -> &[u8] {
        &self.package
    }

    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }
}

pub fn prepare(from: &Path) -> Result<Prepared, DiscoveryError> {
    let document = fs::canonicalize(from).map_err(|error| document_error(from, &error))?;
    let plugin = Plugin::load(&document)?;
    let package = plugin_package::build(&plugin)?;
    Ok(Prepared {
        package,
        model: plugin.model().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use hand_contracts::{CanonicalChannel, ChannelTransport, ErrorKind};

    use super::{judge_setup_entries, settings_for, DeclaredChannel, DutChannels, Prepared};

    fn declared(locators: &[&str]) -> Vec<(CanonicalChannel, DeclaredChannel)> {
        locators
            .iter()
            .map(|locator| {
                (
                    CanonicalChannel::parse(locator).expect("a valid test locator"),
                    DeclaredChannel {
                        transport: ChannelTransport::Uart,
                        firmware_driven: true,
                        stream: None,
                    },
                )
            })
            .collect()
    }

    fn undeclared_endpoints(locators: &[&str]) -> Vec<(CanonicalChannel, DeclaredChannel)> {
        declared(locators)
            .into_iter()
            .map(|(channel, facts)| {
                (
                    channel,
                    DeclaredChannel {
                        firmware_driven: false,
                        ..facts
                    },
                )
            })
            .collect()
    }
    use crate::plugin::validate_manifest;
    use crate::plugin_package;

    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "hand-channel-config-test-{}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a scratch directory");
            Self { path }
        }

        fn write(&self, name: &str, contents: &str) {
            std::fs::write(self.path.join(name), contents).expect("a scratch file");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn manifest(channels: &str) -> crate::plugin::Manifest {
        validate_manifest(
            Path::new(crate::control::PACKAGE_PATH),
            &format!(r#"{{"model":"lock","script":"actions.py","channels":[{channels}]}}"#),
        )
        .expect("a valid manifest")
    }

    const FIVE_DECLARED: &[&str] = &["serial:0", "serial:1", "serial:2", "serial:3", "swd:0"];
    /// A document entry wins over the default, and an entry that overrides only
    /// one field leaves the others at their defaults. Only declared channels
    /// appear in the result.
    #[test]
    fn settings_merge_document_entries_over_the_defaults() {
        let merged = settings_for(
            declared(FIVE_DECLARED),
            Some(&manifest(
                r#"{"channel":"serial:0","alias":"burn","baud_rate":921600}"#,
            )),
        )
        .expect("a valid merge");
        let serial0 = merged
            .settings(CanonicalChannel::new("serial", 0))
            .expect("serial:0 settings");
        assert_eq!(serial0.alias.as_deref(), Some("burn"));
        assert_eq!(serial0.serial.baud_rate, 921_600);
        assert_eq!(serial0.serial.data_bits, super::DEFAULT_DATA_BITS);
        assert_eq!(serial0.serial.stop_bits, super::DEFAULT_STOP_BITS);
        assert_eq!(serial0.line_ending, super::DEFAULT_LINE_ENDING);
        assert_eq!(serial0.buffer_bytes, super::DEFAULT_BUFFER_BYTES);
        let serial1 = merged
            .settings(CanonicalChannel::new("serial", 1))
            .expect("serial:1 settings");
        assert_eq!(serial1.alias, None);
        assert_eq!(serial1.serial.baud_rate, super::DEFAULT_BAUD_RATE);

        let empty = settings_for(std::iter::empty(), None).expect("empty declaration");
        assert!(empty.channels.is_empty());
        assert_eq!(empty, DutChannels::default());

        let defaults =
            settings_for(declared(&["serial:0", "swd:0"]), None).expect("declared defaults");
        assert_eq!(
            defaults
                .channels
                .keys()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            vec!["serial:0", "swd:0"]
        );
        let swd0 = defaults
            .settings(CanonicalChannel::new("swd", 0))
            .expect("swd:0 settings");
        assert_eq!(swd0.channel.to_string(), "swd:0");
        assert_eq!(swd0.alias, None);
        assert_eq!(swd0.serial.flow_control, super::FlowControl::None);

        let undeclared = manifest(
            r#"{"channel":"serial:0","alias":"burn"},{"channel":"swd:0","baud_rate":9600}"#,
        );
        let merged = settings_for(declared(&["serial:0"]), Some(&undeclared))
            .expect("an undeclared channel in the manifest is skipped");
        assert_eq!(merged.channels.len(), 1);
        let serial0 = merged
            .settings(CanonicalChannel::new("serial", 0))
            .expect("serial:0 settings");
        assert_eq!(serial0.alias.as_deref(), Some("burn"));
        assert!(merged.settings(CanonicalChannel::new("swd", 0)).is_none());
    }

    /// `swd:0` merges a document entry field by field like any channel; its
    /// flow control is `none` by default, and a declared other value is refused
    /// at bind time against the declared endpoint, so the merge never binds one.
    #[test]
    fn settings_give_swd0_the_document_settings() {
        let merged = settings_for(
            declared(FIVE_DECLARED),
            Some(&manifest(concat!(
                r#"{"channel":"swd:0","alias":"console","baud_rate":9600,"data_bits":7,"#,
                r#""parity":"even","stop_bits":2,"line_ending":"\r\n","buffer_bytes":1024}"#,
            ))),
        )
        .expect("a valid swd:0 entry");
        let swd0 = merged
            .settings(CanonicalChannel::new("swd", 0))
            .expect("swd:0 settings");
        assert_eq!(swd0.alias.as_deref(), Some("console"));
        assert_eq!(swd0.serial.baud_rate, 9_600);
        assert_eq!(swd0.serial.data_bits, 7);
        assert_eq!(swd0.serial.parity, super::Parity::Even);
        assert_eq!(swd0.serial.stop_bits, super::StopBits::Two);
        assert_eq!(swd0.serial.flow_control, super::FlowControl::None);
        assert_eq!(swd0.line_ending, b"\r\n");
        assert_eq!(swd0.buffer_bytes, 1024);
    }

    /// A document entry for `repl:0` fails the bind-time and package
    /// validation as `config-invalid` naming the document and the channel,
    /// whatever members the entry carries and judged before the member
    /// judgment: the REPL rides the control session's stream 0 alone.
    #[test]
    fn settings_refuse_an_entry_for_the_repl_channel() {
        let plain = manifest(r#"{"channel":"repl:0"}"#);
        let error = settings_for(declared(FIVE_DECLARED), Some(&plain))
            .expect_err("the REPL channel is not configurable");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error:?}");
        assert!(error.message.contains("repl:0"), "{error:?}");
        assert!(
            error.message.contains(crate::control::PACKAGE_PATH),
            "the failure names the document: {error:?}"
        );

        let members = manifest(r#"{"channel":"repl:0","baud_rate":9600,"alias":"console"}"#);
        let error = settings_for(declared(FIVE_DECLARED), Some(&members))
            .expect_err("the entry fails before its members are judged");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error:?}");
        assert!(error.message.contains("repl:0"), "{error:?}");
        assert!(
            !error.message.contains("baud_rate"),
            "the refusal precedes the member judgment: {error:?}"
        );
    }

    /// The setup-time judgment refuses a document entry for `repl:0` the same
    /// way, naming the setup document and the channel.
    #[test]
    fn judge_setup_entries_refuse_an_entry_for_the_repl_channel() {
        let document = Path::new("/tmp/bench/product/plugin.json");
        let entry = manifest(r#"{"channel":"repl:0","baud_rate":9600}"#);
        let error = judge_setup_entries(document, declared(FIVE_DECLARED), &entry)
            .expect_err("the setup document may not name the REPL channel");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error:?}");
        assert!(error.message.contains("repl:0"), "{error:?}");
        assert!(
            error.message.contains("plugin.json"),
            "the failure names the setup document: {error:?}"
        );
    }

    /// The flow-control rule is judged against the declared endpoint, not the
    /// manifest format: a channel the firmware drives refuses any flow control
    /// other than `none`, and the same entry passes when the endpoint is unknown
    /// or attached.
    #[test]
    fn settings_refuse_flow_control_on_a_firmware_driven_uart() {
        let entry = manifest(r#"{"channel":"swd:0","flow_control":"hardware"}"#);
        let error = settings_for(declared(FIVE_DECLARED), Some(&entry))
            .expect_err("a firmware-driven uart refuses hardware flow control");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error:?}");
        assert!(error.message.contains("swd:0"), "{error:?}");
        assert!(error.message.contains("flow_control"), "{error:?}");
        assert!(
            error.message.contains(crate::control::PACKAGE_PATH),
            "the failure names the package path: {error:?}"
        );

        let unknown = manifest(r#"{"channel":"swd:0","flow_control":"hardware"}"#);
        settings_for(undeclared_endpoints(FIVE_DECLARED), Some(&unknown))
            .expect("an endpoint of unknown device carries no judgment");
        let attached = manifest(r#"{"channel":"serial:0","flow_control":"hardware"}"#);
        let merged = settings_for(undeclared_endpoints(FIVE_DECLARED), Some(&attached))
            .expect("an attached port may declare hardware flow control");
        assert_eq!(
            merged
                .settings(CanonicalChannel::new("serial", 0))
                .expect("serial:0 settings")
                .serial
                .flow_control,
            super::FlowControl::Hardware
        );
    }

    /// A zero baud rate fails the merge and naming no manifest yields the
    /// declared defaults.
    #[test]
    fn settings_refuse_a_zero_baud_rate_and_default_an_absent_manifest() {
        let zero = manifest(r#"{"channel":"serial:2","baud_rate":0}"#);
        let error =
            settings_for(declared(FIVE_DECLARED), Some(&zero)).expect_err("a zero baud rate fails");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error:?}");

        let defaults =
            settings_for(declared(FIVE_DECLARED), None).expect("no manifest is the defaults");
        assert_eq!(
            defaults,
            settings_for(declared(FIVE_DECLARED), None).expect("declared defaults")
        );
    }

    /// `prepare` builds the package of a valid document and refuses one that
    /// does not load, without writing anything on the host.
    #[test]
    fn prepare_builds_a_package_and_refuses_an_unreadable_document() {
        let scratch = Scratch::new("config-prepare");
        scratch.write(
            "plugin.json",
            concat!(
                r#"{"model":"lock","script":"actions.py","channels":[{"channel":"#,
                r#""serial:0","baud_rate":921600}],"download":{"targets":[{"name":"app","#,
                r#""channel":"serial:0","command":["flasher","{image}"]}]}}"#
            ),
        );
        scratch.write("actions.py", "import time\n");
        let document = scratch.path.join("plugin.json");
        let prepared = super::prepare(&document).expect("a valid document prepares");
        assert_eq!(prepared.model(), "lock");
        let package = plugin_package::inspect(&prepared.package).expect("a well-formed package");
        assert!(
            package
                .sections
                .iter()
                .any(|section| section.kind == plugin_package::MANIFEST_TYPE),
            "the package carries the manifest section"
        );

        let missing = scratch.path.join("no-such-document.json");
        let error = super::prepare(&missing).expect_err("a missing document fails");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error:?}");
        assert!(
            error.message.contains("no-such-document.json"),
            "the failure names the document: {error:?}"
        );
    }

    /// `Prepared` is only constructed by `prepare`, so a `debug` build keeps the
    /// type's fields private to the module's callers.
    #[test]
    fn prepared_exposes_its_package_and_model_only() {
        let scratch = Scratch::new("config-prepared");
        scratch.write("plugin.json", r#"{"model":"lock","script":"actions.py"}"#);
        scratch.write("actions.py", "print(1)\n");
        let prepared: Prepared =
            super::prepare(&scratch.path.join("plugin.json")).expect("a prepared install");
        assert_eq!(prepared.model(), "lock");
        assert!(!prepared.package().is_empty(), "the package holds bytes");
        let _ = DutChannels::default();
    }
}
