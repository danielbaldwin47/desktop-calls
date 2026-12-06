#!/usr/bin/python3
"""Install Desktop Calls for this user, or remove it. `just install` and
`just uninstall` run this; it only places files, and they then tell systemd.

Usage:
  /usr/bin/python3 tools/install.py BINARY            install BINARY and its files
  /usr/bin/python3 tools/install.py --uninstall       turn calls back on, then remove them
  /usr/bin/python3 tools/install.py --turn-calls-on   only the first of those
  /usr/bin/python3 tools/install.py --remove          only the second

Removal first runs the installed `desktop-calls calls on --uninstalling`,
because BlueZ keeps `Device1.Blocked` after the app is gone: a Phone the app
blocked for Calls Off is unblocked, and nothing else is (ticket #215). It
asks the running service, if there is one, so `just uninstall` runs
`--turn-calls-on` before it stops the service, then `--remove`. A package's
removal hook must run the same for each user, with `--uninstall`. The step is
skipped when DESTDIR is set, as a package build stages its files, and a
failure of it never stops the removal.

It installs, in the user's own directories:
  ~/.local/bin/desktop-calls                                  the binary
  $XDG_DATA_HOME/systemd/user/desktop-calls.service           the systemd user unit
  $XDG_DATA_HOME/dbus-1/services/<bus name>.service           D-Bus activation
  $XDG_DATA_HOME/applications/<app id>.desktop                launcher entry, tel: links
  $XDG_DATA_HOME/doc/desktop-calls/android-ringtones/         the Android ringtones' NOTICE and LICENSE

Removal also takes out what the app itself wrote into the user's config,
only where it can tell the text is its own (#445): its keybinding line in
$XDG_CONFIG_HOME/hypr/bindings.lua, and the WirePlumber drop-in it wrote,
known by its first line, with each setting it commented out in the user's
other drop-ins put back. It prints the settings, state and cache it leaves,
with the command that removes each. None of this runs with DESTDIR set.

XDG_DATA_HOME defaults to ~/.local/share. Each file that names the binary
names it by its installed path. With DESTDIR set, the files go under DESTDIR
instead, still naming the installed path, as a package build stages them.

Run it with the system Python: a version manager's `python3` shim (mise's)
can fail when HOME isn't the user's usual one.
"""

from __future__ import annotations

import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPOSITORY = Path(__file__).resolve().parent.parent
APP_ID = "io.github.danielbaldwin47.DesktopCalls"
UNIT = "desktop-calls.service"
# The keybinding the app adds to Omarchy's bindings.lua: its keys and its
# description (crates/core/src/keybinding.rs), and its command, a Lua string.
KEYBINDING = re.compile(r'o\.bind\("SUPER \+ ALT \+ C", "Desktop Calls", "((?:[^"\\]|\\.)*)"\)')
# The first line of the WirePlumber drop-in the app writes, and its names
# (crates/desktop-calls/src/wireplumber.rs).
DROP_IN_HEADER = "# Written by Desktop Calls when you chose Set up audio: hands-free with"
DROP_INS = ("60-desktop-calls.conf", "60-desktop-calls-audio.conf")
# A setting the app commented out when it moved it to one of DROP_INS: what
# was before it on its line, the drop-in, and the setting's first line.
MOVED = re.compile(r"^(.*?)# Moved to (\S+) by Desktop Calls: (.*)$")
# Runs the path given as its first argument with the rest. env would not do:
# it reads any word containing "=" as an assignment, even after "--".
RUN_ARGUMENT = """/bin/sh -c 'exec "$0" "$@"'"""


def systemd_command(path: Path) -> str:
    """Encode the executable for ExecStart, including percent specifiers.

    Environment expansion applies to arguments, not the executable path.
    See systemd.service(5), Command lines, and systemd.syntax(7), Quoting.
    """
    text = str(path)
    # systemd's executable validation rejects quotes, backslashes, globs and
    # controls even when quoted. RUN_ARGUMENT accepts them as an argument.
    indirect = any(
        character in "'\"\\*?[" or ord(character) < 32 or ord(character) == 127
        for character in text
    )
    text = text.replace("%", "%%")
    if indirect:
        text = text.replace("$", "$$")
    if re.fullmatch(r"[\w/%.\-]+", text):
        return text
    text = "".join(
        f"\\x{ord(character):02x}" if ord(character) < 32 or ord(character) == 127
        else "\\" + character if character in '\\"' else character
        for character in text
    )
    prefix = RUN_ARGUMENT.replace("$", "$$") + " " if indirect else ""
    return prefix + '"' + text + '"'


def entry_value(text: str) -> str:
    """Escape the string-value layer shared by desktop and D-Bus files."""
    return text.replace("\\", "\\\\").replace("\n", "\\n").replace("\r", "\\r").replace("\t", "\\t")


def desktop_command(path: Path) -> str:
    """Desktop Entry Exec quoting, then string-value escaping (two layers)."""
    text = str(path).replace("%", "%%")
    if not re.fullmatch(r"[\w/%.\-]+", text):
        text = '"' + quote_exec(text) + '"'
    # Gio checks argv[0] for existence before expanding %% into %.
    if "%" in str(path):
        text = '/bin/sh -c "' + quote_exec("exec \"$0\" \"$@\"") + '" ' + text
    return entry_value(text)


def quote_exec(text: str) -> str:
    """Escape the characters Desktop Entry Exec reserves inside double quotes."""
    for character in ('\\', '"', '`', '$'):
        text = text.replace(character, "\\" + character)
    return text


def directories() -> tuple[Path, Path]:
    """The binary's directory and the data directory, as installed."""
    home = Path(os.environ["HOME"])
    data = os.environ.get("XDG_DATA_HOME") or ""
    # The XDG spec ignores a relative XDG_DATA_HOME.
    data_home = Path(data) if os.path.isabs(data) else home / ".local/share"
    return home / ".local/bin", data_home


def staged(path: Path) -> Path:
    """Where `path` is written: under DESTDIR, if set."""
    destination = os.environ.get("DESTDIR")
    return Path(destination) / path.relative_to("/") if destination else path


def write_atomically(path: Path, write) -> None:
    """Writes `path` through a temporary file beside it, so a reader, or the
    running binary being replaced, never sees a half-written file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    handle, temporary = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.")
    try:
        with os.fdopen(handle, "wb") as file:
            write(file)
        os.replace(temporary, path)
    except BaseException:
        Path(temporary).unlink(missing_ok=True)
        raise


def installed_files() -> dict[Path, Path | None]:
    """Each installed path, with its template in data/ (None for the binary)."""
    bin_directory, data_home = directories()
    return {
        bin_directory / "desktop-calls": None,
        data_home / "systemd/user" / UNIT: REPOSITORY / "data/systemd" / f"{UNIT}.in",
        data_home / "dbus-1/services" / f"{APP_ID}.service": (
            REPOSITORY / "data/dbus-1" / f"{APP_ID}.service.in"
        ),
        data_home / "applications" / f"{APP_ID}.desktop": REPOSITORY / "data" / f"{APP_ID}.desktop",
        # The Apache-2.0 notice and licence of the Android ringtones the
        # binary carries (#432).
        **{
            data_home / "doc/desktop-calls/android-ringtones" / name: (
                REPOSITORY / "data/ringtones/android" / name
            )
            for name in ("NOTICE", "LICENSE")
        },
    }


def install(binary: Path) -> None:
    bin_directory, _ = directories()
    installed_binary = bin_directory / "desktop-calls"
    for path, template in installed_files().items():
        if template is None:
            with binary.open("rb") as source:
                write_atomically(staged(path), lambda file: shutil.copyfileobj(source, file))
            staged(path).chmod(0o755)
        else:
            text = template.read_text()
            if template.parent.name == "systemd":
                command = systemd_command(installed_binary)
            else:
                # D-Bus unescapes the entry value before its shell-style
                # argument parser. It does not expand variables or percent.
                command = entry_value(shlex.quote(str(installed_binary)))
            text = text.replace("@COMMAND@", command)
            # The desktop file runs the binary by its path, not through PATH,
            # which a launcher may not share with the shell.
            text = text.replace("Exec=desktop-calls ", f"Exec={desktop_command(installed_binary)} ")
            write_atomically(staged(path), lambda file: file.write(text.encode()))
            staged(path).chmod(0o644)
        print(f"Installed {staged(path)}")


def turn_calls_on() -> None:
    """Has the installed app turn calls back on, so that no Phone it blocked
    stays blocked once it is gone. Says what went wrong, and carries on."""
    if os.environ.get("DESTDIR"):
        return
    bin_directory, _ = directories()
    binary = bin_directory / "desktop-calls"
    if not binary.exists():
        return
    try:
        # The app prints its own sentence, and its own failure.
        subprocess.run([binary, "calls", "on", "--uninstalling"], check=False, timeout=60)
    except (OSError, subprocess.SubprocessError) as error:
        print(
            f"Couldn't run {binary} to turn calls back on ({error}). If your phone refuses "
            "this computer, run `bluetoothctl unblock` with its address.",
            file=sys.stderr,
        )


def config_home() -> Path:
    """$XDG_CONFIG_HOME, with the XDG default of ~/.config; a relative
    XDG_CONFIG_HOME is ignored, as the spec says."""
    config = os.environ.get("XDG_CONFIG_HOME") or ""
    return Path(config) if os.path.isabs(config) else Path(os.environ["HOME"]) / ".config"


def is_our_keybinding(line: str) -> bool:
    """Whether `line` is the Hyprland keybinding the app adds to
    bindings.lua (crates/core/src/keybinding.rs, `line`): its keys, its
    description, and a command that runs a binary named desktop-calls."""
    match = KEYBINDING.fullmatch(line.strip())
    if not match:
        return False
    command = re.sub(r"\\(.)", r"\1", match[1])
    try:
        words = shlex.split(command)
    except ValueError:
        return False
    return len(words) == 1 and Path(words[0]).name == "desktop-calls"


def write_in_place(path: Path, text: str) -> None:
    """Rewrites `path` whole, through a link if it is one, keeping its
    permissions, as the app writes the files it edits."""
    target = path.resolve()
    mode = target.stat().st_mode & 0o7777
    write_atomically(target, lambda file: file.write(text.encode()))
    target.chmod(mode)


def remove_keybinding(config: Path) -> None:
    """Takes the app's keybinding line out of Omarchy's bindings.lua, which
    would otherwise run a binary that is gone."""
    bindings = config / "hypr/bindings.lua"
    if not bindings.is_file():
        return
    try:
        lines = bindings.read_text().splitlines(keepends=True)
    except (OSError, UnicodeDecodeError) as error:
        print(f"Couldn't read {bindings} ({error}); a Desktop Calls keybinding may stay.", file=sys.stderr)
        return
    kept = [line for line in lines if not is_our_keybinding(line)]
    if len(kept) == len(lines):
        return
    try:
        write_in_place(bindings, "".join(kept))
    except OSError as error:
        print(f"Couldn't remove the Desktop Calls keybinding from {bindings} ({error}).", file=sys.stderr)
        return
    print(f"Removed the Desktop Calls keybinding from {bindings}")


def restored(text: str, removed: set[str]) -> tuple[str, int, int]:
    """`text` with each setting the app commented out when it moved it to
    one of `removed` put back: the text, how many were put back, and how
    many couldn't be, because their end couldn't be found."""
    lines = text.splitlines(keepends=True)
    out: list[str] = []
    put_back = left = 0
    index = 0
    while index < len(lines):
        match = MOVED.match(lines[index])
        if not match or match[2] not in removed:
            out.append(lines[index])
            index += 1
            continue
        # The setting's first line, then each further line of it with "# "
        # before it, up to the line that closes what it opened.
        setting = [match[1] + match[3] + "\n"]
        end = index + 1
        while not balanced("".join(setting)) and end < len(lines) and lines[end].startswith("# "):
            setting.append(lines[end][2:])
            end += 1
        if balanced("".join(setting)):
            if not lines[end - 1].endswith("\n"):
                setting[-1] = setting[-1].removesuffix("\n")
            out.extend(setting)
            put_back += 1
            index = end
        else:
            out.append(lines[index])
            left += 1
            index += 1
    return "".join(out), put_back, left


def balanced(text: str) -> bool:
    """Whether every bracket and brace `text` opens, outside a string or a
    `#` comment, it also closes."""
    depth = 0
    for line in text.splitlines():
        quoted = False
        for character in line:
            if character == '"':
                quoted = not quoted
            elif quoted:
                continue
            elif character == "#":
                break
            elif character in "[{":
                depth += 1
            elif character in "]}":
                depth -= 1
    return depth == 0


def remove_audio_settings(config: Path) -> None:
    """Takes out the WirePlumber drop-in the app wrote when the user chose
    Set up audio, known by its first line, and puts back what it commented
    out in the user's other drop-ins."""
    folder = config / "wireplumber/wireplumber.conf.d"
    ours = set()
    for name in DROP_INS:
        path = folder / name
        try:
            first_line = path.read_text().split("\n", 1)[0] if path.is_file() else ""
        except (OSError, UnicodeDecodeError):
            first_line = ""
        if first_line.startswith(DROP_IN_HEADER):
            ours.add(name)
    if not ours:
        return
    # What was moved comes back first, so a failure leaves the drop-in that
    # holds the settings in its place.
    for path in sorted(folder.glob("*.conf")):
        if path.name in ours:
            continue
        try:
            text = path.read_text()
        except (OSError, UnicodeDecodeError):
            continue
        new_text, put_back, left = restored(text, ours)
        if put_back:
            try:
                write_in_place(path, new_text)
            except OSError as error:
                print(
                    f"Couldn't put back what Desktop Calls moved in {path} ({error}), so its "
                    "audio settings stay too.",
                    file=sys.stderr,
                )
                return
            print(f"Put back {put_back} setting{'s' if put_back != 1 else ''} Desktop Calls had moved, in {path}")
        if left:
            print(
                f"{path} still has {left} setting{'s' if left != 1 else ''} Desktop Calls commented out "
                "(lines starting \"# Moved to\"); remove the \"# \" to put them back.",
                file=sys.stderr,
            )
    for name in sorted(ours):
        try:
            (folder / name).unlink()
        except OSError as error:
            print(f"Couldn't remove {folder / name} ({error}).", file=sys.stderr)
            continue
        print(f"Removed {folder / name}")
    print("To apply the audio settings now: systemctl --user restart wireplumber")


def kept_paths() -> list[Path]:
    """What removal leaves: the user's settings, the app's state and its
    cache, where they exist."""
    home = Path(os.environ["HOME"])
    state = os.environ.get("XDG_STATE_HOME") or ""
    cache = os.environ.get("XDG_CACHE_HOME") or ""
    candidates = [
        config_home() / "desktop-calls",
        (Path(state) if os.path.isabs(state) else home / ".local/state") / "desktop-calls",
        (Path(cache) if os.path.isabs(cache) else home / ".cache") / "desktop-calls",
    ]
    return [path for path in candidates if path.exists()]


def remove() -> None:
    for path in installed_files():
        if staged(path).exists():
            staged(path).unlink()
            print(f"Removed {staged(path)}")
    # A package build stages its files: the user's own config isn't there.
    if os.environ.get("DESTDIR"):
        return
    config = config_home()
    remove_keybinding(config)
    remove_audio_settings(config)
    kept = kept_paths()
    if kept:
        print("Kept your settings, call history and logs. To remove them too:")
        for path in kept:
            print(f"  rm -r {shlex.quote(str(path))}")


def uninstall() -> None:
    turn_calls_on()
    remove()


def main(arguments: list[str]) -> int:
    actions = {"--uninstall": uninstall, "--turn-calls-on": turn_calls_on, "--remove": remove}
    if len(arguments) == 1 and arguments[0] in actions:
        actions[arguments[0]]()
        return 0
    if len(arguments) != 1 or arguments[0].startswith("-"):
        print(__doc__, file=sys.stderr)
        return 2
    binary = Path(arguments[0])
    if not binary.is_file():
        print(f"install.py: no binary at {binary}; build it first", file=sys.stderr)
        return 1
    install(binary)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
