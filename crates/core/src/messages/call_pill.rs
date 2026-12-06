//! What the Call Pill says beyond the Call Window's words: its tag and its
//! tooltips.

use super::{Label, label, setup::shown_keys};
use crate::machine::CallPillTag;

/// The Call Pill's tag under the caller.
#[must_use]
pub fn call_pill_tag(tag: CallPillTag) -> &'static str {
    match tag {
        CallPillTag::Muted => "Muted",
        CallPillTag::OnPhone => "On phone",
        CallPillTag::OneOnHold => label(Label::OneOnHold),
    }
}

/// The tag the Call Window and the Call Pill show while a turn-off waits for
/// the Call to end (ticket #230), in the same style as the Call Pill's tags.
#[must_use]
pub fn calls_off_after_tag() -> &'static str {
    "Off after call"
}

/// What sits between two tags on one line, as between the parts of every
/// other line of details: "1 on hold · Off after call" (#319).
#[must_use]
pub fn tag_separator() -> &'static str {
    "·"
}

/// The tooltip of the Call Pill's button labelled `name`, whose shortcut in
/// the expanded Call Window is shown as `shortcut`: "Hang up · Ctrl+H".
#[must_use]
pub fn call_pill_tooltip(name: Label, shortcut: &str) -> String {
    format!("{} · {shortcut}", label(name))
}

/// The tooltip of the Call Pill's body, which a click expands: "Show call ·
/// Super+Alt+C", with the keys bound to Desktop Calls (`keys`, as the
/// Hyprland config writes them), which expand it too; "Show call" with
/// none bound.
#[must_use]
pub fn show_call_tooltip(keys: Option<&[String]>) -> String {
    match keys {
        Some(keys) if !keys.is_empty() => {
            format!("Show call · {}", shown_keys(&keys.join("+")))
        }
        _ => "Show call".to_owned(),
    }
}
