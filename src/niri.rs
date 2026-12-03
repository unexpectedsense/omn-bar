//! niri's IPC: workspaces, their output, and the focused window's title.
//!
//! `niri msg --json event-stream` pushes a JSON object per line as things change, so the bar
//! follows the compositor without polling a timer in the frame loop. The feed reconnects on its
//! own when niri restarts, and the bar keeps drawing the clock when niri is not running.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: u64,
    /// The workspace's index on its output (niri numbers them per output).
    pub idx: u64,
    pub name: Option<String>,
    pub output: String,
    /// The workspace is the one showing on its output.
    pub active: bool,
    /// The workspace holds the focused output.
    pub focused: bool,
    pub urgent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub title: String,
    pub app_id: String,
    /// The workspace the window lives on, when niri reports one.
    pub workspace_id: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub workspaces: Vec<Workspace>,
    pub windows: BTreeMap<u64, Window>,
    pub focused_window: Option<u64>,
    /// An event has arrived on the current connection.
    pub connected: bool,
}

impl Model {
    /// This output's workspaces in index order. An unknown or missing output name (not every
    /// backend reports one) shows every workspace instead of an empty bar.
    pub fn for_output(&self, output: Option<&str>) -> Vec<&Workspace> {
        let known = output.is_some_and(|name| self.workspaces.iter().any(|w| w.output == name));
        let mut list: Vec<&Workspace> = self
            .workspaces
            .iter()
            .filter(|w| !known || output == Some(w.output.as_str()))
            .collect();
        list.sort_by_key(|w| w.idx);
        list
    }

    /// The workspace showing on `output`, for the bar of that display. Without an output name,
    /// the focused one wins, and failing that the first showing workspace; an output niri never
    /// mentions reports none, so the caller can fall back to the focused window.
    pub fn active_on(&self, output: Option<&str>) -> Option<&Workspace> {
        match output {
            Some(name) => self.workspaces.iter().find(|w| w.active && w.output == name),
            None => self
                .workspaces
                .iter()
                .find(|w| w.active && w.focused)
                .or_else(|| self.workspaces.iter().find(|w| w.active)),
        }
    }

    /// The focused window, when niri reports one with a title to show.
    pub fn focused_window(&self) -> Option<&Window> {
        let window = self.windows.get(&self.focused_window?)?;
        (!window.title.is_empty()).then_some(window)
    }

    /// The focused window, only on the bar of the output it lives on: the title belongs to the
    /// display the user is looking at, not to every display.
    pub fn focused_window_on(&self, output: Option<&str>) -> Option<&Window> {
        let window = self.focused_window()?;
        let Some(workspace) = self.workspaces.iter().find(|w| w.focused) else {
            return Some(window);
        };
        (!matches!(output, Some(name) if name != workspace.output)).then_some(window)
    }

    /// How many windows the workspace `workspace_id` holds. A window niri did not place (no
    /// `workspace_id`) belongs to none, so it never counts here.
    pub fn windows_in(&self, workspace_id: u64) -> usize {
        self.windows
            .values()
            .filter(|w| w.workspace_id == Some(workspace_id))
            .count()
    }
}

/// Applies one event line; true when it changed something the bar draws.
pub fn apply(model: &mut Model, event: &Value) -> bool {
    let Some((kind, body)) = event.as_object().and_then(|o| o.iter().next()) else {
        return false;
    };
    match kind.as_str() {
        "WorkspacesChanged" => {
            let Some(list) = body.get("workspaces").and_then(Value::as_array) else {
                return false;
            };
            model.workspaces = list.iter().filter_map(workspace).collect();
            true
        }
        "WorkspaceActivated" => {
            let (Some(id), Some(focused)) = (
                body.get("id").and_then(Value::as_u64),
                body.get("focused").and_then(Value::as_bool),
            ) else {
                return false;
            };
            let Some(output) = model
                .workspaces
                .iter()
                .find(|w| w.id == id)
                .map(|w| w.output.clone())
            else {
                return false;
            };
            for workspace in &mut model.workspaces {
                if workspace.output == output {
                    workspace.active = workspace.id == id;
                }
                if focused {
                    workspace.focused = workspace.id == id;
                }
            }
            true
        }
        "WorkspaceUrgencyChanged" => {
            let (Some(id), Some(urgent)) = (
                body.get("id").and_then(Value::as_u64),
                body.get("urgent").and_then(Value::as_bool),
            ) else {
                return false;
            };
            let mut changed = false;
            for workspace in &mut model.workspaces.iter_mut().filter(|w| w.id == id) {
                changed |= workspace.urgent != urgent;
                workspace.urgent = urgent;
            }
            changed
        }
        "WindowsChanged" => {
            let Some(list) = body.get("windows").and_then(Value::as_array) else {
                return false;
            };
            let windows: BTreeMap<u64, Window> = list
                .iter()
                .filter_map(|value| {
                    Some((value.get("id").and_then(Value::as_u64)?, window(value)?))
                })
                .collect();
            let focused = list
                .iter()
                .find(|w| {
                    w.get("is_focused")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                })
                .and_then(|w| w.get("id").and_then(Value::as_u64));
            let changed = model.windows != windows || model.focused_window != focused;
            model.windows = windows;
            model.focused_window = focused;
            changed
        }
        "WindowOpenedOrChanged" => {
            let Some(window_value) = body.get("window") else {
                return false;
            };
            let Some(id) = window_value.get("id").and_then(Value::as_u64) else {
                return false;
            };
            let Some(entry) = window(window_value) else {
                return false;
            };
            let focused_here = window_value
                .get("is_focused")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let changed = model.windows.get(&id) != Some(&entry)
                || (focused_here && model.focused_window != Some(id));
            model.windows.insert(id, entry);
            if focused_here {
                model.focused_window = Some(id);
            }
            changed
        }
        "WindowFocusChanged" => {
            let focused = body.get("id").and_then(Value::as_u64);
            if model.focused_window == focused {
                return false;
            }
            model.focused_window = focused;
            true
        }
        "WindowClosed" => {
            let Some(id) = body.get("id").and_then(Value::as_u64) else {
                return false;
            };
            let closed = model.windows.remove(&id).is_some();
            if model.focused_window == Some(id) {
                model.focused_window = None;
            }
            closed
        }
        _ => false,
    }
}

fn workspace(value: &Value) -> Option<Workspace> {
    Some(Workspace {
        id: value.get("id").and_then(Value::as_u64)?,
        idx: value.get("idx").and_then(Value::as_u64)?,
        name: value.get("name").and_then(Value::as_str).map(str::to_owned),
        output: value
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        active: value
            .get("is_active")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        focused: value
            .get("is_focused")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        urgent: value
            .get("is_urgent")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn window(value: &Value) -> Option<Window> {
    Some(Window {
        title: value
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        app_id: value
            .get("app_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        workspace_id: value.get("workspace_id").and_then(Value::as_u64),
    })
}

/// Focuses a workspace through `niri msg action focus-workspace`. A name resolves on any output;
/// an index resolves on the focused output, because that is what niri's reference means.
pub fn focus_workspace(idx: u64, name: Option<String>) {
    let reference = name.unwrap_or_else(|| idx.to_string());
    std::thread::spawn(move || {
        drop(
            Command::new("niri")
                .args(["msg", "action", "focus-workspace", &reference])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status(),
        );
    });
}

/// Follows niri's event stream on a background thread, handing each change to `push`.
///
/// The thread owns the child process and reconnects every two seconds after it exits, so quitting
/// and restarting niri needs no restart of the bar.
pub fn watch(push: impl Fn(Arc<Model>) + Send + 'static) {
    std::thread::spawn(move || {
        let mut model = Model::default();
        let mut last_error: Option<String> = None;
        loop {
            match stream(&mut model, &push) {
                Ok(reason) => report(&mut last_error, &reason),
                Err(reason) => report(&mut last_error, &reason),
            }
            model.connected = false;
            push(Arc::new(model.clone()));
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

fn report(last: &mut Option<String>, reason: &str) {
    if last.as_deref() != Some(reason) {
        eprintln!("omn-bar: niri: {reason}");
        *last = Some(reason.to_owned());
    }
}

fn stream(model: &mut Model, push: &impl Fn(Arc<Model>)) -> Result<String, String> {
    let mut child = Command::new("niri")
        .args(["msg", "--json", "event-stream"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot run niri msg: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "niri msg gave no output".to_owned())?;
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|error| format!("event stream read failed: {error}"))?;
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if apply(model, &event) {
            model.connected = true;
            push(Arc::new(model.clone()));
        }
    }
    let status = child.wait();
    Ok(match status {
        Ok(status) => format!("event stream ended ({status})"),
        Err(error) => format!("event stream ended ({error})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(value: Value) -> Value {
        value
    }

    fn title(model: &Model) -> Option<&str> {
        model.focused_window().map(|w| w.title.as_str())
    }

    fn two_outputs() -> Model {
        let mut model = Model::default();
        assert!(apply(
            &mut model,
            &event(json!({"WorkspacesChanged": {"workspaces": [
                {"id": 1, "idx": 1, "name": null, "output": "eDP-1", "is_active": true, "is_focused": false, "is_urgent": false},
                {"id": 2, "idx": 2, "name": "chat", "output": "eDP-1", "is_active": false, "is_focused": false, "is_urgent": false},
                {"id": 3, "idx": 1, "name": null, "output": "HDMI-A-1", "is_active": true, "is_focused": true, "is_urgent": false},
            ]}}))
        ));
        model
    }

    #[test]
    fn workspaces_are_per_output_and_in_index_order() {
        let model = two_outputs();
        let laptop: Vec<_> = model
            .for_output(Some("eDP-1"))
            .iter()
            .map(|w| w.idx)
            .collect();
        assert_eq!(laptop, [1, 2]);
        assert_eq!(model.for_output(Some("HDMI-A-1")).len(), 1);
        // An output name niri never mentions shows everything rather than nothing.
        assert_eq!(model.for_output(Some("DP-9")).len(), 3);
        assert_eq!(model.for_output(None).len(), 3);
    }

    #[test]
    fn activation_moves_the_focused_workspace_within_its_output() {
        let mut model = two_outputs();
        assert!(apply(
            &mut model,
            &event(json!({"WorkspaceActivated": {"id": 2, "focused": true}}))
        ));
        let chat = model.workspaces.iter().find(|w| w.id == 2).unwrap();
        assert!(chat.active && chat.focused);
        let other = model.workspaces.iter().find(|w| w.id == 1).unwrap();
        assert!(!other.active && !other.focused);
        // niri marks `is_focused` on the active workspace of the focused output only, so the
        // other output's workspace stops being focused when focus moves here.
        let elsewhere = model.workspaces.iter().find(|w| w.id == 3).unwrap();
        assert!(elsewhere.active && !elsewhere.focused);
    }

    #[test]
    fn the_focused_title_follows_window_events() {
        let mut model = two_outputs();
        assert!(apply(
            &mut model,
            &event(json!({"WindowsChanged": {"windows": [
                {"id": 7, "title": "notes.txt", "app_id": "rio", "workspace_id": 2, "is_focused": false},
                {"id": 8, "title": "OpenCode", "app_id": "ai.opencode.desktop", "workspace_id": 3, "is_focused": true},
            ]}}))
        ));
        assert_eq!(title(&model), Some("OpenCode"));
        assert!(apply(
            &mut model,
            &event(json!({"WindowFocusChanged": {"id": 7}}))
        ));
        assert_eq!(title(&model), Some("notes.txt"));
        assert!(apply(
            &mut model,
            &event(
                json!({"WindowOpenedOrChanged": {"window": {"id": 7, "title": "notes.txt — unsaved", "app_id": "rio", "workspace_id": 2, "is_focused": true}}})
            )
        ));
        assert_eq!(title(&model), Some("notes.txt — unsaved"));
        assert!(apply(
            &mut model,
            &event(json!({"WindowClosed": {"id": 7}}))
        ));
        assert_eq!(title(&model), None);
    }

    #[test]
    fn a_workspace_counts_its_windows() {
        let mut model = Model::default();
        assert!(apply(
            &mut model,
            &event(json!({"WindowsChanged": {"windows": [
                {"id": 7, "title": "a", "app_id": "rio", "workspace_id": 2, "is_focused": false},
                {"id": 8, "title": "b", "app_id": "rio", "workspace_id": 2, "is_focused": false},
                {"id": 9, "title": "c", "app_id": "rio", "workspace_id": 3, "is_focused": true},
            ]}}))
        ));
        assert_eq!(model.windows_in(2), 2);
        assert_eq!(model.windows_in(3), 1);
        assert_eq!(model.windows_in(4), 0);
    }

    #[test]
    fn each_output_reports_its_active_workspace() {
        let model = two_outputs();
        assert_eq!(model.active_on(Some("eDP-1")).map(|w| w.id), Some(1));
        assert_eq!(model.active_on(Some("HDMI-A-1")).map(|w| w.id), Some(3));
        // Without a name the focused one wins, so the bar still follows the user.
        assert_eq!(model.active_on(None).map(|w| w.id), Some(3));
        assert_eq!(model.active_on(Some("DP-9")).map(|w| w.id), None);
    }

    #[test]
    fn the_title_only_shows_on_its_own_output() {
        let mut model = two_outputs();
        assert!(apply(
            &mut model,
            &event(json!({"WindowsChanged": {"windows": [
                {"id": 8, "title": "OpenCode", "app_id": "ai.opencode.desktop", "workspace_id": 3, "is_focused": true},
            ]}}))
        ));
        assert!(model.focused_window_on(Some("HDMI-A-1")).is_some());
        assert!(model.focused_window_on(Some("eDP-1")).is_none());
        assert!(model.focused_window_on(None).is_some());
    }

    #[test]
    fn unknown_events_and_garbage_leave_the_model_alone() {
        let mut model = two_outputs();
        let before = model.workspaces.clone();
        assert!(!apply(
            &mut model,
            &event(json!({"KeyboardLayoutsChanged": {"keyboard_layouts": {}}}))
        ));
        assert!(!apply(
            &mut model,
            &event(json!({"WorkspaceActivated": {"id": 99}}))
        ));
        assert_eq!(model.workspaces, before);
    }

    #[test]
    fn windows_require_an_id() {
        let mut model = Model::default();
        assert!(!apply(
            &mut model,
            &event(json!({"WindowsChanged": {"windows": [{"title": "no id"}]}}))
        ));
        assert!(model.windows.is_empty());
    }
}
