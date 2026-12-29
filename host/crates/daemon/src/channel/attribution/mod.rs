use std::collections::{BTreeMap, HashSet};

use hand_contracts::{CanonicalChannel, ErrorKind};
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, Transport,
};

use super::config::{DeclaredChannel, DutChannels};
use crate::control::{Board, PACKAGE_PATH};
use crate::discovery::{DiscoveryError, CONTROL_INTERFACE, HAND_PID, HAND_VID};
use crate::plugin::{CarrierDevice, CarrierEntry};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbPort {
    pub path: String,
    pub hw_id: String,
    pub vid: u16,
    pub pid: u16,
    pub serial: String,
    pub interface: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributedChannel {
    pub port: Option<String>,
    pub declared: DeclaredChannel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub hw_id: String,
    channels: BTreeMap<CanonicalChannel, AttributedChannel>,
}

impl Binding {
    #[must_use]
    pub fn new(
        hw_id: impl Into<String>,
        channels: BTreeMap<CanonicalChannel, AttributedChannel>,
    ) -> Self {
        Self {
            hw_id: hw_id.into(),
            channels,
        }
    }

    pub fn channels(&self) -> impl Iterator<Item = (CanonicalChannel, &AttributedChannel)> {
        self.channels
            .iter()
            .map(|(channel, attributed)| (*channel, attributed))
    }

    #[must_use]
    pub fn port_for(&self, channel: CanonicalChannel) -> Option<Option<&str>> {
        self.channels
            .get(&channel)
            .map(|attributed| attributed.port.as_deref())
    }

    #[must_use]
    pub fn dut_channels(&self) -> DutChannels {
        DutChannels::for_channels(
            self.channels
                .iter()
                .map(|(channel, attributed)| (*channel, attributed.declared)),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attributed {
    pub binding: Binding,
    pub channels: DutChannels,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingAttribution {
    pub binding: Binding,
    pub reasons: BTreeMap<CanonicalChannel, String>,
    pub error: DiscoveryError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttributionError {
    Missing(Box<MissingAttribution>),
    Conflict(DiscoveryError),
}

impl AttributionError {
    #[must_use]
    pub fn into_discovery_error(self) -> DiscoveryError {
        match self {
            Self::Missing(missing) => missing.error,
            Self::Conflict(error) => error,
        }
    }
}

enum DeclarationFailure {
    Missing(String),
    Conflict(DiscoveryError),
}

pub fn attribute(
    board: &Board,
    description: &DescribeResult,
    ports: &[UsbPort],
) -> Result<Attributed, AttributionError> {
    validate_description(board, description).map_err(AttributionError::Conflict)?;

    let mut unique_ports = Vec::with_capacity(ports.len());
    for port in ports {
        if !unique_ports.contains(port) {
            unique_ports.push(port.clone());
        }
    }

    let mut ordered: Vec<(CanonicalChannel, &ChannelDeclaration)> = description
        .channels
        .iter()
        .map(|declaration| {
            let locator = CanonicalChannel::parse(&declaration.channel)
                .expect("validate_description checked every locator");
            (locator, declaration)
        })
        .collect();
    ordered.sort_by_key(|(locator, _)| *locator);

    let mut channels = BTreeMap::new();
    let mut bound_paths = HashSet::new();
    let mut conflicts: Vec<DiscoveryError> = Vec::new();
    let mut missing_reasons: BTreeMap<CanonicalChannel, String> = BTreeMap::new();

    for (locator, declaration) in ordered {
        let declared = declared_channel(declaration);
        match attribute_declaration(board, declaration, &unique_ports) {
            Ok(Some(assigned)) => {
                if !bound_paths.insert(assigned.clone()) {
                    conflicts.push(ambiguous(
                        format!(
                            "board {0}: channel `{1}` resolved to OS port `{assigned}`, which another declared channel already claimed",
                            board.hw_id, declaration.channel
                        ),
                    ));
                }
                channels.insert(
                    locator,
                    AttributedChannel {
                        port: Some(assigned),
                        declared,
                    },
                );
            }
            Ok(None) => {
                channels.insert(
                    locator,
                    AttributedChannel {
                        port: None,
                        declared,
                    },
                );
            }
            Err(DeclarationFailure::Missing(detail)) => {
                channels.insert(
                    locator,
                    AttributedChannel {
                        port: None,
                        declared,
                    },
                );
                missing_reasons.insert(locator, detail);
            }
            Err(DeclarationFailure::Conflict(error)) => {
                conflicts.push(error);
            }
        }
    }

    if !conflicts.is_empty() {
        let combined = combine_errors(conflicts);
        return Err(AttributionError::Conflict(combined));
    }

    if !missing_reasons.is_empty() {
        let combined = combine_messages(missing_reasons.values());
        let binding = Binding::new(board.hw_id.clone(), channels);
        return Err(AttributionError::Missing(Box::new(MissingAttribution {
            binding,
            reasons: missing_reasons,
            error: combined,
        })));
    }

    let binding = Binding::new(board.hw_id.clone(), channels);
    let dut_channels = binding.dut_channels();
    Ok(Attributed {
        binding,
        channels: dut_channels,
    })
}

fn combine_errors(errors: Vec<DiscoveryError>) -> DiscoveryError {
    if errors.len() == 1 {
        return errors.into_iter().next().expect("one error");
    }
    let message = errors
        .into_iter()
        .map(|error| error.message)
        .collect::<Vec<_>>()
        .join("; ");
    ambiguous(message)
}

fn combine_messages<'a>(messages: impl Iterator<Item = &'a String>) -> DiscoveryError {
    let joined = messages.cloned().collect::<Vec<_>>().join("; ");
    ambiguous(joined)
}

pub(crate) fn declared_channel(declaration: &ChannelDeclaration) -> DeclaredChannel {
    let (firmware_driven, stream) = match &declaration.endpoint {
        Endpoint::Usb { device, .. } => (matches!(device, EndpointDevice::Board), None),
        Endpoint::Control { stream } => (true, Some(*stream)),
    };
    DeclaredChannel {
        transport: contract_transport(declaration.transport),
        firmware_driven,
        stream,
    }
}

fn contract_transport(transport: Transport) -> hand_contracts::ChannelTransport {
    match transport {
        Transport::Uart => hand_contracts::ChannelTransport::Uart,
    }
}

fn validate_description(board: &Board, description: &DescribeResult) -> Result<(), DiscoveryError> {
    if description.board.is_empty() || !is_printable_ascii(&description.board) {
        return Err(ambiguous(
            format!(
                "board {}: board.describe reported an invalid board identifier `{:?}`; expected non-empty printable ASCII text",
                board.hw_id, description.board
            ),
        ));
    }

    let mut seen = HashSet::new();
    let mut seen_streams = HashSet::new();
    for declaration in &description.channels {
        let Some(locator) = CanonicalChannel::parse(&declaration.channel) else {
            return Err(ambiguous(format!(
                "board {}: board.describe declared invalid channel locator `{}`",
                board.hw_id, declaration.channel
            )));
        };
        if !seen.insert(locator) {
            return Err(ambiguous(format!(
                "board {}: board.describe declared duplicate channel `{}`",
                board.hw_id, declaration.channel
            )));
        }
        if let Endpoint::Control { stream } = &declaration.endpoint {
            if !seen_streams.insert(*stream) {
                return Err(ambiguous(format!(
                    "board {}: channel `{}` names control stream {stream}, which another \
                     declared channel already names; two channels may not share one stream",
                    board.hw_id, declaration.channel
                )));
            }
        }
        validate_declaration(board, declaration)?;
    }
    Ok(())
}

fn validate_declaration(
    board: &Board,
    declaration: &ChannelDeclaration,
) -> Result<(), DiscoveryError> {
    if declaration.transport != Transport::Uart {
        return Err(ambiguous(format!(
            "board {}: channel `{}` declares transport `{}`, which this daemon does not implement",
            board.hw_id,
            declaration.channel,
            declaration.transport.as_str()
        )));
    }
    let Endpoint::Usb {
        device,
        interface,
        vid,
        pid,
        serial,
    } = &declaration.endpoint
    else {
        return Ok(());
    };
    match device {
        EndpointDevice::Board => {
            if *interface == CONTROL_INTERFACE {
                return Err(ambiguous(
                    format!(
                        "board {}: channel `{}` names the board's control USB interface {CONTROL_INTERFACE}",
                        board.hw_id, declaration.channel
                    ),
                ));
            }
        }
        EndpointDevice::Attached => {
            let (Some(vid), Some(pid)) = (*vid, *pid) else {
                return Err(ambiguous(format!(
                    "board {}: channel `{}` declares no device identity",
                    board.hw_id, declaration.channel
                )));
            };
            if vid == 0 || pid == 0 {
                return Err(ambiguous(format!(
                    "board {}: channel `{}` has zero USB vid (0x{vid:04x}) or pid (0x{pid:04x})",
                    board.hw_id, declaration.channel
                )));
            }
            if vid == HAND_VID && pid == HAND_PID {
                return Err(ambiguous(
                    format!(
                        "board {}: channel `{}` (0x{vid:04x}:0x{pid:04x}) impersonates the HAND board's USB VID/PID (0x{HAND_VID:04x}:0x{HAND_PID:04x})",
                        board.hw_id, declaration.channel
                    ),
                ));
            }
            if let Some(serial) = serial {
                if !is_printable_ascii(serial) {
                    return Err(ambiguous(format!(
                        "board {}: channel `{}` has non-printable USB serial {:?}",
                        board.hw_id, declaration.channel, serial
                    )));
                }
            }
        }
    }
    Ok(())
}

fn joined_paths<'a>(ports: impl IntoIterator<Item = &'a UsbPort>) -> String {
    ports
        .into_iter()
        .map(|port| port.path.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn missing_interface_failure(
    board: &Board,
    declaration: &ChannelDeclaration,
    missing: &[&UsbPort],
    identity: Option<(u16, u16)>,
) -> Option<DeclarationFailure> {
    if missing.is_empty() {
        return None;
    }
    let paths = joined_paths(missing.iter().copied());
    let detail = match identity {
        None => format!(
            "board {}: channel `{}` matched port(s) ({paths}) with missing USB interface metadata",
            board.hw_id, declaration.channel
        ),
        Some((vid, pid)) => format!(
            "board {}: channel `{}` (0x{vid:04x}:0x{pid:04x}) matched port(s) ({paths}) with missing USB interface metadata",
            board.hw_id, declaration.channel
        ),
    };
    Some(DeclarationFailure::Missing(detail))
}

fn attribute_declaration(
    board: &Board,
    declaration: &ChannelDeclaration,
    ports: &[UsbPort],
) -> Result<Option<String>, DeclarationFailure> {
    if let Endpoint::Control { stream: _ } = &declaration.endpoint {
        return Ok(None);
    }
    let Endpoint::Usb {
        device,
        interface,
        vid,
        pid,
        serial,
    } = &declaration.endpoint
    else {
        unreachable!("a control endpoint returns above")
    };
    match device {
        EndpointDevice::Board => {
            let missing_interface: Vec<&UsbPort> = ports
                .iter()
                .filter(|port| {
                    port.vid == HAND_VID
                        && port.pid == HAND_PID
                        && port.hw_id == board.hw_id
                        && port.interface.is_none()
                })
                .collect();
            if let Some(failure) =
                missing_interface_failure(board, declaration, &missing_interface, None)
            {
                return Err(failure);
            }

            let matched: Vec<&UsbPort> = ports
                .iter()
                .filter(|port| {
                    port.vid == HAND_VID
                        && port.pid == HAND_PID
                        && port.hw_id == board.hw_id
                        && port.interface == Some(*interface)
                })
                .collect();
            match matched.as_slice() {
                [] => Ok(None),
                [port] => Ok(Some(port.path.clone())),
                many => Err(DeclarationFailure::Conflict(ambiguous(format!(
                    "board {}: channel `{}` interface {interface} matched {} distinct ports ({})",
                    board.hw_id,
                    declaration.channel,
                    many.len(),
                    joined_paths(many.iter().copied())
                )))),
            }
        }
        EndpointDevice::Attached => {
            let (Some(vid), Some(pid)) = (*vid, *pid) else {
                return Err(DeclarationFailure::Missing(format!(
                    "board {}: channel `{}` declares no device identity",
                    board.hw_id, declaration.channel
                )));
            };
            let device_ports: Vec<&UsbPort> = ports
                .iter()
                .filter(|port| {
                    port.vid == vid
                        && port.pid == pid
                        && serial
                            .as_deref()
                            .is_none_or(|want| port.serial.eq_ignore_ascii_case(want))
                })
                .collect();

            let missing_interface: Vec<&UsbPort> = device_ports
                .iter()
                .copied()
                .filter(|port| port.interface.is_none())
                .collect();
            if let Some(failure) =
                missing_interface_failure(board, declaration, &missing_interface, Some((vid, pid)))
            {
                return Err(failure);
            }

            let matched: Vec<&UsbPort> = device_ports
                .into_iter()
                .filter(|port| port.interface == Some(*interface))
                .collect();

            match matched.as_slice() {
                [] => Err(DeclarationFailure::Missing(format!(
                    "board {}: channel `{}` (0x{vid:04x}:0x{pid:04x}) matched no enumerated port",
                    board.hw_id, declaration.channel
                ))),
                [port] => Ok(Some(port.path.clone())),
                many => {
                    let remedy = if serial.is_none() {
                        "; specify the device's `serial` in the declaration to disambiguate"
                    } else {
                        ""
                    };
                    Err(DeclarationFailure::Conflict(ambiguous(format!(
                        "board {}: channel `{}` (0x{vid:04x}:0x{pid:04x}) matched {} ports ({}){remedy}",
                        board.hw_id,
                        declaration.channel,
                        many.len(),
                        joined_paths(many.iter().copied())
                    ))))
                }
            }
        }
    }
}

pub fn overlay(
    baseline: &DescribeResult,
    carriers: &[CarrierEntry],
) -> Result<DescribeResult, DiscoveryError> {
    let mut overlaid = baseline.clone();
    for carrier in carriers {
        if CanonicalChannel::parse(&carrier.channel).is_none() {
            return Err(DiscoveryError::config_invalid(format!(
                "the product document {PACKAGE_PATH} declares `{}`, which is not a channel \
                 locator",
                carrier.channel
            )));
        }
        let CarrierDevice::Attached {
            vid: carrier_vid,
            pid: carrier_pid,
            interface: carrier_interface,
            serial: carrier_serial,
        } = &carrier.device
        else {
            continue;
        };
        let position = overlaid
            .channels
            .iter()
            .position(|declaration| declaration.channel == carrier.channel);
        let Some(position) = position else {
            overlaid.channels.push(ChannelDeclaration {
                channel: carrier.channel.clone(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: *carrier_interface,
                    vid: Some(*carrier_vid),
                    pid: Some(*carrier_pid),
                    serial: carrier_serial.clone(),
                },
            });
            continue;
        };
        let declaration = &mut overlaid.channels[position];
        if let Endpoint::Control { stream } = &declaration.endpoint {
            return Err(DiscoveryError::config_invalid(format!(
                "the product document {PACKAGE_PATH} declares a carrier for `{}`, which the \
                 board carries on its control link as stream {stream}: a carrier names a \
                 device attached to the board, and a control-link stream cannot be a device",
                carrier.channel
            )));
        }
        let Endpoint::Usb {
            device,
            interface: declared_interface,
            vid: declared_vid,
            pid: declared_pid,
            serial: declared_serial,
        } = &declaration.endpoint
        else {
            unreachable!("a control endpoint is refused above")
        };
        if *device == EndpointDevice::Board {
            return Err(DiscoveryError::config_invalid(format!(
                "the product document {PACKAGE_PATH} declares a carrier for `{}`, which \
                 the board declares as one of its own channels: a carrier names a device \
                 attached to the board, and the board's own channels it states alone",
                carrier.channel
            )));
        }
        let (Some(baseline_vid), Some(baseline_pid)) = (*declared_vid, *declared_pid) else {
            return Err(DiscoveryError::config_invalid(format!(
                "the product document {PACKAGE_PATH} declares a carrier for `{}`, which the \
                 board declares without a device identity: a carrier names a device attached \
                 to the board",
                carrier.channel
            )));
        };
        if *carrier_vid != baseline_vid
            || *carrier_pid != baseline_pid
            || *carrier_interface != *declared_interface
        {
            return Err(DiscoveryError::config_invalid(format!(
                "the product document {PACKAGE_PATH} declares a carrier for `{}` \
                 (0x{:04x}:0x{:04x}, interface {}) that differs from the board's own declaration \
                 (0x{:04x}:0x{:04x}, interface {}): a carrier may add only a serial to a channel \
                 the board declares",
                carrier.channel,
                carrier_vid,
                carrier_pid,
                carrier_interface,
                baseline_vid,
                baseline_pid,
                declared_interface
            )));
        }
        if let (Some(declared), Some(added)) = (declared_serial, carrier_serial) {
            if declared != added {
                return Err(DiscoveryError::config_invalid(format!(
                    "the product document {PACKAGE_PATH} declares a carrier for `{}` with serial \
                     {added:?}, which differs from the serial {declared:?} the board's own \
                     declaration already carries: a carrier may add only a serial the board does \
                     not declare",
                    carrier.channel
                )));
            }
        }
        let Endpoint::Usb { serial, .. } = &mut declaration.endpoint else {
            unreachable!("a control endpoint is refused above")
        };
        if serial.is_none() {
            *serial = carrier_serial.clone();
        }
    }
    Ok(overlaid)
}

pub(crate) fn is_printable_ascii(value: &str) -> bool {
    value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

fn ambiguous(message: String) -> DiscoveryError {
    DiscoveryError::channel(ErrorKind::ChannelAttributionAmbiguous, message)
}

#[cfg(test)]
mod tests;
