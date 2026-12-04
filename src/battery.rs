//! The system battery, read from `/sys/class/power_supply`.
//!
//! The bar does not assume a `BAT0` or an `AC`: it scans every supply, takes the ones whose
//! `type` is `Battery`, and ignores peripherals (`scope == Device`, such as a mouse). A `Mains`
//! supply with `online == 1` says the machine is plugged in, which is what turns a bare
//! `Not charging` or `Unknown` status into [`Status::Plugged`].

use std::path::{Path, PathBuf};

/// At or below this capacity the battery draws in the warning colour.
pub const WARNING_AT: u8 = 20;
/// At or below this capacity the battery draws in the critical colour.
pub const CRITICAL_AT: u8 = 10;

/// What the battery reports it is doing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Discharging,
    Charging,
    /// Plugged in but neither charging nor full (`Not charging`, `Unknown` with mains online).
    Plugged,
    Full,
}

/// One reading for the whole machine, either a single battery or several aggregated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// Charge percentage, 0..=100.
    pub capacity: u8,
    pub status: Status,
    /// Power flow in absolute watts.
    pub power: f32,
}

/// One battery's contribution before aggregation.
struct Sample {
    capacity: u8,
    status: Status,
    power: f32,
    /// `energy_full` or `charge_full`, used to weight several batteries; `None` if absent.
    weight: Option<u64>,
}

/// The machine's battery, or `None` when it has none.
pub fn read() -> Option<Reading> {
    read_from(Path::new("/sys/class/power_supply"))
}

/// [`read`] against an injected folder, so tests can use a fake sysfs tree.
fn read_from(base: &Path) -> Option<Reading> {
    let paths: Vec<PathBuf> = std::fs::read_dir(base)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    let plugged = paths.iter().any(|path| {
        read_text(path, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("Mains"))
            && read_int(path, "online") == Some(1)
    });
    let samples: Vec<Sample> = paths
        .iter()
        .filter(|path| {
            read_text(path, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("Battery"))
                && !read_text(path, "scope")
                    .is_some_and(|scope| scope.eq_ignore_ascii_case("Device"))
        })
        .filter_map(|path| battery_at(path, plugged))
        .collect();
    aggregate(&samples)
}

/// One battery's sample, or `None` when it has no usable capacity.
fn battery_at(path: &Path, plugged: bool) -> Option<Sample> {
    let capacity = capacity_at(path)?;
    let status = match read_text(path, "status").as_deref() {
        Some(status) if status.eq_ignore_ascii_case("Charging") => Status::Charging,
        Some(status) if status.eq_ignore_ascii_case("Discharging") => Status::Discharging,
        Some(status) if status.eq_ignore_ascii_case("Full") => Status::Full,
        // `Not charging`, `Unknown`, an empty value, or no status at all.
        _ if plugged => Status::Plugged,
        _ => Status::Discharging,
    };
    let power = read_int(path, "power_now")
        .map(|micro| micro as f64 / 1e6)
        .or_else(|| {
            let current = read_int(path, "current_now")?;
            let voltage = read_int(path, "voltage_now")?;
            Some(current as f64 * voltage as f64 / 1e12)
        })
        .unwrap_or(0.0)
        .abs() as f32;
    let weight = read_int(path, "energy_full")
        .or_else(|| read_int(path, "charge_full"))
        .filter(|weight| *weight > 0)
        .map(|weight| weight as u64);
    Some(Sample { capacity, status, power, weight })
}

/// The charge percentage: `capacity` when it parses, else the energy or charge ratio.
fn capacity_at(path: &Path) -> Option<u8> {
    if let Some(capacity) = read_int(path, "capacity") {
        return Some(capacity.clamp(0, 100) as u8);
    }
    for (now, full) in [("energy_now", "energy_full"), ("charge_now", "charge_full")] {
        if let (Some(now), Some(full)) = (read_int(path, now), read_int(path, full)) {
            if full > 0 {
                let percent = now as f64 * 100.0 / full as f64;
                return Some(percent.round().clamp(0.0, 100.0) as u8);
            }
        }
    }
    None
}

/// Several samples as one reading: weighted capacity, summed power, and the strongest status.
fn aggregate(samples: &[Sample]) -> Option<Reading> {
    if samples.is_empty() {
        return None;
    }
    let total_weight: u64 = samples.iter().filter_map(|sample| sample.weight).sum();
    let capacity = if total_weight > 0 {
        let weighted: f64 = samples
            .iter()
            .map(|sample| sample.capacity as f64 * sample.weight.unwrap_or(0) as f64)
            .sum();
        (weighted / total_weight as f64).round().clamp(0.0, 100.0) as u8
    } else {
        let mean =
            samples.iter().map(|sample| sample.capacity as f64).sum::<f64>() / samples.len() as f64;
        mean.round().clamp(0.0, 100.0) as u8
    };
    let status = if samples.iter().all(|sample| sample.status == Status::Full) {
        Status::Full
    } else if samples.iter().any(|sample| sample.status == Status::Charging) {
        Status::Charging
    } else if samples
        .iter()
        .all(|sample| matches!(sample.status, Status::Plugged | Status::Full))
    {
        Status::Plugged
    } else {
        Status::Discharging
    };
    let power = samples.iter().map(|sample| sample.power as f64).sum::<f64>() as f32;
    Some(Reading { capacity, status, power })
}

/// A trimmed, non-empty file in `path`, or `None`.
fn read_text(path: &Path, name: &str) -> Option<String> {
    let text = std::fs::read_to_string(path.join(name)).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// A trimmed file parsed as an integer, or `None`.
fn read_int(path: &Path, name: &str) -> Option<i64> {
    read_text(path, name)?.parse().ok()
}

/// How often the provider reads the battery.
pub const POLL: std::time::Duration = std::time::Duration::from_secs(5);

/// The bar's battery state: the last reading and whether its tooltip is open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub reading: Option<Reading>,
    pub hovered: bool,
}

/// Whether a new reading changes what the view draws. Watts alone do not: the tooltip is the
/// only thing that shows them, and it is repainted directly while hovered instead.
pub fn repaints(old: Option<Reading>, new: Option<Reading>) -> bool {
    match (old, new) {
        (None, None) => false,
        (Some(a), Some(b)) => a.capacity != b.capacity || a.status != b.status,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    fn fake_root() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omn-bar-battery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap();
        }
    }

    #[test]
    fn a_discharging_battery_reads_capacity_and_power() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Discharging\n"),
            ("capacity", "85\n"), ("power_now", "6200000\n"),
        ]);
        let reading = read_from(&root).expect("a battery");
        assert_eq!(reading.capacity, 85);
        assert_eq!(reading.status, Status::Discharging);
        assert!((reading.power - 6.2).abs() < 1e-4);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn not_charging_with_mains_is_plugged() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Not charging\n"), ("capacity", "80\n"),
        ]);
        supply(&root, "AC", &[("type", "Mains\n"), ("online", "1\n")]);
        assert_eq!(read_from(&root).expect("a battery").status, Status::Plugged);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn a_peripheral_battery_is_ignored() {
        let root = fake_root();
        supply(&root, "hidpp_battery_0", &[
            ("type", "Battery\n"), ("scope", "Device\n"), ("capacity", "90\n"),
        ]);
        assert_eq!(read_from(&root), None);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn power_falls_back_to_current_times_voltage() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "50\n"),
            ("current_now", "1000000\n"), ("voltage_now", "12000000\n"),
        ]);
        let reading = read_from(&root).expect("a battery");
        assert!((reading.power - 12.0).abs() < 1e-4);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn capacity_falls_back_to_the_energy_ratio() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Discharging\n"),
            ("energy_now", "50\n"), ("energy_full", "100\n"),
        ]);
        assert_eq!(read_from(&root).expect("a battery").capacity, 50);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn several_batteries_are_one_weighted_reading() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Charging\n"), ("capacity", "80\n"),
            ("energy_full", "60\n"), ("power_now", "10000000\n"),
        ]);
        supply(&root, "BAT1", &[
            ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "40\n"),
            ("energy_full", "20\n"), ("power_now", "5000000\n"),
        ]);
        let reading = read_from(&root).expect("batteries");
        assert_eq!(reading.capacity, 70);
        assert_eq!(reading.status, Status::Charging);
        assert!((reading.power - 15.0).abs() < 1e-4);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn an_empty_or_missing_folder_is_no_battery() {
        let root = fake_root();
        assert_eq!(read_from(&root), None);
        assert_eq!(read_from(&root.join("missing")), None);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn unknown_status_without_mains_is_discharging() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Unknown\n"), ("capacity", "75\n"),
        ]);
        assert_eq!(read_from(&root).expect("a battery").status, Status::Discharging);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn a_watt_change_alone_does_not_repaint() {
        let first = Reading { capacity: 50, status: Status::Discharging, power: 4.0 };
        let second = Reading { power: 7.5, ..first };
        assert!(!repaints(Some(first), Some(second)));
    }

    #[test]
    fn capacity_or_status_changes_repaint() {
        let first = Reading { capacity: 50, status: Status::Discharging, power: 4.0 };
        assert!(repaints(Some(first), Some(Reading { capacity: 49, ..first })));
        assert!(repaints(Some(first), Some(Reading { status: Status::Charging, ..first })));
    }

    #[test]
    fn a_battery_appearing_or_leaving_repaints() {
        let reading = Reading { capacity: 50, status: Status::Discharging, power: 4.0 };
        assert!(repaints(None, Some(reading)));
        assert!(repaints(Some(reading), None));
        assert!(!repaints(None, None));
    }
}
