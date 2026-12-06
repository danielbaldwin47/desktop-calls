//! Numbers as Contacts store them and as callers arrive, at matching's
//! public interface: a stored extension, pause or "(0)" (#444), and a
//! caller from another country never taking a Contact's name.

use desktop_calls_core::matching::{DialerRowKind, dialable, search};
use desktop_calls_core::{CallHistory, Contact, ContactNumber, Contacts, Directory, NumberLabel};

fn mobile(name: &str, number: &str) -> Contact {
    Contact {
        name: name.to_owned(),
        numbers: vec![ContactNumber {
            number: number.to_owned(),
            label: NumberLabel::Mobile,
        }],
    }
}

/// The Contacts as the Desktop holds them, in the UK.
fn directory(contacts: Vec<Contact>) -> Directory {
    Directory::new(contacts, Some("GB"))
}

fn held(contacts: Vec<Contact>) -> (Contacts, CallHistory) {
    let directory = directory(contacts);
    let call_history = CallHistory::new(Vec::new(), &directory);
    (Contacts::new(directory), call_history)
}

#[test]
fn an_extension_or_a_pause_is_left_off_and_the_main_number_dialled() {
    for (stored, dialled) in [
        ("+44 20 7946 0000 x4567", "+442079460000"),
        ("+44 20 7946 0000 X 4567", "+442079460000"),
        ("020 7946 0000 ext. 89", "02079460000"),
        ("020 7946 0000 ext 89", "02079460000"),
        ("020 7946 0000 extension 89", "02079460000"),
        ("+442079460000;4567", "+442079460000"),
        ("+442079460000,4567", "+442079460000"),
        ("+442079460000,,4567#", "+442079460000"),
    ] {
        assert_eq!(dialable(stored).as_deref(), Some(dialled), "{stored:?}");
    }
}

#[test]
fn after_a_country_code_a_bracketed_trunk_zero_is_dropped() {
    assert_eq!(
        dialable("+44 (0)20 7946 0000").as_deref(),
        Some("+442079460000")
    );
    assert_eq!(
        dialable("+44(0)2079460000").as_deref(),
        Some("+442079460000")
    );
    assert_eq!(
        dialable("0044 (0)20 7946 0000").as_deref(),
        Some("00442079460000")
    );
    // In Italy, and without a country code, the 0 is the number's own.
    assert_eq!(
        dialable("+39 (0)6 1234 5678").as_deref(),
        Some("+390612345678")
    );
    assert_eq!(
        dialable("+378 (0)549 123456").as_deref(),
        Some("+3780549123456")
    );
    assert_eq!(
        dialable("+379 (0)6 698 12345").as_deref(),
        Some("+3790669812345")
    );
    assert_eq!(dialable("(020) 7946 0000").as_deref(), Some("02079460000"));
}

#[test]
fn codes_and_letters_dial_as_they_did() {
    assert_eq!(dialable("*#06#").as_deref(), Some("*#06#"));
    assert_eq!(
        dialable("DAD x2"),
        None,
        "no digit before the x: not a number"
    );
    assert_eq!(dialable("Rex"), None);
}

#[test]
fn enter_on_a_contact_stored_with_an_extension_dials_the_main_number_and_shows_it_as_stored() {
    let held = held(vec![mobile("Alice Office", "+44 20 7946 0000 x4567")]);
    let rows = search("alice", &held.0, &held.1);
    let row = rows
        .iter()
        .find(|row| row.kind == DialerRowKind::Contact)
        .unwrap_or_else(|| panic!("Alice is listed: {rows:?}"));
    assert_eq!(row.dial().as_deref(), Some("+442079460000"));
    assert_eq!(row.shown_number, "+44 20 7946 0000 x4567");
}

#[test]
fn a_contact_stored_with_a_bracketed_trunk_zero_names_its_caller() {
    let directory = directory(vec![mobile("Alice Office", "+44 (0)20 7946 0000")]);
    assert_eq!(
        directory.lookup("+442079460000").map(|found| found.name),
        Some("Alice Office".to_owned())
    );
}

#[test]
fn a_caller_from_another_country_never_takes_a_contacts_name() {
    // The same national digits, under another country code.
    let directory = directory(vec![mobile("Uncle Bob", "+44 21 2555 1234")]);
    assert_eq!(directory.lookup("+1 212 555 1234"), None);

    let held = held(vec![mobile("Uncle Bob", "+44 21 2555 1234")]);
    let rows = search("+1 212 555 1234", &held.0, &held.1);
    assert!(
        rows.iter().all(|row| row.kind != DialerRowKind::Contact),
        "{rows:?}"
    );
}

#[test]
fn a_contact_with_one_number_written_both_ways_takes_its_country_from_the_country_code() {
    // "+44 …" says the country, which "021 …" alone doesn't: a caller with
    // the same national digits in another country isn't the Contact.
    let numbers = ["+44 21 2555 1234", "021 2555 1234"];
    for order in [numbers, [numbers[1], numbers[0]]] {
        let contact = Contact {
            name: "Uncle Bob".to_owned(),
            numbers: order
                .iter()
                .map(|number| ContactNumber {
                    number: (*number).to_owned(),
                    label: NumberLabel::Mobile,
                })
                .collect(),
        };
        // The Dialer agrees: typing the "+1" number calls it, not Bob.
        let (contacts, call_history) = held(vec![contact.clone()]);
        let rows = search("+1 212 555 1234", &contacts, &call_history);
        assert_eq!(
            rows.first().map(|row| row.kind),
            Some(DialerRowKind::CallNumber),
            "{order:?}: {rows:?}"
        );
        assert!(
            rows.iter().all(|row| row.kind != DialerRowKind::Contact),
            "{order:?}: {rows:?}"
        );
        let directory = directory(vec![contact]);
        assert_eq!(directory.lookup("+1 212 555 1234"), None, "{order:?}");
        assert_eq!(
            directory.lookup("+44 21 2555 1234").map(|found| found.name),
            Some("Uncle Bob".to_owned()),
            "{order:?}"
        );
    }
}

#[test]
fn a_number_written_without_a_country_code_still_matches_by_its_national_digits() {
    // Stored the national way, it can't say its country: the caller with
    // those national digits is taken to be the Contact.
    let directory = Directory::new(vec![mobile("Ana", "612 345 678")], Some("US"));
    assert_eq!(
        directory.lookup("+34 612 345 678").map(|found| found.name),
        Some("Ana".to_owned())
    );
}
