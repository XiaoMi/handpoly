//! The console input mode an attachment holds, as arithmetic over `u32` bits.
//!
//! The console calls that read and write a mode are FFI and live in the
//! Windows-only `console` module. What the mode should *be* is not FFI, so it lives
//! here over plain `u32` flags, with no `cfg` on the logic and no dependency: every
//! host compiles and tests the arithmetic, and `console` keeps the console calls and
//! the conversion to `CONSOLE_MODE`.
//!
//! The constants mirror `windows-sys`'s `ENABLE_*` input flags by value. Naming them
//! here rather than importing them is what keeps this module dependency-free and
//! testable on a host where `windows-sys` does not build.
//!
//! The module is compiled everywhere but consumed only by the Windows-only `console`
//! module, so a non-Windows build has no user for any item below. Gating the module
//! instead would put its tests behind `cfg(windows)` and prove the arithmetic on one
//! host only, so it stays compiled everywhere and is allowed to be dead where nothing
//! consumes it - the workspace denies warnings, which is why the allowance has to be
//! stated at all.

#![cfg_attr(not(windows), allow(dead_code))]

/// The console echoes typed characters back into its window.
const ENABLE_ECHO_INPUT: u32 = 0x0004;

/// A read returns only once Enter is pressed.
const ENABLE_LINE_INPUT: u32 = 0x0002;

/// `Ctrl-C` becomes a console control event instead of the byte `0x03`.
const ENABLE_PROCESSED_INPUT: u32 = 0x0001;

/// A mouse selection in the window enters mark-and-select mode and freezes input.
const ENABLE_QUICK_EDIT_MODE: u32 = 0x0040;

/// The documented prerequisite for clearing [`ENABLE_QUICK_EDIT_MODE`].
const ENABLE_EXTENDED_FLAGS: u32 = 0x0080;

/// Keys arrive as the escape sequences a terminal sends, not as scancode pairs.
const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x0200;

/// The console input mode an attachment holds, computed from `original`.
///
/// Echo, line input, processed input and quick edit are cleared: the console stops
/// drawing the user's keystrokes, a read returns as soon as one character is
/// available, `Ctrl-C` arrives as `0x03` instead of becoming a console event, and a
/// click in the window cannot freeze input in mark-and-select mode. Extended flags
/// is set because clearing quick edit has no effect without it, and virtual terminal
/// input is requested so a key a terminal sends as an escape sequence arrives as
/// that sequence.
///
/// Every other bit is left as `original` had it, including an already-set virtual
/// terminal input: the mode is restored verbatim, so what the attachment does not
/// need to change it does not touch.
pub(crate) fn raw_mode(original: u32) -> u32 {
    let cleared =
        ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT | ENABLE_QUICK_EDIT_MODE;
    (original & !cleared) | ENABLE_EXTENDED_FLAGS | ENABLE_VIRTUAL_TERMINAL_INPUT
}

/// [`raw_mode`] without the virtual-terminal-input request.
///
/// Some consoles and redirections refuse that flag. An attachment whose keys arrive
/// as scancode pairs still forwards what is typed, so it is worth more than no
/// attachment at all; the caller retries with this mode when the first set is
/// refused.
pub(crate) fn raw_mode_without_virtual_terminal_input(original: u32) -> u32 {
    raw_mode(original) & !ENABLE_VIRTUAL_TERMINAL_INPUT
}

#[cfg(test)]
mod tests {
    use super::{raw_mode, raw_mode_without_virtual_terminal_input};

    /// Input flags the attachment leaves alone, spelled literally so the test does
    /// not lean on the constants it is checking.
    const WINDOW_INPUT: u32 = 0x0008;
    const INSERT_MODE: u32 = 0x0020;

    /// The four flags that make a console a line editor are cleared, so a keystroke
    /// is data and `Ctrl-C` is a byte rather than an event; extended flags and
    /// virtual terminal input are requested, and every other bit - including one
    /// this project never names, and a virtual terminal input the caller already
    /// had - survives untouched.
    #[test]
    fn raw_mode_clears_the_editor_flags_and_keeps_every_other_bit() {
        let editor = 0x0004 | 0x0002 | 0x0001 | 0x0040;
        let cases: [(&str, u32, u32); 4] = [
            (
                "the four line-editor flags",
                editor,
                (editor & !(0x0004 | 0x0002 | 0x0001 | 0x0040)) | 0x0080 | 0x0200,
            ),
            ("a console with no input flags at all", 0, 0x0080 | 0x0200),
            (
                "a bit this project never names",
                WINDOW_INPUT | INSERT_MODE | 0x4000_0000,
                WINDOW_INPUT | INSERT_MODE | 0x4000_0000 | 0x0080 | 0x0200,
            ),
            (
                "a virtual terminal input the caller already had",
                WINDOW_INPUT | 0x0200,
                WINDOW_INPUT | 0x0200 | 0x0080,
            ),
        ];
        for (case, original, expected) in cases {
            let mode = raw_mode(original);
            assert_eq!(
                mode, expected,
                "{case}: only the attachment's own flags may change: {mode:#x}"
            );
        }

        // The four editor flags are cleared, whatever the original had.
        let mode = raw_mode(editor);
        for (name, flag) in [
            ("echo", 0x0004),
            ("line input", 0x0002),
            ("processed input", 0x0001),
            ("quick edit", 0x0040),
        ] {
            assert_eq!(mode & flag, 0, "{name} must be cleared: {mode:#x}");
        }

        // Extended flags is set - without it clearing quick edit has no effect -
        // and virtual terminal input is requested so keys arrive as escape
        // sequences.
        let mode = raw_mode(0);
        assert_eq!(
            mode & 0x0080,
            0x0080,
            "extended flags carries the quick-edit clear: {mode:#x}"
        );
        assert_eq!(
            mode & 0x0200,
            0x0200,
            "virtual terminal input is what makes a key its escape sequence: {mode:#x}"
        );
    }

    /// The fallback asks for the same mode minus the one flag a console may refuse,
    /// and still leaves the caller's own bits alone.
    #[test]
    fn raw_mode_without_virtual_terminal_input_drops_only_that_request() {
        let original = 0x0004 | WINDOW_INPUT;
        let fallback = raw_mode_without_virtual_terminal_input(original);
        assert_eq!(
            fallback,
            WINDOW_INPUT | 0x0080,
            "the fallback keeps the console usable without VT keys"
        );
        assert_eq!(
            fallback & 0x0200,
            0,
            "the refused request is the one thing the fallback drops: {fallback:#x}"
        );
    }
}
