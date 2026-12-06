//! Asking for Contacts again from the finish page and from the Problem,
//! and the finish page saying why Contacts aren't shared, at the Call
//! state machine's public interface (#443).

use desktop_calls_core::{
    ContactsOutcome, Effect, IndicatorEntry, Input, KeybindingStage, Phone, PhoneCommand,
    SetupStep, State, SyncFailure, Timer, Timestamp, Unavailable,
    messages::{self, ProblemKind},
    step,
};

const PHONE: &str = "AA:BB:CC:DD:EE:FF";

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

fn pixel() -> Phone {
    Phone {
        name: "My Pixel".to_owned(),
        address: PHONE.to_owned(),
    }
}

fn setup_step(state: &State) -> Option<SetupStep> {
    state.surfaces().setup_window.map(|window| window.step)
}

fn syncs(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| **effect == Effect::SyncContacts)
        .count()
}

/// Paired through the window, connected for Calls, and warned long
/// enough: the sync starts and the Phone asks.
fn syncing() -> State {
    let (state, effects) = run(
        State::default(),
        [
            Input::PairedPhonesListed,
            Input::PhoneNearby(pixel()),
            Input::ChoosePhone {
                address: PHONE.to_owned(),
            },
            Input::PairingCode {
                phone: pixel(),
                code: 48_213,
            },
            Input::ConfirmPairing,
            Input::PhonePaired(pixel()),
            Input::ConnectPhoneDone { attempt: 1 },
            Input::PhonePresent {
                address: PHONE.to_owned(),
            },
            Input::PhoneConnected {
                address: PHONE.to_owned(),
            },
            Input::PhoneCommandDone(PhoneCommand::KeepAudioOnPhone),
        ],
    );
    let Some(timer) = effects.iter().rev().find_map(|effect| match effect {
        Effect::StartTimer {
            timer: timer @ Timer::SetupStep(_),
            ..
        } => Some(*timer),
        _ => None,
    }) else {
        panic!("the warning has a timer");
    };
    run(state, [Input::TimerFired(timer)]).0
}

fn done(contacts: ContactsOutcome, keybinding: KeybindingStage) -> SetupStep {
    SetupStep::Done {
        phone: pixel(),
        connected: true,
        contacts,
        keybinding,
        pair_another: false,
    }
}

fn text(state: &State) -> messages::SetupWindowText {
    let Some(view) = state.surfaces().setup_window else {
        panic!("the window is open");
    };
    messages::setup_window(&view, Timestamp(0), None)
}

#[test]
fn the_finish_page_after_an_unanswered_prompt_offers_ask_again() {
    let (state, _) = run(
        syncing(),
        [
            Input::ContactsSyncFailed(SyncFailure::Unavailable(Unavailable::PromptTimedOut)),
            Input::SkipContacts,
        ],
    );
    let text = text(&state);
    assert_eq!(
        text.summary.as_deref(),
        Some(
            "The contacts request went unanswered, so calls show numbers. Choose Ask again, then tap Allow on your phone."
        )
    );
    assert_eq!(text.buttons, ["Done", "Ask again"], "Done stays Enter's");

    let (state, effects) = run(state, [Input::RetryContacts]);
    assert_eq!(syncs(&effects), 1);
    assert!(matches!(
        setup_step(&state),
        Some(SetupStep::Done {
            contacts: ContactsOutcome::Syncing,
            ..
        })
    ));
}

#[test]
fn the_finish_page_after_a_failed_sync_says_so_and_offers_try_again() {
    let (state, _) = run(
        syncing(),
        [Input::ContactsSyncFailed(SyncFailure::Unavailable(
            Unavailable::Failed,
        ))],
    );
    assert_eq!(
        setup_step(&state),
        Some(done(ContactsOutcome::SyncFailed, KeybindingStage::Checking))
    );
    let text = text(&state);
    assert_eq!(
        text.summary.as_deref(),
        Some("Contacts and recent calls didn't sync, so calls show numbers. Choose Try again.")
    );
    assert_eq!(text.buttons, ["Done", "Try again"]);

    let (_, effects) = run(state, [Input::RetryContacts]);
    assert_eq!(syncs(&effects), 1);
}

#[test]
fn the_finish_page_says_contacts_support_is_missing_on_this_computer_not_the_phone() {
    let (state, _) = run(
        syncing(),
        [Input::ContactsSyncFailed(SyncFailure::Unavailable(
            Unavailable::NoContactsService,
        ))],
    );
    assert_eq!(
        setup_step(&state),
        Some(done(
            ContactsOutcome::SupportMissing,
            KeybindingStage::Checking
        ))
    );
    let text = text(&state);
    assert_eq!(
        text.summary.as_deref(),
        Some("Contacts support isn't installed on this computer, so calls show numbers.")
    );
    assert_eq!(text.buttons, ["Done"], "nothing to try again until it is");
}

#[test]
fn the_unanswered_contacts_problem_asks_again_from_the_menu() {
    let (state, _) = run(
        syncing(),
        [
            Input::ContactsSyncFailed(SyncFailure::Unavailable(Unavailable::PromptTimedOut)),
            Input::CloseSetupWindow,
        ],
    );
    let entry = IndicatorEntry::Problem(ProblemKind::ContactsPromptUnanswered);
    assert!(state.indicator(&state.surfaces()).menu.contains(&entry));
    let ask_again = entry.intent().expect("the Problem offers Ask again");
    assert_eq!(ask_again, Input::Fix(ProblemKind::ContactsPromptUnanswered));
    assert_eq!(
        messages::problem(ProblemKind::ContactsPromptUnanswered).text,
        "Calls show numbers, not names. Choose Ask again, then tap Allow on your phone."
    );

    let (state, effects) = run(state, [ask_again]);
    assert_eq!(syncs(&effects), 1);
    assert_eq!(state.contacts_state().as_str(), "syncing");
}

#[test]
fn away_the_unanswered_contacts_problem_waits_for_the_phone_which_is_asked_as_it_connects() {
    let (state, _) = run(
        syncing(),
        [
            Input::ContactsSyncFailed(SyncFailure::Unavailable(Unavailable::PromptTimedOut)),
            Input::CloseSetupWindow,
            Input::PhoneDisconnected {
                address: PHONE.to_owned(),
            },
        ],
    );
    assert!(
        state.problems().is_empty(),
        "nothing to put right while away: {:?}",
        state.problems()
    );

    let (state, effects) = run(
        state,
        [
            Input::PhoneConnected {
                address: PHONE.to_owned(),
            },
            Input::PhoneCommandDone(PhoneCommand::KeepAudioOnPhone),
        ],
    );
    assert_eq!(syncs(&effects), 1, "asked again as it connects");
    assert_eq!(state.contacts_state().as_str(), "syncing");
}
