# Audio Card Profiles Implementation Plan

> **For agentic workers:** Execute task-by-task inline with TDD. Run `cargo test` after each task. No commit. Never run `pactl set-card-profile` against the real server without explicit user approval.

**Goal:** Add dynamically discovered one-sink ALSA output profiles to the Sound panel and activate them safely.

**Architecture:** Parse card profile data into backend snapshots; derive virtual activation rows by comparing inferred sink names with actual sinks. The provider serializes profile activation, polls for the resulting sink and publishes a busy state; subscriptions to sink/card/server events refresh the combined state.

**Tech Stack:** Rust 2024, existing `serde_json`, `pactl`, existing fake-backend tests.

**Spec:** `docs/superpowers/specs/2026-12-07-audio-card-profiles-design.md`

## Global Constraints

- Keep layout and styles unchanged.
- Use fake backend for all tests; no real profile changes without explicit approval.
- Do not hardcode device-specific profile names.
- Only profiles `output:<id>` with exactly one sink, available/unknown, not `off`.
- Never choose a sink if discovery returns zero or multiple candidates (except exact inferred name).
- No commit.

## Review Focus

- JSON availability booleans and string statuses: parser accepts true/yes/unknown, excludes false/no; parser tests cover both the real card sample and unavailable analog profile.
- Profile with multi-sink count: `pro-audio` with 4 sinks never becomes a candidate.
- New sink differs from inferred name: exactly one actual new sink is selected; test owns provider activation.
- Multiple new sinks: no default change, fixed short error; test owns provider activation.
- Events during transition and disappearance: busy stays coherent until operation ends; card events are filtered and coalesced; tests cover subscription filtering and provider state.

---

### Task 1: Parse cards and derive activation candidates

**Files:** Modify `src/audio.rs`; test there.

**Interfaces:**
- Produces `CardProfile`, `Card`, and pure `parse_cards(json)` and `activation_profiles(cards, sinks)` helpers, with candidate carrying card name, profile name, description, inferred sink name, and icon.

- [ ] Add tests using an actual-shape fixture: active HDMI plus available analog; assert analog candidate and HDMI excluded; flip analog availability to unavailable and assert no analog candidate.
- [ ] Test that `pro-audio` (`n_sinks: 4`) and `off` are excluded, `availability: "unknown"` is accepted, arbitrary `output:studio-line+input:mic` names infer a sink dynamically, existing inferred sink suppresses duplicate, and same-output choice prefers active `input:` then priority.
- [ ] Run focused tests and confirm expected failures.
- [ ] Implement tolerant parser for boolean and string availability, object profile map, exact sink-count and output-profile rules.
- [ ] Run focused tests; then `cargo test`.

### Task 2: Add cards to backend snapshots and activation operations

**Files:** Modify `src/audio.rs`, `src/audio/backend.rs`; tests in both.

**Interfaces:**
- `Status`/`Snapshot` include cards or derived candidates.
- `Backend` gains `set_card_profile(card, profile)` and a refresh/discovery method for current short sink listing needed by fake-controlled polling.

- [ ] Add fake-backend tests for set-card-profile call, sink discovery over retries, exact inferred sink preference, unique-new-sink fallback, zero/multiple ambiguity, call order, and no `set-default-sink` on ambiguity.
- [ ] Verify failures against absent interface/behavior.
- [ ] Implement pactl JSON card read, short sink read, profile set, and provider-facing activation operation. Poll at 200 ms up to 5 seconds; compare previous sink names to current names.
- [ ] If inferred sink appears, choose it; otherwise choose only one new sink. Preserve short UI errors and log tool detail.
- [ ] Run focused tests and full `cargo test`.

### Task 3: Provider busy state and serialized profile activation

**Files:** Modify `src/audio/provider.rs`, `src/audio.rs`; tests in provider.

**Interfaces:**
- Add command for activating a candidate, e.g. `ActivateProfile { card, profile, inferred_sink }`.
- Snapshot includes busy state; provider refresh includes cards on every read and after activation.

- [ ] Add tests that activation commands profile first, selects new default second, then publishes real status; ambiguity never changes default, exposes exact short error, and re-reads state.
- [ ] Add test busy state starts before activation and clears on success/failure; fake may expose deterministic step/poll behavior to avoid sleeping.
- [ ] Implement provider operation, default switching and movement of only streams on previous default or stale/nonexistent sink; preserve existing behavior for normal sink selection.
- [ ] Run focused and full tests.

### Task 4: Dynamic panel rows and busy interaction

**Files:** Modify `src/sound.rs`; tests in sound.

**Interfaces:**
- State applies candidate list and busy flag from snapshot.
- Existing actual sink rows remain unchanged; activation rows send provider command.

- [ ] Test HDMI active -> HDMI checked and `Internal Audio (activar)` unchecked; analog active -> converse; no duplicate sinks.
- [ ] Test busy state blocks row activation and view state contains `Cambiando…` presentation without style/layout changes.
- [ ] Implement rows using existing icon/row styling and append after real sinks; use inferred icon rule (hdmi/displayport Monitor, otherwise Speaker).
- [ ] Run focused and full tests.

### Task 5: Subscription card events and wheel direction

**Files:** Modify `src/audio.rs`, `src/audio/provider.rs`, `src/main.rs`; tests in parser/main.

- [ ] Extend subscription tests for `Event 'change' on card #N`, preserving sink/server and rejecting client/stream noise.
- [ ] Update filter and ensure debounced refresh reads both cards and sinks (covered by fake provider read test).
- [ ] Add wheel-handler behavior test or extract sign mapping into a pure helper; assert upward -> WheelUp and downward -> WheelDown.
- [ ] Invert sign in icon handler, not compositor configuration.
- [ ] Run focused and full tests.

### Task 6: Verify, summarize, wait for live approval

**Files:** README update only if current docs need the new selector behavior; progress ledger.

- [ ] Run full `cargo test`; report count.
- [ ] Run clippy and distinguish known baseline failures from new warnings/errors.
- [ ] Do not invoke `pactl set-card-profile` against real hardware. Report the previously captured real JSON shape and decisions, then ask user to authorize live profile verification.
- [ ] Do not commit.
