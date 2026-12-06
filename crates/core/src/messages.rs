//! Messages: every sentence and label the user reads comes from here.
//!
//! A failure kind goes in; one plain sentence and an optional next action come
//! out. The surfaces' labels and the Call timer's text come from here too. No
//! other code writes text for the user.

use crate::call::{AudioLocation, Caller, Timestamp};
use crate::contacts::NumberLabel;
use crate::indicator::{IndicatorEntry, IndicatorStatus, IndicatorView};
use crate::machine::RingingCaller;
use crate::matching::ContactMatch;
use crate::missed::MissedCallNotice;
use crate::{ConnectionState, Phone};

mod banner;
mod call_pill;
mod call_window;
mod calls_off;
mod checks;
mod dialer;
mod problems;
mod quiet_hours;
mod ringer;
mod setup;
mod setup_parts;
mod when;
pub use banner::{
    FooterPart, banner_consequence, banner_footer, banner_initial, banner_key, footer_text,
};
pub use call_pill::{
    call_pill_tag, call_pill_tooltip, calls_off_after_tag, show_call_tooltip, tag_separator,
};
pub use call_window::{call_window_escape, contact_lost, elapsed, live_notice_heading, state_line};
pub use calls_off::{
    SetupCallsOffText, calls_already_on, calls_kept_on, calls_off_for_too_long,
    calls_off_pending_status, calls_off_status, calls_off_until_unreadable, calls_off_waits,
    calls_turned, calls_turned_notice, phone_left_blocked_by_removal, phone_unblocked_for_removal,
    quiet_hours_cleared, quiet_hours_set, quiet_hours_status, quiet_hours_unreadable,
    setup_calls_off,
};
pub use checks::{
    command_copied, copy_command_label, fix_failed, fix_label, fixing, problem_keycap,
};
pub use dialer::{
    DialerGlyph, DialerRowText, dialer_calls_off, dialer_key, dialer_phone, dialer_row,
    dialer_section,
};
pub use problems::{ProblemKind, problem, problem_heading};
pub use quiet_hours::{QuietHoursWindowText, quiet_hours_window};
pub use ringer::{
    RingerWindowText, ring_sound_name, ringer_file_missing, ringer_file_set, ringer_volume,
    ringer_window,
};
pub use setup::{Keys as FooterKeys, SetupWindowText, setup_window, shown_path, unbreakable_runs};
pub use setup_parts::{
    Instruction, InstructionGroup, Place, SETUP_STAGES, SetupCard, StageMark, SyncRow, SyncText,
    grouped, stage_line, stage_marks,
};
pub use when::{dialer_time, when};

/// A failure the user can be told about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The CLI could not reach the long-running process.
    ServiceNotRunning,
    /// The long-running process answered with something the CLI can't read.
    UnexpectedReply,
    /// The long-running process could not start.
    ServiceFailedToStart,
    /// The Phone did not answer the Call.
    AnswerFailed,
    /// The Phone did not hang up the Call.
    HangUpFailed,
    /// The Phone did not decline the ringing Call, which rings on.
    DeclineFailed,
    /// The Desktop asked to hang up the Call, and can't tell whether the
    /// Phone did: the Hang up may have been lost on its way, or the Phone may
    /// have taken it with no word back before hands-free dropped.
    CallMayStillBeLive,
    /// The Desktop asked for the Call's audio, and the Phone kept it.
    AudioNotMoved,
    /// The Desktop asked to move the Call's audio to the Phone, and it
    /// stayed on the Desktop.
    AudioNotMovedToPhone,
    /// The Call asked about is over, or never existed.
    NoSuchCall,
    /// The Call asked about is no longer ringing.
    CallNotRinging,
    /// What the user asked to Call isn't a number the Phone can dial.
    Undialable,
    /// A Call can't be placed: no Phone is set up.
    PhoneNotSetUp,
    /// A Call can't be placed: the Phone is paired but not connected yet.
    PhoneConnecting,
    /// A Call can't be placed: the Phone is out of range or has Bluetooth off.
    PhoneOutOfRange,
    /// A Call can't be placed: the Phone is in range without hands-free,
    /// which the Desktop is connecting again.
    PhoneReconnecting,
    /// A Call can't be placed: the Phone no longer has the Desktop paired.
    PhonePairingLost,
    /// The Bluetooth connection to the Phone dropped mid-Call, which carries
    /// on on the Phone; the Desktop can't act on it until the Phone is back.
    ConnectionLost,
    /// A Call can't be placed while another Call is live.
    CallInProgress,
    /// The Phone refused the number it was asked to dial.
    NumberRefused,
    /// The Phone refused to dial because it is busy with a Call or a command.
    PhoneBusy,
    /// The Phone doesn't let the Desktop place Calls.
    DialNotSupported,
    /// The Phone has no mobile network to place the Call on.
    NoSignal,
    /// The mobile network didn't respond when the Phone dialled.
    NetworkError,
    /// The Phone didn't place the Call, for a reason it didn't give.
    DialFailed,
    /// There is no connected Call to act on.
    NoLiveCall,
    /// Mute works only while the Audio Location is the Desktop.
    MuteUnavailable,
    /// The Phone did not mute the microphone.
    MuteFailed,
    /// The Phone did not turn the microphone back on.
    UnmuteFailed,
    /// Keypad tones can only be digits, `*` and `#`.
    InvalidTones,
    /// The Phone did not play the keypad tones.
    TonesNotSent,
    /// The Call History row the user chose has a withheld number.
    WithheldNumber,
    /// No Call is waiting to be answered with Hold & Answer or End & Answer.
    NoWaitingCall,
    /// No Call is on hold for Swap to swap to.
    NoHeldCall,
    /// The Phone didn't hold the live Call and answer the waiting one; both
    /// are as they were.
    HoldAndAnswerFailed,
    /// The Phone didn't end the live Call and answer the waiting one; both
    /// are as they were.
    EndAndAnswerFailed,
    /// The Phone didn't swap the live Call and the held one; both are as
    /// they were.
    SwapFailed,
    /// Hold & Answer while the user's own Call is still being placed: a
    /// Call nobody has answered can't be put on hold.
    NotConnectedYet,
    /// Swap, or Hang up on either Call, while one is on hold and a Waiting
    /// Call rings: the Phone would answer the Waiting Call (`AT+CHLD=2`,
    /// `AT+CHLD=1`) or decline it (`AT+CHLD=0`) instead.
    WaitingCallFirst,
    /// Hold & Answer, or Answer, while another Call is on hold already: the
    /// Phone holds one Call at a time.
    AlreadyHolding,
    /// Hold & Answer or End & Answer while the only other Call is on hold:
    /// there is no live Call to hold or end.
    NothingToHoldOrEnd,
    /// Calls turned off until a time that has already passed.
    CallsOffUntilPassed,
    /// BlueZ didn't block the Phone, so calls are still on.
    CallsOffFailed,
    /// BlueZ didn't unblock the Phone, so calls are still off.
    CallsOnFailed,
}

impl Failure {
    /// What the D-Bus error `name`, with `message`, from calling the
    /// long-running process means for the user. The names are the D-Bus
    /// reference implementation's (`dbus-protocol.h`), as zbus's
    /// `fdo::Error` has them: the bus couldn't start the service
    /// (`Spawn.*`), or it never answered (`NoReply`, `Timeout`,
    /// `TimedOut`). dbus-broker, the user's session bus, says a start
    /// failed with `ServiceUnknown` or `NameHasNoOwner` and a message
    /// beginning "Could not activate remote peer" (its `src/bus/driver.c`).
    #[must_use]
    pub fn of_bus_error(name: &str, message: &str) -> Self {
        let Some(name) = name.strip_prefix("org.freedesktop.DBus.Error.") else {
            return Self::UnexpectedReply;
        };
        match name {
            "ServiceUnknown" | "NameHasNoOwner"
                if message.starts_with("Could not activate remote peer") =>
            {
                Self::ServiceFailedToStart
            }
            "ServiceUnknown" | "NameHasNoOwner" => Self::ServiceNotRunning,
            "NoReply" | "Timeout" | "TimedOut" => Self::ServiceFailedToStart,
            spawn if spawn.starts_with("Spawn.") => Self::ServiceFailedToStart,
            _ => Self::UnexpectedReply,
        }
    }

    /// The lower-case kind the control interface's `Error` signal carries.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ServiceNotRunning => "service-not-running",
            Self::UnexpectedReply => "unexpected-reply",
            Self::ServiceFailedToStart => "service-failed-to-start",
            Self::AnswerFailed => "answer-failed",
            Self::HangUpFailed => "hang-up-failed",
            Self::DeclineFailed => "decline-failed",
            Self::CallMayStillBeLive => "call-may-still-be-live",
            Self::AudioNotMoved => "audio-not-moved",
            Self::AudioNotMovedToPhone => "audio-not-moved-to-phone",
            Self::NoSuchCall => "no-such-call",
            Self::CallNotRinging => "call-not-ringing",
            Self::Undialable => "undialable",
            Self::PhoneNotSetUp => "phone-not-set-up",
            Self::PhoneConnecting => "phone-connecting",
            Self::PhoneOutOfRange => "phone-out-of-range",
            Self::PhoneReconnecting => "phone-reconnecting",
            Self::PhonePairingLost => "phone-pairing-lost",
            Self::ConnectionLost => "connection-lost",
            Self::CallInProgress => "call-in-progress",
            Self::NumberRefused => "number-refused",
            Self::PhoneBusy => "phone-busy",
            Self::DialNotSupported => "dial-not-supported",
            Self::NoSignal => "no-signal",
            Self::NetworkError => "network-error",
            Self::DialFailed => "dial-failed",
            Self::NoLiveCall => "no-live-call",
            Self::MuteUnavailable => "mute-unavailable",
            Self::MuteFailed => "mute-failed",
            Self::UnmuteFailed => "unmute-failed",
            Self::InvalidTones => "invalid-tones",
            Self::TonesNotSent => "tones-not-sent",
            Self::WithheldNumber => "withheld-number",
            Self::NoWaitingCall => "no-waiting-call",
            Self::NoHeldCall => "no-held-call",
            Self::HoldAndAnswerFailed => "hold-and-answer-failed",
            Self::EndAndAnswerFailed => "end-and-answer-failed",
            Self::SwapFailed => "swap-failed",
            Self::NotConnectedYet => "not-connected-yet",
            Self::WaitingCallFirst => "waiting-call-first",
            Self::AlreadyHolding => "already-holding",
            Self::NothingToHoldOrEnd => "nothing-to-hold-or-end",
            Self::CallsOffUntilPassed => "calls-off-until-passed",
            Self::CallsOffFailed => "calls-off-failed",
            Self::CallsOnFailed => "calls-on-failed",
        }
    }
}

/// What the user can do about a failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextAction {
    /// A command to copy and run.
    Command(&'static str),
}

/// A sentence for the user, with what they can do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub text: &'static str,
    pub next_action: Option<NextAction>,
}

/// What to tell the user about `failure`.
#[must_use]
pub fn failure(failure: Failure) -> Message {
    let (text, next_action) = match failure {
        Failure::ServiceNotRunning => (
            "Desktop Calls isn't running.",
            Some(NextAction::Command("systemctl --user start desktop-calls")),
        ),
        Failure::UnexpectedReply => (
            "Desktop Calls gave a reply this command doesn't understand. Is an older version still running?",
            None,
        ),
        Failure::ServiceFailedToStart => (
            "Desktop Calls couldn't start; the journal has the details.",
            Some(NextAction::Command(
                "journalctl --user -t desktop-calls -n 20",
            )),
        ),
        Failure::AnswerFailed => ("Couldn't answer. Answer on your phone.", None),
        Failure::HangUpFailed => ("Couldn't hang up. Hang up on your phone.", None),
        Failure::DeclineFailed => ("Couldn't decline. Decline on your phone.", None),
        Failure::CallMayStillBeLive => ("The call may not have ended. Check your phone.", None),
        Failure::AudioNotMoved => (
            "Your phone kept the audio. Tap the audio button on its call screen.",
            None,
        ),
        Failure::AudioNotMovedToPhone => (
            "The audio stayed here. Tap the audio button on your phone's call screen.",
            None,
        ),
        Failure::NoSuchCall => ("That call has already ended.", None),
        Failure::CallNotRinging => ("That call isn't ringing any more.", None),
        Failure::Undialable => ("Not a phone number. Use digits, spaces and + * #.", None),
        Failure::PhoneNotSetUp => ("No phone set up.", None),
        Failure::PhoneConnecting => ("Phone not connected yet. Try again in a moment.", None),
        Failure::PhoneOutOfRange => ("Phone out of range, or its Bluetooth is off.", None),
        // The Dialer's footer says "Reconnecting…" meanwhile.
        Failure::PhoneReconnecting => ("Phone reconnecting. Try again in a moment.", None),
        Failure::PhonePairingLost => (
            "Your phone forgot this computer. Pair it again.",
            Some(NextAction::Command("desktop-calls connect")),
        ),
        Failure::ConnectionLost => ("Connection lost: the call is on your phone.", None),
        Failure::CallInProgress => ("Hang up the current call first.", None),
        Failure::NumberRefused => ("Your phone can't dial that number.", None),
        Failure::PhoneBusy => ("Your phone is busy with another call.", None),
        Failure::DialNotSupported => ("Your phone doesn't allow calls from this computer.", None),
        Failure::NoSignal => ("Your phone has no mobile signal.", None),
        Failure::NetworkError => ("The mobile network didn't respond.", None),
        Failure::DialFailed => ("Your phone couldn't place the call.", None),
        Failure::NoLiveCall => ("There's no connected call right now.", None),
        Failure::MuteUnavailable => ("The audio is on your phone. Mute there.", None),
        Failure::MuteFailed => ("Not muted. They can still hear you.", None),
        Failure::UnmuteFailed => ("Still muted. Try again.", None),
        Failure::InvalidTones => ("Only digits, * and # can be sent as tones.", None),
        Failure::TonesNotSent => ("Tones not sent. Try again.", None),
        Failure::WithheldNumber => ("Withheld numbers can't be called back.", None),
        Failure::NoWaitingCall => ("There's no waiting call to answer.", None),
        Failure::NoHeldCall => ("There's no call on hold to swap to.", None),
        Failure::HoldAndAnswerFailed => ("Couldn't hold your call. Answer on your phone.", None),
        Failure::EndAndAnswerFailed => ("Couldn't end your call. Answer on your phone.", None),
        Failure::SwapFailed => ("Couldn't swap. Swap on your phone.", None),
        Failure::NotConnectedYet => (
            "Your call hasn't connected yet. Choose End & answer or Decline.",
            None,
        ),
        Failure::WaitingCallFirst => (label(Label::WaitingCallFirst), None),
        Failure::AlreadyHolding => (
            "You already have a call on hold. Choose End & answer or Decline.",
            None,
        ),
        Failure::NothingToHoldOrEnd => (
            "Your other call is on hold. Choose Answer or Decline.",
            None,
        ),
        Failure::CallsOffUntilPassed => (calls_off::UNTIL_PASSED, None),
        Failure::CallsOffFailed => ("Couldn't turn calls off. Try again.", None),
        Failure::CallsOnFailed => ("Couldn't turn calls on. Try again.", None),
    };
    Message { text, next_action }
}

/// The Indicator's menu entry that opens the Setup Window, where the
/// keybinding is added.
const CONNECT_YOUR_PHONE: &str = "Phone setup…";

/// The Indicator's status: its menu's first line, and its tooltip without
/// the Problems.
#[must_use]
pub fn indicator_status(status: &IndicatorStatus) -> String {
    match status {
        IndicatorStatus::NoPhone => "No phone set up".to_owned(),
        IndicatorStatus::CallsOff { until, quiet_hours } => {
            calls_off::calls_off(*until, *quiet_hours)
        }
        IndicatorStatus::CallsOffPending => calls_off::PENDING.to_owned(),
        IndicatorStatus::CallsOffAgain => calls_off::AGAIN.to_owned(),
        IndicatorStatus::NotConnected(phone) => format!("{} not connected", phone.name),
        IndicatorStatus::Connected(phone) => format!("{} connected", phone.name),
        IndicatorStatus::OutOfRange(phone) => format!("{} out of range", phone.name),
        // The Call Window's words for it.
        IndicatorStatus::ConnectionLost(phone) => format!("Connection to {} lost", phone.name),
        // No one to say the Call is from yet: the Banner's own words.
        IndicatorStatus::Ringing(RingingCaller::Identifying) => {
            label(Label::IdentifyingCaller).to_owned()
        }
        IndicatorStatus::Ringing(RingingCaller::Known { caller, contact }) => {
            format!("Call from {}", caller_name(caller, contact.as_ref()))
        }
        IndicatorStatus::InCall { caller, contact } => {
            format!("In a call with {}", caller_name(caller, contact.as_ref()))
        }
        // The Call Window's notice, naming the Call.
        IndicatorStatus::CallOnPhone { caller, contact } => format!(
            "Connection lost: call with {} is on your phone",
            caller_name(caller, contact.as_ref())
        ),
    }
}

/// "1 missed call", "2 missed calls": what the Missed Call cue counts.
fn missed_calls(count: u32) -> String {
    if count == 1 {
        "1 missed call".to_owned()
    } else {
        format!("{count} missed calls")
    }
}

/// What the Indicator says on hover: its status, the Missed Calls the cue
/// counts, then each Problem.
#[must_use]
pub fn indicator_tooltip(view: &IndicatorView) -> String {
    let mut tooltip = indicator_status(&view.status);
    if view.missed_calls > 0 {
        tooltip.push_str(" · ");
        tooltip.push_str(&missed_calls(view.missed_calls));
    }
    for problem in &view.problems {
        tooltip.push_str(" · ");
        tooltip.push_str(problem_heading(*problem));
    }
    tooltip
}

/// What an entry in the Indicator's menu says. The status line says
/// [`indicator_status`]; a separator says nothing.
#[must_use]
pub fn indicator_entry(entry: &IndicatorEntry, view: &IndicatorView) -> String {
    match entry {
        IndicatorEntry::Status => indicator_status(&view.status),
        IndicatorEntry::MissedCalls(count) => format!("{}…", missed_calls(*count)),
        IndicatorEntry::OpenDialer => "New call…".to_owned(),
        IndicatorEntry::ConnectPhone => CONNECT_YOUR_PHONE.to_owned(),
        IndicatorEntry::Separator => String::new(),
        IndicatorEntry::TurnCallsOff { .. } => calls_off::TURN_CALLS_OFF.to_owned(),
        IndicatorEntry::CallsOffUntilTurnedOn => calls_off::UNTIL_TURNED_ON.to_owned(),
        IndicatorEntry::CallsOffForAnHour(until) => calls_off::for_an_hour(until.shown),
        IndicatorEntry::CallsOffUntilMorning(until) => calls_off::until_morning(until.shown),
        IndicatorEntry::TurnCallsOn => calls_off::TURN_CALLS_ON.to_owned(),
        IndicatorEntry::KeepCallsOn => calls_off::KEEP_CALLS_ON.to_owned(),
        IndicatorEntry::QuietHours(hours) => quiet_hours::menu_entry(*hours),
        IndicatorEntry::Ringer => ringer::MENU_ENTRY.to_owned(),
        IndicatorEntry::HangUp(_) => label(Label::HangUp).to_owned(),
        IndicatorEntry::HangUpOnPhone => label(Label::HangUpOnPhone).to_owned(),
        IndicatorEntry::Mute(_) => label(Label::Mute).to_owned(),
        IndicatorEntry::MoveAudio {
            to: AudioLocation::Desktop,
            moving: true,
        } => label(Label::MovingAudioHere).to_owned(),
        IndicatorEntry::MoveAudio {
            to: AudioLocation::Phone,
            moving: true,
        } => label(Label::MovingAudioToPhone).to_owned(),
        IndicatorEntry::MoveAudio {
            to: AudioLocation::Desktop,
            ..
        } => "Move audio to this computer".to_owned(),
        IndicatorEntry::MoveAudio {
            to: AudioLocation::Phone,
            ..
        } => label(Label::MoveAudioToPhone).to_owned(),
        // Its click opens the Setup Window.
        IndicatorEntry::Problem(ProblemKind::PairingLost) => "Pairing lost: pair again…".to_owned(),
        IndicatorEntry::Problem(ProblemKind::ContactsPromptUnanswered) => {
            "Contacts request unanswered: ask again".to_owned()
        }
        IndicatorEntry::Problem(ProblemKind::ContactsDenied) => {
            problem_heading(ProblemKind::ContactsDenied).to_owned()
        }
        // Its click opens the Setup Window, which puts it right.
        IndicatorEntry::Problem(problem) => format!("{}: fix…", problem_heading(*problem)),
    }
}

/// What `desktop-calls audio here` or `audio phone` did: the Phone was
/// asked to move the audio to `location`, or it was there already.
#[must_use]
pub fn audio_requested(location: AudioLocation, already_there: bool) -> &'static str {
    match (location, already_there) {
        (AudioLocation::Desktop, false) => "Moving the audio to this computer.",
        (AudioLocation::Desktop, true) => "The audio is already on this computer.",
        (AudioLocation::Phone, false) => "Moving the audio to your phone.",
        (AudioLocation::Phone, true) => "The audio is already on your phone.",
    }
}

/// Why the control interface's `MoveAudio` refused its argument.
#[must_use]
pub fn unknown_audio_location() -> &'static str {
    "The audio can move to \"desktop\" or \"phone\"."
}

/// What `desktop-calls mute` did.
#[must_use]
pub fn mute_toggled(muted: bool) -> &'static str {
    if muted { "Muted." } else { "Unmuted." }
}

/// What `desktop-calls status` prints: whether the Phone is connected, and
/// each of `problems` with its command (see [`problem_lines`]).
/// `hands_free_lost`: the Phone is in range without hands-free, which the
/// Desktop is connecting again (ticket #216). `contact_lost`: the Desktop
/// has lost contact with the live Call, which carries on on the Phone; the
/// status says so in the Call Window's words (ticket #152). A Problem that
/// keeps the Phone away comes first, and the Phone isn't blamed for it; a
/// lost pairing is said once, by the connection line (#445).
#[must_use]
pub fn status(
    connection_state: &ConnectionState,
    phone: Option<&Phone>,
    hands_free_lost: bool,
    contact_lost: bool,
    problems: &[ProblemKind],
) -> String {
    let kept_away = problems.iter().any(|problem| problem.keeps_phone_away());
    let mut connection = match (connection_state, phone) {
        (ConnectionState::Connecting | ConnectionState::Disconnected, Some(phone))
            if kept_away && !contact_lost && !hands_free_lost =>
        {
            format!("{} can't connect until that's put right.", describe(phone))
        }
        _ => connection_line(connection_state, phone, hands_free_lost, contact_lost),
    };
    if matches!(
        connection_state,
        ConnectionState::NotSetUp | ConnectionState::PairingLost
    ) || phone.is_none()
    {
        connection.push_str("\n  desktop-calls connect");
    }
    let problems: Vec<ProblemKind> = problems
        .iter()
        .copied()
        .filter(|problem| *problem != ProblemKind::PairingLost)
        .collect();
    let mut lines = problem_lines(&problems);
    if kept_away {
        lines.push(connection);
    } else {
        lines.insert(0, connection);
    }
    lines.join("\n")
}

/// Each of `problems` as `desktop-calls status` prints it: its heading
/// and sentence, then its command, if any, on a line of its own.
#[must_use]
pub fn problem_lines(problems: &[ProblemKind]) -> Vec<String> {
    let mut lines = Vec::new();
    for problem in problems {
        let message = self::problem(*problem);
        lines.push(format!("{}. {}", problem_heading(*problem), message.text));
        if let Some(NextAction::Command(command)) = message.next_action {
            lines.push(format!("  {command}"));
        }
    }
    lines
}

/// One sentence saying whether the Phone is connected.
fn connection_line(
    connection_state: &ConnectionState,
    phone: Option<&Phone>,
    hands_free_lost: bool,
    contact_lost: bool,
) -> String {
    match (connection_state, phone) {
        (ConnectionState::NotSetUp, _) | (_, None) => "No phone is set up yet.".to_owned(),
        (ConnectionState::Connecting, Some(phone)) => {
            format!("Connecting to {}.", describe(phone))
        }
        (ConnectionState::Connected, Some(phone)) => format!("Connected to {}.", describe(phone)),
        (ConnectionState::Disconnected, Some(phone)) if contact_lost => format!(
            "Connection to {} lost: the call is on your phone.",
            describe(phone)
        ),
        (ConnectionState::Disconnected, Some(phone)) if hands_free_lost => {
            format!("{} is reconnecting.", describe(phone))
        }
        (ConnectionState::Disconnected, Some(phone)) => {
            format!("{} is out of range or has Bluetooth off.", describe(phone))
        }
        (ConnectionState::PairingLost, Some(phone)) => {
            format!("{} forgot this computer. Pair it again.", describe(phone))
        }
    }
}

fn describe(phone: &Phone) -> String {
    format!("{} ({})", phone.name, phone.address)
}

/// A fixed piece of text on a surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// The Incoming Call Banner's eyebrow.
    IncomingCall,
    /// The Incoming Call Banner's caller line while a Call that rang with
    /// no number may still get one: not yet "Withheld number", which may
    /// be untrue.
    IdentifyingCaller,
    Answer,
    Decline,
    HangUp,
    /// Hang up's label while the Desktop has lost contact with the Call,
    /// which carries on on the Phone: where to hang up instead.
    HangUpOnPhone,
    /// The Call Window's status while the Call connects.
    Connecting,
    /// The Call Window's status while a Call placed here starts.
    Calling,
    /// The Call Window's status while the other end rings.
    Ringing,
    /// The Call Window's status when a Call couldn't be placed.
    CallNotPlaced,
    /// The Call Window's status once the Call is over.
    CallEnded,
    /// Audio Location: the Phone.
    AudioOnPhone,
    /// The Handoff button while the audio is on the Desktop.
    MoveAudioToPhone,
    /// The Handoff button while the Phone brings the audio here.
    MovingAudioHere,
    /// The Handoff button while the audio goes to the Phone, until
    /// hands-free and the Call are back.
    MovingAudioToPhone,
    /// Wideband speech.
    Hd,
    /// The Call Window's button that mutes the microphone.
    Mute,
    /// The same button while the microphone is muted.
    Unmute,
    /// The Call Window's button that shows the keypad's buttons.
    Keypad,
    /// What the Call Window says, unmistakably, while muted.
    MicrophoneMuted,
    /// The keypad's tone entry, before anything is typed.
    KeypadPlaceholder,
    /// The Dialer's text entry, before anything is typed.
    DialerPlaceholder,
    /// What the Dialer lists when nothing matches what is typed.
    NoMatches,
    /// A Missed Call's row in the Dialer starts its detail line so.
    Missed,
    /// A Call History row with a withheld number.
    CantCallBack,
    /// The Missed Call notification's button that places the Call.
    CallBack,
    /// The Missed Call notification's button that closes it.
    Dismiss,
    /// The Missed Call notification's click, for desktops that label it.
    ShowInDialer,
    /// The Incoming Call Banner's eyebrow for a Waiting Call.
    WaitingCall,
    /// The Banner's button that holds the live Call and answers the waiting
    /// one.
    HoldAndAnswer,
    /// The Banner's button that ends the live Call and answers the waiting
    /// one.
    EndAndAnswer,
    /// The Call Window's button that swaps the live Call and the held one.
    Swap,
    /// The same button with only a Call on hold: it makes that Call live
    /// again.
    Resume,
    /// What the Call Window says of a Call on hold.
    OnHold,
    /// What the Call Window says in place of Swap, Resume and Hang up while a
    /// Call is on hold and a Waiting Call rings.
    WaitingCallFirst,
    /// What the Call Pill says in place of the timer while the Desktop has
    /// lost contact with the Call, which carries on on the Phone.
    OnYourPhone,
    /// What the Call Pill adds while another Call is on hold.
    OneOnHold,
    /// The Call Window's audio tile while the audio is on the Desktop.
    ToPhone,
    /// The Call Window's audio tile while the audio is on the Phone.
    MoveHere,
    /// The Call Window's audio tile while a Handoff is under way.
    Moving,
    /// The line under a bare number: no Contact has it.
    NotInContacts,
    /// The heading of the Call Window's notice while the Desktop has lost
    /// contact with the Call.
    ConnectionToPhoneLost,
    /// The tooltip of the Call Window's Hang up for the Held Call.
    HangUpHeldCall,
}

/// The text of `label`.
#[must_use]
pub fn label(label: Label) -> &'static str {
    match label {
        Label::IncomingCall => "Incoming call",
        Label::IdentifyingCaller => "Identifying caller…",
        Label::Answer => "Answer",
        Label::Decline => "Decline",
        Label::HangUp => "Hang up",
        Label::HangUpOnPhone => "Hang up on your phone",
        Label::Connecting => "Connecting…",
        Label::Calling => "Calling…",
        Label::Ringing => "Ringing…",
        Label::CallNotPlaced => "Call not placed",
        Label::CallEnded => "Call ended",
        Label::AudioOnPhone => "Audio on phone",
        Label::MoveAudioToPhone => "Move audio to phone",
        Label::MovingAudioHere => "Moving audio here…",
        Label::MovingAudioToPhone => "Moving audio to phone…",
        Label::Hd => "HD",
        Label::Mute => "Mute",
        Label::Unmute => "Unmute",
        Label::Keypad => "Keypad",
        Label::MicrophoneMuted => "Microphone muted",
        Label::KeypadPlaceholder => "Type digits to send tones",
        Label::DialerPlaceholder => "Name or number",
        Label::NoMatches => "No matches",
        Label::Missed => "Missed",
        Label::CantCallBack => "can't be called back",
        Label::CallBack => "Call back",
        Label::Dismiss => "Dismiss",
        Label::ShowInDialer => "Show in dialer",
        Label::WaitingCall => "Waiting call",
        Label::HoldAndAnswer => "Hold & answer",
        Label::EndAndAnswer => "End & answer",
        Label::Swap => "Swap",
        Label::Resume => "Resume",
        Label::OnHold => "On hold",
        Label::WaitingCallFirst => "Answer or decline the waiting call first.",
        Label::OnYourPhone => "On your phone",
        Label::OneOnHold => "1 on hold",
        Label::ToPhone => "To phone",
        Label::MoveHere => "Move here",
        Label::Moving => "Moving…",
        Label::NotInContacts => "Not in contacts",
        Label::ConnectionToPhoneLost => "Connection to phone lost",
        Label::HangUpHeldCall => "Hang up the held call",
    }
}

/// How the other party is shown: the Contact's name, if Contacts name them
/// and the name isn't empty, otherwise as [`caller`] shows them.
#[must_use]
pub fn caller_name(caller: &Caller, contact: Option<&ContactMatch>) -> String {
    match contact {
        Some(contact) if !contact.name.trim().is_empty() => contact.name.clone(),
        _ => self::caller(caller),
    }
}

/// What kind of number a Contact's number is, as the surfaces show it.
#[must_use]
pub fn number_label(label: &NumberLabel) -> String {
    label.as_str().to_lowercase()
}

/// The line under a Contact's name: the number's label and the number,
/// such as `mobile · +44 7700 900123`.
#[must_use]
pub fn caller_detail(number_label: &str, number: &str) -> String {
    if number_label.is_empty() {
        number.to_owned()
    } else {
        format!("{number_label} · {number}")
    }
}

/// How the other party is shown until Contacts can name them: the number,
/// formatted for reading, or "Withheld number".
#[must_use]
pub fn caller(caller: &Caller) -> String {
    match caller {
        Caller::Number(number) => crate::number::format(number),
        Caller::Withheld => "Withheld number".to_owned(),
    }
}

/// Does in advance the work the first [`caller`] for a number would
/// otherwise do: loading the phone-number metadata. That work is slow enough
/// (over a second on a slow CPU in a debug build) to hold up the Incoming
/// Call Banner, so the shell calls this once, off the main thread, at
/// startup.
pub fn prepare_caller() {
    crate::number::prepare();
}

/// What a desktop notification says: its summary, and the body under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationText {
    pub summary: String,
    pub body: String,
}

/// What the Missed Call notification says: who, in the summary; under it
/// the Contact's number label and when, as [`when`] shows it ("mobile ·
/// 14:05"); for repeats, how many and when the latest was. Omarchy lets a
/// notification through Do Not Disturb if it looks like a verification code
/// (4 to 8 digits near a word such as code, pin or confirm), so none of
/// these words is used, and in a Contact's name or number label each is
/// hidden from Omarchy (see [`hide_verification_code_keywords`]).
#[must_use]
pub fn missed_call(
    notice: &MissedCallNotice,
    now: Timestamp,
    utc_offset_seconds: i64,
) -> NotificationText {
    let who = match (&notice.caller, notice.count) {
        (Caller::Withheld, 1) => "a withheld number".to_owned(),
        (Caller::Withheld, _) => "withheld numbers".to_owned(),
        (caller, _) => caller_name(caller, notice.contact.as_ref()),
    };
    let summary = if notice.count == 1 {
        format!("Missed call from {who}")
    } else {
        format!("{} missed calls from {who}", notice.count)
    };
    let time = when(notice.at, now, utc_offset_seconds);
    let mut body = if notice.count == 1 {
        match &notice.contact {
            Some(contact) if !contact.name.trim().is_empty() => {
                caller_detail(&number_label(&contact.label), &time)
            }
            _ => time,
        }
    } else {
        format!("Latest {time}")
    };
    if notice.caller == Caller::Withheld {
        body.push_str(" · ");
        body.push_str(label(Label::CantCallBack));
    }
    NotificationText {
        summary: hide_verification_code_keywords(&summary),
        body: hide_verification_code_keywords(&body),
    }
}

/// An invisible character that isn't a letter, so it ends a word for
/// Omarchy's pattern matching. A line never breaks at it, and Omarchy's
/// notification card draws a summary with it pixel for pixel as without
/// (the word joiner, U+2060, comes from a fallback font that makes the line
/// taller).
const ZERO_WIDTH_NON_JOINER: char = '\u{200c}';

/// A part of a verification-code keyword.
enum KeywordPart {
    Letters(&'static str),
    /// White space or a hyphen.
    Separator,
    /// White space, a hyphen, or nothing.
    OptionalSeparator,
}

/// Omarchy 4.5's verification-code keywords: `CODE_WORDS` in its
/// notification plugin's `Detect.js`,
/// `code|otp|one[\s-]?time|verification|verify|passcode|pin|2fa|two[\s-]factor|security key|confirm(?:ation)?`.
const KEYWORDS: [&[KeywordPart]; 12] = {
    use KeywordPart::{Letters, OptionalSeparator, Separator};
    [
        &[Letters("code")],
        &[Letters("otp")],
        &[Letters("one"), OptionalSeparator, Letters("time")],
        &[Letters("verification")],
        &[Letters("verify")],
        &[Letters("passcode")],
        &[Letters("pin")],
        &[Letters("2fa")],
        &[Letters("two"), Separator, Letters("factor")],
        &[Letters("security key")],
        &[Letters("confirmation")],
        &[Letters("confirm")],
    ]
};

/// `text` with a [`ZERO_WIDTH_NON_JOINER`] after the first letter of each whole word
/// Omarchy takes for a verification-code keyword, so it finds none and a
/// Contact's name can't let a notification through Do Not Disturb. The text
/// looks the same.
///
/// Omarchy matches the keywords as JavaScript does without the `u` flag:
/// ignoring ASCII case only, with `\b` between an ASCII word character
/// (`[A-Za-z0-9_]`) and anything else, and `\s` as Unicode white space.
fn hide_verification_code_keywords(text: &str) -> String {
    let mut hidden = String::with_capacity(text.len());
    let mut after_word = false;
    for (at, character) in text.char_indices() {
        hidden.push(character);
        if !after_word && is_keyword_at(&text[at..]) {
            hidden.push(ZERO_WIDTH_NON_JOINER);
        }
        after_word = is_ascii_word(character);
    }
    hidden
}

/// Whether `text` starts with a whole verification-code keyword.
fn is_keyword_at(text: &str) -> bool {
    KEYWORDS.iter().any(|parts| {
        let mut rest = text;
        for part in *parts {
            rest = match part {
                KeywordPart::Letters(letters) => match rest.get(..letters.len()) {
                    Some(start) if start.eq_ignore_ascii_case(letters) => &rest[letters.len()..],
                    _ => return false,
                },
                KeywordPart::Separator | KeywordPart::OptionalSeparator => {
                    match rest.chars().next() {
                        Some(next) if next == '-' || is_javascript_space(next) => {
                            &rest[next.len_utf8()..]
                        }
                        _ if matches!(part, KeywordPart::OptionalSeparator) => rest,
                        _ => return false,
                    }
                }
            };
        }
        !rest.chars().next().is_some_and(is_ascii_word)
    })
}

/// JavaScript's `\w`.
fn is_ascii_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

/// JavaScript's `\s`: white space and line terminators.
fn is_javascript_space(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}
