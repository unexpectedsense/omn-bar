//! The pieces shared by more than one view.
//!
//! [`panel`] is the chrome every popup card draws with, [`toggle`] is the switch the control
//! centre and a few cards reuse, and [`slider`] is the track they share.

pub(crate) mod panel;
pub(crate) mod previews;
pub(crate) mod slider;
pub(crate) mod toggle;
