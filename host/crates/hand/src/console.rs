//! The Windows console calls an attachment needs, and the handler that gives the
//! mode back.
//!
//! An attachment holds stdin raw for its whole life so a key, a control byte or a
//! partial line reaches the channel as typed - the contract the Unix `termios` path
//! states. Windows expresses that as the console *input mode* of the process's own
//! stdin handle, so this module owns the three calls the mode needs: read it, write
//! it back, and install the control-event handler that writes it back when the
//! platform, rather than the user, ends the process. What the mode should *be* is not
//! here: it is the host-neutral arithmetic in `console_mode`, so the part with logic
//! in it is proven on every host and only the FFI is Windows-only.
//!
//! A console also raises events that no input mode bit can turn into channel data:
//! `Ctrl-Break`, logoff, shutdown, and a console that is closing. The control-event
//! handler therefore restores the mode the attachment found and then lets the
//! platform's own handling proceed. It cannot see the value that found the mode - it
//! runs on a thread the attachment does not own - which is why the mode to restore
//! lives in [`SAVED_MODE`] instead.
//!
//! This module is one of the workspace's four audited unsafe allowances, beside
//! `spawn::detached`, `tests/windows_console.rs` and the dev-only
//! `hand-test-support` crate. The separate console test creates its own
//! pseudo-console/process; the support crate only observes capture-pipe readiness,
//! and touches no console mode. `GetConsoleMode`, `SetConsoleMode` and
//! `SetConsoleCtrlHandler` remain this module's FFI; `unsafe_code` stays denied
//! outside the four audited sites.

use std::io;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Console::{
    GetConsoleMode, GetStdHandle, SetConsoleCtrlHandler, SetConsoleMode, CONSOLE_MODE,
    STD_INPUT_HANDLE,
};

/// The console mode found on entry, for the control-event handler to restore.
///
/// It lives here rather than in the `RawTerminal` value because the handler runs on
/// a thread that value never reaches. [`MODE_NOT_SAVED`] is the "no attachment has
/// saved anything" sentinel, so a handler installed by one attachment cannot restore
/// a mode that a later one has not stored yet.
static SAVED_MODE: AtomicU32 = AtomicU32::new(MODE_NOT_SAVED);

/// The sentinel that no console input mode can take: the documented input flags are
/// all below `0x0400`.
const MODE_NOT_SAVED: CONSOLE_MODE = CONSOLE_MODE::MAX;

/// Read stdin's console mode, or `None` when stdin is not a console.
///
/// The same answer `is_terminal` gives, and the reason it is asked here instead: the
/// mode that has to be restored is the one this call finds, so reading it twice could
/// restore something the attachment never changed.
pub(super) fn mode() -> Option<CONSOLE_MODE> {
    let mut mode: CONSOLE_MODE = 0;
    // SAFETY: the handle is the process's own standard input handle from
    // `std_input`, never closed or duplicated by this module, and `mode` is a live
    // out-parameter of the call. A failed call means stdin is not a console; the
    // out-parameter is then ignored rather than read.
    if unsafe { GetConsoleMode(std_input(), &mut mode) } == 0 {
        return None;
    }
    Some(mode)
}

/// Set stdin's console mode.
///
/// # Errors
/// Fails with the platform error when the console refuses the mode; the caller decides
/// whether that is a reason to refuse the attachment.
pub(super) fn set_mode(mode: CONSOLE_MODE) -> io::Result<()> {
    // SAFETY: `mode` is a plain `u32` copy with no pointer or lifetime in it, and the
    // handle is the process's own standard input handle, which this module neither
    // closes nor duplicates.
    if unsafe { SetConsoleMode(std_input(), mode) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Record the mode the control-event handler restores.
///
/// It is called after the mode is read and before it is changed, so an event that
/// arrives in between finds what the attachment found rather than a value it never
/// set.
pub(super) fn save_mode(mode: CONSOLE_MODE) {
    SAVED_MODE.store(mode, Ordering::SeqCst);
}

/// Install the control-event handler.
///
/// # Errors
/// Fails with the platform error when the handler cannot be registered.
pub(super) fn install_handler() -> io::Result<()> {
    register(true)
}

/// Remove the control-event handler.
///
/// # Errors
/// Fails with the platform error when the handler cannot be removed.
pub(super) fn remove_handler() -> io::Result<()> {
    register(false)
}

/// Add or remove [`on_control_event`], the one registration pointer of this module.
fn register(add: bool) -> io::Result<()> {
    // SAFETY: the handler is one `extern "system" fn` closing over nothing but the
    // static above, and it is registered and removed through this same function
    // pointer, so it can never outlive its registration or be called after its code
    // is gone. The handle it touches is taken inside the handler, not from here.
    if unsafe { SetConsoleCtrlHandler(Some(on_control_event), BOOL::from(add)) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Restore the console mode the attachment found, then let Windows carry on.
///
/// Returning `FALSE` leaves the event to the next handler in the chain - the
/// platform's own - so a `Ctrl-Break` still ends the process the way Windows ends it.
/// Returning `TRUE` would keep the attachment alive after the console asked it to
/// leave, which is not what a Unix signal does. Nothing is allocated and no lock is
/// taken, which is what a control handler is allowed to do.
unsafe extern "system" fn on_control_event(_event: u32) -> BOOL {
    let saved = SAVED_MODE.load(Ordering::SeqCst);
    if saved != MODE_NOT_SAVED {
        // SAFETY: `saved` is the plain `u32` copy stored before the attachment changed
        // the mode, and the handle is the process's own standard input handle, never
        // closed or duplicated by this module. A console that is already being
        // destroyed makes the call fail, and the mode is then discarded: no error can
        // reach a control handler's caller.
        let _ = unsafe { SetConsoleMode(std_input(), saved) };
    }
    0
}

/// The process's own standard input handle, as the console calls take it.
fn std_input() -> HANDLE {
    // SAFETY: `GetStdHandle` only hands back a handle the process already owns - its
    // own standard input - which this module never closes or duplicates, so no
    // ownership is taken here and the value stays valid for the life of the process.
    unsafe { GetStdHandle(STD_INPUT_HANDLE) }
}
