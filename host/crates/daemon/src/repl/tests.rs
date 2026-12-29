use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::{
    ReplBackend, ReplError, SessionRepl, TransportError, CAPTURE_CAP, CTRL_A, CTRL_B, CTRL_C,
    CTRL_D, DELIMITER, ENTER_BOUND, FRIENDLY_PROMPT, LEAVE_BOUND, RESET_BOUND,
};
use crate::test_support::case;
use hand_contracts::CallArg;

/// What a write to the scripted board answers.
#[derive(Clone, Copy)]
enum Take {
    /// The board took every byte offered.
    All,
    /// The board took exactly this many bytes of the offer.
    Bytes(u32),
    /// The board took nothing this round.
    None,
}

/// What a scripted board does once its scripted bytes are used up.
#[derive(Clone, Copy)]
enum Tail {
    /// A quiet stream: pumps time out, so the step's deadline decides.
    Quiet,
    /// The control session was lost: pumps report the loss.
    Lost(&'static str),
}

/// A board whose answers are scripted, so the framing is driven without a
/// control session.
///
/// `phases` are the read answer, served in order once each is due; `after` is
/// served once `Ctrl-C` reached the board, which is what an interrupted script
/// answers with.
struct Scripted {
    start: Instant,
    phases: Vec<(Duration, Vec<u8>)>,
    phase: usize,
    at: usize,
    after: Vec<u8>,
    tail: Tail,
    takes: VecDeque<Take>,
    default_take: Take,
    written: Vec<u8>,
}

impl Scripted {
    fn new(phases: Vec<(Duration, Vec<u8>)>, tail: Tail) -> Self {
        Self {
            start: Instant::now(),
            phases,
            phase: 0,
            at: 0,
            after: Vec::new(),
            tail,
            takes: VecDeque::new(),
            default_take: Take::All,
            written: Vec::new(),
        }
    }

    fn refusing(mut self) -> Self {
        self.default_take = Take::None;
        self
    }

    fn answering(before: Vec<(Duration, Vec<u8>)>, after: &[u8]) -> Self {
        let mut board = Self::new(before, Tail::Quiet);
        board.after = after.to_vec();
        board
    }

    fn taking(mut self, takes: &[Take]) -> Self {
        self.takes.extend(takes.iter().copied());
        self
    }

    fn written(&self) -> &[u8] {
        &self.written
    }

    fn next_read(&mut self) -> Option<Vec<u8>> {
        loop {
            let (ready, source) = self.phases.get(self.phase)?;
            if self.at >= source.len() {
                self.phase += 1;
                self.at = 0;
                continue;
            }
            if self.start.elapsed() < *ready {
                return None;
            }
            let bytes = source[self.at..].to_vec();
            self.at = source.len();
            return Some(bytes);
        }
    }
}

impl super::ReplTransport for Scripted {
    fn write(&mut self, data: &[u8]) -> Result<u32, TransportError> {
        self.written.extend_from_slice(data);
        if data.contains(&CTRL_C) {
            self.phases = vec![(Duration::ZERO, std::mem::take(&mut self.after))];
            self.phase = 0;
            self.at = 0;
        }
        let take = self.takes.pop_front().unwrap_or(self.default_take);
        Ok(match take {
            Take::All => data.len() as u32,
            Take::Bytes(count) => count.min(data.len() as u32),
            Take::None => 0,
        })
    }

    fn pump(&mut self, bound: Duration) -> Result<Vec<u8>, TransportError> {
        let deadline = Instant::now() + bound;
        loop {
            if let Some(bytes) = self.next_read() {
                return Ok(bytes);
            }
            if let Tail::Lost(detail) = self.tail {
                return Err(TransportError::Lost((*detail).to_owned()));
            }
            if Instant::now() >= deadline {
                return Ok(Vec::new());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

const BANNER: &[u8] = b"raw REPL; CTRL-B to exit\r\n>";

/// One exchange's reply, after the banner was consumed.
fn exchange(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut bytes = b"OK".to_vec();
    bytes.extend_from_slice(stdout);
    bytes.push(DELIMITER);
    bytes.extend_from_slice(stderr);
    bytes.push(DELIMITER);
    bytes
}

/// A scriptless call's board: the banner, one exchange, the friendly prompt.
fn reply(stdout: &[u8], stderr: &[u8]) -> Vec<(Duration, Vec<u8>)> {
    vec![(Duration::ZERO, {
        let mut bytes = BANNER.to_vec();
        bytes.extend_from_slice(&exchange(stdout, stderr));
        bytes.extend_from_slice(b">>> ");
        bytes
    })]
}

/// A delivery turn's board before its first exchange: the banner `enter`
/// consumes and the second one the soft reset answers with, because a
/// delivery resets before its bytes.
fn reset_banner() -> Vec<(Duration, Vec<u8>)> {
    vec![
        (Duration::ZERO, BANNER.to_vec()),
        (Duration::ZERO, BANNER.to_vec()),
    ]
}

/// A turn that delivered: the two banners a delivery turn reads, the
/// delivery's reply, the call's reply and the friendly prompt.
fn delivered(
    delivery_stdout: &[u8],
    delivery_stderr: &[u8],
    call_stdout: &[u8],
    call_stderr: &[u8],
) -> Vec<(Duration, Vec<u8>)> {
    let mut phases = reset_banner();
    phases.push((Duration::ZERO, exchange(delivery_stdout, delivery_stderr)));
    phases.push((Duration::ZERO, exchange(call_stdout, call_stderr)));
    phases.push((Duration::ZERO, b">>> ".to_vec()));
    phases
}

/// A turn whose delivery raised: the two banners and the delivery's reply, so
/// no call reply follows.
fn delivery_only(stdout: &[u8], stderr: &[u8]) -> Vec<(Duration, Vec<u8>)> {
    let mut phases = reset_banner();
    phases.push((Duration::ZERO, exchange(stdout, stderr)));
    phases.push((Duration::ZERO, b">>> ".to_vec()));
    phases
}

fn banner_phases() -> Vec<(Duration, Vec<u8>)> {
    vec![(Duration::ZERO, BANNER.to_vec())]
}

/// Run one call against a board that answers `phases`.
fn call_with(
    script: Option<&[u8]>,
    function: &str,
    args: &[CallArg],
    phases: Vec<(Duration, Vec<u8>)>,
    budget: Duration,
) -> (Result<super::CallReply, ReplError>, Vec<u8>) {
    let mut backend = SessionRepl;
    let mut board = Scripted::new(phases, Tail::Quiet);
    let outcome = backend.call(&mut board, script, function, args, budget);
    (outcome, board.written)
}

/// Run one delivery-only turn against a board that answers `phases`.
fn deliver_with(
    script: &[u8],
    phases: Vec<(Duration, Vec<u8>)>,
    budget: Duration,
) -> (Result<super::ReplReply, ReplError>, Vec<u8>) {
    let mut backend = SessionRepl;
    let mut board = Scripted::new(phases, Tail::Quiet);
    let outcome = backend.deliver(&mut board, script, budget);
    (outcome, board.written)
}

/// What a call writes: a scriptless call sends `<FUNCTION>()` between `Ctrl-A`
/// and `Ctrl-D` and nothing else, while a delivery turn resets first, sends the
/// script, and then the same expression - and only the call's exchange is the
/// report.
#[test]
fn a_call_writes_the_script_then_the_function() {
    case("a scriptless call", || {
        let (outcome, written) = call_with(
            None,
            "step",
            &[],
            reply(b"hello\n", b""),
            Duration::from_secs(5),
        );
        let answer = outcome.expect("a successful call");
        assert!(!answer.injected, "nothing was delivered");
        assert!(!answer.delivery_failed);
        assert_eq!(answer.reply.stdout, b"hello\n");
        assert!(answer.reply.stderr.is_empty(), "an empty stderr is success");
        assert!(!answer.reply.truncated && !answer.reply.stderr_truncated);

        let mut expected = vec![CTRL_A];
        expected.extend_from_slice(b"step()");
        expected.extend_from_slice(&[CTRL_D, CTRL_B]);
        assert_eq!(
            written, expected,
            "a scriptless call sends the expression and nothing else"
        );
    });

    case("a successful delivery then the call", || {
        let script = b"counter = 0\n";
        let (outcome, written) = call_with(
            Some(script),
            "step",
            &[],
            delivered(b"armed\n", b"", b"hello\n", b""),
            Duration::from_secs(5),
        );
        let answer = outcome.expect("a successful turn");
        assert!(answer.injected);
        assert!(!answer.delivery_failed);
        assert_eq!(
            answer.reply.stdout, b"hello\n",
            "the delivery's own output is not reported"
        );
        assert!(answer.reply.stderr.is_empty());

        // `Ctrl-A`, the reset's empty `Ctrl-D`, the script and `Ctrl-D`, then
        // the call expression and `Ctrl-D`.
        let mut expected = vec![CTRL_A, CTRL_D];
        expected.extend_from_slice(script);
        expected.push(CTRL_D);
        expected.extend_from_slice(b"step()");
        expected.extend_from_slice(&[CTRL_D, CTRL_B]);
        assert_eq!(
            written, expected,
            "the script travels exactly, then the call expression"
        );
    });

    case("a delivery resets the VM before the script", || {
        let script = b"armed = True\n";
        let (outcome, written) = call_with(
            Some(script),
            "step",
            &[],
            delivered(b"", b"", b"hello\n", b""),
            Duration::from_secs(5),
        );
        let answer = outcome.expect("a successful turn");
        assert_eq!(
            answer.reply.stdout, b"hello\n",
            "the reset's own stream is not part of the reply"
        );
        assert!(answer.reply.stderr.is_empty());

        let mut expected = vec![CTRL_A, CTRL_D];
        expected.extend_from_slice(script);
        expected.push(CTRL_D);
        expected.extend_from_slice(b"step()");
        expected.extend_from_slice(&[CTRL_D, CTRL_B]);
        assert_eq!(
            written, expected,
            "the reset's `Ctrl-D` sits between the two prompts and before the script"
        );
    });
}

/// A parameterized call writes the rendered expression the contracts own in
/// place of `()`, and a raw-REPL control byte in a string argument travels
/// only as its ASCII escape, so the expression bytes between the framing
/// delimiters are plain ASCII.
#[test]
fn a_parameterized_call_writes_the_rendered_expression() {
    case("a scriptless call with arguments", || {
        let args = [
            CallArg::Int(1),
            CallArg::Bool(true),
            CallArg::Float(-0.5),
            CallArg::Null,
            CallArg::Str("dfu".to_owned()),
        ];
        let (outcome, written) = call_with(
            None,
            "configure",
            &args,
            reply(b"ok\n", b""),
            Duration::from_secs(5),
        );
        let answer = outcome.expect("a successful call");
        assert!(!answer.injected, "nothing was delivered");
        assert_eq!(answer.reply.stdout, b"ok\n");

        let mut expected = vec![CTRL_A];
        expected.extend_from_slice(b"configure(1, True, -0.5, None, 'dfu')");
        expected.extend_from_slice(&[CTRL_D, CTRL_B]);
        assert_eq!(
            written, expected,
            "the rendered expression travels between the raw-mode delimiters"
        );
    });

    case("control bytes in a string argument are escaped", || {
        let args = [CallArg::Str("\u{1}\u{3}\u{4}'\\".to_owned())];
        let (outcome, written) =
            call_with(None, "echo", &args, reply(b"", b""), Duration::from_secs(5));
        outcome.expect("a successful call");

        let expression = &written[1..written.len() - 2];
        assert_eq!(
            expression, b"echo('\\x01\\x03\\x04\\'\\\\')",
            "every control byte, quote and backslash is an ASCII escape: {expression:?}"
        );
        assert!(
            std::str::from_utf8(expression).is_ok(),
            "the expression bytes are ASCII text, never a raw framing byte"
        );
    });

    case(
        "a delivered script is followed by the rendered call",
        || {
            let script = b"armed = True\n";
            let args = [CallArg::Int(7), CallArg::Str("on".to_owned())];
            let (outcome, written) = call_with(
                Some(script),
                "set",
                &args,
                delivered(b"", b"", b"set\n", b""),
                Duration::from_secs(5),
            );
            let answer = outcome.expect("a successful turn");
            assert!(answer.injected);
            assert_eq!(answer.reply.stdout, b"set\n");

            let mut expected = vec![CTRL_A, CTRL_D];
            expected.extend_from_slice(script);
            expected.push(CTRL_D);
            expected.extend_from_slice(b"set(7, 'on')");
            expected.extend_from_slice(&[CTRL_D, CTRL_B]);
            assert_eq!(
                written, expected,
                "the script travels exactly, then the rendered call"
            );
        },
    );
}

/// A delivery-only turn writes the reset's empty `Ctrl-D`, the script between
/// the raw-mode delimiters and nothing else: no `<FUNCTION>()` and no function
/// name follows it, however it was asked for.
#[test]
fn a_warm_up_writes_only_the_script_after_its_reset() {
    case("a warm-up writes the script alone", || {
        let script = b"counter = 0\n";
        let (outcome, written) =
            deliver_with(script, delivery_only(b"", b""), Duration::from_secs(5));
        let reply = outcome.expect("a clean delivery");
        assert!(
            reply.stderr.is_empty(),
            "an empty stderr is the success signal"
        );

        let mut expected = vec![CTRL_A, CTRL_D];
        expected.extend_from_slice(script);
        expected.extend_from_slice(&[CTRL_D, CTRL_B]);
        assert_eq!(
            written, expected,
            "the warm-up resets, the script travels alone and the mode is left"
        );
        assert!(
            !written.windows(b"()".len()).any(|w| w == b"()"),
            "no call expression travels with a warm-up: {written:?}"
        );
    });

    case("a delivery-only turn resets the VM", || {
        // The reset belongs to the delivery, not to the caller that asked for
        // one.
        let script = b"armed = True\n";
        let (outcome, written) =
            deliver_with(script, delivery_only(b"", b""), Duration::from_secs(5));
        outcome.expect("a clean delivery");

        let mut expected = vec![CTRL_A, CTRL_D];
        expected.extend_from_slice(script);
        expected.extend_from_slice(&[CTRL_D, CTRL_B]);
        assert_eq!(written, expected, "a warm-up resets before its script");
    });
}

/// What a reply reports: an empty stderr is success whether or not a script
/// ran, stdout and stderr stay apart, and a traceback-shaped line on stdout is
/// output rather than a failure.
#[test]
fn a_reply_reports_output_and_stderr_apart() {
    case("a silent exchange", || {
        let (outcome, _written) =
            call_with(None, "step", &[], reply(b"", b""), Duration::from_secs(5));
        let scriptless = outcome.expect("a silent scriptless call");
        assert!(!scriptless.injected, "nothing was delivered");
        assert!(scriptless.reply.stdout.is_empty());
        assert!(scriptless.reply.stderr.is_empty());
        assert!(!scriptless.reply.truncated && !scriptless.reply.stderr_truncated);

        let (outcome, written) = call_with(
            Some(b"silent = True\n"),
            "step",
            &[],
            delivered(b"", b"", b"", b""),
            Duration::from_secs(5),
        );
        let delivered_answer = outcome.expect("a silent delivered call");
        assert!(delivered_answer.injected);
        assert!(!delivered_answer.delivery_failed);
        assert!(delivered_answer.reply.stdout.is_empty());
        assert!(delivered_answer.reply.stderr.is_empty());
        assert!(!delivered_answer.reply.truncated && !delivered_answer.reply.stderr_truncated);
        assert!(
            written.windows(b"step()".len()).any(|w| w == b"step()"),
            "the call still followed the silent delivery: {written:?}"
        );
    });

    case("a call's traceback stays out of stdout", || {
        let traceback =
            b"Traceback (most recent call last):\n  File \"<stdin>\", line 1\nValueError: bad\n";
        let (outcome, _written) = call_with(
            None,
            "step",
            &[],
            reply(b"before\n", traceback),
            Duration::from_secs(5),
        );
        let answer = outcome.expect("an exchange that reached both delimiters");
        assert_eq!(answer.reply.stdout, b"before\n");
        assert_eq!(answer.reply.stderr, traceback);
        assert!(
            !String::from_utf8_lossy(&answer.reply.stdout).contains("Traceback"),
            "the traceback never merges into stdout"
        );
    });

    case("a traceback-shaped line is not a failure", || {
        let stdout = b"Traceback (most recent call last):\n";
        let (outcome, _written) = call_with(
            None,
            "step",
            &[],
            reply(stdout, b""),
            Duration::from_secs(5),
        );
        let answer = outcome.expect("an empty stderr is success");
        assert_eq!(answer.reply.stdout, stdout);
        assert!(answer.reply.stderr.is_empty());
        assert!(!answer.reply.truncated && !answer.reply.stderr_truncated);
    });

    case("a clean warm-up reply is a delivery", || {
        let (outcome, _written) = deliver_with(
            b"armed = True\n",
            delivery_only(b"armed\n", b""),
            Duration::from_secs(5),
        );
        let reply = outcome.expect("a clean delivery inside the budget");
        assert_eq!(reply.stdout, b"armed\n");
        assert!(reply.stderr.is_empty());
        assert!(!reply.truncated && !reply.stderr_truncated);
    });
}

/// A delivery's reset banner is consumed by the handshake, a raise in the
/// delivered script decides the turn without a call, and a warm-up's raise is
/// reported the same way.
#[test]
fn a_delivery_that_raises_reports_the_script_and_sends_no_call() {
    case("the reset stream is not part of any reply", || {
        let mut noise = b"soft reset; banner noise\r\n>".to_vec();
        let mut phases = reset_banner();
        phases[1] = (Duration::ZERO, std::mem::take(&mut noise));
        phases.push((Duration::ZERO, exchange(b"", b"")));
        phases.push((Duration::ZERO, b">>> ".to_vec()));
        let (outcome, _written) = deliver_with(b"armed = True\n", phases, Duration::from_secs(5));
        let reply = outcome.expect("a clean delivery");
        assert!(
            reply.stdout.is_empty(),
            "the reset's stream is not stdout: {reply:?}"
        );
        assert!(reply.stderr.is_empty());
    });

    case("a delivered script that raises", || {
        let traceback =
            b"Traceback (most recent call last):\n  File \"<stdin>\", line 1\nValueError: bad\n";
        let (outcome, written) = call_with(
            Some(b"raise ValueError('bad')\n"),
            "step",
            &[],
            delivery_only(b"before\n", traceback),
            Duration::from_secs(5),
        );
        let answer = outcome.expect("the delivery's reply decides the turn");
        assert!(answer.injected);
        assert!(answer.delivery_failed, "the script raised, not the call");
        assert_eq!(answer.reply.stdout, b"before\n");
        assert_eq!(answer.reply.stderr, traceback);
        assert!(
            !written.windows(b"step()".len()).any(|w| w == b"step()"),
            "no call expression follows a failed delivery: {written:?}"
        );
        assert_eq!(*written.last().expect("the leave step"), CTRL_B);
    });

    case("a warm-up's raise reports its traceback", || {
        let traceback =
            b"Traceback (most recent call last):\n  File \"<stdin>\", line 1\nValueError: bad\n";
        let (outcome, _written) = deliver_with(
            b"raise ValueError('bad')\n",
            delivery_only(b"before\n", traceback),
            Duration::from_secs(5),
        );
        let reply = outcome.expect("the reply reached both delimiters");
        assert_eq!(reply.stdout, b"before\n");
        assert_eq!(
            reply.stderr, traceback,
            "the raise is what the caller records as no delivery"
        );
    });
}

/// The capture is a byte bound, not a decode: output past the cap is dropped
/// with the delimiters still read and the cut reported, and a stdout that is
/// not valid UTF-8 reaches the caller uncut.
#[test]
fn the_capture_bounds_bytes_and_never_decodes_them() {
    case("output past the cap", || {
        let mut stdout = vec![b'x'; CAPTURE_CAP];
        stdout.extend_from_slice(b"tail");
        let started = Instant::now();
        let (outcome, _written) = call_with(
            None,
            "step",
            &[],
            reply(&stdout, b""),
            Duration::from_secs(30),
        );
        let answer = outcome.expect("a truncated success");
        assert_eq!(
            answer.reply.stdout.len(),
            CAPTURE_CAP,
            "the cap is a hard bound"
        );
        assert!(answer.reply.truncated, "the cut is reported");
        assert!(answer.reply.stderr.is_empty());
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "reading past the cap continues to the delimiter rather than stopping: {:?}",
            started.elapsed()
        );
    });

    case("stdout that is not utf-8", || {
        // Decoding belongs to the caller that renders the reply.
        let stdout = [0xff_u8, 0xfe, b'A', b'\n'];
        let (outcome, _written) = call_with(
            None,
            "step",
            &[],
            reply(&stdout, b""),
            Duration::from_secs(5),
        );
        let answer = outcome.expect("a successful exchange");
        assert_eq!(answer.reply.stdout, stdout);
        assert!(!answer.reply.truncated);
    });
}

/// Every step that never answers is an offline stream reported inside its own
/// one-second bound, and nothing is written into the silence.
#[test]
fn an_unanswered_step_is_offline_within_its_bound() {
    case("a reset that never answers", || {
        // The board answers the entering prompt and then goes quiet, so the
        // empty `Ctrl-D` is written into silence.
        let started = Instant::now();
        let (outcome, written) = call_with(
            Some(b"armed = True\n"),
            "step",
            &[],
            banner_phases(),
            Duration::from_secs(5),
        );
        let elapsed = started.elapsed();
        match outcome.expect_err("no reset prompt fails the turn") {
            ReplError::Offline(detail) => {
                assert!(detail.contains("soft reset"), "{detail}");
            }
            other => panic!("a lost reset is offline, not {other:?}"),
        }
        assert_eq!(
            written,
            vec![CTRL_A, CTRL_D],
            "a reset that never answered sends no script and no call"
        );
        assert!(
            elapsed >= RESET_BOUND && elapsed < RESET_BOUND + Duration::from_millis(500),
            "the handshake is bounded by its own one second: {elapsed:?}"
        );
    });

    case("a missing raw prompt", || {
        let started = Instant::now();
        let (outcome, written) = call_with(None, "step", &[], vec![], Duration::from_secs(5));
        let elapsed = started.elapsed();
        match outcome.expect_err("no prompt fails the exchange") {
            ReplError::Offline(detail) => {
                assert!(detail.contains("raw REPL prompt"), "{detail}")
            }
            other => panic!("a missing prompt is offline, not {other:?}"),
        }
        assert!(
            elapsed >= ENTER_BOUND && elapsed < ENTER_BOUND + Duration::from_millis(500),
            "the step is bounded by its own one second: {elapsed:?}"
        );
        assert_eq!(
            written,
            vec![CTRL_A],
            "the call is never sent to a REPL that did not answer"
        );
    });

    case("a lost control session", || {
        let mut phases = banner_phases();
        phases.push((Duration::ZERO, b"OKhello".to_vec()));
        phases.push((Duration::ZERO, vec![DELIMITER]));
        phases.push((
            Duration::ZERO,
            b"Traceback (most recent call last):\n".to_vec(),
        ));
        let mut backend = SessionRepl;
        let mut board = Scripted::new(phases, Tail::Lost("the control link failed"));
        match backend.call(&mut board, None, "step", &[], Duration::from_secs(5)) {
            Err(ReplError::Lost(detail)) => {
                assert!(detail.contains("failed"), "{detail}");
            }
            other => panic!("a lost session is its own failure, not {other:?}"),
        }
    });

    case("a warm-up whose reset never answers", || {
        let started = Instant::now();
        let (outcome, written) =
            deliver_with(b"armed = True\n", banner_phases(), Duration::from_secs(5));
        let elapsed = started.elapsed();
        match outcome.expect_err("no reset prompt fails the delivery") {
            ReplError::Offline(detail) => {
                assert!(detail.contains("soft reset"), "{detail}");
            }
            other => panic!("a lost reset is offline, not {other:?}"),
        }
        assert_eq!(
            written,
            vec![CTRL_A, CTRL_D],
            "the script was never sent into a reset that did not answer"
        );
        assert!(
            elapsed >= RESET_BOUND && elapsed < RESET_BOUND + Duration::from_millis(500),
            "the warm-up's handshake is bounded like the call's: {elapsed:?}"
        );
    });

    case("a warm-up that loses the session", || {
        let mut phases = reset_banner();
        phases.push((Duration::ZERO, b"OKhello".to_vec()));
        phases.push((Duration::ZERO, vec![DELIMITER]));
        phases.push((
            Duration::ZERO,
            b"Traceback (most recent call last):\n".to_vec(),
        ));
        let mut backend = SessionRepl;
        let mut board = Scripted::new(phases, Tail::Lost("the control link failed"));
        match backend.deliver(&mut board, b"print('hello')\n", Duration::from_secs(5)) {
            Err(ReplError::Lost(detail)) => {
                assert!(detail.contains("failed"), "{detail}");
            }
            other => panic!("a lost session is its own failure, not {other:?}"),
        }
    });
}

/// The stream carries writes in takes: a partial take is retried with the
/// remainder, and a board that never takes a byte fails the step at its
/// deadline.
#[test]
fn writes_travel_in_takes_to_the_deadline() {
    case("a partial take is retried with the remainder", || {
        let script = b"counter = 0\n";
        let mut backend = SessionRepl;
        let mut board =
            Scripted::answering(delivery_only(b"", b""), b">>> ").taking(&[Take::Bytes(3)]);
        let reply = backend
            .deliver(&mut board, script, Duration::from_secs(5))
            .expect("the delivery succeeded after the partial take");
        assert!(reply.stderr.is_empty());
        let mut expected = vec![CTRL_A, CTRL_D];
        expected.extend_from_slice(script);
        expected.extend_from_slice(&[CTRL_D, CTRL_B]);
        assert_eq!(
            board.written(),
            expected.as_slice(),
            "the whole script reached the board across the takes"
        );
    });

    case(
        "a board that never takes a byte fails at the deadline",
        || {
            let started = Instant::now();
            let mut backend = SessionRepl;
            let mut board = Scripted::new(vec![], Tail::Quiet).refusing();
            let outcome = backend.call(&mut board, None, "step", &[], Duration::from_secs(5));
            let elapsed = started.elapsed();
            match outcome.expect_err("a zero take cannot deliver the expression") {
                ReplError::Offline(detail) => {
                    assert!(detail.contains("deadline"), "{detail}");
                }
                other => panic!("a persistent zero take is offline, not {other:?}"),
            }
            assert_eq!(
                board.written(),
                vec![CTRL_A; board.written().len()],
                "the enter write was offered and retried"
            );
            assert!(
                elapsed >= ENTER_BOUND && elapsed < ENTER_BOUND + Duration::from_millis(500),
                "the write is retried to the step's deadline: {elapsed:?}"
            );
        },
    );
}

/// An expired turn is interrupted, drained and reported as expiry whatever the
/// drained reply holds, the mode is left, and a call expression is never sent.
#[test]
fn an_expired_turn_is_interrupted_and_reported_as_expiry() {
    case("an expired delivery", || {
        // The board answers the acknowledgement, then prints without end until
        // the interrupt; the drained traceback must not turn the turn into a
        // raise. The reset's own banner precedes the acknowledgement.
        let mut before = reset_banner();
        before.push((Duration::ZERO, b"OKprinting".to_vec()));
        let board = Scripted::answering(before, b"\x04KeyboardInterrupt: interrupted\r\n\x04>>> ");
        let mut backend = SessionRepl;
        let mut board = board;
        let started = Instant::now();
        let outcome = backend.call(
            &mut board,
            Some(b"while True:\n    pass\n"),
            "step",
            &[],
            Duration::from_millis(30),
        );
        assert_eq!(
            outcome.expect_err("the budget decides"),
            ReplError::Expired { delivered: false }
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the interrupt and the drain answer well inside two seconds: {:?}",
            started.elapsed()
        );
        let written = board.written();
        assert!(written.contains(&CTRL_C), "the exchange was interrupted");
        assert!(
            !written.windows(b"step()".len()).any(|w| w == b"step()"),
            "the call expression follows no expired delivery: {written:?}"
        );
        assert_eq!(
            *written.last().expect("the leave step wrote something"),
            CTRL_B,
            "the mode is left even after an expiry"
        );
    });

    case("an expired warm-up", || {
        // The reset's own banner precedes the acknowledgement.
        let mut before = reset_banner();
        before.push((Duration::ZERO, b"OKprinting".to_vec()));
        let mut backend = SessionRepl;
        let mut board =
            Scripted::answering(before, b"\x04KeyboardInterrupt: interrupted\r\n\x04>>> ");
        let outcome = backend.deliver(
            &mut board,
            b"while True:\n    pass\n",
            Duration::from_millis(30),
        );
        assert_eq!(
            outcome.expect_err("the budget decides"),
            ReplError::Expired { delivered: false },
            "nothing was delivered inside the budget"
        );
        let written = board.written();
        assert!(written.contains(&CTRL_C), "the exchange was interrupted");
        assert_eq!(
            *written.last().expect("the leave step wrote something"),
            CTRL_B,
            "the mode is left even after an expiry"
        );
    });
}

/// The budget is the turn's, not each exchange's: a delivery inside it does
/// not restart the clock for the call, a late handshake spends none of it, and
/// the leave step stays best effort.
#[test]
fn the_budget_is_shared_and_the_handshake_is_outside_it() {
    case(
        "the budget is shared rather than restarted for the call",
        || {
            let mut call = exchange(b"too late\n", b"");
            call.extend_from_slice(b">>> ");
            let mut backend = SessionRepl;
            let mut board = Scripted::new(
                vec![
                    (Duration::ZERO, BANNER.to_vec()),
                    (Duration::ZERO, BANNER.to_vec()),
                    (Duration::from_millis(150), exchange(b"armed\n", b"")),
                    (Duration::from_millis(260), call),
                ],
                Tail::Quiet,
            );
            let outcome = backend.call(
                &mut board,
                Some(b"armed = True\n"),
                "step",
                &[],
                Duration::from_millis(200),
            );
            assert_eq!(
                outcome.expect_err("the shared budget decides"),
                ReplError::Expired { delivered: true }
            );
            assert!(
                board.written().contains(&CTRL_C),
                "the call exchange was interrupted, not restarted"
            );
        },
    );

    case(
        "a late handshake leaves the exchanges their whole budget",
        || {
            // A prompt that arrives 200 ms after the empty `Ctrl-D` still leaves
            // the script's and the call's exchanges their whole 400 ms. A clock
            // started at the handshake would expire at 400 ms, and the call's reply
            // is scripted at 500 ms.
            let mut call = exchange(b"late but fine\n", b"");
            call.extend_from_slice(b">>> ");
            let mut backend = SessionRepl;
            let mut board = Scripted::new(
                vec![
                    (Duration::ZERO, BANNER.to_vec()),
                    (Duration::from_millis(200), BANNER.to_vec()),
                    (Duration::from_millis(250), exchange(b"armed\n", b"")),
                    (Duration::from_millis(500), call),
                ],
                Tail::Quiet,
            );
            let answer = backend
                .call(
                    &mut board,
                    Some(b"armed = True\n"),
                    "step",
                    &[],
                    Duration::from_millis(400),
                )
                .expect("a late handshake spends no part of the exchanges' budget");
            assert!(answer.injected);
            assert_eq!(
                answer.reply.stdout, b"late but fine\n",
                "the call exchange ran after the handshake and inside its own budget"
            );
        },
    );

    case("a leave step that never answers", || {
        // The reply is already in hand, so the call still answers within the
        // leaving bound.
        let mut input = reply(b"hello\n", b"");
        // Drop the friendly prompt: the board says nothing after the second
        // delimiter.
        let last = input.last_mut().expect("a reply phase");
        let cut = last.1.len() - FRIENDLY_PROMPT.len();
        last.1.truncate(cut);
        let started = Instant::now();
        let (outcome, written) = call_with(None, "step", &[], input, Duration::from_secs(5));
        let elapsed = started.elapsed();
        let answer = outcome.expect("the reply was already in hand");
        assert_eq!(answer.reply.stdout, b"hello\n");
        assert_eq!(
            *written.last().expect("the leave step wrote something"),
            CTRL_B
        );
        assert!(
            elapsed >= LEAVE_BOUND && elapsed < Duration::from_secs(3),
            "leaving is bounded by its own one second: {elapsed:?}"
        );
    });
}
