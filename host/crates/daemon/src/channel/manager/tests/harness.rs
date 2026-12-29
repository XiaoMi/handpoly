use std::collections::HashMap;

use std::future::Future;

use std::path::{Path, PathBuf};

use std::pin::Pin;

use std::sync::{Arc, Mutex};

use std::time::Duration;

use hand_contracts::channel::{
    ChannelLeaseParams, ChannelLendParams, ChannelLendResult, ChannelReleaseParams,
};

use hand_contracts::{CanonicalChannel, ChannelState};

use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};

use tokio::sync::watch;

use tokio::time::sleep;

use super::super::{
    Attachment, ChannelManager, ChannelStatus, DeliveryItem, Owner, PackageSource, PortEnumerator,
    State,
};

pub(super) use super::super::{OPEN_SETTLE, POLL_INTERVAL};

use crate::channel::serial::testing::{FakeBackends, FakeDevice};

use crate::channel::serial::SerialBackendFactory;

use crate::channel::worker::WorkerCommand;

use crate::control::{
    Bench, BenchSource, CachedPackage, ControlBackend, ControlBackendFactory, DescribeError,
    PingReading, ReadError, StreamRoute, PACKAGE_PATH,
};

use super::super::{DescriptionSource, StreamSource};
use crate::discovery::{DiscoveryError, CONTROL_INTERFACE, HAND_PID, HAND_VID};
use crate::test_support::HW_ID;
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, StreamOpenResult, Transport,
    UartSettings,
};

use crate::log::Diagnostics;

use crate::plugin::validate_manifest;

use crate::plugin_package::{MANIFEST_TYPE, SCRIPT_TYPE};

use hand_test_support::fixtures::package;

pub(super) const PORTS: &[(CanonicalChannel, &str)] = &[
    (SERIAL0, "/dev/hand-manager-test-serial-0"),
    (SERIAL1, "/dev/hand-manager-test-serial-1"),
    (SERIAL2, "/dev/hand-manager-test-serial-2"),
    (SERIAL3, "/dev/hand-manager-test-serial-3"),
    (SWD0, "/dev/hand-manager-test-dut-05B8FFD649769855"),
];

pub(super) const NEW_PORTS: &[(CanonicalChannel, &str)] = &[
    (SERIAL0, "/dev/hand-manager-test-replacement-0"),
    (SERIAL1, "/dev/hand-manager-test-replacement-1"),
    (SERIAL2, "/dev/hand-manager-test-replacement-2"),
    (SERIAL3, "/dev/hand-manager-test-replacement-3"),
    (SWD0, "/dev/hand-manager-test-dut-1111111111111111"),
];

pub(super) const EVENT_WAIT: Duration = Duration::from_secs(2);

pub(super) const NO_WAIT_MARGIN: Duration = Duration::from_millis(250);

pub(super) const WAIT_FLOOR: Duration = Duration::from_millis(250);

pub(super) fn hand_port(serial: &str) -> SerialPortInfo {
    SerialPortInfo {
        port_name: format!("/dev/hand-manager-test-control-{serial}"),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid: HAND_VID,
            pid: HAND_PID,
            serial_number: Some(serial.to_owned()),
            manufacturer: Some("Raspberry Pi".to_owned()),
            product: Some("HANDPoly".to_owned()),
            location: None,
            interface: Some(CONTROL_INTERFACE),
        }),
    }
}

pub(super) fn ch344(port: &str, interface: u8) -> SerialPortInfo {
    SerialPortInfo {
        port_name: port.to_owned(),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid: TEST_BRIDGE_VID,
            pid: TEST_BRIDGE_PID,
            serial_number: Some("0123456789".to_owned()),
            manufacturer: Some("Test Bridge".to_owned()),
            product: Some("USB Quad Serial".to_owned()),
            location: None,
            interface: Some(interface),
        }),
    }
}

pub(super) fn ports_on(hw_id: &str, names: &[(CanonicalChannel, &str)]) -> Vec<SerialPortInfo> {
    let mut ports = vec![hand_port(hw_id)];
    for &(interface, channel) in TEST_BRIDGE_INTERFACES {
        let name = names
            .iter()
            .find(|&&(bound, _)| bound == channel)
            .map(|&(_, port)| port)
            .expect("a bridge port name");
        ports.push(ch344(name, interface));
    }
    let swd = names
        .iter()
        .find(|&&(bound, _)| bound == SWD0)
        .map(|&(_, port)| port)
        .expect("a swd:0 port name");
    ports.push(dut_port(swd, hw_id));
    ports
}

pub(super) fn dut_port(name: &str, serial: &str) -> SerialPortInfo {
    SerialPortInfo {
        port_name: name.to_owned(),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid: HAND_VID,
            pid: HAND_PID,
            serial_number: Some(serial.to_owned()),
            manufacturer: Some("Raspberry Pi".to_owned()),
            product: Some("HANDPoly".to_owned()),
            location: None,
            interface: Some(6),
        }),
    }
}

pub(super) fn complete_ports(hw_id: &str) -> Vec<SerialPortInfo> {
    ports_on(hw_id, PORTS)
}

#[derive(Default)]
pub(super) struct World {
    ports: Mutex<Vec<SerialPortInfo>>,
    failure: Mutex<Option<String>>,
}

impl World {
    pub(super) fn set(&self, ports: Vec<SerialPortInfo>) {
        *self.ports.lock().expect("the fake ports") = ports;
    }

    pub(super) fn fail(&self, message: &str) {
        *self.failure.lock().expect("the fake failure") = Some(message.to_owned());
    }

    pub(super) fn recover(&self) {
        *self.failure.lock().expect("the fake failure") = None;
    }
}

impl PortEnumerator for World {
    fn snapshot(&self) -> Result<Vec<SerialPortInfo>, serialport::Error> {
        if let Some(message) = self.failure.lock().expect("the fake failure").as_ref() {
            return Err(serialport::Error::new(
                serialport::ErrorKind::Unknown,
                message.clone(),
            ));
        }
        Ok(self.ports.lock().expect("the fake ports").clone())
    }
}

pub(super) struct FakePackages {
    pub(super) entries: Mutex<HashMap<String, CachedPackage>>,
    pub(super) waiting: watch::Sender<u64>,
    pub(super) stored: watch::Sender<u64>,
}

impl Default for FakePackages {
    fn default() -> Self {
        Self {
            entries: Mutex::default(),
            waiting: watch::channel(0).0,
            stored: watch::channel(0).0,
        }
    }
}

impl FakePackages {
    pub(super) fn set_valid(&self, hw_id: &str, model: &str, channels: &str) {
        self.set_document(
            hw_id,
            &format!(
                r#"{{"model":"{model}","script":"actions.py","channels":[{channels}],"download":{{"targets":[{{"name":"app","command":["prog"]}}]}}}}"#
            ),
        );
    }

    pub(super) fn set_document(&self, hw_id: &str, manifest_text: &str) {
        let manifest =
            validate_manifest(Path::new(PACKAGE_PATH), manifest_text).expect("a valid manifest");
        let bytes = package(&[
            (MANIFEST_TYPE, manifest_text.as_bytes()),
            (SCRIPT_TYPE, b"print(1)\n"),
        ]);
        self.entries.lock().expect("the fake packages").insert(
            hw_id.to_owned(),
            CachedPackage::Valid {
                bytes: Arc::from(bytes.as_slice()),
                manifest,
            },
        );
        self.stored.send_modify(|tick| *tick += 1);
    }

    pub(super) fn set_broken(&self, hw_id: &str) {
        self.entries.lock().expect("the fake packages").insert(
            hw_id.to_owned(),
            CachedPackage::Invalid {
                bytes: Arc::from(b"not a package".as_slice()),
                reason: String::from("not a package"),
            },
        );
        self.stored.send_modify(|tick| *tick += 1);
    }

    pub(super) fn clear(&self, hw_id: &str) {
        self.entries
            .lock()
            .expect("the fake packages")
            .remove(hw_id);
        self.stored.send_modify(|tick| *tick += 1);
    }
}

impl PackageSource for FakePackages {
    fn packages(&self) -> HashMap<String, CachedPackage> {
        self.entries.lock().expect("the fake packages").clone()
    }

    fn wait_for_package<'a>(
        &'a self,
        hw_id: &'a str,
        bound: Duration,
    ) -> Pin<Box<dyn Future<Output = Option<CachedPackage>> + Send + 'a>> {
        Box::pin(async move {
            let mut stored = self.stored.subscribe();
            let deadline = tokio::time::Instant::now() + bound;
            loop {
                if let Some(package) = self
                    .entries
                    .lock()
                    .expect("the fake packages")
                    .get(hw_id)
                    .cloned()
                {
                    return Some(package);
                }
                self.waiting.send_modify(|tick| *tick += 1);
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    return None;
                }
                match tokio::time::timeout(remaining, stored.changed()).await {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) | Err(_) => return None,
                }
            }
        })
    }
}

pub(super) struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "hand-channel-manager-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch directory");
        Self { path }
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub(super) struct Harness {
    pub(super) manager: Arc<ChannelManager>,
    pub(super) world: Arc<World>,
    pub(super) backends: Arc<FakeBackends>,
    pub(super) packages: Arc<FakePackages>,
    pub(super) descriptions: Arc<FakeDescriptions>,
    pub(super) streams: Arc<FakeStreams>,
    pub(super) reservations: Arc<crate::control::Reservations>,
    pub(super) log_path: PathBuf,
    pub(super) _scratch: Scratch,
}

impl Harness {
    pub(super) fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let world = Arc::new(World::default());
        let backends = FakeBackends::new();
        let log_path = scratch.path().join("daemon.log");
        let diagnostics = Diagnostics::file(&log_path).expect("a diagnostics file");
        let packages = Arc::new(FakePackages::default());
        let descriptions = FakeDescriptions::default_five();
        let streams = FakeStreams::new();
        let reservations = Arc::new(crate::control::Reservations::default());
        packages.set_document(
            HW_ID,
            &format!(
                r#"{{"model":"{HW_ID}","script":"actions.py","channels":[],"download":{{"targets":[{{"name":"app","command":["prog"]}}]}}}}"#
            ),
        );
        let manager = ChannelManager::new(
            Arc::clone(&world) as Arc<dyn PortEnumerator>,
            Arc::clone(&packages) as Arc<dyn PackageSource>,
            Arc::clone(&backends) as Arc<dyn SerialBackendFactory>,
        )
        .with_descriptions(Arc::clone(&descriptions) as Arc<dyn DescriptionSource>)
        .with_streams(Arc::clone(&streams) as Arc<dyn StreamSource>)
        .with_reservations(Arc::clone(&reservations))
        .with_diagnostics(diagnostics);
        Self {
            manager: Arc::new(manager),
            world,
            backends,
            packages,
            descriptions,
            streams,
            reservations,
            log_path,
            _scratch: scratch,
        }
    }

    pub(super) fn log(&self) -> String {
        std::fs::read_to_string(&self.log_path).unwrap_or_default()
    }

    pub(super) fn complete(&self) {
        self.world.set(complete_ports(HW_ID));
    }

    pub(super) fn device(&self, channel: CanonicalChannel) -> Arc<FakeDevice> {
        self.backends.device(port_for(PORTS, channel))
    }

    pub(super) fn set_valid_package(&self, hw_id: &str, channels: &str) {
        self.packages.set_valid(hw_id, "front-lock", channels);
    }

    pub(super) fn set_broken_package(&self, hw_id: &str) {
        self.packages.set_broken(hw_id);
    }

    pub(super) fn clear_package(&self, hw_id: &str) {
        self.packages.clear(hw_id);
    }

    pub(super) async fn bind(&self) {
        self.complete();
        self.manager.reconcile().await;
        self.settle_until("five channels capture", all_capturing)
            .await;
    }

    pub(super) async fn settle_until<F>(&self, what: &str, predicate: F)
    where
        F: Fn(&State) -> bool,
    {
        for _ in 0..100 {
            self.manager.settle().await;
            {
                let state = self.manager.state.lock().await;
                if predicate(&state) {
                    return;
                }
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("the channel state did not settle: {what}");
    }

    pub(super) async fn rows(&self) -> Vec<ChannelStatus> {
        self.manager.state.lock().await.rows()
    }

    pub(super) async fn settle_offline(&self, channel: CanonicalChannel) {
        self.settle_until("the failed attempt settles", |state| {
            state.binding.as_ref().is_some_and(|lifecycle| {
                lifecycle
                    .channels
                    .get(&channel)
                    .is_some_and(|slot| slot.state == ChannelState::Offline)
            })
        })
        .await;
    }

    pub(super) async fn wait_until<F>(&self, what: &str, predicate: F)
    where
        F: Fn(&State) -> bool,
    {
        for _ in 0..200 {
            {
                let state = self.manager.state.lock().await;
                if predicate(&state) {
                    return;
                }
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("the channel state did not settle: {what}");
    }

    pub(super) fn hold_opens(&self) {
        for &channel in BOUND_CHANNELS {
            self.device(channel).hold_open();
        }
    }

    pub(super) fn release_opens(&self) {
        for &channel in BOUND_CHANNELS {
            self.device(channel).release_open();
        }
    }

    pub(super) async fn wait_for_open_attempts(&self) {
        for _ in 0..400 {
            if BOUND_CHANNELS
                .iter()
                .all(|&channel| self.device(channel).open_calls() >= 1)
            {
                return;
            }
            sleep(Duration::from_millis(5)).await;
        }
        panic!("the workers never entered an open attempt");
    }

    pub(super) async fn wait_for_open_attempts_beyond(
        &self,
        channel: CanonicalChannel,
        before: usize,
    ) {
        for _ in 0..400 {
            if self.device(channel).open_calls() > before {
                return;
            }
            sleep(Duration::from_millis(5)).await;
        }
        panic!("{channel}'s worker never entered another open attempt");
    }

    pub(super) async fn lease_and_gate_another_open(
        &self,
        lent: CanonicalChannel,
        gated: CanonicalChannel,
    ) -> ChannelLendResult {
        self.complete();
        self.manager.reconcile().await;
        self.wait_until("five channels capture", all_capturing)
            .await;
        let name = lent.to_string();
        let lease = self
            .manager
            .lend(Owner::mint(), &lend_params(None, &[name.as_str()], "tool"))
            .await
            .expect("a lease");
        let device = self.device(gated);
        let opens = device.open_calls();
        device.hold_open();
        self.world.set(Vec::new());
        self.manager.reconcile_without_wait().await;
        self.complete();
        self.manager.reconcile_without_wait().await;
        self.wait_for_open_attempts_beyond(gated, opens).await;
        lease
    }

    pub(super) async fn history(&self, channel: CanonicalChannel) -> Vec<u8> {
        let state = self.manager.state.lock().await;
        history(&state, channel)
    }

    pub(super) async fn take_worker(&self, channel: CanonicalChannel) -> ManualWorker {
        let (commands, received) = std::sync::mpsc::channel();
        {
            let mut state = self.manager.state.lock().await;
            let lifecycle = state.binding.as_mut().expect("a binding");
            let slot = lifecycle
                .channels
                .get_mut(&channel)
                .expect("a bound channel");
            let _ = std::mem::replace(&mut slot.worker, commands);
        }
        ManualWorker { received }
    }
}

pub(super) struct ManualWorker {
    received: std::sync::mpsc::Receiver<WorkerCommand>,
}

impl ManualWorker {
    pub(super) async fn next(&self) -> WorkerCommand {
        for _ in 0..400 {
            match self.received.try_recv() {
                Ok(command) => return command,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    sleep(Duration::from_millis(5)).await;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    panic!("the manager dropped the worker sender")
                }
            }
        }
        panic!("the manager sent no worker command");
    }

    pub(super) async fn expect_close(&self) -> tokio::sync::oneshot::Sender<()> {
        match self.next().await {
            WorkerCommand::Close { reply } => reply,
            other => panic!("expected a close command, got {other:?}"),
        }
    }

    pub(super) async fn quiet(&self, wait: Duration) -> bool {
        let mut waited = Duration::ZERO;
        while waited < wait {
            if self.received.try_recv().is_ok() {
                return false;
            }
            sleep(Duration::from_millis(5)).await;
            waited += Duration::from_millis(5);
        }
        true
    }
}

pub(super) fn states(state: &State) -> Vec<ChannelState> {
    state.rows().into_iter().map(|row| row.state).collect()
}

pub(super) fn all_capturing(state: &State) -> bool {
    state.binding.is_some() && states(state) == vec![ChannelState::Capturing; BOUND_CHANNELS.len()]
}

pub(super) fn all_offline(state: &State) -> bool {
    state.binding.is_some() && states(state) == vec![ChannelState::Offline; BOUND_CHANNELS.len()]
}

pub(super) fn history(state: &State, channel: CanonicalChannel) -> Vec<u8> {
    state
        .binding
        .as_ref()
        .and_then(|lifecycle| lifecycle.channels.get(&channel))
        .map(|slot| slot.ring.tail(hand_contracts::ChannelTail::All))
        .unwrap_or_default()
}

pub(super) fn warning_lines(harness: &Harness) -> Vec<String> {
    harness
        .log()
        .lines()
        .filter(|line| line.contains(" WARN "))
        .map(str::to_owned)
        .collect()
}

pub(super) async fn recv_error(attachment: &mut Attachment) -> DiscoveryError {
    match attachment.recv().await {
        Ok(other) => panic!("expected the attachment to close, received {other:?}"),
        Err(error) => error,
    }
}

pub(super) async fn recv_refused(attachment: &mut Attachment) {
    match attachment.recv().await.expect("a delivery") {
        DeliveryItem::InputRefused => {}
        other => panic!("expected a refused input, received {other:?}"),
    }
}

pub(super) fn delivered_bytes(item: DeliveryItem) -> Vec<u8> {
    match item {
        DeliveryItem::Data(bytes) => bytes,
        other => panic!("expected captured bytes, received {other:?}"),
    }
}

pub(super) async fn recv_lease(attachment: &mut Attachment) -> ChannelLeaseParams {
    match attachment.recv().await.expect("a delivery") {
        DeliveryItem::Lease(params) => params,
        other => panic!("expected a lease notice, received {other:?}"),
    }
}

pub(super) async fn recv_bytes(attachment: &mut Attachment) -> Vec<u8> {
    delivered_bytes(attachment.recv().await.expect("a delivery"))
}

pub(super) fn lend_params(dut: Option<&str>, channels: &[&str], holder: &str) -> ChannelLendParams {
    ChannelLendParams {
        dut: dut.map(str::to_owned),
        channels: Some(
            channels
                .iter()
                .map(|channel| (*channel).to_owned())
                .collect(),
        ),
        holder: holder.to_owned(),
        cwd: lease_cwd(),
        target: None,
    }
}

fn lease_cwd() -> String {
    if cfg!(windows) {
        r"C:\work\product".to_owned()
    } else {
        "/work/product".to_owned()
    }
}

pub(super) fn download_params(
    dut: Option<&str>,
    target: Option<&str>,
    holder: &str,
) -> ChannelLendParams {
    ChannelLendParams {
        dut: dut.map(str::to_owned),
        channels: None,
        holder: holder.to_owned(),
        cwd: lease_cwd(),
        target: target.map(str::to_owned),
    }
}

pub(super) async fn settled_states(harness: &Harness) -> Vec<ChannelState> {
    states(&*harness.manager.state.lock().await)
}

pub(super) fn release_params(token: &str) -> ChannelReleaseParams {
    ChannelReleaseParams {
        lease: token.to_owned(),
    }
}

pub(super) fn opens_on(harness: &Harness, names: &[(CanonicalChannel, &str)]) -> Vec<usize> {
    names
        .iter()
        .map(|&(_, port)| harness.backends.device(port).open_calls())
        .collect()
}

pub(super) const SERIAL0: CanonicalChannel = CanonicalChannel::new("serial", 0);

pub(super) const SERIAL1: CanonicalChannel = CanonicalChannel::new("serial", 1);

pub(super) const SERIAL2: CanonicalChannel = CanonicalChannel::new("serial", 2);

pub(super) const SERIAL3: CanonicalChannel = CanonicalChannel::new("serial", 3);

pub(super) const SERIAL4: CanonicalChannel = CanonicalChannel::new("serial", 4);

pub(super) const SWD0: CanonicalChannel = CanonicalChannel::new("swd", 0);

pub(super) const TEST_BRIDGE_VID: u16 = 0x9876;

pub(super) const TEST_BRIDGE_PID: u16 = 0x5432;

pub(super) const TEST_BRIDGE_INTERFACES: &[(u8, CanonicalChannel)] =
    &[(0, SERIAL0), (2, SERIAL1), (4, SERIAL2), (6, SERIAL3)];

pub(super) const BOUND_CHANNELS: &[CanonicalChannel] = &[SERIAL0, SERIAL1, SERIAL2, SERIAL3, SWD0];

pub(super) fn port_for(
    table: &[(CanonicalChannel, &'static str)],
    channel: CanonicalChannel,
) -> &'static str {
    table
        .iter()
        .find(|&&(bound, _)| bound == channel)
        .map(|&(_, port)| port)
        .expect("a bound channel port")
}

pub(super) fn five_channel_description() -> DescribeResult {
    DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: vec![
            ChannelDeclaration {
                channel: "serial:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 0,
                    vid: Some(TEST_BRIDGE_VID),
                    pid: Some(TEST_BRIDGE_PID),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "serial:1".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 2,
                    vid: Some(TEST_BRIDGE_VID),
                    pid: Some(TEST_BRIDGE_PID),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "serial:2".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 4,
                    vid: Some(TEST_BRIDGE_VID),
                    pid: Some(TEST_BRIDGE_PID),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "serial:3".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: 6,
                    vid: Some(TEST_BRIDGE_VID),
                    pid: Some(TEST_BRIDGE_PID),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "swd:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Board,
                    interface: 6,
                    vid: None,
                    pid: None,
                    serial: None,
                },
            },
        ],
    }
}

pub(super) fn swd_only_description() -> DescribeResult {
    DescribeResult {
        refused: Vec::new(),
        board: "mcu_only".to_owned(),
        channels: vec![ChannelDeclaration {
            channel: "swd:0".to_owned(),
            transport: Transport::Uart,
            endpoint: Endpoint::Usb {
                device: EndpointDevice::Board,
                interface: 6,
                vid: None,
                pid: None,
                serial: None,
            },
        }],
    }
}

pub(super) enum DescriptionOutcome {
    Ok(DescribeResult),
    Err(DescribeError),
    Hang,
}

pub(super) struct FakeDescriptions {
    cached: Mutex<HashMap<(String, String), DescribeResult>>,
    scripted: Mutex<HashMap<(String, String), DescriptionOutcome>>,
    fallback: Mutex<Option<DescribeResult>>,
    requests: Mutex<Vec<(String, String)>>,
}

pub(super) struct FakeStreams {
    open_refusal: Mutex<Option<String>>,
    configure_refusal: Mutex<Option<String>>,
    write_answer: Mutex<Option<Result<u32, String>>>,
    session_live: Mutex<bool>,
    generation: Mutex<u64>,
    routes: Mutex<HashMap<u16, Vec<Arc<dyn StreamRoute>>>>,
    events: Mutex<Vec<&'static str>>,
    writes: Mutex<Vec<(u16, Vec<u8>)>>,
    configured: Mutex<Vec<(u16, UartSettings)>>,
}

impl FakeStreams {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            open_refusal: Mutex::new(None),
            configure_refusal: Mutex::new(None),
            write_answer: Mutex::new(None),
            session_live: Mutex::new(true),
            generation: Mutex::new(1),
            routes: Mutex::new(HashMap::new()),
            events: Mutex::new(Vec::new()),
            writes: Mutex::new(Vec::new()),
            configured: Mutex::new(Vec::new()),
        })
    }
}

impl FakeStreams {
    pub(super) fn refuse_open(&self, detail: &str) {
        *self.open_refusal.lock().expect("open refusal") = Some(detail.to_owned());
    }

    pub(super) fn allow_open(&self) {
        *self.open_refusal.lock().expect("open refusal") = None;
    }

    pub(super) fn take(&self, bytes: u32) {
        *self.write_answer.lock().expect("write answer") = Some(Ok(bytes));
    }

    pub(super) fn refuse_write(&self, detail: &str) {
        *self.write_answer.lock().expect("write answer") = Some(Err(detail.to_owned()));
    }

    pub(super) fn restore_session(&self) {
        *self.session_live.lock().expect("session live") = true;
        *self.generation.lock().expect("session generation") += 1;
    }

    pub(super) fn emit(&self, stream: u16, data: &[u8]) {
        let route = self
            .routes
            .lock()
            .expect("bound routes")
            .get(&stream)
            .and_then(|routes| routes.last().cloned());
        if let Some(route) = route {
            route.frame(data);
        }
    }

    pub(super) fn bound_route(&self, stream: u16) -> Arc<dyn StreamRoute> {
        self.routes
            .lock()
            .expect("bound routes")
            .get(&stream)
            .and_then(|routes| routes.last().cloned())
            .expect("a route is bound for the stream")
    }

    pub(super) fn report_written(&self, stream: u16, bytes: u64) {
        self.bound_route(stream)
            .written(bytes, std::time::Instant::now());
    }

    pub(super) fn end_routes(&self) {
        for (_, routes) in self.routes.lock().expect("bound routes").drain() {
            for route in routes {
                route.ended();
            }
        }
    }

    pub(super) fn events(&self) -> Vec<&'static str> {
        self.events.lock().expect("stream events").clone()
    }

    pub(super) fn writes(&self) -> Vec<(u16, Vec<u8>)> {
        self.writes.lock().expect("stream writes").clone()
    }

    pub(super) fn configured(&self) -> Vec<(u16, UartSettings)> {
        self.configured.lock().expect("stream codings").clone()
    }
}

impl StreamSource for FakeStreams {
    fn stream_open<'a>(
        &'a self,
        _hw_id: &'a str,
        _port: &'a str,
        _stream: u16,
    ) -> Pin<Box<dyn Future<Output = Result<StreamOpenResult, String>> + Send + 'a>> {
        Box::pin(async move {
            self.events
                .lock()
                .expect("stream events")
                .push("stream-open");
            if let Some(detail) = self.open_refusal.lock().expect("open refusal").clone() {
                return Err(detail);
            }
            Ok(StreamOpenResult {
                transport: Transport::Uart,
                frames: hand_control_link::message::StreamFrames::Bytes,
            })
        })
    }

    fn stream_configure<'a>(
        &'a self,
        _hw_id: &'a str,
        _port: &'a str,
        stream: u16,
        settings: UartSettings,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            self.events
                .lock()
                .expect("stream events")
                .push("stream-configure");
            self.configured
                .lock()
                .expect("stream codings")
                .push((stream, settings));
            if let Some(detail) = self
                .configure_refusal
                .lock()
                .expect("configure refusal")
                .clone()
            {
                return Err(detail);
            }
            Ok(())
        })
    }

    fn stream_write<'a>(
        &'a self,
        _hw_id: &'a str,
        _port: &'a str,
        stream: u16,
        data: Vec<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<u32, String>> + Send + 'a>> {
        Box::pin(async move {
            self.events
                .lock()
                .expect("stream events")
                .push("stream-write");
            self.writes
                .lock()
                .expect("stream writes")
                .push((stream, data.clone()));
            self.write_answer
                .lock()
                .expect("write answer")
                .clone()
                .unwrap_or(Ok(data.len() as u32))
        })
    }

    fn bind_stream(
        &self,
        _hw_id: &str,
        _port: &str,
        stream: u16,
        route: Arc<dyn StreamRoute>,
    ) -> Option<u64> {
        if !*self.session_live.lock().expect("session live") {
            return None;
        }
        self.routes
            .lock()
            .expect("bound routes")
            .entry(stream)
            .or_default()
            .push(route);
        Some(*self.generation.lock().expect("session generation"))
    }
}

impl FakeDescriptions {
    pub(super) fn default_five() -> Arc<Self> {
        Arc::new(Self {
            cached: Mutex::new(HashMap::new()),
            scripted: Mutex::new(HashMap::new()),
            fallback: Mutex::new(Some(five_channel_description())),
            requests: Mutex::new(Vec::new()),
        })
    }

    pub(super) fn set_cached(&self, hw_id: &str, port: &str, description: DescribeResult) {
        self.cached
            .lock()
            .expect("cached descriptions")
            .insert((hw_id.to_owned(), port.to_owned()), description);
    }

    pub(super) fn set_scripted(&self, hw_id: &str, port: &str, outcome: DescriptionOutcome) {
        self.scripted
            .lock()
            .expect("scripted descriptions")
            .insert((hw_id.to_owned(), port.to_owned()), outcome);
    }

    pub(super) fn clear_fallback(&self) {
        *self.fallback.lock().expect("fallback description") = None;
    }

    pub(super) fn request_count(&self) -> usize {
        self.requests.lock().expect("description requests").len()
    }
}

pub(super) fn carrier_port(port: &str, interface: u8, serial: &str) -> SerialPortInfo {
    SerialPortInfo {
        port_name: port.to_owned(),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid: 0x10c4,
            pid: 0xea60,
            serial_number: Some(serial.to_owned()),
            manufacturer: Some("Silicon Labs".to_owned()),
            product: Some("CP2102".to_owned()),
            location: None,
            interface: Some(interface),
        }),
    }
}

pub(super) fn overlay_manifest(carriers: &str) -> String {
    format!(
        concat!(
            r#"{{"model":"{}","script":"actions.py","channels":[],"#,
            r#""carriers":[{}],"#,
            r#""download":{{"targets":[{{"name":"app","command":["prog"]}}]}}}}"#
        ),
        HW_ID, carriers
    )
}

pub(super) struct DelayedControlBackend {
    delay: Duration,
    description: DescribeResult,
    refusal: Option<DescribeError>,
}

pub(super) struct DelayedControlFactory {
    pub(super) delay: Duration,
    pub(super) description: DescribeResult,
    pub(super) refusal: Option<DescribeError>,
}

impl ControlBackendFactory for DelayedControlFactory {
    fn open(
        &self,
        _port: &str,
        _sink: Arc<dyn hand_control_link::link::StreamSink>,
    ) -> Result<Box<dyn ControlBackend>, String> {
        Ok(Box::new(DelayedControlBackend {
            delay: self.delay,
            description: self.description.clone(),
            refusal: self.refusal.clone(),
        }))
    }
}

pub(super) struct EmptyBench;

impl BenchSource for EmptyBench {
    fn bench(&self) -> Result<Bench, DiscoveryError> {
        Ok(Bench::default())
    }
}

pub(super) fn lifecycle_states(state: &State) -> Vec<ChannelState> {
    state
        .binding
        .as_ref()
        .map(|lifecycle| lifecycle.channels.values().map(|slot| slot.state).collect())
        .unwrap_or_default()
}

impl DescriptionSource for FakeDescriptions {
    fn describe<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        bound: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<DescribeResult, DescribeError>> + Send + 'a>> {
        let key = (hw_id.to_owned(), port.to_owned());
        if let Some(description) = self
            .cached
            .lock()
            .expect("cached descriptions")
            .get(&key)
            .cloned()
        {
            return Box::pin(async move { Ok(description) });
        }
        self.requests
            .lock()
            .expect("description requests")
            .push(key);
        let key = (hw_id.to_owned(), port.to_owned());
        let scripted = self
            .scripted
            .lock()
            .expect("scripted descriptions")
            .remove(&key);
        let fallback = self.fallback.lock().expect("fallback description").clone();
        Box::pin(async move {
            let outcome = match scripted {
                Some(outcome) => outcome,
                None => match fallback {
                    Some(description) => DescriptionOutcome::Ok(description),
                    None => {
                        DescriptionOutcome::Err(DescribeError::transport("no description scripted"))
                    }
                },
            };
            match outcome {
                DescriptionOutcome::Ok(description) => Ok(description),
                DescriptionOutcome::Err(error) => Err(error),
                DescriptionOutcome::Hang => {
                    sleep(bound).await;
                    Err(DescribeError::transport(format!(
                        "no board.describe answer within {} ms",
                        bound.as_millis()
                    )))
                }
            }
        })
    }
}

impl ControlBackend for DelayedControlBackend {
    fn ping(&mut self) -> Result<PingReading, String> {
        Err("unused".to_owned())
    }

    fn describe(&mut self) -> Result<DescribeResult, DescribeError> {
        std::thread::sleep(self.delay);
        match &self.refusal {
            Some(refusal) => Err(refusal.clone()),
            None => Ok(self.description.clone()),
        }
    }

    fn put_file(&mut self, _path: &str, _data: &[u8]) -> Result<(), String> {
        Err("unused".to_owned())
    }

    fn get_file(&mut self, _path: &str) -> Result<Vec<u8>, ReadError> {
        Err(ReadError::transport("unused"))
    }

    fn stream_open(
        &mut self,
        _stream: u16,
    ) -> Result<hand_control_link::message::StreamOpenResult, String> {
        Err("unused".to_owned())
    }

    fn stream_close(&mut self, _stream: u16) -> Result<(), String> {
        Err("unused".to_owned())
    }

    fn stream_configure(
        &mut self,
        _stream: u16,
        _settings: &hand_control_link::message::UartSettings,
    ) -> Result<(), String> {
        Err("unused".to_owned())
    }

    fn stream_write(&mut self, _stream: u16, _data: &[u8]) -> Result<u32, String> {
        Err("unused".to_owned())
    }

    fn idle(&mut self, _bound: std::time::Duration) -> Result<(), String> {
        Ok(())
    }
}
