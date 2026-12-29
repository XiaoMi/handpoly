//! The manual contract `windows_skill.rs` pins (design D4).
//!
//! `windows_skill.rs` drives `--skill` on Windows with the phrases and the
//! collapse-and-search helpers here and its own platform-only assertions.

/// The product-binding facts the rewritten manual must state; whitespace is
/// collapsed on both sides so a line wrap cannot hide a stated fact.
pub const BINDING_PHRASES: &[&str] = &[
    PLACEHOLDER_REFUSAL,
    "defaults to `.hand/plugin.json`",
    "writes no local binding file",
    "selects a board only by its enumerated 16-digit `hw_id`",
    "bench's only board",
    "reported under that document's `model`",
    "in the `dut` member",
    "only if its `model` pairs with the published one",
    "reports `source: local`",
    "Only a local document that is absent",
    "reports `source: board`",
    "whose `model` differs is refused",
    "never falls back",
    "directory the command runs from",
    "are no longer read",
    "no host-side channel settings command",
    "A target's `channel` is optional",
    "needs no Hand UART",
    "no CH344",
    "declares no serial port and no baud rate",
    "no fabricated `serial:` entry",
    "sends no target UART traffic",
    "says nothing about the programmer's transport",
    "keeps the owning board's lease for the whole run, through the `declared power hooks` and the programmer, and releases it once at the end",
    "`{port}` or `{baud_rate}`",
    "JSON reports `channel` and `port` as `null`; text prints `-`",
    "selected target's `pre_download` and `post_download`",
    "omitted hook always skips",
    "defines a conventional function",
    "only by naming the same function",
    "explicit host `<IMAGE>`",
    "settles it before any hook or the programmer runs",
];

/// Spellings the rewritten manual must not revive.
pub const BINDING_ABSENCES: &[&str] = &[
    "--dut",
    "--alias",
    "channel set ",
    "configured alias",
    "no such local document matches",
];

/// The placeholder refusal as one anchored sentence, so the image paragraphs'
/// own "before any hook or the programmer" wording cannot satisfy it.
pub const PLACEHOLDER_REFUSAL: &str = "A document that renders `{port}` or \
    `{baud_rate}` for a target without a channel is refused as `config-invalid` \
    before any hook or the programmer";

/// The call-arguments facts the manual must state: the `[ARGS]...` signature,
/// the frozen scalar ladder, the `--` separator and the per-shell quoting table
/// for explicit string literals.
pub const CALL_ARG_PHRASES: &[&str] = &[
    "`hand call <FUNCTION> [ARGS]... [--device <DEVICE>] [--json]`",
    "classified by a frozen ladder before any daemon is contacted",
    "`true` or `True` is boolean `true`",
    "`false` or `False` is boolean `false`",
    "`null` or `None` is `null`",
    "A leading `\"` is one JSON string literal",
    "`\"100\"` is the string `100`",
    "`0x` followed by 1 to 16 hex digits that fit a signed 64-bit integer",
    "`0x10` is 16",
    "`007`, `05B8FFD649769855` and `0X10` are strings",
    "A JSON integer without a leading zero that fits a signed 64-bit integer",
    "`+5`, `1_000`, `0b10`",
    "A finite JSON float with a fractional or exponent part",
    "`.5`, `1.`, `1e400`, `nan` and `inf` are strings",
    "Everything else is a string verbatim",
    "`dfu`, `mode=dfu`, `AT+CSQ`",
    "Negative decimal numbers (`-5`, `-0.25`) need no `--`",
    "unknown flags (`--foo`, `-x`) are still rejected with exit status `2`",
    "`--` stops flag parsing",
    "Keyword arguments (`key=value`) are deferred",
    "renders the arguments into Python literals",
    "bash, zsh",
    "PowerShell 7.3+",
    "Windows PowerShell 5.1",
    "cmd.exe",
    "hand call set_gain '\"1.2\"'",
    "hand call set_gain \"\\\"1.2\\\"\"",
];

pub fn states(manual: &str, phrase: &str) -> bool {
    let collapse = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapse(manual).contains(&collapse(phrase))
}

/// A forbidden spelling, matched across line breaks; a needle that ends in a
/// space keeps it, so `channel set ` is not satisfied by `channel settings`.
pub fn states_forbidden(manual: &str, absent: &str) -> bool {
    let collapse = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut needle = collapse(absent);
    if absent.ends_with(' ') {
        needle.push(' ');
    }
    collapse(manual).contains(&needle)
}

/// The guards themselves: the anchored refusal cannot be faked by the image
/// paragraphs, a wrapped absence is still found, and `channel settings` prose
/// is not mistaken for the removed `channel set` command.
pub fn binding_guards_resist_decoys() {
    let images = "The host validates the image after the lend but settles it before \
        any hook or the programmer runs; a failure there still gives the lease \
        back exactly once. A board source requires an explicit host `<IMAGE>`, \
        and omitting the image fails before any hook or the programmer.";
    let weakened = format!(
        "{images}\n\n`config-invalid` before the child starts, because there is no \
         value to put there."
    );
    assert!(
        !states(&weakened, PLACEHOLDER_REFUSAL),
        "the image paragraphs must not satisfy the placeholder refusal"
    );
    assert!(
        states(&weakened, "before any hook or the programmer"),
        "the generic wording is exactly what the image paragraphs do satisfy"
    );
    let anchored =
        format!("{images}\n\n{PLACEHOLDER_REFUSAL}, because there is no value to put there.");
    assert!(
        states(&anchored, PLACEHOLDER_REFUSAL),
        "the anchored placeholder refusal must be recognised"
    );
    assert!(
        states_forbidden(
            "hand channel\nset --device 05B8FFD649769855",
            "channel set "
        ),
        "a wrapped `channel set` must still be refused"
    );
    assert!(
        states_forbidden(
            "there is no such local\ndocument matches the published one",
            "no such local document matches"
        ),
        "a wrapped absence spelling must still be refused"
    );
    assert!(
        !states_forbidden(
            "edited in the product document; channel settings are not a command",
            "channel set "
        ),
        "`channel settings` prose must stay allowed"
    );
}
