//! The serial I/O boundary the channel workers sit on.
//!
//! A worker owns one open port and calls only this trait, so worker and manager
//! tests drive real-looking failures without hardware. The system
//! implementation is the only place that talks to `serialport`.
//!
//! Opening and reading are blocking calls on the worker thread; nothing here is
//! asynchronous, which is what keeps serial I/O off the daemon's Tokio runtime.

use std::io;
use std::time::Duration;

use super::config::{FlowControl, Parity, SerialSettings, StopBits};

/// How long one worker read waits for bytes before it checks its commands.
///
/// A shorter timeout bounds command latency; a longer one costs fewer wakeups.
/// Either way the worker, not the runtime, pays the wait.
pub const READ_TIMEOUT: Duration = Duration::from_millis(50);

/// One open serial port as a channel worker uses it.
pub trait SerialBackend: Send {
    /// Read up to `buffer.len()` bytes.
    ///
    /// `Ok(0)` means no byte arrived within the read timeout, not end of file;
    /// the worker treats it as "no data yet".
    ///
    /// # Errors
    /// Fails when the port cannot be read; the worker then reports the channel
    /// offline and closes the handle.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize>;

    /// Write every byte of `bytes`.
    ///
    /// # Errors
    /// Fails when the port cannot take all bytes; the worker then reports the
    /// channel offline and closes the handle.
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()>;
}

/// Opens the port one channel worker asks for.
///
/// A driver-rejected but valid configuration is an open failure here, which
/// turns into an `offline` channel rather than a configuration error.
pub trait SerialBackendFactory: Send + Sync {
    /// Open `port` with `settings`; the error text becomes the offline reason.
    ///
    /// # Errors
    /// Fails when the port is missing, occupied by another process, or rejects
    /// the line settings.
    fn open(&self, port: &str, settings: &SerialSettings)
        -> Result<Box<dyn SerialBackend>, String>;
}

/// The host's serial ports, opened through `serialport`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemBackends;

impl SerialBackendFactory for SystemBackends {
    fn open(
        &self,
        port: &str,
        settings: &SerialSettings,
    ) -> Result<Box<dyn SerialBackend>, String> {
        let port = port_builder(port, settings)
            .open()
            .map_err(|error| error.to_string())?;
        Ok(Box::new(SystemBackend { port }))
    }
}

/// One open `serialport` handle.
struct SystemBackend {
    port: Box<dyn serialport::SerialPort>,
}

impl SerialBackend for SystemBackend {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match io::Read::read(&mut *self.port, buffer) {
            Ok(count) => Ok(count),
            // A read timeout is the normal "no data yet" case.
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Ok(0),
            Err(error) => Err(error),
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        io::Write::write_all(&mut *self.port, bytes)
    }
}

/// The builder for one channel port; board USB CDC bridges treat an unasserted DTR as a closed host.
fn port_builder(port: &str, settings: &SerialSettings) -> serialport::SerialPortBuilder {
    serialport::new(port, settings.baud_rate)
        .data_bits(data_bits(settings.data_bits))
        .parity(parity(settings.parity))
        .stop_bits(stop_bits(settings.stop_bits))
        .flow_control(flow_control(settings.flow_control))
        .dtr_on_open(true)
        .timeout(READ_TIMEOUT)
}

/// The `serialport` data bits for a validated 5..=8 value.
fn data_bits(bits: u8) -> serialport::DataBits {
    match bits {
        5 => serialport::DataBits::Five,
        6 => serialport::DataBits::Six,
        7 => serialport::DataBits::Seven,
        // Configuration rejects anything outside 5..=8, so eight is the fallback.
        _ => serialport::DataBits::Eight,
    }
}

/// The `serialport` parity for a configured parity.
fn parity(parity: Parity) -> serialport::Parity {
    match parity {
        Parity::None => serialport::Parity::None,
        Parity::Odd => serialport::Parity::Odd,
        Parity::Even => serialport::Parity::Even,
    }
}

/// The `serialport` stop bits for configured stop bits.
fn stop_bits(stop_bits: StopBits) -> serialport::StopBits {
    match stop_bits {
        StopBits::One => serialport::StopBits::One,
        StopBits::Two => serialport::StopBits::Two,
    }
}

/// The `serialport` flow control for a configured flow control.
fn flow_control(flow_control: FlowControl) -> serialport::FlowControl {
    match flow_control {
        FlowControl::None => serialport::FlowControl::None,
        FlowControl::Software => serialport::FlowControl::Software,
        FlowControl::Hardware => serialport::FlowControl::Hardware,
    }
}

#[cfg(test)]
mod tests {
    use super::{port_builder, SerialSettings, READ_TIMEOUT};

    #[test]
    fn a_channel_port_opens_with_dtr_asserted() {
        let settings = SerialSettings::default();
        let expected = serialport::new("COM7", settings.baud_rate)
            .data_bits(super::data_bits(settings.data_bits))
            .parity(super::parity(settings.parity))
            .stop_bits(super::stop_bits(settings.stop_bits))
            .flow_control(super::flow_control(settings.flow_control))
            .dtr_on_open(true)
            .timeout(READ_TIMEOUT);
        assert_eq!(port_builder("COM7", &settings), expected);
        assert_ne!(port_builder("COM7", &settings), expected.dtr_on_open(false),);
    }
}

/// In-memory ports for worker and manager tests.
///
/// The fake reproduces the properties the worker relies on: a read with no
/// queued bytes returns `Ok(0)` after a short wait, an open, read or write can
/// fail with an operator-facing message, an open can be held in flight on
/// purpose ([`FakeDevice::hold_open`]), and a dropped handle is counted so a
/// caller can check that a close acknowledgement follows fd closure.
#[cfg(test)]
pub(crate) mod testing {
    use std::collections::{HashMap, VecDeque};
    use std::io;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use super::{SerialBackend, SerialBackendFactory};
    use crate::channel::config::SerialSettings;

    /// How long a fake read waits before reporting "no data yet".
    const FAKE_READ_WAIT: Duration = Duration::from_millis(5);

    /// A set of fake ports, addressed by the OS port name the manager was given.
    #[derive(Debug, Default)]
    pub(crate) struct FakeBackends {
        devices: Mutex<HashMap<String, Arc<FakeDevice>>>,
    }

    impl FakeBackends {
        /// A factory with no port configured yet; ports appear on first use.
        pub(crate) fn new() -> Arc<Self> {
            Arc::new(Self::default())
        }

        /// The recorded behaviour of `port`, created on first use.
        pub(crate) fn device(&self, port: &str) -> Arc<FakeDevice> {
            let mut devices = self.devices.lock().expect("the fake device map");
            Arc::clone(
                devices
                    .entry(port.to_owned())
                    .or_insert_with(|| Arc::new(FakeDevice::default())),
            )
        }
    }

    impl SerialBackendFactory for FakeBackends {
        fn open(
            &self,
            port: &str,
            settings: &SerialSettings,
        ) -> Result<Box<dyn SerialBackend>, String> {
            let device = self.device(port);
            let mut state = device.state.lock().expect("the fake device state");
            // The count comes before the gate, so a test observes "the worker is
            // inside an open" through the counter it already has.
            state.open_calls += 1;
            state.last_settings = Some(*settings);
            while state.hold_open {
                state = device.ready.wait(state).expect("the fake open gate");
            }
            // Checked after the gate: a held open that was scripted to fail still
            // fails, and only once the test lets it through.
            if let Some(message) = &state.fail_open {
                return Err(message.clone());
            }
            drop(state);
            Ok(Box::new(FakeBackend { device }))
        }
    }

    /// One fake port's scripted behaviour and recorded use.
    #[derive(Debug, Default)]
    pub(crate) struct FakeDevice {
        state: Mutex<FakeState>,
        ready: Condvar,
    }

    #[derive(Debug, Default)]
    struct FakeState {
        fail_open: Option<String>,
        /// Whether opens block inside [`FakeBackends::open`] until released.
        hold_open: bool,
        reads: VecDeque<FakeRead>,
        fail_write: Option<String>,
        writes: Vec<Vec<u8>>,
        open_calls: usize,
        read_calls: usize,
        close_calls: usize,
        last_settings: Option<SerialSettings>,
    }

    #[derive(Debug)]
    enum FakeRead {
        Bytes(Vec<u8>),
        Error(String),
    }

    impl FakeDevice {
        /// Every open attempt of this port fails with `message`.
        pub(crate) fn fail_open(&self, message: &str) {
            self.state.lock().expect("the fake device state").fail_open = Some(message.to_owned());
        }

        /// Opens of this port succeed again.
        pub(crate) fn allow_open(&self) {
            self.state.lock().expect("the fake device state").fail_open = None;
        }

        /// Hold every further open of this port inside the factory.
        ///
        /// An open already blocked here stays blocked, and one that a test
        /// scripted to fail still fails once [`FakeDevice::release_open`] lets it
        /// through; `open_calls()` counts the attempt before the block.
        pub(crate) fn hold_open(&self) {
            self.state.lock().expect("the fake device state").hold_open = true;
        }

        /// Let held and further opens of this port proceed.
        pub(crate) fn release_open(&self) {
            self.state.lock().expect("the fake device state").hold_open = false;
            self.ready.notify_all();
        }

        /// Make the next read deliver `bytes`.
        pub(crate) fn queue(&self, bytes: &[u8]) {
            self.state
                .lock()
                .expect("the fake device state")
                .reads
                .push_back(FakeRead::Bytes(bytes.to_vec()));
            self.ready.notify_all();
        }

        /// Forget bytes that were queued while no handle was open.
        pub(crate) fn clear_reads(&self) {
            self.state
                .lock()
                .expect("the fake device state")
                .reads
                .clear();
        }

        /// Make the next read fail with `message`.
        pub(crate) fn queue_error(&self, message: &str) {
            self.state
                .lock()
                .expect("the fake device state")
                .reads
                .push_back(FakeRead::Error(message.to_owned()));
            self.ready.notify_all();
        }

        /// Writes fail with `message`.
        pub(crate) fn fail_write(&self, message: &str) {
            self.state.lock().expect("the fake device state").fail_write = Some(message.to_owned());
        }

        /// Writes succeed again.
        pub(crate) fn allow_write(&self) {
            self.state.lock().expect("the fake device state").fail_write = None;
        }

        /// How often the port was read since the factory opened it.
        pub(crate) fn read_calls(&self) -> usize {
            self.state.lock().expect("the fake device state").read_calls
        }

        /// How often the worker tried to open this port.
        pub(crate) fn open_calls(&self) -> usize {
            self.state.lock().expect("the fake device state").open_calls
        }

        /// How often an open handle of this port was dropped, i.e. its fd closed.
        pub(crate) fn close_calls(&self) -> usize {
            self.state
                .lock()
                .expect("the fake device state")
                .close_calls
        }

        /// The settings of the last open attempt.
        pub(crate) fn last_settings(&self) -> Option<SerialSettings> {
            self.state
                .lock()
                .expect("the fake device state")
                .last_settings
        }

        /// Every byte string written successfully.
        pub(crate) fn writes(&self) -> Vec<Vec<u8>> {
            self.state
                .lock()
                .expect("the fake device state")
                .writes
                .clone()
        }
    }

    /// One open fake port.
    struct FakeBackend {
        device: Arc<FakeDevice>,
    }

    impl Drop for FakeBackend {
        /// Records the handle going away, which is what closing the fd means to a
        /// caller waiting for a worker's close acknowledgement.
        fn drop(&mut self) {
            self.device
                .state
                .lock()
                .expect("the fake device state")
                .close_calls += 1;
        }
    }

    impl SerialBackend for FakeBackend {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let mut state = self.device.state.lock().expect("the fake device state");
            state.read_calls += 1;
            loop {
                match state.reads.pop_front() {
                    Some(FakeRead::Bytes(mut bytes)) => {
                        let take = bytes.len().min(buffer.len());
                        buffer[..take].copy_from_slice(&bytes[..take]);
                        if take < bytes.len() {
                            state
                                .reads
                                .push_front(FakeRead::Bytes(bytes.split_off(take)));
                        }
                        return Ok(take);
                    }
                    Some(FakeRead::Error(message)) => return Err(io::Error::other(message)),
                    None => {
                        let (guard, timeout) = self
                            .device
                            .ready
                            .wait_timeout(state, FAKE_READ_WAIT)
                            .expect("the fake device lock");
                        state = guard;
                        if timeout.timed_out() {
                            return Ok(0);
                        }
                    }
                }
            }
        }

        fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
            let mut state = self.device.state.lock().expect("the fake device state");
            if let Some(message) = &state.fail_write {
                return Err(io::Error::other(message.clone()));
            }
            state.writes.push(bytes.to_vec());
            Ok(())
        }
    }
}
