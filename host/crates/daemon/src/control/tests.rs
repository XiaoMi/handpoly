use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::Instant;

use super::{
    Bench, BenchSource, CallFailure, CallScript, Control, ControlBackend, ControlBackendFactory,
    DescribeError, PingReading, ReadError, Selected, StreamRoute, Turn, PACKAGE_PATH, PATH_UNKNOWN,
};
use crate::discovery::DiscoveryError;
use crate::plugin_package::{CHANNELS_TYPE, MANIFEST_TYPE, SCRIPT_TYPE};
use crate::repl::{CallReply, ReplBackend, ReplBackendFactory, ReplError, ReplReply, SessionRepl};
use crate::test_support::{case, case_async, HW_ID, OTHER_HW_ID};
use hand_contracts::{render_call_expression, CallArg, ErrorKind};
use hand_control_link::link::StreamSink as LinkStreamSink;
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, StreamFrame, StreamFrameKind,
    StreamFrames, StreamOpenResult, Transport, UartSettings,
};
use hand_test_support::control_board::{sample_description, Gate};
use hand_test_support::fixtures::package;

const PORT: &str = "/dev/hand-control-test";
const OTHER_PORT: &str = "/dev/hand-control-test-other";
const PATH: &str = "/product/plugin.pkg";
const WAIT: Duration = Duration::from_secs(2);

fn reading() -> PingReading {
    PingReading {
        protocol: 0,
        firmware: "0.1.0+fixture".to_owned(),
        uptime: 4_296_201_863,
        heartbeat: 4242,
    }
}

#[derive(Default)]
struct BoardState {
    open_error: Option<String>,
    ping: Option<Result<PingReading, String>>,
    describe: Option<Result<DescribeResult, DescribeError>>,
    put: Option<Result<(), String>>,
    get: Option<Result<Vec<u8>, ReadError>>,
    stored: Vec<u8>,
    events: Vec<&'static str>,
    opens: usize,
    pings: usize,
    describes: usize,
    puts: usize,
    gets: usize,
    drops: usize,
    emit_on_ping: Option<StreamFrame>,
    emit_idle: Option<StreamFrame>,
    emit_idle_steps: Vec<StreamFrame>,
    steps_served: usize,
    rebind_after: usize,
    rebind: Option<RebindStep>,
    stream_writes: Vec<(u16, Vec<u8>)>,
    write_answer: Option<Result<u32, String>>,
    rebind_on_write: Option<RebindStep>,
    stream_open_refusal: Option<String>,
    stream_opens: usize,
}

#[derive(Clone, Default)]
struct Board {
    state: Arc<Mutex<BoardState>>,
    gate: Arc<Gate>,
}

/// A rebind the fake board fires mid-exchange: once `after` idle frames have
/// been served, `route` replaces the bound route of `stream` on `routes`, the
/// way the manager's periodic reconcile rebinds a channel.
struct RebindStep {
    after: usize,
    routes: Arc<super::StreamRoutes>,
    route: Arc<dyn StreamRoute>,
    stream: u16,
}

impl Board {
    fn with<R>(&self, read: impl FnOnce(&BoardState) -> R) -> R {
        read(&self.state.lock().expect("the board"))
    }

    fn with_mut<R>(&self, write: impl FnOnce(&mut BoardState) -> R) -> R {
        write(&mut self.state.lock().expect("the board"))
    }
}

impl BoardState {
    /// The next scripted idle frame, one per idle call the way the board's
    /// reply arrives across pump quanta; once [`BoardState::rebind_after`]
    /// frames have been served, the armed rebind replaces the bound route.
    fn next_idle_step(&mut self) -> Option<StreamFrame> {
        if self.emit_idle_steps.is_empty() {
            return None;
        }
        if self.steps_served == self.rebind_after {
            if let Some(step) = self.rebind.take() {
                assert_eq!(step.after, self.steps_served, "the armed rebind fires");
                step.routes.bind(step.stream, Arc::clone(&step.route));
            }
        }
        let frame = self.emit_idle_steps.remove(0);
        self.steps_served += 1;
        Some(frame)
    }
}

struct FakePort {
    board: Board,
    sink: Arc<dyn LinkStreamSink>,
}

impl ControlBackend for FakePort {
    fn ping(&mut self) -> Result<PingReading, String> {
        let board = &self.board;
        board.with_mut(|state| state.events.push("ping"));
        board.gate.wait();
        board.with_mut(|state| state.pings += 1);
        if let Some(frame) = board.with(|state| state.emit_on_ping.clone()) {
            self.sink.stream_frame(&frame);
        }
        board
            .with(|state| state.ping.clone())
            .unwrap_or(Ok(reading()))
    }

    fn describe(&mut self) -> Result<DescribeResult, DescribeError> {
        let board = &self.board;
        board.with_mut(|state| state.events.push("describe"));
        board.gate.wait();
        board.with_mut(|state| state.describes += 1);
        board
            .with(|state| state.describe.clone())
            .unwrap_or_else(|| Ok(sample_description()))
    }

    fn put_file(&mut self, _path: &str, data: &[u8]) -> Result<(), String> {
        let board = &self.board;
        board.with_mut(|state| state.events.push("put"));
        board.gate.wait();
        let refused = board.with_mut(|state| {
            state.puts += 1;
            state.put.clone()
        });
        match refused {
            Some(Err(detail)) => Err(detail),
            _ => {
                board.with_mut(|state| state.stored = data.to_vec());
                Ok(())
            }
        }
    }

    fn get_file(&mut self, _path: &str) -> Result<Vec<u8>, ReadError> {
        let board = &self.board;
        board.with_mut(|state| state.events.push("get"));
        board.gate.wait();
        let scripted = board.with_mut(|state| {
            state.gets += 1;
            state.get.clone()
        });
        scripted.unwrap_or_else(|| Ok(board.with(|state| state.stored.clone())))
    }

    fn stream_open(&mut self, _stream: u16) -> Result<StreamOpenResult, String> {
        let board = &self.board;
        board.with_mut(|state| {
            state.events.push("stream-open");
            state.stream_opens += 1;
        });
        board.gate.wait();
        let refused = board.with_mut(|state| state.stream_open_refusal.take());
        match refused {
            Some(detail) => Err(detail),
            None => Ok(StreamOpenResult {
                transport: Transport::Uart,
                frames: StreamFrames::Bytes,
            }),
        }
    }

    fn stream_close(&mut self, _stream: u16) -> Result<(), String> {
        let board = &self.board;
        board.with_mut(|state| state.events.push("stream-close"));
        board.gate.wait();
        Ok(())
    }

    fn stream_configure(&mut self, _stream: u16, _settings: &UartSettings) -> Result<(), String> {
        let board = &self.board;
        board.with_mut(|state| state.events.push("stream-configure"));
        board.gate.wait();
        Ok(())
    }

    fn stream_write(&mut self, stream: u16, data: &[u8]) -> Result<u32, String> {
        let board = &self.board;
        board.with_mut(|state| state.events.push("stream-write"));
        board.gate.wait();
        board.with_mut(|state| state.stream_writes.push((stream, data.to_vec())));
        if let Some(step) = board.with_mut(|state| state.rebind_on_write.take()) {
            step.routes.bind(step.stream, step.route);
        }
        board
            .with(|state| state.write_answer.clone())
            .unwrap_or(Ok(data.len() as u32))
    }

    fn idle(&mut self, _bound: std::time::Duration) -> Result<(), String> {
        let frames = self.board.with_mut(|state| state.emit_idle.take());
        if let Some(frame) = frames {
            self.sink.stream_frame(&frame);
        }
        let step = self.board.with_mut(|state| state.next_idle_step());
        if let Some(frame) = step {
            self.sink.stream_frame(&frame);
        }
        Ok(())
    }
}

impl Drop for FakePort {
    fn drop(&mut self) {
        self.board.with_mut(|state| state.drops += 1);
    }
}

#[derive(Default)]
struct FakeFactory {
    boards: Mutex<HashMap<String, Board>>,
}

impl FakeFactory {
    fn board(&self, port: &str) -> Board {
        self.boards
            .lock()
            .expect("the fake factory")
            .entry(port.to_owned())
            .or_default()
            .clone()
    }
}

impl ControlBackendFactory for FakeFactory {
    fn open(
        &self,
        port: &str,
        sink: Arc<dyn LinkStreamSink>,
    ) -> Result<Box<dyn ControlBackend>, String> {
        let board = self.board(port);
        let refused = board.with_mut(|state| {
            state.opens += 1;
            state.open_error.take()
        });
        match refused {
            Some(detail) => Err(detail),
            None => Ok(Box::new(FakePort { board, sink })),
        }
    }
}

struct FakeBench(Mutex<Bench>);

impl FakeBench {
    fn set_ports(&self, ports: &[(&str, &str)]) {
        let mut bench = self.0.lock().expect("the bench");
        bench.boards.clear();
        for (hw_id, port) in ports {
            bench.boards.push(super::Board {
                hw_id: (*hw_id).to_owned(),
                control_port: (*port).to_owned(),
                model: None,
            });
        }
    }
}

impl BenchSource for FakeBench {
    fn bench(&self) -> Result<Bench, DiscoveryError> {
        Ok(self.0.lock().expect("the bench").clone())
    }
}

fn control(factory: &Arc<FakeFactory>) -> Control {
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    Control::with(backends, Arc::new(FakeBench(Mutex::new(Bench::default()))))
}

async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

fn control_reads_the_bench_from_its_source() {
    let bench = Bench {
        boards: vec![super::Board {
            hw_id: HW_ID.to_owned(),
            control_port: PORT.to_owned(),
            model: None,
        }],
    };
    let control = Control::with(
        Arc::new(FakeFactory::default()),
        Arc::new(FakeBench(Mutex::new(bench.clone()))),
    );
    assert_eq!(control.bench().expect("the scripted bench"), bench);
}

async fn control_opens_once_and_keeps_the_port_between_turns() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);

    let first = control.ping(HW_ID, PORT).await.expect("a reading");
    let second = control.ping(HW_ID, PORT).await.expect("a reading");
    assert_eq!(first, reading());
    assert_eq!(second, reading());

    let board = factory.board(PORT);
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "one open for the session"
    );
    assert_eq!(board.with(|state| state.pings), 2, "each turn pings once");
    assert_eq!(
        board.with(|state| state.drops),
        0,
        "the port is kept while the session lives"
    );
}

async fn control_serves_turns_one_at_a_time_in_arrival_order() {
    let factory = Arc::new(FakeFactory::default());
    let control = Arc::new(control(&factory));
    let board = factory.board(PORT);
    board.gate.hold();

    let first = {
        let control = Arc::clone(&control);
        tokio::spawn(async move {
            control
                .provision(HW_ID, PORT, PATH, Arc::from(&b"one"[..]))
                .await
        })
    };
    wait_until("the first write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;
    let second = {
        let control = Arc::clone(&control);
        tokio::spawn(async move {
            control
                .provision(HW_ID, PORT, PATH, Arc::from(&b"two"[..]))
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        board.with(|state| state.puts),
        0,
        "the second turn may not start before the first finishes"
    );

    board.gate.release();
    assert_eq!(first.await.expect("the task"), Ok(3));
    assert_eq!(second.await.expect("the task"), Ok(3));
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["put", "get", "put", "get"],
        "the write, the read-back and the comparison are one turn"
    );
    assert_eq!(board.with(|state| state.stored.clone()), b"two".to_vec());
}

async fn control_provision_answers_only_when_the_bytes_agree() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);

    assert_eq!(
        control
            .provision(HW_ID, PORT, PATH, Arc::from(&b"HPKG package"[..]))
            .await,
        Ok(12)
    );
    assert_eq!(board.with(|state| state.puts), 1);
    assert_eq!(board.with(|state| state.gets), 1);
    assert_eq!(
        board.with(|state| state.stored.clone()),
        b"HPKG package".to_vec()
    );
}

async fn control_reports_a_read_back_mismatch_and_drops_the_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| state.get = Some(Ok(b"HPKG differen".to_vec())));

    let failure = control
        .provision(HW_ID, PORT, PATH, Arc::from(&b"HPKG package"[..]))
        .await
        .expect_err("a mismatch fails");
    assert!(
        failure.contains("12-byte package read back differs"),
        "{failure}"
    );
    assert!(failure.contains("13 bytes"), "{failure}");
    wait_until("the mismatched session to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;
}

async fn control_refuses_a_put_the_board_rejects() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| state.put = Some(Err("the store is full".to_owned())));

    let failure = control
        .provision(HW_ID, PORT, PATH, Arc::from(&b"HPKG"[..]))
        .await
        .expect_err("a refused put fails");
    assert_eq!(failure, "the store is full");
    assert_eq!(board.with(|state| state.gets), 0, "no read-back follows");
}

async fn control_read_answers_the_whole_file_and_keeps_the_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| state.get = Some(Ok(b"HPKG package".to_vec())));

    assert_eq!(
        control.read(HW_ID, PORT, PATH).await,
        Ok(b"HPKG package".to_vec())
    );
    assert_eq!(
        control.read(HW_ID, PORT, PATH).await,
        Ok(b"HPKG package".to_vec())
    );
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["get", "get"],
        "a read is one exchange and writes nothing"
    );
    assert_eq!(board.with(|state| state.puts), 0);
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "a read that answered keeps the session's port"
    );
    assert_eq!(board.with(|state| state.drops), 0);
}

async fn control_read_waits_for_the_turn_queued_ahead() {
    let factory = Arc::new(FakeFactory::default());
    let control = Arc::new(control(&factory));
    let board = factory.board(PORT);
    board.gate.hold();

    let publishing = {
        let control = Arc::clone(&control);
        tokio::spawn(async move {
            control
                .provision(HW_ID, PORT, PATH, Arc::from(&b"one"[..]))
                .await
        })
    };
    wait_until("the write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;
    let reading = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { control.read(HW_ID, PORT, PATH).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        board.with(|state| state.gets),
        0,
        "the read may not start inside the provision turn"
    );

    board.gate.release();
    assert_eq!(publishing.await.expect("the task"), Ok(3));
    assert_eq!(
        reading.await.expect("the task"),
        Ok(b"one".to_vec()),
        "the read is served after the provision's turn ends"
    );
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["put", "get", "get"],
        "the write and its read-back finished before the read started"
    );
}

/// A read answered `path-unknown` reports the board's kind, drops nothing and
/// serves the next read on the same open session.
async fn control_read_reports_path_unknown_and_keeps_the_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            PATH_UNKNOWN,
            "path-unknown: no such file",
        )));
    });

    let failure = control
        .read(HW_ID, PORT, PATH)
        .await
        .expect_err("an absent file fails the read");
    assert_eq!(failure.kind, Some(PATH_UNKNOWN));
    assert!(failure.is_path_unknown());
    assert!(failure.detail.contains("no such file"), "{failure}");
    assert_eq!(board.with(|state| state.drops), 0);

    board.with_mut(|state| {
        state.get = None;
        state.stored = b"HPKG".to_vec();
    });
    assert_eq!(control.read(HW_ID, PORT, PATH).await, Ok(b"HPKG".to_vec()));
    assert_eq!(board.with(|state| state.opens), 1);
    assert_eq!(board.with(|state| state.gets), 2);
    assert_eq!(board.with(|state| state.drops), 0);
}

/// A read answered with another board kind also keeps the session for the next
/// read on the same port.
async fn control_read_reports_another_board_kind_and_keeps_the_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            "malformed-frame",
            "malformed-frame: bad frame",
        )));
    });

    let failure = control
        .read(HW_ID, PORT, PATH)
        .await
        .expect_err("the board error fails the read");
    assert_eq!(failure.kind, Some("malformed-frame"));
    assert!(!failure.is_path_unknown());

    board.with_mut(|state| {
        state.get = Some(Ok(b"HPKG next".to_vec()));
    });
    assert_eq!(
        control.read(HW_ID, PORT, PATH).await,
        Ok(b"HPKG next".to_vec())
    );
    assert_eq!(board.with(|state| state.opens), 1);
    assert_eq!(board.with(|state| state.gets), 2);
    assert_eq!(board.with(|state| state.drops), 0);
}

/// A read exchange that fails without a board answer drops the session, and
/// the next read opens a new one.
async fn control_read_without_a_board_answer_drops_the_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::transport("no response within 1000 ms")));
    });

    let failure = control
        .read(HW_ID, PORT, PATH)
        .await
        .expect_err("the transport failure fails the read");
    assert_eq!(failure.kind, None);
    wait_until("the failed session to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    board.with_mut(|state| {
        state.get = Some(Ok(b"HPKG fresh".to_vec()));
    });
    assert_eq!(
        control.read(HW_ID, PORT, PATH).await,
        Ok(b"HPKG fresh".to_vec())
    );
    assert_eq!(board.with(|state| state.opens), 2);
    assert_eq!(board.with(|state| state.gets), 2);
}

async fn control_read_reports_an_open_failure_without_a_board_kind() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| state.open_error = Some("the port is occupied".to_owned()));

    let failure = control
        .read(HW_ID, PORT, PATH)
        .await
        .expect_err("the open fails");
    assert_eq!(
        failure.kind, None,
        "no board answered, so the failure carries no board kind"
    );
    assert!(
        failure
            .detail
            .contains("cannot open the control port /dev/hand-control-test"),
        "{failure}"
    );
    assert!(failure.detail.contains("occupied"), "{failure}");

    assert_eq!(control.read(HW_ID, PORT, PATH).await, Ok(Vec::new()));
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "the next read opens a new session"
    );
}

async fn control_skips_a_queued_read_whose_caller_is_gone() {
    let factory = Arc::new(FakeFactory::default());
    let control = Arc::new(control(&factory));
    let board = factory.board(PORT);
    board.gate.hold();

    let first = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { control.ping(HW_ID, PORT).await })
    };
    wait_until("the ping to start", || {
        board.with(|state| state.events.contains(&"ping"))
    })
    .await;

    let session = control.session(HW_ID, PORT);
    let (reply, answer) = oneshot::channel();
    drop(answer);
    session
        .commands
        .send(Turn::Read {
            path: PATH.to_owned(),
            reply,
        })
        .expect("a queued turn");

    board.gate.release();
    first.await.expect("the task").expect("the ping answers");
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        board.with(|state| state.gets),
        0,
        "a departed caller's queued read touches no port"
    );
}

async fn control_skips_a_queued_turn_whose_caller_is_gone() {
    let factory = Arc::new(FakeFactory::default());
    let control = Arc::new(control(&factory));
    let board = factory.board(PORT);
    board.gate.hold();

    let first = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { control.ping(HW_ID, PORT).await })
    };
    wait_until("the ping to start", || {
        board.with(|state| state.events.contains(&"ping"))
    })
    .await;

    let session = control.session(HW_ID, PORT);
    let (reply, answer) = oneshot::channel();
    drop(answer);
    session
        .commands
        .send(Turn::Provision {
            path: PATH.to_owned(),
            data: Arc::from(&b"gone"[..]),
            reply,
        })
        .expect("a queued turn");

    board.gate.release();
    first.await.expect("the task").expect("the ping answers");
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        board.with(|state| state.puts),
        0,
        "a departed caller's queued work touches no port"
    );
    assert_eq!(board.with(|state| state.gets), 0);
}

/// A call queued by a caller that then goes away is skipped untouched: it opens
/// no REPL and executes no script, while the turn ahead of it still answers.
async fn control_skips_a_queued_run_whose_caller_is_gone() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = Arc::new(control_with_repl(&factory, bench, &repls));
    let board = factory.board(PORT);
    board.gate.hold();

    let first = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { control.ping(HW_ID, PORT).await })
    };
    wait_until("the ping to start", || {
        board.with(|state| state.events.contains(&"ping"))
    })
    .await;

    let session = control.session(HW_ID, PORT);
    let (reply, answer) = oneshot::channel();
    drop(answer);
    session
        .commands
        .send(Turn::Call {
            source: CallScript::Local(Arc::from(&b"print('gone')"[..])),
            function: "step".to_owned(),
            args: Vec::new(),
            reply,
        })
        .expect("a queued call");

    board.gate.release();
    first.await.expect("the task").expect("the ping answers");
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        repl.with(|state| state.opens),
        0,
        "a departed caller's queued call opens no REPL"
    );
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "and executes no script"
    );
    assert_eq!(repl.with(|state| state.drops), 0);
}

async fn control_forgets_a_session_after_an_open_failure() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| state.open_error = Some("the port is occupied".to_owned()));

    let failure = control.ping(HW_ID, PORT).await.expect_err("the open fails");
    assert!(
        failure.contains("cannot open the control port /dev/hand-control-test"),
        "{failure}"
    );
    assert!(failure.contains("occupied"), "{failure}");

    assert_eq!(control.ping(HW_ID, PORT).await, Ok(reading()));
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "the next request enumerates and opens again"
    );
}

async fn control_forgets_a_session_after_an_exchange_failure() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| state.ping = Some(Err("the cable was unplugged".to_owned())));

    let failure = control.ping(HW_ID, PORT).await.expect_err("the ping fails");
    assert_eq!(failure, "the cable was unplugged");
    wait_until("the failed session to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    board.with_mut(|state| state.ping = None);
    assert_eq!(control.ping(HW_ID, PORT).await, Ok(reading()));
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "nothing is retried on the failed session"
    );
}

async fn control_replaces_a_session_when_the_board_reports_another_port() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let first = factory.board(PORT);
    let second = factory.board(OTHER_PORT);

    control.ping(HW_ID, PORT).await.expect("a reading");
    control.ping(HW_ID, OTHER_PORT).await.expect("a reading");

    assert_eq!(first.with(|state| state.opens), 1);
    assert_eq!(second.with(|state| state.opens), 1);
    wait_until("the old handle to close", || {
        first.with(|state| state.drops) == 1
    })
    .await;
}

/// A session whose worker has ended is absent, not failed: the next request
/// replaces the dead entry and opens a new session instead of reporting the
/// old queue.
async fn control_replaces_a_session_whose_worker_has_ended() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| state.ping = Some(Err("the cable was unplugged".to_owned())));

    board.gate.hold();
    let session = control.session(HW_ID, PORT);
    let (reply, answer) = oneshot::channel();
    session
        .commands
        .send(Turn::Status(reply))
        .expect("a queued turn");
    wait_until("the turn to start", || {
        board.with(|state| state.events.contains(&"ping"))
    })
    .await;
    drop(answer);
    board.gate.release();
    wait_until("the abandoned turn to end its worker", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    board.with_mut(|state| state.ping = None);
    control.ping(HW_ID, PORT).await.expect("a reading");
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "the dead entry was replaced, not reused"
    );
}

/// A fresh bench that no longer answers a board's port makes the request
/// forget the session, so its handle closes and the next request reopens.
async fn control_forgets_a_session_the_bench_no_longer_answers() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    bench.set_ports(&[(HW_ID, PORT)]);
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let source: Arc<dyn BenchSource> = bench.clone();
    let control = Control::with(backends, source);

    control.ping(HW_ID, PORT).await.expect("a reading");
    let board = factory.board(PORT);
    assert_eq!(board.with(|state| state.opens), 1);

    bench.set_ports(&[]);
    control.bench().expect("a bench without the board");
    wait_until("the absent board's handle to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    bench.set_ports(&[(HW_ID, PORT)]);
    control.ping(HW_ID, PORT).await.expect("a reading");
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "the returning board opens a new session"
    );
}

async fn control_shutdown_drops_every_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let first = factory.board(PORT);
    let second = factory.board(OTHER_PORT);
    control.ping(HW_ID, PORT).await.expect("a reading");
    control
        .ping(OTHER_HW_ID, OTHER_PORT)
        .await
        .expect("a reading");

    control.shutdown();
    wait_until("both handles to close", || {
        first.with(|state| state.drops) == 1 && second.with(|state| state.drops) == 1
    })
    .await;

    control
        .ping(HW_ID, PORT)
        .await
        .expect("a new session opens");
    assert_eq!(first.with(|state| state.opens), 2);
}

async fn control_describe_caches_and_survives_dropped_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);

    let first = control
        .describe(HW_ID, PORT)
        .await
        .expect("the first describe succeeds");
    let second = control
        .describe(HW_ID, PORT)
        .await
        .expect("the second describe is served from cache");
    assert_eq!(first, sample_description());
    assert_eq!(second, first);
    assert_eq!(
        board.with(|state| state.describes),
        1,
        "the second describe on the same hw_id and port sends no second request"
    );

    board.with_mut(|state| state.ping = Some(Err("transient link drop".to_owned())));
    let _ = control.ping(HW_ID, PORT).await;
    wait_until("the dropped session to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    let third = control
        .describe(HW_ID, PORT)
        .await
        .expect("cached description survives the dropped session");
    assert_eq!(third, first);
    assert_eq!(
        board.with(|state| state.describes),
        1,
        "no second board.describe request after the session dropped"
    );
}

async fn control_describe_does_not_cache_a_failed_exchange() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.describe = Some(Err(DescribeError::board(
            hand_control_link::message::ErrorKind::UnsupportedMethod,
            "unsupported-method: method: unsupported",
        )));
    });

    let failure = control
        .describe(HW_ID, PORT)
        .await
        .expect_err("a failed describe fails");
    assert_eq!(
        failure.kind,
        Some(hand_control_link::message::ErrorKind::UnsupportedMethod)
    );
    assert!(
        control.cached_description(HW_ID, PORT).is_none(),
        "a failed exchange is not cached"
    );
    wait_until("the failed describe session to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    board.with_mut(|state| state.describe = None);
    let recovered = control
        .describe(HW_ID, PORT)
        .await
        .expect("the next describe retries and succeeds");
    assert_eq!(recovered, sample_description());
    assert_eq!(
        board.with(|state| state.describes),
        2,
        "the next request retried after the failure"
    );
}

async fn control_describe_discards_cache_on_changed_port() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let first_board = factory.board(PORT);
    let second_board = factory.board(OTHER_PORT);
    let second_desc = DescribeResult {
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
    };
    second_board.with_mut(|state| state.describe = Some(Ok(second_desc.clone())));

    let first = control
        .describe(HW_ID, PORT)
        .await
        .expect("the first port describes");
    assert_eq!(first, sample_description());
    assert_eq!(first_board.with(|state| state.describes), 1);

    let second = control
        .describe(HW_ID, OTHER_PORT)
        .await
        .expect("the new port re-queries");
    assert_eq!(second, second_desc);
    assert_eq!(
        second_board.with(|state| state.describes),
        1,
        "the board on the new port was queried again"
    );
    assert!(
        control.cached_description(HW_ID, PORT).is_none(),
        "the old port's cached entry was discarded"
    );
}

async fn control_describe_discards_cache_when_board_stops_enumerating() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    bench.set_ports(&[(HW_ID, PORT)]);
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let control = Control::with(backends, bench.clone());
    let board = factory.board(PORT);

    let first = control
        .describe(HW_ID, PORT)
        .await
        .expect("the first port describes");
    assert_eq!(first, sample_description());
    assert_eq!(board.with(|state| state.describes), 1);

    control.bench().expect("board still enumerated");
    assert!(
        control.cached_description(HW_ID, PORT).is_some(),
        "cached entry stays while the board enumerates"
    );

    bench.set_ports(&[]);
    control.bench().expect("bench without the board");
    assert!(
        control.cached_description(HW_ID, PORT).is_none(),
        "cached entry is discarded when the board stops enumerating"
    );
    wait_until("the absent board's session to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    bench.set_ports(&[(HW_ID, PORT)]);
    let second = control
        .describe(HW_ID, PORT)
        .await
        .expect("re-enumerated board is queried again");
    assert_eq!(second, first);
    assert_eq!(
        board.with(|state| state.describes),
        2,
        "re-enumerating after disappearing sends a fresh board.describe"
    );
}

#[derive(Default)]
struct ReplState {
    open_error: Option<String>,
    answer: Option<Result<ReplReply, ReplError>>,
    delivery_failed: bool,
    scripts: Vec<Vec<u8>>,
    resets: usize,
    functions: Vec<String>,
    calls: Vec<String>,
    budgets: Vec<Duration>,
    opens: usize,
    drops: usize,
    taken: bool,
}

#[derive(Clone, Default)]
struct ReplBoard {
    state: Arc<Mutex<ReplState>>,
}

impl ReplBoard {
    fn with<R>(&self, read: impl FnOnce(&ReplState) -> R) -> R {
        read(&self.state.lock().expect("the repl board"))
    }

    fn with_mut<R>(&self, write: impl FnOnce(&mut ReplState) -> R) -> R {
        write(&mut self.state.lock().expect("the repl board"))
    }

    fn answer(&self, answer: Result<ReplReply, ReplError>) {
        self.with_mut(|state| state.answer = Some(answer));
    }

    fn answer_delivery_failure(&self, reply: ReplReply) {
        self.with_mut(|state| {
            state.delivery_failed = true;
            state.answer = Some(Ok(reply));
        });
    }
}

struct FakeRepl {
    board: ReplBoard,
}

impl ReplBackend for FakeRepl {
    fn call(
        &mut self,
        _transport: &mut dyn crate::repl::ReplTransport,
        script: Option<&[u8]>,
        function: &str,
        args: &[CallArg],
        budget: Duration,
    ) -> Result<CallReply, ReplError> {
        let (scripted, delivery_failed) = {
            let board = &self.board;
            board.with_mut(|state| {
                if let Some(script) = script {
                    state.scripts.push(script.to_vec());
                    state.resets += 1;
                }
                state.functions.push(function.to_owned());
                state.calls.push(render_call_expression(function, args));
                state.budgets.push(budget);
                (
                    state.answer.take(),
                    std::mem::take(&mut state.delivery_failed),
                )
            })
        };
        let injected = script.is_some();
        scripted
            .unwrap_or_else(|| {
                Ok(ReplReply {
                    stdout: b"hello\n".to_vec(),
                    ..ReplReply::default()
                })
            })
            .map(|reply| CallReply {
                injected,
                delivery_failed: injected && delivery_failed,
                reply,
            })
    }

    fn deliver(
        &mut self,
        _transport: &mut dyn crate::repl::ReplTransport,
        script: &[u8],
        budget: Duration,
    ) -> Result<ReplReply, ReplError> {
        let board = &self.board;
        board
            .with_mut(|state| {
                state.scripts.push(script.to_vec());
                state.resets += 1;
                state.budgets.push(budget);
                state.answer.take()
            })
            .unwrap_or_else(|| Ok(ReplReply::default()))
    }
}

impl Drop for FakeRepl {
    fn drop(&mut self) {
        self.board.with_mut(|state| {
            state.drops += 1;
            state.taken = false;
        });
    }
}

#[derive(Default)]
struct FakeRepls {
    boards: Mutex<HashMap<String, ReplBoard>>,
}

impl FakeRepls {
    fn board(&self, port: &str) -> ReplBoard {
        self.boards
            .lock()
            .expect("the fake repls")
            .entry(port.to_owned())
            .or_default()
            .clone()
    }
}

impl ReplBackendFactory for FakeRepls {
    fn open(&self, port: &str) -> Result<Box<dyn ReplBackend>, String> {
        let board = self.board(port);
        let refused = board.with_mut(|state| {
            state.opens += 1;
            match state.open_error.take() {
                Some(detail) => Some(detail),
                None if state.taken => Some("the port is occupied".to_owned()),
                None => {
                    state.taken = true;
                    None
                }
            }
        });
        match refused {
            Some(detail) => Err(detail),
            None => Ok(Box::new(FakeRepl { board })),
        }
    }
}

fn control_with_repl(
    factory: &Arc<FakeFactory>,
    bench: Arc<FakeBench>,
    repls: &Arc<FakeRepls>,
) -> Control {
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let bench: Arc<dyn BenchSource> = bench;
    let repls: Arc<dyn ReplBackendFactory> = repls.clone();
    Control::with_repl(backends, bench, repls)
}

/// A call whose script the host resolved delivers those bytes, reports the
/// output, and opens the REPL port once.
async fn control_call_executes_the_local_bytes() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);

    let output = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::from(&b"print('hello')\n"[..])),
            "step",
            &[],
        )
        .await
        .expect("a successful call");
    assert_eq!(output.stdout, b"hello\n");
    assert!(!output.truncated);
    assert!(output.injected, "the first call delivers the script");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"print('hello')\n".to_vec()]
    );
    assert_eq!(
        repl.with(|state| state.functions.clone()),
        ["step".to_owned()],
        "the function travels to the REPL"
    );
    assert_eq!(
        repl.with(|state| state.budgets.clone()),
        [super::CALL_BUDGET],
        "the fixed budget is what the session gives the script"
    );
    assert_eq!(
        repl.with(|state| state.resets),
        1,
        "the delivery started with exactly one soft reset"
    );
    assert_eq!(repl.with(|state| state.opens), 1);
    assert_eq!(
        factory.board(PORT).with(|state| state.opens),
        1,
        "the one session the exchange runs on"
    );
}

/// A failed delivery of changed bytes clears the digest recorded for the
/// earlier ones, so returning to those bytes delivers them again instead of
/// trusting a stale record.
async fn control_call_redelivers_earlier_bytes_after_a_changed_delivery_fails() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let first = Arc::<[u8]>::from(&b"a = 1\n"[..]);
    let changed = Arc::<[u8]>::from(&b"b = 2\n"[..]);

    control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&first)),
            "step",
            &[],
        )
        .await
        .expect("the first delivery succeeds");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"a = 1\n".to_vec()],
        "the first call delivered A and recorded its digest"
    );

    repl.answer_delivery_failure(ReplReply {
        stderr: b"Traceback (most recent call last):\nValueError: changed\n".to_vec(),
        ..ReplReply::default()
    });
    let failure = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&changed)),
            "step",
            &[],
        )
        .await
        .expect_err("the changed delivery raises");
    assert_eq!(
        failure,
        CallFailure::Raised {
            injection: true,
            traceback: "Traceback (most recent call last):\nValueError: changed\n".to_owned(),
            truncated: false,
        }
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"a = 1\n".to_vec(), b"b = 2\n".to_vec()],
        "the changed bytes B were delivered and their failure recorded no digest"
    );

    let third = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&first)),
            "step",
            &[],
        )
        .await
        .expect("the third call succeeds");
    assert!(third.injected, "returning to A delivers it again");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [
            b"a = 1\n".to_vec(),
            b"b = 2\n".to_vec(),
            b"a = 1\n".to_vec()
        ],
        "A's old digest was cleared before B's delivery was attempted"
    );
}

/// A delivery that succeeded before the call expired records its digest, so
/// the next call reports no injection and keeps the state the delivery built.
async fn control_call_keeps_the_digest_after_a_call_expires() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let script = Arc::<[u8]>::from(&b"counter = 0\n"[..]);

    repl.answer(Err(ReplError::Expired { delivered: true }));
    let failure = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&script)),
            "step",
            &[],
        )
        .await
        .expect_err("the call outlives its budget");
    assert_eq!(failure, CallFailure::Expired);
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"counter = 0\n".to_vec()],
        "the delivery succeeded before the call expired"
    );

    let second = control
        .call(HW_ID, PORT, CallScript::Local(script), "step", &[])
        .await
        .expect("the next call succeeds");
    assert!(
        !second.injected,
        "the digest recorded for the successful delivery survived the expiry"
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"counter = 0\n".to_vec()],
        "the next call did not deliver the script again"
    );
}

/// The positional arguments a call carries are rendered once, in the daemon,
/// into the Python expression the REPL receives: the session forwards them
/// whole and in positional order, never as raw caller text.
async fn control_call_renders_the_positional_arguments() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let script = Arc::<[u8]>::from(&b"def configure(a, b, c, d, e):\n    pass\n"[..]);
    let args = [
        CallArg::Int(1),
        CallArg::Bool(true),
        CallArg::Float(-0.5),
        CallArg::Null,
        CallArg::Str("dfu".to_owned()),
    ];

    let output = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&script)),
            "configure",
            &args,
        )
        .await
        .expect("a successful call");
    assert_eq!(output.stdout, b"hello\n");
    assert_eq!(
        repl.with(|state| state.calls.clone()),
        ["configure(1, True, -0.5, None, 'dfu')".to_owned()],
        "the arguments travel as one rendered Python expression"
    );
    assert_eq!(
        repl.with(|state| state.functions.clone()),
        ["configure".to_owned()],
        "the answer's function stays the bare identifier"
    );

    let escaped = [CallArg::Str("\u{1}\u{3}\u{4}'\\".to_owned())];
    control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&script)),
            "echo",
            &escaped,
        )
        .await
        .expect("a successful call");
    assert_eq!(
        repl.with(|state| state.calls.clone()),
        [
            "configure(1, True, -0.5, None, 'dfu')".to_owned(),
            "echo('\\x01\\x03\\x04\\'\\\\')".to_owned(),
        ],
        "control bytes escape as ASCII, so no raw-REPL framing byte can travel"
    );
}

/// A board `TypeError` answers one `config-invalid`-shaped raised call naming
/// the function, with the delivered script's digest intact: the next call
/// reports no injection and runs against the state the delivery built.
async fn control_call_reports_a_type_error_and_keeps_the_digest() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let script = Arc::<[u8]>::from(&b"def step(a):\n    print(a)\n"[..]);

    let delivered = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&script)),
            "step",
            &[],
        )
        .await
        .expect("the delivery succeeds");
    assert!(delivered.injected, "the first call delivered the script");

    repl.answer(Ok(ReplReply {
        stdout: b"".to_vec(),
        truncated: false,
        stderr: b"Traceback (most recent call last):\nTypeError: step() takes 1 positional \
                  argument but 2 were given\n"
            .to_vec(),
        stderr_truncated: false,
    }));
    let failure = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&script)),
            "step",
            &[CallArg::Int(1), CallArg::Int(2)],
        )
        .await
        .expect_err("the arity mismatch raises on the board");
    assert_eq!(
        failure,
        CallFailure::Raised {
            injection: false,
            traceback: "Traceback (most recent call last):\nTypeError: step() takes 1 \
                        positional argument but 2 were given\n"
                .to_owned(),
            truncated: false,
        }
    );

    let next = control
        .call(HW_ID, PORT, CallScript::Local(script), "step", &[])
        .await
        .expect("the next call succeeds");
    assert!(
        !next.injected,
        "the digest the delivery recorded survived the raised call"
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"def step(a):\n    print(a)\n".to_vec()],
        "the script was delivered once, before the call that raised"
    );
    assert_eq!(
        repl.with(|state| state.calls.clone()),
        [
            "step()".to_owned(),
            "step(1, 2)".to_owned(),
            "step()".to_owned(),
        ],
        "each call sent its own expression against the kept state"
    );
}

/// A cached board copy is served from the session's package cache and only
/// the script section is executed, with no control exchange of the call's own.
async fn control_call_executes_the_board_copy() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    let control = control_with_repl(&factory, bench, &repls);
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");

    let output = control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
        .expect("a successful call");
    assert_eq!(output.stdout, b"hello\n");
    assert!(output.injected);
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"print(1)\n".to_vec()],
        "exactly the script section is sent"
    );
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["get", "stream-open"],
        "the cache fill is the one read; the call reads nothing"
    );
}

/// A traceback is the raised-script failure, and the session keeps both
/// handles.
///
/// The board copy is what makes the control handle observable: reading the
/// package opens the control port inside the call, so a handle that was dropped
/// and reopened would show as a second open by the follow-up reading. With a
/// local script no control port is opened at all, and the same assertion could
/// not tell the two apart.
async fn control_call_reports_a_raised_script_and_keeps_the_handles() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    repl.answer_delivery_failure(ReplReply {
        stdout: b"before\n".to_vec(),
        truncated: true,
        stderr: b"ValueError: bad\n".to_vec(),
        stderr_truncated: false,
    });
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"raise ValueError\n")));
    });
    let control = control_with_repl(&factory, bench, &repls);
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");

    let failure = control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
        .expect_err("a raised script fails the call");
    assert_eq!(
        failure,
        CallFailure::Raised {
            injection: true,
            traceback: "ValueError: bad\n".to_owned(),
            truncated: false,
        }
    );
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the package read opened the control handle once"
    );
    assert_eq!(
        board.with(|state| state.drops),
        0,
        "a raised script keeps the control handle"
    );
    assert_eq!(
        repl.with(|state| state.drops),
        0,
        "a raised script keeps the REPL handle"
    );

    control.ping(HW_ID, PORT).await.expect("a reading");
    assert_eq!(board.with(|state| state.opens), 1, "no second control open");
    assert_eq!(board.with(|state| state.drops), 0);
    assert_eq!(repl.with(|state| state.opens), 1, "no second REPL open");
}

/// An expired budget is its own failure, whatever the drained reply held, and
/// the REPL handle stays held.
///
/// The framing drops a cut capture when its budget expires, so the seam answers
/// `Expired` for a call that also printed past the cap: no truncated success can
/// be reported for it.
/// The board copy is used here for the same reason as the raised case: the
/// package read opens the control port, so the kept handle is observable.
async fn control_call_reports_an_expired_budget_even_when_output_was_cut() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    repl.answer(Err(ReplError::Expired { delivered: false }));
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print('cut')\n")));
    });
    let control = control_with_repl(&factory, bench, &repls);
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");

    assert_eq!(
        control
            .call(HW_ID, PORT, CallScript::Board, "step", &[])
            .await,
        Err(CallFailure::Expired)
    );
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the package read opened the control handle once"
    );
    assert_eq!(
        board.with(|state| state.drops),
        0,
        "an expiry keeps the control handle"
    );
    assert_eq!(
        repl.with(|state| state.drops),
        0,
        "an expiry is the budget's outcome, not a lost handle"
    );
    repl.answer(Ok(ReplReply {
        stdout: b"cut".to_vec(),
        truncated: true,
        ..ReplReply::default()
    }));
    control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
        .expect("the held handle serves the next call");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"print('cut')\n".to_vec(), b"print('cut')\n".to_vec()],
        "both calls sent the package's script"
    );
    assert_eq!(repl.with(|state| state.opens), 1);
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the control handle was never reopened"
    );
    assert_eq!(board.with(|state| state.drops), 0);
}

/// A prompt failure drops only the REPL handle, so the next call opens the port
/// again while the session keeps its control handle.
///
/// The fill is what makes the control handle observable: it opened the control
/// port once, and the calls that read the cache never reopen it, so a dropped
/// control handle would show as a second open.
async fn control_call_reopens_a_dropped_repl_handle() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    repl.answer(Err(ReplError::Offline(
        "no raw REPL prompt arrived within 1000 ms".to_owned(),
    )));
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    let control = control_with_repl(&factory, bench, &repls);
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");

    let failure = control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
        .expect_err("a prompt failure fails the call");
    assert_eq!(
        failure,
        CallFailure::Offline("no raw REPL prompt arrived within 1000 ms".to_owned())
    );
    wait_until("the dropped REPL handle to close", || {
        repl.with(|state| state.drops) == 1
    })
    .await;
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the package read opened the control handle once"
    );
    assert_eq!(
        board.with(|state| state.drops),
        0,
        "a prompt failure keeps the control handle"
    );

    control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
        .expect("a fresh handle answers the next call");
    assert_eq!(
        repl.with(|state| state.opens),
        2,
        "the dropped REPL handle was reopened"
    );
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the control handle was never reopened"
    );
    assert_eq!(
        board.with(|state| state.drops),
        0,
        "the session's control handle was never dropped"
    );
}

/// An unopenable REPL port is the call's own failure, and no script is sent.
async fn control_call_reports_an_unopenable_repl_port() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    repl.with_mut(|state| state.open_error = Some("the port is occupied".to_owned()));
    let control = control_with_repl(&factory, bench, &repls);

    let failure = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::from(&b"print(1)"[..])),
            "step",
            &[],
        )
        .await
        .expect_err("an occupied port fails the call");
    match failure {
        CallFailure::Offline(detail) => assert!(detail.contains("occupied"), "{detail}"),
        other => panic!("an unopenable port is offline, not {other:?}"),
    }
    assert!(repl.with(|state| state.scripts.is_empty()));
}

/// The board copy is absent, or breaks a format rule, before any script is
/// called, and neither answer performs an `fs.get` of its own: the cache is
/// what the call reads, and a broken package is answered from it without a
/// re-read.
async fn control_call_reports_an_absent_or_invalid_package() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);

    match control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
    {
        Err(CallFailure::PackageAbsent(detail)) => {
            assert!(detail.contains("nothing is published"), "{detail}");
        }
        other => panic!("no cached package is its own failure, not {other:?}"),
    }
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the read that found nothing published still needed the session"
    );

    board.with_mut(|state| state.get = Some(Ok(b"not a package".to_vec())));
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads the bytes");
    match control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
    {
        Err(CallFailure::PackageInvalid(detail)) => {
            assert!(detail.contains("shorter than the fixed header"), "{detail}")
        }
        other => panic!("a malformed package is its own failure, not {other:?}"),
    }
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "nothing is called when there is nothing to call"
    );
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "the broken package is answered from the cache, not re-read"
    );
}

/// A cache refusal leaves the session alive, so a request that follows it is
/// served by the same worker instead of racing its exit: repeated absent and
/// invalid refusals answer from the cache alone, and an explicit package read
/// between and after them succeeds. No refusal performs its own `fs.get`, and
/// the invalid entry is not re-read.
async fn control_cache_refusals_keep_the_session_usable() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);

    for _ in 0..2 {
        match control
            .call(HW_ID, PORT, CallScript::Board, "step", &[])
            .await
        {
            Err(CallFailure::PackageAbsent(detail)) => {
                assert!(detail.contains("nothing is published"), "{detail}");
            }
            other => panic!("no cached package is its own failure, not {other:?}"),
        }
    }
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the refusals answer from the cache on the one session"
    );
    assert_eq!(
        board.with(|state| state.gets),
        0,
        "the refusals read nothing of their own"
    );

    board.with_mut(|state| state.get = Some(Ok(b"not a package".to_vec())));
    let bytes = control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the session outlives a cache refusal");
    assert_eq!(bytes, b"not a package");
    assert_eq!(board.with(|state| state.gets), 1, "one fs.get: the read");

    for _ in 0..2 {
        match control
            .call(HW_ID, PORT, CallScript::Board, "step", &[])
            .await
        {
            Err(CallFailure::PackageInvalid(detail)) => {
                assert!(detail.contains("shorter than the fixed header"), "{detail}")
            }
            other => panic!("a malformed package is its own failure, not {other:?}"),
        }
    }
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "the broken package is answered from the cache, not re-read"
    );

    let again = control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the session still serves");
    assert_eq!(again, b"not a package");
    assert_eq!(board.with(|state| state.gets), 2);
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "nothing is called when there is nothing to call"
    );
}

/// Two calls of one board reuse the session's REPL handle, and a call queued
/// behind a provision waits for that provision's turn.
async fn control_call_queues_behind_the_board_and_reuses_the_repl() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    let control = Arc::new(control_with_repl(&factory, bench, &repls));

    board.gate.hold();
    let publishing = {
        let control = Arc::clone(&control);
        tokio::spawn(async move {
            control
                .provision(HW_ID, PORT, PACKAGE_PATH, Arc::from(&b"one"[..]))
                .await
        })
    };
    wait_until("the write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;
    let calling = {
        let control = Arc::clone(&control);
        tokio::spawn(async move {
            control
                .call(
                    HW_ID,
                    PORT,
                    CallScript::Local(Arc::from(&b"print(1)"[..])),
                    "step",
                    &[],
                )
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "the call may not start inside the provision turn"
    );

    board.gate.release();
    assert_eq!(publishing.await.expect("the task"), Ok(3));
    calling.await.expect("the task").expect("the call answers");
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["put", "get", "stream-open"],
        "the provision turn finished before the call started"
    );

    control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::from(&b"print(2)"[..])),
            "step",
            &[],
        )
        .await
        .expect("a second call");
    assert_eq!(
        repl.with(|state| state.opens),
        1,
        "the second call uses the handle already held"
    );
    assert_eq!(repl.with(|state| state.scripts.len()), 2);
}

/// A dropped session frees the REPL port, so a second opener can take it.
async fn control_shutdown_frees_the_held_repl_port() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench.clone(), &repls);

    control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::from(&b"print(1)"[..])),
            "step",
            &[],
        )
        .await
        .expect("a successful call");
    assert_eq!(repl.with(|state| state.opens), 1);

    control.shutdown();
    wait_until("the held REPL handle to close", || {
        repl.with(|state| state.drops) == 1
    })
    .await;

    let second = control_with_repl(&factory, bench, &repls);
    second
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::from(&b"print(2)"[..])),
            "step",
            &[],
        )
        .await
        .expect("a second opener takes the port");
    assert_eq!(repl.with(|state| state.opens), 2);
}

/// A warm-up delivers the script, so the call that follows reports no injection,
/// calls the function on the handle the warm-up opened, and sends no second
/// delivery.
async fn control_warm_makes_the_next_call_report_no_injection() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let script = Arc::<[u8]>::from(&b"counter = 0\n"[..]);

    control.warm(HW_ID, PORT, CallScript::Local(Arc::clone(&script)));
    let output = control
        .call(HW_ID, PORT, CallScript::Local(script), "step", &[])
        .await
        .expect("the call follows the warm-up");

    assert!(!output.injected, "the warm-up was this session's delivery");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"counter = 0\n".to_vec()],
        "exactly one delivery covered both turns"
    );
    assert_eq!(
        repl.with(|state| state.functions.clone()),
        ["step".to_owned()],
        "the warm-up sent no function name"
    );
    assert_eq!(
        repl.with(|state| state.opens),
        1,
        "the call reuses the handle the warm-up opened"
    );
    assert_eq!(
        repl.with(|state| state.resets),
        1,
        "the warm-up's delivery reset the VM and the call behind it none"
    );
}

/// A warm-up whose script raises records no digest, so the next call delivers
/// again and reports the raise as its own.
async fn control_warm_that_raises_records_no_digest() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let script = Arc::<[u8]>::from(&b"raise ValueError('bad')\n"[..]);

    repl.answer(Ok(ReplReply {
        stderr: b"Traceback (most recent call last):\nValueError: bad\n".to_vec(),
        ..ReplReply::default()
    }));
    control.warm(HW_ID, PORT, CallScript::Local(Arc::clone(&script)));
    wait_until("the warm-up to deliver", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    assert_eq!(
        repl.with(|state| state.drops),
        0,
        "a raised warm-up keeps its handle"
    );

    repl.answer_delivery_failure(ReplReply {
        stderr: b"Traceback (most recent call last):\nValueError: bad\n".to_vec(),
        ..ReplReply::default()
    });
    let failure = control
        .call(HW_ID, PORT, CallScript::Local(script), "step", &[])
        .await
        .expect_err("the next call delivers again and reports the raise");
    assert_eq!(
        failure,
        CallFailure::Raised {
            injection: true,
            traceback: "Traceback (most recent call last):\nValueError: bad\n".to_owned(),
            truncated: false,
        }
    );
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        2,
        "the raise recorded no digest"
    );
}

/// A warm-up that expires leaves the session alive and records nothing, so the
/// next call delivers again on the same handles.
async fn control_warm_that_expires_keeps_the_session() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    let control = control_with_repl(&factory, bench, &repls);
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");

    repl.answer(Err(ReplError::Expired { delivered: false }));
    control.warm(HW_ID, PORT, CallScript::Board);
    let output = control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
        .expect("the held handles serve the next call");

    assert!(output.injected, "the expiry recorded no digest");
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        2,
        "both turns delivered the package's script"
    );
    assert_eq!(
        repl.with(|state| state.drops),
        0,
        "an expiry keeps its handle"
    );
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the warm-up's package read opened the control handle once"
    );
    assert_eq!(
        board.with(|state| state.drops),
        0,
        "an expiry keeps the control handle"
    );
}

/// A warm-up delivers the cache's script section: the fill read the package
/// over the session's control handle once, and the warm-up itself reads the
/// cache, with no function call after it.
async fn control_warm_delivers_the_cached_script_section() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    let control = control_with_repl(&factory, bench, &repls);
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");

    control.warm(HW_ID, PORT, CallScript::Board);
    wait_until("the warm-up to deliver", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;

    assert_eq!(
        board.with(|state| state.events.clone()),
        ["get", "stream-open"],
        "the cache fill is the one read; the warm-up read nothing"
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"print(1)\n".to_vec()],
        "exactly the script section is sent"
    );
    assert!(
        repl.with(|state| state.functions.is_empty()),
        "a warm-up calls no function"
    );
}

/// A warm-up of a board whose cache holds no valid package delivers nothing:
/// no entry is nothing to warm, and a broken one is left to the request that
/// needs the document to report.
async fn control_warm_of_an_unfilled_or_broken_package_delivers_nothing() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);

    control.warm(HW_ID, PORT, CallScript::Board);
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "no cached package means nothing to warm"
    );
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the warm-up's read that found nothing still needed the session"
    );

    board.with_mut(|state| state.get = Some(Ok(b"not a package".to_vec())));
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads the bytes");
    control.warm(HW_ID, PORT, CallScript::Board);
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "a broken package means nothing to warm"
    );
}

/// The per-session cap keeps a second warm-up of the identification trigger from
/// being enqueued, even when it carries different bytes.
async fn control_warm_runs_once_per_session() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);

    control.warm(HW_ID, PORT, CallScript::Local(Arc::from(&b"a = 1\n"[..])));
    wait_until("the first warm-up to deliver", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    control.warm(HW_ID, PORT, CallScript::Local(Arc::from(&b"b = 2\n"[..])));
    tokio::time::sleep(Duration::from_millis(30)).await;

    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"a = 1\n".to_vec()],
        "the cap keeps the second warm-up from being enqueued"
    );
}

/// A publish warm does not consume the identification cap: a sweep that resolves
/// different local bytes still warms them, and the call that follows finds the
/// local copy loaded.
async fn control_publish_warm_leaves_the_identification_trigger_its_cap() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let published = Arc::<[u8]>::from(&b"a = 1\n"[..]);
    let local = Arc::<[u8]>::from(&b"b = 2\n"[..]);

    control.warm_published(HW_ID, PORT, CallScript::Local(Arc::clone(&published)));
    control.warm(HW_ID, PORT, CallScript::Local(Arc::clone(&local)));
    let output = control
        .call(HW_ID, PORT, CallScript::Local(local), "step", &[])
        .await
        .expect("the call follows both warm-ups");

    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"a = 1\n".to_vec(), b"b = 2\n".to_vec()],
        "the publish warm delivered its bytes and the identification warm delivered the local ones"
    );
    assert!(
        repl.with(|state| state.functions.clone()) == ["step".to_owned()],
        "neither warm-up called anything"
    );
    assert!(
        !output.injected,
        "the local bytes were delivered, so the call claims nothing"
    );
}

/// A publish warm and an identification warm of identical bytes are one
/// delivery: the second finds the digest the first recorded and sends nothing.
async fn control_publish_and_identification_warm_of_the_same_bytes_deliver_once() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let script = Arc::<[u8]>::from(&b"a = 1\n"[..]);

    control.warm_published(HW_ID, PORT, CallScript::Local(Arc::clone(&script)));
    control.warm(HW_ID, PORT, CallScript::Local(Arc::clone(&script)));
    let output = control
        .call(HW_ID, PORT, CallScript::Local(script), "step", &[])
        .await
        .expect("the call follows both warm-ups");

    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"a = 1\n".to_vec()],
        "identical bytes are one delivery, whichever trigger resolved them"
    );
    assert!(
        !output.injected,
        "the published bytes are the local ones, so the call claims nothing"
    );
}

/// The cheap pre-check reports the identification cap without spending it, and it
/// agrees with the reasons the trigger stays silent.
async fn control_warm_needed_reports_the_cap_without_spending_it() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);

    assert!(
        control.warm_needed(HW_ID, PORT),
        "no session holds the cap yet"
    );

    control.warm_published(HW_ID, PORT, CallScript::Local(Arc::from(&b"a = 1\n"[..])));
    assert!(
        control.warm_needed(HW_ID, PORT),
        "a publish warm does not spend the identification cap"
    );

    control.warm(HW_ID, PORT, CallScript::Local(Arc::from(&b"b = 2\n"[..])));
    assert!(
        !control.warm_needed(HW_ID, PORT),
        "the identification warm-up spent the cap"
    );

    control.shutdown();
    wait_until("the session's handles to close", || {
        repl.with(|state| state.drops) == 1
    })
    .await;
    assert!(
        control.warm_needed(HW_ID, PORT),
        "a forgotten session starts unspent again"
    );

    control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::from(&b"b = 2\n"[..])),
            "step",
            &[],
        )
        .await
        .expect("a call on a fresh session");
    assert!(
        !control.warm_needed(HW_ID, PORT),
        "a call's session counts as warmed"
    );
}

/// The pre-check follows the enumerated port: a session held for another port is
/// a replug, so its spent cap keeps neither the sweep nor the next request quiet -
/// and reading the answer creates no session and spends nothing.
async fn control_warm_needed_follows_the_enumerated_port() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);

    control.warm(HW_ID, PORT, CallScript::Local(Arc::from(&b"a = 1\n"[..])));
    wait_until("the warm-up to deliver", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;

    assert!(
        !control.warm_needed(HW_ID, PORT),
        "the cap is spent on the session that holds this port"
    );
    assert!(
        control.warm_needed(HW_ID, OTHER_PORT),
        "a session for another port is a replug, so nothing is warm there yet"
    );
    assert!(
        !control.warm_needed(HW_ID, PORT),
        "the query leaves the spent cap alone"
    );
    assert_eq!(
        factory.board(OTHER_PORT).with(|state| state.opens),
        0,
        "the query created no session for the enumerated port"
    );
}

/// A call that delivered first is that session's delivery attempt: a warm-up
/// request afterwards enqueues nothing, so the digest the call recorded stands
/// and the next call reports no injection.
async fn control_warm_after_a_call_enqueues_nothing() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let control = control_with_repl(&factory, bench, &repls);
    let script = Arc::<[u8]>::from(&b"a = 1\n"[..]);

    let first = control
        .call(
            HW_ID,
            PORT,
            CallScript::Local(Arc::clone(&script)),
            "step",
            &[],
        )
        .await
        .expect("a successful call");
    assert!(first.injected, "the first call delivers the script");

    control.warm(HW_ID, PORT, CallScript::Local(Arc::from(&b"b = 2\n"[..])));
    let second = control
        .call(HW_ID, PORT, CallScript::Local(script), "step", &[])
        .await
        .expect("a successful second call");
    assert!(!second.injected, "the call's own digest stands");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"a = 1\n".to_vec()],
        "the warm-up request made no second delivery"
    );
}

/// A warm-up whose exchange ends without both delimiters drops only the REPL
/// handle, so the session keeps its control handle and the next call opens a
/// fresh REPL and delivers again.
async fn control_warm_that_loses_its_delimiters_drops_only_the_repl() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    let control = control_with_repl(&factory, bench, &repls);
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");

    repl.answer(Err(ReplError::Offline(
        "no raw REPL prompt arrived within 1000 ms".to_owned(),
    )));
    control.warm(HW_ID, PORT, CallScript::Board);
    wait_until("the dropped REPL handle to close", || {
        repl.with(|state| state.drops) == 1
    })
    .await;
    assert_eq!(
        board.with(|state| state.drops),
        0,
        "the warm-up's control handle stays held"
    );

    let output = control
        .call(HW_ID, PORT, CallScript::Board, "step", &[])
        .await
        .expect("the fresh handle answers the next call");
    assert!(
        output.injected,
        "the fresh handle delivers the script again"
    );
    assert_eq!(repl.with(|state| state.opens), 2, "the REPL was reopened");
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        2,
        "both turns delivered the package's script"
    );
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the control handle was never reopened"
    );
}

fn select_bench(boards: &[(&str, &str, Option<&str>)]) -> Bench {
    Bench {
        boards: boards
            .iter()
            .map(|(hw_id, port, model)| super::Board {
                hw_id: (*hw_id).to_owned(),
                control_port: (*port).to_owned(),
                model: model.map(str::to_owned),
            })
            .collect(),
    }
}

fn selected(hw_id: &str, dut: &str, port: &str) -> Selected {
    Selected {
        hw_id: hw_id.to_owned(),
        dut: dut.to_owned(),
        port: port.to_owned(),
    }
}

/// An enumerated `hw_id` selects its board, and the answer names the board by
/// its cached package's `model` when the cache holds a valid one.
fn control_select_resolves_an_enumerated_hw_id() {
    let unpublished = select_bench(&[(HW_ID, PORT, None)]);
    assert_eq!(
        unpublished.select(Some(HW_ID)),
        Ok(selected(HW_ID, HW_ID, PORT)),
        "a board with no valid package is named by its hw_id"
    );

    let published = select_bench(&[(HW_ID, PORT, Some("front-lock"))]);
    assert_eq!(
        published.select(Some(HW_ID)),
        Ok(selected(HW_ID, "front-lock", PORT)),
        "the cached model is the name a message uses"
    );
}

/// Without a selector the only enumerated board answers, whatever it has
/// published.
fn control_select_takes_the_only_enumerated_board() {
    let unpublished = select_bench(&[(HW_ID, PORT, None)]);
    assert_eq!(unpublished.select(None), Ok(selected(HW_ID, HW_ID, PORT)));

    let published = select_bench(&[(HW_ID, PORT, Some("front-lock"))]);
    assert_eq!(
        published.select(None),
        Ok(selected(HW_ID, "front-lock", PORT))
    );
}

/// A bench with no control port is `channel-not-found` naming the step that
/// selects a board.
fn control_select_refuses_an_empty_bench() {
    let bench = select_bench(&[]);
    let error = bench.select(None).expect_err("no board enumerates");
    assert_eq!(error.kind, ErrorKind::ChannelNotFound);
    assert_eq!(error.message, "no board enumerates a control port");
    let hint = error.hint.expect("a hint");
    assert!(hint.contains("--device"), "{hint}");
    assert!(hint.contains("hand device list"), "{hint}");
}

/// Several boards and no selector is an attribution ambiguity naming every
/// candidate, so the operator can pick one instead of guessing. The `hw_id`
/// is the only spelling that picks, so it appears for every board; a cached
/// `model` rides along as a label.
fn control_select_refuses_several_boards_naming_each_dut() {
    let bench = select_bench(&[
        (HW_ID, PORT, Some("front-lock")),
        (OTHER_HW_ID, OTHER_PORT, None),
    ]);
    let error = bench.select(None).expect_err("two boards are ambiguous");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(error.message.contains(HW_ID), "{error:?}");
    assert!(error.message.contains("front-lock"), "{error:?}");
    assert!(error.message.contains(OTHER_HW_ID), "{error:?}");
    let hint = error.hint.expect("a hint");
    assert!(hint.contains("--device"), "{hint}");
}

/// Even when every ambiguous board's cache holds the same `model`, the
/// error names each enumerated `hw_id` — a model alone cannot pick a board —
/// and hints the step that selects one. Selection stays a pure read: the
/// bench is not mutated and no port is opened.
fn control_select_names_each_hw_id_when_models_collide() {
    let bench = select_bench(&[
        (HW_ID, PORT, Some("lock")),
        (OTHER_HW_ID, OTHER_PORT, Some("lock")),
    ]);
    let error = bench.select(None).expect_err("two boards are ambiguous");
    assert_eq!(error.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(error.message.contains(HW_ID), "{error:?}");
    assert!(error.message.contains(OTHER_HW_ID), "{error:?}");
    assert!(error.message.contains("lock"), "{error:?}");
    let hint = error.hint.expect("a hint");
    assert!(hint.contains("--device"), "{hint}");
}

/// A `model` is not a selector, and neither is any other spelling that is not
/// an enumerated board's `hw_id`: each names the spelling and hints the
/// 16-digit form, and no port is opened for the lookup.
fn control_select_refuses_a_selector_that_matches_nothing() {
    let bench = select_bench(&[(HW_ID, PORT, Some("front-lock"))]);
    for (case, selector) in [
        ("a model", "front-lock"),
        ("a board that does not enumerate", OTHER_HW_ID),
        ("anything else", "missing"),
    ] {
        let error = bench.select(Some(selector)).expect_err("nothing matches");
        assert_eq!(error.kind, ErrorKind::ChannelNotFound, "{case}: {error:?}");
        assert!(error.message.contains(selector), "{case}: {error:?}");
        let hint = error.hint.expect("a hint");
        assert!(
            hint.contains("--device") && hint.contains("hw_id"),
            "{case}: {hint}"
        );
    }
}

fn lock_package(script: &[u8]) -> Vec<u8> {
    package(&[
        (MANIFEST_TYPE, br#"{"model":"lock","script":"actions.py"}"#),
        (SCRIPT_TYPE, script),
        (CHANNELS_TYPE, b"\x80"),
    ])
}

/// The session's first read of the package path is the fill: the entry is
/// judged once, `package_needs_fill` stops asking, and a later successful
/// read refreshes the bytes in place.
async fn control_read_of_the_package_path_fills_and_refreshes_the_cache() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);

    assert!(
        control.package_needs_fill(HW_ID, PORT),
        "no session has read the package yet"
    );
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the package reads");
    assert!(
        !control.package_needs_fill(HW_ID, PORT),
        "the fill happened, so the sweep stops asking"
    );
    let entry = control.package(HW_ID).expect("the fill stored an entry");
    assert_eq!(entry.model(), Some("lock"));
    assert_eq!(
        entry,
        super::CachedPackage::Valid {
            bytes: Arc::from(lock_package(b"print(1)\n").as_slice()),
            manifest: super::plugin::validate_manifest(
                Path::new(super::PACKAGE_PATH),
                "{\"model\":\"lock\",\"script\":\"actions.py\"}",
            )
            .expect("the fixture manifest"),
        }
    );

    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(2)\n")));
    });
    assert_eq!(
        control
            .read(HW_ID, PORT, PACKAGE_PATH)
            .await
            .expect("the refresh reads"),
        lock_package(b"print(2)\n")
    );
    assert_eq!(
        board.with(|state| state.gets),
        2,
        "each read is one exchange"
    );
    let entry = control.package(HW_ID).expect("the refresh replaced it");
    assert_eq!(entry.model(), Some("lock"));
    assert_eq!(
        entry,
        super::CachedPackage::Valid {
            bytes: Arc::from(lock_package(b"print(2)\n").as_slice()),
            manifest: super::plugin::validate_manifest(
                Path::new(super::PACKAGE_PATH),
                "{\"model\":\"lock\",\"script\":\"actions.py\"}",
            )
            .expect("the fixture manifest"),
        }
    );
}

/// A read that answers `path-unknown` leaves the cached entry and the open
/// session alone, dropping neither on that board's error.
async fn control_a_failed_read_leaves_the_cached_entry_alone() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");
    let before = control.package(HW_ID).expect("the fill stored an entry");

    board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            PATH_UNKNOWN,
            "path-unknown: no such file",
        )));
    });
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect_err("the read fails");
    assert_eq!(
        control.package(HW_ID),
        Some(before),
        "the failure stores nothing and drops nothing"
    );
    assert_eq!(board.with(|state| state.drops), 0);
    assert_eq!(board.with(|state| state.opens), 1);
}

/// Once a session's package read answers `path-unknown`, cache fills stop
/// asking, while an explicit read still reads the surviving session's board.
async fn control_a_path_unknown_answer_judges_the_session_once() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            PATH_UNKNOWN,
            "path-unknown: no such file",
        )));
    });
    assert!(control.package_needs_fill(HW_ID, PORT));

    let failure = control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect_err("the board has no package");
    assert!(failure.is_path_unknown());
    assert!(control.package(HW_ID).is_none());
    for _ in 0..3 {
        assert!(!control.package_needs_fill(HW_ID, PORT));
        assert_eq!(board.with(|state| state.gets), 1);
    }

    let explicit = control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect_err("an explicit read still asks the board");
    assert!(explicit.is_path_unknown());
    assert_eq!(board.with(|state| state.gets), 2);
    assert_eq!(board.with(|state| state.opens), 1);
    assert_eq!(board.with(|state| state.drops), 0);
    assert!(!control.package_needs_fill(HW_ID, PORT));
}

/// A board-answered package read error other than `path-unknown` leaves the
/// session unjudged, so a sweep still asks for a fill on that session.
async fn control_another_board_error_does_not_judge_the_package() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            "malformed-frame",
            "malformed-frame: bad frame",
        )));
    });

    let failure = control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect_err("the board error fails the read");
    assert_eq!(failure.kind, Some("malformed-frame"));
    assert!(control.package_needs_fill(HW_ID, PORT));
    assert_eq!(board.with(|state| state.drops), 0);
    assert_eq!(board.with(|state| state.opens), 1);
}

/// A package read that fails without a board answer drops the session, and
/// its replacement starts unjudged until its own package read.
async fn control_a_transport_failure_leaves_the_next_session_to_judge() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::transport("no response within 1000 ms")));
    });

    let failure = control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect_err("the transport failure fails the read");
    assert_eq!(failure.kind, None);
    assert!(control.package_needs_fill(HW_ID, PORT));
    wait_until("the transport-failed session to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            PATH_UNKNOWN,
            "path-unknown: no such file",
        )));
    });
    let second = control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect_err("the new session reads and gets path-unknown");
    assert!(second.is_path_unknown());
    assert!(!control.package_needs_fill(HW_ID, PORT));
    assert_eq!(board.with(|state| state.opens), 2);
    assert_eq!(board.with(|state| state.gets), 2);
}

/// A provision that publishes the package on a session that has not read it
/// judges the session through the publish's own read-back, with no extra read.
async fn control_provision_judges_an_unread_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    assert!(control.package_needs_fill(HW_ID, PORT));

    let published = lock_package(b"print('setup')\n");
    control
        .provision(HW_ID, PORT, PACKAGE_PATH, Arc::from(published.as_slice()))
        .await
        .expect("the publish compares its bytes");

    assert!(!control.package_needs_fill(HW_ID, PORT));
    assert_eq!(board.with(|state| state.gets), 1);
    assert_eq!(board.with(|state| state.opens), 1);
    assert_eq!(board.with(|state| state.drops), 0);
    assert!(control.package(HW_ID).is_some());
}

/// A late `path-unknown` answer from a replaced session judges only the old
/// session's flag, leaving the replacement session unjudged.
async fn control_a_late_read_cannot_judge_a_replacement_session() {
    let factory = Arc::new(FakeFactory::default());
    let control = Arc::new(control(&factory));
    let old_board = factory.board(PORT);
    let new_board = factory.board(OTHER_PORT);
    old_board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            PATH_UNKNOWN,
            "path-unknown: no such file",
        )));
    });
    old_board.gate.hold();
    let late = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { control.read(HW_ID, PORT, PACKAGE_PATH).await })
    };
    wait_until("the old session's read to start", || {
        old_board.with(|state| state.events.contains(&"get"))
    })
    .await;

    control
        .ping(HW_ID, OTHER_PORT)
        .await
        .expect("the replacement session opens");
    assert!(control.package_needs_fill(HW_ID, OTHER_PORT));

    old_board.gate.release();
    let failure = late
        .await
        .expect("the task")
        .expect_err("the late read still reports path-unknown");
    assert!(failure.is_path_unknown());
    assert!(control.package_needs_fill(HW_ID, OTHER_PORT));
    assert!(control.package_needs_fill(HW_ID, PORT));
    assert_eq!(new_board.with(|state| state.gets), 0);
}

/// A provision whose read-back agreed replaces the cached entry with the
/// compared bytes, with no second read.
async fn control_provision_replaces_the_entry_without_a_read() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");
    assert_eq!(board.with(|state| state.gets), 1);
    board.with_mut(|state| state.get = None);

    let published = lock_package(b"print('published')\n");
    control
        .provision(HW_ID, PORT, PACKAGE_PATH, Arc::from(published.as_slice()))
        .await
        .expect("the publish compares");
    assert_eq!(
        board.with(|state| state.gets),
        2,
        "only the read-back; no cache read follows"
    );
    let entry = control.package(HW_ID).expect("the publish replaced it");
    assert_eq!(entry.model(), Some("lock"));
    match entry {
        super::CachedPackage::Valid { bytes, .. } => {
            assert_eq!(&*bytes, &published, "the compared bytes are the cache");
        }
        other => panic!("a compared publish caches valid: {other:?}"),
    }
}

/// A package that fails a rule is cached as broken with its reason, and the
/// entry survives requests that do not read the package path.
async fn control_an_invalid_package_is_kept_across_requests() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    bench.set_ports(&[(HW_ID, PORT)]);
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let source: Arc<dyn BenchSource> = bench.clone();
    let control = Control::with(backends, source);
    let board = factory.board(PORT);
    board.with_mut(|state| state.get = Some(Ok(b"not a package".to_vec())));
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the bytes read");
    let reason = match control.package(HW_ID).expect("the broken entry") {
        super::CachedPackage::Invalid { reason, .. } => reason,
        other => panic!("garbage is cached as invalid: {other:?}"),
    };
    assert!(
        reason.contains("shorter than the fixed header"),
        "the stored reason names the rule: {reason}"
    );

    control.ping(HW_ID, PORT).await.expect("a reading");
    control.bench().expect("a bench");
    assert!(
        control.package(HW_ID).is_some(),
        "the broken entry is still cached"
    );
    assert!(
        !control.package_needs_fill(HW_ID, PORT),
        "the broken entry counts as filled, so the sweep does not re-read"
    );
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "no request re-read the broken package"
    );
}

/// A package whose manifest's two entries claim one alias is cached as broken
/// with the loader's duplicate text naming the package path, and never as
/// valid.
async fn control_a_package_whose_manifest_repeats_an_alias_is_invalid() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    bench.set_ports(&[(HW_ID, PORT)]);
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let source: Arc<dyn BenchSource> = bench.clone();
    let control = Control::with(backends, source);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(package(&[
            (
                MANIFEST_TYPE,
                br#"{"model":"lock","script":"actions.py","channels":[{"channel":"serial:0","alias":"burn"},{"channel":"serial:1","alias":"burn"}]}"#,
            ),
            (SCRIPT_TYPE, b"print(1)\n"),
            (CHANNELS_TYPE, b"\x80"),
        ])));
    });
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the bytes read");
    match control.package(HW_ID).expect("the broken entry") {
        super::CachedPackage::Invalid { reason, .. } => {
            assert!(
                reason.contains("configured more than once"),
                "the stored reason carries the duplicate text: {reason}"
            );
            assert!(
                reason.contains("burn"),
                "the reason names the alias: {reason}"
            );
            assert!(
                reason.contains("serial:0") && reason.contains("serial:1"),
                "the reason names both channels: {reason}"
            );
            assert!(
                reason.contains(super::PACKAGE_PATH),
                "the reason names the package path: {reason}"
            );
        }
        other => panic!("a repeated alias is never cached valid: {other:?}"),
    }
}

/// The cache follows the board: an enumeration without it drops the entry,
/// and a replug onto another port drops it with the session it belongs to.
async fn control_the_cache_follows_the_enumeration_and_the_replug() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let source: Arc<dyn BenchSource> = bench.clone();
    let control = Control::with(backends, source);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the fill reads");
    assert!(control.package(HW_ID).is_some());

    bench.set_ports(&[]);
    control.bench().expect("a bench without the board");
    assert!(
        control.package(HW_ID).is_none(),
        "a board that leaves the enumeration loses its entry"
    );
    assert!(control.package_needs_fill(HW_ID, PORT));

    bench.set_ports(&[(HW_ID, PORT)]);
    control
        .read(HW_ID, PORT, PACKAGE_PATH)
        .await
        .expect("the returning board reads");
    assert!(control.package(HW_ID).is_some());

    control.ping(HW_ID, PORT).await.expect("a reading");
    control.ping(HW_ID, OTHER_PORT).await.expect("a reading");
    assert!(
        control.package(HW_ID).is_none(),
        "the new session reads again at its first enumeration"
    );
    assert!(control.package_needs_fill(HW_ID, OTHER_PORT));
}

/// A read that completes after its board vanished from the enumeration
/// answers its caller but revives no cache entry: the store is fenced to the
/// originating live session, which the enumeration already dropped.
async fn control_a_late_read_cannot_revive_a_vanished_boards_entry() {
    let factory = Arc::new(FakeFactory::default());
    let bench = Arc::new(FakeBench(Mutex::new(Bench::default())));
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let source: Arc<dyn BenchSource> = bench.clone();
    let control = Arc::new(Control::with(backends, source));
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    board.gate.hold();
    let late = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { control.read(HW_ID, PORT, PACKAGE_PATH).await })
    };
    wait_until("the blocked read to start", || {
        board.with(|state| state.events.contains(&"get"))
    })
    .await;
    assert_eq!(
        board.with(|state| state.gets),
        0,
        "the read is blocked mid-exchange"
    );

    bench.set_ports(&[]);
    control.bench().expect("a bench without the board");
    assert!(control.package(HW_ID).is_none());

    board.gate.release();
    let bytes = late
        .await
        .expect("the task")
        .expect("the board answered the blocked read");
    assert_eq!(bytes, lock_package(b"print(1)\n"));
    assert!(
        control.package(HW_ID).is_none(),
        "a late read from a discarded session revives no entry"
    );
}

/// A replug onto another port replaces the session while a read on the old
/// one is still in flight. The replacement's own read stores; the late old
/// read completes last and clobbers nothing.
async fn control_a_late_read_cannot_clobber_a_replacement_sessions_package() {
    let factory = Arc::new(FakeFactory::default());
    let control = Arc::new(control(&factory));
    let old_board = factory.board(PORT);
    let new_board = factory.board(OTHER_PORT);
    old_board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print(1)\n")));
    });
    new_board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print('new')\n")));
    });
    old_board.gate.hold();
    let late = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { control.read(HW_ID, PORT, PACKAGE_PATH).await })
    };
    wait_until("the old session's read to start", || {
        old_board.with(|state| state.events.contains(&"get"))
    })
    .await;

    let replacement = control
        .read(HW_ID, OTHER_PORT, PACKAGE_PATH)
        .await
        .expect("the replacement session reads");
    assert_eq!(replacement, lock_package(b"print('new')\n"));
    let entry = control.package(HW_ID).expect("the replacement stored");
    assert_eq!(entry.model(), Some("lock"), "the new bytes are the cache");

    old_board.gate.release();
    let bytes = late
        .await
        .expect("the task")
        .expect("the board answered the blocked read");
    assert_eq!(bytes, lock_package(b"print(1)\n"));
    let entry = control.package(HW_ID).expect("the entry survives");
    match entry {
        super::CachedPackage::Valid { bytes, .. } => {
            assert_eq!(
                bytes.as_ref(),
                lock_package(b"print('new')\n").as_slice(),
                "the late read from the discarded session clobbers nothing"
            );
        }
        other => panic!("the replacement's package stays cached: {other:?}"),
    }
}

/// The same fence guards a provision's compared bytes: a publish that
/// completes after its session was replaced stores nothing.
async fn control_a_late_provision_cannot_clobber_a_replacement_sessions_package() {
    let factory = Arc::new(FakeFactory::default());
    let control = Arc::new(control(&factory));
    let old_board = factory.board(PORT);
    old_board.gate.hold();
    let stale = Arc::from(lock_package(b"print('stale')\n").as_slice());
    let late = {
        let control = Arc::clone(&control);
        tokio::spawn(async move {
            control
                .provision(HW_ID, PORT, PACKAGE_PATH, Arc::clone(&stale))
                .await
        })
    };
    wait_until("the old session's publish to start", || {
        old_board.with(|state| state.events.contains(&"put"))
    })
    .await;

    let fresh = Arc::from(lock_package(b"print('fresh')\n").as_slice());
    control
        .provision(HW_ID, OTHER_PORT, PACKAGE_PATH, Arc::clone(&fresh))
        .await
        .expect("the replacement session publishes");
    let entry = control.package(HW_ID).expect("the replacement stored");
    match entry {
        super::CachedPackage::Valid { bytes, .. } => {
            assert_eq!(
                bytes.as_ref(),
                fresh.as_ref(),
                "the replacement's bytes are the cache"
            );
        }
        other => panic!("a compared publish caches valid: {other:?}"),
    }

    old_board.gate.release();
    late.await
        .expect("the task")
        .expect("the board compared the blocked publish");
    let entry = control.package(HW_ID).expect("the entry survives");
    match entry {
        super::CachedPackage::Valid { bytes, .. } => {
            assert_eq!(
                bytes.as_ref(),
                fresh.as_ref(),
                "the late publish from the discarded session clobbers nothing"
            );
        }
        other => panic!("the replacement's package stays cached: {other:?}"),
    }
}

/// Turn order, not future-poll order, decides the cache: a read whose answer
/// is only polled after a later provision completed cannot overwrite the
/// provision's compared bytes with the older ones it read.
async fn control_a_late_polled_read_cannot_overwrite_a_later_provision() {
    let factory = Arc::new(FakeFactory::default());
    let control = Arc::new(control(&factory));
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(lock_package(b"print('read')\n")));
    });
    let late = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { control.read(HW_ID, PORT, PACKAGE_PATH).await })
    };
    wait_until("the read turn to consume the scripted answer", || {
        board.with(|state| state.gets == 1)
    })
    .await;
    board.with_mut(|state| state.get = None);

    let published = Arc::from(lock_package(b"print('published')\n").as_slice());
    control
        .provision(HW_ID, PORT, PACKAGE_PATH, Arc::clone(&published))
        .await
        .expect("the provision compares its bytes");
    let entry = control.package(HW_ID).expect("the provision stored");
    match entry {
        super::CachedPackage::Valid { bytes, .. } => {
            assert_eq!(
                bytes.as_ref(),
                published.as_ref(),
                "the provision's compared bytes are the cache"
            );
        }
        other => panic!("a compared publish caches valid: {other:?}"),
    }

    let bytes = late
        .await
        .expect("the task")
        .expect("the board answered the read");
    assert_eq!(bytes, lock_package(b"print('read')\n"));
    let entry = control.package(HW_ID).expect("the entry survives");
    match entry {
        super::CachedPackage::Valid { bytes, .. } => {
            assert_eq!(
                bytes.as_ref(),
                published.as_ref(),
                "the later provision's bytes stay the cache"
            );
        }
        other => panic!("the provision's package stays cached: {other:?}"),
    }
}

#[derive(Default)]
struct RecordingRoute {
    frames: Mutex<Vec<Vec<u8>>>,
    ended: Mutex<bool>,
    writes: Mutex<Vec<(u64, std::time::Instant)>>,
}

impl RecordingRoute {
    fn taken_frames(&self) -> Vec<Vec<u8>> {
        self.frames.lock().expect("the route frames").clone()
    }

    fn has_ended(&self) -> bool {
        *self.ended.lock().expect("the route ended")
    }

    fn recorded_writes(&self) -> Vec<(u64, std::time::Instant)> {
        self.writes.lock().expect("the route writes").clone()
    }
}

impl StreamRoute for RecordingRoute {
    fn frame(&self, data: &[u8]) {
        self.frames
            .lock()
            .expect("the route frames")
            .push(data.to_vec());
    }

    fn ended(&self) {
        *self.ended.lock().expect("the route ended") = true;
    }

    fn written(&self, bytes: u64, at: std::time::Instant) {
        self.writes
            .lock()
            .expect("the route writes")
            .push((bytes, at));
    }
}

fn exchange_route_fixture(
    answer: Result<u32, String>,
) -> (
    Board,
    Arc<super::StreamRoutes>,
    Box<dyn ControlBackend>,
    Arc<RecordingRoute>,
) {
    let routes = Arc::new(super::StreamRoutes::default());
    let sink = Arc::new(super::SessionSink {
        routes: Arc::clone(&routes),
    }) as Arc<dyn LinkStreamSink>;
    let factory = Arc::new(FakeFactory::default());
    let board = factory.board(PORT);
    board.with_mut(|state| state.write_answer = Some(answer));
    let bound = Arc::new(RecordingRoute::default());
    routes.bind(0, Arc::clone(&bound) as Arc<dyn StreamRoute>);
    let backend = factory.open(PORT, sink).expect("the fake board opens");
    (board, routes, backend, bound)
}

fn timed_exchange_write(
    transport: &mut super::Exchange<'_>,
    data: &[u8],
    expected: u32,
) -> (std::time::Instant, std::time::Instant) {
    let before = std::time::Instant::now();
    assert_eq!(
        crate::repl::ReplTransport::write(transport, data),
        Ok(expected)
    );
    (before, std::time::Instant::now())
}

fn assert_reported_write(
    write: (u64, std::time::Instant),
    bytes: u64,
    bracket: (std::time::Instant, std::time::Instant),
) {
    assert_eq!(write.0, bytes);
    assert!(
        write.1 >= bracket.0 && write.1 <= bracket.1,
        "the write's instant is the write's return instant"
    );
}

/// An exchange's successful writes report the board's accepted count and the
/// instant the write returned to the stream's bound route once each; a refused
/// write reports nothing and neither the exchange's capture nor another
/// attached capture is notified of writes.
#[test]
fn exchange_writes_notify_only_the_bound_stream_route() {
    let (board, routes, mut backend, bound) = exchange_route_fixture(Ok(4));
    let attached = Arc::new(RecordingRoute::default());
    routes.attach(0, Arc::clone(&attached) as Arc<dyn StreamRoute>);
    let mut transport = super::Exchange::new(backend.as_mut(), &routes);

    let first_bracket = timed_exchange_write(&mut transport, b"123456", 4);
    board.with_mut(|state| state.write_answer = Some(Ok(3)));
    let second_bracket = timed_exchange_write(&mut transport, b"abcdef", 3);

    board.with_mut(|state| state.write_answer = Some(Err("board refused".to_owned())));
    assert!(
        crate::repl::ReplTransport::write(&mut transport, b"zzzzzz").is_err(),
        "the refused write fails"
    );

    let writes = bound.recorded_writes();
    assert_eq!(
        writes.len(),
        2,
        "only the two successful writes were reported"
    );
    assert_reported_write(writes[0], 4, first_bracket);
    assert_reported_write(writes[1], 3, second_bracket);
    assert!(
        attached.recorded_writes().is_empty(),
        "a capture attached to the stream is never notified of writes"
    );
    assert!(
        transport.capture.take().is_none(),
        "the exchange's own capture collected no write bytes"
    );
    let capture_route: Arc<dyn StreamRoute> = transport.capture.clone();
    routes.detach(0, &capture_route);
    routes.detach(0, &(Arc::clone(&attached) as Arc<dyn StreamRoute>));
}

/// An exchange resolves the bound route before `stream_write`, so a rebind
/// while the write is in flight sends the report to the route the writing
/// session used and never to the route bound afterwards.
#[test]
fn exchange_write_in_flight_rebind_notifies_the_route_resolved_before_write() {
    let (board, routes, mut backend, first) = exchange_route_fixture(Ok(2));
    let second = Arc::new(RecordingRoute::default());
    let second_route = Arc::clone(&second) as Arc<dyn StreamRoute>;
    board.with_mut(|state| {
        state.rebind_on_write = Some(RebindStep {
            after: 0,
            routes: Arc::clone(&routes),
            route: Arc::clone(&second_route),
            stream: 0,
        });
    });
    let mut transport = super::Exchange::new(backend.as_mut(), &routes);
    let bracket = timed_exchange_write(&mut transport, b"abcd", 2);

    let current = routes
        .bound_route(0)
        .expect("a route is still bound after the write");
    assert!(
        Arc::ptr_eq(&current, &second_route),
        "the rebind during the write replaced the bound route with the second route"
    );
    let writes = first.recorded_writes();
    assert_eq!(writes.len(), 1, "only the first route was notified");
    assert_reported_write(writes[0], 2, bracket);
    assert!(second.recorded_writes().is_empty());
}

/// A stream frame the board emits between a `ping` and its answer reaches the
/// route bound to that stream, and a frame for a stream nobody bound reaches
/// nobody.
async fn control_hands_a_frame_between_a_request_and_its_answer_to_the_bound_route() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    control.ping(HW_ID, PORT).await.expect("a session");
    board.with_mut(|state| {
        state.emit_on_ping = Some(StreamFrame {
            stream: 0,
            kind: StreamFrameKind::Data,
            data: b"abc".to_vec(),
        })
    });
    let route = Arc::new(RecordingRoute::default());
    assert!(
        control
            .bind_stream(HW_ID, PORT, 0, route.clone() as Arc<dyn StreamRoute>)
            .is_some(),
        "the live session takes the binding"
    );
    control.ping(HW_ID, PORT).await.expect("a reading");
    assert_eq!(
        route.taken_frames(),
        vec![b"abc".to_vec()],
        "the frame reached the bound route while the ping was in flight"
    );

    board.with_mut(|state| {
        state.emit_on_ping = Some(StreamFrame {
            stream: 7,
            kind: StreamFrameKind::Data,
            data: b"xyz".to_vec(),
        })
    });
    control.ping(HW_ID, PORT).await.expect("a reading");
    assert_eq!(
        route.taken_frames(),
        vec![b"abc".to_vec()],
        "the unbound stream's frame reached nobody"
    );
}

/// The session's reader routes a stream frame that arrives with no request in
/// flight (design D2): the reader between turns hands it to the bound route.
async fn control_pushes_a_frame_between_turns_to_the_bound_route() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    control.ping(HW_ID, PORT).await.expect("a session");
    let route = Arc::new(RecordingRoute::default());
    assert!(
        control
            .bind_stream(HW_ID, PORT, 0, route.clone() as Arc<dyn StreamRoute>)
            .is_some(),
        "the live session takes the binding"
    );
    board.with_mut(|state| {
        state.emit_idle = Some(StreamFrame {
            stream: 0,
            kind: StreamFrameKind::Data,
            data: b"idle".to_vec(),
        })
    });
    for _ in 0..50 {
        if !route.taken_frames().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        route.taken_frames(),
        vec![b"idle".to_vec()],
        "the between-turn frame reached the bound route"
    );
}

fn repl_stream_frame(data: &[u8]) -> StreamFrame {
    StreamFrame {
        stream: 0,
        kind: StreamFrameKind::Data,
        data: data.to_vec(),
    }
}

/// A rebind of the exchange's stream lands between the delivery's reply and
/// the call's reply - the byte pattern the board sends for one delivery call,
/// spread across pump quanta, with the manager's periodic rebind firing while
/// the exchange runs. The exchange keeps reading: the delivery's reply and the
/// call's reply both reach the framing, the rebind takes over the channel's
/// delivery from that frame on, and the delivery call completes.
#[test]
fn control_a_mid_exchange_rebind_leaves_the_exchange_its_reply() {
    let routes = Arc::new(super::StreamRoutes::default());
    let sink = Arc::new(super::SessionSink {
        routes: Arc::clone(&routes),
    }) as Arc<dyn LinkStreamSink>;
    let factory = Arc::new(FakeFactory::default());
    let board = factory.board(PORT);
    let rebound = Arc::new(RecordingRoute::default());
    board.with_mut(|state| {
        state.emit_idle_steps = vec![
            repl_stream_frame(b"raw REPL; CTRL-B to exit\r\n>"),
            repl_stream_frame(b"OK\r\nMPY: soft reboot\r\nraw REPL; CTRL-B to exit\r\n>"),
            repl_stream_frame(b"OK\x04\x04>"),
            repl_stream_frame(b"OKsleeping\r\nslept\r\n\x04\x04>"),
            repl_stream_frame(
                b"\r\nMicroPython v1.29.0 on 2026-12-20; HANDPoly with RP2350\r\nType \
                 \"help()\" for more information.\r\n>>> ",
            ),
        ];
        state.rebind_after = 3;
        state.rebind = Some(RebindStep {
            after: 3,
            routes: Arc::clone(&routes),
            route: Arc::clone(&rebound) as Arc<dyn StreamRoute>,
            stream: 0,
        });
    });
    let mut backend = factory.open(PORT, sink).expect("the fake board opens");
    let mut transport = super::Exchange::new(backend.as_mut(), &routes);
    let reply = SessionRepl
        .call(
            &mut transport,
            Some(b"def sleepy():\n    print('sleeping')\n" as &[u8]),
            "sleepy",
            &[],
            Duration::from_millis(500),
        )
        .expect("the delivery call survives the mid-exchange rebind");
    assert_eq!(
        reply,
        CallReply {
            injected: true,
            delivery_failed: false,
            reply: ReplReply {
                stdout: b"sleeping\r\nslept\r\n".to_vec(),
                truncated: false,
                stderr: Vec::new(),
                stderr_truncated: false,
            },
        },
        "the delivery and the call both answered despite the rebind"
    );
    assert_eq!(
        rebound.taken_frames(),
        vec![
            b"OKsleeping\r\nslept\r\n\x04\x04>".to_vec(),
            b"\r\nMicroPython v1.29.0 on 2026-12-20; HANDPoly with RP2350\r\nType \"help()\" \
             for more information.\r\n>>> "
                .to_vec(),
        ],
        "the rebind took the channel's delivery from the call's reply on"
    );
}

/// The four stream turns are served on the queue in order, the open answer
/// carries the transport and framing, and the write reports the board's
/// accepted count.
async fn control_serves_stream_turns_on_the_queue() {
    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    let board = factory.board(PORT);
    board.with_mut(|state| state.write_answer = Some(Ok(3)));

    let answer = control
        .stream_open(HW_ID, PORT, 0)
        .await
        .expect("the open answers");
    assert_eq!(
        answer,
        StreamOpenResult {
            transport: Transport::Uart,
            frames: StreamFrames::Bytes,
        },
        "the open answer carries the transport and framing"
    );
    control
        .stream_configure(
            HW_ID,
            PORT,
            0,
            UartSettings {
                baud_rate: 115_200,
                data_bits: 8,
                parity: hand_control_link::message::UartParity::None,
                stop_bits: 1,
            },
        )
        .await
        .expect("the configure answers");
    let accepted = control
        .stream_write(HW_ID, PORT, 0, b"abc".to_vec())
        .await
        .expect("the write answers");
    assert_eq!(accepted, 3, "the board's accepted count is the answer");
    control
        .stream_close(HW_ID, PORT, 0)
        .await
        .expect("the close answers");

    assert_eq!(
        board.with(|state| state.stream_writes.clone()),
        vec![(0, b"abc".to_vec())],
        "the write reached the board with its bytes"
    );
    let stream_events: Vec<&'static str> = board
        .with(|state| state.events.clone())
        .into_iter()
        .filter(|event| event.starts_with("stream-"))
        .collect();
    assert_eq!(
        stream_events,
        [
            "stream-open",
            "stream-configure",
            "stream-write",
            "stream-close"
        ],
        "the stream turns are served in queue order"
    );
}

/// A dropped session ends every stream it carried; a board with no live session
/// carries no stream to bind.
async fn a_dropped_session_ends_every_bound_stream() {
    let factory = Arc::new(FakeFactory::default());
    let live = Arc::new(control(&factory));
    live.ping(HW_ID, PORT).await.expect("a session");
    let first = Arc::new(RecordingRoute::default());
    let second = Arc::new(RecordingRoute::default());
    assert!(live
        .bind_stream(HW_ID, PORT, 0, first.clone() as Arc<dyn StreamRoute>)
        .is_some());
    assert!(live
        .bind_stream(HW_ID, PORT, 1, second.clone() as Arc<dyn StreamRoute>)
        .is_some());
    drop(live);
    wait_until("every bound stream hears the end", || {
        first.has_ended() && second.has_ended()
    })
    .await;
    assert_eq!(first.taken_frames(), Vec::<Vec<u8>>::new());

    let factory = Arc::new(FakeFactory::default());
    let control = control(&factory);
    assert!(
        control
            .bind_stream(
                HW_ID,
                PORT,
                0,
                Arc::new(RecordingRoute::default()) as Arc<dyn StreamRoute>
            )
            .is_none(),
        "a board with no live session carries no stream to bind"
    );
}

/// The bench answer, the one-open-port rule and the arrival order of turns.
#[tokio::test]
async fn control_reads_the_bench_and_serves_turns_in_arrival_order() {
    case(
        "the bench comes from its source",
        control_reads_the_bench_from_its_source,
    );
    case_async(
        "one port is opened and kept between turns",
        control_opens_once_and_keeps_the_port_between_turns(),
    )
    .await;
    case_async(
        "turns are served one at a time in arrival order",
        control_serves_turns_one_at_a_time_in_arrival_order(),
    )
    .await;
}

/// Provisioning: a byte-agreeing answer, a mismatch that drops the session, and
/// a put the board rejects.
#[tokio::test]
async fn control_provisions_and_reports_a_read_back() {
    case_async(
        "provision answers only when the bytes agree",
        control_provision_answers_only_when_the_bytes_agree(),
    )
    .await;
    case_async(
        "a read-back mismatch is reported and the session dropped",
        control_reports_a_read_back_mismatch_and_drops_the_session(),
    )
    .await;
    case_async(
        "a put the board rejects is refused",
        control_refuses_a_put_the_board_rejects(),
    )
    .await;
}

/// Reading a file: the whole answer, and the wait behind a turn already queued.
#[tokio::test]
async fn control_read_answers_a_file_and_waits_for_its_turn() {
    case_async(
        "a read answers the whole file and keeps the session",
        control_read_answers_the_whole_file_and_keeps_the_session(),
    )
    .await;
    case_async(
        "a read waits for the turn queued ahead",
        control_read_waits_for_the_turn_queued_ahead(),
    )
    .await;
}

/// Board-answered read errors keep the session, while failures without a board
/// answer forget it.
#[tokio::test]
async fn control_read_reports_failures() {
    case_async(
        "path-unknown reports its kind and keeps the session",
        control_read_reports_path_unknown_and_keeps_the_session(),
    )
    .await;
    case_async(
        "another board kind keeps the session",
        control_read_reports_another_board_kind_and_keeps_the_session(),
    )
    .await;
    case_async(
        "an exchange without a board answer drops the session",
        control_read_without_a_board_answer_drops_the_session(),
    )
    .await;
    case_async(
        "an open failure is reported without a board kind",
        control_read_reports_an_open_failure_without_a_board_kind(),
    )
    .await;
}

/// A queued read, turn or run whose caller has gone is skipped rather than
/// served.
#[tokio::test]
async fn control_skips_queued_work_whose_caller_is_gone() {
    case_async(
        "a queued read whose caller is gone",
        control_skips_a_queued_read_whose_caller_is_gone(),
    )
    .await;
    case_async(
        "a queued turn whose caller is gone",
        control_skips_a_queued_turn_whose_caller_is_gone(),
    )
    .await;
    case_async(
        "a queued run whose caller is gone",
        control_skips_a_queued_run_whose_caller_is_gone(),
    )
    .await;
}

/// Session lifetime: forgotten after a failure, replaced when the board moves or
/// its worker ends, forgotten when the bench no longer answers, and dropped at
/// shutdown.
#[tokio::test]
async fn control_forgets_or_replaces_a_session_the_bench_changed() {
    case_async(
        "forgotten after an open failure",
        control_forgets_a_session_after_an_open_failure(),
    )
    .await;
    case_async(
        "forgotten after an exchange failure",
        control_forgets_a_session_after_an_exchange_failure(),
    )
    .await;
    case_async(
        "replaced when the board reports another port",
        control_replaces_a_session_when_the_board_reports_another_port(),
    )
    .await;
    case_async(
        "replaced when its worker has ended",
        control_replaces_a_session_whose_worker_has_ended(),
    )
    .await;
    case_async(
        "forgotten when the bench no longer answers",
        control_forgets_a_session_the_bench_no_longer_answers(),
    )
    .await;
    case_async(
        "shutdown drops every session",
        control_shutdown_drops_every_session(),
    )
    .await;
}

/// What a call executes and what it keeps: the local bytes, the digest across an
/// expiry, and the board copy.
#[tokio::test]
async fn control_call_executes_and_keeps_the_digest() {
    case_async(
        "the local bytes are executed",
        control_call_executes_the_local_bytes(),
    )
    .await;
    case_async(
        "the digest survives a call that expires",
        control_call_keeps_the_digest_after_a_call_expires(),
    )
    .await;
    case_async(
        "the board copy is executed",
        control_call_executes_the_board_copy(),
    )
    .await;
    case_async(
        "the positional arguments are rendered",
        control_call_renders_the_positional_arguments(),
    )
    .await;
    case_async(
        "a TypeError keeps the delivered digest",
        control_call_reports_a_type_error_and_keeps_the_digest(),
    )
    .await;
}

/// A changed delivery that fails is re-delivered with the earlier bytes.
#[tokio::test]
async fn control_call_redelivers_after_a_failed_delivery() {
    case_async(
        "earlier bytes after a changed delivery fails",
        control_call_redelivers_earlier_bytes_after_a_changed_delivery_fails(),
    )
    .await;
}

/// A call's refusals and what each leaves behind.
#[tokio::test]
async fn control_call_reports_failures() {
    case_async(
        "a raised script is reported and the handles kept",
        control_call_reports_a_raised_script_and_keeps_the_handles(),
    )
    .await;
    case_async(
        "an expired budget is reported even when output was cut",
        control_call_reports_an_expired_budget_even_when_output_was_cut(),
    )
    .await;
    case_async(
        "an absent or invalid package is reported",
        control_call_reports_an_absent_or_invalid_package(),
    )
    .await;
    case_async(
        "repeated cache refusals keep the session usable",
        control_cache_refusals_keep_the_session_usable(),
    )
    .await;
}

/// The REPL handle a call needs: reopened when dropped, reported when the port
/// cannot be opened.
#[tokio::test]
async fn control_call_reopens_or_reports_an_unopenable_repl() {
    case_async(
        "a dropped REPL handle is reopened",
        control_call_reopens_a_dropped_repl_handle(),
    )
    .await;
    case_async(
        "an unopenable REPL port is reported",
        control_call_reports_an_unopenable_repl_port(),
    )
    .await;
}

/// A call queued behind the board reuses the REPL, and shutdown frees the held
/// port.
#[tokio::test]
async fn control_call_queues_and_frees_the_repl_on_shutdown() {
    case_async(
        "a call queues behind the board and reuses the REPL",
        control_call_queues_behind_the_board_and_reuses_the_repl(),
    )
    .await;
    case_async(
        "shutdown frees the held REPL port",
        control_shutdown_frees_the_held_repl_port(),
    )
    .await;
}

/// A call turn queued behind the bind's `stream.open` turn issues no second
/// open: the session worker owns the flag, so the open it just answered is
/// already the session's one open.
async fn control_the_bind_open_and_the_call_share_one_stream_open() {
    let factory = Arc::new(FakeFactory::default());
    let repls = Arc::new(FakeRepls::default());
    let board = factory.board(PORT);
    let control = Arc::new(control_with_repl(
        &factory,
        Arc::new(FakeBench(Mutex::new(Bench::default()))),
        &repls,
    ));

    board.gate.hold();
    let opening = {
        let control = Arc::clone(&control);
        tokio::spawn(async move {
            control
                .stream_open(HW_ID, PORT, crate::repl::REPL_STREAM)
                .await
        })
    };
    wait_until("the bind's open to start", || {
        board.with(|state| state.events.contains(&"stream-open"))
    })
    .await;
    let calling = {
        let control = Arc::clone(&control);
        tokio::spawn(async move {
            control
                .call(
                    HW_ID,
                    PORT,
                    CallScript::Local(Arc::from(&b"print(1)"[..])),
                    "step",
                    &[],
                )
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    board.gate.release();

    opening
        .await
        .expect("the open task")
        .expect("the bind's open answers");
    calling
        .await
        .expect("the call task")
        .expect("the call answers");
    assert_eq!(
        board.with(|state| state.stream_opens),
        1,
        "one open serves the binding and the exchange"
    );
}

/// The board's already-open answer means the stream is open, not refused.
fn a_repl_stream_already_open_answer_is_open() {
    let factory = Arc::new(FakeFactory::default());
    factory.board(PORT).with_mut(|state| {
        state.stream_open_refusal = Some(super::ALREADY_OPEN.to_owned());
    });
    let mut backend = factory
        .open(
            PORT,
            Arc::new(super::SessionSink {
                routes: Arc::new(super::StreamRoutes::default()),
            }),
        )
        .expect("a backend");
    let repl_open = Arc::new(std::sync::atomic::AtomicBool::new(false));
    super::repl_stream_ready(backend.as_mut(), &repl_open, HW_ID)
        .expect("the already-open answer opens");
    assert!(
        repl_open.load(std::sync::atomic::Ordering::SeqCst),
        "the flag follows the answer"
    );
}

/// One open serves the binding and the exchange, and the board's already-open
/// answer is open.
#[tokio::test]
async fn control_the_bind_and_the_exchange_share_one_stream_open() {
    case_async(
        "a call queued behind the bind's open opens once",
        control_the_bind_open_and_the_call_share_one_stream_open(),
    )
    .await;
    case("the already-open answer is open", || {
        a_repl_stream_already_open_answer_is_open();
    });
}

/// A warm-up is what makes the next call need no injection: it runs the bytes,
/// reads the board copy over the control handle, and enqueues nothing after a
/// call.
#[tokio::test]
async fn control_warm_makes_the_next_call_need_no_injection() {
    case_async(
        "the next call reports no injection",
        control_warm_makes_the_next_call_report_no_injection(),
    )
    .await;
    case_async(
        "the cache's script section is delivered",
        control_warm_delivers_the_cached_script_section(),
    )
    .await;
    case_async(
        "an unfilled or broken package is nothing to warm",
        control_warm_of_an_unfilled_or_broken_package_delivers_nothing(),
    )
    .await;
    case_async(
        "a warm-up after a call enqueues nothing",
        control_warm_after_a_call_enqueues_nothing(),
    )
    .await;
}

/// A warm-up that raises, expires or loses its delimiters keeps exactly what it
/// must.
#[tokio::test]
async fn control_warm_that_fails_keeps_what_it_must() {
    case_async(
        "a raising warm-up records no digest",
        control_warm_that_raises_records_no_digest(),
    )
    .await;
    case_async(
        "an expiring warm-up keeps the session",
        control_warm_that_expires_keeps_the_session(),
    )
    .await;
    case_async(
        "a warm-up that loses its delimiters drops only the REPL",
        control_warm_that_loses_its_delimiters_drops_only_the_repl(),
    )
    .await;
}

/// Warm-ups run once per session and share one identification cap with the
/// publish trigger, whatever port is enumerated.
#[tokio::test]
async fn control_warm_is_bounded_and_shared() {
    case_async("once per session", control_warm_runs_once_per_session()).await;
    case_async(
        "a publish warm leaves the identification trigger its cap",
        control_publish_warm_leaves_the_identification_trigger_its_cap(),
    )
    .await;
    case_async(
        "the publish and identification warm of the same bytes deliver once",
        control_publish_and_identification_warm_of_the_same_bytes_deliver_once(),
    )
    .await;
    case_async(
        "a needed warm reports the cap without spending it",
        control_warm_needed_reports_the_cap_without_spending_it(),
    )
    .await;
    case_async(
        "a needed warm follows the enumerated port",
        control_warm_needed_follows_the_enumerated_port(),
    )
    .await;
}

/// The package judgment is recorded once per session by its own worker, and
/// the package cache is refreshed by reads and publishes and follows the board
/// across the enumeration and a replug.
#[tokio::test]
async fn control_the_package_cache_follows_the_session() {
    case_async(
        "the fill and the refresh",
        control_read_of_the_package_path_fills_and_refreshes_the_cache(),
    )
    .await;
    case_async(
        "a failed read leaves the entry alone",
        control_a_failed_read_leaves_the_cached_entry_alone(),
    )
    .await;
    case_async(
        "path-unknown judges the session while explicit reads still read",
        control_a_path_unknown_answer_judges_the_session_once(),
    )
    .await;
    case_async(
        "another board error leaves the session unjudged",
        control_another_board_error_does_not_judge_the_package(),
    )
    .await;
    case_async(
        "a transport failure leaves the next session to judge",
        control_a_transport_failure_leaves_the_next_session_to_judge(),
    )
    .await;
    case_async(
        "a publish judges an unread session without an extra read",
        control_provision_judges_an_unread_session(),
    )
    .await;
    case_async(
        "a late read cannot judge a replacement session",
        control_a_late_read_cannot_judge_a_replacement_session(),
    )
    .await;
    case_async(
        "a publish replaces the entry without a read",
        control_provision_replaces_the_entry_without_a_read(),
    )
    .await;
    case_async(
        "a broken package is kept as broken",
        control_an_invalid_package_is_kept_across_requests(),
    )
    .await;
    case_async(
        "a manifest that repeats an alias is broken",
        control_a_package_whose_manifest_repeats_an_alias_is_invalid(),
    )
    .await;
    case_async(
        "the cache follows the enumeration and the replug",
        control_the_cache_follows_the_enumeration_and_the_replug(),
    )
    .await;
    case_async(
        "a late read revives no vanished entry",
        control_a_late_read_cannot_revive_a_vanished_boards_entry(),
    )
    .await;
    case_async(
        "a late read clobbers no replacement session",
        control_a_late_read_cannot_clobber_a_replacement_sessions_package(),
    )
    .await;
    case_async(
        "a late publish clobbers no replacement session",
        control_a_late_provision_cannot_clobber_a_replacement_sessions_package(),
    )
    .await;
    case_async(
        "a late-polled read cannot overwrite a later provision",
        control_a_late_polled_read_cannot_overwrite_a_later_provision(),
    )
    .await;
}

/// The `board.describe` cache serves repeated requests on the same `hw_id`
/// and control port, survives a dropped session, leaves failed exchanges
/// uncached, and discards entries when the board re-enumerates on another port.
#[tokio::test]
async fn control_describe_cache_follows_hw_id_and_port() {
    case_async(
        "cached answer survives a second request and a dropped session",
        control_describe_caches_and_survives_dropped_session(),
    )
    .await;
    case_async(
        "a failed exchange is not cached so the next request retries",
        control_describe_does_not_cache_a_failed_exchange(),
    )
    .await;
    case_async(
        "a changed control port discards the cached entry and re-queries",
        control_describe_discards_cache_on_changed_port(),
    )
    .await;
    case_async(
        "a vanished board discards the cached entry and re-queries on return",
        control_describe_discards_cache_when_board_stops_enumerating(),
    )
    .await;
}

/// Selection is by `hw_id` or the only board: the cached model names the
/// board, and nothing else decides.
#[test]
fn control_select_resolves_an_hw_id_or_the_only_board() {
    case(
        "an enumerated hw_id resolves",
        control_select_resolves_an_enumerated_hw_id,
    );
    case(
        "the only enumerated board is taken",
        control_select_takes_the_only_enumerated_board,
    );
}

/// Selection refuses what it cannot resolve, naming what it looked at.
#[test]
fn control_select_refuses_an_unusable_selector() {
    case("an empty bench", control_select_refuses_an_empty_bench);
    case(
        "several boards, every hw_id named",
        control_select_refuses_several_boards_naming_each_dut,
    );
    case(
        "colliding models still name every hw_id",
        control_select_names_each_hw_id_when_models_collide,
    );
    case(
        "a selector that matches nothing",
        control_select_refuses_a_selector_that_matches_nothing,
    );
}

/// The stream path: frames route while requests are in flight, stream turns
/// serve in queue order, and a dropped session ends every stream.
#[tokio::test]
async fn control_routes_stream_frames_and_serves_stream_turns() {
    case_async(
        "a frame between a request and its answer reaches the bound route",
        control_hands_a_frame_between_a_request_and_its_answer_to_the_bound_route(),
    )
    .await;
    case_async(
        "a frame between turns reaches the bound route",
        control_pushes_a_frame_between_turns_to_the_bound_route(),
    )
    .await;
    case_async(
        "stream turns are served on the queue",
        control_serves_stream_turns_on_the_queue(),
    )
    .await;
    case_async(
        "a dropped session ends every stream",
        a_dropped_session_ends_every_bound_stream(),
    )
    .await;
}
