use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serialport::{DataBits, FlowControl, Parity, SerialPort, StopBits};

pub const BAUD_RATE: u32 = 115_200;
pub const DATA_BITS: DataBits = DataBits::Eight;
pub const PARITY: Parity = Parity::None;
pub const STOP_BITS: StopBits = StopBits::One;
pub const FLOW_CONTROL: FlowControl = FlowControl::None;

pub const READ_TIMEOUT: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub struct OpenError {
    path: PathBuf,
    source: serialport::Error,
}

impl OpenError {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "cannot open control port {}: {}",
            self.path.display(),
            self.source
        )
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

pub struct Port {
    inner: Box<dyn SerialPort>,
}

impl std::fmt::Debug for Port {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Port")
    }
}

impl Read for Port {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buffer)
    }
}

impl Write for Port {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.inner.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub fn open(path: impl AsRef<Path>) -> Result<Port, OpenError> {
    let path = path.as_ref();
    let port = serialport::new(path.as_os_str().to_string_lossy(), BAUD_RATE)
        .data_bits(DATA_BITS)
        .parity(PARITY)
        .stop_bits(STOP_BITS)
        .flow_control(FLOW_CONTROL)
        .dtr_on_open(true)
        .timeout(READ_TIMEOUT)
        .open()
        .map_err(|source| OpenError {
            path: path.to_path_buf(),
            source,
        })?;
    Ok(Port { inner: port })
}

#[cfg(test)]
mod tests {
    use super::{open, BAUD_RATE, DATA_BITS, FLOW_CONTROL, PARITY, STOP_BITS};
    use crate::link::DEFAULT_BUDGET;
    use serialport::{DataBits, FlowControl, Parity, StopBits};
    use std::time::Duration;

    /// The one seam that opens a port: the line settings it opens with, the
    /// exchange budget its read timeout takes, and the refusal a port that cannot
    /// be opened carries.
    #[test]
    fn the_port_opens_at_the_designed_settings_and_names_its_refusal() {
        for (case, holds) in [
            ("115200 baud", BAUD_RATE == 115_200),
            ("eight data bits", DATA_BITS == DataBits::Eight),
            ("no parity", PARITY == Parity::None),
            ("one stop bit", STOP_BITS == StopBits::One),
            ("no flow control", FLOW_CONTROL == FlowControl::None),
            (
                "one second budget",
                DEFAULT_BUDGET == Duration::from_secs(1),
            ),
            ("budget in milliseconds", DEFAULT_BUDGET.as_millis() == 1000),
        ] {
            assert!(holds, "case {case}: the designed value must hold");
        }

        let path = "/nonexistent/hand-control-link-test-port";
        let error = match open(path) {
            Ok(_) => panic!("case an unopenable port: a missing path cannot open"),
            Err(error) => error,
        };
        assert_eq!(
            error.path(),
            std::path::Path::new(path),
            "case an unopenable port: the refusal carries the path"
        );
        assert!(
            error.to_string().contains(path),
            "case an unopenable port: the message names the path"
        );
    }
}
