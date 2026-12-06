#!/usr/bin/env python3
"""The public installer produces files their real launchers can consume (#191).

Each test uses a temporary HOME and only its own private D-Bus daemon. No
systemd service is started. Missing optional launcher tools skip that check.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from xml.sax.saxutils import escape

REPOSITORY = Path(__file__).resolve().parent.parent
APP_ID = "io.github.danielbaldwin47.DesktopCalls"
HOMES = (
    "home", "home with spaces", "home%u", "home$HOME${HOME}",
    "home'quote\"\\backtick`", "home*?[glob]",
    "home %u $HOME ${HOME} 'quote\" \\backtick`",
    "home%u=1", "home'quote=1", "home é ü",
)


class Install(unittest.TestCase):
    def setUp(self):
        # Removal edits files under XDG_CONFIG_HOME: never the real one.
        for name in ("XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"):
            saved = os.environ.pop(name, None)
            if saved is not None:
                self.addCleanup(os.environ.__setitem__, name, saved)
        self.temporary = tempfile.TemporaryDirectory(prefix="desktop-calls-install-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.marker = self.root / "executed.json"
        self.binary = self.root / "fixture"
        self.binary.write_text(
            f"#!{sys.executable}\nimport json, sys\nfrom pathlib import Path\n"
            f"Path({str(self.marker)!r}).write_text(json.dumps(sys.argv))\n"
        )

    def install(self, name):
        home = self.root / name
        data = home / ".local/share"
        environment = os.environ | {
            "HOME": str(home), "XDG_DATA_HOME": str(data), "DESTDIR": "",
            "DBUS_SESSION_BUS_ADDRESS": "unix:path=/nonexistent",
        }
        subprocess.run(
            [sys.executable, str(REPOSITORY / "tools/install.py"), str(self.binary)],
            env=environment, check=True, capture_output=True,
        )
        self.marker.unlink(missing_ok=True)
        return home, data, environment

    def ran(self, binary, arguments):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            try:
                actual = json.loads(self.marker.read_text())
            except (FileNotFoundError, json.JSONDecodeError):
                time.sleep(0.01)
                continue
            self.assertEqual(actual, [str(binary), *arguments])
            return
        self.fail("the launcher did not invoke the installed executable")

    @unittest.skipUnless(shutil.which("systemd-analyze"), "systemd-analyze is not installed")
    def test_systemd_resolves_the_installed_executable(self):
        for name in HOMES:
            with self.subTest(home=name):
                _, data, environment = self.install(name)
                result = subprocess.run(
                    ["systemd-analyze", "verify", "--man=no", "--generators=no",
                     str(data / "systemd/user/desktop-calls.service")],
                    env=environment, capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertNotIn("desktop-calls.service:", result.stderr)

    @unittest.skipUnless(shutil.which("gio"), "gio is not installed")
    def test_desktop_launcher_runs_the_binary_and_passes_a_tel_link(self):
        for name in HOMES:
            with self.subTest(home=name):
                home, data, environment = self.install(name)
                result = subprocess.run(
                    ["gio", "launch", str(data / "applications" / f"{APP_ID}.desktop"),
                     "tel:+15555550100"],
                    env=environment, capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.ran(home / ".local/bin/desktop-calls", ["tel:+15555550100"])

    @unittest.skipUnless(shutil.which("dbus-daemon") and shutil.which("busctl"),
                         "dbus-daemon and busctl are not installed")
    def test_dbus_activation_runs_the_binary_with_the_service_argument(self):
        for name in HOMES:
            with self.subTest(home=name):
                home, data, environment = self.install(name)
                configuration = self.root / "bus.conf"
                configuration.write_text(
                    '<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen>'
                    '<auth>EXTERNAL</auth><servicedir>'
                    + escape(str(data / "dbus-1/services"))
                    + '</servicedir><policy context="default">'
                    '<allow send_destination="*"/><allow receive_sender="*"/>'
                    '<allow own="*"/></policy></busconfig>'
                )
                daemon = subprocess.Popen(
                    ["dbus-daemon", "--nofork", "--print-address=1",
                     f"--config-file={configuration}"],
                    env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                )
                try:
                    address = daemon.stdout.readline().strip()
                    self.assertTrue(address, "private D-Bus daemon did not start")
                    # The fixture records invocation and exits without claiming a bus
                    # name. Activation's reply therefore is not the pass/fail signal.
                    request = subprocess.Popen(
                        ["busctl", f"--address={address}", "--timeout=5s", "call",
                         APP_ID, "/", "org.freedesktop.DBus.Peer", "Ping"],
                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                    )
                    try:
                        self.ran(home / ".local/bin/desktop-calls", ["service"])
                    finally:
                        request.terminate()
                        request.wait(timeout=5)
                finally:
                    daemon.terminate()
                    daemon.communicate(timeout=5)

    def test_staged_install_and_uninstall_keep_paths_outside_the_staging_directory(self):
        home = self.root / "home"
        stage = self.root / "stage"
        environment = os.environ | {
            "HOME": str(home), "XDG_DATA_HOME": "relative-ignored", "DESTDIR": str(stage),
        }
        command = [sys.executable, str(REPOSITORY / "tools/install.py")]
        subprocess.run(command + [str(self.binary)], env=environment, check=True, capture_output=True)
        installed = stage / home.relative_to("/")
        binary = installed / ".local/bin/desktop-calls"
        self.assertEqual(binary.read_bytes(), self.binary.read_bytes())
        self.assertEqual(binary.stat().st_mode & 0o777, 0o755)
        files = list(installed.rglob("*"))
        notices = installed / ".local/share/doc/desktop-calls/android-ringtones"
        for name in ("NOTICE", "LICENSE"):
            self.assertEqual(
                (notices / name).read_bytes(),
                (REPOSITORY / "data/ringtones/android" / name).read_bytes(),
            )
        for path in files:
            if path.is_file() and path != binary and path.parent != notices:
                self.assertIn(str(home / ".local/bin/desktop-calls"), path.read_text())
                self.assertNotIn(str(stage), path.read_text())
        self.assertEqual(sum(path.is_file() for path in files), 6)
        self.assertFalse(home.exists())
        subprocess.run(command + ["--uninstall"], env=environment, check=True, capture_output=True)
        self.assertFalse(any(path.is_file() for path in installed.rglob("*")))

    def installed_with_recorder(self):
        """A temporary home with the fixture installed, whose runs of the
        installed binary go to `calls.log`, one JSON line each, and whose
        exit status is `exit_status.txt`'s number."""
        home = self.root / "home-for-removal"
        log = self.root / "calls.log"
        status = self.root / "exit_status.txt"
        status.write_text("0")
        self.binary.write_text(
            f"#!{sys.executable}\nimport json, os, sys\nfrom pathlib import Path\n"
            f"with open({str(log)!r}, 'a') as file:\n"
            "    file.write(json.dumps([sys.argv[1:], os.path.exists(os.path.expanduser("
            "'~/.local/share/applications'))]) + '\\n')\n"
            f"sys.exit(int(Path({str(status)!r}).read_text()))\n"
        )
        environment = os.environ | {
            "HOME": str(home), "XDG_DATA_HOME": str(home / ".local/share"), "DESTDIR": "",
        }
        subprocess.run(
            [sys.executable, str(REPOSITORY / "tools/install.py"), str(self.binary)],
            env=environment, check=True, capture_output=True,
        )
        return home, environment, log, status

    def uninstall(self, environment, *arguments):
        return subprocess.run(
            [sys.executable, str(REPOSITORY / "tools/install.py"), *(arguments or ("--uninstall",))],
            env=environment, capture_output=True, text=True,
        )

    def test_uninstall_turns_calls_on_while_the_binary_is_still_installed(self):
        home, environment, log, _ = self.installed_with_recorder()
        result = self.uninstall(environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        # One run, with the files still installed when it ran: the second
        # item says the launcher entry existed.
        self.assertEqual(
            [json.loads(line) for line in log.read_text().splitlines()],
            [[["calls", "on", "--uninstalling"], True]],
        )
        self.assertFalse((home / ".local/bin/desktop-calls").exists())

    def test_uninstall_carries_on_when_turning_calls_on_fails(self):
        home, environment, log, status = self.installed_with_recorder()
        status.write_text("1")
        result = self.uninstall(environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(log.read_text().splitlines()), 1)
        self.assertFalse(any(path.is_file() for path in home.rglob("*")))

    def test_uninstall_carries_on_when_the_binary_cannot_run(self):
        home, environment, log, _ = self.installed_with_recorder()
        (home / ".local/bin/desktop-calls").write_text("not a program")
        (home / ".local/bin/desktop-calls").chmod(0o755)
        result = self.uninstall(environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("bluetoothctl unblock", result.stderr)
        self.assertFalse((home / ".local/bin/desktop-calls").exists())

    def test_uninstall_without_the_binary_removes_what_is_left(self):
        home, environment, log, _ = self.installed_with_recorder()
        (home / ".local/bin/desktop-calls").unlink()
        result = self.uninstall(environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(log.exists())
        self.assertFalse(any(path.is_file() for path in home.rglob("*")))

    def test_staged_uninstall_never_runs_the_binary(self):
        home, environment, log, _ = self.installed_with_recorder()
        result = self.uninstall(environment | {"DESTDIR": str(self.root / "stage")})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(log.exists())
        self.assertTrue((home / ".local/bin/desktop-calls").exists())

    def test_the_two_halves_of_removal_run_alone(self):
        home, environment, log, _ = self.installed_with_recorder()
        self.uninstall(environment, "--turn-calls-on")
        self.assertEqual(len(log.read_text().splitlines()), 1)
        self.assertTrue((home / ".local/bin/desktop-calls").exists())
        self.uninstall(environment, "--remove")
        self.assertEqual(len(log.read_text().splitlines()), 1)
        self.assertFalse((home / ".local/bin/desktop-calls").exists())


class RemoveWhatTheAppWrote(unittest.TestCase):
    """`--remove` takes out the keybinding and audio drop-in the app wrote
    into the user's config, and nothing else (#445). Each test has its own
    temporary home; XDG_CONFIG_HOME, XDG_STATE_HOME and XDG_CACHE_HOME are
    taken out of the environment, so nothing can reach the real config."""

    ORIGINAL = (
        "monitor.bluez.properties = {\n"
        "  bluez5.roles = [ a2dp_sink a2dp_source ]\n"
        "  bluez5.codecs = [ sbc aac ]\n"
        "}\n"
        "monitor.bluez.rules = [\n"
        "  { matches = [ { device.name = \"~bluez_card.*\" } ]\n"
        "    actions = { update-props = {\n"
        "      bluez5.auto-connect = [\n"
        "        a2dp_sink\n"
        "      ]\n"
        "    } } }\n"
        "]\n"
    )

    def setUp(self):
        for name in ("XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"):
            saved = os.environ.pop(name, None)
            if saved is not None:
                self.addCleanup(os.environ.__setitem__, name, saved)
        self.temporary = tempfile.TemporaryDirectory(prefix="desktop-calls-remove-")
        self.addCleanup(self.temporary.cleanup)
        self.home = Path(self.temporary.name) / "home"
        self.config = self.home / ".config"
        self.environment = os.environ | {"HOME": str(self.home), "DESTDIR": ""}
        self.bindings = self.config / "hypr/bindings.lua"
        self.drop_ins = self.config / "wireplumber/wireplumber.conf.d"

    def remove(self, environment=None):
        result = subprocess.run(
            [sys.executable, str(REPOSITORY / "tools/install.py"), "--remove"],
            env=environment or self.environment, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        return result

    @staticmethod
    def moved(text, setting, to="60-desktop-calls.conf"):
        """`text` with `setting` commented out as the app moves it
        (crates/desktop-calls/src/wireplumber.rs, `commented_out`)."""
        return text.replace(
            setting, f"# Moved to {to} by Desktop Calls: " + setting.replace("\n", "\n# "), 1
        )

    def test_the_keybinding_line_goes_and_every_other_line_stays(self):
        binary = self.home / ".local/bin/desktop-calls"
        ours = f'o.bind("SUPER + ALT + C", "Desktop Calls", "{binary}")\n'
        theirs = (
            "-- My bindings\n"
            'o.bind("SUPER + SHIFT + R", "SSH", "alacritty -e ssh host")\n'
            'o.bind("SUPER + ALT + D", "Desktop Calls", "desktop-calls dialer")\n'
        )
        self.bindings.parent.mkdir(parents=True)
        self.bindings.write_text(theirs + ours + "return o\n")
        self.bindings.chmod(0o600)

        result = self.remove()

        self.assertEqual(self.bindings.read_text(), theirs + "return o\n")
        self.assertEqual(self.bindings.stat().st_mode & 0o777, 0o600)
        self.assertIn("Removed the Desktop Calls keybinding", result.stdout)

    def test_a_quoted_path_in_the_keybinding_is_still_ours(self):
        self.bindings.parent.mkdir(parents=True)
        self.bindings.write_text(
            'o.bind("SUPER + ALT + C", "Desktop Calls", "\'/opt/a b/bin/desktop-calls\'")\n'
        )
        self.remove()
        self.assertEqual(self.bindings.read_text(), "")

    def test_the_audio_drop_in_goes_and_what_it_moved_comes_back(self):
        self.drop_ins.mkdir(parents=True)
        users = self.drop_ins / "50-bluetooth.conf"
        moved = self.moved(self.ORIGINAL, "bluez5.roles = [ a2dp_sink a2dp_source ]")
        moved = self.moved(moved, "bluez5.auto-connect = [\n        a2dp_sink\n      ]")
        users.write_text(moved)
        (self.drop_ins / "60-desktop-calls.conf").write_text(
            "# Written by Desktop Calls when you chose Set up audio: hands-free with\n"
            "monitor.bluez.properties = {\n}\n"
        )

        result = self.remove()

        self.assertFalse((self.drop_ins / "60-desktop-calls.conf").exists())
        self.assertEqual(users.read_text(), self.ORIGINAL)
        self.assertIn("Put back 2 settings", result.stdout)

    def test_a_bracket_in_a_comment_inside_a_moved_setting_doesnt_end_it_early(self):
        self.drop_ins.mkdir(parents=True)
        users = self.drop_ins / "50-bluetooth.conf"
        original = "bluez5.roles = [\n  a2dp_sink # not hfp_hf ]\n  a2dp_source\n]\n"
        users.write_text(self.moved(original, original.removesuffix("\n")))
        (self.drop_ins / "60-desktop-calls.conf").write_text(
            "# Written by Desktop Calls when you chose Set up audio: hands-free with\n"
        )

        self.remove()

        self.assertEqual(users.read_text(), original)

    def test_a_drop_in_of_the_users_own_by_that_name_stays_and_so_do_their_lines(self):
        self.drop_ins.mkdir(parents=True)
        own = self.drop_ins / "60-desktop-calls.conf"
        own.write_text("# Mine\nmonitor.bluez.properties = {}\n")
        users = self.drop_ins / "50-bluetooth.conf"
        moved = self.moved(
            self.ORIGINAL, "bluez5.roles = [ a2dp_sink a2dp_source ]", "60-desktop-calls-audio.conf"
        )
        users.write_text(moved)
        audio = self.drop_ins / "60-desktop-calls-audio.conf"
        audio.write_text("# Written by Desktop Calls when you chose Set up audio: hands-free with\n")

        self.remove()

        self.assertEqual(own.read_text(), "# Mine\nmonitor.bluez.properties = {}\n")
        self.assertFalse(audio.exists())
        self.assertEqual(users.read_text(), self.ORIGINAL)

    def test_a_moved_setting_whose_end_cant_be_found_stays_and_is_named(self):
        self.drop_ins.mkdir(parents=True)
        users = self.drop_ins / "50-bluetooth.conf"
        broken = "# Moved to 60-desktop-calls.conf by Desktop Calls: bluez5.roles = [ a2dp_sink\n"
        users.write_text(broken)
        (self.drop_ins / "60-desktop-calls.conf").write_text(
            "# Written by Desktop Calls when you chose Set up audio: hands-free with\n"
        )

        result = self.remove()

        self.assertEqual(users.read_text(), broken)
        self.assertIn("still has 1 setting Desktop Calls commented out", result.stderr)

    def test_what_stays_is_said_with_how_to_remove_it(self):
        (self.config / "desktop-calls").mkdir(parents=True)
        (self.home / ".cache/desktop-calls").mkdir(parents=True)

        result = self.remove()

        self.assertIn(f"rm -r {self.config / 'desktop-calls'}", result.stdout)
        self.assertIn(f"rm -r {self.home / '.cache/desktop-calls'}", result.stdout)

    def test_a_staged_removal_leaves_the_users_config_alone(self):
        self.bindings.parent.mkdir(parents=True)
        line = 'o.bind("SUPER + ALT + C", "Desktop Calls", "/usr/bin/desktop-calls")\n'
        self.bindings.write_text(line)

        self.remove(self.environment | {"DESTDIR": str(Path(self.temporary.name) / "stage")})

        self.assertEqual(self.bindings.read_text(), line)


if __name__ == "__main__":
    unittest.main()
