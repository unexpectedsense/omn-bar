//! The CPU and memory readings behind the two wheels, and the pure parsers for `/proc`.
//!
//! The kernel's counters are plain text, so the arithmetic that turns two reads of `/proc/stat`
//! into a percentage and one read of `/proc/meminfo` into another is tested here, without a
//! thread and without touching the filesystem. A backend reads the files and a provider samples
//! them on their own intervals.

use std::fmt;

pub mod service;
pub mod view;
pub(crate) mod previews;

pub(crate) use service::{backend, provider};
pub(crate) use view::wheel;

/// One sample of both meters. `None` is a meter with no trustworthy reading, which the wheel
/// paints as `--`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub cpu: Option<i32>,
    pub ram: Option<i32>,
}

/// The aggregate `cpu` counters from one `/proc/stat` read, in jiffies.
///
/// The guest counters are left out: the kernel already counts guest time inside `user` and
/// `nice`, so adding them again would count the same work twice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

impl CpuTimes {
    /// Every counter, which is the time the CPU spent in any state.
    pub fn total(self) -> u64 {
        self.user
            + self.nice
            + self.system
            + self.idle
            + self.iowait
            + self.irq
            + self.softirq
            + self.steal
    }

    /// The time the CPU was not doing work: idle plus waiting on I/O.
    pub fn idle(self) -> u64 {
        self.idle + self.iowait
    }
}

/// What `/proc/meminfo` says about the physical memory, in KiB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub total_kib: u64,
    /// `MemAvailable` when the kernel reports it, or [`Memory::fallback_available`] otherwise.
    pub available_kib: u64,
}

/// A read that cannot be turned into a reading, with the reason for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParseError {}

/// Reads the aggregate line of `/proc/stat`. The per-CPU lines (`cpu0`, `cpu1`, …) are ignored.
pub fn parse_cpu(text: &str) -> Result<CpuTimes, ParseError> {
    let line = text
        .lines()
        .find(|line| line.starts_with("cpu "))
        .ok_or_else(|| ParseError("stat has no aggregate cpu line".to_owned()))?;
    let counters = line
        .split_whitespace()
        .skip(1)
        .map(|field| {
            field
                .parse::<u64>()
                .map_err(|_| ParseError(format!("bad cpu counter {field:?}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if counters.len() < 4 {
        return Err(ParseError(format!(
            "the cpu line has {} counters, at least 4 are needed",
            counters.len()
        )));
    }
    let at = |index: usize| counters.get(index).copied().unwrap_or(0);
    Ok(CpuTimes {
        user: at(0),
        nice: at(1),
        system: at(2),
        idle: at(3),
        iowait: at(4),
        irq: at(5),
        softirq: at(6),
        steal: at(7),
    })
}

/// The share of the elapsed CPU time that was not idle, between two reads. `None` when no time
/// passed or the counters went backwards (a reboot or a wrap the kernel does not produce).
pub fn cpu_percent(previous: CpuTimes, current: CpuTimes) -> Option<i32> {
    let total = current.total().saturating_sub(previous.total());
    if total == 0 {
        return None;
    }
    let idle = current.idle().saturating_sub(previous.idle());
    let busy = 100.0 * (1.0 - idle as f64 / total as f64);
    Some((busy.round() as i32).clamp(0, 100))
}

/// One `Key: value kB` line of `/proc/meminfo`.
fn kib(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (name, rest) = line.split_once(':')?;
        if name.trim() != key {
            return None;
        }
        rest.split_whitespace().next()?.parse().ok()
    })
}

/// Reads `MemTotal` and `MemAvailable` from `/proc/meminfo`.
pub fn parse_memory(text: &str) -> Result<Memory, ParseError> {
    let total_kib = kib(text, "MemTotal")
        .filter(|&total| total > 0)
        .ok_or_else(|| ParseError("meminfo has no usable MemTotal".to_owned()))?;
    let available_kib = match kib(text, "MemAvailable") {
        Some(available) => available,
        None => {
            // Kernels before 3.14 have no MemAvailable; the file's own approximation is free
            // plus reclaimable cache, minus the shared pages already counted in it.
            let free = kib(text, "MemFree").ok_or_else(|| {
                ParseError("meminfo has neither MemAvailable nor MemFree".to_owned())
            })?;
            free.saturating_add(kib(text, "Buffers").unwrap_or(0))
                .saturating_add(kib(text, "Cached").unwrap_or(0))
                .saturating_add(kib(text, "SReclaimable").unwrap_or(0))
                .saturating_sub(kib(text, "Shmem").unwrap_or(0))
        }
    };
    Ok(Memory {
        total_kib,
        available_kib,
    })
}

/// The share of the physical memory in use, rounded to the wheel's integer.
pub fn memory_percent(memory: Memory) -> i32 {
    if memory.total_kib == 0 {
        return 0;
    }
    let used = memory.total_kib.saturating_sub(memory.available_kib);
    let percent = 100.0 * used as f64 / memory.total_kib as f64;
    (percent.round() as i32).clamp(0, 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(user: u64, idle: u64) -> CpuTimes {
        CpuTimes {
            user,
            idle,
            ..CpuTimes::default()
        }
    }

    fn meminfo(available: &str) -> String {
        format!(
            "MemTotal:        7964424 kB\n\
             MemFree:          168436 kB\n\
             Buffers:           19128 kB\n\
             Cached:          3403540 kB\n\
             SwapCached:       123876 kB\n\
             Shmem:            842320 kB\n\
             SReclaimable:     127440 kB\n\
             {available}"
        )
    }

    #[test]
    fn the_real_stat_fixture_parses_the_aggregate_line() {
        let cpu = parse_cpu(include_str!("../../tests/fixtures/proc-stat")).unwrap();
        assert_eq!(
            cpu,
            CpuTimes {
                user: 1379024,
                nice: 15,
                system: 223757,
                idle: 6748902,
                iowait: 2275824,
                irq: 84885,
                softirq: 41764,
                steal: 0,
            }
        );
    }

    #[test]
    fn a_stat_without_the_aggregate_line_is_an_error() {
        let text = "cpu0 1 2 3 4 5 6 7 0 0 0\ncpu1 1 2 3 4 5 6 7 0 0 0\n";
        assert!(parse_cpu(text).is_err());
    }

    #[test]
    fn a_malformed_counter_is_an_error() {
        assert!(parse_cpu("cpu  1 2 oops 4 5 6 7 0 0 0\n").is_err());
    }

    #[test]
    fn an_older_kernel_defaults_the_counters_it_does_not_report() {
        let cpu = parse_cpu("cpu  10 0 5 85\n").unwrap();
        assert_eq!(
            cpu,
            CpuTimes {
                user: 10,
                system: 5,
                idle: 85,
                ..CpuTimes::default()
            }
        );
    }

    #[test]
    fn the_elapsed_idle_share_leaves_the_used_percent() {
        let previous = CpuTimes {
            user: 1000,
            idle: 1000,
            ..CpuTimes::default()
        };
        let current = CpuTimes {
            user: 1250,
            idle: 1750,
            ..CpuTimes::default()
        };
        assert_eq!(cpu_percent(previous, current), Some(25));
    }

    #[test]
    fn waiting_on_io_counts_as_idle() {
        let previous = times(100, 900);
        let current = CpuTimes {
            user: 300,
            idle: 1300,
            iowait: 200,
            ..CpuTimes::default()
        };
        // 800 jiffies passed, 600 of them idle or waiting: 25% busy.
        assert_eq!(cpu_percent(previous, current), Some(25));
    }

    #[test]
    fn a_read_without_elapsed_time_yields_no_percent() {
        let cpu = times(500, 500);
        assert_eq!(cpu_percent(cpu, cpu), None);
        let later = times(500, 500);
        assert_eq!(cpu_percent(later, cpu), None);
        assert_eq!(cpu_percent(times(2000, 1000), times(1000, 1000)), None);
    }

    #[test]
    fn the_percent_stays_inside_the_wheel_range() {
        let previous = times(0, 0);
        assert_eq!(cpu_percent(previous, times(1000, 0)), Some(100));
        assert_eq!(cpu_percent(previous, times(0, 999)), Some(0));
        assert_eq!(cpu_percent(previous, times(0, 1000)), Some(0));
    }

    #[test]
    fn the_real_meminfo_fixture_parses_total_and_available() {
        assert_eq!(
            parse_memory(include_str!("../../tests/fixtures/proc-meminfo")).unwrap(),
            Memory {
                total_kib: 7964424,
                available_kib: 2477988,
            }
        );
    }

    #[test]
    fn the_real_meminfo_fixture_matches_free() {
        // `free -m` at the same moment: 7964424 KiB total, 2477988 KiB available, 69% used.
        let memory = parse_memory(include_str!("../../tests/fixtures/proc-meminfo")).unwrap();
        assert_eq!(memory_percent(memory), 69);
    }

    #[test]
    fn an_older_kernel_falls_back_to_free_buffers_cache_and_reclaimable() {
        let memory = parse_memory(&meminfo("")).unwrap();
        assert_eq!(
            memory,
            Memory {
                total_kib: 7964424,
                // 168436 + 19128 + 3403540 + 127440 - 842320
                available_kib: 2876224,
            }
        );
    }

    #[test]
    fn the_fallback_subtracts_shared_memory() {
        let text = "MemTotal: 2000 kB\n\
                    MemFree: 100 kB\n\
                    Buffers: 100 kB\n\
                    Cached: 600 kB\n\
                    SReclaimable: 300 kB\n\
                    Shmem: 200 kB\n";
        let memory = parse_memory(text).unwrap();
        assert_eq!(memory.available_kib, 900);
        assert_eq!(memory_percent(memory), 55);
    }

    #[test]
    fn a_meminfo_without_total_is_an_error() {
        assert!(parse_memory("MemFree: 100 kB\nMemAvailable: 50 kB\n").is_err());
    }

    #[test]
    fn a_meminfo_without_available_or_free_is_an_error() {
        assert!(parse_memory("MemTotal: 2000 kB\n").is_err());
    }

    #[test]
    fn a_meminfo_with_only_free_falls_back_to_it() {
        let memory = parse_memory("MemTotal: 2000 kB\nMemFree: 100 kB\n").unwrap();
        assert_eq!(memory.available_kib, 100);
    }

    #[test]
    fn available_is_clamped_to_total() {
        let memory = Memory {
            total_kib: 1000,
            available_kib: 2000,
        };
        assert_eq!(memory_percent(memory), 0);
    }

    #[test]
    fn the_memory_percent_rounds_to_the_nearest_integer() {
        assert_eq!(
            memory_percent(Memory {
                total_kib: 1000,
                available_kib: 505,
            }),
            50
        );
        assert_eq!(
            memory_percent(Memory {
                total_kib: 1000,
                available_kib: 500,
            }),
            50
        );
        assert_eq!(
            memory_percent(Memory {
                total_kib: 1000,
                available_kib: 501,
            }),
            50
        );
    }
}
