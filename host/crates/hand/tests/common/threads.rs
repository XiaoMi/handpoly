//! Retained workers report completion before checked artifact removal.

use super::process::{lock_until, Registry};
use std::io;
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub struct ThreadResource {
    core: Arc<Mutex<Core>>,
    emergency: bool,
    registry: Registry,
}
struct Core {
    stop: Option<Box<dyn FnOnce() + Send>>,
    handle: Option<JoinHandle<()>>,
    completed: mpsc::Receiver<()>,
}
impl Core {
    fn shutdown(&mut self, deadline: Instant) -> io::Result<()> {
        if self.handle.is_none() {
            return Ok(());
        }
        if let Some(stop) = self.stop.take() {
            stop();
        }
        while self
            .handle
            .as_ref()
            .is_some_and(|handle| !handle.is_finished())
        {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "worker cleanup deadline exhausted",
                ));
            }
            thread::sleep(
                Duration::from_millis(2).min(deadline.saturating_duration_since(Instant::now())),
            );
        }
        self.completed.try_recv().map_err(|error| {
            io::Error::other(format!(
                "worker did not report successful completion: {error}"
            ))
        })?;
        // No join, including on failure: the body must already have released its IO.
        self.handle.take();
        Ok(())
    }
}
impl ThreadResource {
    pub fn retain(
        registry: &Registry,
        handle: JoinHandle<()>,
        completed: mpsc::Receiver<()>,
        stop: impl FnOnce() + Send + 'static,
    ) -> Self {
        let core = Arc::new(Mutex::new(Core {
            stop: Some(Box::new(stop)),
            handle: Some(handle),
            completed,
        }));
        let retained = Arc::clone(&core);
        registry.register(move |deadline| lock_until(&retained, deadline)?.shutdown(deadline));
        Self {
            core,
            emergency: true,
            registry: registry.clone(),
        }
    }
    /// Transfer wrapper teardown to the still-retaining registry.
    pub fn into_registry(mut self) {
        self.emergency = false;
    }
    pub fn shutdown_until(&self, deadline: Instant) -> io::Result<()> {
        lock_until(&self.core, deadline)?.shutdown(deadline)
    }
    pub fn shutdown(&self) -> io::Result<()> {
        self.shutdown_until(Instant::now() + super::process::CLEANUP)
    }
}
impl Drop for ThreadResource {
    fn drop(&mut self) {
        if self.emergency {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.shutdown_until(Instant::now() + Duration::from_millis(200))
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => self.registry.emergency_failure(&error),
                Err(_) => self
                    .registry
                    .emergency_failure(&io::Error::other("worker emergency cleanup panicked")),
            }
        }
    }
}
