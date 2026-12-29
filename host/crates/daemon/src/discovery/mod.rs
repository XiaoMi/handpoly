//! Device discovery: read-only USB metadata and the enumerated board list.
//!
//! Discovery enumerates USB serial interfaces on every request; it never opens a
//! port, so a board whose control link is busy is still reported. A failure is a
//! [`DiscoveryError`] carrying one of the two domain kinds: `config-invalid` for
//! a host the operator has to fix, and `device-discovery-failed` for USB
//! metadata.

use std::collections::{BTreeMap, BTreeSet};

use hand_contracts::{Device, DeviceList, ErrorKind, ErrorPayload};
use serialport::{SerialPortInfo, SerialPortType};

use crate::control::Board;

/// Whether `value` is a board identity: 16 uppercase hexadecimal digits.
#[must_use]
pub fn is_hw_id(value: &str) -> bool {
    value.len() == 16
        && value
            .chars()
            .all(|character| character.is_ascii_digit() || ('A'..='F').contains(&character))
}

/// USB vendor ID every HAND board reports.
pub const HAND_VID: u16 = 0x2e8a;

/// USB product ID every HAND board reports.
pub const HAND_PID: u16 = 0x0009;

/// The control CDC interface; interface 0 carries the control link.
pub const CONTROL_INTERFACE: u8 = 0;

/// A daemon command failure with its stable kind and operator-facing detail.
///
/// The same type carries identity/discovery failures and the channel command
/// failures (`channel-*`) the manager reports, so every IPC client sees one
/// structured error shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryError {
    /// A `config-invalid`, `device-discovery-failed`, `channel-*` or internal kind.
    pub kind: ErrorKind,
    /// Human-readable explanation naming the file, port or cause.
    pub message: String,
    /// Suggested next step, when one is known.
    pub hint: Option<String>,
}

impl DiscoveryError {
    /// An identity configuration failure.
    #[must_use]
    pub fn config_invalid(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::ConfigInvalid,
            message: message.into(),
            hint: None,
        }
    }

    /// A USB metadata or projection failure.
    #[must_use]
    pub fn discovery_failed(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::DeviceDiscoveryFailed,
            message: message.into(),
            hint: None,
        }
    }

    /// A channel failure carrying one of the `channel-*` domain kinds.
    #[must_use]
    pub(crate) fn channel(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            hint: None,
        }
    }

    /// A failure inside the daemon that is not the caller's fault.
    #[must_use]
    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Internal,
            message: message.into(),
            hint: None,
        }
    }

    /// The same failure with a suggested next step.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// The payload this failure carries in `error.data` and on stderr.
    #[must_use]
    pub fn payload(&self) -> ErrorPayload {
        ErrorPayload {
            kind: self.kind,
            message: self.message.clone(),
            hint: self.hint.clone(),
        }
    }

    /// The JSON-RPC `error.message` summary for this failure.
    ///
    /// `error.data` carries the precise kind and detail; this is the rewordable
    /// summary, so a channel failure is not described as device discovery.
    #[must_use]
    pub const fn rpc_message(&self) -> &'static str {
        match self.kind {
            ErrorKind::ConfigInvalid => "invalid identity configuration",
            ErrorKind::ChannelAttributionAmbiguous => "channel attribution is ambiguous",
            ErrorKind::ChannelNotFound => "channel not found",
            ErrorKind::ChannelOffline => "channel is offline",
            ErrorKind::ChannelClientTooSlow => "channel client cannot keep up",
            ErrorKind::ChannelLent => "channel is lent to another client",
            ErrorKind::InvalidRequest => "invalid request",
            ErrorKind::Internal => "internal daemon error",
            ErrorKind::DeviceDiscoveryFailed => "device discovery failed",
            ErrorKind::DeviceProvisionFailed => "device provisioning failed",
            // The remaining kinds are client-side or protocol ones, which a
            // domain failure never carries; blaming no subsystem is safer than
            // mislabelling one.
            _ => "internal daemon error",
        }
    }
}

impl std::fmt::Display for DiscoveryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for DiscoveryError {}

/// The board hardware IDs a set of enumerated ports reports.
///
/// Only HAND control interfaces count, so a CH344 and every unrelated port are
/// ignored. A matching control interface whose serial is missing or not a valid
/// `hw_id` is a discovery failure rather than a silent omission. Repeated
/// reports of one board - for example a host that lists the same interface
/// twice - collapse to one identity. The result is sorted and unique.
///
/// Nothing here opens a port; only the metadata the host already enumerated is
/// read.
///
/// # Errors
/// Fails as `device-discovery-failed` when a HAND control interface reports no
/// serial, or one that is not 16 uppercase hexadecimal digits.
pub fn project_ports(ports: &[SerialPortInfo]) -> Result<Vec<String>, DiscoveryError> {
    let mut hardware_ids: BTreeSet<String> = BTreeSet::new();
    for port in ports {
        match control_serial(port) {
            None => continue,
            Some(Ok(serial)) => {
                hardware_ids.insert(serial.to_owned());
            }
            Some(Err(error)) => return Err(error),
        }
    }
    Ok(hardware_ids.into_iter().collect())
}

/// The board hardware ID each enumerated control interface belongs to, beside
/// the operating-system port name that interface reports.
///
/// The filters and failures are exactly [`project_ports`]'s: only HAND control
/// interfaces count, and a matching interface with a missing or malformed serial
/// fails discovery instead of disappearing. Repeated reports of one hardware ID
/// collapse to the port name that sorts first, so the answer cannot depend on
/// enumeration order. No port is opened and no platform's device-path convention
/// is branched on; the port name is carried through as the host reported it.
///
/// # Errors
/// Fails as `device-discovery-failed` when a HAND control interface reports no
/// serial, or one that is not 16 uppercase hexadecimal digits.
pub fn project_port_map(
    ports: &[SerialPortInfo],
) -> Result<BTreeMap<String, String>, DiscoveryError> {
    project_interface_map(ports, CONTROL_INTERFACE)
}

/// The `hw_id -> port name` projection of one USB interface, for the boards that
/// report it.
///
/// The filter, the serial validation and the sorted-first-wins rule keep the
/// control projection from drifting from the identity projection.
///
/// # Errors
/// Fails as `device-discovery-failed` when a matching interface reports no
/// serial, or one that is not 16 uppercase hexadecimal digits.
fn project_interface_map(
    ports: &[SerialPortInfo],
    interface: u8,
) -> Result<BTreeMap<String, String>, DiscoveryError> {
    let mut port_map = BTreeMap::new();
    for port in ports {
        match interface_serial(port, interface) {
            None => continue,
            Some(Ok(serial)) => {
                port_map
                    .entry(serial.to_owned())
                    .and_modify(|name: &mut String| {
                        if port.port_name < *name {
                            *name = port.port_name.clone();
                        }
                    })
                    .or_insert_with(|| port.port_name.clone());
            }
            Some(Err(error)) => return Err(error),
        }
    }
    Ok(port_map)
}

/// The serial a port reports on `interface`, or `None` when the port is not that
/// HAND interface.
///
/// Sharing the filter and its two failures keeps every projection from drifting
/// apart, and names the interface that reported the bad serial rather than
/// assuming which one a caller asked for. Attribution reuses it for the board's
/// own DUT serial interface, so `swd:0` follows the control filter exactly.
pub(crate) fn interface_serial(
    port: &SerialPortInfo,
    interface: u8,
) -> Option<Result<&str, DiscoveryError>> {
    let SerialPortType::UsbPort(usb) = &port.port_type else {
        return None;
    };
    if usb.vid != HAND_VID || usb.pid != HAND_PID || usb.interface != Some(interface) {
        return None;
    }
    let role = interface_role(interface);
    Some(match usb.serial_number.as_deref() {
        Some(serial) if is_hw_id(serial) => Ok(serial),
        Some(serial) => Err(DiscoveryError::discovery_failed(format!(
            "the HAND {role} interface {} reports the malformed serial `{serial}`; \
             expected 16 uppercase hexadecimal digits",
            port.port_name
        ))),
        None => Err(DiscoveryError::discovery_failed(format!(
            "the HAND {role} interface {} reports no USB serial",
            port.port_name
        ))),
    })
}

/// The role an interface number plays, as a failure message names it.
fn interface_role(interface: u8) -> &'static str {
    match interface {
        CONTROL_INTERFACE => "control",
        _ => "serial",
    }
}

/// The control serial a port reports, or `None` when the port is not a HAND
/// control interface.
///
/// Sharing the filter and its two failures keeps [`project_ports`] and
/// [`project_port_map`] from drifting apart.
fn control_serial(port: &SerialPortInfo) -> Option<Result<&str, DiscoveryError>> {
    interface_serial(port, CONTROL_INTERFACE)
}

/// One entry per enumerated board; the cached package decides `dut` and
/// `configured`.
///
/// A board whose cached package validated uses its package's `model` as `dut` and
/// reports `configured` true; any other board forms an implicit DUT whose `dut`
/// is its `hw_id`. No host file contributes an entry, and a board that does not
/// enumerate is not listed, because nothing on the host declares a board. The
/// result is sorted by `dut`, then `hw_id`.
#[must_use]
pub fn reconcile(boards: &[Board]) -> DeviceList {
    let devices = boards
        .iter()
        .map(|board| Device {
            dut: board.model.clone().unwrap_or_else(|| board.hw_id.clone()),
            hw_id: board.hw_id.clone(),
            online: true,
            configured: board.model.is_some(),
        })
        .collect();
    DeviceList::new(devices).sorted()
}

/// The production `hw_id -> control port name` projection.
///
/// One USB enumeration, read-only: it opens no port and reads no control link,
/// so `device status` can find its ports without first claiming them.
///
/// # Errors
/// Fails as `device-discovery-failed` when enumeration fails or a HAND control
/// interface reports a missing or malformed serial.
pub fn discover_port_map() -> Result<BTreeMap<String, String>, DiscoveryError> {
    let ports = enumerate()?;
    project_port_map(&ports)
}

/// The control-port projection of one USB enumeration.
///
/// # Errors
/// Fails as `device-discovery-failed` when enumeration fails or a HAND control
/// interface reports a missing or malformed serial.
pub(crate) fn discover_interface_maps() -> Result<InterfaceMaps, DiscoveryError> {
    let ports = enumerate()?;
    Ok(InterfaceMaps {
        ports: project_port_map(&ports)?,
    })
}

/// One board's control-port projection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct InterfaceMaps {
    /// Board `hw_id` to the port its control interface enumerates on.
    pub ports: BTreeMap<String, String>,
}

/// One USB serial enumeration, with the failure every projection reports.
fn enumerate() -> Result<Vec<SerialPortInfo>, DiscoveryError> {
    serialport::available_ports().map_err(|error| {
        DiscoveryError::discovery_failed(format!("cannot enumerate USB serial interfaces: {error}"))
            .with_hint("check that this host exposes USB serial metadata, then retry")
    })
}

/// The boundary `device.list` dispatches through.
///
/// Production uses [`SystemDiscovery`]; tests inject a fake so the serve loop
/// can be driven without USB hardware. `snapshot` runs synchronously on the
/// daemon's runtime and reads the boards the enumeration and the package cache
/// answered - no control read and no port is opened - so implementations must
/// return quickly; slow hardware work belongs off that thread.
pub trait Discovery: Send + Sync {
    /// The list one bench snapshot answers with.
    ///
    /// # Errors
    /// Fails as `device-discovery-failed` for a fault of this implementation's
    /// own.
    fn snapshot(&self, boards: &[Board]) -> Result<DeviceList, DiscoveryError>;
}

/// Production discovery: the enumerated boards, named by their cached models.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemDiscovery;

impl Discovery for SystemDiscovery {
    fn snapshot(&self, boards: &[Board]) -> Result<DeviceList, DiscoveryError> {
        Ok(reconcile(boards))
    }
}

#[cfg(test)]
mod tests;
