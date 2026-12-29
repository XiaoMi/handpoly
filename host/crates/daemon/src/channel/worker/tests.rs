use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use hand_contracts::CanonicalChannel;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::timeout;

use super::{spawn, WorkerCommand, WorkerEvent, WorkerEventKind};
use crate::channel::config::SerialSettings;
use crate::channel::serial::testing::FakeBackends;

struct Worker {
    channel: CanonicalChannel,
    commands: Sender<WorkerCommand>,
    events: UnboundedReceiver<WorkerEvent>,
    events_tx: UnboundedSender<WorkerEvent>,
    backends: Arc<FakeBackends>,
    thread: std::thread::JoinHandle<()>,
}

const PORT: &str = "/dev/hand-worker-test-0";
const EVENT_WAIT: Duration = Duration::from_secs(2);
const QUIET: Duration = Duration::from_millis(30);

impl Worker {
    fn start() -> Self {
        let backends = FakeBackends::new();
        let (events_tx, events) = tokio::sync::mpsc::unbounded_channel();
        let (commands, command_rx) = std::sync::mpsc::channel();
        let channel = CanonicalChannel::new("serial", 0);
        let thread = spawn(
            channel,
            command_rx,
            events_tx.clone(),
            Arc::clone(&backends) as Arc<dyn crate::channel::serial::SerialBackendFactory>,
        );
        Self {
            channel,
            commands,
            events,
            events_tx,
            backends,
            thread,
        }
    }

    fn device(&self) -> Arc<crate::channel::serial::testing::FakeDevice> {
        self.backends.device(PORT)
    }

    fn open(&self, generation: u64) {
        self.commands
            .send(WorkerCommand::Open {
                generation,
                port: PORT.to_owned(),
                settings: SerialSettings::default(),
            })
            .expect("a worker command");
    }

    async fn next(&mut self) -> WorkerEvent {
        timeout(EVENT_WAIT, self.events.recv())
            .await
            .expect("a worker event within the timeout")
            .expect("the worker event channel")
    }

    fn close(&self) -> tokio::sync::oneshot::Receiver<()> {
        let (reply, reply_rx) = tokio::sync::oneshot::channel();
        self.commands
            .send(WorkerCommand::Close { reply })
            .expect("a close command");
        reply_rx
    }

    async fn close_and_wait(&self) {
        timeout(EVENT_WAIT, self.close())
            .await
            .expect("a close acknowledgement")
            .expect("the reply channel");
    }

    async fn write(&self, generation: u64, bytes: &[u8]) -> Result<usize, String> {
        let (reply, reply_rx) = tokio::sync::oneshot::channel();
        self.commands
            .send(WorkerCommand::Write {
                generation,
                bytes: bytes.to_vec(),
                reply,
            })
            .expect("a write command");
        timeout(EVENT_WAIT, reply_rx)
            .await
            .expect("a write reply")
            .expect("the reply channel")
    }

    async fn assert_quiet(&mut self) {
        assert!(
            timeout(QUIET, self.events.recv()).await.is_err(),
            "the worker reported an event it should not have"
        );
    }
}

async fn case(name: &str, run: impl std::future::Future<Output = ()> + Send + 'static) {
    if let Err(error) = tokio::spawn(run).await {
        panic!("case `{name}` failed: {error}");
    }
}

/// An open reports itself and then every read, and a read failure is reported
/// once and stops reading until the worker is reopened.
#[tokio::test]
async fn worker_opens_reads_and_reports_read_failure() {
    case("open and read", async {
        let mut worker = Worker::start();
        worker.open(1);
        let opened = worker.next().await;
        assert_eq!(opened.channel, worker.channel);
        assert_eq!(opened.generation, 1);
        assert!(matches!(opened.kind, WorkerEventKind::Opened));

        worker.device().queue(b"boot");
        let event = worker.next().await;
        assert_eq!(event.generation, 1);
        assert!(matches!(event.kind, WorkerEventKind::Data { bytes, .. } if bytes == b"boot"));
    })
    .await;

    case("read failure stops reading until reopened", async {
        let mut worker = Worker::start();
        worker.open(1);
        assert!(matches!(worker.next().await.kind, WorkerEventKind::Opened));

        worker.device().queue(b"partial");
        worker.device().queue_error("the cable was unplugged");
        assert!(matches!(
            worker.next().await.kind,
            WorkerEventKind::Data { .. }
        ));
        let event = worker.next().await;
        assert!(matches!(
            event.kind,
            WorkerEventKind::ReadFailed(message) if message.contains("unplugged")
        ));

        let reads = worker.device().read_calls();
        worker.device().queue(b"ignored");
        worker.assert_quiet().await;
        assert_eq!(worker.device().read_calls(), reads);

        worker.open(2);
        let event = worker.next().await;
        assert_eq!(event.generation, 2);
        assert!(matches!(event.kind, WorkerEventKind::Opened));
    })
    .await;
}

/// A write is answered with its byte count, a failed write is reported and
/// closes the handle, and a closed or unreachable generation is refused.
#[tokio::test]
async fn worker_writes_and_refuses_writes_it_cannot_serve() {
    case("write bytes and report a write failure", async {
        let mut worker = Worker::start();
        worker.open(1);
        assert!(matches!(worker.next().await.kind, WorkerEventKind::Opened));

        let (reply, reply_rx) = tokio::sync::oneshot::channel();
        worker
            .commands
            .send(WorkerCommand::Write {
                generation: 1,
                bytes: b"AT\n".to_vec(),
                reply,
            })
            .expect("a write command");
        assert_eq!(
            timeout(EVENT_WAIT, reply_rx)
                .await
                .expect("a write reply")
                .expect("the reply channel"),
            Ok(3)
        );
        assert_eq!(worker.device().writes(), vec![b"AT\n".to_vec()]);

        worker.device().fail_write("the port rejected the write");
        let (reply, reply_rx) = tokio::sync::oneshot::channel();
        worker
            .commands
            .send(WorkerCommand::Write {
                generation: 1,
                bytes: b"x".to_vec(),
                reply,
            })
            .expect("a write command");
        assert!(timeout(EVENT_WAIT, reply_rx)
            .await
            .expect("a write reply")
            .expect("the reply channel")
            .is_err());
        let event = worker.next().await;
        assert!(matches!(
            event.kind,
            WorkerEventKind::WriteFailed(message) if message.contains("rejected")
        ));

        let (reply, reply_rx) = tokio::sync::oneshot::channel();
        worker
            .commands
            .send(WorkerCommand::Write {
                generation: 2,
                bytes: b"y".to_vec(),
                reply,
            })
            .expect("a write command");
        assert!(timeout(EVENT_WAIT, reply_rx)
            .await
            .expect("a write reply")
            .expect("the reply channel")
            .is_err());
        assert_eq!(worker.device().writes().len(), 1);
    })
    .await;

    case(
        "refuse a write after close or for a stale generation",
        async {
            let mut worker = Worker::start();
            worker.open(1);
            assert!(matches!(worker.next().await.kind, WorkerEventKind::Opened));
            worker.close_and_wait().await;

            assert_eq!(
                worker.write(1, b"after-close").await,
                Err("the channel is not open".to_owned()),
                "a closed worker refuses a write for the generation it just closed"
            );
            assert_eq!(
                worker.write(2, b"stale-generation").await,
                Err("the channel is not open".to_owned()),
                "a generation the worker never opened is refused"
            );
            assert_eq!(worker.device().writes(), Vec::<Vec<u8>>::new());
            assert_eq!(
                worker.device().close_calls(),
                1,
                "a refused write neither reopens nor closes a handle"
            );
        },
    )
    .await;
}

/// Every close rule: the acknowledgement lands only after the handle is gone,
/// queued commands are served first, an offline close still answers, and the
/// detached thread stays reusable afterwards.
#[tokio::test]
async fn worker_closes_and_stays_reusable() {
    case("close on command and reopen", async {
        let mut worker = Worker::start();
        worker.open(1);
        assert!(matches!(worker.next().await.kind, WorkerEventKind::Opened));

        worker.close_and_wait().await;
        let reads = worker.device().read_calls();
        worker.assert_quiet().await;
        assert_eq!(
            worker.device().read_calls(),
            reads,
            "a closed worker reads nothing"
        );

        worker.open(2);
        let event = worker.next().await;
        assert_eq!(event.generation, 2);
        assert!(matches!(event.kind, WorkerEventKind::Opened));
    })
    .await;

    case("drop the backend before acknowledging close", async {
        let mut worker = Worker::start();
        worker.open(1);
        assert!(matches!(worker.next().await.kind, WorkerEventKind::Opened));
        assert_eq!(worker.device().close_calls(), 0, "nothing is dropped yet");

        worker.close_and_wait().await;
        assert_eq!(
            worker.device().close_calls(),
            1,
            "the handle is dropped before the acknowledgement"
        );
        assert!(
            !worker.thread.is_finished(),
            "a close must not end the detached worker thread"
        );
    })
    .await;

    case(
        "finish a queued open and write before the close ack",
        async {
            let mut worker = Worker::start();
            worker.open(1);
            let (write_reply, write_reply_rx) = tokio::sync::oneshot::channel();
            worker
                .commands
                .send(WorkerCommand::Write {
                    generation: 1,
                    bytes: b"AT\n".to_vec(),
                    reply: write_reply,
                })
                .expect("a write command");
            let ack = worker.close();

            let opened = worker.next().await;
            assert_eq!(opened.generation, 1);
            assert!(matches!(opened.kind, WorkerEventKind::Opened));
            assert_eq!(
                timeout(EVENT_WAIT, write_reply_rx)
                    .await
                    .expect("a write reply")
                    .expect("the reply channel"),
                Ok(3),
                "the queued write is served before the close"
            );
            assert_eq!(worker.device().writes(), vec![b"AT\n".to_vec()]);

            timeout(EVENT_WAIT, ack)
                .await
                .expect("a close acknowledgement")
                .expect("the reply channel");
            assert_eq!(worker.device().close_calls(), 1);
        },
    )
    .await;

    case("acknowledge close while offline", async {
        let mut worker = Worker::start();
        worker.device().fail_open("the port is occupied");
        worker.open(1);
        let failed = worker.next().await;
        assert!(matches!(failed.kind, WorkerEventKind::OpenFailed(_)));

        worker.close_and_wait().await;
        assert_eq!(
            worker.device().close_calls(),
            0,
            "no handle existed to drop"
        );

        worker.device().allow_open();
        worker.open(2);
        let event = worker.next().await;
        assert_eq!(event.generation, 2);
        assert!(matches!(event.kind, WorkerEventKind::Opened));
        assert_eq!(
            worker.device().open_calls(),
            2,
            "an offline close leaves the worker able to open later"
        );
    })
    .await;

    case("stay reusable after close without being joined", async {
        let mut worker = Worker::start();
        worker.open(1);
        assert!(matches!(worker.next().await.kind, WorkerEventKind::Opened));
        worker.close_and_wait().await;

        worker.open(2);
        let reopened = worker.next().await;
        assert_eq!(reopened.generation, 2);
        assert!(matches!(reopened.kind, WorkerEventKind::Opened));
        worker.device().queue(b"boot");
        let data = worker.next().await;
        assert_eq!(data.generation, 2);
        assert!(matches!(data.kind, WorkerEventKind::Data { bytes, .. } if bytes == b"boot"));
        assert!(
            !worker.thread.is_finished(),
            "the worker is still the same detached thread"
        );
    })
    .await;
}

/// A failed open is reported and can be retried, and the worker retires only
/// when the manager drops both ends of its channels.
#[tokio::test]
async fn worker_reports_open_failure_and_exits_without_commands() {
    case("open failure and retry", async {
        let mut worker = Worker::start();
        worker.device().fail_open("the port is occupied");
        worker.open(1);
        let event = worker.next().await;
        assert_eq!(event.generation, 1);
        assert!(matches!(
            event.kind,
            WorkerEventKind::OpenFailed(message) if message.contains("occupied")
        ));

        worker.device().allow_open();
        worker.open(2);
        let event = worker.next().await;
        assert_eq!(event.generation, 2);
        assert!(matches!(event.kind, WorkerEventKind::Opened));
    })
    .await;

    case("exit when the manager drops its commands", async {
        let Worker {
            commands,
            events_tx,
            thread,
            ..
        } = Worker::start();
        drop(commands);
        drop(events_tx);
        timeout(
            EVENT_WAIT,
            tokio::task::spawn_blocking(move || thread.join()),
        )
        .await
        .expect("the worker exits")
        .expect("the join task")
        .expect("a clean worker exit");
    })
    .await;
}
