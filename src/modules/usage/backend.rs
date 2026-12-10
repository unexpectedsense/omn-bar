//! The system side of the CPU and memory readings: the [`Backend`] trait and the `/proc` reader.
//!
//! Keeping the file reads behind a trait lets the sampler's tests replay a scripted sequence of
//! good and bad reads without touching the machine. [`Proc::open`] points at the two real files.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::modules::usage::{CpuTimes, Memory, parse_cpu, parse_memory};

/// The aggregate CPU counters.
pub const STAT_PATH: &str = "/proc/stat";
/// The physical memory summary.
pub const MEMINFO_PATH: &str = "/proc/meminfo";

/// A read that failed, with the path and the reason for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// What the sampler needs from the machine.
pub trait Backend: Send {
    fn cpu_times(&mut self) -> Result<CpuTimes, Error>;
    fn memory(&mut self) -> Result<Memory, Error>;
}

/// The real files under `/proc`.
pub struct Proc {
    stat: PathBuf,
    meminfo: PathBuf,
}

impl Proc {
    pub fn open() -> Proc {
        Proc {
            stat: PathBuf::from(STAT_PATH),
            meminfo: PathBuf::from(MEMINFO_PATH),
        }
    }

    /// The same reader pointed at another pair of files, for the missing-file test.
    #[cfg(test)]
    fn at(stat: &Path, meminfo: &Path) -> Proc {
        Proc {
            stat: stat.to_path_buf(),
            meminfo: meminfo.to_path_buf(),
        }
    }

    fn text(path: &Path) -> Result<String, Error> {
        std::fs::read_to_string(path).map_err(|error| Error(format!("{}: {error}", path.display())))
    }
}

impl Backend for Proc {
    fn cpu_times(&mut self) -> Result<CpuTimes, Error> {
        let text = Self::text(&self.stat)?;
        parse_cpu(&text).map_err(|error| Error(format!("{}: {error}", self.stat.display())))
    }

    fn memory(&mut self) -> Result<Memory, Error> {
        let text = Self::text(&self.meminfo)?;
        parse_memory(&text).map_err(|error| Error(format!("{}: {error}", self.meminfo.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_real_proc_files_are_readable() {
        let mut proc = Proc::open();
        let cpu = proc.cpu_times().unwrap();
        assert!(cpu.total() > 0, "{cpu:?}");
        let memory = proc.memory().unwrap();
        assert!(memory.total_kib > 0, "{memory:?}");
        assert!(memory.available_kib <= memory.total_kib, "{memory:?}");
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let mut proc = Proc::at(
            Path::new("/nonexistent/proc/stat"),
            Path::new("/nonexistent/proc/meminfo"),
        );
        assert!(proc.cpu_times().is_err());
        assert!(proc.memory().is_err());
    }
}
