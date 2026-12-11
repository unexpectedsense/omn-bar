//! The headless states `--scene` renders.
//!
//! Step 2's dock is static, so there is one scene: it turns on the fixed opaque backdrop the
//! view paints behind the transparent headroom, which is what makes the capture readable (and
//! hashable) without a wallpaper behind it. The live dock leaves the backdrop off.

use super::Dock;

fn scene_dock_dark(s: &mut Dock) {
    s.backdrop = true;
}

#[allow(clippy::type_complexity)]
pub(crate) const SCENES: &[(&str, fn(&mut Dock))] = &[("dock-dark", scene_dock_dark)];
