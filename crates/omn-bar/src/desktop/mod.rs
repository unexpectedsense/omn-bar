//! The shared desktop model: niri's workspaces and the app names the bar shows.
//!
//! Both are candidates to share with other shell surfaces, so they sit beside `theme`, `i18n`
//! and `ui` instead of inside `bar`.

pub(crate) mod apps;
pub(crate) mod niri;
