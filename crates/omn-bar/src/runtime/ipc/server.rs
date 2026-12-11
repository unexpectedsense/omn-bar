//! The control socket: one connection per command, driving every display together.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::OverlayHandle;

use crate::{Bar, bar::motion, modules::usage, runtime::ipc::protocol};

/// Serves the socket at [`protocol::path`], or logs why it cannot.
pub(crate) fn serve(bars: Vec<OverlayHandle<Bar>>, usage_commands: usage::provider::Commands) {
    // One socket for every display: the binding hides and shows all of them together. Showing
    // remaps the surfaces at once and animates them back in; hiding fades first and unmaps only
    // when the fade ends, on a thread of its own so the socket keeps answering. A ticket
    // guards a stale unmap: showing again bumps it, so a fade still in flight leaves the bar
    // alone instead of unmapping the bar that just came back.
    let Some(path) = protocol::path() else {
        return;
    };
    let tickets = Arc::new(AtomicU64::new(0));
    let usage_commands = usage_commands.clone();
    let apply = move |command: protocol::Command| match command {
        protocol::Command::Show => {
            tickets.fetch_add(1, Ordering::SeqCst);
            usage_commands.command(usage::provider::Command::Shown);
            for bar in &bars {
                bar.show();
                bar.update(motion::show_target);
            }
        }
        protocol::Command::Hide => {
            let ticket = tickets.fetch_add(1, Ordering::SeqCst) + 1;
            usage_commands.command(usage::provider::Command::Hidden);
            for bar in &bars {
                bar.update(motion::hide_target);
            }
            let bars = bars.clone();
            let tickets = Arc::clone(&tickets);
            std::thread::spawn(move || {
                std::thread::sleep(motion::SETTLE);
                if tickets.load(Ordering::SeqCst) != ticket {
                    return;
                }
                for bar in &bars {
                    bar.hide();
                }
            });
        }
        // `serve` resolves `Toggle` itself, so it never arrives here.
        protocol::Command::Toggle | protocol::Command::Status => {}
    };
    if let Err(err) = protocol::serve(&path, apply) {
        eprintln!("omn-bar: no control socket at {}: {err}", path.display());
    }
}
