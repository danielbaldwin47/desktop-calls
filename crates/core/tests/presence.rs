//! The Call state machine while the Phone goes out of range and comes back,
//! at its public interface: connecting it again with waits capped short of
//! the 10 s promise, at once on resume, the pairing lost, and a Call that
//! loses the Bluetooth connection mid-Call.

use desktop_calls_core::{
    BluetoothPower, CallId, CallState, CallWindowPhase, Caller, ConnectFailure, ConnectionState,
    DesktopCheck, Effect, Input, Phone, PhoneCommand, State, Timer, Timestamp,
    messages::{Failure, ProblemKind, indicator_tooltip},
    step,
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

fn paired() -> Input {
    Input::PhonePaired(Phone {
        name: "My Pixel".to_owned(),
        address: ADDRESS.to_owned(),
    })
}

fn present() -> Input {
    Input::PhonePresent {
        address: ADDRESS.to_owned(),
    }
}

fn absent() -> Input {
    Input::PhoneAbsent {
        address: ADDRESS.to_owned(),
    }
}

fn hands_free_up() -> [Input; 2] {
    [
        Input::PhoneConnected {
            address: ADDRESS.to_owned(),
        },
        Input::PhoneCommandDone(PhoneCommand::KeepAudioOnPhone),
    ]
}

fn hands_free_down() -> Input {
    Input::PhoneDisconnected {
        address: ADDRESS.to_owned(),
    }
}

fn connected() -> State {
    let (state, _) = run(State::default(), [paired(), present()]);
    run(state, hands_free_up()).0
}

/// The waits for connecting again the effects started, in milliseconds.
fn reconnect_waits(effects: &[Effect]) -> Vec<(Timer, u32)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StartTimer {
                timer: timer @ Timer::Reconnect(_),
                after_ms,
            } => Some((*timer, *after_ms)),
            _ => None,
        })
        .collect()
}

fn connects(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(
            |effect| matches!(effect, Effect::ConnectPhone { address, .. } if address == ADDRESS),
        )
        .count()
}

fn tooltip(state: &State) -> String {
    indicator_tooltip(&state.indicator(&state.surfaces()))
}

#[test]
fn a_paired_phone_absent_at_startup_is_connected_at_once() {
    let (state, effects) = run(State::default(), [paired(), absent()]);

    assert_eq!(connects(&effects), 1);
    assert_eq!(state.connection_state(), &ConnectionState::Connecting);
}

#[test]
fn a_phone_present_at_startup_is_left_to_connect_by_itself() {
    let (_, effects) = run(State::default(), [paired(), present()]);

    assert_eq!(connects(&effects), 0);
}

#[test]
fn going_out_of_range_is_quiet_and_says_so_on_the_indicator() {
    let (state, effects) = run(connected(), [hands_free_down(), absent()]);

    assert_eq!(state.connection_state(), &ConnectionState::Disconnected);
    assert_eq!(tooltip(&state), "My Pixel out of range");
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::ReportError(_) | Effect::NotifyMissedCall(_))),
        "{effects:?}"
    );
    assert_eq!(connects(&effects), 1);
}

#[test]
fn a_phone_that_doesnt_answer_is_tried_again_after_waits_capped_at_3_s() {
    let (mut state, _) = run(connected(), [hands_free_down(), absent()]);
    let mut waits = Vec::new();
    for attempt in 1..=4 {
        let (next, effects) = step(
            state,
            Input::ConnectPhoneFailed {
                attempt,
                failure: ConnectFailure::Unreachable,
            },
        );
        let [(timer, after_ms)] = reconnect_waits(&effects)[..] else {
            panic!("one wait expected: {effects:?}");
        };
        waits.push(after_ms);
        let (next, effects) = step(next, Input::TimerFired(timer));
        assert_eq!(connects(&effects), 1);
        state = next;
    }

    assert_eq!(waits, [1_000, 2_000, 3_000, 3_000]);
}

#[test]
fn once_the_phone_is_back_the_waits_stop_and_start_short_again() {
    let (state, _) = run(connected(), [hands_free_down(), absent()]);
    let (state, effects) = run(
        state,
        [Input::ConnectPhoneFailed {
            attempt: 1,
            failure: ConnectFailure::Unreachable,
        }],
    );
    let (wait, _) = reconnect_waits(&effects)[0];
    let (state, _) = step(state, Input::TimerFired(wait));
    let (state, effects) = step(
        state,
        Input::ConnectPhoneFailed {
            attempt: 2,
            failure: ConnectFailure::Unreachable,
        },
    );
    let old_wait = reconnect_waits(&effects).last().map(|(timer, _)| *timer);

    let (state, effects) = run(state, [present()]);
    let (state, late) = run(state, old_wait.map(Input::TimerFired));

    assert_eq!(connects(&effects) + connects(&late), 0);
    let (state, effects) = run(state, [absent()]);
    assert_eq!(connects(&effects), 1);
    let (_, effects) = run(
        state,
        [Input::ConnectPhoneFailed {
            attempt: 3,
            failure: ConnectFailure::Unreachable,
        }],
    );
    assert_eq!(
        reconnect_waits(&effects)
            .iter()
            .map(|(_, after_ms)| *after_ms)
            .collect::<Vec<_>>(),
        [1_000]
    );
}

/// Every wait the effects started, fired: the connects that follow.
fn connects_after_waits(state: &State, effects: &[Effect]) -> usize {
    reconnect_waits(effects)
        .iter()
        .map(|(timer, _)| connects(&run(state.clone(), [Input::TimerFired(*timer)]).1))
        .sum()
}

/// Ticket #212: the Phone connects by itself while the Desktop pages it, and
/// the page then fails. A connected Phone is not paged again.
#[test]
fn a_connect_that_fails_after_the_phone_came_back_mid_connect_is_not_tried_again() {
    let (state, _) = run(connected(), [hands_free_down(), absent()]);
    let (state, _) = run(state, [present()]);
    let (state, mut effects) = run(state, hands_free_up());

    let (state, more) = run(
        state,
        [Input::ConnectPhoneFailed {
            attempt: 1,
            failure: ConnectFailure::Unreachable,
        }],
    );
    effects.extend(more);

    assert_eq!(connects(&effects), 0, "{effects:?}");
    assert_eq!(connects_after_waits(&state, &effects), 0);
}

/// Ticket #212: a connect for a Phone the Desktop last heard was away says
/// so, so that a Phone BlueZ has connected after all is reported present
/// rather than paged.
#[test]
fn a_connect_for_a_phone_held_as_away_says_so() {
    let (_, effects) = run(connected(), [hands_free_down(), absent()]);

    assert!(
        effects.contains(&Effect::ConnectPhone {
            address: ADDRESS.to_owned(),
            attempt: 1,
            away: true,
        }),
        "{effects:?}"
    );
}

/// Ticket #212: a hands-free connect result that comes late, with the Phone
/// present, starts no connect either: hands-free results carry no attempt,
/// and each of them reaches the reconnect waits.
#[test]
fn a_late_hands_free_connect_result_does_not_page_a_present_phone() {
    for result in [
        Input::PhoneCommandDone(PhoneCommand::ConnectHandsFree),
        Input::PhoneCommandFailed(PhoneCommand::ConnectHandsFree),
    ] {
        let (state, effects) = run(connected(), [result]);

        assert_eq!(connects(&effects), 0, "{effects:?}");
        assert_eq!(connects_after_waits(&state, &effects), 0);
    }
}

#[test]
fn coming_back_reconnects_hands_free_and_refreshes_contacts_and_call_history() {
    let (state, _) = run(connected(), [hands_free_down(), absent()]);
    let (state, effects) = run(state, [Input::ConnectPhoneDone { attempt: 1 }, present()]);
    let (state, more) = run(state, hands_free_up());

    assert_eq!(state.connection_state(), &ConnectionState::Connected);
    assert!(more.contains(&Effect::SyncContacts), "{more:?}");
    assert!(
        reconnect_waits(&effects).iter().all(|(timer, _)| {
            connects(&run(state.clone(), [Input::TimerFired(*timer)]).1) == 0
        })
    );
}

#[test]
fn nothing_is_connected_while_the_desktop_is_suspended() {
    let (state, _) = run(connected(), [hands_free_down(), absent()]);
    let (state, effects) = run(
        state,
        [
            Input::ConnectPhoneFailed {
                attempt: 1,
                failure: ConnectFailure::Unreachable,
            },
            Input::Suspending,
        ],
    );
    let [(timer, _)] = reconnect_waits(&effects)[..] else {
        panic!("one wait expected: {effects:?}");
    };

    let (_, effects) = run(state, [Input::TimerFired(timer)]);

    assert_eq!(connects(&effects), 0);
}

#[test]
fn resuming_connects_the_phone_at_once() {
    let (state, _) = run(
        connected(),
        [
            Input::Suspending,
            hands_free_down(),
            absent(),
            Input::ConnectPhoneFailed {
                attempt: 1,
                failure: ConnectFailure::Unreachable,
            },
        ],
    );

    let (_, effects) = run(state, [Input::Resumed]);

    assert_eq!(connects(&effects), 1);
}

#[test]
fn resuming_while_a_connect_is_under_way_connects_again_as_soon_as_it_fails() {
    let (state, effects) = run(connected(), [hands_free_down(), absent()]);
    assert_eq!(connects(&effects), 1);

    let (state, effects) = run(state, [Input::Suspending, Input::Resumed]);
    assert_eq!(connects(&effects), 0);
    let (_, effects) = run(
        state,
        [Input::ConnectPhoneFailed {
            attempt: 1,
            failure: ConnectFailure::Unreachable,
        }],
    );

    assert_eq!(connects(&effects), 1);
    assert!(reconnect_waits(&effects).is_empty(), "{effects:?}");
}

fn bluetooth(power: BluetoothPower) -> Input {
    Input::DesktopChecked(DesktopCheck::Bluetooth(power))
}

/// Ticket #213: with the Desktop's Bluetooth off nothing can be paged, so
/// the Phone it dropped is not connected, nor is a connect waited for.
#[test]
fn nothing_is_connected_while_the_desktops_bluetooth_is_off() {
    for off in [BluetoothPower::Off, BluetoothPower::Blocked] {
        let (state, effects) = run(connected(), [bluetooth(off), hands_free_down(), absent()]);

        assert_eq!(connects(&effects), 0, "{effects:?}");
        assert!(reconnect_waits(&effects).is_empty(), "{effects:?}");
        assert_eq!(connects_after_waits(&state, &effects), 0);
    }
}

/// Ticket #213: the Phone dropped as Bluetooth goes off, and the Desktop's
/// connect fails before it hears Bluetooth is off: the wait it started
/// connects nothing.
#[test]
fn a_connect_that_fails_as_bluetooth_goes_off_is_not_tried_again() {
    let (state, _) = run(connected(), [hands_free_down(), absent()]);
    let (state, effects) = run(
        state,
        [
            Input::ConnectPhoneFailed {
                attempt: 1,
                failure: ConnectFailure::Unreachable,
            },
            bluetooth(BluetoothPower::Off),
        ],
    );

    assert_eq!(connects_after_waits(&state, &effects), 0);
}

/// Ticket #213: the Desktop's Bluetooth comes back on with the Phone away:
/// it is connected at once, and the waits start short again.
#[test]
fn bluetooth_back_on_connects_the_phone_at_once_with_short_waits() {
    let failed = |attempt| Input::ConnectPhoneFailed {
        attempt,
        failure: ConnectFailure::Unreachable,
    };
    // Away for two failed connects, so the next wait would be 2 s.
    let (state, _) = run(connected(), [hands_free_down(), absent()]);
    let (state, effects) = run(state, [failed(1)]);
    let [(timer, _)] = reconnect_waits(&effects)[..] else {
        panic!("one wait expected: {effects:?}");
    };
    let (state, _) = run(
        state,
        [
            Input::TimerFired(timer),
            failed(2),
            bluetooth(BluetoothPower::Off),
        ],
    );

    let (state, effects) = run(state, [bluetooth(BluetoothPower::On)]);
    assert_eq!(connects(&effects), 1, "{effects:?}");

    let (_, effects) = run(state, [failed(3)]);
    assert_eq!(
        reconnect_waits(&effects)
            .iter()
            .map(|(_, after_ms)| *after_ms)
            .collect::<Vec<_>>(),
        [1_000]
    );
}

#[test]
fn a_phone_that_forgot_the_pairing_is_a_problem_not_out_of_range() {
    let (state, _) = run(connected(), [hands_free_down(), absent()]);

    let (state, effects) = run(
        state,
        [Input::ConnectPhoneFailed {
            attempt: 1,
            failure: ConnectFailure::PairingLost,
        }],
    );

    assert_eq!(state.connection_state(), &ConnectionState::PairingLost);
    assert_eq!(
        state
            .problems()
            .iter()
            .map(|problem| problem.kind)
            .collect::<Vec<_>>(),
        [ProblemKind::PairingLost]
    );
    assert_eq!(tooltip(&state), "My Pixel not connected · Pairing lost");
    // Each connect would ask whoever holds the Phone to pair.
    assert!(reconnect_waits(&effects).is_empty(), "{effects:?}");
    let (state, _) = run(state, [Input::Dial("07700900123".to_owned())]);
    assert_eq!(
        state
            .surfaces()
            .call_window
            .and_then(|window| window.notice),
        Some(Failure::PhonePairingLost),
        "a dial says why"
    );
}

/// The real Pixel, having forgotten the Desktop, stayed connected without
/// hands-free; each hands-free connect asked it to pair (ticket #373).
#[test]
fn a_phone_still_connected_that_forgot_the_pairing_is_a_problem_and_not_asked_again() {
    let (state, effects) = run(
        connected(),
        [hands_free_down(), Input::HandsFreePairingLost],
    );
    assert_eq!(state.connection_state(), &ConnectionState::PairingLost);
    assert_eq!(
        state
            .problems()
            .iter()
            .map(|problem| problem.kind)
            .collect::<Vec<_>>(),
        [ProblemKind::PairingLost]
    );
    let waits = reconnect_waits(&effects);
    // A wait already under way changes nothing once it runs out.
    let (_, effects) = run(
        state,
        waits
            .iter()
            .map(|(timer, _)| Input::TimerFired(*timer))
            .collect::<Vec<_>>(),
    );
    assert_eq!(connects(&effects), 0, "{effects:?}");
}

/// A hands-free connect that spanned a suspend says nothing sure about the
/// pairing: the Phone is connected again after resume as usual.
#[test]
fn a_pairing_lost_answer_across_a_suspend_does_not_stop_connecting() {
    let (state, _) = run(
        connected(),
        [
            hands_free_down(),
            Input::Suspending,
            Input::HandsFreePairingLost,
        ],
    );
    assert_ne!(state.connection_state(), &ConnectionState::PairingLost);
    let (state, effects) = run(state, [Input::Resumed]);
    assert!(state.problems().is_empty(), "{:?}", state.problems());
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Phone(PhoneCommand::ConnectHandsFree))),
        "{effects:?}"
    );
}

/// Gone out of range while hands-free was being connected, the Phone still
/// answered without the pairing: not a silent stall.
#[test]
fn a_phone_gone_away_while_hands_free_found_the_pairing_lost_is_a_problem() {
    let (state, _) = run(
        connected(),
        [hands_free_down(), absent(), Input::HandsFreePairingLost],
    );
    assert_eq!(state.connection_state(), &ConnectionState::PairingLost);
}

#[test]
fn a_phone_that_connects_after_all_is_no_longer_a_pairing_problem() {
    let (state, _) = run(
        connected(),
        [
            hands_free_down(),
            absent(),
            Input::ConnectPhoneFailed {
                attempt: 1,
                failure: ConnectFailure::PairingLost,
            },
        ],
    );

    let (state, _) = run(state, [present()]);

    assert!(state.problems().is_empty());
    assert_eq!(state.connection_state(), &ConnectionState::Connecting);
}

fn caller() -> Caller {
    Caller::Number("07700900123".to_owned())
}

fn live_call() -> State {
    run(
        connected(),
        [
            Input::CallAdded {
                call: CALL,
                state: CallState::Ringing,
                caller: caller(),
                at: Timestamp(1_000),
            },
            Input::CallChanged {
                call: CALL,
                state: CallState::Active,
                at: Timestamp(2_000),
            },
        ],
    )
    .0
}

fn ringing_call() -> State {
    run(
        connected(),
        [Input::CallAdded {
            call: CALL,
            state: CallState::Ringing,
            caller: caller(),
            at: Timestamp(1_000),
        }],
    )
    .0
}

/// Ticket #216: hands-free drops with the Phone present and no Handoff
/// under way. The Desktop asks for hands-free again after the first wait.
#[test]
fn hands_free_dropped_with_the_phone_present_is_connected_again() {
    let (state, effects) = run(connected(), [hands_free_down()]);
    let [(timer, 1_000)] = reconnect_waits(&effects)[..] else {
        panic!("a 1 s wait expected: {effects:?}");
    };

    let (state, effects) = run(state, [Input::TimerFired(timer)]);

    assert!(
        effects.contains(&Effect::Phone(PhoneCommand::ConnectHandsFree)),
        "{effects:?}"
    );
    assert_eq!(tooltip(&state), "Connection to My Pixel lost");
}

/// Ticket #216: hands-free back by itself first, as after a `WirePlumber`
/// restart, makes the wait connect nothing.
#[test]
fn hands_free_back_by_itself_first_cancels_the_retry() {
    let (state, effects) = run(connected(), [hands_free_down()]);
    let (state, _) = run(state, hands_free_up());

    assert_eq!(connects_after_waits(&state, &effects), 0);
    let [(timer, _)] = reconnect_waits(&effects)[..] else {
        panic!("one wait expected: {effects:?}");
    };
    let (_, effects) = run(state, [Input::TimerFired(timer)]);
    assert!(
        !effects.contains(&Effect::Phone(PhoneCommand::ConnectHandsFree)),
        "{effects:?}"
    );
}

/// Ticket #216: a plain hands-free drop keeps the Calls within reach. A
/// ringing Call keeps ringing, and if it then ends it is a Missed Call.
#[test]
fn a_ringing_call_rings_on_through_a_plain_hands_free_drop() {
    let (state, _) = run(ringing_call(), [hands_free_down()]);
    assert!(state.ringing());
    assert!(state.surfaces().banner.is_some());

    let (_, effects) = run(
        state,
        [Input::CallEnded {
            call: CALL,
            at: Timestamp(90_000),
        }],
    );

    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::NotifyMissedCall(_))),
        "{effects:?}"
    );
}

/// Ticket #216: a live Call that ends during a plain hands-free drop shows
/// as ended, as before.
#[test]
fn a_live_call_ending_during_a_plain_hands_free_drop_shows_as_ended() {
    let (state, _) = run(
        live_call(),
        [
            hands_free_down(),
            Input::CallEnded {
                call: CALL,
                at: Timestamp(90_000),
            },
        ],
    );

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert_eq!(window.phase, CallWindowPhase::Ended);
}

/// The Bluetooth connection drops mid-Call: hands-free goes with it, and
/// the Phone link gives up waiting for the Call.
fn link_lost() -> [Input; 3] {
    [
        absent(),
        hands_free_down(),
        Input::CallEnded {
            call: CALL,
            at: Timestamp(90_000),
        },
    ]
}

#[test]
fn a_call_that_loses_the_connection_carries_on_on_the_phone_and_the_window_says_so() {
    let (state, effects) = run(live_call(), link_lost());

    let window = state.surfaces().call_window.expect("the Call Window stays");
    assert_eq!(window.call, Some(CALL));
    assert_eq!(window.notice, Some(Failure::ConnectionLost));
    assert!(
        matches!(
            window.phase,
            CallWindowPhase::Live {
                active_since: Timestamp(2_000),
                ..
            }
        ),
        "{:?}",
        window.phase
    );
    assert_eq!(window.audio, None);
    // Not "Call ended": nobody knows it did.
    assert!(
        !effects.contains(&Effect::RefreshCallHistory),
        "{effects:?}"
    );
    assert_eq!(
        state.refusal(&Input::SetMuted(true)),
        Some(Failure::ConnectionLost)
    );
}

#[test]
fn hanging_up_a_call_that_lost_the_connection_says_it_cant() {
    let (state, _) = run(live_call(), link_lost());

    let (_, effects) = run(state, [Input::HangUp(CALL)]);

    assert_eq!(effects, [Effect::ReportError(Failure::ConnectionLost)]);
}

#[test]
fn the_call_back_with_the_phone_keeps_its_timer_and_loses_the_notice() {
    let (state, _) = run(live_call(), link_lost());

    let (state, _) = run(state, [Input::ConnectPhoneDone { attempt: 1 }, present()]);
    let (state, _) = run(state, hands_free_up());
    let (state, _) = run(
        state,
        [Input::CallAdded {
            call: CallId(7),
            state: CallState::Active,
            caller: caller(),
            at: Timestamp(30_000),
        }],
    );

    let window = state.surfaces().call_window.expect("the Call Window stays");
    assert_eq!(window.call, Some(CallId(7)));
    assert_eq!(window.notice, None);
    assert!(
        matches!(
            window.phase,
            CallWindowPhase::Live {
                active_since: Timestamp(2_000),
                ..
            }
        ),
        "{:?}",
        window.phase
    );
}

fn connection_lost_timers(effects: &[Effect]) -> Vec<(Timer, u32)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StartTimer {
                timer: timer @ Timer::ConnectionLost(_),
                after_ms,
            } => Some((*timer, *after_ms)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_window_closes_if_the_call_doesnt_come_back_with_the_phone() {
    let (state, _) = run(live_call(), link_lost());
    let (state, _) = run(state, [Input::ConnectPhoneDone { attempt: 1 }, present()]);
    let (state, effects) = run(state, hands_free_up());
    let [(timer, 2_000)] = connection_lost_timers(&effects)[..] else {
        panic!("a 2 s timer expected: {effects:?}");
    };

    let (state, _) = run(state, [Input::TimerFired(timer)]);

    assert_eq!(state.surfaces().call_window, None);
}

#[test]
fn the_window_closes_after_a_while_if_the_phone_stays_away() {
    let (state, effects) = run(live_call(), link_lost());
    let [(timer, 10_000)] = connection_lost_timers(&effects)[..] else {
        panic!("a 10 s timer expected: {effects:?}");
    };

    let (state, _) = run(state, [Input::TimerFired(timer)]);

    assert_eq!(state.surfaces().call_window, None);
    assert_eq!(tooltip(&state), "My Pixel out of range");
}

#[test]
fn a_call_ringing_on_a_phone_out_of_reach_shows_no_banner() {
    let (state, _) = run(
        connected(),
        [
            Input::CallAdded {
                call: CALL,
                state: CallState::Ringing,
                caller: caller(),
                at: Timestamp(1_000),
            },
            absent(),
        ],
    );

    assert_eq!(state.surfaces().banner, None);
    assert!(!state.ringing());
}

fn forget_lost_calls_timers(effects: &[Effect]) -> Vec<Timer> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StartTimer {
                timer: timer @ Timer::ForgetLostCalls(_),
                ..
            } => Some(*timer),
            _ => None,
        })
        .collect()
}

/// A Call lost with the Phone that the Phone doesn't list again once back
/// had ended: a later Call from the same caller has its own timer.
#[test]
fn a_lost_call_that_doesnt_come_back_lends_no_timer_to_a_later_call() {
    let (state, _) = run(live_call(), link_lost());
    let (state, _) = run(state, [Input::ConnectPhoneDone { attempt: 1 }, present()]);
    let (state, effects) = run(state, hands_free_up());
    let [timer] = forget_lost_calls_timers(&effects)[..] else {
        panic!("one timer forgets the lost Call: {effects:?}");
    };
    let (state, _) = run(state, [Input::TimerFired(timer)]);

    let (state, _) = run(
        state,
        [Input::CallAdded {
            call: CallId(7),
            state: CallState::Active,
            caller: caller(),
            at: Timestamp(600_000),
        }],
    );

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(
        matches!(
            window.phase,
            CallWindowPhase::Live {
                active_since: Timestamp(600_000),
                ..
            }
        ),
        "{:?}",
        window.phase
    );
}

/// A timer from an earlier return of the Phone doesn't forget a Call lost
/// since.
#[test]
fn an_earlier_timer_doesnt_forget_a_call_lost_since() {
    let (state, _) = run(live_call(), link_lost());
    let (state, _) = run(state, [Input::ConnectPhoneDone { attempt: 1 }, present()]);
    let (state, effects) = run(state, hands_free_up());
    let [old] = forget_lost_calls_timers(&effects)[..] else {
        panic!("one timer forgets the lost Call: {effects:?}");
    };
    // The Call is back, then lost again.
    let (state, _) = run(
        state,
        [
            Input::CallAdded {
                call: CALL,
                state: CallState::Active,
                caller: caller(),
                at: Timestamp(95_000),
            },
            absent(),
            hands_free_down(),
            Input::CallEnded {
                call: CALL,
                at: Timestamp(99_000),
            },
            Input::TimerFired(old),
            Input::ConnectPhoneDone { attempt: 2 },
            present(),
        ],
    );
    let (state, _) = run(state, hands_free_up());

    let (state, _) = run(
        state,
        [Input::CallAdded {
            call: CallId(8),
            state: CallState::Active,
            caller: caller(),
            at: Timestamp(100_000),
        }],
    );

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(
        matches!(
            window.phase,
            CallWindowPhase::Live {
                active_since: Timestamp(2_000),
                ..
            }
        ),
        "{:?}",
        window.phase
    );
}

/// Two Calls from one caller lost together: the one that comes back takes
/// the latest timer.
#[test]
fn a_lost_call_back_takes_the_latest_of_its_callers_timers() {
    let (state, _) = run(
        live_call(),
        [
            Input::CallAdded {
                call: CallId(2),
                state: CallState::Active,
                caller: caller(),
                at: Timestamp(5_000),
            },
            absent(),
            hands_free_down(),
            Input::CallEnded {
                call: CALL,
                at: Timestamp(90_000),
            },
            Input::CallEnded {
                call: CallId(2),
                at: Timestamp(90_000),
            },
            Input::ConnectPhoneDone { attempt: 1 },
            present(),
        ],
    );
    let (state, _) = run(state, hands_free_up());

    let (state, _) = run(
        state,
        [Input::CallAdded {
            call: CallId(9),
            state: CallState::Active,
            caller: caller(),
            at: Timestamp(95_000),
        }],
    );

    let window = state.surfaces().call_window.expect("the Call Window shows");
    assert!(
        matches!(
            window.phase,
            CallWindowPhase::Live {
                active_since: Timestamp(5_000),
                ..
            }
        ),
        "{:?}",
        window.phase
    );
}
