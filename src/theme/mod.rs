//! The shared look: the JSONC reader, the colour palette and the persisted settings.
//!
//! Every layer above reads these; none of them knows about the bar or its modules.

pub(crate) mod jsonc;
pub(crate) mod palette;
pub(crate) mod settings;
