//! Readiness observation for the harness's own Windows pipe readers.
//!
//! `PeekNamedPipe` is the only way to ask a pipe how many bytes are readable
//! without starting a blocking reader. It observes the caller's reader and takes
//! no process identity.

#![allow(unsafe_code)]

use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle};

/// Observe a pipe without starting a blocking reader or transferring its handle.
///
/// `None` means no bytes yet; `Some(0)` means broken-pipe EOF. The caller must
/// exclusively own the reader and read no more than the returned available count.
///
/// # Errors
/// Returns invalid-handle/pipe errors rather than claiming capture completion.
pub fn pipe_available(handle: BorrowedHandle<'_>) -> io::Result<Option<usize>> {
    use windows_sys::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED};
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;
    let mut available = 0;
    let ok = unsafe {
        PeekNamedPipe(
            handle.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut available,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        let error = io::Error::last_os_error();
        if matches!(error.raw_os_error(), Some(code) if code == ERROR_BROKEN_PIPE as i32 || code == ERROR_PIPE_NOT_CONNECTED as i32)
        {
            return Ok(Some(0));
        }
        return Err(error);
    }
    Ok((available != 0).then_some(available as usize))
}
