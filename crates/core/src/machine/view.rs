//! What the Desktop surfaces show, worked out from the state.

use super::desktop::SetupProblemsView;
use super::quiet_hours_window::QuietHoursWindowView;
use super::ringer_window::RingerWindowView;
use super::setup::SetupWindowView;
use super::{BoundKeys, Focus, State};
use crate::call::{AudioLocation, Call, CallId, CallState, Caller, Codec, Timestamp};
use crate::clock::TimeOfDay;
use crate::indicator::PhoneStatus;
use crate::matching::{ContactMatch, DialerRow};
use crate::messages::Failure;

/// What the Desktop surfaces show, worked out from the state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Surfaces {
    pub banner: Option<BannerView>,
    pub call_window: Option<CallWindowView>,
    pub dialer: Option<DialerView>,
    pub setup_window: Option<SetupWindowView>,
    /// The Desktop's Problems, shown at the top of the open Setup Window.
    pub setup_problems: Option<SetupProblemsView>,
    pub quiet_hours_window: Option<QuietHoursWindowView>,
    pub ringer_window: Option<RingerWindowView>,
}

/// The Dialer's content. While open it has keyboard focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialerView {
    /// What is typed.
    pub query: String,
    /// Who to Call, best first; with nothing typed, the Call History.
    pub rows: Vec<DialerRow>,
    /// How many of `rows`, from the top, are Missed Calls the user hasn't
    /// seen: those the Missed Call cue counted when the Dialer opened.
    pub new_missed: usize,
    /// The row Enter Calls, while there are rows.
    pub selected: Option<usize>,
    /// Why Enter can't Call the selected row, or why what is typed can't be
    /// dialled.
    pub notice: Option<Failure>,
    /// The keys the footer shows, in order: only those that do something
    /// now.
    pub keys: Vec<DialerKey>,
    /// While calls are off: Enter calls anyway, and calls go off again
    /// after (ticket #206). Not while `notice` says why Enter can't Call:
    /// the strip shows that instead.
    pub calls_off: Option<DialerCallsOff>,
    /// Where the Phone is, as the footer shows it at the right.
    pub phone: PhoneStatus,
    /// Different each time the Dialer opens, so the shell knows to put
    /// `query` in the Dialer's text entry afresh, and leave it alone while
    /// the user types.
    pub opened: u32,
}

/// What the Dialer says while calls are off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialerCallsOff {
    /// When they end, if they end at a time.
    pub until: Option<TimeOfDay>,
}

/// A key the Dialer's footer shows, with what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialerKey {
    /// Enter Calls the selected row.
    Call,
    /// Enter Calls the selected row although calls are off.
    CallAnyway,
    /// Up and Down move the selection.
    Move,
    /// Alt+Q opens the Quiet Hours Window (ticket #279).
    QuietHours,
    /// Escape closes the Dialer.
    Close,
}

/// The Incoming Call Banner's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannerView {
    pub call: CallId,
    pub caller: RingingCaller,
    /// The Banner has keyboard focus, so A answers and D declines.
    pub focused: bool,
    /// What the Banner offers for a Waiting Call in place of Answer, or
    /// `None` for the only Call ringing.
    pub waiting: Option<WaitingOptions>,
    /// For a Waiting Call, the user's other Call its choices act on: the
    /// one Hold & Answer holds and End & Answer ends, or, where Answer is
    /// offered, the one that stays on hold.
    pub other: Option<OtherCall>,
    /// What the footer says, once the Hyprland config has been read.
    pub footer: Option<BannerFooter>,
    /// Why the Banner is back: the Phone refused the user's Answer or
    /// Decline for this Call.
    pub notice: Option<Failure>,
}

impl BannerView {
    /// The choices the Banner offers, in the order the footer names their
    /// keys.
    #[must_use]
    pub fn choices(&self) -> Vec<BannerChoice> {
        BannerChoice::offered(self.waiting)
    }
}

/// One of the Banner's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerChoice {
    Answer,
    Decline,
    HoldAndAnswer,
    EndAndAnswer,
}

impl BannerChoice {
    /// The choices a Banner offers, in order, given what a Waiting Call
    /// allows (`None` for the only Call ringing).
    #[must_use]
    pub fn offered(waiting: Option<WaitingOptions>) -> Vec<Self> {
        match waiting {
            None | Some(WaitingOptions::Answer) => vec![Self::Answer, Self::Decline],
            Some(WaitingOptions::HoldOrEnd) => {
                vec![Self::HoldAndAnswer, Self::EndAndAnswer, Self::Decline]
            }
            Some(WaitingOptions::End) => vec![Self::EndAndAnswer, Self::Decline],
        }
    }
}

/// The user's other Call, which a Waiting Call's choices act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherCall {
    pub caller: Caller,
    /// The Contact the other party is, if Contacts say.
    pub contact: Option<ContactMatch>,
}

/// What the Banner's footer says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BannerFooter {
    /// The Banner lacks the keyboard: these keys, as the Hyprland config
    /// writes them (`["SUPER", "ALT", "C"]`), give it the keyboard, and then
    /// the choices' keys act.
    Keybinding(Vec<String>),
    /// No keybinding runs Desktop Calls, so nothing gives the Banner the
    /// keyboard: where to add one.
    NoKeybinding,
    /// `bindings.lua` couldn't be read, so whether a keybinding gives the
    /// Banner the keyboard isn't known: where to find out what to do.
    KeybindingUnreadable,
    /// The Banner has the keyboard: Escape gives it back, and the choices'
    /// keys are on their buttons.
    GiveKeyboardBack,
}

/// Who a ringing Call is from, as the Banner and the Indicator both say it.
/// Worked out once, here, so the two can't disagree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RingingCaller {
    /// The Call rang with no number, and the Phone may still report one,
    /// so nothing yet says the number is withheld.
    Identifying,
    Known {
        caller: Caller,
        /// The Contact the caller is, if Contacts say.
        contact: Option<ContactMatch>,
    },
}

/// The Call Window's content.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is an independent fact about what the Call Window shows, not a mode"
)]
pub struct CallWindowView {
    /// The Call shown, or `None` for a Call placed here that the Phone
    /// hasn't reported yet, or couldn't place.
    pub call: Option<CallId>,
    pub caller: Caller,
    /// The Contact the other party is, if Contacts say.
    pub contact: Option<ContactMatch>,
    pub phase: CallWindowPhase,
    /// The one line under who that says where the Call is heard, or how it
    /// went; `None` while a notice says it instead (contact lost, or the
    /// Call not placed).
    pub state_line: Option<StateLine>,
    /// Where the Call's audio is, while there is a Call to move it for.
    pub audio: Option<CallAudio>,
    /// A failure to explain beside the Call.
    pub notice: Option<Failure>,
    /// The Call Window has keyboard focus.
    pub focused: bool,
    /// The other connected Call, on hold, while there are two: listed below
    /// the live one, which Swap makes live again.
    pub held: Option<HeldCall>,
    /// A Call is on hold while a Waiting Call rings: Swap, Resume and Hang
    /// up aren't offered, as the Phone would answer or decline the Waiting
    /// Call instead (`AT+CHLD`).
    pub waiting_first: bool,
    /// The Desktop has lost contact with the Calls shown, which carry on on
    /// the Phone: nothing in the window acts on them, and Hang up says to
    /// hang up on the Phone.
    pub connection_lost: bool,
    /// The Call Window shows as the Call Pill: the caller, the timer, Mute
    /// and Hang up, in a strip in the bottom-right corner.
    pub collapsed: bool,
    /// A turn-off waits for the Call to end, so calls go off after it: the
    /// Call Window and the Call Pill tag themselves "Off after call"
    /// (ticket #230). Not on a window whose Call is over, or was never
    /// placed.
    pub calls_off_after: bool,
    /// The keys bound to Desktop Calls, as the Hyprland config writes them
    /// (`["SUPER", "ALT", "C"]`), which expand the Call Pill as a click
    /// does; `None` while none are known to be bound.
    pub keybinding: Option<Vec<String>>,
}

/// The one state tag the Call Pill shows under the caller, where one
/// applies. "Off after call" is a second tag beside it, on its own flag
/// (`CallWindowView::calls_off_after`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallPillTag {
    /// The microphone is muted: the other party can't hear the user.
    Muted,
    /// The audio is on the Phone, so Mute works only there.
    OnPhone,
    /// Another Call is on hold.
    OneOnHold,
}

impl CallWindowView {
    /// Whether Escape collapses the window to the Call Pill: once its Call
    /// has connected, so the Call Pill has a Call to show. Before that,
    /// Escape only gives the keyboard back.
    #[must_use]
    pub fn collapses_on_escape(&self) -> bool {
        self.connection_lost
            || matches!(
                self.phase,
                CallWindowPhase::Live { .. } | CallWindowPhase::OnHold { .. }
            )
    }

    /// The tag the Call Pill shows. Muted comes first, since talking while
    /// unheard is the costliest mistake; then a Held Call, which nothing
    /// else on the Call Pill shows; then the audio on the Phone, which its
    /// icon and a disabled Mute also show. None while contact with the Call
    /// is lost: the Call Pill says "On your phone" in place of the timer.
    #[must_use]
    pub fn call_pill_tag(&self) -> Option<CallPillTag> {
        if self.connection_lost {
            return None;
        }
        let live = matches!(self.phase, CallWindowPhase::Live { .. });
        if matches!(self.phase, CallWindowPhase::Live { mute: Mute::On, .. }) {
            Some(CallPillTag::Muted)
        } else if self.held.is_some() {
            Some(CallPillTag::OneOnHold)
        } else if live
            && self
                .audio
                .is_some_and(|audio| audio.location == AudioLocation::Phone)
        {
            Some(CallPillTag::OnPhone)
        } else {
            None
        }
    }

    /// What leads the Call Pill at rest. None once it is quiet.
    #[must_use]
    pub fn call_pill_lead(&self) -> Option<CallPillLead> {
        if self.call_pill_quiet() {
            return None;
        }
        Some(match self.phase {
            CallWindowPhase::Live { mute: Mute::On, .. } => CallPillLead::Muted,
            CallWindowPhase::OnHold { .. } => CallPillLead::OnHold,
            CallWindowPhase::Live { .. }
                if self
                    .audio
                    .is_some_and(|audio| audio.location == AudioLocation::Phone) =>
            {
                CallPillLead::OnPhone
            }
            _ => CallPillLead::Live,
        })
    }

    /// Whether the Call Pill is quiet: once the Call has ended, or contact
    /// with it is lost, nothing on it would act, so it says only who and
    /// what happened, without Mute and Hang up.
    #[must_use]
    pub fn call_pill_quiet(&self) -> bool {
        self.connection_lost || self.phase == CallWindowPhase::Ended
    }
}

/// What leads the Call Pill at rest, left of the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallPillLead {
    /// The live dot: the Call goes on, with nothing to flag.
    Live,
    /// The crossed microphone.
    Muted,
    /// The Phone: the audio is there.
    OnPhone,
    /// The hold icon: the Call is itself on hold.
    OnHold,
}

/// What the Banner offers for a Waiting Call, besides Decline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitingOptions {
    /// Hold & Answer and End & Answer: the user's other Call is connected.
    HoldOrEnd,
    /// End & Answer alone: the user's own Call is still being placed, and a
    /// Call nobody has answered can't be put on hold; or another Call is on
    /// hold already, and the Phone holds one Call at a time.
    End,
    /// Answer, which keeps the user's only other Call on hold: there is no
    /// live Call to hold or end.
    Answer,
}

/// A Call on hold behind the one the Call Window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldCall {
    pub call: CallId,
    pub caller: Caller,
    /// The Contact the other party is, if Contacts say.
    pub contact: Option<ContactMatch>,
}

/// What the Call Window says about the Call's audio, and so what its
/// Handoff button offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallAudio {
    /// Where the audio is now.
    pub location: AudioLocation,
    /// Where the Desktop has asked the audio to go, until that Handoff is
    /// over; `None` with no Handoff.
    pub moving: Option<AudioLocation>,
}

/// Where the Call in the Call Window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallWindowPhase {
    /// Answered here, and not yet connected.
    Connecting,
    /// Placed here, and the other end isn't ringing yet.
    Calling,
    /// Placed here, and ringing at the other end.
    Ringing,
    /// Placing it failed; the notice says why, and the window closes shortly.
    NotPlaced,
    /// Connected, and on hold, with no live Call beside it: Swap makes it
    /// live again.
    OnHold { active_since: Timestamp },
    /// Connected: the timer runs from `active_since`.
    Live {
        active_since: Timestamp,
        wideband: bool,
        mute: Mute,
    },
    /// Over; the window closes shortly.
    Ended,
}

/// What the Call Window's state line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateLine {
    /// Answered here, and not yet connected.
    Connecting,
    /// Placed here while calls were off, waiting for the Phone to connect
    /// before it is dialled.
    ConnectingToPhone,
    /// Placed here, and the other end isn't ringing yet.
    Calling,
    /// Placed here, and ringing at the other end.
    Ringing,
    /// Live, with the audio here; `wideband` adds the HD mark.
    OnThisComputer { wideband: bool },
    /// Live, with the audio here and the microphone muted: the other party
    /// can't hear the user.
    Muted,
    /// Live, with the audio on the Phone: mute there, or move it here.
    OnYourPhone,
    /// The only Call, on hold.
    OnHold,
    /// Over, after `lasted` seconds connected; `None` if it never connected.
    Ended { lasted: Option<u64> },
}

/// The Call Window's Mute control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mute {
    /// The microphone is on; Mute mutes it.
    Off,
    /// The microphone is muted; Mute unmutes it.
    On,
    /// Mute works only while the Audio Location is the Desktop.
    Unavailable,
}

impl State {
    /// What the Call Window's Mute control offers.
    fn mute(&self) -> Mute {
        if self.muted() {
            Mute::On
        } else if self.audio_location() == Some(AudioLocation::Desktop) {
            Mute::Off
        } else {
            Mute::Unavailable
        }
    }

    /// Where a Handoff under way is taking the audio, if one is.
    fn audio_moving_to(&self) -> Option<AudioLocation> {
        if self.moving_audio.is_some() {
            Some(AudioLocation::Desktop)
        } else if self.moving_to_phone.is_some() {
            Some(AudioLocation::Phone)
        } else {
            None
        }
    }

    /// The Call Window for the Call that lost the Bluetooth connection to
    /// the Phone, while it says so: the Call as it was, with nothing to do
    /// to it from here.
    fn lost_call_window(&self) -> Option<CallWindowView> {
        let connection_lost = self.connection_lost.as_ref()?;
        let lost = &connection_lost.call;
        Some(CallWindowView {
            call: Some(lost.id),
            caller: lost.caller.clone(),
            contact: self.contact(&lost.caller),
            phase: phase(lost, false, Mute::Unavailable),
            state_line: None,
            audio: None,
            notice: Some(connection_lost.notice),
            focused: self.focus == Focus::CallWindow,
            held: connection_lost.held.as_ref().map(|held| HeldCall {
                call: held.id,
                caller: held.caller.clone(),
                contact: self.contact(&held.caller),
            }),
            waiting_first: false,
            connection_lost: true,
            collapsed: self.form.collapsed(),
            calls_off_after: self.calls_off_pending(),
            keybinding: self.bound_keys(),
        })
    }

    /// Who the ringing `call` is from: while it has no number and the Phone
    /// may still report one, nobody yet.
    fn ringing_caller(&self, call: &Call) -> RingingCaller {
        if call.caller == Caller::Withheld && self.awaiting_number.contains(&call.id) {
            RingingCaller::Identifying
        } else {
            RingingCaller::Known {
                caller: call.caller.clone(),
                contact: self.contact(&call.caller),
            }
        }
    }

    /// The Call a Waiting Call's choices act on, given what the Banner
    /// offers: the one on hold where Answer keeps it there, otherwise the
    /// live Call, or the one still being placed.
    fn other_call(&self, options: WaitingOptions) -> Option<OtherCall> {
        let other = if options == WaitingOptions::Answer {
            self.calls.iter().find(|call| call.state == CallState::Held)
        } else {
            self.calls
                .iter()
                .find(|call| call.state == CallState::Active)
                .or_else(|| {
                    self.calls
                        .iter()
                        .find(|call| matches!(call.state, CallState::Dialing | CallState::Alerting))
                })
        }?;
        Some(OtherCall {
            caller: other.caller.clone(),
            contact: self.contact(&other.caller),
        })
    }

    /// The Call Window with `caller` and no Call in progress: one placed
    /// here on its way, ended, or not placed.
    fn callless_window(
        &self,
        call: Option<CallId>,
        caller: Caller,
        phase: CallWindowPhase,
        notice: Option<Failure>,
    ) -> CallWindowView {
        CallWindowView {
            call,
            contact: self.contact(&caller),
            caller,
            audio: None,
            state_line: state_line(phase, None),
            phase,
            notice,
            focused: self.focus == Focus::CallWindow,
            held: None,
            waiting_first: false,
            connection_lost: false,
            collapsed: self.form.collapsed(),
            // Hanging up a Call placed during the exception puts calls back
            // off a step later, so the Ended window must not say otherwise.
            calls_off_after: self.calls_off_pending()
                && !matches!(phase, CallWindowPhase::Ended | CallWindowPhase::NotPlaced),
            keybinding: self.bound_keys(),
        }
    }

    /// What the Desktop surfaces show.
    #[must_use]
    pub fn surfaces(&self) -> Surfaces {
        let banner = self.banner_view();
        // A refusal made beside a Call annotates it; a dial that failed on
        // its own has a Call Window of its own.
        let notice = self
            .notice
            .as_ref()
            .filter(|notice| notice.not_placed.is_none())
            .map(|notice| notice.failure)
            .or(self
                .refused
                .filter(|refused| refused.ringing.is_none())
                .map(|refused| refused.failure))
            .or(self.audio_notice);
        let call_window = self
            .lost_call_window()
            .or_else(|| self.calls_window(notice))
            .or_else(|| {
                let dialling = self
                    .dialling
                    .as_ref()
                    .filter(|dialling| !dialling.cancelled)?;
                let window = self.callless_window(
                    None,
                    Caller::Number(dialling.number.clone()),
                    CallWindowPhase::Calling,
                    notice,
                );
                Some(if dialling.waiting_for_phone {
                    CallWindowView {
                        state_line: Some(StateLine::ConnectingToPhone),
                        ..window
                    }
                } else {
                    window
                })
            })
            .or_else(|| {
                self.hung_up_dial.as_ref().map(|hung_up| {
                    self.callless_window(None, hung_up.caller.clone(), CallWindowPhase::Ended, None)
                })
            })
            .or_else(|| {
                let notice = self.notice.as_ref()?;
                let caller = notice.not_placed.clone()?;
                Some(self.callless_window(
                    None,
                    caller,
                    CallWindowPhase::NotPlaced,
                    Some(notice.failure),
                ))
            })
            .or_else(|| {
                self.ended.as_ref().map(|ended| CallWindowView {
                    state_line: Some(StateLine::Ended {
                        lasted: ended.lasted,
                    }),
                    ..self.callless_window(
                        Some(ended.id),
                        ended.caller.clone(),
                        CallWindowPhase::Ended,
                        None,
                    )
                })
            });
        Surfaces {
            banner,
            call_window,
            dialer: self.dialer_view(),
            setup_window: self.setup_window_view(),
            setup_problems: self.setup_problems_view(),
            quiet_hours_window: self.quiet_hours_window_view(),
            ringer_window: self.ringer_window_view(),
        }
    }

    /// The Banner for the Call ringing here, if one is. A Call ringing on a
    /// Phone out of reach can't be answered here.
    fn banner_view(&self) -> Option<BannerView> {
        self.calls
            .iter()
            .filter(|_| !self.calls_out_of_reach())
            .find(|call| call.rings_here())
            .map(|call| {
                let waiting = self
                    .waiting_call()
                    .filter(|waiting| waiting.id == call.id)
                    .map(|_| self.waiting_options());
                let focused = self.focus == Focus::Banner;
                BannerView {
                    call: call.id,
                    caller: self.ringing_caller(call),
                    focused,
                    waiting,
                    other: waiting.and_then(|options| self.other_call(options)),
                    footer: if focused {
                        Some(BannerFooter::GiveKeyboardBack)
                    } else {
                        match &self.keybinding {
                            BoundKeys::NotRead => None,
                            BoundKeys::Unbound => Some(BannerFooter::NoKeybinding),
                            BoundKeys::Unreadable => Some(BannerFooter::KeybindingUnreadable),
                            BoundKeys::Keys(keys) => Some(BannerFooter::Keybinding(keys.clone())),
                        }
                    },
                    notice: self
                        .refused
                        .filter(|refused| refused.ringing == Some(call.id))
                        .map(|refused| refused.failure),
                }
            })
    }

    /// The keys bound to Desktop Calls, once known.
    fn bound_keys(&self) -> Option<Vec<String>> {
        match &self.keybinding {
            BoundKeys::Keys(keys) => Some(keys.clone()),
            BoundKeys::NotRead | BoundKeys::Unbound | BoundKeys::Unreadable => None,
        }
    }

    /// The Call Window for the Phone's Calls, with `notice` beside them.
    fn calls_window(&self, notice: Option<Failure>) -> Option<CallWindowView> {
        let (call, held) = self.call_window_calls()?;
        let phase = phase(
            call,
            self.codec.is_some_and(Codec::is_wideband),
            self.mute(),
        );
        let audio = call.state.is_live().then(|| CallAudio {
            location: self.audio_location().unwrap_or(AudioLocation::Phone),
            moving: self.audio_moving_to(),
        });
        Some(CallWindowView {
            call: Some(call.id),
            caller: call.caller.clone(),
            contact: self.contact(&call.caller),
            phase,
            state_line: state_line(phase, audio),
            audio,
            notice,
            focused: self.focus == Focus::CallWindow,
            held: held.map(|held| HeldCall {
                call: held.id,
                caller: held.caller.clone(),
                contact: self.contact(&held.caller),
            }),
            waiting_first: self.has_waiting_call() && self.has_held_call(),
            connection_lost: false,
            collapsed: self.form.collapsed(),
            calls_off_after: self.calls_off_pending(),
            keybinding: self.bound_keys(),
        })
    }

    /// The Calls the Call Window shows: the live one, or failing that the
    /// first it has, and the other Call on hold, if there is one.
    pub(super) fn call_window_calls(&self) -> Option<(&Call, Option<&Call>)> {
        let shown: Vec<&Call> = self
            .calls
            .iter()
            .filter(|call| call.has_call_window() && self.unwanted != Some(call.id))
            .collect();
        let call = shown
            .iter()
            .find(|call| call.state == CallState::Active)
            .or_else(|| shown.first())?;
        let held = shown
            .iter()
            .find(|other| other.id != call.id && other.state == CallState::Held);
        Some((call, held.copied()))
    }

    fn dialer_view(&self) -> Option<DialerView> {
        self.dialer.as_ref().map(|dialer| {
            let selected = (!dialer.rows.is_empty()).then_some(dialer.selected);
            let calls_off = self.calls_off().then(|| DialerCallsOff {
                until: self.calls_off_until().map(|until| until.shown),
            });
            let call = if calls_off.is_some() {
                DialerKey::CallAnyway
            } else {
                DialerKey::Call
            };
            let keys = [
                selected.map(|_| call),
                (dialer.rows.len() > 1).then_some(DialerKey::Move),
                Some(DialerKey::QuietHours),
                Some(DialerKey::Close),
            ];
            // The marked rows are at the top: see `missed_first`.
            let new_missed = if dialer.query.trim().is_empty() {
                self.marks(&dialer.rows)
                    .into_iter()
                    .take_while(|marked| *marked)
                    .count()
            } else {
                0
            };
            DialerView {
                query: dialer.query.clone(),
                rows: dialer.rows.clone(),
                new_missed,
                selected,
                notice: dialer.notice,
                keys: keys.into_iter().flatten().collect(),
                // Why Enter can't Call takes the strip first.
                calls_off: calls_off.filter(|_| dialer.notice.is_none()),
                phone: self.phone_status(),
                opened: dialer.opened,
            }
        })
    }
}

/// What the state line says of a Call the Phone has, in `phase`, with its
/// audio at `audio`.
fn state_line(phase: CallWindowPhase, audio: Option<CallAudio>) -> Option<StateLine> {
    Some(match phase {
        CallWindowPhase::Connecting => StateLine::Connecting,
        CallWindowPhase::Calling => StateLine::Calling,
        CallWindowPhase::Ringing => StateLine::Ringing,
        CallWindowPhase::OnHold { .. } => StateLine::OnHold,
        CallWindowPhase::Live { mute: Mute::On, .. } => StateLine::Muted,
        CallWindowPhase::Live { wideband, .. } => match audio.map(|audio| audio.location) {
            Some(AudioLocation::Desktop) => StateLine::OnThisComputer { wideband },
            Some(AudioLocation::Phone) | None => StateLine::OnYourPhone,
        },
        CallWindowPhase::NotPlaced => return None,
        CallWindowPhase::Ended => StateLine::Ended { lasted: None },
    })
}

/// Where `call` is, as the Call Window shows it.
fn phase(call: &Call, wideband: bool, mute: Mute) -> CallWindowPhase {
    match (call.active_since, call.state) {
        (Some(active_since), CallState::Held) => CallWindowPhase::OnHold { active_since },
        (Some(active_since), state) if state.is_connected() => CallWindowPhase::Live {
            active_since,
            wideband,
            mute,
        },
        (_, CallState::Dialing) => CallWindowPhase::Calling,
        (_, CallState::Alerting) => CallWindowPhase::Ringing,
        _ => CallWindowPhase::Connecting,
    }
}
