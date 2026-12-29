//! The declared facts of one product document, as `channel.lend` returns them.
//!
//! A plugin document describes one product: the `model` that pairs it with a
//! board, the channel entries every bench of that product shares, and the
//! `download` block a download command runs. A lease is granted for one board and
//! one download run, so its answer carries the block and the entries of the
//! document the request resolved - both ends read one shape instead of the caller
//! re-parsing JSON with rules of its own.
//!
//! These are declared settings, not loaded files: an `image` is a path resolved
//! against its document's directory and is never read here, and a hook name is not
//! resolved in any script. Unknown members are ignored on decode, exactly as the
//! document loader ignores members this version does not implement; the loader
//! screens a document before any of these values exist.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Parity a serial port opens with, as a channel entry declares it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Parity {
    /// No parity bit.
    #[default]
    None,
    /// Odd parity.
    Odd,
    /// Even parity.
    Even,
}

/// Flow control a serial port opens with, as a channel entry declares it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowControl {
    /// No flow control.
    #[default]
    None,
    /// XON/XOFF flow control.
    Software,
    /// RTS/CTS flow control.
    Hardware,
}

impl FlowControl {
    /// The wire string, identical to what `serde` produces.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            FlowControl::None => "none",
            FlowControl::Software => "software",
            FlowControl::Hardware => "hardware",
        }
    }
}

/// One declared channel entry, exactly as the document carries it.
///
/// Every member but `channel` is optional, so an entry that declares one setting
/// leaves the rest to the built-in defaults. Nothing here is validated: the
/// document loader judges a `channel` spelling, an alias and every numeric range
/// before a value reaches this shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelEntryFile {
    /// Canonical channel this entry configures.
    pub channel: String,
    /// Alias this channel resolves under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// Baud rate, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baud_rate: Option<u32>,
    /// Data bits, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_bits: Option<u8>,
    /// Parity, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parity: Option<Parity>,
    /// Stop bits, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_bits: Option<u8>,
    /// Flow control, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_control: Option<FlowControl>,
    /// Line ending a text send appends, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_ending: Option<String>,
    /// Ring capacity in bytes, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer_bytes: Option<u64>,
}

/// The `download` block one product document declares.
///
/// The block declares `targets`, a non-empty array of complete [`Target`]s: that
/// is the only shape, every element is named, and nothing is inherited from the
/// block's own level. The loader, not this type, enforces both rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    /// The declared targets in document order, never empty once validated.
    pub targets: Vec<Target>,
}

/// Bytes at the end of a stream that a target's `success` evidence is sought in.
///
/// The rule a run enforces is "the programmer finished saying this", not "the
/// programmer once said this": a tool that prints its verdict and then keeps
/// printing progress or errors must not count as successful. Evidence longer than
/// this window can never be carried in it, so both the loader and the command refuse
/// such a text rather than accept a declaration no run could match.
pub const EVIDENCE_TAIL_BYTES: usize = 1024;

/// The output a target's programmer must show for a run to count as a success.
///
/// A run's outcome is the conjunction of two facts: the programmer exited `0`, and
/// each declared stream carries its evidence in the tail of its captured output.
/// `None` for a stream means that stream is not consulted.
///
/// A substring of the tail, not a pattern: the evidence is the sentence a tool
/// prints when the operation it was asked to perform happened. The loader, not this
/// type, enforces that at least one member is declared and that neither is blank.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuccessEvidence {
    /// Text the programmer's stdout MUST carry in its last 1 KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout: Option<String>,
    /// Text the programmer's stderr MUST carry in its last 1 KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr: Option<String>,
}

/// One complete, named download a `download` block declares.
///
/// A target is complete on its own: no member is inherited from the block's own
/// level, and its name is required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// The target's name, matched exactly and case-sensitively.
    pub name: String,
    /// The channel the programmer talks over: `serial:0` through `serial:3`,
    /// `swd:0`, or one alias exactly one entry of the document's `channels`
    /// declares. `None` means the target uses no HAND UART - it programs over its
    /// own interface, so no port or baud rate exists to render.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The argv template, used verbatim: no shell and no splitting.
    pub command: Vec<String>,
    /// The image, resolved against the document's directory and never read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<PathBuf>,
    /// The function to call before the download, as declared and unresolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_download: Option<String>,
    /// The function to call after the download, as declared and unresolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_download: Option<String>,
    /// The output the programmer must show for this target's run to count as a
    /// success. `None` leaves the exit status the only fact that decides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<SuccessEvidence>,
}
