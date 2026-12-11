//! The system battery, read from `/sys/class/power_supply`.
//!
//! The bar does not assume a `BAT0` or an `AC`: it scans every supply, takes the ones whose
//! `type` is `Battery`, and ignores peripherals (`scope == Device`, such as a mouse). A `Mains`
//! supply with `online == 1` says the machine is plugged in, which is what turns a bare
//! `Not charging` or `Unknown` status into [`Status::Plugged`].

use std::path::{Path, PathBuf};

use rune::tok;
use rune::{Color, El, LineCap, LoopSpec, OverlayHandle, Shape, Spring, canvas, el, row};

use crate::i18n::{self, Msg};
use crate::theme::palette;

pub mod config;
pub(crate) mod previews;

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

/// A full charge in one of the two units the kernel reports. Energy and charge are not
/// comparable, so batteries are only weighted together when they agree on the unit.
#[derive(Clone, Copy)]
enum Weight {
    Energy(u64),
    Charge(u64),
}

/// One battery's contribution before aggregation.
struct Sample {
    capacity: u8,
    status: Status,
    power: f32,
    /// `energy_full` or `charge_full`; `None` if neither is positive.
    weight: Option<Weight>,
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
        .filter(|weight| *weight > 0)
        .map(|weight| Weight::Energy(weight as u64))
        .or_else(|| {
            read_int(path, "charge_full")
                .filter(|weight| *weight > 0)
                .map(|weight| Weight::Charge(weight as u64))
        });
    Some(Sample { capacity, status, power, weight })
}

/// The charge percentage: `capacity` when it parses, else the energy or charge ratio.
fn capacity_at(path: &Path) -> Option<u8> {
    if let Some(capacity) = read_int(path, "capacity") {
        return Some(capacity.clamp(0, 100) as u8);
    }
    for (now, full) in [("energy_now", "energy_full"), ("charge_now", "charge_full")] {
        if let (Some(now), Some(full)) = (read_int(path, now), read_int(path, full))
            && full > 0
        {
            let percent = now as f64 * 100.0 / full as f64;
            return Some(percent.round().clamp(0.0, 100.0) as u8);
        }
    }
    None
}

/// Several samples as one reading: weighted capacity, summed power, and the strongest status.
fn aggregate(samples: &[Sample]) -> Option<Reading> {
    if samples.is_empty() {
        return None;
    }
    let capacity = mean_capacity(samples);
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

/// The charge percentage of several batteries. A weighted mean is only valid when every battery
/// reports the same full-charge unit; otherwise the plain mean keeps each battery's say.
fn mean_capacity(samples: &[Sample]) -> u8 {
    let energy: Option<Vec<u64>> = samples
        .iter()
        .map(|sample| match sample.weight {
            Some(Weight::Energy(weight)) => Some(weight),
            _ => None,
        })
        .collect();
    let charge: Option<Vec<u64>> = samples
        .iter()
        .map(|sample| match sample.weight {
            Some(Weight::Charge(weight)) => Some(weight),
            _ => None,
        })
        .collect();
    let mean = match energy.or(charge) {
        Some(weights) => {
            let total: u64 = weights.iter().sum();
            samples
                .iter()
                .zip(&weights)
                .map(|(sample, weight)| sample.capacity as f64 * *weight as f64)
                .sum::<f64>()
                / total as f64
        }
        None => {
            samples
                .iter()
                .map(|sample| sample.capacity as f64)
                .sum::<f64>()
                / samples.len() as f64
        }
    };
    mean.round().clamp(0.0, 100.0) as u8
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

/// [`repaints`], plus a repaint whenever the tooltip is open so its watts stay current.
fn repaints_or_hovered(old: Option<Reading>, new: Option<Reading>, hovered: bool) -> bool {
    repaints(old, new) || (hovered && old != new)
}

/// Reads the battery every [`POLL`] and publishes it to every bar. Watts alone repaint only
/// while the pointer is over the module, so the open tooltip stays fresh without waking a
/// resting bar.
pub fn watch(bars: Vec<OverlayHandle<crate::Bar>>) {
    std::thread::spawn(move || loop {
        let next = read();
        for bar in &bars {
            bar.update_if(move |s, _| {
                let old = s.battery.reading;
                s.battery.reading = next;
                repaints_or_hovered(old, next, s.battery.hovered)
            });
        }
        std::thread::sleep(POLL);
    });
}

/// The tooltip: watts and capacity, with an arrow for the power's direction.
pub fn tooltip(reading: Reading) -> String {
    let arrow = if reading.status == Status::Discharging {
        '↓'
    } else {
        '↑'
    };
    format!("{:.1}W{} {}%", reading.power, arrow, reading.capacity)
}

/// The colour of the outline, the terminal and the bolt stroke: the configured token scaled by
/// `ink_alpha`.
pub fn ink(config: &config::Config, colors: &palette::Colors) -> Color {
    let color = config.ink.color(colors);
    color.alpha((color.a * config.ink_alpha).clamp(0.0, 1.0))
}

/// The colour of the capacity fill: the configured token, always solid.
pub fn fill(config: &config::Config, colors: &palette::Colors) -> Color {
    config.fill.color(colors).alpha(1.0)
}

/// Whether the bolt is absent, present and still, or present and pulsing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BoltStyle {
    Hidden,
    Still,
    Pulse,
}

/// The bolt marks a connection: it pulses while charging and holds still when plugged or full.
fn bolt_style(status: Status) -> BoltStyle {
    match status {
        Status::Discharging => BoltStyle::Hidden,
        Status::Charging => BoltStyle::Pulse,
        Status::Plugged | Status::Full => BoltStyle::Still,
    }
}

/// How the battery blinks while discharging.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BlinkEffect {
    None,
    /// Reduced motion: hold the rule's dim point instead of blinking.
    Static(f32),
    /// Loop between `low` opacity and 1.0, `period` seconds per cycle.
    Loop { period: f32, low: f32 },
}

/// The blink the reading asks for: only while discharging, and only at or below a rule's `at`.
fn blink_effect(reading: Reading, config: &config::Config, reduced_motion: bool) -> BlinkEffect {
    if reading.status != Status::Discharging {
        return BlinkEffect::None;
    }
    let Some(rule) = config::blink_rule(reading.capacity, config) else {
        return BlinkEffect::None;
    };
    if reduced_motion {
        BlinkEffect::Static(rule.opacity)
    } else {
        BlinkEffect::Loop { period: rule.period, low: rule.opacity }
    }
}

/// How full the body is drawn: a `Full` battery reads 100% even if the gauge reports less.
pub fn fraction(reading: Reading) -> f32 {
    if reading.status == Status::Full {
        1.0
    } else {
        (reading.capacity as f32 / 100.0).clamp(0.0, 1.0)
    }
}

/// The body's width and height, the outline, and the room between outline and fill.
const BODY_W: f32 = 20.0;
const BODY_H: f32 = 11.0;
const BODY_RADIUS: f32 = 3.0;
const BORDER: f32 = 1.15;
/// The space between the outline and the fill. It leaves the fill a whole 6 pt tall, so at 1x
/// both vertical gaps round to the same pixel instead of the bottom one reading wider.
const GAP: f32 = 1.35;
/// The terminal to the body's right.
const NUB_W: f32 = 1.8;
const NUB_H: f32 = 4.5;
/// How far the bolt's fill reaches past the body's top and bottom edges. The body clips its
/// children at the outer edge, so this overhang is cut flush: the fill interrupts the border
/// and the stroke stops there instead of painting past it.
const BOLT_OVERHANG: f32 = 0.25;
/// The charging bolt's bounds: the body's height plus the overhang at each end.
const BOLT_W: f32 = 7.2;
const BOLT_H: f32 = BODY_H + 2.0 * BOLT_OVERHANG;
/// The row's hover target.
const HIT_H: f32 = 26.0;
/// A spring without bounce: the fill grows and the colour shifts without overshooting.
const SPRING: Spring = Spring::new(0.35, 0.0);

/// The bolt's shape, as fractions of its bounds: a vector zigzag, not a font glyph.
const BOLT: [[f32; 2]; 6] = [
    [0.55, 0.0],
    [0.12, 0.58],
    [0.43, 0.58],
    [0.30, 1.0],
    [0.88, 0.38],
    [0.58, 0.38],
];
/// The bolt's ink outline.
const BOLT_STROKE: f32 = 0.7;

/// The bolt: a knockout filled with the clock pill's background, outlined in the battery ink so
/// it stays legible over both the fill and the empty body.
fn bolt_shape(colors: &palette::Colors, ink: Color) -> Shape {
    let points: Vec<[f32; 2]> = BOLT.iter().map(|[x, y]| [x * BOLT_W, y * BOLT_H]).collect();
    Shape::new()
        .fill(points.clone(), colors.clock_fill)
        .stroke_with(points, true, BOLT_STROKE, LineCap::Round, ink)
}

/// The drawn battery: a body with a proportional, animated fill, a terminal, and a bolt while
/// connected. `Charging` pulses the bolt; `Plugged` and `Full` hold it still. While discharging,
/// the module blinks below the configured capacity.
pub fn view(
    reading: Reading,
    colors: &palette::Colors,
    config: &config::Config,
    reduced_motion: bool,
    t: &tok::Theme,
) -> El {
    let ink = ink(config, colors);
    let fill_color = fill(config, colors);
    let motion = if reading.status == Status::Full {
        Spring::NONE
    } else {
        SPRING
    };
    let inner_w = BODY_W - 2.0 * (BORDER + GAP);
    let inner_h = BODY_H - 2.0 * (BORDER + GAP);
    let fill = el()
        .w(inner_w * fraction(reading))
        .h_full()
        .radius(1.1)
        .fill(fill_color)
        .motion(motion);
    let interior = row()
        .absolute(BORDER + GAP, BORDER + GAP)
        .size(inner_w, inner_h)
        .clip_rounded(1.1)
        .child(fill);
    let mut body = el()
        .size(BODY_W, BODY_H)
        .radius(BODY_RADIUS)
        .border(BORDER, ink)
        // The bolt reaches past each end; clipping the body's children to its outer rounded edge
        // cuts that overhang flush, so the fill interrupts the border and the stroke stops there.
        .clip_rounded(BODY_RADIUS)
        .motion(motion)
        .child(interior);
    if bolt_style(reading.status) != BoltStyle::Hidden {
        let mut bolt = canvas(bolt_shape(colors, ink))
            .size(BOLT_W, BOLT_H)
            .absolute((BODY_W - BOLT_W) / 2.0, (BODY_H - BOLT_H) / 2.0);
        if bolt_style(reading.status) == BoltStyle::Pulse {
            bolt = bolt.looping(LoopSpec::opacity(1.6, 0.0, 0.65, 1.0));
        }
        body = body.child(bolt);
    }
    let nub = el()
        .w(NUB_W)
        .h(NUB_H)
        .radius(1.0)
        .fill(ink)
        .motion(motion);
    let mut module = row()
        .key("battery")
        .role("image")
        .label(label(reading))
        .h(HIT_H)
        .px(2.0)
        .center()
        .hover(t.hover)
        .hit()
        .help(tooltip(reading))
        .child(body)
        .child(nub);
    module = match blink_effect(reading, config, reduced_motion) {
        BlinkEffect::None => module,
        BlinkEffect::Static(opacity) => module.opacity(opacity),
        BlinkEffect::Loop { period, low } => {
            module.looping(LoopSpec::opacity(period as f64, 0.0, low, 1.0))
        }
    };
    module
}

/// The accessible label, spoken instead of the drawing.
fn label(reading: Reading) -> String {
    let power = format!("{:.1}", reading.power);
    match reading.status {
        Status::Discharging => i18n::t(Msg::BatteryDischarging {
            capacity: reading.capacity as u32,
            power,
        }),
        Status::Charging => i18n::t(Msg::BatteryCharging {
            capacity: reading.capacity as u32,
            power,
        }),
        Status::Plugged => i18n::t(Msg::BatteryPluggedIn {
            capacity: reading.capacity as u32,
            power,
        }),
        Status::Full => i18n::t(Msg::BatteryFull {
            capacity: reading.capacity as u32,
            power,
        }),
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
    fn a_battery_without_a_weight_still_counts() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "80\n"),
            ("energy_full", "60\n"),
        ]);
        supply(&root, "BAT1", &[
            ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "40\n"),
        ]);
        assert_eq!(read_from(&root).expect("batteries").capacity, 60);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn energy_and_charge_weights_are_not_mixed() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "80\n"),
            ("energy_full", "60\n"),
        ]);
        supply(&root, "BAT1", &[
            ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "40\n"),
            ("charge_full", "20\n"),
        ]);
        assert_eq!(read_from(&root).expect("batteries").capacity, 60);
        drop(std::fs::remove_dir_all(root));
    }

    #[test]
    fn a_zero_energy_full_falls_back_to_charge_full() {
        let root = fake_root();
        supply(&root, "BAT0", &[
            ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "80\n"),
            ("energy_full", "0\n"), ("charge_full", "60\n"),
        ]);
        supply(&root, "BAT1", &[
            ("type", "Battery\n"), ("status", "Discharging\n"), ("capacity", "40\n"),
            ("charge_full", "20\n"),
        ]);
        assert_eq!(read_from(&root).expect("batteries").capacity, 70);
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

    #[test]
    fn the_tooltip_shows_watts_and_capacity() {
        let discharging = Reading { capacity: 85, status: Status::Discharging, power: 5.04 };
        assert_eq!(tooltip(discharging), "5.0W↓ 85%");
        let charging = Reading { capacity: 42, status: Status::Charging, power: 18.4 };
        assert_eq!(tooltip(charging), "18.4W↑ 42%");
    }

    #[test]
    fn the_fill_is_a_whole_number_of_points_tall() {
        // At 1x a fractional height rounds the top gap to one pixel and the bottom to two, so
        // the fill looks sunk. Keeping it whole makes both gaps round alike at every scale.
        let height = BODY_H - 2.0 * (BORDER + GAP);
        assert!((height - 6.0).abs() < 1e-6, "the fill is {height} pt tall");
    }

    #[test]
    fn the_bolt_overhangs_the_body_so_its_fill_cuts_the_border() {
        // The body clips its children at the outer edge, so the bolt reaches past each end: its
        // fill interrupts the border and the stroke is cut flush with it.
        assert!((BOLT_H - BODY_H - 2.0 * BOLT_OVERHANG).abs() < 1e-6);
        assert!(BOLT_OVERHANG > 0.0);
        assert!((BOLT_H - 11.5).abs() < 1e-6, "the bolt is {BOLT_H} pt tall");
    }

    #[test]
    fn a_full_battery_is_drawn_completely() {
        assert_eq!(fraction(Reading { capacity: 98, status: Status::Full, power: 0.0 }), 1.0);
        assert_eq!(fraction(Reading { capacity: 85, status: Status::Discharging, power: 1.0 }), 0.85);
    }

    #[test]
    fn ink_uses_the_configured_token_and_alpha_and_the_fill_is_solid() {
        let palette = palette::Palette {
            base: Some(Color::WHITE.alpha(0.5)),
            accent: Some(Color::BLACK.alpha(0.25)),
            ..palette::Palette::default()
        };
        let colors = palette.colors(true);
        let config = config::Config {
            ink: config::Token::Base,
            fill: config::Token::Accent,
            ink_alpha: 0.4,
            ..config::Config::default()
        };
        assert!((ink(&config, &colors).a - 0.2).abs() < 1e-6);
        assert_eq!(fill(&config, &colors).a, 1.0);
    }

    #[test]
    fn the_bolt_shows_for_every_connected_status() {
        assert_eq!(bolt_style(Status::Discharging), BoltStyle::Hidden);
        assert_eq!(bolt_style(Status::Charging), BoltStyle::Pulse);
        assert_eq!(bolt_style(Status::Plugged), BoltStyle::Still);
        assert_eq!(bolt_style(Status::Full), BoltStyle::Still);
    }

    #[test]
    fn only_a_discharging_battery_blinks_and_reduced_motion_holds_the_dim() {
        let config = config::Config::default();
        let at = |capacity, status| Reading { capacity, status, power: 1.0 };
        assert_eq!(blink_effect(at(21, Status::Discharging), &config, false), BlinkEffect::None);
        assert_eq!(
            blink_effect(at(20, Status::Discharging), &config, false),
            BlinkEffect::Loop { period: 2.0, low: 0.35 }
        );
        assert_eq!(
            blink_effect(at(10, Status::Discharging), &config, false),
            BlinkEffect::Loop { period: 1.0, low: 0.18 }
        );
        assert_eq!(blink_effect(at(5, Status::Charging), &config, false), BlinkEffect::None);
        assert_eq!(blink_effect(at(5, Status::Full), &config, false), BlinkEffect::None);
        assert_eq!(
            blink_effect(at(10, Status::Discharging), &config, true),
            BlinkEffect::Static(0.18)
        );
    }

    #[test]
    fn a_watt_change_refreshes_an_open_tooltip_only() {
        let first = Reading { capacity: 50, status: Status::Discharging, power: 4.0 };
        let second = Reading { power: 7.5, ..first };
        assert!(!repaints_or_hovered(Some(first), Some(second), false));
        assert!(repaints_or_hovered(Some(first), Some(second), true));
        assert!(!repaints_or_hovered(None, None, true));
    }

    #[test]
    fn the_bolt_knockout_uses_the_clock_pill_fill() {
        use rune::shape::Op;

        let palette = palette::Palette {
            clock_fill: Some(Color::BLACK),
            ..palette::Palette::default()
        };
        let colors = palette.colors(true);
        let shape = bolt_shape(&colors, Color::WHITE);
        match &shape.ops[0] {
            Op::Fill { color, .. } => assert_eq!(color, &Color::BLACK),
            op => panic!("the bolt starts with a fill, not {op:?}"),
        }
        match &shape.ops[1] {
            Op::Stroke { color, closed, width, .. } => {
                assert_eq!(color, &Color::WHITE);
                assert!(*closed);
                assert_eq!(width, &BOLT_STROKE);
            }
            op => panic!("the bolt is then outlined, not {op:?}"),
        }
    }
}
