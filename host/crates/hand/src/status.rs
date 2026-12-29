//! `device status`: one live reading per board, answered by the daemon.
//!
//! The command owns no port: it makes sure a daemon answers, sends one
//! `device.status`, renders the entries the daemon answered, and derives its
//! exit code from them. The rendering, the sorted order, the stderr annotation
//! and the two exit-code rules are unchanged - only where the `ping` happens
//! moved, into the session the daemon holds for each board.

use hand_contracts::{DeviceStatusEntry, DeviceStatusResult, METHOD_DEVICE_STATUS};

use crate::error::CliError;
use crate::ipc::{self, CallMode};
use crate::output;

/// The reason an unreachable entry carries when the answer names none.
///
/// This daemon always names a reason, so the case is impossible for it; the wire
/// is open, though, and an operator must read a sentence rather than an empty
/// reason line.
const NO_REASON: &str = "no reason reported";

/// Whether a live reading arrived, and everything that belongs to that answer.
///
/// The two shapes are exclusive: a reachable entry carries all four live members
/// and no error, and an unreachable entry carries only the reason, so a
/// half-populated reading cannot be constructed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusReading {
    /// A `ping` result arrived.
    Reachable {
        /// The protocol version.
        protocol: u32,
        /// The firmware version string.
        firmware: String,
        /// Milliseconds since reset.
        uptime: u64,
        /// The second core's heartbeat.
        heartbeat: u32,
    },
    /// No result arrived; this is why.
    Unreachable {
        /// The host's sentence or the board's `<kind>: <message>`.
        error: String,
    },
}

impl StatusReading {
    /// Whether this reading is the result of a `ping`.
    pub fn is_reachable(&self) -> bool {
        matches!(self, StatusReading::Reachable { .. })
    }
}

/// One entry of a live status report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    /// Configured alias, or the board's hardware ID.
    pub dut: String,
    /// The board's hardware ID.
    pub hw_id: String,
    /// Whether the board enumerates now.
    pub online: bool,
    /// Whether a configuration claims the board.
    pub configured: bool,
    /// The live members or the reason no reading was taken.
    pub reading: StatusReading,
}

/// The one live reading of every chosen board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusReport {
    /// The entries, sorted by `dut` then `hw_id` once evaluated.
    pub devices: Vec<StatusEntry>,
}

impl StatusReport {
    /// The same report in the contract order.
    fn sorted(mut self) -> Self {
        self.devices
            .sort_by(|left, right| left.dut.cmp(&right.dut).then(left.hw_id.cmp(&right.hw_id)));
        self
    }
}

impl From<DeviceStatusEntry> for StatusEntry {
    /// Split an answered entry back into the reading shape the renderer prints.
    ///
    /// `reachable` is the authority: a reachable entry carries the four live
    /// members, and an unreachable one carries its reason.
    fn from(entry: DeviceStatusEntry) -> Self {
        let reading = match (
            entry.reachable,
            entry.protocol,
            entry.firmware,
            entry.uptime,
            entry.mp_runtime,
        ) {
            (true, Some(protocol), Some(firmware), Some(uptime), Some(runtime)) => {
                StatusReading::Reachable {
                    protocol,
                    firmware,
                    uptime,
                    heartbeat: runtime.heartbeat,
                }
            }
            (_, _, _, _, _) => StatusReading::Unreachable {
                error: entry.error.unwrap_or_else(|| NO_REASON.to_owned()),
            },
        };
        Self {
            dut: entry.dut,
            hw_id: entry.hw_id,
            online: entry.online,
            configured: entry.configured,
            reading,
        }
    }
}

/// `device status`: one daemon request, one report.
///
/// # Errors
/// A daemon that cannot be reached or started keeps the lifecycle kind that
/// describes it, and a selector the daemon refuses is forwarded unchanged.
/// stdout stays empty on every failure.
pub fn run(dut: Option<&str>, json: bool) -> Result<i32, CliError> {
    let endpoint = ipc::endpoint()?;
    let params = dut.map(|dut| serde_json::json!({ "dut": dut }));
    let value = ipc::call(&endpoint, METHOD_DEVICE_STATUS, params, CallMode::Board)?;
    let answer: DeviceStatusResult = ipc::decode_answer(value, "status")?;
    let report = StatusReport {
        devices: answer.devices.into_iter().map(StatusEntry::from).collect(),
    }
    .sorted();
    output::status_report(&report, json)?;
    Ok(exit_code(dut.is_some(), &report))
}

/// The process status a reading earns: a selected board must be reachable, and
/// an unnamed reading needs at least one enumerated board.
fn exit_code(selected: bool, report: &StatusReport) -> i32 {
    if selected {
        i32::from(
            !report
                .devices
                .first()
                .is_some_and(|entry| entry.reading.is_reachable()),
        )
    } else {
        i32::from(report.devices.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use hand_contracts::{DeviceStatusEntry, MpRuntimeStatus};

    use super::{exit_code, StatusEntry, StatusReading, StatusReport, NO_REASON};

    /// One row of a check table: the case name and the assertions it applies.
    type Check = (&'static str, fn(&str));

    fn entry(reachable: bool) -> DeviceStatusEntry {
        DeviceStatusEntry {
            dut: "front-lock".to_owned(),
            hw_id: "05B8FFD649769855".to_owned(),
            online: true,
            configured: true,
            reachable,
            protocol: reachable.then_some(0),
            firmware: reachable.then(|| "0.1.0+fixture".to_owned()),
            uptime: reachable.then_some(4_296_201_863),
            mp_runtime: reachable.then_some(MpRuntimeStatus { heartbeat: 4242 }),
            error: (!reachable).then(|| "no response within 1000 ms".to_owned()),
        }
    }

    /// The answered live members land in the shape the renderer prints.
    fn a_reachable_answer_keeps_every_live_member(case: &str) {
        let converted = StatusEntry::from(entry(true));
        assert_eq!(
            converted.reading,
            StatusReading::Reachable {
                protocol: 0,
                firmware: "0.1.0+fixture".to_owned(),
                uptime: 4_296_201_863,
                heartbeat: 4242,
            },
            "{case}: every live member survives the conversion"
        );
        assert!(
            converted.online && converted.configured,
            "{case}: the entry keeps its own flags"
        );
    }

    /// An unreachable answer carries only its reason, exactly as answered.
    fn an_unreachable_answer_keeps_its_reason(case: &str) {
        let converted = StatusEntry::from(entry(false));
        assert_eq!(
            converted.reading,
            StatusReading::Unreachable {
                error: "no response within 1000 ms".to_owned(),
            },
            "{case}: the daemon's reason is carried as answered"
        );
        assert!(
            !converted.reading.is_reachable(),
            "{case}: an unreachable answer is not reachable"
        );
    }

    /// An answered entry that is unreachable without naming a reason still
    /// reaches the operator as a spelled-out sentence, never as an empty line.
    fn an_unreachable_answer_without_a_reason_keeps_a_spelled_out_one(case: &str) {
        let mut answered = entry(false);
        answered.error = None;
        let converted = StatusEntry::from(answered);
        assert_eq!(
            converted.reading,
            StatusReading::Unreachable {
                error: NO_REASON.to_owned(),
            },
            "{case}: an absent reason becomes the spelled-out one"
        );
        assert_eq!(NO_REASON, "no reason reported", "{case}");
        assert!(!NO_REASON.is_empty(), "{case}: never an empty line");
    }

    /// Every answered entry converts to the reading the renderer prints, and an
    /// absent reason is replaced rather than left empty.
    #[test]
    fn an_answered_entry_becomes_the_readings_the_renderer_prints() {
        let cases: [Check; 3] = [
            (
                "a reachable answer",
                a_reachable_answer_keeps_every_live_member,
            ),
            (
                "an unreachable answer",
                an_unreachable_answer_keeps_its_reason,
            ),
            (
                "an unreachable answer without a reason",
                an_unreachable_answer_without_a_reason_keeps_a_spelled_out_one,
            ),
        ];
        for (case, check) in cases {
            check(case);
        }
    }

    /// The two exit-code rules are the ones the direct reading had.
    #[test]
    fn exit_codes_follow_the_answered_entries() {
        let report = |reachable: bool| StatusReport {
            devices: vec![StatusEntry::from(entry(reachable))],
        };
        assert_eq!(exit_code(true, &report(true)), 0);
        assert_eq!(
            exit_code(true, &report(false)),
            1,
            "a named board must answer"
        );
        assert_eq!(exit_code(false, &report(true)), 0);
        assert_eq!(
            exit_code(
                false,
                &StatusReport {
                    devices: Vec::new()
                }
            ),
            1,
            "an unnamed reading needs at least one board"
        );
    }
}
