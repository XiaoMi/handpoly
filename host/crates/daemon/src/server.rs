use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::Value;

use hand_contracts::channel::{
    ChannelLeaseParams, ChannelLendParams, ChannelLendResult, ChannelReleaseParams,
    ChannelReleaseResult, METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE,
};
use hand_contracts::{
    Bytes, CallArg, CallSource, CanonicalChannel, ChannelAttachAck, ChannelAttachParams,
    ChannelData, ChannelDataParams, ChannelInputParams, ChannelInputRefusedParams, ChannelList,
    ChannelListParams, ChannelReadParams, ChannelReadResult, ChannelSendParams, ChannelSendResult,
    ChannelTail, DaemonStatus, DeviceProvisionParams, DeviceProvisionResult, DeviceReadParams,
    DeviceReadResult, DeviceRunParams, DeviceRunResult, DeviceStatusEntry, DeviceStatusParams,
    DeviceStatusResult, ErrorKind, ErrorPayload, MpRuntimeStatus, ProtocolKind, Request, RequestId,
    Response, StopResult, DOMAIN_ERROR, INTERNAL_ERROR, JSONRPC_VERSION, METHOD_CHANNEL_ATTACH,
    METHOD_CHANNEL_LIST, METHOD_CHANNEL_READ, METHOD_CHANNEL_SEND, METHOD_DAEMON_STATUS,
    METHOD_DAEMON_STOP, METHOD_DEVICE_LIST, METHOD_DEVICE_PROVISION, METHOD_DEVICE_READ,
    METHOD_DEVICE_RUN, METHOD_DEVICE_STATUS, NOTIFICATION_CHANNEL_DATA, NOTIFICATION_CHANNEL_INPUT,
    NOTIFICATION_CHANNEL_INPUT_END, NOTIFICATION_CHANNEL_INPUT_REFUSED, NOTIFICATION_CHANNEL_LEASE,
    PROTOCOL_VERSION,
};
use std::path::Path;

use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::task::JoinSet;

use crate::channel::config::DeclaredChannel;
use crate::channel::manager::{
    Attachment, AttachmentDelivery, AttachmentInput, Background, ChannelManager, DeliveryItem,
    Owner, OwnerGuard, PackageSource, POLL_INTERVAL,
};
use crate::channel::serial::SystemBackends;
use crate::control::{
    publish_hint, republish_hint, selector_not_found, Bench, CachedPackage, CallFailure,
    CallScript, Control, PingReading, ReadError, Selected, PACKAGE_PATH,
};
use crate::discovery::{Discovery, DiscoveryError, SystemDiscovery};
use crate::endpoint::EndpointGuard;
use crate::log::Diagnostics;
use crate::plugin::{self, script_error, Published, Resolved};
use crate::plugin_package::{inspect, SCRIPT_TYPE};
use crate::repl::CAPTURE_CAP;
use crate::time::now_rfc3339;

const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

pub use crate::sys::{Connection, Listener};

pub type ReadHalf = tokio::io::ReadHalf<Connection>;

pub type WriteHalf = tokio::io::WriteHalf<Connection>;

const NO_PORT_ERROR: &str = "no control port enumerated";

const FILL_WAIT_SLACK: Duration = Duration::from_secs(1);

const PENDING_LINES: usize = 64;

const READ_CHUNK: usize = 4096;

pub type ChannelFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, DiscoveryError>> + Send + 'a>>;

pub type AttachmentFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, DiscoveryError>> + Send + 'a>>;

pub trait AttachmentStream: Send {
    fn dut(&self) -> String;

    fn hw_id(&self) -> &str;

    fn channel(&self) -> CanonicalChannel;

    fn replay(&self) -> &[u8];

    fn delivery(&self) -> AttachmentDelivery;

    fn recv<'a>(&'a mut self) -> AttachmentFuture<'a, DeliveryItem>;

    fn try_recv(&mut self) -> Result<Option<DeliveryItem>, DiscoveryError>;
}

impl AttachmentStream for Attachment {
    fn dut(&self) -> String {
        Attachment::dut(self)
    }

    fn hw_id(&self) -> &str {
        Attachment::hw_id(self)
    }

    fn channel(&self) -> CanonicalChannel {
        Attachment::channel(self)
    }

    fn replay(&self) -> &[u8] {
        Attachment::replay(self)
    }

    fn delivery(&self) -> AttachmentDelivery {
        Attachment::delivery(self)
    }

    fn recv<'a>(&'a mut self) -> AttachmentFuture<'a, DeliveryItem> {
        Box::pin(Attachment::recv(self))
    }

    fn try_recv(&mut self) -> Result<Option<DeliveryItem>, DiscoveryError> {
        Attachment::try_recv(self)
    }
}

pub trait ConnectionGuard: Send {
    fn owner(&self) -> Owner;

    fn disarm(&mut self);
}

impl ConnectionGuard for OwnerGuard {
    fn owner(&self) -> Owner {
        OwnerGuard::owner(self)
    }

    fn disarm(&mut self) {
        OwnerGuard::disarm(self);
    }
}

struct NoLeaseOwner(Owner);

impl ConnectionGuard for NoLeaseOwner {
    fn owner(&self) -> Owner {
        self.0
    }

    fn disarm(&mut self) {}
}

pub trait ChannelService: Send + Sync {
    fn list<'a>(&'a self, dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList>;

    fn read<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult>;

    fn send<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        data: Vec<u8>,
        append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult>;

    fn input<'a>(
        &'a self,
        hw_id: &'a str,
        channel: CanonicalChannel,
        data: Vec<u8>,
        delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput>;

    fn attach<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>>;

    fn lend<'a>(
        &'a self,
        _owner: Owner,
        _params: &'a ChannelLendParams,
    ) -> ChannelFuture<'a, ChannelLendResult> {
        Box::pin(async { Err(unavailable(METHOD_CHANNEL_LEND)) })
    }

    fn release<'a>(
        &'a self,
        _owner: Owner,
        _params: &'a ChannelReleaseParams,
    ) -> ChannelFuture<'a, ChannelReleaseResult> {
        Box::pin(async { Err(unavailable(METHOD_CHANNEL_RELEASE)) })
    }

    fn settings_conflict<'a>(
        &'a self,
        _hw_id: &'a str,
    ) -> ChannelFuture<'a, Option<DiscoveryError>> {
        Box::pin(async { Ok(None) })
    }

    fn declared_channels<'a>(
        &'a self,
        _hw_id: &'a str,
    ) -> ChannelFuture<'a, Option<Vec<(CanonicalChannel, DeclaredChannel)>>> {
        Box::pin(async { Ok(None) })
    }

    fn connection_guard(&self) -> Box<dyn ConnectionGuard> {
        Box::new(NoLeaseOwner(Owner::mint()))
    }

    fn mark_stopping(&self) {}

    fn release_connection<'a>(&'a self, _owner: Owner) -> ChannelFuture<'a, usize> {
        Box::pin(async { Ok(0) })
    }

    fn finish_connection_cleanup<'a>(&'a self) -> ChannelFuture<'a, usize> {
        Box::pin(async { Ok(0) })
    }
}

pub async fn serve(guard: EndpointGuard, diagnostics: Diagnostics) -> std::io::Result<()> {
    let control = Arc::new(Control::system());
    let channels = Arc::new(
        ChannelManager::new(
            Arc::new(crate::channel::manager::SystemEnumerator),
            Arc::clone(&control) as Arc<dyn PackageSource>,
            Arc::new(SystemBackends),
        )
        .with_descriptions(
            Arc::clone(&control) as Arc<dyn crate::channel::manager::DescriptionSource>
        )
        .with_streams(Arc::clone(&control) as Arc<dyn crate::channel::manager::StreamSource>)
        .with_reservations(control.reservations())
        .with_diagnostics(diagnostics.clone()),
    );
    let background = Arc::clone(&channels).spawn_background(POLL_INTERVAL).await;
    serve_inner(
        guard,
        diagnostics,
        Arc::new(SystemDiscovery),
        channels,
        control,
        Some(background),
        Some(SweepMode::Periodic(POLL_INTERVAL)),
    )
    .await
}

pub async fn serve_with(
    guard: EndpointGuard,
    diagnostics: Diagnostics,
    discovery: Arc<dyn Discovery>,
    channels: Arc<dyn ChannelService>,
) -> std::io::Result<()> {
    serve_inner(
        guard,
        diagnostics,
        discovery,
        channels,
        Arc::new(Control::system()),
        None,
        None,
    )
    .await
}

pub async fn serve_control_with(
    guard: EndpointGuard,
    diagnostics: Diagnostics,
    discovery: Arc<dyn Discovery>,
    channels: Arc<dyn ChannelService>,
    control: Arc<Control>,
) -> std::io::Result<()> {
    serve_inner(guard, diagnostics, discovery, channels, control, None, None).await
}

pub async fn serve_control_warming_steps_with(
    guard: EndpointGuard,
    diagnostics: Diagnostics,
    discovery: Arc<dyn Discovery>,
    channels: Arc<dyn ChannelService>,
    control: Arc<Control>,
    interval: Duration,
    steps: mpsc::Receiver<oneshot::Sender<()>>,
) -> std::io::Result<()> {
    serve_inner(
        guard,
        diagnostics,
        discovery,
        channels,
        control,
        None,
        Some(SweepMode::Steps(interval, steps)),
    )
    .await
}

pub async fn serve_control_warming_with(
    guard: EndpointGuard,
    diagnostics: Diagnostics,
    discovery: Arc<dyn Discovery>,
    channels: Arc<dyn ChannelService>,
    control: Arc<Control>,
    interval: Duration,
) -> std::io::Result<()> {
    serve_inner(
        guard,
        diagnostics,
        discovery,
        channels,
        control,
        None,
        Some(SweepMode::Periodic(interval)),
    )
    .await
}

enum SweepMode {
    Periodic(Duration),
    Steps(Duration, mpsc::Receiver<oneshot::Sender<()>>),
}

impl SweepMode {
    fn interval(&self) -> Duration {
        match self {
            Self::Periodic(interval) | Self::Steps(interval, _) => *interval,
        }
    }
}

async fn serve_inner(
    mut guard: EndpointGuard,
    diagnostics: Diagnostics,
    discovery: Arc<dyn Discovery>,
    channels: Arc<dyn ChannelService>,
    control: Arc<Control>,
    background: Option<Background>,
    schedule: Option<SweepMode>,
) -> std::io::Result<()> {
    let warming = schedule.as_ref().map(SweepMode::interval);
    let endpoint = guard.endpoint().clone();
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    let state = Arc::new(State {
        pid: std::process::id(),
        started_at: now_rfc3339(),
        endpoint: endpoint.display(),
        protocol: PROTOCOL_VERSION,
        connections: AtomicUsize::new(0),
        stop: Mutex::new(Some(stop_tx)),
        diagnostics: diagnostics.clone(),
        discovery,
        channels,
        control,
        background,
        warming,
    });
    diagnostics.line(
        "INFO",
        &format!(
            "daemon.started pid={} endpoint={} protocol={}",
            state.pid, state.endpoint, state.protocol
        ),
    );
    let sweep = match schedule {
        Some(SweepMode::Periodic(interval)) => {
            Some(tokio::spawn(warm_sweep(Arc::clone(&state), interval)))
        }
        Some(SweepMode::Steps(_, steps)) => {
            Some(tokio::spawn(warm_sweep_steps(Arc::clone(&state), steps)))
        }
        None => None,
    };

    let mut tasks: JoinSet<()> = JoinSet::new();
    {
        let listener = guard.listener();
        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                _ = tasks.join_next(), if !tasks.is_empty() => {}
                accepted = listener.accept() => {
                    match accepted {
                        Ok(stream) => {
                            let state = Arc::clone(&state);
                            tasks.spawn(async move {
                                handle_connection(stream, state).await;
                            });
                        }
                        Err(error) => {
                            diagnostics.line("ERROR", &format!("daemon.accept-failed error={error}"));
                            break;
                        }
                    }
                }
            }
        }
    }

    state.channels.mark_stopping();
    drain(&mut tasks).await;
    match state.channels.finish_connection_cleanup().await {
        Ok(_) => {}
        Err(error) => log_cleanup_failed(&diagnostics, &error),
    }
    if let Some(background) = &state.background {
        background.abort();
    }
    if let Some(sweep) = sweep {
        sweep.abort();
        let _ = sweep.await;
    }
    state.control.shutdown();
    drop(state);
    let endpoint_name = endpoint.display();
    if let Err(error) = guard.release() {
        diagnostics.line(
            "ERROR",
            &format!("daemon.cleanup-failed endpoint={endpoint_name} error={error}"),
        );
    }
    diagnostics.line(
        "INFO",
        &format!("daemon.stopped pid={}", std::process::id()),
    );
    Ok(())
}

async fn drain(tasks: &mut JoinSet<()>) {
    let deadline = tokio::time::sleep(SHUTDOWN_GRACE);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            () = &mut deadline => {
                tasks.abort_all();
                while tasks.join_next().await.is_some() {}
                break;
            }
            joined = tasks.join_next() => {
                if joined.is_none() {
                    break;
                }
            }
        }
    }
}

struct State {
    pid: u32,
    started_at: String,
    endpoint: String,
    protocol: u16,
    connections: AtomicUsize,
    stop: Mutex<Option<oneshot::Sender<()>>>,
    diagnostics: Diagnostics,
    discovery: Arc<dyn Discovery>,
    channels: Arc<dyn ChannelService>,
    control: Arc<Control>,
    background: Option<Background>,
    warming: Option<Duration>,
}

enum AttachmentStep {
    Input(std::io::Result<Option<String>>),
    Delivery(Result<DeliveryItem, DiscoveryError>),
    Drained(Result<Option<DeliveryItem>, DiscoveryError>),
}

async fn drain_one(
    attached: &mut dyn AttachmentStream,
) -> Result<Option<DeliveryItem>, DiscoveryError> {
    attached.try_recv()
}

async fn handle_connection(stream: Connection, state: Arc<State>) {
    let mut guard = state.channels.connection_guard();
    let owner = guard.owner();
    let open = state.connections.fetch_add(1, Ordering::SeqCst) + 1;
    state.diagnostics.line(
        "INFO",
        &format!(
            "daemon.connection open pid={} connections={open}",
            state.pid
        ),
    );

    let mut connection = stream;
    let mut input = Vec::new();
    let mut pending: VecDeque<String> = VecDeque::new();
    let mut attachment: Option<Box<dyn AttachmentStream>> = None;
    loop {
        if let Some(attached) = attachment.as_mut() {
            serve_attachment(&mut connection, &state, &mut **attached).await;
            break;
        }
        match serve_ordinary(&mut connection, &state, owner, &mut input, &mut pending).await {
            OrdinaryOutcome::Continue => {}
            OrdinaryOutcome::Attach(attached) => attachment = Some(attached),
            OrdinaryOutcome::Ended => break,
        }
    }

    drop(attachment);
    match state.channels.release_connection(owner).await {
        Ok(_) => guard.disarm(),
        Err(error) => log_cleanup_failed(&state.diagnostics, &error),
    }
    drop(guard);
    let open = state.connections.fetch_sub(1, Ordering::SeqCst) - 1;
    state.diagnostics.line(
        "INFO",
        &format!(
            "daemon.connection closed pid={} connections={open}",
            state.pid
        ),
    );
}

enum OrdinaryOutcome {
    Continue,
    Attach(Box<dyn AttachmentStream>),
    Ended,
}

async fn serve_ordinary(
    connection: &mut Connection,
    state: &State,
    owner: Owner,
    input: &mut Vec<u8>,
    pending: &mut VecDeque<String>,
) -> OrdinaryOutcome {
    let line = match pending.pop_front() {
        Some(line) => line,
        None => match next_line(connection, input).await {
            Ok(Some(line)) => line,
            Ok(None) => return OrdinaryOutcome::Ended,
            Err(error) => {
                log_connection_failed(&state.diagnostics, &error);
                return OrdinaryOutcome::Ended;
            }
        },
    };
    if line.trim().is_empty() {
        return OrdinaryOutcome::Continue;
    }
    let request = match decode(line.trim()) {
        Ok(request) => request,
        Err(rejection) => {
            if !write_answer(connection, state, &rejection.into_response()).await {
                return OrdinaryOutcome::Ended;
            }
            return OrdinaryOutcome::Continue;
        }
    };
    if request.method == METHOD_CHANNEL_ATTACH {
        return match begin_attachment(&request, state, connection).await {
            Ok(Some(attached)) => OrdinaryOutcome::Attach(attached),
            Ok(None) => OrdinaryOutcome::Continue,
            Err(error) => {
                log_connection_failed(&state.diagnostics, &error);
                OrdinaryOutcome::Ended
            }
        };
    }
    if is_idless_lease(&request) {
        let response = Response::protocol_failure(
            None,
            ProtocolKind::INVALID_REQUEST,
            format!("{} requires an id", request.method),
        );
        if !write_answer(connection, state, &response).await {
            return OrdinaryOutcome::Ended;
        }
        return OrdinaryOutcome::Continue;
    }
    let answered = request.id.is_some();
    let Some((response, stopping)) =
        dispatch_with_pipeline(&request, state, owner, connection, input, pending).await
    else {
        return OrdinaryOutcome::Ended;
    };
    if answered && !write_answer(connection, state, &response).await {
        return OrdinaryOutcome::Ended;
    }
    if stopping {
        let sender = state.stop.lock().await.take();
        if let Some(sender) = sender {
            let _ = sender.send(());
        }
    }
    OrdinaryOutcome::Continue
}

async fn dispatch_with_pipeline(
    request: &Request,
    state: &State,
    owner: Owner,
    connection: &mut Connection,
    input: &mut Vec<u8>,
    pending: &mut VecDeque<String>,
) -> Option<(Response, bool)> {
    let dispatch = dispatch(request, state, owner);
    tokio::pin!(dispatch);
    loop {
        if pending.len() >= PENDING_LINES {
            break Some(dispatch.await);
        }
        tokio::select! {
            answer = &mut dispatch => break Some(answer),
            next = next_line(connection, input) => match next {
                Ok(Some(line)) => pending.push_back(line),
                Ok(None) => break None,
                Err(error) => {
                    log_connection_failed(&state.diagnostics, &error);
                    break None;
                }
            },
        }
    }
}

fn is_idless_lease(request: &Request) -> bool {
    request.id.is_none()
        && matches!(
            request.method.as_str(),
            METHOD_CHANNEL_LEND | METHOD_CHANNEL_RELEASE
        )
}

fn log_connection_failed(diagnostics: &Diagnostics, error: &std::io::Error) {
    diagnostics.line("ERROR", &format!("daemon.connection failed error={error}"));
}

fn log_cleanup_failed(diagnostics: &Diagnostics, error: &DiscoveryError) {
    diagnostics.line(
        "ERROR",
        &format!("daemon.connection-cleanup-failed error={}", error.message),
    );
}

async fn write_answer(connection: &mut Connection, state: &State, response: &Response) -> bool {
    if let Err(error) = write_response(connection, response).await {
        log_connection_failed(&state.diagnostics, &error);
        false
    } else {
        true
    }
}

async fn serve_attachment(
    connection: &mut Connection,
    state: &State,
    attached: &mut dyn AttachmentStream,
) {
    let mut attachment_input = Vec::new();
    let mut input_ended = false;
    let mut drain_turn = false;
    loop {
        let next = attachment_step(
            connection,
            attached,
            &mut attachment_input,
            input_ended,
            &mut drain_turn,
        )
        .await;
        if !handle_attachment_step(connection, state, attached, next, &mut input_ended).await {
            return;
        }
    }
}

async fn attachment_step(
    connection: &Connection,
    attached: &mut dyn AttachmentStream,
    input: &mut Vec<u8>,
    input_ended: bool,
    drain_turn: &mut bool,
) -> AttachmentStep {
    if input_ended {
        if *drain_turn {
            *drain_turn = false;
            AttachmentStep::Drained(drain_one(attached).await)
        } else {
            *drain_turn = true;
            tokio::select! {
                biased;
                read = next_line(connection, input) => {
                    AttachmentStep::Input(read)
                }
                queued = drain_one(attached) => AttachmentStep::Drained(queued),
            }
        }
    } else {
        tokio::select! {
            read = next_line(connection, input) => {
                AttachmentStep::Input(read)
            }
            delivery = attached.recv() => AttachmentStep::Delivery(delivery),
        }
    }
}

async fn handle_attachment_step(
    connection: &mut Connection,
    state: &State,
    attached: &mut dyn AttachmentStream,
    next: AttachmentStep,
    input_ended: &mut bool,
) -> bool {
    match next {
        AttachmentStep::Input(Ok(None)) => false,
        AttachmentStep::Input(Err(error)) => {
            log_connection_failed(&state.diagnostics, &error);
            false
        }
        AttachmentStep::Input(Ok(Some(text))) => {
            let text = text.trim();
            if text.is_empty() {
                return true;
            }
            let answer =
                serve_attachment_line(text, attached, state, connection, *input_ended).await;
            match answer {
                Err(error) => {
                    log_connection_failed(&state.diagnostics, &error);
                    false
                }
                Ok(AttachmentLine::InputEnd) => {
                    *input_ended = true;
                    true
                }
                Ok(AttachmentLine::Input | AttachmentLine::Refused) => true,
            }
        }
        AttachmentStep::Drained(Ok(Some(item))) => {
            write_attachment_item(connection, state, attached, &item).await
        }
        AttachmentStep::Drained(Ok(None)) => false,
        AttachmentStep::Drained(Err(error)) => {
            let _ = write_response(connection, &domain_failure(None, error)).await;
            false
        }
        AttachmentStep::Delivery(Ok(item)) => {
            write_attachment_item(connection, state, attached, &item).await
        }
        AttachmentStep::Delivery(Err(error)) => {
            let _ = write_response(connection, &domain_failure(None, error)).await;
            false
        }
    }
}

async fn write_attachment_item(
    connection: &mut Connection,
    state: &State,
    attached: &mut dyn AttachmentStream,
    item: &DeliveryItem,
) -> bool {
    let written = match item {
        DeliveryItem::Data(bytes) => {
            let dut = attached.dut();
            write_channel_data(connection, &dut, attached.channel(), bytes).await
        }
        DeliveryItem::Lease(params) => write_channel_lease(connection, params).await,
        DeliveryItem::InputRefused => {
            let dut = attached.dut();
            write_channel_input_refused(connection, &dut, attached.channel()).await
        }
    };
    if let Err(error) = written {
        log_connection_failed(&state.diagnostics, &error);
        return false;
    }
    true
}

async fn next_line(
    connection: &Connection,
    input: &mut Vec<u8>,
) -> std::io::Result<Option<String>> {
    loop {
        if let Some(end) = input.iter().position(|byte| *byte == b'\n') {
            let raw: Vec<u8> = input.drain(..=end).collect();
            let text = std::str::from_utf8(&raw[..raw.len() - 1]).map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "a request line is not UTF-8",
                )
            })?;
            return Ok(Some(text.to_owned()));
        }
        let mut chunk = [0u8; READ_CHUNK];
        let read = read_chunk(connection, &mut chunk).await?;
        if read == 0 {
            return Ok(None);
        }
        input.extend_from_slice(&chunk[..read]);
    }
}

async fn read_chunk(connection: &Connection, chunk: &mut [u8]) -> std::io::Result<usize> {
    loop {
        connection.readable().await?;
        match connection.try_read(chunk) {
            Ok(read) => return Ok(read),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error),
        }
    }
}

async fn begin_attachment(
    request: &Request,
    state: &State,
    writer: &mut Connection,
) -> std::io::Result<Option<Box<dyn AttachmentStream>>> {
    let answered = request.id.is_some();
    let params = match decode_params::<ChannelAttachParams>(request, false) {
        Ok(params) => params,
        Err(response) => {
            if answered {
                write_response(writer, &response).await?;
            }
            return Ok(None);
        }
    };
    let attached = match state
        .channels
        .attach(params.dut.as_deref(), &params.channel, params.tail)
        .await
    {
        Ok(attached) => attached,
        Err(error) => {
            if answered {
                write_response(writer, &domain_failure(request.id.clone(), error)).await?;
            }
            return Ok(None);
        }
    };
    if answered {
        let ack = ChannelAttachAck {
            dut: attached.dut(),
            channel: attached.channel(),
        };
        write_response(writer, &as_response(request.id.clone(), ack)).await?;
    }
    if !attached.replay().is_empty() {
        let dut = attached.dut();
        write_channel_data(writer, &dut, attached.channel(), attached.replay()).await?;
    }
    Ok(Some(attached))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttachmentLine {
    Input,
    InputEnd,
    Refused,
}

async fn serve_attachment_line(
    line: &str,
    attached: &mut dyn AttachmentStream,
    state: &State,
    writer: &mut Connection,
    input_ended: bool,
) -> std::io::Result<AttachmentLine> {
    let request = match decode(line) {
        Ok(request) => request,
        Err(rejection) => {
            write_response(writer, &rejection.into_response()).await?;
            return Ok(AttachmentLine::Refused);
        }
    };
    let id = request.id.clone();
    if !matches!(
        request.method.as_str(),
        NOTIFICATION_CHANNEL_INPUT | NOTIFICATION_CHANNEL_INPUT_END
    ) || id.is_some()
    {
        let response = Response::protocol_failure(
            id,
            ProtocolKind::INVALID_REQUEST,
            format!(
                "the attachment connection accepts only {NOTIFICATION_CHANNEL_INPUT} and {NOTIFICATION_CHANNEL_INPUT_END} notifications"
            ),
        );
        write_response(writer, &response).await?;
        return Ok(AttachmentLine::Refused);
    }
    if input_ended {
        let response = Response::protocol_failure(
            None,
            ProtocolKind::INVALID_REQUEST,
            format!(
                "the attachment connection refuses {} after {NOTIFICATION_CHANNEL_INPUT_END}",
                request.method
            ),
        );
        write_response(writer, &response).await?;
        return Ok(AttachmentLine::Refused);
    }
    if request.method == NOTIFICATION_CHANNEL_INPUT_END {
        return Ok(AttachmentLine::InputEnd);
    }
    let params = match decode_params::<ChannelInputParams>(&request, false) {
        Ok(params) => params,
        Err(response) => {
            write_response(writer, &response).await?;
            return Ok(AttachmentLine::Refused);
        }
    };
    let Some(data) = params.data.decode() else {
        let response = Response::protocol_failure(
            None,
            ProtocolKind::INVALID_REQUEST,
            "channel.input data is not valid base64",
        );
        write_response(writer, &response).await?;
        return Ok(AttachmentLine::Refused);
    };
    let hw_id = attached.hw_id().to_owned();
    let channel = attached.channel();
    let delivery = attached.delivery();
    match state.channels.input(&hw_id, channel, data, &delivery).await {
        Ok(AttachmentInput::Written) => {}
        Ok(AttachmentInput::Refused) => {}
        Err(error) => write_response(writer, &domain_failure(None, error)).await?,
    }
    Ok(AttachmentLine::Input)
}

async fn write_channel_data(
    writer: &mut Connection,
    dut: &str,
    channel: CanonicalChannel,
    data: &[u8],
) -> std::io::Result<()> {
    let notification = Notification {
        jsonrpc: JSONRPC_VERSION,
        method: NOTIFICATION_CHANNEL_DATA,
        params: ChannelDataParams {
            dut: dut.to_owned(),
            channel,
            data: ChannelData::from_bytes(data),
        },
    };
    write_message(writer, &notification).await
}

async fn write_channel_lease(
    writer: &mut Connection,
    params: &ChannelLeaseParams,
) -> std::io::Result<()> {
    let notification = Notification {
        jsonrpc: JSONRPC_VERSION,
        method: NOTIFICATION_CHANNEL_LEASE,
        params,
    };
    write_message(writer, &notification).await
}

async fn write_channel_input_refused(
    writer: &mut Connection,
    dut: &str,
    channel: CanonicalChannel,
) -> std::io::Result<()> {
    let notification = Notification {
        jsonrpc: JSONRPC_VERSION,
        method: NOTIFICATION_CHANNEL_INPUT_REFUSED,
        params: ChannelInputRefusedParams {
            dut: dut.to_owned(),
            channel,
        },
    };
    write_message(writer, &notification).await
}

#[derive(serde::Serialize)]
struct Notification<P> {
    jsonrpc: &'static str,
    method: &'static str,
    params: P,
}

enum Rejection {
    Parse {
        detail: String,
    },
    Invalid {
        id: Option<RequestId>,
        detail: String,
    },
}

impl Rejection {
    fn into_response(self) -> Response {
        match self {
            Rejection::Parse { detail } => {
                Response::protocol_failure(None, ProtocolKind::PARSE_ERROR, detail)
            }
            Rejection::Invalid { id, detail } => {
                Response::protocol_failure(id, ProtocolKind::INVALID_REQUEST, detail)
            }
        }
    }
}

fn decode(line: &str) -> Result<Request, Rejection> {
    let value: Value = serde_json::from_str(line).map_err(|error| Rejection::Parse {
        detail: format!("malformed JSON: {error}"),
    })?;
    let id = id_of(&value);
    let request: Request = serde_json::from_value(value).map_err(|error| Rejection::Invalid {
        id: id.clone(),
        detail: format!("not a JSON-RPC request: {error}"),
    })?;
    if request.jsonrpc != JSONRPC_VERSION {
        return Err(Rejection::Invalid {
            id: request.id.clone(),
            detail: format!(
                "jsonrpc must be \"{JSONRPC_VERSION}\", not \"{}\"",
                request.jsonrpc
            ),
        });
    }
    Ok(request)
}

fn id_of(value: &Value) -> Option<RequestId> {
    match value.get("id")? {
        Value::Number(number) => number.as_i64().map(RequestId::Number),
        Value::String(text) => Some(RequestId::String(text.clone())),
        _ => None,
    }
}

async fn write_response(writer: &mut Connection, response: &Response) -> std::io::Result<()> {
    write_message(writer, response).await
}

async fn write_message<T: serde::Serialize>(
    writer: &mut Connection,
    message: &T,
) -> std::io::Result<()> {
    let mut encoded = serde_json::to_string(message).map_err(std::io::Error::other)?;
    encoded.push('\n');
    writer.write_all(encoded.as_bytes()).await?;
    writer.flush().await
}

async fn dispatch(request: &Request, state: &State, owner: Owner) -> (Response, bool) {
    let id = request.id.clone();
    match request.method.as_str() {
        METHOD_DAEMON_STATUS => {
            let status = DaemonStatus {
                running: true,
                pid: Some(state.pid),
                started_at: Some(state.started_at.clone()),
                endpoint: Some(state.endpoint.clone()),
                protocol: Some(state.protocol),
                connections: Some(
                    u32::try_from(state.connections.load(Ordering::SeqCst)).unwrap_or(u32::MAX),
                ),
            };
            (as_response(id, status), false)
        }
        METHOD_DAEMON_STOP => {
            let result = StopResult {
                stopped: true,
                pid: Some(state.pid),
            };
            (as_response(id, result), true)
        }
        METHOD_DEVICE_LIST => (serve_device_list(state, request).await, false),
        METHOD_DEVICE_STATUS => serve_device_status(state, request).await,
        METHOD_DEVICE_PROVISION => serve_device_provision(state, request).await,
        METHOD_DEVICE_READ => serve_device_read(state, request).await,
        METHOD_DEVICE_RUN => serve_device_run(state, request).await,
        METHOD_CHANNEL_LIST => serve_channel_list(state, request).await,
        METHOD_CHANNEL_READ => serve_channel_read(state, request).await,
        METHOD_CHANNEL_SEND => serve_channel_send(state, request).await,
        METHOD_CHANNEL_LEND => serve_channel_lend(state, owner, request).await,
        METHOD_CHANNEL_RELEASE => serve_channel_release(state, owner, request).await,
        other => (
            Response::protocol_failure(
                id,
                ProtocolKind::UNKNOWN_METHOD,
                format!("unknown method: {other}"),
            ),
            false,
        ),
    }
}

async fn serve_device_list(state: &State, request: &Request) -> Response {
    let id = request.id.clone();
    if request.params.is_some() {
        return Response::protocol_failure(
            id,
            ProtocolKind::INVALID_REQUEST,
            "device.list takes no parameters",
        );
    }
    match bench(state).await {
        Ok(bench) => respond(id, state.discovery.snapshot(&bench.boards)),
        Err(error) => domain_failure(id, error),
    }
}

async fn serve_device_status(state: &State, request: &Request) -> (Response, bool) {
    let params = match decode_params::<DeviceStatusParams>(request, true) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    let result = device_status(state, params.dut.as_deref()).await;
    (respond(request.id.clone(), result), false)
}

async fn serve_device_provision(state: &State, request: &Request) -> (Response, bool) {
    let params = match decode_params::<DeviceProvisionParams>(request, false) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    let Some(data) = params.data.decode() else {
        return (
            Response::protocol_failure(
                request.id.clone(),
                ProtocolKind::INVALID_REQUEST,
                "device.provision data is not valid base64",
            ),
            false,
        );
    };
    let result = device_provision(
        state,
        &params.hw_id,
        &params.path,
        Arc::from(data),
        params.document,
    )
    .await;
    (respond(request.id.clone(), result), false)
}

async fn serve_device_read(state: &State, request: &Request) -> (Response, bool) {
    let params = match decode_params::<DeviceReadParams>(request, false) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    if let Err(error) = hand_control_link::path::validate(&params.path) {
        return (
            Response::protocol_failure(
                request.id.clone(),
                ProtocolKind::INVALID_REQUEST,
                format!("invalid device.read path: {error}"),
            ),
            false,
        );
    }
    let result = device_read(state, params.device.as_deref(), &params.path).await;
    (respond(request.id.clone(), result), false)
}

async fn serve_device_run(state: &State, request: &Request) -> (Response, bool) {
    let params = match decode_params::<DeviceRunParams>(request, false) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    let result = device_run(
        state,
        params.device.as_deref(),
        &params.function,
        &params.args,
        &params.cwd,
    )
    .await;
    (respond(request.id.clone(), result), false)
}

async fn serve_channel_list(state: &State, request: &Request) -> (Response, bool) {
    let params = match decode_params::<ChannelListParams>(request, true) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    let result = state.channels.list(params.dut.as_deref()).await;
    (respond(request.id.clone(), result), false)
}

async fn serve_channel_read(state: &State, request: &Request) -> (Response, bool) {
    let params = match decode_params::<ChannelReadParams>(request, false) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    let result = state
        .channels
        .read(params.dut.as_deref(), &params.channel, params.tail)
        .await;
    (respond(request.id.clone(), result), false)
}

async fn serve_channel_send(state: &State, request: &Request) -> (Response, bool) {
    let params = match decode_params::<ChannelSendParams>(request, false) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    let Some(data) = params.data.decode() else {
        return (
            Response::protocol_failure(
                request.id.clone(),
                ProtocolKind::INVALID_REQUEST,
                "channel.send data is not valid base64",
            ),
            false,
        );
    };
    let result = state
        .channels
        .send(
            params.dut.as_deref(),
            &params.channel,
            data,
            params.append_line_ending,
        )
        .await;
    (respond(request.id.clone(), result), false)
}

async fn serve_channel_lend(state: &State, owner: Owner, request: &Request) -> (Response, bool) {
    let params = match decode_params::<ChannelLendParams>(request, false) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    let result = state.channels.lend(owner, &params).await;
    (respond(request.id.clone(), result), false)
}

async fn serve_channel_release(state: &State, owner: Owner, request: &Request) -> (Response, bool) {
    let params = match decode_params::<ChannelReleaseParams>(request, false) {
        Ok(params) => params,
        Err(response) => return (*response, false),
    };
    let result = state.channels.release(owner, &params).await;
    (respond(request.id.clone(), result), false)
}

fn respond<T: serde::Serialize>(
    id: Option<RequestId>,
    result: Result<T, DiscoveryError>,
) -> Response {
    match result {
        Ok(value) => as_response(id, value),
        Err(error) => domain_failure(id, error),
    }
}

async fn bench(state: &State) -> Result<Bench, DiscoveryError> {
    let control = Arc::clone(&state.control);
    tokio::task::spawn_blocking(move || control.bench())
        .await
        .map_err(|error| DiscoveryError::internal(format!("the bench read failed: {error}")))?
}

async fn warm_sweep(state: Arc<State>, interval: Duration) {
    loop {
        tokio::time::sleep(interval).await;
        sweep_once(&state).await;
    }
}

async fn warm_sweep_steps(state: Arc<State>, mut steps: mpsc::Receiver<oneshot::Sender<()>>) {
    while let Some(scanned) = steps.recv().await {
        sweep_once(&state).await;
        let _ = scanned.send(());
    }
}

async fn sweep_once(state: &State) {
    if let Ok(bench) = bench(state).await {
        warm_bench(state, &bench).await;
    }
}

async fn warm_bench(state: &State, bench: &Bench) {
    if state.warming.is_none() {
        return;
    }
    for board in &bench.boards {
        if state
            .control
            .package_needs_fill(&board.hw_id, &board.control_port)
        {
            let _ = state
                .control
                .read(&board.hw_id, &board.control_port, PACKAGE_PATH)
                .await;
        }
        if !state.control.warm_needed(&board.hw_id, &board.control_port) {
            continue;
        }
        state
            .control
            .warm(&board.hw_id, &board.control_port, CallScript::Board);
    }
}

async fn device_status(
    state: &State,
    selector: Option<&str>,
) -> Result<DeviceStatusResult, DiscoveryError> {
    let bench = bench(state).await?;
    warm_bench(state, &bench).await;
    let mut devices = Vec::new();
    match selector {
        Some(selector) => {
            let Some(board) = bench.boards.iter().find(|board| board.hw_id == selector) else {
                return Err(no_match(selector));
            };
            devices.push(
                live_entry(
                    state,
                    bench.dut(&board.hw_id),
                    board.hw_id.clone(),
                    board.model.is_some(),
                    Some(board.control_port.as_str()),
                )
                .await,
            );
        }
        None => {
            for board in &bench.boards {
                devices.push(
                    live_entry(
                        state,
                        bench.dut(&board.hw_id),
                        board.hw_id.clone(),
                        board.model.is_some(),
                        Some(board.control_port.as_str()),
                    )
                    .await,
                );
            }
        }
    }
    Ok(DeviceStatusResult { devices }.sorted())
}

async fn live_entry(
    state: &State,
    dut: String,
    hw_id: String,
    configured: bool,
    port: Option<&str>,
) -> DeviceStatusEntry {
    let Some(port) = port else {
        return DeviceStatusEntry {
            dut,
            hw_id,
            online: false,
            configured,
            reachable: false,
            protocol: None,
            firmware: None,
            uptime: None,
            mp_runtime: None,
            error: Some(NO_PORT_ERROR.to_owned()),
        };
    };
    match state.control.ping(&hw_id, port).await {
        Ok(PingReading {
            protocol,
            firmware,
            uptime,
            heartbeat,
        }) => DeviceStatusEntry {
            dut,
            hw_id,
            online: true,
            configured,
            reachable: true,
            protocol: Some(protocol),
            firmware: Some(firmware),
            uptime: Some(uptime),
            mp_runtime: Some(MpRuntimeStatus { heartbeat }),
            error: None,
        },
        Err(error) => DeviceStatusEntry {
            dut,
            hw_id,
            online: true,
            configured,
            reachable: false,
            protocol: None,
            firmware: None,
            uptime: None,
            mp_runtime: None,
            error: Some(error),
        },
    }
}

fn no_match(selector: &str) -> DiscoveryError {
    selector_not_found(selector, SELECTOR_HINT)
}

const SELECTOR_HINT: &str = "name a 16-digit hw_id";

async fn device_provision(
    state: &State,
    hw_id: &str,
    path: &str,
    data: Arc<[u8]>,
    document: Option<String>,
) -> Result<DeviceProvisionResult, DiscoveryError> {
    let bench = bench(state).await?;
    let Some(port) = bench.port(hw_id).map(str::to_owned) else {
        return Err(
            board_failure(hw_id, path, "no control port enumerates for this board").with_hint(
                "connect the board and retry; `hand device status` reports the ports it enumerates",
            ),
        );
    };
    if let Some(document) = document {
        if let Ok(manifest) = crate::control::read_manifest(&data) {
            if let Ok(Some(declared)) = state.channels.declared_channels(hw_id).await {
                crate::channel::config::judge_setup_entries(
                    Path::new(&document),
                    declared,
                    &manifest,
                )?;
            }
        }
    }
    let size = state
        .control
        .provision(hw_id, &port, path, Arc::clone(&data))
        .await
        .map_err(|detail| board_failure(hw_id, path, detail))?;
    if state.warming.is_some() {
        if let Some(script) = package_script(&data) {
            state
                .control
                .warm_published(hw_id, &port, CallScript::Local(script));
        }
    }
    Ok(DeviceProvisionResult {
        hw_id: hw_id.to_owned(),
        path: path.to_owned(),
        size: u64::try_from(size).unwrap_or(u64::MAX),
    })
}

fn package_script(package: &[u8]) -> Option<Arc<[u8]>> {
    let layout = inspect(package).ok()?;
    let section = layout
        .sections
        .iter()
        .find(|section| section.kind == SCRIPT_TYPE)?;
    let start = section.offset as usize;
    Some(Arc::from(&package[start..start + section.length as usize]))
}

fn board_failure(hw_id: &str, path: &str, detail: impl std::fmt::Display) -> DiscoveryError {
    DiscoveryError {
        kind: ErrorKind::DeviceProvisionFailed,
        message: format!("cannot provision {path} to board {hw_id}: {detail}"),
        hint: None,
    }
}

async fn device_read(
    state: &State,
    selector: Option<&str>,
    path: &str,
) -> Result<DeviceReadResult, DiscoveryError> {
    let bench = bench(state).await?;
    let Selected { hw_id, port, .. } = bench.select(selector)?;
    let data = state
        .control
        .read(&hw_id, &port, path)
        .await
        .map_err(|error| read_failure(&hw_id, path, &error))?;
    Ok(DeviceReadResult {
        hw_id,
        path: path.to_owned(),
        data: Bytes::from_bytes(&data),
    })
}

fn read_failure(hw_id: &str, path: &str, error: &ReadError) -> DiscoveryError {
    if error.is_path_unknown() {
        return DiscoveryError::config_invalid(format!(
            "cannot read {path} from board {hw_id}: the board stores no file at that path"
        ))
        .with_hint(publish_hint(hw_id));
    }
    DiscoveryError::channel(
        ErrorKind::ChannelOffline,
        format!("cannot read {path} from board {hw_id}: {}", error.detail),
    )
}

async fn device_run(
    state: &State,
    selector: Option<&str>,
    function: &str,
    args: &[CallArg],
    cwd: &str,
) -> Result<DeviceRunResult, DiscoveryError> {
    let bench = bench(state).await?;
    let Selected {
        hw_id,
        port: control_port,
        ..
    } = bench.select(selector)?;
    let package = match state.warming {
        Some(interval) => {
            state
                .control
                .package_or_fill(&hw_id, interval + FILL_WAIT_SLACK)
                .await
        }
        None => state.control.package(&hw_id),
    };
    let Some(model) = package.as_ref().and_then(CachedPackage::model) else {
        return Err(match package {
            Some(CachedPackage::Invalid { reason, .. }) => DiscoveryError::config_invalid(format!(
                "cannot call `{function}` on board {hw_id}: {PACKAGE_PATH} breaks a package \
                     rule: {reason}"
            ))
            .with_hint(republish_hint(&hw_id)),
            _ => DiscoveryError::config_invalid(format!(
                "cannot call `{function}` on board {hw_id}: the board stores no {PACKAGE_PATH}"
            ))
            .with_hint(publish_hint(&hw_id)),
        });
    };
    if let Ok(Some(conflict)) = state.channels.settings_conflict(&hw_id).await {
        return Err(DiscoveryError::config_invalid(format!(
            "cannot call `{function}` on board {hw_id}: {}",
            conflict.message
        ))
        .with_hint(republish_hint(&hw_id)));
    }
    let resolved = plugin::resolve(
        Path::new(cwd),
        &Published {
            model: model.to_owned(),
        },
    )?;
    let (source, document, script, source_bytes) = match resolved {
        Resolved::Board => (
            CallSource::Board,
            PACKAGE_PATH.to_owned(),
            PACKAGE_PATH.to_owned(),
            CallScript::Board,
        ),
        Resolved::Local(plugin) => {
            let script_path = plugin.script().to_path_buf();
            let bytes = std::fs::read(&script_path)
                .map_err(|error| script_error(plugin.document(), &script_path, &error))?;
            (
                CallSource::Local,
                plugin.document().display().to_string(),
                script_path.display().to_string(),
                CallScript::Local(Arc::from(bytes)),
            )
        }
    };
    let output = state
        .control
        .call(&hw_id, &control_port, source_bytes, function, args)
        .await
        .map_err(|failure| run_failure(&hw_id, function, &script, &failure))?;
    Ok(DeviceRunResult {
        hw_id,
        function: function.to_owned(),
        source,
        document,
        script,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        truncated: output.truncated,
        injected: output.injected,
    })
}

fn run_failure(hw_id: &str, function: &str, script: &str, failure: &CallFailure) -> DiscoveryError {
    match failure {
        CallFailure::Offline(detail) => DiscoveryError::channel(
            ErrorKind::ChannelOffline,
            format!("cannot call `{function}` on board {hw_id}: {detail}"),
        ),
        CallFailure::Expired => DiscoveryError::channel(
            ErrorKind::ChannelClientTooSlow,
            format!("cannot call `{function}` on board {hw_id}: {failure}"),
        ),
        CallFailure::PackageAbsent(detail) => DiscoveryError::config_invalid(format!(
            "cannot call `{function}` on board {hw_id}: the board stores no {PACKAGE_PATH} \
             ({detail})"
        ))
        .with_hint(publish_hint(hw_id)),
        CallFailure::PackageInvalid(detail) => DiscoveryError::config_invalid(format!(
            "cannot call `{function}` on board {hw_id}: {PACKAGE_PATH} breaks a package rule: \
             {detail}"
        ))
        .with_hint(republish_hint(hw_id)),
        CallFailure::Raised {
            injection,
            traceback,
            truncated,
        } => {
            let cut = if *truncated {
                format!("\n(the traceback is cut at the {CAPTURE_CAP} byte cap)")
            } else {
                String::new()
            };
            if *injection {
                DiscoveryError::config_invalid(format!(
                    "the script {script} on board {hw_id} raised:\n{traceback}{cut}"
                ))
            } else {
                DiscoveryError::config_invalid(format!(
                    "the function `{function}` on board {hw_id} raised:\n{traceback}{cut}"
                ))
            }
        }
    }
}

fn decode_params<T: DeserializeOwned>(
    request: &Request,
    optional: bool,
) -> Result<T, Box<Response>> {
    let value = match (&request.params, optional) {
        (Some(Value::Null), _) | (None, true) => Value::Object(serde_json::Map::new()),
        (Some(value), _) => value.clone(),
        (None, false) => {
            return Err(Box::new(Response::protocol_failure(
                request.id.clone(),
                ProtocolKind::INVALID_REQUEST,
                format!("{} requires parameters", request.method),
            )));
        }
    };
    serde_json::from_value(value).map_err(|error| {
        Box::new(Response::protocol_failure(
            request.id.clone(),
            ProtocolKind::INVALID_REQUEST,
            format!("invalid {} parameters: {error}", request.method),
        ))
    })
}

fn unavailable(method: &str) -> DiscoveryError {
    DiscoveryError {
        kind: ErrorKind::Internal,
        message: format!("{method} is not served by this channel backend"),
        hint: None,
    }
}

fn domain_failure(id: Option<RequestId>, error: DiscoveryError) -> Response {
    Response::failure(id, DOMAIN_ERROR, error.rpc_message(), Some(error.payload()))
}

fn as_response<T: serde::Serialize>(id: Option<RequestId>, value: T) -> Response {
    match serde_json::to_value(value) {
        Ok(value) => Response::success(id, value),
        Err(error) => Response::failure(
            id,
            INTERNAL_ERROR,
            "cannot encode the result",
            Some(ErrorPayload::new(ErrorKind::Internal, error.to_string())),
        ),
    }
}

impl ChannelService for ChannelManager {
    fn settings_conflict<'a>(
        &'a self,
        hw_id: &'a str,
    ) -> ChannelFuture<'a, Option<DiscoveryError>> {
        Box::pin(async move { Ok(ChannelManager::settings_conflict(self, hw_id).await) })
    }

    fn declared_channels<'a>(
        &'a self,
        hw_id: &'a str,
    ) -> ChannelFuture<'a, Option<Vec<(CanonicalChannel, DeclaredChannel)>>> {
        Box::pin(async move { Ok(ChannelManager::declared_channels(self, hw_id).await) })
    }

    fn list<'a>(&'a self, dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        Box::pin(async move { ChannelManager::list(self, dut).await })
    }

    fn read<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        Box::pin(async move { ChannelManager::read(self, dut, channel, tail).await })
    }

    fn send<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        data: Vec<u8>,
        append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        Box::pin(async move {
            ChannelManager::send(self, dut, channel, &data, append_line_ending).await
        })
    }

    fn input<'a>(
        &'a self,
        hw_id: &'a str,
        channel: CanonicalChannel,
        data: Vec<u8>,
        delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        Box::pin(async move { ChannelManager::input(self, hw_id, channel, &data, delivery).await })
    }

    fn attach<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>> {
        Box::pin(async move {
            ChannelManager::attach(self, dut, channel, tail)
                .await
                .map(|attachment| Box::new(attachment) as Box<dyn AttachmentStream>)
        })
    }

    fn lend<'a>(
        &'a self,
        owner: Owner,
        params: &'a ChannelLendParams,
    ) -> ChannelFuture<'a, ChannelLendResult> {
        Box::pin(async move { ChannelManager::lend(self, owner, params).await })
    }

    fn release<'a>(
        &'a self,
        owner: Owner,
        params: &'a ChannelReleaseParams,
    ) -> ChannelFuture<'a, ChannelReleaseResult> {
        Box::pin(async move { ChannelManager::release(self, owner, params).await })
    }

    fn connection_guard(&self) -> Box<dyn ConnectionGuard> {
        Box::new(ChannelManager::connection_guard(self))
    }

    fn mark_stopping(&self) {
        ChannelManager::begin_shutdown(self);
    }

    fn release_connection<'a>(&'a self, owner: Owner) -> ChannelFuture<'a, usize> {
        Box::pin(async move { Ok(ChannelManager::release_owner(self, owner).await) })
    }

    fn finish_connection_cleanup<'a>(&'a self) -> ChannelFuture<'a, usize> {
        Box::pin(async move { Ok(ChannelManager::release_queued_owners(self).await) })
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::Listener;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

    const ERROR_PIPE_BUSY: i32 = 231;

    fn scratch_name(test: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("hand-server-{}-{test}", std::process::id()));
        crate::endpoint::Endpoint::in_dir(base)
            .expect("an endpoint name")
            .socket_path()
            .to_path_buf()
    }

    async fn connect(name: &Path) -> NamedPipeClient {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match ClientOptions::new().open(name) {
                Ok(client) => return client,
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY)
                        && Instant::now() < deadline =>
                {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Err(error) => panic!("cannot open {}: {error}", name.display()),
            }
        }
    }

    async fn echo(client: NamedPipeClient, line: &str) -> String {
        let (read_half, mut write_half) = split_connection_of(client);
        write_half
            .write_all(line.as_bytes())
            .await
            .expect("a writable connection");
        write_half.flush().await.expect("a flushed connection");
        let mut reader = BufReader::new(read_half);
        let mut answered = String::new();
        reader
            .read_line(&mut answered)
            .await
            .expect("an echoed line");
        answered
    }

    fn split_connection_of(
        client: NamedPipeClient,
    ) -> (
        tokio::io::ReadHalf<NamedPipeClient>,
        tokio::io::WriteHalf<NamedPipeClient>,
    ) {
        tokio::io::split(client)
    }

    #[tokio::test]
    async fn a_cancelled_accept_keeps_the_endpoint_open() {
        let name = scratch_name("cancelled-accept");
        let mut listener = Listener::bind(&name).expect("a listener");
        let mut accept = Box::pin(listener.accept());
        tokio::select! {
            biased;
            result = accept.as_mut() => panic!("no client has connected yet: {result:?}"),
            () = tokio::task::yield_now() => {}
        }
        drop(accept);

        let client = connect(&name).await;
        let mut connection = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("the next accept waits on the armed instance")
            .expect("an accepted connection");
        let (client_reads, mut client_writes) = split_connection_of(client);
        client_writes
            .write_all(b"hello\n")
            .await
            .expect("a written request");
        client_writes.flush().await.expect("a flushed request");
        let mut line = [0u8; 6];
        connection
            .read_exact(&mut line)
            .await
            .expect("the request arrives on the connection the cancel kept armed");
        assert_eq!(&line, b"hello\n", "the cancelled accept cost nothing");
        drop(client_reads);
    }

    #[tokio::test]
    async fn two_clients_are_served_at_the_same_time() {
        let name = scratch_name("two-clients");
        let mut listener = Listener::bind(&name).expect("a listener");
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let connection = listener.accept().await.expect("an accepted connection");
                let (read_half, mut write_half) = tokio::io::split(connection);
                tokio::spawn(async move {
                    let mut reader = BufReader::new(read_half);
                    let mut line = String::new();
                    let _ = reader.read_line(&mut line).await;
                    let _ = write_half.write_all(line.as_bytes()).await;
                    let _ = write_half.flush().await;
                });
            }
        });

        let first = connect(&name).await;
        let second = connect(&name).await;
        let (first_line, second_line) =
            tokio::join!(echo(first, "alpha\n"), echo(second, "beta\n"));
        server.await.expect("the accept loop ends");

        assert_eq!(first_line, "alpha\n", "the first client is served");
        assert_eq!(second_line, "beta\n", "the second client is served");
    }
}
