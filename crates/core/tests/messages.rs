//! The Messages module: every sentence the user reads.

use desktop_calls_core::messages::{self, Failure, Label, ProblemKind};
use desktop_calls_core::{
    CallId, CallPillTag, Caller, ConnectionState, ContactMatch, MissedCallNotice, NumberLabel,
    Phone, StateLine, Timestamp,
};

fn pixel() -> Phone {
    Phone {
        name: "My Pixel".to_owned(),
        address: "AA:BB:CC:DD:EE:FF".to_owned(),
    }
}

#[test]
fn status_says_the_connection_state_and_names_the_phone() {
    assert_eq!(
        messages::status(
            &ConnectionState::Connected,
            Some(&pixel()),
            false,
            false,
            &[]
        ),
        "Connected to My Pixel (AA:BB:CC:DD:EE:FF)."
    );
    assert_eq!(
        messages::status(
            &ConnectionState::Connecting,
            Some(&pixel()),
            false,
            false,
            &[]
        ),
        "Connecting to My Pixel (AA:BB:CC:DD:EE:FF)."
    );
    assert_eq!(
        messages::status(
            &ConnectionState::Disconnected,
            Some(&pixel()),
            false,
            false,
            &[]
        ),
        "My Pixel (AA:BB:CC:DD:EE:FF) is out of range or has Bluetooth off."
    );
    assert_eq!(
        messages::status(&ConnectionState::NotSetUp, None, false, false, &[]),
        "No phone is set up yet.\n  desktop-calls connect"
    );
}

/// While contact with the live Call is lost, out of range or with only
/// hands-free gone, the status says so as the Call Window does (#152).
#[test]
fn status_with_contact_lost_says_so_in_the_call_windows_words() {
    for hands_free_lost in [false, true] {
        assert_eq!(
            messages::status(
                &ConnectionState::Disconnected,
                Some(&pixel()),
                hands_free_lost,
                true,
                &[]
            ),
            "Connection to My Pixel (AA:BB:CC:DD:EE:FF) lost: the call is on your phone."
        );
    }
    // Hands-free back while the lost Call is awaited, or the pairing gone:
    // the connection state says more.
    assert_eq!(
        messages::status(
            &ConnectionState::Connected,
            Some(&pixel()),
            false,
            true,
            &[]
        ),
        "Connected to My Pixel (AA:BB:CC:DD:EE:FF)."
    );
    assert_eq!(
        messages::status(
            &ConnectionState::PairingLost,
            Some(&pixel()),
            false,
            true,
            &[]
        ),
        "My Pixel (AA:BB:CC:DD:EE:FF) forgot this computer. Pair it again.\n  desktop-calls connect"
    );
}

#[test]
fn a_failure_is_one_sentence() {
    let message = messages::failure(Failure::ServiceNotRunning);

    assert_eq!(message.text, "Desktop Calls isn't running.");
    assert!(message.next_action.is_some());
}

#[test]
fn a_caller_is_their_formatted_number_or_withheld() {
    use desktop_calls_core::Caller;

    assert_eq!(
        messages::caller(&Caller::Number("+447700900123".to_owned())),
        "+44 7700 900123"
    );
    // A number the Phone sent without a country code is shown as it came.
    assert_eq!(
        messages::caller(&Caller::Number("07700900123".to_owned())),
        "07700900123"
    );
    assert_eq!(messages::caller(&Caller::Withheld), "Withheld number");
}

#[test]
fn the_call_timer_reads_minutes_and_seconds() {
    assert_eq!(messages::elapsed(0), "0:00");
    assert_eq!(messages::elapsed(65), "1:05");
    assert_eq!(messages::elapsed(3_725), "1:02:05");
}

#[test]
fn the_call_windows_state_line_names_a_contact_by_first_name_and_an_ended_calls_duration() {
    let alice_smith = ContactMatch {
        name: "Alice Smith".to_owned(),
        label: NumberLabel::Mobile,
    };
    let line = |line| messages::state_line(line, &alices_number(), Some(&alice_smith));
    assert_eq!(
        line(StateLine::OnThisComputer { wideband: true }),
        "On this computer"
    );
    assert_eq!(line(StateLine::Muted), "Muted. Alice can't hear you");
    assert_eq!(
        messages::state_line(StateLine::Muted, &alices_number(), None),
        "Muted. They can't hear you"
    );
    assert_eq!(line(StateLine::OnYourPhone), "On your phone");
    assert_eq!(line(StateLine::Calling), "Calling…");
    assert_eq!(
        line(StateLine::Ended { lasted: Some(971) }),
        "Call ended · 16:11"
    );
    assert_eq!(line(StateLine::Ended { lasted: None }), "Call ended");
}

#[test]
fn losing_contact_with_a_call_says_where_to_hang_up() {
    assert_eq!(
        messages::contact_lost(Failure::ConnectionLost),
        ("Connection to phone lost", "To hang up, use your phone.")
    );
}

#[test]
fn call_failures_have_a_kind_and_never_raw_dbus_text() {
    for failure in [
        Failure::AnswerFailed,
        Failure::HangUpFailed,
        Failure::DeclineFailed,
        Failure::CallMayStillBeLive,
        Failure::AudioNotMoved,
        Failure::AudioNotMovedToPhone,
        Failure::NoSuchCall,
        Failure::CallNotRinging,
    ] {
        let message = messages::failure(failure);
        assert!(message.text.ends_with('.'), "{failure:?}: {}", message.text);
        assert!(
            !message.text.contains("org."),
            "{failure:?}: {}",
            message.text
        );
        assert!(!failure.as_str().is_empty());
    }
    assert_eq!(Failure::AnswerFailed.as_str(), "answer-failed");
}

/// 2026-11-05 09:30 UTC, in milliseconds since the Unix epoch.
const NOW: Timestamp = Timestamp(1_793_871_000_000);

#[test]
fn when_a_call_was_is_the_time_today_yesterday_then_the_date() {
    let at = |ms| messages::when(Timestamp(ms), NOW, 0);
    assert_eq!(at(1_793_871_000_000 - 3_600_000), "08:30");
    assert_eq!(at(1_793_790_000_000), "Yesterday 11:00");
    assert_eq!(at(1_793_747_700_000), "3 Nov");
    assert_eq!(at(1_767_168_000_000), "31 Dec 2025");
}

#[test]
fn when_a_call_was_is_in_local_time() {
    // 23:15 UTC on 3 November is 00:15 on the 4th an hour east.
    assert_eq!(
        messages::when(Timestamp(1_793_747_700_000), NOW, 3_600),
        "Yesterday 00:15"
    );
}

fn missed_call(caller: Caller, contact: Option<ContactMatch>, count: u32) -> MissedCallNotice {
    MissedCallNotice {
        notification: CallId(1),
        call: CallId(count),
        caller,
        contact,
        count,
        // 08:30 UTC today.
        at: Timestamp(1_793_867_400_000),
    }
}

fn alice() -> ContactMatch {
    ContactMatch {
        name: "Alice".to_owned(),
        label: NumberLabel::Mobile,
    }
}

fn alices_number() -> Caller {
    Caller::Number("+447700900123".to_owned())
}

#[test]
fn a_missed_call_notification_says_who_in_the_summary_and_the_label_and_when_in_the_body() {
    let text = messages::missed_call(&missed_call(alices_number(), Some(alice()), 1), NOW, 0);

    assert_eq!(text.summary, "Missed call from Alice");
    assert_eq!(text.body, "mobile · 08:30");
}

#[test]
fn a_missed_call_from_someone_not_in_contacts_shows_the_number() {
    let text = messages::missed_call(&missed_call(alices_number(), None, 1), NOW, 0);

    assert_eq!(text.summary, "Missed call from +44 7700 900123");
    assert_eq!(text.body, "08:30");
}

#[test]
fn a_withheld_missed_call_says_it_cant_be_called_back() {
    let text = messages::missed_call(&missed_call(Caller::Withheld, None, 1), NOW, 0);

    assert_eq!(text.summary, "Missed call from a withheld number");
    assert_eq!(text.body, "08:30 · can't be called back");
}

#[test]
fn repeat_missed_calls_are_counted_with_the_latest_time() {
    let text = messages::missed_call(&missed_call(alices_number(), Some(alice()), 3), NOW, 0);
    assert_eq!(text.summary, "3 missed calls from Alice");
    assert_eq!(text.body, "Latest 08:30");

    let text = messages::missed_call(&missed_call(Caller::Withheld, None, 2), NOW, 0);
    assert_eq!(text.summary, "2 missed calls from withheld numbers");
    assert_eq!(text.body, "Latest 08:30 · can't be called back");
}

#[test]
fn a_contacts_name_and_label_cant_make_a_missed_call_look_like_a_verification_code() {
    // Omarchy 4.5 lets a notification through Do Not Disturb if it finds 4
    // to 8 digits near a whole word such as code, pin or verify. A
    // zero-width non-joiner (U+200C), which no one sees, after the keyword's
    // first letter keeps it from being that word.
    let custom = |label: &str| NumberLabel::Custom(label.to_owned());
    for (name, label, count, summary, body) in [
        (
            "Gate code 4821",
            NumberLabel::Mobile,
            1,
            "Missed call from Gate c\u{200c}ode 4821",
            "mobile · 08:30",
        ),
        (
            "PIN A9F3K",
            NumberLabel::Work,
            1,
            "Missed call from P\u{200c}IN A9F3K",
            "work · 08:30",
        ),
        (
            "Pin 4821",
            NumberLabel::Mobile,
            2,
            "2 missed calls from P\u{200c}in 4821",
            "Latest 08:30",
        ),
        (
            "Bank",
            custom("verify 4821"),
            1,
            "Missed call from Bank",
            "v\u{200c}erify 4821 · 08:30",
        ),
        (
            "one-time 482913",
            NumberLabel::Home,
            1,
            "Missed call from o\u{200c}ne-time 482913",
            "home · 08:30",
        ),
        (
            "Two factor, security key, confirmation 2FA",
            NumberLabel::Home,
            1,
            "Missed call from T\u{200c}wo factor, s\u{200c}ecurity key, c\u{200c}onfirmation 2\u{200c}FA",
            "home · 08:30",
        ),
        // Not whole keywords, so left as they are.
        (
            "Pinkerton Codey 4821",
            NumberLabel::Mobile,
            1,
            "Missed call from Pinkerton Codey 4821",
            "mobile · 08:30",
        ),
    ] {
        let contact = ContactMatch {
            name: name.to_owned(),
            label,
        };
        let notice = missed_call(alices_number(), Some(contact), count);
        let text = messages::missed_call(&notice, NOW, 0);
        assert_eq!((text.summary.as_str(), text.body.as_str()), (summary, body));
    }
}

#[test]
fn missed_call_notifications_never_look_like_a_verification_code() {
    // Omarchy 4.5 lets a notification through Do Not Disturb if it finds 4
    // to 8 digits near a word such as code, pin, verify or confirm.
    const CODE_WORDS: [&str; 12] = [
        "code",
        "otp",
        "one-time",
        "verification",
        "verify",
        "passcode",
        "pin",
        "2fa",
        "two-factor",
        "security key",
        "confirm",
        "confirmation",
    ];
    for notice in [
        missed_call(alices_number(), Some(alice()), 1),
        missed_call(alices_number(), None, 1),
        missed_call(alices_number(), None, 3),
        missed_call(Caller::Withheld, None, 1),
        missed_call(Caller::Withheld, None, 2),
    ] {
        let text = messages::missed_call(&notice, NOW, 0);
        let all = format!("{} {}", text.summary, text.body).to_lowercase();
        for word in CODE_WORDS {
            assert!(!all.contains(word), "{all:?} contains {word:?}");
        }
    }
    for label in [Label::CallBack, Label::Dismiss, Label::ShowInDialer] {
        let label = messages::label(label).to_lowercase();
        assert!(
            !CODE_WORDS.iter().any(|word| label.contains(word)),
            "{label}"
        );
    }
}

/// Ticket #225: the Call Pill's tags read alike, and its tooltips name each
/// control and how to reach it from the keyboard.
#[test]
fn the_call_pill_says_its_tags_and_tooltips_in_sentence_case() {
    assert_eq!(messages::call_pill_tag(CallPillTag::Muted), "Muted");
    assert_eq!(messages::call_pill_tag(CallPillTag::OnPhone), "On phone");
    assert_eq!(messages::call_pill_tag(CallPillTag::OneOnHold), "1 on hold");
    assert_eq!(messages::calls_off_after_tag(), "Off after call");
    assert_eq!(
        messages::call_pill_tooltip(Label::HangUp, "Ctrl+H"),
        "Hang up · Ctrl+H"
    );
    assert_eq!(messages::call_pill_tooltip(Label::Mute, "M"), "Mute · M");
    let keys = ["SUPER", "ALT", "C"].map(str::to_owned);
    assert_eq!(
        messages::show_call_tooltip(Some(&keys)),
        "Show call · Super+Alt+C"
    );
    assert_eq!(messages::show_call_tooltip(None), "Show call");
}

/// Ticket #301: the tone entry's placeholder doesn't mention paste; the
/// user knows a text field takes one.
#[test]
fn the_tone_entry_asks_for_digits_without_mentioning_paste() {
    assert_eq!(
        messages::label(Label::KeypadPlaceholder),
        "Type digits to send tones"
    );
}

/// `desktop-calls status` with Problems: each one's heading, sentence and
/// command; ahead of the connection line when one keeps the Phone away,
/// which then isn't blamed on the Phone (#445).
#[test]
fn status_puts_a_problem_that_keeps_the_phone_away_first_and_doesnt_blame_the_phone() {
    assert_eq!(
        messages::status(
            &ConnectionState::Disconnected,
            Some(&pixel()),
            false,
            false,
            &[ProblemKind::BluetoothBlocked]
        ),
        "Bluetooth is blocked. Turn airplane mode off, or run this command in a terminal.\n  rfkill unblock bluetooth\nMy Pixel (AA:BB:CC:DD:EE:FF) can't connect until that's put right."
    );
    // Still trying, as the app does while Bluetooth is off: not "Connecting".
    assert_eq!(
        messages::status(
            &ConnectionState::Connecting,
            Some(&pixel()),
            false,
            false,
            &[ProblemKind::BluetoothOff]
        ),
        "Bluetooth is off. Your phone can't connect.\nMy Pixel (AA:BB:CC:DD:EE:FF) can't connect until that's put right."
    );
}

#[test]
fn status_puts_a_problem_that_doesnt_keep_the_phone_away_after_the_connection_line() {
    assert_eq!(
        messages::status(
            &ConnectionState::Connected,
            Some(&pixel()),
            false,
            false,
            &[ProblemKind::ContactsSupportMissing]
        ),
        "Connected to My Pixel (AA:BB:CC:DD:EE:FF).\nContacts support not installed. Needed for names and call history. To install it, run this command in a terminal.\n  sudo pacman -S --needed bluez-obex"
    );
}

#[test]
fn status_names_desktop_calls_connect_when_no_phone_is_set_up_or_the_pairing_is_lost() {
    assert_eq!(
        messages::status(&ConnectionState::NotSetUp, None, false, false, &[]),
        "No phone is set up yet.\n  desktop-calls connect"
    );
    // The connection line says what the Problem would: once.
    assert_eq!(
        messages::status(
            &ConnectionState::PairingLost,
            Some(&pixel()),
            false,
            false,
            &[ProblemKind::PairingLost]
        ),
        "My Pixel (AA:BB:CC:DD:EE:FF) forgot this computer. Pair it again.\n  desktop-calls connect"
    );
}

#[test]
fn problems_come_back_from_the_kinds_the_control_interface_carries() {
    for kind in ProblemKind::ALL {
        assert_eq!(ProblemKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(ProblemKind::parse("no-such-problem"), None);
}

#[test]
fn calls_on_when_already_on_says_so() {
    assert_eq!(messages::calls_already_on(), "Calls are already on.");
}

/// What a D-Bus error from calling the service means: the names are
/// `dbus-protocol.h`'s, and a failed start on dbus-broker, the user's
/// session bus, is `ServiceUnknown` or `NameHasNoOwner` with "Could not
/// activate remote peer" (its `src/bus/driver.c`) (#445).
#[test]
fn a_bus_error_says_whether_the_service_isnt_running_or_couldnt_start() {
    let of = |name: &str, message: &str| {
        Failure::of_bus_error(&format!("org.freedesktop.DBus.Error.{name}"), message)
    };
    for name in ["ServiceUnknown", "NameHasNoOwner"] {
        assert_eq!(
            of(name, "The name is not activatable"),
            Failure::ServiceNotRunning
        );
        assert_eq!(
            of(
                name,
                "Could not activate remote peer 'io.github.danielbaldwin47.DesktopCalls': unit failed"
            ),
            Failure::ServiceFailedToStart
        );
    }
    for name in [
        "Spawn.ChildExited",
        "Spawn.ExecFailed",
        "NoReply",
        "Timeout",
        "TimedOut",
    ] {
        assert_eq!(of(name, ""), Failure::ServiceFailedToStart, "{name}");
    }
    assert_eq!(of("AccessDenied", ""), Failure::UnexpectedReply);
    assert_eq!(
        Failure::of_bus_error("com.example.Error.Other", ""),
        Failure::UnexpectedReply
    );
}

#[test]
fn a_service_that_isnt_running_is_started_by_systemd() {
    assert_eq!(
        messages::failure(Failure::ServiceNotRunning).next_action,
        Some(messages::NextAction::Command(
            "systemctl --user start desktop-calls"
        ))
    );
}
