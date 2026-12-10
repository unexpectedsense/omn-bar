//! The meter's state machine: the belt, the queue and the timing, without a window.

use rune::{Easing, Live};

use crate::modules::usage::Reading;

/// Consecutive filler rows kept on each side of a belt's first and last real value.
pub const WHEEL_PAD: usize = 3;
/// The most rows one change may travel. A bigger jump compresses to exactly this many rows.
pub const WHEEL_MAX_TRAVEL: usize = 5;
/// The ring's length: the integers `0..=100`. A row outside that range is the other side of the
/// dial and paints the value [`crate::modules::usage::wheel::shown_value`] wraps it to.
pub const WHEEL_VALUES: i32 = 101;

/// One row's worth of time, in milliseconds: the duration is this times the rows travelled,
/// clamped so a one-row hop still reads and a five-row jump does not drag.
pub const WHEEL_ROW_MS: u32 = 110;
pub const WHEEL_ANIM_MS_MIN: u32 = 300;
pub const WHEEL_ANIM_MS_MAX: u32 = 650;
/// How long the wheel keeps its new value before the next queued reading may start.
pub const WHEEL_HOLD_MS: u64 = 1200;
const WHEEL_HOLD_S: f64 = WHEEL_HOLD_MS as f64 / 1000.0;

/// The spin's curve: Rune's ease-in-out, smooth at both ends. Swap this for another `Easing`
/// (for example `Easing::cubic(0.45, 0.0, 0.25, 1.0)`) to retune the motion.
pub const WHEEL_SPIN_EASING: Easing = Easing::cubic(0.42, 0.0, 0.58, 1.0);

/// The direction the *viewer* sees the belt travel: up when the value grows, down when it falls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// A temporary belt: every row it may paint, plus the indices the animation runs between.
/// `rows` is always ordered from the smallest number at the top to the largest at the bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Belt {
    pub rows: Vec<i32>,
    /// The index of the old value: where the animation starts.
    pub start: usize,
    /// The index of the new value: where the animation ends.
    pub end: usize,
    pub direction: Direction,
}

impl Belt {
    /// Rows the animation travels. Equal to `|new - old|` up to [`WHEEL_MAX_TRAVEL`], and exactly
    /// [`WHEEL_MAX_TRAVEL`] for a longer jump.
    pub fn travel(&self) -> usize {
        self.start.abs_diff(self.end)
    }
}

/// The resting strip around `value`: [`WHEEL_PAD`] consecutive fillers on each side, with the
/// value itself at index [`WHEEL_PAD`]. Values outside `0..=100` stay in the strip but paint no
/// text, so the slot keeps its place.
pub(super) fn rest_rows(value: i32) -> Vec<i32> {
    let pad = WHEEL_PAD as i32;
    (value - pad..=value + pad).collect()
}

/// The belt a change from `from` to `to` rolls through. A zero change has no animation; a change
/// of at most [`WHEEL_MAX_TRAVEL`] rows keeps every real integer between the two; a longer one
/// keeps the two neighbours, two evenly spaced fillers and the two endpoints, always five rows.
pub fn belt(from: i32, to: i32) -> Belt {
    debug_assert!((0..=100).contains(&from), "from {from} outside the meter");
    debug_assert!((0..=100).contains(&to), "to {to} outside the meter");
    let direction = if to >= from {
        Direction::Up
    } else {
        Direction::Down
    };
    if from == to {
        return Belt {
            rows: rest_rows(to),
            start: WHEEL_PAD,
            end: WHEEL_PAD,
            direction,
        };
    }
    let distance = (to - from).unsigned_abs() as usize;
    if distance <= WHEEL_MAX_TRAVEL {
        let low = from.min(to);
        let high = from.max(to);
        let pad = WHEEL_PAD as i32;
        let rows: Vec<i32> = (low - pad..=high + pad).collect();
        let start = (from - (low - pad)) as usize;
        let end = (to - (low - pad)) as usize;
        return Belt {
            rows,
            start,
            end,
            direction,
        };
    }
    // The long jump: the two neighbours next to the movement, two fillers between them and the
    // endpoints, so the animation always covers five rows.
    let low = from.min(to);
    let high = from.max(to);
    let lower_neighbour = low + 1;
    let upper_neighbour = high - 1;
    let gap = (upper_neighbour - lower_neighbour) as f64 / 3.0;
    let first_filler = (lower_neighbour as f64 + gap).round() as i32;
    let second_filler = (lower_neighbour as f64 + 2.0 * gap).round() as i32;
    debug_assert!(
        lower_neighbour < first_filler
            && first_filler < second_filler
            && second_filler < upper_neighbour,
        "the fillers must lie strictly between the neighbours"
    );
    let interior = [
        low,
        lower_neighbour,
        first_filler,
        second_filler,
        upper_neighbour,
        high,
    ];
    let pad = WHEEL_PAD as i32;
    let mut rows: Vec<i32> = (interior[0] - pad..interior[0]).collect();
    rows.extend_from_slice(&interior);
    rows.extend(interior[5] + 1..=interior[5] + pad);
    let start = rows
        .iter()
        .position(|&value| value == from)
        .expect("the old value is on the belt");
    let end = rows
        .iter()
        .position(|&value| value == to)
        .expect("the new value is on the belt");
    Belt {
        rows,
        start,
        end,
        direction,
    }
}

/// How long a spin over `rows` takes: [`WHEEL_ROW_MS`] each, within the minimum and the cap. A
/// zero-row change has no animation and takes no time.
pub fn spin_duration_ms(rows: usize) -> u32 {
    if rows == 0 {
        return 0;
    }
    (rows as u32 * WHEEL_ROW_MS).clamp(WHEEL_ANIM_MS_MIN, WHEEL_ANIM_MS_MAX)
}

/// The labels and the values a fresh deck starts on. The live bar replaces them with `--` until
/// the sampler publishes; the headless scenes keep the fixed numbers.
pub const CPU_LABEL: &str = "CPU";
pub const RAM_LABEL: &str = "RAM";
pub const CPU_VALUE: i32 = 63;
pub const RAM_VALUE: i32 = 88;

/// A reusable meter: its left-hand label, the target integer and the belt the view paints.
#[derive(Clone, Debug, PartialEq)]
pub struct WheelMeter {
    pub label: &'static str,
    /// The target integer: where the centre settles and which level colour it takes.
    pub value: i32,
    /// The belt rows, smallest at the top, largest at the bottom.
    pub rows: Vec<i32>,
    /// The continuous position in `rows`, in belt indices.
    pub pos: f32,
    /// Whether the meter has no trustworthy reading and paints `--` instead of a strip.
    pub blank: bool,
}

impl WheelMeter {
    /// A meter resting on `value`: its strip and the value at the centre.
    pub fn rest(label: &'static str, value: i32) -> Self {
        let value = value.clamp(0, 100);
        Self {
            label,
            value,
            rows: rest_rows(value),
            pos: WHEEL_PAD as f32,
            blank: false,
        }
    }

    /// The frame of a real `from → to` spin `seconds` after it started, for the headless previews.
    /// It runs the same [`belt`] and [`spin_duration_ms`] the bar does, so the strip samples the
    /// animation instead of a copy of its curve.
    pub fn spin(label: &'static str, from: i32, to: i32, seconds: f64) -> Self {
        if from == to {
            return Self::rest(label, to);
        }
        let belt = belt(from, to);
        let duration = spin_duration_ms(belt.travel()) as f64 / 1000.0;
        let t = (seconds / duration).clamp(0.0, 1.0);
        if t >= 1.0 {
            return Self::rest(label, to);
        }
        let eased = WHEEL_SPIN_EASING.eval(t as f32) as f64;
        let pos = belt.start as f64 + (belt.end as f64 - belt.start as f64) * eased;
        Self {
            label,
            value: to,
            rows: belt.rows,
            pos: pos as f32,
            blank: false,
        }
    }
}

/// A live wheel: the target it shows, the belt it paints and the position inside that belt. A
/// reading that arrives while it moves is kept in `pending` (the last one wins) and starts only
/// after [`WHEEL_HOLD_MS`] once the current spin lands.
#[derive(Clone)]
pub struct Wheel {
    label: &'static str,
    /// The destination: the centre number and level colour, set when a spin starts.
    target: i32,
    /// Whether the meter has no trustworthy reading and paints `--` instead of a belt.
    blank: bool,
    pos: Live<f32>,
    belt: Belt,
    started: f64,
    duration: f64,
    moving: bool,
    pending: Option<i32>,
    hold_until: f64,
}

impl Wheel {
    /// A wheel resting on `value`, with no spin from zero.
    pub fn new(label: &'static str, value: i32) -> Self {
        let value = value.clamp(0, 100);
        Self {
            label,
            target: value,
            blank: false,
            pos: Live::new(WHEEL_PAD as f32),
            belt: Belt {
                rows: rest_rows(value),
                start: WHEEL_PAD,
                end: WHEEL_PAD,
                direction: Direction::Up,
            },
            started: 0.0,
            duration: 0.0,
            moving: false,
            pending: None,
            hold_until: f64::NEG_INFINITY,
        }
    }

    /// The published position, in belt indices. The view gets it through [`Self::meter`].
    pub fn pos(&self) -> f32 {
        self.pos.get()
    }

    /// Whether a spin is in flight. A queued reading during the hold is not "spinning": the bar
    /// wakes for it through [`Self::wait`] instead of redrawing every frame. Only the motion tests
    /// read the flag; the bar uses [`Self::wait`].
    #[cfg(test)]
    pub fn is_spinning(&self) -> bool {
        self.moving
    }

    /// What the view draws this frame.
    pub fn meter(&self) -> WheelMeter {
        WheelMeter {
            label: self.label,
            value: self.target,
            rows: self.belt.rows.clone(),
            pos: self.pos(),
            blank: self.blank,
        }
    }

    /// Point the wheel at `value` (clamped to `0..=100`). While a spin runs the reading is queued,
    /// last one wins; the wheel always finishes the spin it started and then holds its landing.
    /// Reports whether a target or queued reading changed.
    pub fn set(&mut self, value: i32, now: f64) -> bool {
        let value = value.clamp(0, 100);
        if self.blank {
            // A meter coming back from `--` has no trustworthy strip to roll from, so it rests on
            // the new value instead of spinning from a number the bar no longer shows.
            self.blank = false;
            self.moving = false;
            self.pending = None;
            self.target = value;
            self.belt = Belt {
                rows: rest_rows(value),
                start: WHEEL_PAD,
                end: WHEEL_PAD,
                direction: Direction::Up,
            };
            self.pos.set(WHEEL_PAD as f32);
            return true;
        }
        if self.moving || self.pending.is_some() {
            let changed = value != self.target && self.pending != Some(value);
            self.pending = Some(value);
            return changed;
        }
        if value == self.target {
            return false;
        }
        if now < self.hold_until {
            self.pending = Some(value);
            return true;
        }
        self.start(value, now);
        true
    }

    /// Replace the strip with `--`: no trustworthy reading reached the bar. A spin in flight is
    /// dropped, since its target is no longer true.
    pub fn blank(&mut self) -> bool {
        if self.blank {
            return false;
        }
        self.blank = true;
        self.moving = false;
        self.pending = None;
        true
    }

    /// Begin the spin from the current target to `value`. The old value is always on the belt, so
    /// the rest strip and the first temporary frame are the same picture.
    fn start(&mut self, value: i32, now: f64) {
        let belt = belt(self.target, value);
        self.duration = spin_duration_ms(belt.travel()) as f64 / 1000.0;
        self.pos.set(belt.start as f32);
        self.belt = belt;
        self.target = value;
        self.started = now;
        self.moving = true;
    }

    /// Advance to `now`. Reports whether this frame drew motion. Once the spin lands, the next
    /// call is `false` and the bar can rest (or wake for the queued reading's hold).
    pub fn step(&mut self, now: f64) -> bool {
        if self.moving {
            let duration = self.duration.max(f64::EPSILON);
            let t = ((now - self.started) / duration).clamp(0.0, 1.0);
            let eased = if t >= 1.0 {
                1.0
            } else {
                WHEEL_SPIN_EASING.eval(t as f32) as f64
            };
            let start = self.belt.start as f64;
            let end = self.belt.end as f64;
            self.pos.set((start + (end - start) * eased) as f32);
            if t >= 1.0 {
                // Land on the rest strip of the new value. At the last temporary frame the
                // visible rows are the same, so nothing jumps.
                self.moving = false;
                self.hold_until = self.started + self.duration + WHEEL_HOLD_S;
                self.belt = Belt {
                    rows: rest_rows(self.target),
                    start: WHEEL_PAD,
                    end: WHEEL_PAD,
                    direction: Direction::Up,
                };
                self.pos.set(WHEEL_PAD as f32);
                if self.pending == Some(self.target) {
                    self.pending = None;
                }
            }
            return true;
        }
        if let Some(pending) = self.pending {
            if pending == self.target {
                self.pending = None;
                return false;
            }
            if now >= self.hold_until {
                self.pending = None;
                self.start(pending, now);
                return true;
            }
        }
        false
    }

    /// Seconds until this wheel next needs a frame: `0` while a spin runs, the rest of the hold
    /// while a reading waits, and `None` when it can sleep until the bar's minute wake.
    pub fn wait(&self, now: f64) -> Option<f64> {
        if self.moving {
            return Some(0.0);
        }
        match self.pending {
            Some(pending) if pending == self.target => Some(0.0),
            Some(_) => Some((self.hold_until - now).max(0.0)),
            None => None,
        }
    }
}

/// The CPU/RAM pair the bar draws, in the block's order.
#[derive(Clone)]
pub struct Deck {
    pub cpu: Wheel,
    pub ram: Wheel,
}

impl Deck {
    pub fn new(cpu: i32, ram: i32) -> Self {
        Self {
            cpu: Wheel::new(CPU_LABEL, cpu),
            ram: Wheel::new(RAM_LABEL, ram),
        }
    }

    /// Retarget both wheels; reports whether either target or queue changed. Only the motion
    /// tests move a pair by hand; the bar goes through [`Self::set_reading`].
    #[cfg(test)]
    pub fn set(&mut self, cpu: i32, ram: i32, now: f64) -> bool {
        let cpu = self.cpu.set(cpu, now);
        let ram = self.ram.set(ram, now);
        cpu || ram
    }

    /// Retarget both wheels from a reading, blanking the side that has none.
    pub fn set_reading(&mut self, reading: Reading, now: f64) -> bool {
        let cpu = match reading.cpu {
            Some(value) => self.cpu.set(value, now),
            None => self.cpu.blank(),
        };
        let ram = match reading.ram {
            Some(value) => self.ram.set(value, now),
            None => self.ram.blank(),
        };
        cpu || ram
    }

    /// Step both wheels; reports whether either drew motion.
    pub fn step(&mut self, now: f64) -> bool {
        let cpu = self.cpu.step(now);
        let ram = self.ram.step(now);
        cpu || ram
    }

    #[cfg(test)]
    pub fn spinning(&self) -> bool {
        self.cpu.is_spinning() || self.ram.is_spinning()
    }

    /// Seconds until either wheel next needs a frame; `None` when both can rest.
    pub fn wait(&self, now: f64) -> Option<f64> {
        match (self.cpu.wait(now), self.ram.wait(now)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        }
    }
}
