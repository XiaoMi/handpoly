pub mod channel;
pub mod device;
pub mod document;
pub mod error;
pub mod rpc;
pub mod status;

mod serde_helpers;

pub use channel::{
    is_reserved_channel_name, is_usable_channel_alias, CanonicalChannel, ChannelAttachAck,
    ChannelAttachParams, ChannelData, ChannelDataParams, ChannelEntry, ChannelInputParams,
    ChannelInputRefusedParams, ChannelLeaseParams, ChannelLeasePhase, ChannelLeasePort,
    ChannelLendParams, ChannelLendResult, ChannelList, ChannelListParams, ChannelReadParams,
    ChannelReadResult, ChannelReleaseParams, ChannelReleaseResult, ChannelSendParams,
    ChannelSendResult, ChannelState, ChannelTail, ChannelTransport, LendDocument, TailParseError,
    METHOD_CHANNEL_ATTACH, METHOD_CHANNEL_LEND, METHOD_CHANNEL_LIST, METHOD_CHANNEL_READ,
    METHOD_CHANNEL_RELEASE, METHOD_CHANNEL_SEND, NOTIFICATION_CHANNEL_DATA,
    NOTIFICATION_CHANNEL_INPUT, NOTIFICATION_CHANNEL_INPUT_END, NOTIFICATION_CHANNEL_INPUT_REFUSED,
    NOTIFICATION_CHANNEL_LEASE,
};
pub use device::{
    render_call_expression, Bytes, CallArg, CallSource, Device, DeviceList, DeviceProvisionParams,
    DeviceProvisionResult, DeviceReadParams, DeviceReadResult, DeviceRunParams, DeviceRunResult,
    DeviceStatusEntry, DeviceStatusParams, DeviceStatusResult, MpRuntimeStatus,
};
pub use document::{
    ChannelEntryFile, Download, FlowControl, Parity, SuccessEvidence, Target, EVIDENCE_TAIL_BYTES,
};
pub use error::{ErrorKind, ErrorPayload};
pub use rpc::{
    ProtocolKind, Request, RequestId, Response, RpcError, DOMAIN_ERROR, INTERNAL_ERROR,
    INVALID_REQUEST, JSONRPC_VERSION, METHOD_NOT_FOUND, PARSE_ERROR,
};
pub use status::{DaemonStatus, StopResult};

pub const PROTOCOL_VERSION: u16 = 1;

pub const METHOD_DAEMON_STATUS: &str = "daemon.status";

pub const METHOD_DAEMON_STOP: &str = "daemon.stop";

pub const METHOD_DEVICE_LIST: &str = "device.list";

pub const METHOD_DEVICE_STATUS: &str = "device.status";

pub const METHOD_DEVICE_PROVISION: &str = "device.provision";

pub const METHOD_DEVICE_READ: &str = "device.read";

pub const METHOD_DEVICE_RUN: &str = "device.run";

#[cfg(test)]
mod tests {
    use super::{
        METHOD_CHANNEL_ATTACH, METHOD_CHANNEL_LEND, METHOD_CHANNEL_LIST, METHOD_CHANNEL_READ,
        METHOD_CHANNEL_RELEASE, METHOD_CHANNEL_SEND, METHOD_DAEMON_STATUS, METHOD_DAEMON_STOP,
        METHOD_DEVICE_LIST, METHOD_DEVICE_PROVISION, METHOD_DEVICE_READ, METHOD_DEVICE_RUN,
        METHOD_DEVICE_STATUS, NOTIFICATION_CHANNEL_DATA, NOTIFICATION_CHANNEL_INPUT,
        NOTIFICATION_CHANNEL_INPUT_END, NOTIFICATION_CHANNEL_INPUT_REFUSED,
        NOTIFICATION_CHANNEL_LEASE, PROTOCOL_VERSION,
    };

    /// The wire names are shared by both ends as constants, so a rename would be
    /// invisible to every round-trip test; only this assertion pins them.
    #[test]
    fn wire_names_are_namespaced_and_stable() {
        assert_eq!(METHOD_DAEMON_STATUS, "daemon.status");
        assert_eq!(METHOD_DAEMON_STOP, "daemon.stop");
        assert_eq!(METHOD_DEVICE_LIST, "device.list");
        assert_eq!(METHOD_DEVICE_STATUS, "device.status");
        assert_eq!(METHOD_DEVICE_PROVISION, "device.provision");
        assert_eq!(METHOD_DEVICE_READ, "device.read");
        assert_eq!(METHOD_DEVICE_RUN, "device.run");
        assert_eq!(METHOD_CHANNEL_LIST, "channel.list");
        assert_eq!(METHOD_CHANNEL_READ, "channel.read");
        assert_eq!(METHOD_CHANNEL_ATTACH, "channel.attach");
        assert_eq!(METHOD_CHANNEL_SEND, "channel.send");
        assert_eq!(METHOD_CHANNEL_LEND, "channel.lend");
        assert_eq!(METHOD_CHANNEL_RELEASE, "channel.release");
        assert_eq!(NOTIFICATION_CHANNEL_DATA, "channel.data");
        assert_eq!(NOTIFICATION_CHANNEL_INPUT, "channel.input");
        assert_eq!(NOTIFICATION_CHANNEL_INPUT_END, "channel.inputEnd");
        assert_eq!(NOTIFICATION_CHANNEL_LEASE, "channel.lease");
        assert_eq!(NOTIFICATION_CHANNEL_INPUT_REFUSED, "channel.inputRefused");
        assert_eq!(PROTOCOL_VERSION, 1, "adding methods is backward compatible");
    }
}
