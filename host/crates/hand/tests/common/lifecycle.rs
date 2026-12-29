//! Checked teardown keeps failed artifacts; emergency Drop never panics.

use super::process::{Command, Registry, CLEANUP};
use std::fs::{self, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const STOP: Duration = Duration::from_secs(2);

/// The one daemon slot of this OS user, as far as this test process is concerned.
///
/// Every fixture that binds the endpoint, starts a daemon or runs a stand-in holds
/// this mutex for its whole body, so two of them can never race for the real
/// endpoint inside one test binary. Cargo runs the test binaries one after another,
/// so this process-wide mutex is the whole serialization.
static SLOT: Mutex<()> = Mutex::new(());

/// The held endpoint slot, kept until the endpoint user that took it releases
/// it: a checked daemon shutdown, a dropped stand-in server or a dropped
/// lifecycle.
pub struct SlotGuard {
    held: MutexGuard<'static, ()>,
    release: Option<Box<dyn FnOnce() + Send>>,
}
impl Drop for SlotGuard {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            release();
        }
    }
}

/// Stop whatever daemon answers the real endpoint, ignoring no-daemon.
///
/// The caller holds the slot while this runs, so no other fixture can take the
/// endpoint between the probe and its own first step.
pub fn takeover_stop(stop: &mut Command) {
    let _ = stop
        .budget(STOP)
        .deadline(Instant::now() + CLEANUP)
        .output();
}

/// Lock absence is not process identity. A held/unusable lock cannot be clean.
pub fn lock_free(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
        // Product claim cannot lock a directory; failed-start tests deliberately
        // create one. Owned children are still checked before removing artifacts.
        Ok(metadata) if metadata.is_dir() => return Ok(true),
        Ok(_) => {}
    }
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    match file.try_lock() {
        Ok(()) => {
            file.unlock()?;
            Ok(true)
        }
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn stopped(output: &std::process::Output) -> io::Result<()> {
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "daemon stop failed with {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|error| {
        io::Error::other(format!(
            "daemon stop answered no stopped status ({error}): {:?}",
            String::from_utf8_lossy(&output.stdout)
        ))
    })?;
    if answer["stopped"] != serde_json::Value::Bool(true) {
        return Err(io::Error::other(format!(
            "daemon stop did not report a stopped daemon: {answer}"
        )));
    }
    Ok(())
}

fn observed(output: &std::process::Output) -> io::Result<bool> {
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "daemon status failed with {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|error| {
        io::Error::other(format!(
            "daemon status answered no running state ({error}): {:?}",
            String::from_utf8_lossy(&output.stdout)
        ))
    })?;
    match answer["running"].as_bool() {
        Some(true) if answer["pid"].as_u64().is_none() => Err(io::Error::other(format!(
            "daemon status reported a running daemon without a pid: {answer}"
        ))),
        Some(running) => Ok(running),
        None => Err(io::Error::other(format!(
            "daemon status answered no running state: {answer}"
        ))),
    }
}

fn observe(status: &mut Command, owners: &Registry, deadline: Instant) -> io::Result<bool> {
    status
        .owned_by(owners.clone())
        .budget(STOP)
        .deadline(deadline);
    let output = status.output().map_err(|error| {
        io::Error::other(format!(
            "daemon status did not complete inside its budget: {error}"
        ))
    })?;
    observed(&output)
}

pub struct Lifecycle {
    pub owners: Registry,
    root: PathBuf,
    lock: PathBuf,
    slot_held: Arc<AtomicBool>,
    slot: Mutex<Option<SlotGuard>>,
    handed: Arc<AtomicBool>,
    owns_root: AtomicBool,
    done: AtomicBool,
    failed: AtomicBool,
}
impl Lifecycle {
    pub fn new(root: PathBuf, lock: PathBuf) -> Self {
        Self {
            owners: Registry::with_artifacts(&root),
            root,
            lock,
            slot_held: Arc::new(AtomicBool::new(false)),
            slot: Mutex::new(None),
            handed: Arc::new(AtomicBool::new(false)),
            owns_root: AtomicBool::new(true),
            done: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        }
    }

    /// A lifecycle over a root another fixture owns: its cleanup retains the root
    /// and checks the real lock, but never removes it.
    pub fn attached(root: PathBuf, lock: PathBuf) -> Self {
        let mut life = Self::new(root, lock);
        life.owns_root = AtomicBool::new(false);
        life
    }

    /// Take the endpoint slot for the next endpoint user of this lifecycle.
    ///
    /// A guard parked on this lifecycle by [`Lifecycle::hold_slot`] transfers to
    /// the caller, so a replacement endpoint user keeps the one slot; the caller
    /// learns that from the returned flag and stops the replaced daemon itself
    /// when its semantics need the endpoint free. A fresh acquisition stops
    /// nothing here either: the caller runs [`takeover_stop`] while it holds the
    /// slot, so whatever daemon answers the real endpoint first is gone before
    /// this user's first step, and a no-daemon refusal is that command's
    /// ordinary outcome and is ignored.
    ///
    /// Panics when this lifecycle handed its slot to an endpoint user that is
    /// still alive, because two live users would deadlock the whole binary on
    /// the one slot.
    pub fn take_slot(&self) -> (SlotGuard, bool) {
        let parked = self.slot.lock().expect("the slot registry").take();
        if parked.is_none() && self.handed.swap(false, Ordering::AcqRel) {
            panic!(
                "this lifecycle handed its endpoint slot to an endpoint user that is still alive; drop that user before taking the slot again"
            );
        }
        match parked {
            Some(parked) => {
                self.slot_held.store(true, Ordering::Release);
                (parked, false)
            }
            None => {
                self.handed.store(true, Ordering::Release);
                let guard = SlotGuard {
                    held: SLOT
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner),
                    release: Some(Box::new({
                        let handed = Arc::clone(&self.handed);
                        let slot_held = Arc::clone(&self.slot_held);
                        move || {
                            slot_held.store(false, Ordering::Release);
                            handed.store(false, Ordering::Release);
                        }
                    })),
                };
                self.slot_held.store(true, Ordering::Release);
                (guard, true)
            }
        }
    }

    /// Park the taken guard on this lifecycle until checked shutdown or drop.
    pub fn hold_slot(&self, guard: SlotGuard) {
        *self.slot.lock().expect("the slot registry") = Some(guard);
    }

    /// Release a parked guard once this lifecycle's checked shutdown completed.
    pub fn release_slot(&self) {
        *self.slot.lock().expect("the slot registry") = None;
    }

    /// Whether a slot guard from this lifecycle is still live, whether parked
    /// here or held by an endpoint user such as a stand-in.
    pub fn owns_endpoint(&self) -> bool {
        self.slot_held.load(Ordering::Acquire)
    }

    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }
    fn artifact(&self) -> PathBuf {
        self.root.join("cleanup-failure.txt")
    }
    fn checked_failure(&self, error: io::Error) -> io::Error {
        self.failed.store(true, Ordering::Release);
        let text = format!(
            "cleanup failed: {error}\ndiagnostic location: {}\npossible residual: an unresponsive detached daemon or an unowned descendant may still be running; the harness does not reclaim it on any host and CI does not promise to",
            self.artifact().display()
        );
        let retained = format!("{text}\n{}", self.owners.diagnostics());
        match fs::write(self.artifact(), retained) {
            Ok(()) => io::Error::new(error.kind(), text),
            Err(write) => io::Error::new(
                error.kind(),
                format!("{text}\ncleanup diagnostics could not be written: {write}"),
            ),
        }
    }
    fn remove_root(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.root) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
    /// Idempotent success; failures leave owners and artifacts for a checked retry.
    pub fn shutdown(&self, mut stop: Command, mut status: Command) -> io::Result<()> {
        if self.is_done() {
            return Ok(());
        }
        let deadline = Instant::now() + CLEANUP;
        let mut failure: Option<io::Error> = None;
        let mut report = |error: io::Error| {
            if failure.is_none() {
                failure = Some(error);
            }
        };
        let direct = match self.owners.live_daemon_roots(deadline) {
            Ok(live) => live != 0,
            Err(error) => {
                report(error);
                false
            }
        };
        if self.owns_endpoint() {
            let held = match lock_free(&self.lock) {
                Ok(free) => !free,
                Err(error) => {
                    report(error);
                    true
                }
            };
            if held {
                let confirmed_stopped = match observe(&mut status, &self.owners, deadline) {
                    Ok(running) => !running,
                    Err(error) => {
                        report(error);
                        false
                    }
                };
                if !confirmed_stopped {
                    stop.owned_by(self.owners.clone())
                        .budget(STOP)
                        .deadline(deadline.min(Instant::now() + STOP));
                    match stop.output() {
                        Ok(output) => {
                            if let Err(error) = stopped(&output) {
                                if !direct {
                                    report(error);
                                }
                            }
                        }
                        Err(error) => {
                            if !direct {
                                report(io::Error::other(format!(
                                    "daemon stop did not complete inside its budget: {error}"
                                )));
                            }
                        }
                    }
                }
            }
        }
        if let Err(error) = self.owners.shutdown(deadline) {
            report(error);
        }
        if self.owns_endpoint() {
            let settle = deadline.min(Instant::now() + STOP);
            let mut unsettled: Option<io::Error> = None;
            loop {
                let observed = observe(&mut status, &self.owners, deadline.min(settle));
                let settled = match observed {
                    Ok(true) => {
                        report(io::Error::other(
                            "the daemon still reports running after shutdown",
                        ));
                        break;
                    }
                    Ok(false) => match lock_free(&self.lock) {
                        Ok(true) => Ok(()),
                        Ok(false) => Err(io::Error::other(
                            "the sandbox lock remains held after shutdown",
                        )),
                        Err(error) => Err(error),
                    },
                    Err(error) => Err(error),
                };
                match settled {
                    Ok(()) => break,
                    Err(error) => {
                        unsettled.get_or_insert(error);
                        if Instant::now() >= settle {
                            if let Some(error) = unsettled.take() {
                                report(error);
                            }
                            break;
                        }
                        std::thread::sleep(
                            Duration::from_millis(20)
                                .min(settle.saturating_duration_since(Instant::now())),
                        );
                    }
                }
            }
        }
        if let Err(error) = self.owners.shutdown(deadline) {
            report(error);
        }
        if let Some(error) = failure {
            return Err(self.checked_failure(error));
        }
        if let Err(error) = self.remove_root() {
            return Err(self.checked_failure(error));
        }
        self.release_slot();
        self.done.store(true, Ordering::Release);
        Ok(())
    }
}
impl Drop for Lifecycle {
    fn drop(&mut self) {
        if self.is_done() {
            return;
        }
        let deadline = Instant::now() + Duration::from_millis(250);
        let result = self
            .owners
            .shutdown(deadline - Duration::from_millis(50))
            .and_then(|()| {
                if self.owns_root.load(Ordering::Acquire) && !self.owns_endpoint() {
                    return Ok(());
                }
                match lock_free(&self.lock)? {
                    true => Ok(()),
                    false => Err(io::Error::other(
                        "the sandbox lock remains held; artifacts retained for a checked retry",
                    )),
                }
            })
            .and_then(
                |()| match self.failed.load(Ordering::Acquire) || self.artifact().exists() {
                    true => Ok(()),
                    false if !self.owns_root.load(Ordering::Acquire) => Ok(()),
                    false => self.remove_root(),
                },
            );
        match result {
            Ok(()) => {}
            Err(error) => {
                let message = self.checked_failure(error);
                // stderr can itself be a blocked pipe. A diagnostic writer may not
                // hold Drop indefinitely; failing paths retain their artifact root.
                let writer = std::thread::spawn(move || eprintln!("{message}"));
                while !writer.is_finished() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
    }
}
