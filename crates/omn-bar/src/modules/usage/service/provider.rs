//! The shared CPU/RAM sampler: one owner of the backend, the previous CPU counters and the
//! published [`Reading`].
//!
//! The thread that drives it on the two intervals lives here too, but the arithmetic and the
//! failure rules are plain methods so the tests can replay a scripted backend without sleeping.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rune::OverlayHandle;

use crate::Bar;
use crate::modules::usage::backend::{Backend, Proc};
use crate::modules::usage::{CpuTimes, Reading, cpu_percent, memory_percent};

/// How often the CPU counters are read: one sample per three seconds.
pub const CPU_INTERVAL: Duration = Duration::from_millis(3_000);
/// How often the memory summary is read: one sample per ten seconds.
pub const RAM_INTERVAL: Duration = Duration::from_millis(10_000);
/// Consecutive failed reads that turn a meter into `--`.
pub const MAX_FAILURES: u32 = 5;

/// One sampler over any backend: the last published values and the counters the next CPU share
/// needs. Both meters fail on their own, so a missing `/proc/stat` does not blank the memory.
pub struct Sampler<B: Backend> {
    backend: B,
    previous: Option<CpuTimes>,
    reading: Reading,
    cpu_failures: u32,
    ram_failures: u32,
}

impl<B: Backend> Sampler<B> {
    pub fn new(backend: B) -> Sampler<B> {
        Sampler {
            backend,
            previous: None,
            reading: Reading::default(),
            cpu_failures: 0,
            ram_failures: 0,
        }
    }

    pub fn reading(&self) -> Reading {
        self.reading
    }

    /// One CPU read: the first only takes the baseline, a later good one publishes the share of
    /// the elapsed time that was busy. Returns whether the published reading changed.
    pub fn sample_cpu(&mut self) -> bool {
        match self.backend.cpu_times() {
            Ok(current) => {
                let recovering = self.cpu_failures > 0;
                self.cpu_failures = 0;
                let previous = self.previous.replace(current);
                // After a run of failures the old counters are too far away to compare: this
                // read only re-establishes the baseline, so a suspend or a reboot is not counted.
                if recovering {
                    if self.reading.cpu.is_none() {
                        eprintln!("omn-bar: reading the CPU again");
                    }
                    return false;
                }
                let Some(previous) = previous else {
                    return false;
                };
                match cpu_percent(previous, current) {
                    Some(value) => self.set_cpu(Some(value)),
                    None => false,
                }
            }
            Err(error) => {
                self.cpu_failures += 1;
                if self.cpu_failures == MAX_FAILURES {
                    eprintln!(
                        "omn-bar: could not read the CPU after {MAX_FAILURES} attempts: {error}"
                    );
                    self.set_cpu(None)
                } else {
                    false
                }
            }
        }
    }

    /// One memory read; no baseline is needed, so the first good one publishes at once.
    pub fn sample_ram(&mut self) -> bool {
        match self.backend.memory() {
            Ok(memory) => {
                let recovering = self.ram_failures > 0;
                self.ram_failures = 0;
                if recovering && self.reading.ram.is_none() {
                    eprintln!("omn-bar: reading the memory again");
                }
                self.set_ram(Some(memory_percent(memory)))
            }
            Err(error) => {
                self.ram_failures += 1;
                if self.ram_failures == MAX_FAILURES {
                    eprintln!(
                        "omn-bar: could not read the memory after {MAX_FAILURES} attempts: {error}"
                    );
                    self.set_ram(None)
                } else {
                    false
                }
            }
        }
    }

    /// Hiding the bar stops the reads; forgetting the baseline keeps the elapsed time across the
    /// pause out of the next share.
    pub fn pause(&mut self) {
        self.previous = None;
        self.cpu_failures = 0;
        self.ram_failures = 0;
    }

    fn set_cpu(&mut self, value: Option<i32>) -> bool {
        if self.reading.cpu == value {
            return false;
        }
        self.reading.cpu = value;
        true
    }

    fn set_ram(&mut self, value: Option<i32>) -> bool {
        if self.reading.ram == value {
            return false;
        }
        self.reading.ram = value;
        true
    }
}

/// What the control socket tells the sampler: the bar is visible and the reads resume, it is
/// hidden and they stop, or the process is quitting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Shown,
    Hidden,
    Stop,
}

/// The provider's inbox, cloned into the control socket's closure.
#[derive(Clone)]
pub struct Commands(Sender<Command>);

impl Commands {
    pub fn command(&self, command: Command) {
        if self.0.send(command).is_err() {
            // The provider thread has already stopped; there is no one left to tell.
        }
    }
}

pub fn channel() -> (Commands, Receiver<Command>) {
    let (commands, rx) = mpsc::channel();
    (Commands(commands), rx)
}

/// Keeps the thread joinable so the process can stop it before exiting.
pub struct Handle {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    pub fn stop(mut self) {
        if self.commands.send(Command::Stop).is_err() {
            // The receiver is gone, so the thread is already on its way out; still join it.
        }
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Spawns the one sampler for the whole process. It reads immediately, so the memory meter has a
/// value at once and the CPU meter has its baseline for the first share three seconds later.
pub fn spawn(bars: Vec<OverlayHandle<Bar>>, commands: Commands, rx: Receiver<Command>) -> Handle {
    let thread = thread::spawn(move || run(Proc::open(), bars, rx));
    Handle {
        commands: commands.0,
        thread: Some(thread),
    }
}

// This is a native thread, so a monotonic `Instant` is the right clock: the rune clock is for
// the headless frame loop, where the wall clock can jump.
#[allow(clippy::disallowed_methods)]
fn run<B: Backend>(backend: B, bars: Vec<OverlayHandle<Bar>>, rx: Receiver<Command>) {
    let mut sampler = Sampler::new(backend);
    let mut visible = true;
    let mut cpu_due = Instant::now();
    let mut ram_due = Instant::now();
    loop {
        // Hidden, the thread waits for the socket; the long wait is only the timeout, never a
        // read, since the counters would otherwise include the whole pause.
        let wait = if visible {
            cpu_due
                .min(ram_due)
                .saturating_duration_since(Instant::now())
        } else {
            Duration::from_secs(3600)
        };
        match rx.recv_timeout(wait) {
            Ok(Command::Shown) => {
                if !visible {
                    visible = true;
                    sampler.pause();
                    cpu_due = Instant::now();
                    ram_due = Instant::now();
                }
            }
            Ok(Command::Hidden) => {
                if visible {
                    visible = false;
                    sampler.pause();
                }
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !visible {
            continue;
        }
        let now = Instant::now();
        let mut changed = false;
        if now >= cpu_due {
            changed |= sampler.sample_cpu();
            cpu_due = now + CPU_INTERVAL;
        }
        if now >= ram_due {
            changed |= sampler.sample_ram();
            ram_due = now + RAM_INTERVAL;
        }
        if changed {
            publish(&bars, sampler.reading());
        }
    }
}

/// Hands one reading to every bar, redrawing only the displays whose value changed.
fn publish(bars: &[OverlayHandle<Bar>], reading: Reading) {
    for bar in bars {
        bar.update_if(move |state: &mut Bar, _| {
            if state.usage == reading {
                false
            } else {
                state.usage = reading;
                true
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::modules::usage::Memory;
    use crate::modules::usage::backend::Error as BackendError;

    fn times(user: u64, idle: u64) -> CpuTimes {
        CpuTimes {
            user,
            idle,
            ..CpuTimes::default()
        }
    }

    fn failed() -> BackendError {
        BackendError("scripted failure".to_owned())
    }

    /// A backend that replays the scripted reads in order.
    struct Fake {
        cpu: VecDeque<Result<CpuTimes, BackendError>>,
        memory: VecDeque<Result<Memory, BackendError>>,
    }

    impl Fake {
        fn new(
            cpu: impl IntoIterator<Item = Result<CpuTimes, BackendError>>,
            memory: impl IntoIterator<Item = Result<Memory, BackendError>>,
        ) -> Fake {
            Fake {
                cpu: cpu.into_iter().collect(),
                memory: memory.into_iter().collect(),
            }
        }
    }

    impl Backend for Fake {
        fn cpu_times(&mut self) -> Result<CpuTimes, BackendError> {
            self.cpu.pop_front().unwrap_or_else(|| Err(failed()))
        }

        fn memory(&mut self) -> Result<Memory, BackendError> {
            self.memory.pop_front().unwrap_or_else(|| Err(failed()))
        }
    }

    fn sampler(
        cpu: impl IntoIterator<Item = Result<CpuTimes, BackendError>>,
        memory: impl IntoIterator<Item = Result<Memory, BackendError>>,
    ) -> Sampler<Fake> {
        Sampler::new(Fake::new(cpu, memory))
    }

    fn good_memory() -> Result<Memory, BackendError> {
        Ok(Memory {
            total_kib: 1000,
            available_kib: 750,
        })
    }

    #[test]
    fn the_first_cpu_read_only_takes_the_baseline() {
        let mut sampler = sampler([Ok(times(1000, 1000)), Ok(times(1250, 1750))], []);
        assert!(!sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, None);
        assert!(sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, Some(25));
    }

    #[test]
    fn five_failed_cpu_reads_blank_the_meter() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
            [],
        );
        assert!(!sampler.sample_cpu());
        assert!(sampler.sample_cpu());
        for _ in 0..4 {
            assert!(!sampler.sample_cpu());
        }
        assert_eq!(sampler.reading().cpu, Some(25));
        assert!(sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, None);
    }

    #[test]
    fn a_transient_failure_keeps_the_last_cpu_value() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
            [],
        );
        sampler.sample_cpu();
        sampler.sample_cpu();
        for _ in 0..4 {
            sampler.sample_cpu();
        }
        assert_eq!(sampler.reading().cpu, Some(25));
    }

    #[test]
    fn a_recovery_after_failures_starts_a_new_baseline() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Err(failed()),
                Ok(times(9000, 9000)),
                Ok(times(9500, 9500)),
            ],
            [],
        );
        sampler.sample_cpu();
        sampler.sample_cpu();
        sampler.sample_cpu();
        // The stale interval may hide a suspend or a reboot, so this read is only a baseline.
        assert!(!sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, Some(25));
        assert!(sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, Some(50));
    }

    #[test]
    fn the_first_memory_read_is_published_at_once() {
        let mut sampler = sampler([], [good_memory()]);
        assert!(sampler.sample_ram());
        assert_eq!(sampler.reading().ram, Some(25));
    }

    #[test]
    fn five_failed_memory_reads_blank_the_ram() {
        let mut sampler = sampler(
            [],
            [
                good_memory(),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
        );
        assert!(sampler.sample_ram());
        for _ in 0..4 {
            assert!(!sampler.sample_ram());
        }
        assert_eq!(sampler.reading().ram, Some(25));
        assert!(sampler.sample_ram());
        assert_eq!(sampler.reading().ram, None);
    }

    #[test]
    fn the_two_meters_fail_independently() {
        let mut sampler = sampler(
            [
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
            [good_memory()],
        );
        for _ in 0..5 {
            sampler.sample_cpu();
        }
        assert!(sampler.sample_ram());
        assert_eq!(sampler.reading().cpu, None);
        assert_eq!(sampler.reading().ram, Some(25));
    }

    #[test]
    fn a_good_read_resets_the_consecutive_failure_count() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Ok(times(3000, 3000)),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
            [],
        );
        sampler.sample_cpu();
        sampler.sample_cpu();
        for _ in 0..4 {
            sampler.sample_cpu();
        }
        assert_eq!(sampler.reading().cpu, Some(25));
        sampler.sample_cpu();
        for _ in 0..4 {
            sampler.sample_cpu();
        }
        // The good read reset the count, so four more failures never reach five.
        assert_eq!(sampler.reading().cpu, Some(25));
    }

    #[test]
    fn pausing_forgets_the_cpu_baseline() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Ok(times(1250, 1750)),
                Ok(times(1750, 2250)),
            ],
            [],
        );
        sampler.sample_cpu();
        sampler.sample_cpu();
        sampler.pause();
        // First read after the pause is the new baseline, so the hidden interval is not counted.
        assert!(!sampler.sample_cpu());
        assert!(sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, Some(50));
    }
}
