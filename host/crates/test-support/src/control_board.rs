use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

use hand_control_link::link::StreamSink as LinkStreamSink;
use hand_control_link::message::{
    ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, StreamFrames, StreamOpenResult,
    Transport, UartSettings,
};

use hand_daemon::control::{
    ControlBackend, ControlBackendFactory, DescribeError, PingReading, ReadError,
};

pub fn reading() -> PingReading {
    PingReading {
        protocol: 0,
        firmware: "0.1.0+fixture".to_owned(),
        uptime: 4_296_201_863,
        heartbeat: 4242,
    }
}

pub fn sample_description() -> DescribeResult {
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
                    vid: Some(6790),
                    pid: Some(21973),
                    serial: None,
                },
            },
            ChannelDeclaration {
                channel: "swd:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Board,
                    interface: 4,
                    vid: None,
                    pid: None,
                    serial: None,
                },
            },
        ],
    }
}

pub struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            open: Mutex::new(true),
            changed: Condvar::new(),
        }
    }
}

impl Gate {
    pub fn hold(&self) {
        *self.open.lock().expect("the gate") = false;
    }

    pub fn release(&self) {
        *self.open.lock().expect("the gate") = true;
        self.changed.notify_all();
    }

    pub fn wait(&self) {
        let mut open = self.open.lock().expect("the gate");
        while !*open {
            open = self.changed.wait(open).expect("the gate");
        }
    }
}

#[derive(Default)]
pub struct BoardState {
    pub open_error: Option<String>,
    pub ping: Option<Result<PingReading, String>>,
    pub describe: Option<Result<DescribeResult, DescribeError>>,
    pub put: Option<Result<(), String>>,
    pub get: Option<Result<Vec<u8>, ReadError>>,
    pub stored: Vec<u8>,
    pub events: Vec<&'static str>,
    pub opens: usize,
    pub pings: usize,
    pub describes: usize,
    pub puts: usize,
    pub gets: usize,
    pub drops: usize,
    pub emit_idle: Option<hand_control_link::message::StreamFrame>,
    pub stream_open_refusal: Option<String>,
    pub stream_opens: usize,
    pub stream_writes: Vec<(u16, Vec<u8>)>,
}

#[derive(Clone, Default)]
pub struct Board {
    pub state: Arc<Mutex<BoardState>>,
    pub gate: Arc<Gate>,
}

impl Board {
    pub fn with<R>(&self, read: impl FnOnce(&BoardState) -> R) -> R {
        read(&self.state.lock().expect("the board"))
    }

    pub fn with_mut<R>(&self, write: impl FnOnce(&mut BoardState) -> R) -> R {
        write(&mut self.state.lock().expect("the board"))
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
        let refused = board
            .with_mut(|state| state.stream_open_refusal.take())
            .map(Err);
        refused.unwrap_or(Ok(StreamOpenResult {
            transport: Transport::Uart,
            frames: StreamFrames::Bytes,
        }))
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
        board.with_mut(|state| {
            state.events.push("stream-write");
            state.stream_writes.push((stream, data.to_vec()));
        });
        board.gate.wait();
        Ok(data.len() as u32)
    }

    fn idle(&mut self, _bound: std::time::Duration) -> Result<(), String> {
        let frames = self.board.with_mut(|state| state.emit_idle.take());
        if let Some(frame) = frames {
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
pub struct FakeFactory {
    boards: Mutex<HashMap<String, Board>>,
}

impl FakeFactory {
    pub fn board(&self, port: &str) -> Board {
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
        _sink: Arc<dyn LinkStreamSink>,
    ) -> Result<Box<dyn ControlBackend>, String> {
        let board = self.board(port);
        let refused = board.with_mut(|state| {
            state.opens += 1;
            state.open_error.take()
        });
        match refused {
            Some(detail) => Err(detail),
            None => Ok(Box::new(FakePort {
                board,
                sink: Arc::clone(&_sink),
            })),
        }
    }
}
