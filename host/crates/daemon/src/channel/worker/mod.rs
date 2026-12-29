//! One blocking serial worker per canonical channel.
//!
//! The worker is the only owner of its channel's open handle: it opens, reads
//! and writes on its own thread, so a slow or faulty port delays neither the
//! Tokio runtime nor the other channels. The manager sends
//! [`WorkerCommand`]s and receives [`WorkerEvent`]s; a generation number tags
//! each open attempt so events from a replaced attempt are ignored.
//!
//! A read timeout ([`super::serial::READ_TIMEOUT`]) lets an open worker notice
//! queued commands. With no open port the worker blocks on its command channel
//! instead of spinning, and it exits once the manager drops the sender.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use hand_contracts::CanonicalChannel;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use super::config::SerialSettings;
use super::serial::{SerialBackend, SerialBackendFactory};

/// Read buffer of one worker; a larger read simply arrives as more events.
const READ_BUFFER: usize = 4096;

/// A command the manager sends to one channel worker.
#[derive(Debug)]
pub(crate) enum WorkerCommand {
    /// Open `port` with `settings` and start reporting captured bytes.
    Open {
        /// Identifies this attempt; every event carries it back.
        generation: u64,
        /// OS port name to open.
        port: String,
        /// Line settings to open it with.
        settings: SerialSettings,
    },
    /// Close the current handle and stay idle until the next open.
    ///
    /// The reply is sent only once the handle has been dropped, so it is proof
    /// that the fd is closed; the worker itself stays alive for later commands.
    Close {
        /// Signals that the handle is gone.
        reply: oneshot::Sender<()>,
    },
    /// Write bytes to the open handle; the reply reports the written count.
    Write {
        /// Must match the attempt the manager believes is open.
        generation: u64,
        /// Bytes to write unchanged.
        bytes: Vec<u8>,
        /// Result of the write, or the reason it did not happen.
        reply: oneshot::Sender<Result<usize, String>>,
    },
}

/// What one worker reports back to the manager.
#[derive(Debug)]
pub(crate) struct WorkerEvent {
    /// The worker's channel, so the manager needs no lookup by sender.
    pub channel: CanonicalChannel,
    /// The open attempt this event belongs to.
    pub generation: u64,
    /// What happened.
    pub kind: WorkerEventKind,
}

/// One worker observation.
#[derive(Debug)]
pub(crate) enum WorkerEventKind {
    /// The port is open; capture has started.
    Opened,
    /// The open attempt failed; the channel stays offline and retries later.
    OpenFailed(String),
    /// Bytes were read from the port, with the instant the read returned them.
    Data { at: Instant, bytes: Vec<u8> },
    /// Bytes a control-link write reported as written, with its return instant.
    Written { at: Instant, bytes: u64 },
    /// The handle failed while reading and was closed.
    ReadFailed(String),
    /// The handle failed while writing and was closed.
    WriteFailed(String),
}

/// Spawn the worker thread of `channel`.
///
/// The thread is detached: it exits when the manager drops the command sender,
/// and a lifecycle replacement drops every sender it owned.
pub(crate) fn spawn(
    channel: CanonicalChannel,
    commands: Receiver<WorkerCommand>,
    events: UnboundedSender<WorkerEvent>,
    backends: Arc<dyn SerialBackendFactory>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name(format!("hand-channel-{channel}"))
        .spawn(move || run(channel, &commands, &events, backends.as_ref()))
        .expect("a channel worker thread")
}

/// The worker loop: read while open, otherwise wait for commands, and exit when
/// the manager is gone.
fn run(
    channel: CanonicalChannel,
    commands: &Receiver<WorkerCommand>,
    events: &UnboundedSender<WorkerEvent>,
    backends: &dyn SerialBackendFactory,
) {
    let mut backend: Option<Box<dyn SerialBackend>> = None;
    let mut generation = 0_u64;
    let mut buffer = [0_u8; READ_BUFFER];
    loop {
        if let Some(port) = backend.as_mut() {
            match port.read(&mut buffer) {
                Ok(0) => {}
                Ok(count) => {
                    let at = Instant::now();
                    let _ = events.send(WorkerEvent {
                        channel,
                        generation,
                        kind: WorkerEventKind::Data {
                            at,
                            bytes: buffer[..count].to_vec(),
                        },
                    });
                }
                Err(error) => {
                    backend = None;
                    let _ = events.send(WorkerEvent {
                        channel,
                        generation,
                        kind: WorkerEventKind::ReadFailed(error.to_string()),
                    });
                }
            }
        }

        let mut disconnected = false;
        loop {
            match commands.try_recv() {
                Ok(command) => apply(
                    command,
                    channel,
                    &mut backend,
                    &mut generation,
                    events,
                    backends,
                ),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if disconnected {
            return;
        }

        // With no handle the worker must wait rather than spin; with a handle the
        // read above already bounded the wait, so one command is enough here.
        if backend.is_none() {
            match commands.recv() {
                Ok(command) => apply(
                    command,
                    channel,
                    &mut backend,
                    &mut generation,
                    events,
                    backends,
                ),
                Err(_) => return,
            }
        }
    }
}

/// Handle one command, reporting every outcome through `events`.
fn apply(
    command: WorkerCommand,
    channel: CanonicalChannel,
    backend: &mut Option<Box<dyn SerialBackend>>,
    generation: &mut u64,
    events: &UnboundedSender<WorkerEvent>,
    backends: &dyn SerialBackendFactory,
) {
    match command {
        WorkerCommand::Open {
            generation: attempt,
            port,
            settings,
        } => {
            *generation = attempt;
            match backends.open(&port, &settings) {
                Ok(opened) => {
                    *backend = Some(opened);
                    let _ = events.send(WorkerEvent {
                        channel,
                        generation: attempt,
                        kind: WorkerEventKind::Opened,
                    });
                }
                Err(message) => {
                    *backend = None;
                    let _ = events.send(WorkerEvent {
                        channel,
                        generation: attempt,
                        kind: WorkerEventKind::OpenFailed(message),
                    });
                }
            }
        }
        WorkerCommand::Close { reply } => {
            // The ack must follow the drop: a lender uses it as proof of closure,
            // so replying first would let an external tool race the daemon's fd.
            *backend = None;
            let _ = reply.send(());
        }
        WorkerCommand::Write {
            generation: attempt,
            bytes,
            reply,
        } => {
            if attempt != *generation || backend.is_none() {
                let _ = reply.send(Err("the channel is not open".to_owned()));
                return;
            }
            let Some(port) = backend.as_mut() else {
                let _ = reply.send(Err("the channel is not open".to_owned()));
                return;
            };
            match port.write_all(&bytes) {
                Ok(()) => {
                    let _ = reply.send(Ok(bytes.len()));
                }
                Err(error) => {
                    let message = error.to_string();
                    *backend = None;
                    let _ = reply.send(Err(message.clone()));
                    let _ = events.send(WorkerEvent {
                        channel,
                        generation: attempt,
                        kind: WorkerEventKind::WriteFailed(message),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
