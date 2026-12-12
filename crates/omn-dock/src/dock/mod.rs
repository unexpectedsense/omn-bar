//! The dock's state and drawing.

use std::time::Duration;

use rune::{Live, Tx};

pub(crate) mod layout;
pub(crate) mod previews;
pub(crate) mod theme;
pub(crate) mod view;

#[cfg(test)]
mod tests;

use layout::{Geometry, Pose};

/// How the curve moves the row. A is the full macOS-like magnification (icons spread and the
/// pill widens); B keeps every icon on its rest slot and only scales it in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Magnify {
    Full,
    InPlace,
}

/// What the full row is anchored to while the pointer is inside.
///
/// [`Center`](Self::Center) is the step-2 behaviour: the pill widens symmetrically around the
/// display's centre and both ends spread. [`Pointer`](Self::Pointer) is the macOS behaviour: the
/// rest point under the pointer keeps its screen position, so the near side grows and the far
/// side contracts when the bell is truncated at an end. The pointer mode has no ambient expansion
/// (`1.0`); only the bell grows, and the rest row is the same in both modes.
///
/// TODO(config): `OMN_DOCK_ANCHOR` is temporary; the anchor will come from the dock's JSONC file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Anchor {
    /// The row is centred on the surface (the current default).
    #[default]
    Center,
    /// The row is anchored to the pointer's rest position.
    Pointer,
}

impl Anchor {
    /// The ambient growth this anchor uses: AGS's 1.12 when centred, none when pointer-anchored.
    pub(crate) fn ambient(self) -> f32 {
        match self {
            Self::Center => layout::EXPANSION,
            Self::Pointer => 1.0,
        }
    }
}

/// The entry easing: the AGS `lerpIn 0.4` at 60 Hz reaches 90 % in 75 ms and 99 % in 150 ms.
/// TODO(tune): replace the 99 % figure with the measured curve once the dock runs on hardware.
pub(crate) fn anim_in() -> rune::Anim {
    rune::Anim::new(rune::Curve::tween(ENTRY_SECONDS, rune::Easing::EASE_OUT))
}

/// The entry duration, shared by the centred row's tweens and the pointer row's single gain.
pub(crate) const ENTRY_SECONDS: f32 = 0.150;

/// The exit timings, one per dock so a test can pin a different set from the live one.
///
/// Rune's `Rect` binding has a single animation for both directions, so the whole rest waits for
/// `exit_delay`; the row then returns with `out` and the shared expansion with `base_out`. The
/// entry is fixed at 150 ms.
///
/// TODO(config): the three `OMN_DOCK_*_MS` switches are temporary; they will come from the
/// dock's JSONC file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Timing {
    /// How long the input band stays armed and the row stays magnified after the pointer leaves.
    pub(crate) exit_delay: f32,
    /// The row's return to rest, to 99 %.
    pub(crate) out: f32,
    /// The shared 1.12 -> 1 base expansion's return to rest, to 99 %.
    pub(crate) base_out: f32,
}

impl Timing {
    /// The default exit: 120 ms of grace, then 150/200 ms to rest. Measured from the pointer
    /// leaving to 90 % of the descent is well under the 300 ms target (see `dock::tests`).
    pub(crate) const DEFAULT: Self = Self {
        exit_delay: 0.120,
        out: 0.150,
        base_out: 0.200,
    };

    pub(crate) fn anim_out(&self) -> rune::Anim {
        rune::Anim::new(rune::Curve::tween(self.out, rune::Easing::EASE_OUT))
    }

    pub(crate) fn anim_base_out(&self) -> rune::Anim {
        rune::Anim::new(rune::Curve::tween(self.base_out, rune::Easing::EASE_OUT))
    }

    pub(crate) fn exit_delay(&self) -> Duration {
        Duration::from_secs_f32(self.exit_delay)
    }
}

impl Default for Timing {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The pill's drawing style. `OMN_DOCK_GLASS=1` paints the white 18 % glass with its 1 pt
/// border; `OMN_DOCK_BLUR=1` adds the compositor blur and implies the same fill, because blur
/// behind an opaque pill would never show.
///
/// TODO(config): both switches are temporary; they will come from the dock's JSONC file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Style {
    /// White glass instead of the dark temporary panel.
    pub(crate) glass: bool,
}

impl Style {
    /// The style from the environment: either switch turns the glass fill on.
    pub(crate) fn from_env() -> Self {
        Self {
            glass: glass_enabled() || blur_enabled(),
        }
    }
}

/// Read a boolean switch. Unset, empty, `0`, `false`, `no` and `off` are all "off"; the four
/// conventional spellings of true are "on".
fn flag_from_env(var: &str) -> bool {
    match std::env::var_os(var) {
        None => false,
        Some(raw) => {
            let raw = raw.to_string_lossy();
            matches!(raw.trim(), "1" | "true" | "yes" | "on")
        }
    }
}

/// `OMN_DOCK_GLASS=1`: white 18 % glass and a 1 pt border, no compositor blur.
pub(crate) fn glass_enabled() -> bool {
    flag_from_env("OMN_DOCK_GLASS")
}

/// `OMN_DOCK_BLUR=1`: the glass fill plus Rune's Wayland backdrop blur.
pub(crate) fn blur_enabled() -> bool {
    flag_from_env("OMN_DOCK_BLUR")
}

/// Read a duration switch in milliseconds and return it in seconds, clamped. A bad value warns
/// and keeps `default`; the live dock must never refuse to start over a tuning knob.
fn ms_from_env(var: &str, default: f32, min: f32, max: f32) -> f32 {
    let Some(raw) = std::env::var_os(var) else {
        return default;
    };
    let raw = raw.to_string_lossy();
    let Ok(value) = raw.trim().parse::<f32>() else {
        eprintln!(
            "omn-dock: {var}={raw:?} is not a number; using {} ms",
            default * 1000.0
        );
        return default;
    };
    let seconds = value / 1000.0;
    if !seconds.is_finite() {
        eprintln!(
            "omn-dock: {var}={value} is not a finite number; using {} ms",
            default * 1000.0
        );
        return default;
    }
    let clamped = seconds.clamp(min, max);
    if clamped != seconds {
        eprintln!(
            "omn-dock: {var}={value} is outside {}..={} ms; using {} ms",
            min * 1000.0,
            max * 1000.0,
            clamped * 1000.0
        );
    }
    clamped
}

/// The exit timings from the environment. No switch changes the entry, which stays 150 ms.
pub(crate) fn timing_from_env() -> Timing {
    Timing {
        // A grace over a second reads as a stuck row, and under one frame as no grace at all.
        exit_delay: ms_from_env(
            "OMN_DOCK_EXIT_DELAY_MS",
            Timing::DEFAULT.exit_delay,
            0.0,
            1.0,
        ),
        out: ms_from_env("OMN_DOCK_OUT_MS", Timing::DEFAULT.out, 0.020, 2.0),
        base_out: ms_from_env("OMN_DOCK_BASE_OUT_MS", Timing::DEFAULT.base_out, 0.020, 2.0),
    }
}

/// The shared expansion's entry easing: AGS's `BASE_LERP 0.2` reaches 99 % in 344 ms. The exit
/// uses [`Timing::anim_base_out`]; only the growth is this slow.
pub(crate) fn anim_expansion() -> rune::Anim {
    rune::Anim::new(rune::Curve::tween(0.344, rune::Easing::EASE_OUT))
}

/// The input band grows instantly on entry: the pointer can flick upward onto a magnified icon
/// before the next frame, and a region that eased open would let it leave first and flicker.
pub(crate) fn anim_band() -> rune::Anim {
    rune::Anim::INSTANT
}

/// Seconds the internal sweep spends crossing the row, between the two end holds.
pub(crate) const SWEEP_SECONDS: f64 = 4.0;
/// Seconds the sweep rests on each end, so the truncated bell is part of the measurement.
pub(crate) const SWEEP_HOLD: f64 = 0.25;

/// Whether this process should run the internal sweep. The runtime registers the poll only when
/// it is on: a poll keeps an overlay on the monitor clock, and the live dock rests between
/// gestures.
pub(crate) fn sweep_enabled() -> bool {
    std::env::var_os("OMN_DOCK_SWEEP").is_some()
}

/// The icon size from the environment, clamped to [`layout::ICON_MIN`]..=[`layout::ICON_MAX`].
///
/// TODO(config): this is a temporary switch; the size will come from the dock's JSONC file.
pub(crate) fn icon_size() -> f32 {
    let Some(raw) = std::env::var_os("OMN_DOCK_ICON_SIZE") else {
        return layout::ICON_DEFAULT;
    };
    let raw = raw.to_string_lossy();
    let Ok(value) = raw.trim().parse::<f32>() else {
        eprintln!(
            "omn-dock: OMN_DOCK_ICON_SIZE={raw:?} is not a number; using {}",
            layout::ICON_DEFAULT
        );
        return layout::ICON_DEFAULT;
    };
    clamp_icon(value)
}

/// The item count from the environment, clamped to [`layout::ITEMS_MIN`]..=[`layout::ITEMS_MAX`].
///
/// TODO(config): this is a temporary switch; the row will come from the dock's JSONC file.
pub(crate) fn items() -> usize {
    let Some(raw) = std::env::var_os("OMN_DOCK_ITEMS") else {
        return layout::ITEMS_DEFAULT;
    };
    let raw = raw.to_string_lossy();
    let Ok(value) = raw.trim().parse::<i64>() else {
        eprintln!(
            "omn-dock: OMN_DOCK_ITEMS={raw:?} is not an integer; using {}",
            layout::ITEMS_DEFAULT
        );
        return layout::ITEMS_DEFAULT;
    };
    clamp_items(value)
}

/// Clamp a size to the accepted range, warning when it had to change.
fn clamp_icon(value: f32) -> f32 {
    let clamped = value.clamp(layout::ICON_MIN, layout::ICON_MAX);
    if clamped != value {
        eprintln!(
            "omn-dock: OMN_DOCK_ICON_SIZE={value} is outside {}=..={}; using {clamped}",
            layout::ICON_MIN,
            layout::ICON_MAX
        );
    }
    clamped
}

/// Clamp a count to the accepted range, warning when it had to change.
fn clamp_items(value: i64) -> usize {
    let clamped = value.clamp(layout::ITEMS_MIN as i64, layout::ITEMS_MAX as i64) as usize;
    if clamped as i64 != value {
        eprintln!(
            "omn-dock: OMN_DOCK_ITEMS={value} is outside {}=..={}; using {clamped}",
            layout::ITEMS_MIN,
            layout::ITEMS_MAX
        );
    }
    clamped
}

/// A frozen, real pose: the values the live dock draws after a fixed time, so a headless scene
/// can paint exactly that frame. `scales` already include the shared expansion.
pub(crate) struct Capture {
    pub(crate) scales: Vec<f32>,
    pub(crate) offsets: Vec<[f32; 2]>,
    pub(crate) pill: [f32; 4],
    pub(crate) band: [f32; 4],
}

/// An in-flight pointer-row gain ramp. `start` is the frame clock at which `advance` first saw
/// it; until then the gain sits at `from`, so a move never snaps the row open on the event frame.
#[derive(Clone, Copy, Debug)]
struct Ramp {
    from: f32,
    to: f32,
    start: Option<f64>,
}

/// The dock's whole state. One `Live` per icon's bell, one for the shared expansion, one for the
/// pill and one for the input band, all driven by the pointer's x and the cosine curve.
///
/// The centred row tweens those `Live`s with their own springs. The pointer row instead animates
/// one global gain, [`Self::gain`], and snaps every bound value from the continuous map each
/// frame; that is why a move never starts a per-icon smoothing of its own.
pub(crate) struct Dock {
    /// Set only by the headless scene: paint a fixed opaque backdrop behind the transparent
    /// headroom so the snapshot reads without a wallpaper. The live dock leaves it clear.
    pub(crate) backdrop: bool,
    /// Every length derives from this one geometry.
    pub(crate) geometry: Geometry,
    /// Whether the row spreads and the pill widens, or icons only scale in place.
    pub(crate) mode: Magnify,
    /// What the full row is anchored to while the pointer is inside.
    pub(crate) anchor: Anchor,
    /// The pointer's x in surface points: the curve's only input. `None` rests the dock.
    pub(crate) pointer: Option<f32>,
    /// The pointer row's single animated quantity: 0 draws the rest row, 1 the settled bell.
    pub(crate) gain: f32,
    /// The continuous map's anchor while the gain is above zero. It is the last pointer x and is
    /// kept through the exit so the row contracts around where the pointer left.
    pub(crate) anchor_x: Option<f32>,
    /// The entry or exit ramp in flight, if any.
    ramp: Option<Ramp>,
    /// The exit timings this dock runs with: grace, row return and base return.
    pub(crate) timing: Timing,
    /// The pill's fill and border style.
    pub(crate) style: Style,
    /// A frozen pose from a real exit sequence, painted verbatim by the view. Only the exit
    /// snapshots set it; the live dock and the settled scenes leave it `None`.
    pub(crate) capture: Option<Capture>,
    /// The cosine falloff per icon, before expansion.
    pub(crate) scales: Vec<Live<f32>>,
    /// The shared 1 -> 1.12 growth of every icon, with its own slower easing.
    pub(crate) expansion: Live<f32>,
    pub(crate) offsets: Vec<Live<[f32; 2]>>,
    pub(crate) pill: Live<[f32; 4]>,
    pub(crate) band: Live<[f32; 4]>,
    /// The rise of each icon, for the settled preview and the tests.
    pub(crate) rises: Vec<f32>,
    /// The target slot of each icon, for mapping a press to the icon it lands on.
    pub(crate) slots: Vec<[f32; 2]>,
    /// The icon the last press landed on (step 3 records it; launching apps comes later).
    pub(crate) pressed: Option<usize>,
    /// Whether the internal sweep is driving the curve instead of the pointer.
    pub(crate) sweep: bool,
    sweep_start: Option<f64>,
    sweep_done: bool,
}

impl Dock {
    pub(crate) fn new(geometry: Geometry, mode: Magnify) -> Self {
        let pose = geometry.pose(None, mode);
        Self {
            backdrop: false,
            geometry,
            mode,
            anchor: Anchor::Center,
            pointer: None,
            gain: 0.0,
            anchor_x: None,
            ramp: None,
            timing: Timing::DEFAULT,
            style: Style::default(),
            capture: None,
            scales: pose.bell.iter().map(|s| Live::new(*s)).collect(),
            expansion: Live::new(pose.expansion),
            offsets: pose.offsets.iter().map(|o| Live::new(*o)).collect(),
            pill: Live::new(pose.pill),
            band: Live::new(pose.band),
            rises: pose.rises,
            slots: pose.slots,
            pressed: None,
            sweep: sweep_enabled(),
            sweep_start: None,
            sweep_done: false,
        }
    }

    /// The geometry the live dock starts with: the temporary size, count and anchor switches.
    pub(crate) fn from_env(mode: Magnify) -> Self {
        let anchor = anchor_from_env();
        Self::new(
            Geometry::from_icon_size(icon_size(), anchor.ambient()).with_items(items()),
            mode,
        )
        .with_anchor(anchor)
        .with_timing(timing_from_env())
        .with_style(Style::from_env())
    }

    /// The exit timings the live dock starts with: the temporary `OMN_DOCK_*_MS` switches.
    pub(crate) fn with_timing(mut self, timing: Timing) -> Self {
        self.timing = timing;
        self
    }

    /// The pill style the live dock starts with: the temporary `OMN_DOCK_GLASS`/`_BLUR` switches.
    pub(crate) fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// The anchor the live dock starts with: the temporary `OMN_DOCK_ANCHOR` switch.
    pub(crate) fn with_anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// Aim every bound value at the settled pose for `pointer`; `snap` lands immediately
    /// (previews and tests), otherwise the centred row tweens and the pointer row starts its
    /// single gain ramp (the live pointer).
    pub(crate) fn aim(&mut self, pointer: Option<f32>, snap: bool) {
        self.pointer = pointer;
        if self.anchor == Anchor::Pointer {
            // The internal sweep is a cost measurement, not a gesture: it pins the settled row.
            let snap = snap || self.sweep;
            match pointer {
                Some(x) => {
                    self.anchor_x = Some(x);
                    if snap {
                        self.gain = 1.0;
                        self.ramp = None;
                    } else if self.gain < 1.0 {
                        self.begin(1.0);
                    }
                }
                None => {
                    if snap || self.gain == 0.0 {
                        self.gain = 0.0;
                        self.ramp = None;
                        self.anchor_x = None;
                    } else {
                        // Keep the last anchor: the row contracts around where the pointer left.
                        self.begin(0.0);
                    }
                }
            }
            self.apply_pointer();
            return;
        }

        let pose = self.geometry.pose_with(pointer, self.mode, self.anchor);
        self.apply_pose(pose, snap);
    }

    /// Write a pose into the bound `Live`s: `snap` lands each value at once, otherwise the
    /// centred row's springs smooth them. The pointer row always snaps; its gain is the motion.
    fn apply_pose(&mut self, pose: Pose, snap: bool) {
        for (live, value) in self.scales.iter().zip(&pose.bell) {
            write(live, *value, snap);
        }
        write(&self.expansion, pose.expansion, snap);
        for (live, value) in self.offsets.iter().zip(&pose.offsets) {
            write(live, *value, snap);
        }
        write(&self.pill, pose.pill, snap);
        write(&self.band, pose.band, snap);
        self.rises = pose.rises;
        self.slots = pose.slots;
    }

    /// Start a ramp toward `to` from the current gain, unless one is already heading there. A
    /// reversal (re-entering during the exit) starts a fresh ramp from wherever the gain is.
    fn begin(&mut self, to: f32) {
        if self.ramp.map(|ramp| ramp.to) == Some(to) || self.gain == to {
            return;
        }
        self.ramp = Some(Ramp {
            from: self.gain,
            to,
            start: None,
        });
    }

    /// Recompute every bound value from the current gain and map anchor, landing them at once.
    fn apply_pointer(&mut self) {
        let pose = match self.anchor_x {
            Some(x) => self
                .geometry
                .pose_gain(Some(x), self.mode, Anchor::Pointer, self.gain),
            None => self.geometry.pose(None, self.mode),
        };
        self.apply_pose(pose, true);
    }

    /// Advance the pointer row's ramp to `now` (the frame clock, in seconds) and apply the result.
    /// Returns whether a ramp was in flight; `false` means the row is at rest and needs no wake.
    fn advance(&mut self, now: f64) -> bool {
        let Some(mut ramp) = self.ramp else {
            return false;
        };
        let start = *ramp.start.get_or_insert(now);
        self.ramp = Some(ramp);
        let seconds = if ramp.to > ramp.from {
            ENTRY_SECONDS
        } else {
            self.timing.out
        };
        let t = (((now - start) / seconds as f64).clamp(0.0, 1.0)) as f32;
        let eased = rune::Easing::EASE_OUT.eval(t);
        self.gain = ramp.from + (ramp.to - ramp.from) * eased;
        let landed = t >= 1.0;
        if landed {
            self.gain = ramp.to;
            self.ramp = None;
            if self.gain == 0.0 {
                self.anchor_x = None;
            }
        }
        self.apply_pointer();
        true
    }

    /// The pointer moved over the band: retarget the curve.
    pub(crate) fn move_pointer(&mut self, x: f32) {
        self.aim(Some(x), false);
    }

    /// The pointer left the band: the row eases back to rest.
    pub(crate) fn rest(&mut self) {
        self.aim(None, false);
    }

    /// The settled state for a pointer, for previews and tests.
    pub(crate) fn settle(&mut self, pointer: Option<f32>) {
        self.aim(pointer, true);
    }

    /// The total scale icon `i` draws at: its bell times the shared expansion. The view composes
    /// the two bindings separately so each can keep its own easing; this is the tests' reading.
    #[cfg(test)]
    pub(crate) fn total_scale(&self, i: usize) -> f32 {
        self.scales[i].get() * self.expansion.get()
    }

    /// The rest centre of icon `i`, where a preview places the pointer.
    pub(crate) fn item_center(&self, i: usize) -> f32 {
        self.geometry.item_center(i)
    }

    /// The icon whose settled slot contains `x`, if any. In full mode the icons have spread, so
    /// the slot is wider and further along; in place mode it is the rest slot (the drawn rects
    /// overlap and the rest slot decides the press).
    pub(crate) fn slot_at(&self, x: f32) -> Option<usize> {
        // Paint order decides overlaps: the view draws the icons left to right, so the later
        // one is on top and takes the press where two drawn rects overlap (in-place mode).
        self.slots
            .iter()
            .rposition(|[center, width]| x >= center - width / 2.0 && x < center + width / 2.0)
    }

    /// Record the icon under the last pointer position.
    pub(crate) fn press(&mut self) {
        self.pressed = self.pointer.and_then(|x| self.slot_at(x));
    }
}

fn write<T: rune::live::LiveValue>(live: &Live<T>, value: T, snap: bool) {
    if snap {
        live.snap(value);
    } else {
        live.set(value);
    }
}

impl Default for Dock {
    fn default() -> Self {
        Self::new(Geometry::default(), Magnify::Full)
    }
}

/// The magnification mode the live dock starts with. `OMN_DOCK_MAGNIFY=in-place` (or `b`) is the
/// constant switch to the fallback; anything else keeps the full curve.
pub(crate) fn mode_from_env() -> Magnify {
    let value = std::env::var_os("OMN_DOCK_MAGNIFY").map(|v| v.to_string_lossy().into_owned());
    match value.as_deref() {
        Some("in-place" | "b" | "B") => Magnify::InPlace,
        _ => Magnify::Full,
    }
}

/// The anchor named by `value`: `pointer` (or `p`/`P`) opts in, and everything else keeps the
/// centred default. The switch is read at startup, like the size and count.
fn anchor_from_name(value: Option<&str>) -> Anchor {
    match value.map(str::trim) {
        Some("pointer" | "p" | "P") => Anchor::Pointer,
        _ => Anchor::Center,
    }
}

/// The anchor the live dock starts with. `OMN_DOCK_ANCHOR=center` (or unset) is the current
/// behaviour until the pointer anchor is approved; `OMN_DOCK_ANCHOR=pointer` opts in.
pub(crate) fn anchor_from_env() -> Anchor {
    let value = std::env::var_os("OMN_DOCK_ANCHOR").map(|v| v.to_string_lossy().into_owned());
    anchor_from_name(value.as_deref())
}

/// The state the live dock starts from: the environment's size and count.
pub(crate) fn init() -> Dock {
    Dock::from_env(mode_from_env())
}

/// The sweep's x at time `t`, or `None` once the pass is over and the dock should rest. The pass
/// holds on the first item, crosses to the last over [`SWEEP_SECONDS`] and holds there, so both
/// truncated bells are measured.
pub(crate) fn sweep_x(t: f64, first: f32, last: f32) -> Option<f32> {
    if !t.is_finite() || t < 0.0 {
        return Some(first);
    }
    if t < SWEEP_HOLD {
        Some(first)
    } else if t < SWEEP_HOLD + SWEEP_SECONDS {
        Some(first + (last - first) * ((t - SWEEP_HOLD) / SWEEP_SECONDS) as f32)
    } else if t < 2.0 * SWEEP_HOLD + SWEEP_SECONDS {
        Some(last)
    } else {
        None
    }
}

/// The internal sweep: no real mouse, one left-to-right pass at 60 Hz with a hold on each end,
/// then rest. It is the cost measurement's driver and is off unless `OMN_DOCK_SWEEP` is set.
///
/// Without the sweep, the pointer row's single gain ramp is the only thing this poll drives: it
/// wakes at 60 Hz while the entry or exit runs, and then returns `false` without asking for
/// another frame, so the dock rests at zero frames and zero commits.
pub(crate) fn poll(s: &mut Dock, now: f64, tx: &mut Tx) -> bool {
    if s.sweep && !s.sweep_done {
        let start = *s.sweep_start.get_or_insert(now);
        let first = s.item_center(0);
        let last = s.item_center(s.geometry.items - 1);
        return match sweep_x(now - start, first, last) {
            Some(x) => {
                s.move_pointer(x);
                tx.wake_after(Duration::from_secs_f64(1.0 / 60.0));
                true
            }
            None => {
                s.rest();
                s.sweep_done = true;
                true
            }
        };
    }
    if s.anchor != Anchor::Pointer || !s.advance(now) {
        return false;
    }
    if s.ramp.is_some() {
        tx.wake_after(Duration::from_secs_f64(1.0 / 60.0));
    }
    true
}
