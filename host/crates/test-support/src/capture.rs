//! Readiness-based pipe capture; there are no blocking reader threads to join.
//!
//! The harness owns the sole reader of each captured stream and observes it with a
//! zero-timeout readiness probe, so a writer that outlives the command cannot block
//! the harness. Windows readiness lives in `capture/windows.rs`; Unix sets the owned reader
//! nonblocking instead.

use std::io::{self, Read};

#[cfg(windows)]
mod windows;

/// Read currently available bytes, without waiting for a writer or EOF.
///
/// `None` means pending and `Some(0)` means EOF. The caller owns the sole reader.
/// # Errors
/// Propagates readiness/read errors; a capture failure is never normal completion.
#[cfg(windows)]
pub fn read_available<R: Read + std::os::windows::io::AsHandle>(
    reader: &mut R,
    bytes: &mut [u8],
) -> io::Result<Option<usize>> {
    match windows::pipe_available(reader.as_handle())? {
        None => Ok(None),
        Some(0) => Ok(Some(0)),
        Some(available) => {
            let count = available.min(bytes.len());
            reader.read(&mut bytes[..count]).map(Some)
        }
    }
}

/// Read currently available bytes, without waiting for a writer or EOF.
///
/// `None` means pending and `Some(0)` means EOF. Sets the owned reader nonblocking.
/// # Errors
/// Propagates descriptor/read errors rather than interpreting them as EOF.
#[cfg(unix)]
pub fn read_available<R: Read + std::os::fd::AsRawFd>(
    reader: &mut R,
    bytes: &mut [u8],
) -> io::Result<Option<usize>> {
    use nix::fcntl::{fcntl, FcntlArg, OFlag};
    let flags = fcntl(reader.as_raw_fd(), FcntlArg::F_GETFL).map_err(io::Error::other)?;
    fcntl(
        reader.as_raw_fd(),
        FcntlArg::F_SETFL(OFlag::from_bits_truncate(flags) | OFlag::O_NONBLOCK),
    )
    .map_err(io::Error::other)?;
    match reader.read(bytes) {
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
        result => result.map(Some),
    }
}
