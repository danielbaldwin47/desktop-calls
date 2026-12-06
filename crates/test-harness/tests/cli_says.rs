//! Scenarios: what the CLI says, read from the app through the control
//! interface: a Problem of the Desktop's own, calls already on, and a
//! service that couldn't start (#445).
//!
//! The installed scenario installs into its own temporary home, with the
//! scenario's own session bus: it can't reach the user's real systemd.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use test_harness::Harness;

/// How long the app may take to start and read the Desktop.
const STARTUP: Duration = Duration::from_secs(10);
/// How long the app may take to notice a change on the Phone.
const DEADLINE: Duration = Duration::from_secs(5);
const PHONE_NAME: &str = "My Pixel";
const BINARY: &str = "home/.local/bin/desktop-calls";

/// What `desktop-calls` with `arguments` printed on standard output, once
/// it succeeded.
fn printed(harness: &Harness, arguments: &[&str]) -> String {
    let output = harness.cli(arguments);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn status_with_bluetooth_off_says_so_first_and_doesnt_blame_the_phone() {
    let harness = Harness::builder()
        .phone_name(PHONE_NAME)
        .bluetooth_off()
        .start();
    harness.wait_for_app("Bluetooth off is a Problem", STARTUP, |state| {
        state.phone.is_some()
            && state
                .problems
                .iter()
                .any(|problem| problem.kind == "bluetooth-off")
    });

    let status = printed(&harness, &["status"]);

    assert!(
        status.starts_with("Bluetooth is off. Your phone can't connect."),
        "{status}"
    );
    assert!(!status.contains("out of range"), "{status}");
}

#[test]
fn calls_on_when_calls_are_on_says_they_already_are() {
    let harness = Harness::builder().phone_name(PHONE_NAME).start();
    harness.simulated_phone().connect();
    harness.wait_for_app("the Phone is connected", DEADLINE, |state| {
        state.connection_state == "connected"
    });

    assert_eq!(printed(&harness, &["calls", "on"]), "Calls are already on.");
}

#[test]
fn calls_on_with_no_phone_set_up_says_how_to_set_one_up() {
    let harness = Harness::builder()
        .phone_name(PHONE_NAME)
        .phone_unpaired()
        .start();
    harness.wait_for_app("no Phone is set up", STARTUP, |state| {
        state.connection_state == "not-set-up"
    });

    assert_eq!(
        printed(&harness, &["calls", "on"]),
        "No phone is set up yet.\n  desktop-calls connect"
    );
}

#[test]
fn a_service_that_fails_to_start_says_so_and_where_the_details_are() {
    let harness = Harness::builder().installed().start();
    // The session bus starts the installed binary, which now fails at once.
    let binary = harness.directory().join(BINARY);
    fs::write(&binary, "#!/bin/sh\nexit 1\n").expect("replace the installed binary");
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).expect("make it runnable");

    let output = harness.cli(&["status"]);

    assert!(!output.status.success(), "{output:?}");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.starts_with("Desktop Calls couldn't start; the journal has the details."),
        "{said}"
    );
}
