//! The provider thread, its commands and its messages. The loop arrives with the backend.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use crate::network::{Network, Path};

/// Everything the bar and the panel ask the provider to do.
pub enum Command {
    Wake,
    Interest,
    PanelOpened,
    PanelClosed,
    Scan,
    Connect {
        target: Network,
        secret: Option<String>,
    },
    Disconnect {
        active: Path,
        device: Path,
    },
    SetWireless(bool),
    Refresh,
}

/// Signals the subscription threads forward to the provider.
pub enum Event {
    Changed {
        path: Path,
        changed: Vec<String>,
    },
    AccessPointAdded(Path),
    AccessPointRemoved(Path),
    NamePresent(bool),
}

/// One inbox for commands and signals alike.
pub enum Message {
    Command(Command),
    Event(Event),
}

/// A cloneable handle the UI thread uses to enqueue commands.
#[derive(Clone)]
pub struct Commands(Sender<Message>);

impl Commands {
    pub fn command(&self, command: Command) {
        let _ = self.0.send(Message::Command(command));
    }

    #[cfg(test)]
    pub fn test_sender() -> Commands {
        channel().0
    }
}

/// A count of current observers (hovering, open panel); every enter must be matched by a leave.
#[derive(Clone, Default)]
pub struct Interest(Arc<AtomicUsize>);

impl Interest {
    pub fn enter(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    pub fn leave(&self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }

    pub fn active(&self) -> bool {
        self.0.load(Ordering::SeqCst) > 0
    }
}

pub fn channel() -> (Commands, Receiver<Message>) {
    let (sender, receiver) = mpsc::channel();
    (Commands(sender), receiver)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interest_counts_balance() {
        let interest = Interest::default();
        assert!(!interest.active());
        interest.enter();
        interest.enter();
        assert!(interest.active());
        interest.leave();
        assert!(interest.active());
        interest.leave();
        assert!(!interest.active());
    }
}
