//! The board's MicroPython REPL: one raw-mode turn per call or warm-up.
//!
//! MicroPython's raw REPL is the only place a plugin script executes, and it is
//! reachable from the host on the control session's `repl:0` stream. A turn
//! enters the raw mode once. A turn that delivers a script first soft-resets
//! the VM - one empty `Ctrl-D` and the raw prompt the reset prints - then
//! delivers the script and then calls `<FUNCTION>()`; a warm-up's turn is a
//! call's delivery half alone, so it resets, sends the script and stops there. A
//! turn that delivers nothing, because the held digest already matches its
//! bytes, sends no `Ctrl-D` at all, so the VM keeps the globals the earlier
//! delivery built. Each exchange is `OK<stdout>\x04<stderr>\x04`, so what
//! printed and what it raised never merge: an empty stderr is the success signal
//! and a non-empty one is a raise.
//!
//! Four bounds keep a silent or runaway board from holding the session: entering
//! the raw mode, the soft reset's handshake and leaving the mode each get one
//! second, and the exchanges share one fixed budget measured from the first bytes
//! written to the last delimiter of the final reply. The handshake is outside that
//! budget, so a delivery's worst case is 1 + 1 + 5 + 1 s. On expiry the board is
//! interrupted with `Ctrl-C` and the reply is drained for a fixed grace, so the
//! next call starts on a clean stream; the drain is cleanup, not a second budget.
//!
//! The script's bytes travel exactly as stored - no re-encoding, no wrapping, no
//! appended newline. A delivery's globals therefore survive into the call, which
//! is what lets a call skip a script already delivered.
//!
//! [`ReplBackend`] is the seam a call or a warm-up uses: production runs the
//! framing inline on a control-session turn over [`ReplTransport`], and tests
//! drive the same framing over a scripted transport.

use std::fmt;
use std::time::{Duration, Instant};

use hand_contracts::{render_call_expression, CallArg};

/// The stream number the `repl:0` channel travels: the control endpoint's
/// stream `0`, which no other table entry names.
pub const REPL_STREAM: u16 = 0;

/// The budget one turn's exchanges share, from its first bytes to the last
/// delimiter of the final reply.
pub const CALL_BUDGET: Duration = Duration::from_secs(5);

/// How long reaching the raw prompt may take.
pub const ENTER_BOUND: Duration = Duration::from_secs(1);

/// How long the soft reset's handshake may take: writing the empty `Ctrl-D` and
/// reading the raw prompt it answers with.
///
/// It is outside [`CALL_BUDGET`], so a silent board is an offline stream rather
/// than a budget that expired.
pub const RESET_BOUND: Duration = Duration::from_secs(1);

/// How long leaving the raw mode and draining an interrupted reply may each
/// take.
pub const LEAVE_BOUND: Duration = Duration::from_secs(1);

/// The most of one reply half a turn keeps.
pub const CAPTURE_CAP: usize = 1024 * 1024;

/// The line rate a `uart` stream opens at; the REPL stream reports the same
/// transport and applies none of it.
pub const BAUD_RATE: u32 = 115_200;

/// The host writes this to enter the raw mode.
const CTRL_A: u8 = 0x01;

/// The host writes this to leave the raw mode.
const CTRL_B: u8 = 0x02;

/// The host writes this to interrupt a script that outlived its budget.
const CTRL_C: u8 = 0x03;

/// The host writes this after the script bytes to start execution.
const CTRL_D: u8 = 0x04;

/// The delimiter that closes each half of a raw reply, and ends an executed
/// buffer.
const DELIMITER: u8 = 0x04;

/// The raw prompt the board prints once it is in the raw mode. It is the last
/// byte of the banner and the only one both spellings share.
const RAW_PROMPT: &[u8] = b">";

/// The device's acknowledgement that the script buffer was received; it is not
/// the script's output.
const ACK: &[u8] = b"OK";

/// The friendly prompt, which a call settles the board back onto.
const FRIENDLY_PROMPT: &[u8] = b">>> ";

/// How long one read of the stream waits before the loop looks at its deadline.
const READ_POLL: Duration = Duration::from_millis(10);

/// How many bytes one `stream.write` request carries.
const WRITE_CHUNK: usize = 4096;

/// How long a refused-take retry waits before offering the remainder again.
const WRITE_RETRY: Duration = Duration::from_millis(1);

/// What one exchange produced.
///
/// `stdout` and `stderr` are the reply's two halves as bytes; decoding belongs to
/// the caller that renders them. Both are cut at [`CAPTURE_CAP`], and each cut is
/// reported beside the half it shortened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplReply {
    /// What the exchange printed, up to the cap.
    pub stdout: Vec<u8>,
    /// Whether the cap cut `stdout`.
    pub truncated: bool,
    /// What the exchange raised, up to the cap. Empty means it succeeded.
    pub stderr: Vec<u8>,
    /// Whether the cap cut `stderr`.
    pub stderr_truncated: bool,
}

/// What one call's turn produced.
///
/// A turn with no delivery has one exchange: the call. A turn that delivered has
/// two, and its reply is the call's; when the delivery raised, the call expression
/// was never sent and `reply` carries the delivery's traceback instead.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallReply {
    /// Whether the script was delivered during this turn.
    pub injected: bool,
    /// Whether a delivered script raised, so no call expression followed.
    pub delivery_failed: bool,
    /// The reply that decided the turn.
    pub reply: ReplReply,
}

/// Why one exchange answered no reply.
///
/// The three spellings are the design's own decision: an expired budget outranks
/// whatever the drained reply holds; a refused or delimiter-less exchange over a
/// living link drops the exchange state but keeps the session; a lost control
/// link is the session's own loss and drops the session with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplError {
    /// The exchange ended before both delimiters while its budget remained, or
    /// the board refused a stream request: no raw prompt within its bound, or a
    /// refused write. The exchange state is not the board any more, so the
    /// caller drops it and keeps the session.
    Offline(String),
    /// The control session or its stream was lost mid-turn. The whole session
    /// dies with it.
    Lost(String),
    /// The turn outlived its budget. The interruption and the drain happened;
    /// whatever they read is not reported, because the budget decided the call.
    /// `delivered` says whether a script delivery had already succeeded before
    /// the expiry, so the session can keep that delivery's digest when the call
    /// was the exchange that timed out.
    Expired {
        /// Whether the script had been delivered successfully before expiry.
        delivered: bool,
    },
}

impl fmt::Display for ReplError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplError::Offline(detail) | ReplError::Lost(detail) => formatter.write_str(detail),
            ReplError::Expired { .. } => {
                formatter.write_str("the call outlived its execution budget")
            }
        }
    }
}

impl std::error::Error for ReplError {}

/// Why one byte step of the stream failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// The board refused the request, so the link itself still works.
    Refused(String),
    /// The control session or its stream was lost and cannot be reused.
    Lost(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransportError::Refused(detail) | TransportError::Lost(detail) => {
                formatter.write_str(detail)
            }
        }
    }
}

impl std::error::Error for TransportError {}

/// The byte transport one turn's framing runs over.
pub trait ReplTransport: Send {
    /// Offer `data` to the `repl:0` stream and answer how many bytes the board
    /// took.
    ///
    /// # Errors
    /// [`TransportError::Refused`] when the board refused the stream write and
    /// [`TransportError::Lost`] when the control session failed.
    fn write(&mut self, data: &[u8]) -> Result<u32, TransportError>;

    /// Wait up to `bound` for bytes the board sent and answer what arrived;
    /// `Ok(empty)` means the bound passed quietly.
    ///
    /// # Errors
    /// [`TransportError::Lost`] when the control session failed or ended.
    fn pump(&mut self, bound: Duration) -> Result<Vec<u8>, TransportError>;
}

/// One open REPL, as a call or a warm-up uses it.
pub trait ReplBackend: Send {
    /// Deliver `script` when it is due, then call `function` with `args` on the
    /// board, bounded by one `budget`.
    ///
    /// `Some(bytes)` starts the turn with one soft reset - an empty `Ctrl-D` and
    /// the raw prompt it answers with - then writes the script exactly as given,
    /// between the raw-mode delimiters, and sends the call only when that delivery
    /// answered with an empty stderr. `None` resets nothing and sends only the
    /// rendered `<FUNCTION>(<ARGS>)` expression, so the VM keeps what the delivery
    /// before it built. The arguments travel as the Python literals the contracts
    /// render, never as the caller's raw text.
    ///
    /// # Errors
    /// [`ReplError::Offline`] when the soft reset answered no raw prompt, an
    /// exchange ended before both delimiters or the board refused a request,
    /// [`ReplError::Lost`] when the transport was lost mid-turn, and
    /// [`ReplError::Expired`] when the turn outlived `budget` and was
    /// interrupted; its `delivered` flag reports whether a script delivery had
    /// already succeeded.
    fn call(
        &mut self,
        transport: &mut dyn ReplTransport,
        script: Option<&[u8]>,
        function: &str,
        args: &[CallArg],
        budget: Duration,
    ) -> Result<CallReply, ReplError>;

    /// Deliver `script` on its own, bounded by one `budget`, and call nothing.
    ///
    /// This is a call's delivery half as a turn of its own: the turn starts with
    /// the same soft reset a call's delivery does, then the script travels between
    /// the raw-mode delimiters, no `<FUNCTION>()` and no function name is sent,
    /// and the reply is classified exactly as [`ReplBackend::call`] classifies its
    /// delivery - an empty `stderr` inside the budget is a clean delivery, a
    /// non-empty one is what the script raised.
    ///
    /// # Errors
    /// [`ReplError::Offline`] when the soft reset answered no raw prompt, the
    /// exchange ended before both delimiters or the board refused a request,
    /// [`ReplError::Lost`] when the transport was lost mid-turn, and
    /// [`ReplError::Expired`] when the delivery outlived `budget` and was
    /// interrupted.
    fn deliver(
        &mut self,
        transport: &mut dyn ReplTransport,
        script: &[u8],
        budget: Duration,
    ) -> Result<ReplReply, ReplError>;
}

/// Opens one board's REPL backend.
///
/// Production implements it over the control session; tests implement it over a
/// scripted session, so turns are proven without hardware.
pub trait ReplBackendFactory: Send + Sync {
    /// Open the REPL backend for the session on `port`.
    ///
    /// # Errors
    /// The operator-facing reason the backend could not be opened.
    fn open(&self, port: &str) -> Result<Box<dyn ReplBackend>, String>;
}

/// The session-backed backend: the raw-REPL framing runs inline on the turn.
#[derive(Debug, Default, Clone, Copy)]
pub struct SessionRepl;

impl ReplBackend for SessionRepl {
    fn call(
        &mut self,
        transport: &mut dyn ReplTransport,
        script: Option<&[u8]>,
        function: &str,
        args: &[CallArg],
        budget: Duration,
    ) -> Result<CallReply, ReplError> {
        Framed::new(transport).turn(script, function, args, budget)
    }

    fn deliver(
        &mut self,
        transport: &mut dyn ReplTransport,
        script: &[u8],
        budget: Duration,
    ) -> Result<ReplReply, ReplError> {
        Framed::new(transport).delivery_turn(script, budget)
    }
}

/// The production factory: one stateless session backend per control session.
#[derive(Debug, Default, Clone, Copy)]
pub struct SessionReplFactory;

impl ReplBackendFactory for SessionReplFactory {
    fn open(&self, _port: &str) -> Result<Box<dyn ReplBackend>, String> {
        Ok(Box::new(SessionRepl))
    }
}

/// Why one transport step failed.
enum Step {
    /// The step's deadline passed before the transport accepted the write.
    Deadline,
    /// The board refused the request; the link itself still works.
    Refused(String),
    /// The control session or its stream was lost.
    Lost(String),
}

impl Step {
    fn offline(self, what: &str) -> ReplError {
        let detail = match &self {
            Step::Deadline => format!("{what} before the deadline"),
            Step::Refused(detail) | Step::Lost(detail) => detail.clone(),
        };
        match self {
            Step::Lost(_) => ReplError::Lost(detail),
            _ => ReplError::Offline(detail),
        }
    }
}

/// The raw-REPL framing over one byte transport.
///
/// The framing is one type over [`ReplTransport`], so the control-session
/// transport and a scripted transport execute exactly the same steps in the same
/// order.
struct Framed<'a> {
    transport: &'a mut dyn ReplTransport,
    /// Bytes the transport already delivered and the framing has not consumed.
    chunk: Vec<u8>,
    /// How far into `chunk` the framing has read.
    at: usize,
}

/// What ended one read of the reply stream.
enum Progress {
    /// The needle arrived and was consumed.
    Reached,
    /// The deadline passed first.
    Expired,
    /// The transport refused or was lost: the handle cannot be used again.
    Closed(Step),
}

impl<'a> Framed<'a> {
    /// One exchange framing over `transport`.
    fn new(transport: &'a mut dyn ReplTransport) -> Self {
        Self {
            transport,
            chunk: Vec::new(),
            at: 0,
        }
    }

    /// Write every byte in chunks, retrying the remainder until `deadline`.
    fn write_all(&mut self, bytes: &[u8], deadline: Instant) -> Result<(), Step> {
        let mut offset = 0;
        while offset < bytes.len() {
            if Instant::now() >= deadline {
                return Err(Step::Deadline);
            }
            let end = (offset + WRITE_CHUNK).min(bytes.len());
            let chunk = &bytes[offset..end];
            match self.transport.write(chunk) {
                Ok(0) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(Step::Deadline);
                    }
                    std::thread::sleep(WRITE_RETRY.min(remaining));
                }
                Ok(accepted) => {
                    let accepted = accepted as usize;
                    if accepted > chunk.len() {
                        return Err(Step::Refused(format!(
                            "the repl:0 stream accepted {accepted} bytes for a {}-byte write",
                            chunk.len()
                        )));
                    }
                    offset += accepted;
                }
                Err(error) => {
                    return Err(match error {
                        TransportError::Refused(detail) => Step::Refused(detail),
                        TransportError::Lost(detail) => Step::Lost(detail),
                    })
                }
            }
        }
        Ok(())
    }

    /// The next byte the board sent, or `None` when `deadline` passed first.
    ///
    /// A quiet stream is not a failure: the deadline decides whether the step
    /// outlived its deadline.
    fn next_byte(&mut self, deadline: Instant) -> Result<Option<u8>, Step> {
        loop {
            if self.at < self.chunk.len() {
                let byte = self.chunk[self.at];
                self.at += 1;
                return Ok(Some(byte));
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            let wait = deadline.saturating_duration_since(now).min(READ_POLL);
            let started = Instant::now();
            match self.transport.pump(wait) {
                Ok(bytes) if !bytes.is_empty() => {
                    self.chunk = bytes;
                    self.at = 1;
                    return Ok(Some(self.chunk[0]));
                }
                Ok(_) => {
                    let elapsed = started.elapsed();
                    if elapsed < READ_POLL {
                        let pause = READ_POLL
                            .saturating_sub(elapsed)
                            .min(deadline.saturating_duration_since(Instant::now()));
                        if !pause.is_zero() {
                            std::thread::sleep(pause);
                        }
                    }
                }
                Err(TransportError::Lost(detail)) => return Err(Step::Lost(detail)),
                Err(TransportError::Refused(detail)) => return Err(Step::Refused(detail)),
            }
        }
    }

    /// Read until `needle`, appending every other byte to `sink`.
    ///
    /// `sink` is the reply half being captured, so it is only paired with a
    /// one-byte needle; the multi-byte needles are the device's own prompts, whose
    /// preceding bytes are echo or noise rather than output.
    fn read_until(
        &mut self,
        needle: &[u8],
        deadline: Instant,
        mut sink: Option<&mut Capture>,
    ) -> Progress {
        let mut matched = 0;
        loop {
            let byte = match self.next_byte(deadline) {
                Ok(Some(byte)) => byte,
                Ok(None) => return Progress::Expired,
                Err(step) => return Progress::Closed(step),
            };
            if byte == needle[matched] {
                matched += 1;
                if matched == needle.len() {
                    return Progress::Reached;
                }
                continue;
            }
            matched = usize::from(byte == needle[0]);
            if let Some(capture) = sink.as_deref_mut() {
                capture.push(byte);
            }
        }
    }

    /// Enter the raw mode, bounded by [`ENTER_BOUND`].
    fn enter(&mut self) -> Result<(), ReplError> {
        let deadline = Instant::now() + ENTER_BOUND;
        self.write_all(&[CTRL_A], deadline)
            .map_err(|step| step.offline("cannot write to the repl:0 stream"))?;
        match self.read_until(RAW_PROMPT, deadline, None) {
            Progress::Reached => Ok(()),
            Progress::Expired => Err(ReplError::Offline(format!(
                "no raw REPL prompt arrived within {} ms",
                ENTER_BOUND.as_millis()
            ))),
            Progress::Closed(step) => Err(step.offline("the repl:0 exchange failed")),
        }
    }

    /// Soft-reset the board's VM and wait for the raw prompt the reset prints,
    /// bounded by [`RESET_BOUND`].
    ///
    /// Every delivery turn starts here, so the script lands on a VM that holds no
    /// names from whatever ran before it. The wait is the same `>` [`Framed::enter`]
    /// waits for, not the banner's text: the restart is announced by the prompt,
    /// and matching the sentence around it would couple the framing to firmware
    /// wording it does not own. The stream between the two prompts - the firmware's
    /// own banner - carries no earlier `>`, so the prompt `enter` consumed cannot
    /// be mistaken for this one, and it is not part of any reply.
    fn soft_reset(&mut self) -> Result<(), ReplError> {
        let deadline = Instant::now() + RESET_BOUND;
        self.write_all(&[CTRL_D], deadline)
            .map_err(|step| step.offline("cannot write to the repl:0 stream"))?;
        match self.read_until(RAW_PROMPT, deadline, None) {
            Progress::Reached => Ok(()),
            Progress::Expired => Err(ReplError::Offline(format!(
                "no raw REPL prompt after the soft reset within {} ms",
                RESET_BOUND.as_millis()
            ))),
            Progress::Closed(step) => Err(step.offline("the repl:0 exchange failed")),
        }
    }

    /// Leave the raw mode, best effort, bounded by [`LEAVE_BOUND`].
    ///
    /// The reply is already in hand, so a board that does not answer here is not a
    /// failed call: the call's outcome was decided before this step.
    fn leave(&mut self) {
        let deadline = Instant::now() + LEAVE_BOUND;
        if self.write_all(&[CTRL_B], deadline).is_err() {
            return;
        }
        let _ = self.read_until(FRIENDLY_PROMPT, deadline, None);
    }

    /// One turn's envelope: enter the raw mode, run `body`, and settle the board
    /// back onto its friendly prompt.
    ///
    /// It passes `body` no deadline of its own: a step that belongs outside the
    /// exchanges' budget - a delivery's soft reset - runs first, and only then does
    /// `body` start the clock the exchanges share.
    fn envelope<R>(
        &mut self,
        body: impl FnOnce(&mut Self) -> Result<R, ReplError>,
    ) -> Result<R, ReplError> {
        self.enter()?;
        let outcome = body(self);
        // A dropped handle needs no leave step; everything else settles the board
        // back onto its friendly prompt, including an interrupted turn.
        if !matches!(outcome, Err(ReplError::Offline(_) | ReplError::Lost(_))) {
            self.leave();
        }
        outcome
    }

    /// Send the script when it is due, then call `function` with `args`, and
    /// leave the mode.
    fn turn(
        &mut self,
        script: Option<&[u8]>,
        function: &str,
        args: &[CallArg],
        budget: Duration,
    ) -> Result<CallReply, ReplError> {
        self.envelope(|framed| framed.call_turn(script, function, args, budget))
    }

    /// Reset the VM, send the script alone and leave the mode: the reset's
    /// handshake runs first, outside the budget, and the script's exchange then
    /// runs inside `budget`.
    fn delivery_turn(&mut self, script: &[u8], budget: Duration) -> Result<ReplReply, ReplError> {
        self.envelope(|framed| {
            // A warm-up's delivery resets like a call's: the rule is about the
            // delivery, not about who asked for it.
            framed.soft_reset()?;
            let deadline = Instant::now() + budget;
            framed.run_bytes(script, deadline, false)
        })
    }

    /// One turn: the script's exchange when a delivery is due, then the call's,
    /// inside one budget that starts at the first bytes written.
    fn call_turn(
        &mut self,
        script: Option<&[u8]>,
        function: &str,
        args: &[CallArg],
        budget: Duration,
    ) -> Result<CallReply, ReplError> {
        let injected = script.is_some();
        // Only a delivery resets: a scriptless call sends no `Ctrl-D` at all, so
        // the VM keeps what an earlier delivery built. The handshake is outside
        // the budget, whose clock therefore still starts at the script's first
        // byte.
        if script.is_some() {
            self.soft_reset()?;
        }
        let deadline = Instant::now() + budget;
        if let Some(script) = script {
            let delivery = self.run_bytes(script, deadline, false)?;
            // A delivery that raised decides the turn: the call expression is not
            // sent into a half-defined module, and its traceback names the script.
            if !delivery.stderr.is_empty() {
                return Ok(CallReply {
                    injected,
                    delivery_failed: true,
                    reply: delivery,
                });
            }
        }
        let expression = render_call_expression(function, args);
        let reply = self.run_bytes(expression.as_bytes(), deadline, injected)?;
        Ok(CallReply {
            injected,
            delivery_failed: false,
            reply,
        })
    }

    /// One exchange's execution: `bytes` then `Ctrl-D`, and the reply split at
    /// its delimiters, all before `deadline`.
    fn run_bytes(
        &mut self,
        bytes: &[u8],
        deadline: Instant,
        delivered: bool,
    ) -> Result<ReplReply, ReplError> {
        let mut framed = Vec::with_capacity(bytes.len() + 1);
        framed.extend_from_slice(bytes);
        framed.push(CTRL_D);
        self.write_all(&framed, deadline)
            .map_err(|step| step.offline("cannot write to the repl:0 stream"))?;

        // The acknowledgement says the buffer was received; anything the board
        // echoed before it is not the exchange's output.
        match self.read_until(ACK, deadline, None) {
            Progress::Reached => {}
            Progress::Expired => return Err(self.expire(2, delivered)),
            Progress::Closed(step) => return Err(step.offline("the repl:0 exchange failed")),
        }

        let mut stdout = Capture::new(CAPTURE_CAP);
        match self.read_until(&[DELIMITER], deadline, Some(&mut stdout)) {
            Progress::Reached => {}
            Progress::Expired => return Err(self.expire(2, delivered)),
            Progress::Closed(step) => return Err(step.offline("the repl:0 exchange failed")),
        }
        let mut stderr = Capture::new(CAPTURE_CAP);
        match self.read_until(&[DELIMITER], deadline, Some(&mut stderr)) {
            Progress::Reached => {}
            Progress::Expired => return Err(self.expire(1, delivered)),
            Progress::Closed(step) => return Err(step.offline("the repl:0 exchange failed")),
        }
        Ok(ReplReply {
            stdout: stdout.bytes,
            truncated: stdout.truncated,
            stderr: stderr.bytes,
            stderr_truncated: stderr.truncated,
        })
    }

    /// Interrupt a turn that outlived its budget and drain what it left behind.
    ///
    /// `remaining` is how many of the reply's delimiters are still owed, so a
    /// stream interrupted mid-stdout is drained to both. The drain happens outside the
    /// budget and stops at [`LEAVE_BOUND`] whatever it read, because it is cleanup
    /// rather than a second budget; the outcome is the expiry either way.
    fn expire(&mut self, remaining: usize, delivered: bool) -> ReplError {
        let deadline = Instant::now() + LEAVE_BOUND;
        if self.write_all(&[CTRL_C], deadline).is_ok() {
            let mut owed = remaining;
            while owed > 0 {
                match self.read_until(&[DELIMITER], deadline, None) {
                    Progress::Reached => owed -= 1,
                    Progress::Expired | Progress::Closed(_) => break,
                }
            }
        }
        ReplError::Expired { delivered }
    }
}

/// One half of a reply, cut at the cap.
struct Capture {
    bytes: Vec<u8>,
    cap: usize,
    truncated: bool,
}

impl Capture {
    /// A capture keeping at most `cap` bytes.
    fn new(cap: usize) -> Self {
        Self {
            bytes: Vec::new(),
            cap,
            truncated: false,
        }
    }

    /// Keep `byte`, or record that the cap cut it.
    ///
    /// Reading never stops at the cap: the delimiters still have to arrive for the
    /// link to be usable, so the extra bytes are dropped and only their existence
    /// is reported.
    fn push(&mut self, byte: u8) {
        if self.bytes.len() < self.cap {
            self.bytes.push(byte);
        } else {
            self.truncated = true;
        }
    }
}

#[cfg(test)]
mod tests;
