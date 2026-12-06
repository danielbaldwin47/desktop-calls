//! The CLI: a thin client of the control interface.

use std::collections::HashMap;
use std::process::ExitCode;

use desktop_calls_core::clock::MORNING;
use desktop_calls_core::messages::{self, Failure, NextAction, ProblemKind};
use desktop_calls_core::{AudioLocation, ConnectionState, Phone, QuietHours, TimeOfDay, Timestamp};
use glib::MainContext;
use zbus::fdo::PropertiesProxy;
use zbus::names::InterfaceName;
use zbus::{Connection, OwnedVariant};

use crate::glib_runtime::GlibRuntime;
use crate::{clock, control};

pub(crate) const INTERFACE: &str = "io.github.danielbaldwin47.DesktopCalls1";

/// The state `status` reports, read from the control interface.
struct Status {
    connection_state: ConnectionState,
    phone: Option<Phone>,
    /// The Phone is in range, without hands-free.
    hands_free_lost: bool,
    /// The Desktop has lost contact with the live Call.
    contact_lost: bool,
    /// Calls Off, as the control interface's `CallsOff` has it.
    calls_off: (String, u64, bool),
    /// The Quiet Hours set, if any.
    quiet_hours: Option<QuietHours>,
    /// What is wrong that the user can put right.
    problems: Vec<ProblemKind>,
}

/// `desktop-calls status [--json]`: prints whether the Phone is connected.
pub fn status(json: bool) -> ExitCode {
    let context = MainContext::default();
    let status = context.block_on(read_status(GlibRuntime::new(context.clone())));
    match status {
        Ok(status) if json => {
            let phone = status.phone.map_or(
                serde_json::Value::Null,
                |phone| serde_json::json!({ "name": phone.name, "address": phone.address }),
            );
            let (state, until, pending) = &status.calls_off;
            let printed = serde_json::json!({
                "connection_state": status.connection_state.as_str(),
                "phone": phone,
                "calls_off": { "state": state, "until": until, "pending": pending },
                "quiet_hours": status.quiet_hours.map(|hours| hours.to_string()),
            });
            println!("{printed}");
            ExitCode::SUCCESS
        }
        Ok(status) => {
            // While calls are off the Phone is disconnected by the user's
            // choice, not out of range: that is all the status says.
            let (state, until, pending) = &status.calls_off;
            let until = (*until != 0).then(|| clock::local_time(Timestamp(until * 1_000)));
            match messages::calls_off_status(state == "off", until) {
                Some(line) => {
                    println!("{line}");
                    for line in messages::problem_lines(&status.problems) {
                        println!("{line}");
                    }
                }
                None => println!(
                    "{}",
                    messages::status(
                        &status.connection_state,
                        status.phone.as_ref(),
                        status.hands_free_lost,
                        status.contact_lost,
                        &status.problems,
                    )
                ),
            }
            if *pending {
                println!("{}", messages::calls_off_pending_status(until));
            }
            if let Some(hours) = status.quiet_hours {
                println!("{}", messages::quiet_hours_status(hours));
            }
            ExitCode::SUCCESS
        }
        Err(failure) => report(failure),
    }
}

/// `desktop-calls` with no subcommand, which the keybinding runs: focuses
/// the Incoming Call Banner while a Call rings, or the Call Window while one
/// is live, and otherwise opens the Dialer.
pub fn activate() -> ExitCode {
    call_app("Activate", &())
}

/// `desktop-calls dialer [QUERY]`: opens the Dialer with `query` typed.
pub fn dialer(query: &str) -> ExitCode {
    // No Call to select.
    call_app("OpenDialer", &(query, 0_u32))
}

/// `desktop-calls connect`: opens the Setup Window, to pair a Phone, pair
/// it again, or switch to another.
pub fn connect_phone() -> ExitCode {
    call_app("OpenConnectWindow", &())
}

/// `desktop-calls calls off [--for LENGTH | --until HH:MM |
/// --until-morning]`: turns calls off until the user turns them on, or
/// until the deadline asked for. The local times become an instant here,
/// by the Desktop's clock; the app decides the rest. The morning is when
/// Quiet Hours end, when they are set (spec #198).
pub fn calls_off(length: Option<&str>, until: Option<&str>, until_morning: bool) -> ExitCode {
    let morning = if until_morning {
        let context = MainContext::default();
        context
            .block_on(read_status(GlibRuntime::new(context.clone())))
            .ok()
            .and_then(|status| status.quiet_hours)
            .map_or(MORNING, |hours| hours.end())
    } else {
        MORNING
    };
    let now = clock::now();
    let deadline = if let Some(length) = length {
        let Some(length) = length_ms(length) else {
            eprintln!("{}", messages::calls_off_for_too_long());
            return ExitCode::FAILURE;
        };
        Some(Timestamp(now.0.saturating_add(length)))
    } else if let Some(until) = until {
        let Some(until) = TimeOfDay::parse(until) else {
            eprintln!("{}", messages::calls_off_until_unreadable());
            return ExitCode::FAILURE;
        };
        Some(clock::next(until, now))
    } else {
        until_morning.then(|| clock::next(morning, now))
    };
    let seconds = deadline.map_or(0, |deadline| deadline.0 / 1_000);
    let shown = deadline.map(|_| clock::local_time(Timestamp(seconds * 1_000)));
    turn_calls("TurnCallsOff", &(seconds,), |reply| {
        // An app from before ticket #204 answers nothing.
        if reply.body().deserialize::<bool>().unwrap_or(false) {
            messages::calls_off_waits(shown)
        } else {
            messages::calls_turned(true, shown)
        }
    })
}

/// `desktop-calls calls on`: turns calls on, or keeps them on while a
/// turn-off waits for the last Call to end. It always sends `TurnCallsOn`,
/// which does both, so a Call ending between the status read and the
/// request still leaves calls on; the status only picks what is said:
/// with calls on already, that they are, or that no Phone is set up (#445).
pub fn calls_on() -> ExitCode {
    let context = MainContext::default();
    let status = context
        .block_on(read_status(GlibRuntime::new(context.clone())))
        .ok();
    turn_calls("TurnCallsOn", &(), move |_| match status {
        Some(status) if status.calls_off.2 => messages::calls_kept_on().to_owned(),
        Some(status) if status.calls_off.0 == "on" => {
            if status.connection_state == ConnectionState::NotSetUp {
                messages::status(&ConnectionState::NotSetUp, None, false, false, &[])
            } else {
                messages::calls_already_on().to_owned()
            }
        }
        _ => messages::calls_turned(false, None),
    })
}

/// `desktop-calls quiet-hours`: opens the Quiet Hours Window.
pub fn quiet_hours_window() -> ExitCode {
    call_app("OpenQuietHoursWindow", &())
}

/// `desktop-calls ringer`: opens the Ringer Window.
pub fn ringer_window() -> ExitCode {
    call_app("OpenRingerWindow", &())
}

/// `desktop-calls ringer FILE`: calls ring with the user's own file, by
/// its absolute path, so it plays wherever the app runs from.
pub fn ringer_file(file: &str) -> ExitCode {
    let Ok(path) = std::path::absolute(file) else {
        eprintln!("{}", messages::ringer_file_missing());
        return ExitCode::FAILURE;
    };
    let Some(path) = path.to_str().filter(|_| path.is_file()) else {
        eprintln!("{}", messages::ringer_file_missing());
        return ExitCode::FAILURE;
    };
    turn_calls("ChooseRingerFile", &(path,), |_| {
        messages::ringer_file_set(path)
    })
}

/// `desktop-calls quiet-hours HH:MM-HH:MM | off`: sets Quiet Hours, or
/// turns them off.
pub fn quiet_hours(hours: &str) -> ExitCode {
    if hours == "off" {
        return turn_calls("ClearQuietHours", &(), |_| {
            messages::quiet_hours_cleared().to_owned()
        });
    }
    let Some(hours) = QuietHours::parse(hours) else {
        eprintln!("{}", messages::quiet_hours_unreadable());
        return ExitCode::FAILURE;
    };
    turn_calls(
        "SetQuietHours",
        &(hours.start().minutes(), hours.end().minutes()),
        |_| messages::quiet_hours_set(hours),
    )
}

/// The milliseconds `length` names, such as `90m` or `2h`: a whole number
/// of minutes or hours, from 1 minute to 24 hours.
fn length_ms(length: &str) -> Option<u64> {
    let unit = match length.chars().last()? {
        'm' => 60_000,
        'h' => 3_600_000,
        _ => return None,
    };
    let count = &length[..length.len() - 1];
    if count.is_empty() || !count.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let length = count.parse::<u64>().ok()?.checked_mul(unit)?;
    (1..=24 * 3_600_000).contains(&length).then_some(length)
}

/// Calls `method` with `body` to turn calls off or on, or set Quiet
/// Hours, and prints what `said` makes of the reply once the app took it,
/// or why it didn't.
fn turn_calls<B>(method: &str, body: &B, said: impl FnOnce(&zbus::Message) -> String) -> ExitCode
where
    B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
{
    let context = MainContext::default();
    let turned = context.block_on(async {
        let session = connect(GlibRuntime::new(context.clone()))
            .await
            .map_err(Refusal::Failure)?;
        let reply = session
            .call_method(
                Some(control::BUS_NAME),
                control::PATH,
                Some(INTERFACE),
                method,
                body,
            )
            .await;
        match reply {
            Ok(reply) => Ok(reply),
            Err(zbus::Error::MethodError(name, Some(text), _))
                if name.starts_with(control::ERROR_PREFIX) =>
            {
                Err(Refusal::Refused(text))
            }
            Err(error) => Err(Refusal::Failure(failure_of(&error))),
        }
    });
    match turned {
        Ok(reply) => {
            println!("{}", said(&reply));
            ExitCode::SUCCESS
        }
        Err(Refusal::Failure(failure)) => report(failure),
        Err(Refusal::Refused(text)) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}

/// Calls `method` on the control interface, for a command with nothing to
/// print.
fn call_app<B>(method: &str, body: &B) -> ExitCode
where
    B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
{
    let context = MainContext::default();
    let called = context.block_on(async {
        let session = connect(GlibRuntime::new(context.clone())).await?;
        session
            .call_method(
                Some(control::BUS_NAME),
                control::PATH,
                Some(INTERFACE),
                method,
                body,
            )
            .await
            .map(drop)
            .map_err(|error| failure_of(&error))
    });
    match called {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => report(failure),
    }
}

/// Why a command the CLI sent didn't happen.
enum Refusal {
    /// The CLI couldn't talk to the long-running process.
    Failure(Failure),
    /// The long-running process refused, with this sentence for the user.
    Refused(String),
}

/// `desktop-calls mute`: mutes the Desktop's microphone, or unmutes it if
/// it is muted.
pub fn mute() -> ExitCode {
    let context = MainContext::default();
    match context.block_on(toggle_mute(GlibRuntime::new(context.clone()))) {
        Ok(muted) => {
            println!("{}", messages::mute_toggled(muted));
            ExitCode::SUCCESS
        }
        Err(Refusal::Failure(failure)) => report(failure),
        Err(Refusal::Refused(text)) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}

/// Flips `Muted`, and returns what it is now.
async fn toggle_mute(runtime: GlibRuntime) -> Result<bool, Refusal> {
    let session = connect(runtime).await.map_err(Refusal::Failure)?;
    let properties = get_all(&session)
        .await
        .map_err(|error| Refusal::Failure(failure_of(&error)))?;
    let muted = properties
        .get("Muted")
        .cloned()
        .and_then(|value| bool::try_from(value).ok())
        .ok_or(Refusal::Failure(Failure::UnexpectedReply))?;
    let reply = session
        .call_method(
            Some(control::BUS_NAME),
            control::PATH,
            Some(INTERFACE),
            "SetMuted",
            &(!muted,),
        )
        .await;
    match reply {
        Ok(_) => Ok(!muted),
        Err(zbus::Error::MethodError(name, Some(text), _))
            if name.starts_with(control::ERROR_PREFIX) =>
        {
            Err(Refusal::Refused(text))
        }
        Err(error) => Err(Refusal::Failure(failure_of(&error))),
    }
}

/// `desktop-calls audio here` or `audio phone`: a Handoff of the Call's
/// audio to `location`.
pub fn audio(location: AudioLocation) -> ExitCode {
    let context = MainContext::default();
    match context.block_on(move_audio(GlibRuntime::new(context.clone()), location)) {
        Ok(already_there) => {
            println!("{}", messages::audio_requested(location, already_there));
            ExitCode::SUCCESS
        }
        Err(Refusal::Failure(failure)) => report(failure),
        Err(Refusal::Refused(text)) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}

/// Asks for the audio at `location`, and returns whether it was there
/// already.
async fn move_audio(runtime: GlibRuntime, location: AudioLocation) -> Result<bool, Refusal> {
    let session = connect(runtime).await.map_err(Refusal::Failure)?;
    let properties = get_all(&session)
        .await
        .map_err(|error| Refusal::Failure(failure_of(&error)))?;
    let already_there = properties
        .get("AudioLocation")
        .cloned()
        .and_then(|value| String::try_from(value).ok())
        .ok_or(Refusal::Failure(Failure::UnexpectedReply))?
        == location.as_str();
    let reply = session
        .call_method(
            Some(control::BUS_NAME),
            control::PATH,
            Some(INTERFACE),
            "MoveAudio",
            &(location.as_str(),),
        )
        .await;
    match reply {
        Ok(_) => Ok(already_there),
        Err(zbus::Error::MethodError(name, Some(text), _))
            if name.starts_with(control::ERROR_PREFIX) =>
        {
            Err(Refusal::Refused(text))
        }
        Err(error) => Err(Refusal::Failure(failure_of(&error))),
    }
}

async fn connect(runtime: GlibRuntime) -> Result<Connection, Failure> {
    zbus::connection::Builder::session()
        .runtime(runtime)
        .build()
        .await
        .map_err(|_| Failure::ServiceNotRunning)
}

/// What a failed call to the long-running process means for the user.
fn failure_of(error: &zbus::Error) -> Failure {
    let name = match error {
        zbus::Error::FDO(fdo) => zbus::DBusError::name(&**fdo).to_string(),
        zbus::Error::MethodError(name, _, _) => name.to_string(),
        _ => return Failure::UnexpectedReply,
    };
    failure_named(&name)
}

/// What the D-Bus error `name` means for the user. The names are the
/// D-Bus reference implementation's (`dbus-protocol.h`), as zbus's
/// `fdo::Error` has them: the bus couldn't start the service it was asked
/// for (`Spawn.*`), or the service never answered (`NoReply`, `Timeout`,
/// `TimedOut`).
fn failure_named(name: &str) -> Failure {
    let Some(name) = name.strip_prefix("org.freedesktop.DBus.Error.") else {
        return Failure::UnexpectedReply;
    };
    match name {
        "ServiceUnknown" | "NameHasNoOwner" => Failure::ServiceNotRunning,
        "NoReply" | "Timeout" | "TimedOut" => Failure::ServiceFailedToStart,
        spawn if spawn.starts_with("Spawn.") => Failure::ServiceFailedToStart,
        _ => Failure::UnexpectedReply,
    }
}

async fn read_status(runtime: GlibRuntime) -> Result<Status, Failure> {
    let session = connect(runtime).await?;
    let properties = get_all(&session)
        .await
        .map_err(|error| failure_of(&error))?;
    let text = |name: &str| -> Result<String, Failure> {
        properties
            .get(name)
            .cloned()
            .and_then(|value| String::try_from(value).ok())
            .ok_or(Failure::UnexpectedReply)
    };
    let connection_state = text("ConnectionState")?
        .parse()
        .map_err(|_| Failure::UnexpectedReply)?;
    let (name, address) = properties
        .get("Phone")
        .cloned()
        .and_then(|value| <(String, String)>::try_from(value).ok())
        .ok_or(Failure::UnexpectedReply)?;
    // An app from before ticket #216 doesn't publish it.
    let hands_free_lost = properties
        .get("HandsFreeLost")
        .and_then(|value| bool::try_from(value).ok())
        .unwrap_or(false);
    // Nor this, from before ticket #152.
    let contact_lost = properties
        .get("ContactLost")
        .and_then(|value| bool::try_from(value).ok())
        .unwrap_or(false);
    // Nor does one from before ticket #202.
    let calls_off = properties
        .get("CallsOff")
        .cloned()
        .and_then(|value| <(String, u64, bool)>::try_from(value).ok())
        .unwrap_or_else(|| ("on".to_owned(), 0, false));
    // Nor does one from before ticket #205.
    let quiet_hours = properties
        .get("QuietHours")
        .cloned()
        .and_then(|value| <(bool, u16, u16)>::try_from(value).ok())
        .and_then(|(set, start, end)| {
            set.then(|| {
                QuietHours::new(
                    TimeOfDay::from_minutes(start)?,
                    TimeOfDay::from_minutes(end)?,
                )
            })
            .flatten()
        });
    // Nor does an older one; a kind this version doesn't know is left out.
    let problems = properties
        .get("Problems")
        .cloned()
        .and_then(|value| <Vec<(String, String, String)>>::try_from(value).ok())
        .unwrap_or_default()
        .iter()
        .filter_map(|(kind, _, _)| ProblemKind::parse(kind))
        .collect();
    Ok(Status {
        connection_state,
        phone: (!address.is_empty()).then_some(Phone { name, address }),
        hands_free_lost,
        contact_lost,
        calls_off,
        quiet_hours,
        problems,
    })
}

async fn get_all(session: &Connection) -> zbus::Result<HashMap<String, OwnedVariant>> {
    let properties = PropertiesProxy::builder(session)
        .destination(control::BUS_NAME)
        .path(control::PATH)
        .build()
        .await?;
    properties
        .get_all(InterfaceName::try_from(INTERFACE)?)
        .await
        .map_err(Into::into)
}

/// `desktop-calls dial <number|tel: link>`, and a `tel:` link opened: asks
/// the service to Call it. Silent, and successful, once the Phone reports the
/// Call; otherwise fails with the sentence the Call Window shows, once the
/// Phone refuses or the service gives up waiting for it.
pub fn dial(number: &str) -> ExitCode {
    let context = MainContext::default();
    let outcome = context.block_on(request_dial(GlibRuntime::new(context.clone()), number));
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(Refusal::Refused(sentence)) => {
            eprintln!("{sentence}");
            ExitCode::FAILURE
        }
        Err(Refusal::Failure(failure)) => report(failure),
    }
}

async fn request_dial(runtime: GlibRuntime, number: &str) -> Result<(), Refusal> {
    let session = connect(runtime).await.map_err(Refusal::Failure)?;
    let reply = session
        .call_method(
            Some(control::BUS_NAME),
            control::PATH,
            Some(INTERFACE),
            "Dial",
            &(number,),
        )
        .await;
    match reply {
        Ok(_) => Ok(()),
        Err(zbus::Error::MethodError(name, Some(sentence), _))
            if name.starts_with(control::ERROR_PREFIX) =>
        {
            Err(Refusal::Refused(sentence))
        }
        Err(error) => Err(Refusal::Failure(failure_of(&error))),
    }
}

/// Tells the user about `failure` on standard error.
fn report(failure: Failure) -> ExitCode {
    let message = messages::failure(failure);
    eprintln!("{}", message.text);
    if let Some(NextAction::Command(command)) = message.next_action {
        eprintln!("  {command}");
    }
    ExitCode::FAILURE
}
