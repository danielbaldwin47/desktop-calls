//! The Phone link: the Phone connecting and dropping, its Contacts, the Calls
//! an earlier run left, and how the Phone answers commands.

use super::audio::{activated, ask_once_more, audio_not_moved_to_phone};
use super::call_waiting::{call_waiting_failed, placing_hang_up_failed};
use super::dialling::{dial_failed, hung_up_dial_over, refresh_dialer};
use super::input::{Effect, Input, PhoneCommand, Timer};
use super::presence::{
    hands_free_back, hands_free_connect_done, hands_free_connect_failed, pairing_found,
    wait_for_lost_call,
};
use super::setup::{contacts_read, hold_sync, sync_progress};
use super::{AudioToRestore, FORGET_EARLIER_RUN_MS, Muting, NOTICE_MS, State, contacts_again};
use crate::call::{AudioLocation, CallId, Request, Transport};
use crate::connection::{ConnectionState, Phone};
use crate::contacts::{
    CallHistory, Contacts, ContactsState, SyncFailure, SyncProgress, Unavailable,
};
use crate::earlier_run::EarlierRun;
use crate::messages::Failure;

/// What the Phone refused the user, shown for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Refused {
    pub(super) failure: Failure,
    /// The ringing Call a refused Answer or Decline was for: its Banner,
    /// back once the Phone refused, says it. `None`: the Call Window does.
    pub(super) ringing: Option<CallId>,
    /// A refused Hold & Answer, End & Answer or Swap: moot once any Call
    /// changes. Any other refusal stays its time, as the Call it was about
    /// goes on.
    pub(super) until_calls_change: bool,
}

/// The Phone refused the user `failure`: say so on the Banner of
/// `ringing`, or on the Call Window, for a while.
pub(super) fn refused(
    state: &mut State,
    failure: Failure,
    ringing: Option<CallId>,
    effects: &mut Vec<Effect>,
) {
    show_refusal(
        state,
        Refused {
            failure,
            ringing,
            until_calls_change: false,
        },
        effects,
    );
}

/// Shows `refused` for a while, in place of any earlier refusal.
pub(super) fn show_refusal(state: &mut State, refused: Refused, effects: &mut Vec<Effect>) {
    let failure = refused.failure;
    state.refused = Some(refused);
    state.refusals += 1;
    effects.push(Effect::ReportError(failure));
    effects.push(Effect::StartTimer {
        timer: Timer::DismissRefusal(state.refusals),
        after_ms: NOTICE_MS,
    });
}

/// The refusal numbered `refusal` has shown for long enough, unless a
/// later one took its place.
pub(super) fn dismiss_refusal(state: &mut State, refusal: u32) {
    if refusal == state.refusals {
        state.refused = None;
    }
}

/// The first paired Phone: Desktop Calls follows it, and waits for it to
/// be reachable.
pub(super) fn phone_paired(state: &mut State, phone: Phone, effects: &mut Vec<Effect>) {
    effects.push(Effect::AttachPhone {
        address: phone.address.clone(),
    });
    state.phone = Some(phone);
    state.connection = ConnectionState::Connecting;
}

/// What the Contacts sync reports. The open Dialer lists what it brings.
pub(super) fn contacts_sync(state: &mut State, input: Input, effects: &mut Vec<Effect>) {
    held_contacts(state, input, effects);
    refresh_dialer(state);
}

fn held_contacts(state: &mut State, input: Input, effects: &mut Vec<Effect>) {
    match input {
        Input::ContactsLoaded {
            contacts,
            call_history,
        } => {
            if state.contacts_sync == ContactsState::Unavailable(Unavailable::NotSynced) {
                state.contacts_sync = ContactsState::Ready;
            }
            state.contacts_held = true;
            state.contacts = contacts;
            state.call_history = call_history;
        }
        Input::ContactsSynced {
            contacts,
            call_history,
        } => {
            contacts_again::sync_ended(state);
            state.contacts_sync = ContactsState::Ready;
            state.contacts_held = true;
            state.contacts = contacts;
            state.call_history = call_history;
            contacts_read(state);
        }
        Input::CallHistoryRefreshed(call_history) => state.call_history = call_history,
        Input::ContactsPermissionNeeded { deadline } => {
            contacts_again::prompt_shown(state);
            state.contacts_sync = ContactsState::PermissionNeeded { deadline };
        }
        Input::ContactsSyncProgress(progress) => {
            match &progress {
                // Shared now, after a prompt or after refusing before.
                SyncProgress::Shared => {
                    if let ContactsState::PermissionNeeded { .. } | ContactsState::Denied =
                        state.contacts_sync
                    {
                        state.contacts_sync = ContactsState::Syncing;
                    }
                }
                SyncProgress::CallHistory(call_history) => {
                    state.call_history = call_history.clone();
                }
                SyncProgress::ReadingContacts { .. } | SyncProgress::Finished => {}
            }
            sync_progress(state, &progress);
        }
        Input::ContactsSyncFailed(SyncFailure::Denied) => {
            contacts_again::sync_ended(state);
            if !state.phone_is_here() {
                // The link closing as the Phone left reads as a refusal;
                // the next connect syncs afresh, so nothing is forgotten.
                return;
            }
            // A no on the Phone's prompt is asked again too: Android
            // remembers it and refuses with no prompt, and a Phone that
            // prompts again isn't asked after that (`prompt_shown`).
            let already_denied = std::mem::replace(&mut state.contacts_sync, ContactsState::Denied)
                == ContactsState::Denied;
            if !already_denied {
                // The person said no: keep nothing of theirs.
                state.contacts_held = false;
                state.contacts = Contacts::default();
                state.call_history = CallHistory::default();
                effects.push(Effect::ForgetContacts);
            }
            contacts_again::ask_later(state, effects);
        }
        Input::ContactsSyncFailed(SyncFailure::Unavailable(reason)) => {
            let again = contacts_again::sync_ended(state);
            if !state.phone_is_here() {
                // A sync cut short by the Phone leaving isn't a failure to
                // report; what was synced before still names callers.
            } else if again
                && state.contacts_sync == ContactsState::Denied
                && reason != Unavailable::PromptTimedOut
            {
                // Asking again failed before the Phone shared: it still
                // hasn't, so it is asked again later. Once it has shared, a
                // failure is reported as any other sync's.
                state.contacts_sync = ContactsState::Denied;
                contacts_again::ask_later(state, effects);
            } else {
                state.contacts_sync = ContactsState::Unavailable(reason);
            }
        }
        _ => {}
    }
}

pub(super) fn phone_connected(state: &mut State, effects: &mut Vec<Effect>) {
    pairing_found(state);
    hands_free_back(state);
    wait_for_lost_call(state, effects);
    state.asking_again = state.asking_again.afresh();
    // Every connect syncs, so the Desktop catches up with changes made on
    // the Phone while apart; the Setup Window first warns that the Phone
    // is about to ask whether to share Contacts.
    if !hold_sync(state) {
        state.contacts_sync = ContactsState::Syncing;
        effects.push(Effect::SyncContacts);
    }
    if state.has_desktop_audio() {
        state.connection = ConnectionState::Connected;
    } else {
        // A crash or a dropped link mid-Call must never leave the next
        // Call's audio jumping to the Desktop. Connected means ready for
        // Calls, so it waits until the Phone has done this.
        state.keeping_audio_on_phone = true;
        effects.push(Effect::Phone(PhoneCommand::KeepAudioOnPhone));
    }
}

/// Hands-free dropped. A Phone that never showed as connected stays
/// Connecting, as before it came into range.
pub(super) fn phone_disconnected(state: &mut State) {
    if state.phone_is_here() {
        state.contacts_sync = state.held_contacts_state();
    }
    state.keeping_audio_on_phone = false;
    if state.audio_location() == Some(AudioLocation::Desktop) {
        state.restore_audio = Some(AudioToRestore { call_back: false });
    }
    if state.connection == ConnectionState::Connected {
        state.connection = ConnectionState::Disconnected;
        state.transport = Transport::Idle;
    }
}

/// Startup with what the run before left: its Calls take their direction
/// and timer from it once the Phone lists them again, and a microphone it
/// silenced for Mute still counts as muted.
pub(super) fn pick_up_earlier_run(
    state: &mut State,
    earlier: EarlierRun,
    effects: &mut Vec<Effect>,
) {
    if !earlier.calls.is_empty() {
        effects.push(Effect::StartTimer {
            timer: Timer::ForgetEarlierRun,
            after_ms: FORGET_EARLIER_RUN_MS,
        });
    }
    state.earlier_calls = earlier.calls;
    state.silenced = earlier.restore_microphone_volume;
}

pub(super) fn command_done(state: &mut State, command: &PhoneCommand, effects: &mut Vec<Effect>) {
    if let PhoneCommand::SetMicrophoneVolume(volume) = command
        && state.silenced == Some(*volume)
    {
        state.silenced = None;
    }
    match (command, state.muting) {
        (PhoneCommand::KeepAudioOnPhone, _) if state.keeping_audio_on_phone => {
            state.keeping_audio_on_phone = false;
            state.connection = ConnectionState::Connected;
        }
        (PhoneCommand::SetMicrophoneVolume(0), Muting::Silencing { restore }) => {
            state.muting = Muting::On { restore };
        }
        (PhoneCommand::SetMicrophoneVolume(volume), Muting::Restoring { restore })
            if *volume == restore =>
        {
            state.muting = Muting::Off;
        }
        (PhoneCommand::MoveAudioToDesktop, _) => activated(state, effects),
        (PhoneCommand::ConnectHandsFree, _) => hands_free_connect_done(state, effects),
        _ => {}
    }
}

pub(super) fn command_failed(state: &mut State, command: &PhoneCommand, effects: &mut Vec<Effect>) {
    match *command {
        PhoneCommand::Answer(call) => {
            if let Some(known) = state.call_mut(call)
                && known.request == Request::Answer
            {
                known.request = Request::None;
            }
            // The batch stopped here: the audio was never asked for.
            state.moving_audio = None;
            refused(state, Failure::AnswerFailed, Some(call), effects);
            if !state.has_desktop_audio() {
                effects.push(Effect::Phone(PhoneCommand::KeepAudioOnPhone));
            }
        }
        PhoneCommand::HangUp(call) => {
            let mut declined = false;
            if let Some(known) = state.call_mut(call)
                && matches!(known.request, Request::HangUp | Request::Decline)
            {
                declined = known.request == Request::Decline;
                known.request = Request::None;
            }
            // A Call the user hung up before the Phone reported it goes on:
            // the Call Window shows it after all, so it can be hung up.
            if state.unwanted == Some(call) {
                state.unwanted = None;
            }
            let still_there = state.calls.iter().any(|known| known.id == call);
            if placing_hang_up_failed(state) {
                // Hung up for End & Answer: that is what didn't happen.
                show_refusal(
                    state,
                    Refused {
                        failure: Failure::EndAndAnswerFailed,
                        ringing: None,
                        until_calls_change: true,
                    },
                    effects,
                );
            } else if declined {
                refused(state, Failure::DeclineFailed, Some(call), effects);
            } else if still_there {
                // Gone already, it has nothing left to say.
                refused(state, Failure::HangUpFailed, None, effects);
            }
        }
        PhoneCommand::MoveAudioToDesktop => ask_once_more(state, effects),
        PhoneCommand::MoveAudioToPhone => audio_not_moved_to_phone(state, effects),
        PhoneCommand::ConnectHandsFree => hands_free_connect_failed(state, effects),
        // Without these the Phone never dialled.
        PhoneCommand::AllowAudioOnDesktop | PhoneCommand::Dial(_) => {
            // The Phone dials in order: a dial the user hung up comes first.
            if !hung_up_dial_over(state, effects) {
                dial_failed(state, Failure::DialFailed, effects);
            }
        }
        // The shell has logged it; the next Call end or connect tries again.
        // The Phone is there all the same, so it shows as connected.
        PhoneCommand::KeepAudioOnPhone => {
            if state.keeping_audio_on_phone {
                state.keeping_audio_on_phone = false;
                state.connection = ConnectionState::Connected;
            }
        }
        PhoneCommand::SendTones(_) if !state.calls.is_empty() => {
            refused(state, Failure::TonesNotSent, None, effects);
        }
        PhoneCommand::SendTones(_) => {}
        PhoneCommand::HoldAndAnswer(_)
        | PhoneCommand::EndAndAnswer(_)
        | PhoneCommand::AnswerBesideHeld(_)
        | PhoneCommand::Swap => {
            call_waiting_failed(state, command, effects);
        }
        PhoneCommand::SetMicrophoneVolume(0) => {
            if let Muting::Silencing { .. } = state.muting {
                state.muting = Muting::Off;
                refused(state, Failure::MuteFailed, None, effects);
            }
        }
        PhoneCommand::SetMicrophoneVolume(_) => {
            // Unmuting the user asked for failed: the microphone is still
            // silent, so say so. An unmute because the audio left the
            // Desktop or the Call ended has no Mute left to show.
            if let Muting::Restoring { restore } = state.muting
                && state.audio_location() == Some(AudioLocation::Desktop)
            {
                state.muting = Muting::On { restore };
                refused(state, Failure::UnmuteFailed, None, effects);
            }
        }
    }
}
