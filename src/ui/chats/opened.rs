use std::time::{Duration, Instant};

use eframe::egui::Context;

use super::chat::Chat;
use crate::chat::{Message, MessageId};
use crate::ui::form::Secret;

const SHOWN: Duration = Duration::from_secs(30);

/// A `once` message on the screen.
pub(super) struct Opened {
    id: MessageId,
    /// Empty until the account has handed it out.
    text: Secret,
    until: Instant,
}

impl Opened {
    pub(super) fn new(id: MessageId) -> Opened {
        Opened {
            id,
            text: Secret::default(),
            until: Instant::now() + SHOWN,
        }
    }
}

/// Seconds it is still shown at `now`, rounded up. `None` when its time is over.
fn left(until: Instant, now: Instant) -> Option<u64> {
    let left = until.checked_duration_since(now)?;
    (!left.is_zero()).then(|| left.as_secs() + u64::from(left.subsec_nanos() > 0))
}

/// The answer of the account. Without a text the message is still there.
pub(super) fn read(all: &mut Vec<Opened>, id: MessageId, text: Option<Secret>) {
    match text {
        Some(text) => {
            if let Some(opened) = all.iter_mut().find(|opened| opened.id == id) {
                opened.text = text;
            }
        }
        None => all.retain(|opened| opened.id != id),
    }
}

/// The text and the seconds left.
pub(super) fn find(all: &[Opened], id: MessageId) -> Option<(&str, u64)> {
    let opened = all.iter().find(|opened| opened.id == id)?;
    Some((opened.text.as_str(), left(opened.until, Instant::now())?))
}

/// The account has deleted what is being read, so it is put back where it was.
pub(super) fn keep(all: &[Opened], before: Vec<Message>, messages: &mut Vec<Message>) {
    let mut at = 0;
    for old in before {
        if let Some(found) = messages.iter().position(|message| message.id == old.id) {
            at = found + 1;
        } else if all.iter().any(|opened| opened.id == old.id) {
            messages.insert(at, old);
            at += 1;
        }
    }
}

/// Takes away what has been shown long enough, and comes back for the countdown.
pub(super) fn expire(all: &mut Vec<Opened>, messages: &mut Vec<Message>, ctx: &Context) {
    let now = Instant::now();
    all.retain(|opened| {
        let shown = left(opened.until, now).is_some();
        if !shown {
            messages.retain(|message| message.id != opened.id);
        }
        shown
    });
    if !all.is_empty() {
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

impl Chat {
    pub(super) fn close_opened(&mut self) {
        let opened = &self.opened;
        self.messages
            .retain(|message| !opened.iter().any(|o| o.id == message.id));
        self.opened.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_for_thirty_seconds() {
        let start = Instant::now();
        let until = start + SHOWN;
        let after = |ms| left(until, start + Duration::from_millis(ms));
        assert_eq!(after(0), Some(30));
        assert_eq!(after(29_001), Some(1));
        assert_eq!(after(30_000), None);
        assert_eq!(after(31_000), None);
    }
}
