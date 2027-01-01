//! Worker threads for work that must stay off the event loop thread. M4.2.
//!
//! The M3 rule (see `src/app/mod.rs`) is that a request never runs on the
//! loop thread, because `Client::execute` sleeps while it waits out rate
//! limits and backoff. This module holds the other half of that rule: one
//! thread per job, a shared cancellation token, and a completion message
//! the loop drains without blocking.
//!
//! Shape of a job:
//!
//! 1. The runner calls `App::begin_wait`, which returns a `WaitHandle`
//!    (a `WaitId` plus a `CancellationToken`).
//! 2. The runner calls `Worker::spawn` with a boxed job closure. The
//!    closure receives the token and returns a `JobOutcome`.
//! 3. Esc sets the token. Cancellation is cooperative: the job checks the
//!    token between attempts, and `Client::execute_cancellable` checks it
//!    before each attempt and during each backoff sleep.
//! 4. The worker sends a `Completion` and exits. The loop picks it up with
//!    `Worker::try_recv` and calls `App::finish_wait` with the same
//!    `WaitId`. A completion whose id no longer matches the current wait is
//!    dropped, so a stale worker cannot clear a newer wait.
//!
//! This module has no HTTP knowledge and no terminal knowledge. Workers
//! never outlive the `Worker` value: `Worker::drop` cancels and joins.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

/// Identifier for one wait and its worker. A newtype so a wait id is never
/// a bare integer. Ids start at 1, so 0 is never a valid id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WaitId(u64);

/// Source of wait ids for the process.
static NEXT_WAIT_ID: AtomicU64 = AtomicU64::new(1);

impl WaitId {
    /// A wait id that has not been handed out before in this process.
    pub fn next() -> Self {
        WaitId(NEXT_WAIT_ID.fetch_add(1, Ordering::SeqCst))
    }

    /// The underlying number, for logs and tests.
    pub fn value(self) -> u64 {
        self.0
    }
}

impl fmt::Display for WaitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Cooperative cancellation flag shared by the event loop and a worker.
/// Cheap to clone; every clone refers to the same flag.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    flag: Arc<AtomicBool>,
}

impl CancellationToken {
    /// A token that is not cancelled.
    pub fn new() -> Self {
        CancellationToken::default()
    }

    /// Ask the worker to stop. Safe to call from the loop thread at any
    /// time, and safe to call more than once.
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    /// True once cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

/// A job failure: what failed and what to do next, in one line of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFailure(String);

impl JobFailure {
    pub fn new(text: impl Into<String>) -> Self {
        JobFailure(text.into())
    }

    /// The message, already phrased for the footer.
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a job produced. `T` is the payload the loop can use; the shell
/// uses `OfficialPayload` (a status line or a parsed Region or World
/// summary, M4.3a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcome<T> {
    /// The job finished and produced a value.
    Done(T),
    /// The job failed. The message states what failed and what to do next.
    Failed(JobFailure),
    /// The job stopped because the token was cancelled. No value is used.
    Cancelled,
}

/// One unit of work, run once on its own thread.
pub type Job<T> = Box<dyn FnOnce(&CancellationToken) -> JobOutcome<T> + Send + 'static>;

/// A finished job, sent from its worker thread to the loop.
#[derive(Debug)]
pub struct Completion<T> {
    id: WaitId,
    outcome: JobOutcome<T>,
}

impl<T> Completion<T> {
    /// The wait this completion belongs to.
    pub fn id(&self) -> WaitId {
        self.id
    }

    /// The outcome, consuming the completion.
    pub fn into_outcome(self) -> JobOutcome<T> {
        self.outcome
    }
}

/// Error returned when a worker thread cannot be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerError {
    /// The thread could not be created. The reason comes from the OS.
    SpawnFailed(String),
}

impl fmt::Display for WorkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorkerError::SpawnFailed(reason) => write!(
                f,
                "could not start a worker thread: {reason}. Close other programs and try again."
            ),
        }
    }
}

impl std::error::Error for WorkerError {}

/// A worker thread this process started, kept so it can be cancelled and
/// joined.
struct Running {
    token: CancellationToken,
    handle: JoinHandle<()>,
}

/// Owns the worker threads of one event loop.
///
/// At most one job is started at a time by the shell, but a cancelled job
/// may still be finishing its current attempt when a new one starts, so
/// more than one thread can be alive briefly. `spawn` therefore tracks a
/// list, and `try_recv` reaps threads that have exited.
pub struct Worker<T> {
    sender: Sender<Completion<T>>,
    receiver: Receiver<Completion<T>>,
    running: Vec<Running>,
}

impl<T> Worker<T> {
    /// A worker with no threads running.
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Worker {
            sender,
            receiver,
            running: Vec::new(),
        }
    }

    /// The next completion, or None when no job has finished. Never blocks,
    /// so the loop can call it every pass.
    pub fn try_recv(&mut self) -> Option<Completion<T>> {
        let next = match self.receiver.try_recv() {
            Ok(completion) => Some(completion),
            // A disconnected channel means no worker can send again. The
            // loop keeps running; it simply never receives completions.
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        };
        self.reap_finished();
        next
    }

    /// Number of worker threads still alive. Used by tests and by the loop
    /// when it reports shutdown.
    pub fn active(&mut self) -> usize {
        self.reap_finished();
        self.running.len()
    }

    /// Request cancellation of every running job.
    pub fn cancel_all(&mut self) {
        for running in &self.running {
            running.token.cancel();
        }
    }

    /// Cancel every running job and wait for the threads to exit.
    /// Called before the terminal is restored, so no worker is still
    /// holding network or console state.
    pub fn shutdown(&mut self) {
        self.cancel_all();
        for running in self.running.drain(..) {
            // A panic inside a job is not expected: jobs return typed
            // errors. If one happened, the thread is already dead and the
            // join error carries nothing the user can act on.
            let _ = running.handle.join();
        }
    }

    fn reap_finished(&mut self) {
        let mut index = 0;
        while index < self.running.len() {
            if self.running[index].handle.is_finished() {
                let running = self.running.remove(index);
                let _ = running.handle.join();
            } else {
                index += 1;
            }
        }
    }
}

impl<T: Send + 'static> Worker<T> {
    /// Start a job on its own thread. The token is kept so `cancel_all` and
    /// `drop` can stop the job; the closure gets its own clone.
    pub fn spawn(
        &mut self,
        id: WaitId,
        token: CancellationToken,
        job: Job<T>,
    ) -> Result<(), WorkerError> {
        let sender = self.sender.clone();
        let thread_token = token.clone();
        let handle = thread::Builder::new()
            .name(format!("nstui-worker-{}", id.value()))
            .spawn(move || {
                let outcome = job(&thread_token);
                // A send error means the loop and its receiver are gone.
                // Nothing is left to report to, so the exit is quiet.
                let _ = sender.send(Completion { id, outcome });
            })
            .map_err(|err| WorkerError::SpawnFailed(err.to_string()))?;
        self.running.push(Running { token, handle });
        Ok(())
    }
}

impl<T> Default for Worker<T> {
    fn default() -> Self {
        Worker::new()
    }
}

impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::{CancellationToken, JobFailure, JobOutcome, WaitId, Worker};
    use std::time::{Duration, Instant};

    #[test]
    fn wait_ids_are_distinct_and_start_at_one() {
        let first = WaitId::next();
        let second = WaitId::next();
        assert_ne!(first, second);
        assert!(first.value() >= 1);
        assert!(second.value() > first.value());
    }

    #[test]
    fn completed_job_reports_its_value_and_id() {
        let mut worker: Worker<u32> = Worker::new();
        let id = WaitId::next();
        let token = CancellationToken::new();
        let spawned = worker.spawn(id, token, Box::new(|_| JobOutcome::Done(7)));
        assert!(spawned.is_ok(), "spawn must succeed");

        let completion = wait_for_completion(&mut worker);
        assert_eq!(completion.id(), id);
        assert_eq!(completion.into_outcome(), JobOutcome::Done(7));
        // The thread is joined once it has reported.
        assert_eq!(worker.active(), 0);
    }

    #[test]
    fn failed_and_cancelled_outcomes_are_distinct() {
        let mut worker: Worker<u32> = Worker::new();
        let id = WaitId::next();
        let token = CancellationToken::new();
        let spawned = worker.spawn(
            id,
            token,
            Box::new(|_| JobOutcome::Failed(JobFailure::new("no nation configured."))),
        );
        assert!(spawned.is_ok(), "spawn must succeed");
        let outcome = wait_for_completion(&mut worker).into_outcome();
        match outcome {
            JobOutcome::Failed(failure) => assert_eq!(failure.message(), "no nation configured."),
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    #[test]
    fn cancel_stops_a_cooperative_job() {
        let mut worker: Worker<()> = Worker::new();
        let id = WaitId::next();
        let token = CancellationToken::new();
        let spawned = worker.spawn(
            id,
            token,
            Box::new(|cancel| {
                // The job only finishes through the token, so this test does
                // not depend on the cancel call landing at a particular time.
                while !cancel.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                JobOutcome::Cancelled
            }),
        );
        assert!(spawned.is_ok(), "spawn must succeed");
        worker.cancel_all();
        assert_eq!(
            wait_for_completion(&mut worker).into_outcome(),
            JobOutcome::Cancelled
        );
    }

    #[test]
    fn try_recv_returns_none_while_a_job_runs() {
        let mut worker: Worker<()> = Worker::new();
        let id = WaitId::next();
        let token = CancellationToken::new();
        let spawned = worker.spawn(
            id,
            token,
            Box::new(|_| {
                std::thread::sleep(Duration::from_millis(60));
                JobOutcome::Done(())
            }),
        );
        assert!(spawned.is_ok(), "spawn must succeed");
        // Non-blocking: a job still running must not be reported.
        assert!(worker.try_recv().is_none());
        assert_eq!(
            wait_for_completion(&mut worker).into_outcome(),
            JobOutcome::Done(())
        );
    }

    #[test]
    fn shutdown_joins_the_remaining_thread() {
        let mut worker: Worker<()> = Worker::new();
        let id = WaitId::next();
        let token = CancellationToken::new();
        let spawned = worker.spawn(
            id,
            token,
            Box::new(|cancel| {
                while !cancel.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                JobOutcome::Cancelled
            }),
        );
        assert!(spawned.is_ok(), "spawn must succeed");
        worker.shutdown();
        assert_eq!(worker.active(), 0);
        // The completion the job produced is still readable after shutdown.
        assert!(matches!(
            worker
                .try_recv()
                .map(|completion| completion.into_outcome()),
            Some(JobOutcome::Cancelled)
        ));
    }

    /// Poll a worker until it reports, with a bound so a broken worker
    /// fails the test instead of hanging it.
    fn wait_for_completion<T: Send + 'static>(worker: &mut Worker<T>) -> super::Completion<T> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(completion) = worker.try_recv() {
                return completion;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the worker did not report within 5 seconds");
    }
}
