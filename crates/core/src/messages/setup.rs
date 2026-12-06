//! What the Setup Window says at each step: a heading, the steps to take
//! on the Phone, and its buttons.

use crate::call::Timestamp;
use crate::connection::Phone;
use crate::keybinding::KeybindingCheck;
use crate::machine::{
    ContactsOutcome, KeybindingStage, ReadingContacts, SetupFocus, SetupNotice, SetupStep,
    SetupWindowView,
};
use crate::messages::setup_parts::{
    Instruction, SetupCard, StageMark, SyncText, pin_card, seconds_until, stage_marks, sync,
};
use crate::messages::{
    ProblemKind, SetupCallsOffText, copy_command_label, fix_label, setup_calls_off,
};
use std::ops::Range;

/// The keys that work, each as its keycaps and what pressing it does, for
/// the foot of the window: Up and Down are two keys doing one thing.
pub type Keys = Vec<(&'static [&'static str], &'static str)>;

/// The Setup Window's text for one step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupWindowText {
    /// The window's title.
    pub title: &'static str,
    /// How each of the four named steps across the top is marked.
    pub stages: [StageMark; 4],
    pub heading: String,
    /// What the step means, before what to do, if it needs saying.
    pub summary: Option<String>,
    /// What to do, in order, each one sentence, with where it is done.
    pub instructions: Vec<Instruction>,
    /// The six digits both screens show, while confirming.
    pub code: Option<String>,
    /// The seconds left to answer the Phone, while it asks.
    pub countdown: Option<String>,
    /// What the countdown counts.
    pub countdown_label: Option<&'static str>,
    /// The sync under way.
    pub sync: Option<SyncText>,
    /// The exact line the keybinding adds, while the user confirms it.
    pub line: Option<String>,
    /// The finish page's card offering the keybinding, or saying how to
    /// open the Dialer from a key.
    pub keybinding: Option<SetupCard>,
    /// The finish page's card on keeping Desktop Calls in the bar.
    pub tip: Option<SetupCard>,
    /// Why the last attempt didn't work.
    pub notice: Option<String>,
    /// What the list says while no Phone is nearby, while choosing.
    pub empty_list: Option<&'static str>,
    /// The card that says calls are off, with its Turn calls on button,
    /// while they are.
    pub calls_off: Option<SetupCallsOffText>,
    /// The buttons, the default one first.
    pub buttons: Vec<&'static str>,
    /// The keys that work now, shown at the foot.
    pub keys: Keys,
}

/// What the Setup Window says for `view` at `now`: the countdown and the
/// time left reading Contacts change by the second. `home` is the Desktop's
/// home directory, which a file in it is shown relative to, as `~`.
#[must_use]
pub fn setup_window(view: &SetupWindowView, now: Timestamp, home: Option<&str>) -> SetupWindowText {
    // On the Phone, the Desktop is listed by its Bluetooth name. A window
    // opened on the finish page has read none, so the text points at the
    // name, never at an entry called "this computer" (#393).
    let desktop = view.desktop_name.as_deref().map_or_else(
        || "this computer's name".to_owned(),
        |name| format!("“{name}”"),
    );
    let mut text = SetupWindowText {
        title: "Connect your phone",
        stages: stage_marks(&view.step),
        heading: String::new(),
        summary: None,
        instructions: Vec::new(),
        code: None,
        countdown: None,
        countdown_label: None,
        sync: None,
        line: None,
        keybinding: None,
        tip: None,
        notice: view.notice.as_ref().map(notice),
        empty_list: None,
        calls_off: view
            .calls_off
            .map(|off| setup_calls_off(off.until, off.quiet_hours)),
        buttons: Vec::new(),
        keys: Vec::new(),
    };
    let (heading, instructions, buttons): Page = match &view.step {
        SetupStep::Choose { .. } => choosing(view, &desktop, &mut text.empty_list),
        SetupStep::Pairing { phone } => (
            format!("Pairing with {}…", phone.name),
            vec![Instruction::phone("Keep the Pair new device screen open.")],
            vec!["Cancel"],
        ),
        SetupStep::Confirm {
            phone,
            code: digits,
        } => {
            text.code = Some(format!("{digits:06}"));
            (
                "Check the code".to_owned(),
                vec![
                    // One line per place, so grouping keeps the order:
                    // check and tap Pair on the Phone, then confirm here.
                    Instruction::phone(format!(
                        "Check that {} shows this code too, then tap Pair.",
                        phone.name
                    )),
                    Instruction::here("Then choose Confirm."),
                ],
                vec!["Confirm", "Cancel"],
            )
        }
        SetupStep::Confirmed { phone } => (
            format!("Pairing with {}…", phone.name),
            vec![Instruction::phone("Tap Pair, if you haven't yet.")],
            vec!["Cancel"],
        ),
        SetupStep::Connecting { phone } => (
            format!("Connecting to {}…", phone.name),
            vec![Instruction::phone(
                "If it asks to share contacts and call history, tap Allow.",
            )],
            vec!["Close"],
        ),
        SetupStep::PhoneCallsOff { phone } => phone_calls_off(&mut text, phone, &desktop),
        SetupStep::PhoneUnreachable { phone } => phone_unreachable(phone),
        SetupStep::PairingLost { phone } => pairing_lost(&mut text, phone),
        SetupStep::PairingAgain { phone } => pairing_again(phone),
        SetupStep::ContactsWarning { phone } => contacts_warning(&mut text, phone),
        SetupStep::ContactsPrompt { deadline, .. } => contacts_prompt(&mut text, *deadline, now),
        SetupStep::ContactsPromptTimedOut { .. } => contacts_prompt_timed_out(&mut text),
        SetupStep::ContactsSyncing {
            call_history,
            contacts,
            contacts_read,
            ..
        } => contacts_syncing(&mut text, *call_history, *contacts, *contacts_read, now),
        SetupStep::ContactsPhoneAway { phone, back } => phone_away(&mut text, phone, *back),
        SetupStep::Done {
            phone,
            connected,
            contacts,
            keybinding,
            ..
        } => done(
            &mut text, phone, *connected, *contacts, keybinding, &desktop, home,
        ),
    };
    let instructions = again_not_first(&view.step, &mut text, instructions);
    let buttons = with_contacts_again(&view.step, buttons);
    let buttons = with_pair_another(&view.step, &text, buttons);
    text.keys = keys(view, &buttons, text.calls_off.as_ref());
    // Escape does what a lone Cancel does: the footer says it in the
    // button's word, not a second word beside it.
    if buttons == ["Cancel"] {
        for key in &mut text.keys {
            if *key == CLOSE {
                key.1 = "Cancel";
            }
        }
    }
    text.heading = heading;
    text.instructions = instructions;
    text.buttons = buttons;
    text
}

/// The finish page's button back to choosing a Phone, when the window
/// opened on it for the Phone already set up.
pub const PAIR_ANOTHER: &str = "Pair another phone";

/// On the finish page opened again for the Phone set up, the next Call
/// isn't the first: "Place a call", not "Place your first call" (#389).
fn again_not_first(
    step: &SetupStep,
    text: &mut SetupWindowText,
    mut instructions: Vec<Instruction>,
) -> Vec<Instruction> {
    if matches!(
        step,
        SetupStep::Done {
            pair_another: true,
            ..
        }
    ) {
        let card = text.keybinding.as_mut().map(|card| &mut card.text);
        for sentence in instructions
            .iter_mut()
            .map(|instruction| &mut instruction.text)
            .chain(card)
        {
            if let Some(rest) = sentence.strip_prefix(FIRST_CALL) {
                *sentence = format!("{AGAIN_CALL}{rest}");
            }
        }
    }
    instructions
}

const FIRST_CALL: &str = "Place your first call:";
const AGAIN_CALL: &str = "Place a call:";

/// The finish page's button that asks for Contacts again: Ask again after
/// an unanswered prompt, Try again after a failed sync.
fn contacts_again_label(contacts: ContactsOutcome) -> &'static str {
    if contacts == ContactsOutcome::SyncFailed {
        "Try again"
    } else {
        "Ask again"
    }
}

/// `buttons`, and on the finish page that offers it, the button that asks
/// for Contacts again, after Done, so Enter stays Done's.
fn with_contacts_again(step: &SetupStep, mut buttons: Vec<&'static str>) -> Vec<&'static str> {
    if let SetupStep::Done { contacts, .. } = step
        && step.offers_contacts_again()
    {
        buttons.push(contacts_again_label(*contacts));
    }
    buttons
}

/// `buttons`, and on the finish page the window opened on for the Phone
/// set up, the way back to choosing a Phone, last, after Done, so never
/// Enter's (#389). Not while the keybinding's line is confirmed: that page
/// is about the line alone.
fn with_pair_another(
    step: &SetupStep,
    text: &SetupWindowText,
    mut buttons: Vec<&'static str>,
) -> Vec<&'static str> {
    if matches!(
        step,
        SetupStep::Done {
            pair_another: true,
            ..
        }
    ) && text.line.is_none()
    {
        buttons.push(PAIR_ANOTHER);
    }
    buttons
}

/// A page's heading, instructions and buttons, the default one first.
type Page = (String, Vec<Instruction>, Vec<&'static str>);

/// The page that lists the Phones nearby to choose from.
fn choose(desktop: &str) -> Page {
    (
        "Connect your phone".to_owned(),
        vec![
            Instruction::phone("Open Settings, then Connected devices."),
            Instruction::phone("Tap Pair new device, and keep that screen open."),
            Instruction::here(format!(
                "Choose your phone below, or tap {desktop} on your phone."
            )),
        ],
        vec!["Cancel"],
    )
}

/// The first page, and in `empty_list` what shows while no Phone is listed.
fn choosing(view: &SetupWindowView, desktop: &str, empty_list: &mut Option<&'static str>) -> Page {
    // Nothing to look for while pairing waits for calls.
    let calls_off = view.calls_off.is_some_and(|off| off.blocks_step);
    // While Bluetooth is off or blocked nothing is looked for, and how this
    // computer shows on phones isn't known yet (#315).
    let bluetooth_off = view.bluetooth_off;
    *empty_list = (!calls_off && !bluetooth_off).then_some("Looking for phones nearby…");
    let (heading, mut instructions, buttons) = choose(desktop);
    // A Phone tapping this computer is turned down while calls are off, and
    // nothing is looked for, so its name isn't known either: here the page
    // says only what follows once what it waits for is on (#369).
    let once = match (bluetooth_off, calls_off) {
        (true, true) => "Once both are on, choose your phone below.",
        (true, false) => "Once Bluetooth is on, choose your phone below.",
        (false, true) => "Once calls are on, choose your phone below.",
        (false, false) => return (heading, instructions, buttons),
    };
    instructions.pop();
    instructions.push(Instruction::here(once));
    (heading, instructions, buttons)
}

const ENTER: &[&str] = &["Enter"];
const CLOSE: (&[&str], &str) = (&["Esc"], "Close");
const NEXT: (&[&str], &str) = (&["Tab"], "Next button");

/// The keys that work now, for the foot of the window, Enter naming the
/// button that has the keyboard: the one the window last reported, after
/// Tab or Shift+Tab, while it is still there. Otherwise the button that
/// takes the keyboard by itself: Turn calls on while calls are off and the
/// step waits for them, a Problem's button while it blocks the step, and
/// otherwise the step's default.
fn keys(
    view: &SetupWindowView,
    buttons: &[&'static str],
    calls_off: Option<&SetupCallsOffText>,
) -> Keys {
    let blocked = view.calls_off.is_some_and(|off| off.blocks_step);
    let reported = match (view.focus, &view.step) {
        (Some(SetupFocus::TurnCallsOn), _) => calls_off.map(turn_calls_on_keys),
        (Some(SetupFocus::Problem(problem)), _) => Some(problem_keys(problem)),
        (Some(SetupFocus::Button(index)), _) => buttons
            .get(index)
            .map(|button| button_keys(buttons, button)),
        (Some(SetupFocus::Phone), SetupStep::Choose { phones }) => {
            Some(choose_keys(phones, blocked))
        }
        (Some(SetupFocus::Phone) | None, _) => None,
    };
    if let Some(keys) = reported {
        return keys;
    }
    if let Some(off) = calls_off.filter(|_| blocked) {
        return turn_calls_on_keys(off);
    }
    if let Some(problem) = view.problem_has_focus {
        return problem_keys(problem);
    }
    match (&view.step, buttons.first()) {
        (SetupStep::Choose { phones }, _) => choose_keys(phones, blocked),
        (_, Some(default)) => button_keys(buttons, default),
        (_, None) => vec![CLOSE],
    }
}

/// While choosing, a Phone listed has the keyboard. Enter pairs it unless
/// calls are off and `blocked` pairing until they are on.
fn choose_keys(phones: &[Phone], blocked: bool) -> Keys {
    let mut keys = Keys::new();
    if phones.len() > 1 {
        keys.push((&["↑", "↓"], "Choose"));
    }
    if !phones.is_empty() && !blocked {
        keys.push((ENTER, "Pair"));
    }
    keys.push(CLOSE);
    keys
}

/// `button`, one of the step's `buttons`, has the keyboard.
fn button_keys(buttons: &[&'static str], button: &'static str) -> Keys {
    match buttons {
        // Enter and Escape do one thing, but two keycaps in one entry
        // read as a chord, as Alt Q does: an entry each.
        [_] => vec![(ENTER, button), CLOSE],
        _ => vec![(ENTER, button), NEXT, CLOSE],
    }
}

fn problem_keys(problem: ProblemKind) -> Keys {
    let does = fix_label(problem).unwrap_or_else(copy_command_label);
    vec![(ENTER, does), NEXT, CLOSE]
}

fn turn_calls_on_keys(off: &SetupCallsOffText) -> Keys {
    vec![(ENTER, off.button), NEXT, CLOSE]
}

/// `file` as the Setup Window names it: relative to `home` as `~` when it
/// is in it, otherwise whole.
#[must_use]
pub fn shown_path(file: &str, home: Option<&str>) -> String {
    let Some(home) = home.map(|home| home.trim_end_matches('/')) else {
        return file.to_owned();
    };
    match file.strip_prefix(home) {
        Some(rest) if !home.is_empty() && rest.starts_with('/') => format!("~{rest}"),
        _ => file.to_owned(),
    }
}

/// The parts of `text` a line may not break inside: a line may break only
/// at a space or after a `/`, so a path wraps between its folders and never
/// in the middle of a name, hyphens and dots included.
#[must_use]
pub fn unbreakable_runs(text: &str) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut start = 0;
    for (at, character) in text.char_indices() {
        if character == ' ' || character == '/' {
            let end = at + character.len_utf8();
            runs.push(start..end);
            start = end;
        }
    }
    if start < text.len() {
        runs.push(start..text.len());
    }
    runs
}

/// The step for a Phone that didn't answer.
fn phone_unreachable(phone: &Phone) -> Page {
    (
        format!("Can't reach {}", phone.name),
        vec![
            Instruction::phone("Turn Bluetooth on, and keep it close to this computer."),
            Instruction::here("Then choose Try again."),
        ],
        vec!["Try again", "Close"],
    )
}

fn pairing_lost(text: &mut SetupWindowText, phone: &Phone) -> Page {
    text.summary = Some(format!("{} forgot this computer.", phone.name));
    (
        format!("Pair {} again", phone.name),
        vec![Instruction::here(
            "Choose Pair again to replace the old pairing.",
        )],
        vec!["Pair again", "Close"],
    )
}

/// The Phone is found only while its "Pair new device" screen is open
/// (inferred from Android's behaviour; not measured on the Pixel).
fn pairing_again(phone: &Phone) -> Page {
    (
        format!("Pairing with {} again…", phone.name),
        vec![
            Instruction::phone("Open Settings, then Connected devices, then Pair new device."),
            Instruction::phone("When it asks, check the code and tap Pair."),
        ],
        vec!["Cancel"],
    )
}

fn phone_calls_off(text: &mut SetupWindowText, phone: &Phone, desktop: &str) -> Page {
    text.summary = Some(format!("{} is paired, but not sharing calls.", phone.name));
    (
        "Turn on Phone calls".to_owned(),
        vec![
            Instruction::phone("Open Settings, then Connected devices."),
            Instruction::phone(format!("Tap the settings icon next to {desktop}.")),
            Instruction::phone("Switch Phone calls on."),
            Instruction::here("Then choose Try again."),
        ],
        vec!["Try again", "Close"],
    )
}

fn contacts_warning(text: &mut SetupWindowText, phone: &Phone) -> Page {
    text.summary = Some(format!(
        "{} is connected. Contacts let calls show names.",
        phone.name
    ));
    (
        "Your phone is about to ask".to_owned(),
        vec![Instruction::phone(
            "When it asks to share contacts and call history, tap Allow.",
        )],
        vec!["Close"],
    )
}

/// What the countdown counts, so it isn't a bare number.
const COUNTDOWN_LABEL: &str = "left to answer";

fn contacts_prompt(text: &mut SetupWindowText, deadline: Timestamp, now: Timestamp) -> Page {
    text.countdown = Some(seconds_until(deadline, now).to_string());
    text.countdown_label = Some(COUNTDOWN_LABEL);
    (
        "Your phone is asking".to_owned(),
        vec![Instruction::phone(
            "Tap Allow to share contacts and call history.",
        )],
        vec!["Close"],
    )
}

fn contacts_prompt_timed_out(text: &mut SetupWindowText) -> Page {
    // The countdown ran out.
    text.countdown = Some("0".to_owned());
    text.countdown_label = Some("Time ran out");
    text.summary = Some("It isn't sharing contacts yet.".to_owned());
    (
        "Your phone stopped asking".to_owned(),
        vec![
            Instruction::here("Choose Try again."),
            Instruction::phone("Tap Allow."),
        ],
        vec!["Try again", "Skip"],
    )
}

/// The finish page: what was synced, the first Call and the keybinding.
/// It says the Phone is connected only while it is.
fn done(
    text: &mut SetupWindowText,
    phone: &Phone,
    connected: bool,
    contacts: ContactsOutcome,
    keybinding: &KeybindingStage,
    desktop: &str,
    home: Option<&str>,
) -> Page {
    // Away, a Phone that hasn't shared contacts yet just hasn't had the
    // chance: not "Calls still work", which they can't while it is away
    // (#389).
    let not_yet = matches!(
        contacts,
        ContactsOutcome::NotShared | ContactsOutcome::Unanswered | ContactsOutcome::SyncFailed
    );
    text.summary = Some(if !connected && not_yet {
        WHEN_CONNECTED.to_owned()
    } else {
        contacts_outcome(contacts, desktop)
    });
    let (instructions, card, buttons) = finish(keybinding, &mut text.line, home);
    // While the line is confirmed, the page is about the line alone.
    if card.is_some() {
        text.tip = Some(pin_card());
    }
    text.keybinding = card;
    let heading = if connected {
        format!("{} is connected", phone.name)
    } else {
        format!("{} is set up", phone.name)
    };
    (heading, instructions, buttons)
}

/// The sync under way: recent Calls, then Contacts.
fn contacts_syncing(
    text: &mut SetupWindowText,
    call_history: bool,
    contacts: Option<ReadingContacts>,
    contacts_read: bool,
    now: Timestamp,
) -> Page {
    text.sync = Some(sync(call_history, contacts, contacts_read, now));
    (
        "Reading contacts and recent calls…".to_owned(),
        Vec::new(),
        vec!["Close"],
    )
}

/// What the Phone that left hasn't given yet, away or back.
const NOT_READ_YET: &str = "Contacts and recent calls aren't read yet.";

/// The Phone left before Contacts were read: wait for it, then carry on.
fn phone_away(text: &mut SetupWindowText, phone: &Phone, back: bool) -> Page {
    if back {
        text.summary = Some(NOT_READ_YET.to_owned());
        return (
            format!("{} is back", phone.name),
            vec![Instruction::here(
                "Choose Continue. Your phone will ask again.",
            )],
            vec!["Continue", "Close"],
        );
    }
    text.summary = Some(NOT_READ_YET.to_owned());
    (
        format!("{} disconnected", phone.name),
        vec![
            Instruction::phone("Check Bluetooth is on, and keep it nearby."),
            Instruction::here("Once it connects again, choose Continue."),
        ],
        vec!["Close"],
    )
}

fn plural(count: impl Into<u64>, one: &str, many: &str) -> String {
    match count.into() {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    }
}

/// The finish page's Contacts line while the Phone, never synced, is away.
const WHEN_CONNECTED: &str = "Contacts and recent calls sync when your phone connects.";

fn contacts_outcome(outcome: ContactsOutcome, desktop: &str) -> String {
    match outcome {
        ContactsOutcome::Synced { contacts, calls } => format!(
            "Synced {} and {}.",
            plural(count(contacts), "contact", "contacts"),
            plural(count(calls), "recent call", "recent calls")
        ),
        ContactsOutcome::Denied => format!(
            "Your phone isn't sharing contacts, so calls show numbers. To allow it: on your phone open Settings, then Connected devices, tap the settings icon next to {desktop} and turn on Contacts and call history."
        ),
        ContactsOutcome::NotShared => {
            "Your phone isn't sharing contacts yet, so calls show numbers.".to_owned()
        }
        ContactsOutcome::Unanswered => "The contacts request went unanswered, so calls show numbers. Choose Ask again, then tap Allow on your phone.".to_owned(),
        ContactsOutcome::SyncFailed => "Contacts and recent calls didn't sync, so calls show numbers. Choose Try again.".to_owned(),
        ContactsOutcome::SupportMissing => {
            "Contacts support isn't installed on this computer, so calls show numbers.".to_owned()
        }
        ContactsOutcome::Syncing => "Getting contacts and recent calls from your phone…".to_owned(),
        ContactsOutcome::Asking => "Your phone is asking to share contacts. Tap Allow.".to_owned(),
    }
}

fn count(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// The finish page's keybinding: its card, or, while the user confirms it,
/// the exact line and where it goes. The Hyprland config's file is named
/// relative to `home`; the line the user confirms, and the command to bind,
/// are shown exactly as they are written.
fn finish(
    keybinding: &KeybindingStage,
    line: &mut Option<String>,
    home: Option<&str>,
) -> (Vec<Instruction>, Option<SetupCard>, Vec<&'static str>) {
    let card = |text: String| {
        Some(SetupCard {
            title: "Open the dialer from anywhere",
            text,
        })
    };
    // Until a key opens the Dialer, the first Call starts from the bar.
    let from_the_bar = || {
        vec![Instruction::here(
            "Place your first call: choose New call… from Desktop Calls in the bar.",
        )]
    };
    let check = match keybinding {
        KeybindingStage::Checking => {
            let text = "Checking the Hyprland config for a free key…".to_owned();
            return (from_the_bar(), card(text), vec!["Done"]);
        }
        KeybindingStage::Confirming(KeybindingCheck::Available {
            file,
            line: shown,
            before_return,
            ..
        }) => {
            *line = Some(shown.clone());
            let file = shown_path(file, home);
            // One instruction ahead of the line it is about, so nothing to
            // do sits between the line and its buttons (#326).
            let place = if *before_return {
                format!("{file}, just before its final return")
            } else {
                format!("the end of {file}")
            };
            return (
                vec![Instruction::here(format!(
                    "Confirm adds this line to {place}:"
                ))],
                None,
                vec!["Confirm", "Cancel"],
            );
        }
        KeybindingStage::Checked(check) | KeybindingStage::Confirming(check) => check,
    };
    let (text, buttons) = match check {
        KeybindingCheck::Available { keys, file, .. } => (
            format!(
                "Add keybinding binds {} in {}. You'll see the line first.",
                shown_keys(keys),
                shown_path(file, home)
            ),
            vec!["Add keybinding", "Done"],
        ),
        KeybindingCheck::Added { keys, .. } => (
            format!("Place your first call: press {}.", shown_keys(keys)),
            vec!["Done"],
        ),
        KeybindingCheck::Taken {
            keys,
            file,
            command,
        } => (
            format!(
                "{} is taken in {}. Bind another key to run {command}",
                shown_keys(keys),
                shown_path(file, home)
            ),
            vec!["Done"],
        ),
        KeybindingCheck::Unreadable { file, command } => (
            format!(
                "Couldn't read {}. Bind a key yourself to run {command}",
                shown_path(file, home)
            ),
            vec!["Done"],
        ),
        KeybindingCheck::NoConfig { command } => {
            (format!("Bind a key to run {command}"), vec!["Done"])
        }
    };
    let instructions = if matches!(check, KeybindingCheck::Added { .. }) {
        // The keybinding card says how, with the keys.
        Vec::new()
    } else {
        from_the_bar()
    };
    (instructions, card(text), buttons)
}

/// Keys as Hyprland names them, `SUPER + ALT + C`, as people read them:
/// `Super+Alt+C`, written as tooltips write `Ctrl+H`.
pub(super) fn shown_keys(keys: &str) -> String {
    keys.split('+')
        .map(|key| {
            let key = key.trim();
            let mut letters = key.chars();
            letters.next().map_or_else(String::new, |first| {
                first
                    .to_uppercase()
                    .chain(letters.flat_map(char::to_lowercase))
                    .collect()
            })
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Why the last attempt didn't work, or why the window opened, and what to
/// do about it.
fn notice(notice: &SetupNotice) -> String {
    let text = match notice {
        SetupNotice::ChosenPhoneUnpaired { name } => {
            return format!(
                "{} is no longer paired. Pair it again, or choose another phone.",
                name.as_deref().unwrap_or("The phone you chose last")
            );
        }
        SetupNotice::BluetoothUnavailable => "This computer's Bluetooth is off or missing.",
        SetupNotice::PairingRejected => "Pairing was turned down. Choose your phone again.",
        SetupNotice::PairingUnreachable => {
            "Your phone didn't answer. Keep it nearby, with Bluetooth on."
        }
        SetupNotice::PairingFailed => "Pairing didn't finish. Choose your phone again.",
        SetupNotice::PairingNotRemoved => {
            "Couldn't remove the old pairing. Remove your phone in this computer's Bluetooth settings, then choose Pair again."
        }
        SetupNotice::KeybindingNotAdded => "Couldn't add the keybinding. Try again.",
        SetupNotice::KeybindingConfigChanged => {
            "The Hyprland config changed, so nothing was written. Check the new line."
        }
    };
    text.to_owned()
}
