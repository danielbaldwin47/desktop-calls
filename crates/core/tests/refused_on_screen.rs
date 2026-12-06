//! What the Phone refuses the user shows on screen (#440): a refused Mute,
//! Unmute, keypad tone or Hang up as a notice on the Call Window, a refused
//! Answer or Decline on the Banner that comes back, and a Call hung up
//! before the Phone reported it shown after all if the Phone won't hang it
//! up.

use desktop_calls_core::{
    CallId, CallState, CallWindowView, Caller, Effect, Input, Phone, PhoneCommand, State, Timer,
    Timestamp, Transport, messages::Failure, step,
};

const ADDRESS: &str = "AA:BB:CC:DD:EE:FF";
const CALL: CallId = CallId(1);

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
            Input::PhoneConnected {
                address: ADDRESS.to_owned(),
            },
            Input::PhoneCommandDone(PhoneCommand::KeepAudioOnPhone),
            Input::MicrophoneVolumeChanged(11),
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

/// Answered here, connected, with the audio here.
fn live() -> State {
    run(
        ringing(),
        [
            Input::Answer(CALL),
            Input::CallChanged {
                call: CALL,
                state: CallState::Active,
                at: Timestamp(2_000),
            },
            Input::TransportChanged(Transport::Active),
        ],
    )
    .0
}

fn window(state: &State) -> CallWindowView {
    state
        .surfaces()
        .call_window
        .unwrap_or_else(|| panic!("no Call Window"))
}

/// The timer that takes the notice down, among `effects`.
fn notice_timer(effects: &[Effect]) -> Timer {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::StartTimer {
                timer,
                after_ms: 6_000,
            } => Some(*timer),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no timer takes the notice down: {effects:?}"))
}

#[test]
fn a_refused_mute_says_so_on_the_call_window_for_a_while() {
    let (state, effects) = run(
        live(),
        [
            Input::SetMuted(true),
            Input::PhoneCommandFailed(PhoneCommand::SetMicrophoneVolume(0)),
        ],
    );

    assert!(effects.contains(&Effect::ReportError(Failure::MuteFailed)));
    assert_eq!(window(&state).notice, Some(Failure::MuteFailed));

    let (state, _) = run(state, [Input::TimerFired(notice_timer(&effects))]);
    assert_eq!(window(&state).notice, None);
}

#[test]
fn a_refused_unmute_says_so_on_the_call_window() {
    let (state, _) = run(
        live(),
        [
            Input::SetMuted(true),
            Input::PhoneCommandDone(PhoneCommand::SetMicrophoneVolume(0)),
            Input::SetMuted(false),
            Input::PhoneCommandFailed(PhoneCommand::SetMicrophoneVolume(11)),
        ],
    );

    assert!(state.muted());
    assert_eq!(window(&state).notice, Some(Failure::UnmuteFailed));
}

#[test]
fn refused_keypad_tones_say_so_on_the_call_window() {
    let (state, _) = run(
        live(),
        [
            Input::SendTones("1".to_owned()),
            Input::PhoneCommandFailed(PhoneCommand::SendTones("1".to_owned())),
        ],
    );

    assert_eq!(window(&state).notice, Some(Failure::TonesNotSent));
}

#[test]
fn a_refused_hang_up_says_so_and_the_call_window_stays() {
    let (state, _) = run(
        live(),
        [
            Input::HangUp(CALL),
            Input::PhoneCommandFailed(PhoneCommand::HangUp(CALL)),
        ],
    );

    let window = window(&state);
    assert_eq!(window.call, Some(CALL));
    assert_eq!(window.notice, Some(Failure::HangUpFailed));
}

#[test]
fn a_refused_answer_says_so_on_the_banner_that_comes_back() {
    let (state, _) = run(
        ringing(),
        [
            Input::Answer(CALL),
            Input::PhoneCommandFailed(PhoneCommand::Answer(CALL)),
        ],
    );

    let banner = state.surfaces().banner.expect("the Banner is back");
    assert_eq!(banner.notice, Some(Failure::AnswerFailed));
    assert_eq!(state.surfaces().call_window, None);
}

#[test]
fn a_refused_decline_says_so_on_the_banner_that_comes_back() {
    let (state, _) = run(
        ringing(),
        [
            Input::Decline(CALL),
            Input::PhoneCommandFailed(PhoneCommand::HangUp(CALL)),
        ],
    );

    let banner = state.surfaces().banner.expect("the Banner is back");
    assert_eq!(banner.notice, Some(Failure::DeclineFailed));
}

#[test]
fn the_banners_refusal_goes_after_a_while() {
    let (state, effects) = run(
        ringing(),
        [
            Input::Answer(CALL),
            Input::PhoneCommandFailed(PhoneCommand::Answer(CALL)),
        ],
    );
    let banner_notice = |state: &State| state.surfaces().banner.and_then(|banner| banner.notice);

    assert_eq!(banner_notice(&state), Some(Failure::AnswerFailed));

    let (state, _) = run(state, [Input::TimerFired(notice_timer(&effects))]);
    assert_eq!(banner_notice(&state), None);
    assert!(state.ringing());
}

#[test]
fn a_refused_mute_stays_while_another_call_comes_and_goes() {
    let (state, _) = run(
        live(),
        [
            Input::SetMuted(true),
            Input::PhoneCommandFailed(PhoneCommand::SetMicrophoneVolume(0)),
            Input::CallAdded {
                call: CallId(2),
                state: CallState::Waiting,
                caller: Caller::Number("+447700900456".to_owned()),
                at: Timestamp(5_000),
            },
            Input::CallEnded {
                call: CallId(2),
                at: Timestamp(6_000),
            },
        ],
    );

    assert_eq!(window(&state).notice, Some(Failure::MuteFailed));
}

#[test]
fn a_ringing_banner_says_nothing_of_a_refusal_on_the_call_window() {
    let (state, _) = run(
        live(),
        [
            Input::SetMuted(true),
            Input::PhoneCommandFailed(PhoneCommand::SetMicrophoneVolume(0)),
            Input::CallAdded {
                call: CallId(2),
                state: CallState::Waiting,
                caller: Caller::Number("+447700900456".to_owned()),
                at: Timestamp(5_000),
            },
        ],
    );

    let banner = state.surfaces().banner.expect("the Waiting Call rings");
    assert_eq!(banner.notice, None);
}

#[test]
fn asking_again_takes_the_refusal_down() {
    let (state, _) = run(
        live(),
        [
            Input::SetMuted(true),
            Input::PhoneCommandFailed(PhoneCommand::SetMicrophoneVolume(0)),
            Input::SetMuted(true),
        ],
    );

    assert_eq!(window(&state).notice, None);
}

#[test]
fn a_call_hung_up_before_the_phone_reported_it_shows_if_the_phone_wont_hang_it_up() {
    let (state, _) = run(
        connected(),
        [Input::Dial("07700 900123".to_owned()), Input::CancelDial],
    );
    let (state, effects) = run(
        state,
        [Input::CallAdded {
            call: CALL,
            state: CallState::Dialing,
            caller: Caller::Number("07700900123".to_owned()),
            at: Timestamp(1_000),
        }],
    );
    assert!(effects.contains(&Effect::Phone(PhoneCommand::HangUp(CALL))));

    let (state, _) = run(
        state,
        [Input::PhoneCommandFailed(PhoneCommand::HangUp(CALL))],
    );
    let shown = window(&state);
    assert_eq!(shown.call, Some(CALL));
    assert_eq!(shown.notice, Some(Failure::HangUpFailed));

    // It rings at the other end, still saying why it shows, and goes on to
    // connect in the Call Window, where Hang up ends it.
    let (state, _) = run(
        state,
        [Input::CallChanged {
            call: CALL,
            state: CallState::Alerting,
            at: Timestamp(2_000),
        }],
    );
    assert_eq!(window(&state).notice, Some(Failure::HangUpFailed));
    let (state, _) = run(
        state,
        [Input::CallChanged {
            call: CALL,
            state: CallState::Active,
            at: Timestamp(3_000),
        }],
    );
    assert_eq!(window(&state).call, Some(CALL));
    let (_, effects) = run(state, [Input::HangUp(CALL)]);
    assert!(effects.contains(&Effect::Phone(PhoneCommand::HangUp(CALL))));
}

/// A Hang up the Phone refuses after its Call has gone says nothing on the
/// next Call's window (review of #447).
#[test]
fn a_refusal_for_a_call_already_gone_doesnt_show_on_the_next_call() {
    let (state, _) = run(
        live(),
        [
            Input::HangUp(CALL),
            Input::CallEnded {
                call: CALL,
                at: Timestamp(3_000),
            },
            Input::PhoneCommandFailed(PhoneCommand::HangUp(CALL)),
            Input::TimerFired(Timer::CloseCallWindow(CALL)),
        ],
    );

    let (state, _) = run(state, [Input::Dial("07700 900456".to_owned())]);

    assert_eq!(window(&state).notice, None);
}

/// A refusal on the Call Window goes when the last Call ends.
#[test]
fn a_refusal_goes_with_the_last_call() {
    let (state, _) = run(
        live(),
        [
            Input::SetMuted(true),
            Input::PhoneCommandFailed(PhoneCommand::SetMicrophoneVolume(0)),
            Input::CallEnded {
                call: CALL,
                at: Timestamp(3_000),
            },
            Input::TimerFired(Timer::CloseCallWindow(CALL)),
        ],
    );

    let (state, _) = run(state, [Input::Dial("07700 900456".to_owned())]);

    assert_eq!(window(&state).notice, None);
}
