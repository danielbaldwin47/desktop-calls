//! The Call state machine's rules for collapsing the Call Window to the Call
//! Pill and expanding it again, at its public interface (spec #197, ticket
//! #200).

use desktop_calls_core::{
    AudioLocation, CallId, CallPillLead, CallPillTag, CallState, Caller, Effect, Input, Phone,
    PhoneCommand, State, SyncFailure, Timer, Timestamp, Transport, messages, step,
};

const ADDRESS: &str = "AA:BB:CC:DD:EE:FF";
const CALL: CallId = CallId(1);
const SECOND: CallId = CallId(2);

fn run(state: State, inputs: impl IntoIterator<Item = Input>) -> (State, Vec<Effect>) {
    let mut state = state;
    let mut effects = Vec::new();
    for input in inputs {
        let (next, mut more) = step(state, input);
        state = next;
        effects.append(&mut more);
    }
    (state, effects)
}

fn connected() -> State {
    run(
        State::default(),
        [
            Input::PhonePaired(Phone {
                name: "My Pixel".to_owned(),
                address: ADDRESS.to_owned(),
            }),
            Input::PhonePresent {
                address: ADDRESS.to_owned(),
            },
            Input::PhoneConnected {
                address: ADDRESS.to_owned(),
            },
        ],
    )
    .0
}

fn ringing() -> State {
    run(
        connected(),
        [Input::CallAdded {
            call: CALL,
            state: CallState::Ringing,
            caller: Caller::Number("+447700900123".to_owned()),
            at: Timestamp(1_000),
        }],
    )
    .0
}

/// Answered on the Desktop and connected, with the audio here, and the
/// effects of the Call connecting.
fn connecting() -> (State, Vec<Effect>) {
    run(
        ringing(),
        [
            Input::Answer(CALL),
            Input::TransportChanged(Transport::Active),
            Input::CallChanged {
                call: CALL,
                state: CallState::Active,
                at: Timestamp(2_000),
            },
        ],
    )
}

fn live() -> State {
    connecting().0
}

/// The collapse timers `effects` started, with how long each runs.
fn collapse_timers(effects: &[Effect]) -> Vec<(Timer, u32)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StartTimer {
                timer: timer @ Timer::CollapseCallWindow(_),
                after_ms,
            } => Some((*timer, *after_ms)),
            _ => None,
        })
        .collect()
}

/// The one collapse timer `effects` started.
fn collapse_timer(effects: &[Effect]) -> Timer {
    match collapse_timers(effects)[..] {
        [(timer, 5_000)] => timer,
        ref timers => panic!("one 5 s collapse timer expected: {timers:?}"),
    }
}

fn collapsed(state: &State) -> bool {
    let Some(window) = state.surfaces().call_window else {
        panic!("the Call Window shows");
    };
    window.collapsed
}

fn focused(state: &State) -> bool {
    let Some(window) = state.surfaces().call_window else {
        panic!("the Call Window shows");
    };
    window.focused
}

/// A live Call whose Call Window has collapsed by itself.
fn collapsed_by_itself() -> State {
    let (state, effects) = connecting();
    run(state, [Input::TimerFired(collapse_timer(&effects))]).0
}

#[test]
fn the_call_window_collapses_five_seconds_after_the_call_connects() {
    let (state, effects) = connecting();

    let timer = collapse_timer(&effects);
    assert!(!collapsed(&state), "expanded until the timer runs out");

    let (state, effects) = run(state, [Input::TimerFired(timer)]);

    assert!(collapsed(&state));
    assert!(!focused(&state));
    assert_eq!(collapse_timers(&effects), []);
}

#[test]
fn a_call_answered_on_the_phone_collapses_the_same_way() {
    let (state, effects) = run(
        ringing(),
        [Input::CallChanged {
            call: CALL,
            state: CallState::Active,
            at: Timestamp(2_000),
        }],
    );
    assert_eq!(state.audio_location(), Some(AudioLocation::Phone));

    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);

    assert!(collapsed(&state));
}

#[test]
fn a_call_being_placed_or_ringing_out_never_collapses() {
    let (state, effects) = run(
        connected(),
        [
            Input::Dial("+447700900123".to_owned()),
            Input::CallAdded {
                call: CALL,
                state: CallState::Dialing,
                caller: Caller::Number("+447700900123".to_owned()),
                at: Timestamp(1_000),
            },
            Input::CallChanged {
                call: CALL,
                state: CallState::Alerting,
                at: Timestamp(1_500),
            },
        ],
    );

    assert_eq!(collapse_timers(&effects), []);
    assert!(!collapsed(&state));

    // Escape only gives the keyboard back, so Hang up stays in reach.
    let (state, _) = run(state, [Input::Activate, Input::CollapseCallWindow]);

    assert!(!collapsed(&state));
    assert!(!focused(&state));
}

#[test]
fn the_keyboard_keeps_it_expanded_and_it_collapses_five_seconds_after_it_leaves() {
    let (state, effects) = connecting();
    let first = collapse_timer(&effects);

    // A click gives it the keyboard; the pointer then leaves.
    let (state, _) = run(
        state,
        [
            Input::PointerOverCallWindow(true),
            Input::CallWindowKeyboard(true),
            Input::CallWindowUsed,
            Input::PointerOverCallWindow(false),
        ],
    );
    let (state, effects) = run(state, [Input::TimerFired(first)]);
    assert!(!collapsed(&state), "the keyboard keeps it expanded");
    assert_eq!(collapse_timers(&effects), []);

    let (state, effects) = run(state, [Input::CallWindowKeyboard(false)]);
    let second = collapse_timer(&effects);
    assert_ne!(second, first);

    let (state, _) = run(state, [Input::TimerFired(second)]);
    assert!(collapsed(&state));
}

#[test]
fn the_pointer_keeps_it_expanded_and_it_collapses_five_seconds_after_it_leaves() {
    let (state, effects) = connecting();
    let first = collapse_timer(&effects);

    let (state, _) = run(
        state,
        [Input::PointerOverCallWindow(true), Input::TimerFired(first)],
    );
    assert!(!collapsed(&state), "the pointer keeps it expanded");

    let (state, effects) = run(state, [Input::PointerOverCallWindow(false)]);
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn the_open_keypad_keeps_it_expanded_and_it_collapses_five_seconds_after_it_closes() {
    let (state, effects) = connecting();
    let first = collapse_timer(&effects);

    let (state, _) = run(state, [Input::KeypadShown(true), Input::TimerFired(first)]);
    assert!(!collapsed(&state), "the keypad keeps it expanded");

    let (state, effects) = run(state, [Input::KeypadShown(false)]);
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn a_notice_keeps_it_expanded_and_it_collapses_five_seconds_after_it_goes() {
    let (state, effects) = connecting();
    let first = collapse_timer(&effects);

    // The Phone ignores a Handoff to the Phone: the window says so.
    let (state, handoff) = run(state, [Input::MoveAudio(AudioLocation::Phone)]);
    let Some(timed_out) = handoff.iter().find_map(|effect| match effect {
        Effect::StartTimer {
            timer: timer @ Timer::HandoffTimedOut(_),
            ..
        } => Some(*timer),
        _ => None,
    }) else {
        panic!("a Handoff limit expected: {handoff:?}");
    };
    let (state, _) = run(
        state,
        [Input::TimerFired(timed_out), Input::TimerFired(first)],
    );
    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(window.notice.is_some(), "{window:?}");
    assert!(!window.collapsed, "the notice keeps it expanded");

    // The audio moving answers the notice.
    let (state, effects) = run(state, [Input::TransportChanged(Transport::Idle)]);
    assert_eq!(state.surfaces().call_window.and_then(|w| w.notice), None);
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn lost_contact_keeps_it_expanded() {
    let (state, effects) = connecting();
    let first = collapse_timer(&effects);

    let (state, effects) = run(
        state,
        [
            Input::PhoneAbsent {
                address: ADDRESS.to_owned(),
            },
            Input::PhoneDisconnected {
                address: ADDRESS.to_owned(),
            },
            Input::CallEnded {
                call: CALL,
                at: Timestamp(90_000),
            },
            Input::TimerFired(first),
        ],
    );

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(window.connection_lost);
    assert!(!window.collapsed);
    assert_eq!(collapse_timers(&effects), []);
}

#[test]
fn a_call_on_hold_keeps_it_expanded_and_it_collapses_five_seconds_after_the_swap_back() {
    let (state, effects) = connecting();
    let first = collapse_timer(&effects);

    let (state, effects) = run(
        state,
        [
            Input::CallAdded {
                call: SECOND,
                state: CallState::Waiting,
                caller: Caller::Number("+447700900456".to_owned()),
                at: Timestamp(3_000),
            },
            Input::HoldAndAnswer,
            Input::CallChanged {
                call: CALL,
                state: CallState::Held,
                at: Timestamp(4_000),
            },
            Input::CallChanged {
                call: SECOND,
                state: CallState::Active,
                at: Timestamp(4_000),
            },
            Input::TimerFired(first),
        ],
    );
    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(window.held.is_some());
    assert!(!window.collapsed, "the Call on hold keeps it expanded");
    assert_eq!(collapse_timers(&effects), []);

    let (state, effects) = run(
        state,
        [Input::CallEnded {
            call: CALL,
            at: Timestamp(90_000),
        }],
    );
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn escape_collapses_it_and_gives_the_keyboard_back_even_with_the_keypad_open() {
    let (state, _) = run(
        live(),
        [
            Input::Activate,
            Input::KeypadShown(true),
            Input::CollapseCallWindow,
        ],
    );

    assert!(collapsed(&state));
    assert!(!focused(&state));
    assert_eq!(state.calls()[0].state(), CallState::Active);
}

/// What the Call Window shows for Escape, as one line: `Esc Collapse`.
fn escape_hint(state: &State) -> Option<String> {
    let Some(window) = state.surfaces().call_window else {
        panic!("the Call Window shows");
    };
    messages::call_window_escape(&window).map(|(keys, does)| format!("{} {does}", keys.join(" ")))
}

#[test]
fn the_call_window_shows_esc_collapse_exactly_while_escape_collapses_it() {
    // Ringing out: Escape only gives the keyboard back, so no hint.
    let (calling, _) = run(
        connected(),
        [
            Input::Dial("+447700900123".to_owned()),
            Input::CallAdded {
                call: CALL,
                state: CallState::Alerting,
                caller: Caller::Number("+447700900123".to_owned()),
                at: Timestamp(1_000),
            },
        ],
    );
    assert_eq!(escape_hint(&calling), None);

    // Live: the hint shows, and Escape does what it says.
    let state = live();
    assert_eq!(escape_hint(&state).as_deref(), Some("Esc Collapse"));
    let (state, _) = run(state, [Input::Activate, Input::CollapseCallWindow]);
    assert!(collapsed(&state));

    // Contact lost: Escape still collapses it, so the hint stays.
    let (lost, _) = run(
        live(),
        [
            Input::PhoneAbsent {
                address: ADDRESS.to_owned(),
            },
            Input::PhoneDisconnected {
                address: ADDRESS.to_owned(),
            },
            Input::CallEnded {
                call: CALL,
                at: Timestamp(90_000),
            },
        ],
    );
    assert_eq!(escape_hint(&lost).as_deref(), Some("Esc Collapse"));
}

#[test]
fn clicking_the_call_pill_expands_it_with_the_keyboard() {
    let (state, effects) = run(collapsed_by_itself(), [Input::ExpandCallWindow]);

    assert!(!collapsed(&state));
    assert!(focused(&state));
    assert_eq!(collapse_timers(&effects), [], "the keyboard keeps it open");
}

#[test]
fn the_keybinding_expands_it_with_the_keyboard() {
    let (state, _) = run(collapsed_by_itself(), [Input::Activate]);

    assert!(!collapsed(&state));
    assert!(focused(&state));
}

#[test]
fn clicking_the_indicator_expands_it_with_the_keyboard_and_leaves_the_dialer_shut() {
    let (state, _) = run(collapsed_by_itself(), [Input::IndicatorActivated]);

    assert!(!collapsed(&state));
    assert!(focused(&state));
    assert_eq!(state.surfaces().dialer, None);
}

/// A click on the Indicator does what the keybinding does (#442): with no
/// Call, the Dialer opens; with the Call Window shown, it takes the
/// keyboard; while a Call rings, the Banner does.
#[test]
fn clicking_the_indicator_does_what_the_keybinding_does() {
    let (state, _) = run(connected(), [Input::IndicatorActivated]);
    assert!(state.surfaces().dialer.is_some());

    let (state, _) = run(live(), [Input::IndicatorActivated]);
    assert!(focused(&state));
    assert_eq!(state.surfaces().dialer, None);

    let (state, _) = run(ringing(), [Input::IndicatorActivated]);
    assert_eq!(
        state.surfaces().banner.map(|banner| banner.focused),
        Some(true)
    );
    assert_eq!(state.surfaces().dialer, None);
}

#[test]
fn an_expanded_window_collapses_again_five_seconds_after_escape_leaves_it_alone() {
    let (state, effects) = run(
        collapsed_by_itself(),
        [Input::ExpandCallWindow, Input::CollapseCallWindow],
    );
    assert!(collapsed(&state));
    assert_eq!(collapse_timers(&effects), []);

    // Expanded, then left: the keyboard goes as the pointer never came.
    let (state, effects) = run(
        state,
        [Input::ExpandCallWindow, Input::CallWindowKeyboard(true)],
    );
    assert_eq!(collapse_timers(&effects), []);
    let (state, effects) = run(
        state,
        [Input::ReleaseFocus, Input::CallWindowKeyboard(false)],
    );
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn the_next_call_starts_expanded() {
    let (state, effects) = run(
        collapsed_by_itself(),
        [Input::CallEnded {
            call: CALL,
            at: Timestamp(90_000),
        }],
    );
    assert!(collapsed(&state), "the Call Pill says the Call ended");
    let Some(close) = effects.iter().find_map(|effect| match effect {
        Effect::StartTimer {
            timer: timer @ Timer::CloseCallWindow(_),
            ..
        } => Some(*timer),
        _ => None,
    }) else {
        panic!("a timer to close the window expected: {effects:?}");
    };
    let (state, _) = run(state, [Input::TimerFired(close)]);
    assert_eq!(state.surfaces().call_window, None);

    let (state, _) = run(
        state,
        [Input::CallAdded {
            call: SECOND,
            state: CallState::Ringing,
            caller: Caller::Number("+447700900456".to_owned()),
            at: Timestamp(9_000),
        }],
    );
    let (state, _) = run(
        state,
        [Input::CallChanged {
            call: SECOND,
            state: CallState::Active,
            at: Timestamp(10_000),
        }],
    );
    assert!(!collapsed(&state));
}

#[test]
fn a_late_report_of_the_pointer_or_keyboard_on_the_collapsed_window_is_ignored() {
    let (state, effects) = run(
        collapsed_by_itself(),
        [
            Input::PointerOverCallWindow(true),
            Input::CallWindowKeyboard(true),
            Input::ExpandCallWindow,
            Input::ReleaseFocus,
        ],
    );

    // Neither stale report keeps the window expanded.
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn the_keyboard_the_compositor_hands_a_newly_shown_window_doesnt_keep_it_expanded() {
    let (state, effects) = connecting();

    let (state, _) = run(
        state,
        [
            Input::CallWindowKeyboard(true),
            Input::TimerFired(collapse_timer(&effects)),
        ],
    );

    assert!(collapsed(&state));
}

#[test]
fn a_keystroke_in_a_window_the_compositor_focused_keeps_it_expanded() {
    let (state, effects) = connecting();

    let (state, _) = run(
        state,
        [
            Input::CallWindowKeyboard(true),
            Input::CallWindowUsed,
            Input::TimerFired(collapse_timer(&effects)),
        ],
    );
    assert!(!collapsed(&state));

    let (state, effects) = run(state, [Input::CallWindowKeyboard(false)]);
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn once_the_call_has_ended_the_indicator_opens_the_dialer() {
    // While the Call Pill still says Call ended, and after it has gone.
    let (ended, _) = run(
        collapsed_by_itself(),
        [Input::CallEnded {
            call: CALL,
            at: Timestamp(90_000),
        }],
    );
    assert!(collapsed(&ended), "the Call Pill says Call ended");
    let (gone, _) = run(
        ended.clone(),
        [Input::TimerFired(Timer::CloseCallWindow(CALL))],
    );
    assert!(
        gone.surfaces().call_window.is_none(),
        "the Call Window has gone"
    );

    for state in [ended, gone] {
        let (state, _) = run(state, [Input::IndicatorActivated]);

        assert!(
            state.surfaces().dialer.is_some(),
            "the Indicator opens the Dialer"
        );
    }
}

/// Expanded by itself: shown in full, without taking the keyboard, and with
/// no collapse timer running, as what expanded it keeps it so.
fn expanded_by_itself(state: &State, effects: &[Effect]) {
    assert!(!collapsed(state), "it expands by itself");
    assert!(!focused(state), "without taking the keyboard");
    assert_eq!(collapse_timers(effects), []);
}

#[test]
fn lost_contact_expands_the_collapsed_call_window() {
    let (state, effects) = run(
        collapsed_by_itself(),
        [
            Input::PhoneAbsent {
                address: ADDRESS.to_owned(),
            },
            Input::PhoneDisconnected {
                address: ADDRESS.to_owned(),
            },
            Input::CallEnded {
                call: CALL,
                at: Timestamp(90_000),
            },
        ],
    );

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(window.connection_lost);
    expanded_by_itself(&state, &effects);
}

#[test]
fn a_notice_expands_the_collapsed_call_window_and_it_collapses_again_once_the_notice_goes() {
    // A Handoff the Phone ignores, asked for from the Indicator's menu.
    let (state, handoff) = run(
        collapsed_by_itself(),
        [Input::MoveAudio(AudioLocation::Phone)],
    );
    assert!(
        collapsed(&state),
        "asking for the Handoff doesn't expand it"
    );
    let Some(timed_out) = handoff.iter().find_map(|effect| match effect {
        Effect::StartTimer {
            timer: timer @ Timer::HandoffTimedOut(_),
            ..
        } => Some(*timer),
        _ => None,
    }) else {
        panic!("a Handoff limit expected: {handoff:?}");
    };

    let (state, effects) = run(state, [Input::TimerFired(timed_out)]);

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(window.notice.is_some(), "{window:?}");
    expanded_by_itself(&state, &effects);
    let (state, effects) = run(state, [Input::TransportChanged(Transport::Idle)]);
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn a_call_put_on_hold_from_the_phone_expands_the_collapsed_call_window() {
    let (state, effects) = run(
        collapsed_by_itself(),
        [Input::CallChanged {
            call: CALL,
            state: CallState::Held,
            at: Timestamp(4_000),
        }],
    );

    expanded_by_itself(&state, &effects);
}

fn waiting_call() -> Input {
    Input::CallAdded {
        call: SECOND,
        state: CallState::Waiting,
        caller: Caller::Number("+447700900456".to_owned()),
        at: Timestamp(3_000),
    }
}

#[test]
fn a_ringing_waiting_call_leaves_it_collapsed_and_hold_and_answer_expands_it() {
    let (state, _) = run(collapsed_by_itself(), [waiting_call()]);
    assert!(collapsed(&state), "the Banner shows the Waiting Call");

    let (state, effects) = run(
        state,
        [
            Input::HoldAndAnswer,
            Input::CallChanged {
                call: CALL,
                state: CallState::Held,
                at: Timestamp(4_000),
            },
            Input::CallChanged {
                call: SECOND,
                state: CallState::Active,
                at: Timestamp(4_000),
            },
        ],
    );

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(window.held.is_some());
    expanded_by_itself(&state, &effects);
}

#[test]
fn end_and_answer_expands_it_for_the_new_call_which_collapses_five_seconds_later() {
    let (state, _) = run(collapsed_by_itself(), [waiting_call()]);

    let (state, effects) = run(
        state,
        [
            Input::EndAndAnswer,
            Input::CallEnded {
                call: CALL,
                at: Timestamp(90_000),
            },
            Input::CallChanged {
                call: SECOND,
                state: CallState::Active,
                at: Timestamp(4_000),
            },
        ],
    );

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert_eq!(window.call, Some(SECOND));
    assert!(!collapsed(&state), "it expands for the new Call");
    assert!(!focused(&state));
    let (state, _) = run(state, [Input::TimerFired(collapse_timer(&effects))]);
    assert!(collapsed(&state));
}

#[test]
fn a_new_problem_leaves_it_collapsed() {
    let (state, effects) = run(
        collapsed_by_itself(),
        [Input::ContactsSyncFailed(SyncFailure::Denied)],
    );

    assert!(!state.problems().is_empty(), "a Problem shows");
    assert!(collapsed(&state));
    assert_eq!(collapse_timers(&effects), []);
}

/// Ticket #225: the Call Pill's tag, from the Call Window's view.
fn tag(state: &State) -> Option<CallPillTag> {
    let Some(window) = state.surfaces().call_window else {
        panic!("the Call Window shows");
    };
    window.call_pill_tag()
}

/// Ticket #225: what leads the Call Pill, and whether it is quiet.
fn lead(state: &State) -> (Option<CallPillLead>, bool) {
    let Some(window) = state.surfaces().call_window else {
        panic!("the Call Window shows");
    };
    (window.call_pill_lead(), window.call_pill_quiet())
}

fn muted(state: State) -> State {
    run(
        state,
        [
            Input::SetMuted(true),
            Input::PhoneCommandDone(PhoneCommand::SetMicrophoneVolume(0)),
        ],
    )
    .0
}

/// A Waiting Call answered with Hold & Answer, so the first Call is on hold.
fn holding(state: State) -> State {
    run(
        state,
        [
            waiting_call(),
            Input::HoldAndAnswer,
            Input::CallChanged {
                call: CALL,
                state: CallState::Held,
                at: Timestamp(4_000),
            },
            Input::CallChanged {
                call: SECOND,
                state: CallState::Active,
                at: Timestamp(4_000),
            },
        ],
    )
    .0
}

#[test]
fn the_call_pill_is_tagged_muted_on_phone_or_one_on_hold_and_untagged_otherwise() {
    assert_eq!(tag(&live()), None, "a plain live Call has no tag");
    assert_eq!(tag(&muted(live())), Some(CallPillTag::Muted));
    let (on_phone, _) = run(
        ringing(),
        [Input::CallChanged {
            call: CALL,
            state: CallState::Active,
            at: Timestamp(2_000),
        }],
    );
    assert_eq!(tag(&on_phone), Some(CallPillTag::OnPhone));
    assert_eq!(tag(&holding(live())), Some(CallPillTag::OneOnHold));
}

#[test]
fn muted_outranks_a_held_call_and_lost_contact_has_no_tag() {
    let state = muted(holding(live()));
    assert!(state.muted());
    assert_eq!(
        tag(&state),
        Some(CallPillTag::Muted),
        "talking unheard is the costlier thing to miss"
    );

    let (lost, _) = run(
        live(),
        [
            Input::PhoneAbsent {
                address: ADDRESS.to_owned(),
            },
            Input::PhoneDisconnected {
                address: ADDRESS.to_owned(),
            },
            Input::CallEnded {
                call: CALL,
                at: Timestamp(90_000),
            },
        ],
    );
    assert_eq!(tag(&lost), None, "the Call Pill says On your phone instead");
}

#[test]
fn the_call_pill_leads_with_its_state_and_goes_quiet_once_nothing_on_it_would_act() {
    assert_eq!(lead(&live()), (Some(CallPillLead::Live), false));
    assert_eq!(lead(&muted(live())), (Some(CallPillLead::Muted), false));
    let (on_phone, _) = run(
        ringing(),
        [Input::CallChanged {
            call: CALL,
            state: CallState::Active,
            at: Timestamp(2_000),
        }],
    );
    assert_eq!(lead(&on_phone), (Some(CallPillLead::OnPhone), false));
    let (held, _) = run(
        live(),
        [Input::CallChanged {
            call: CALL,
            state: CallState::Held,
            at: Timestamp(4_000),
        }],
    );
    assert_eq!(
        lead(&held),
        (Some(CallPillLead::OnHold), false),
        "a lone Call on hold doesn't look live"
    );
    let (ended, _) = run(
        live(),
        [Input::CallEnded {
            call: CALL,
            at: Timestamp(90_000),
        }],
    );
    assert_eq!(lead(&ended), (None, true));
}
