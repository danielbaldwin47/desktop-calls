# The one entry point for Desktop Calls. Run `just --list` to see every recipe.

set shell := ["bash", "-euo", "pipefail", "-c"]

[private]
default:
    @just --list

# Check formatting, lints, dependencies and file lengths, then build every target.
check: lint
    cargo build --workspace --all-targets --locked

# CI runs this rather than `just check`: its test jobs build every target
# between them, and building them again cost a minute (#118).
# `just check` without the build: formatting, lints, dependencies, file lengths, personal data.
lint: && _core-is-pure _dbus-set-is-signed _real-phone-tools-use-system-python _rust-files-fit _no-personal-data _tools-pass-their-tests _checklist-waits-on-open-tickets _bound-changes-are-measured _real-phone-unknowns-are-ledgered
    cargo fmt --all --check
    # The harness's scenario files reach the compiler only through
    # build.rs's generated `#[path]` modules and `include!`, which cargo fmt
    # doesn't follow (#330).
    rustfmt --check crates/test-harness/tests/*.rs crates/test-harness/tests/moved/*.rs
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo deny --locked check

# Run the full Simulated Phone suite. Scenarios run the built binaries, so build them first.
# Screen scenarios need sway, grim and wl-clipboard: sudo pacman -S --needed sway grim wl-clipboard
# A failing scenario keeps its directory under $TMPDIR; KEEP_SCENARIO_LOGS=1 keeps passing ones too.
# Every scenario starts from a shared Mesa shader cache filled first, as on a
# Desktop that has run the app before (#298, tools/scenario_shader_cache.py).
test *args:
    cargo build --workspace --bins --locked
    python3 tools/scenario_shader_cache.py cargo test --workspace --locked {{args}}

# CI splits `just test --exclude test-harness` across three jobs, which took
# 12 minutes as one (#286): `ci-tests`, `ci-checklist-group-6` (in the
# nightly run since 2026-11-16, .github/workflows/nightly.yml) and
# `ci-gallery`. The tests the last two run, by name; `ci-tests` skips them.
gallery_test := "the_gallery_shows_every_state_in_light_and_dark_stock_and_under_omarchy"
# The Real-Phone Checklist's demo runs of group 6, which wait out real
# minutes (calls off for 60 s, Quiet Hours from the next minute for one).
checklist_group_6_tests := "group_6_times step_6_2_"

# The test files CI's second `ci-tests` part runs; the first runs every other,
# so a new test file lands in part 1. Each part runs its files one after
# another, and the slower part can set a PR's time from push to "CI passed":
# a new file that takes more than a few seconds belongs in whichever part is
# shorter. The test files' times in run 43805702399 (#410): part 1,
# gallery_short_states 33 s and real_phone_checklist_first_run 58 s; part 2,
# real_phone_checklist 54 s, real_phone_checklist_leftover_state 52 s and
# real_phone_checklist_call_waiting 5 s; every other file under 2 s.
ci_tests_part_2 := "real_phone_checklist real_phone_checklist_call_waiting real_phone_checklist_leftover_state"

# CI passes `1/2` or `2/2` to run one part on a runner of its own; empty, both.
# Run every test outside the harness's scenarios but the gallery and the checklist's group 6 runs.
ci-tests part="":
    #!/usr/bin/env bash
    set -euo pipefail
    skips=()
    for name in {{gallery_test}} {{checklist_group_6_tests}}; do skips+=(--skip "$name"); done
    cargo build --workspace --bins --locked
    # One package selection for every part, so each builds the dependencies
    # with the same features and reuses them.
    tests=(cargo test --workspace --exclude test-harness --locked)
    case "{{part}}" in
        "") "${tests[@]}" -- "${skips[@]}" ;;
        1/2)
            # An assignment, not a loop over $(...), so a failure here fails
            # the recipe rather than run no test files.
            names=$(cargo metadata --format-version 1 --no-deps --locked \
                | python3 -c 'import json, sys
    for p in json.load(sys.stdin)["packages"]:
        if p["name"] != "test-harness":
            for t in p["targets"]:
                if "test" in t["kind"] and t["name"] not in sys.argv[1:]:
                    print(t["name"])' {{ci_tests_part_2}})
            [ -n "$names" ] || { echo "ci-tests 1/2: found no test files" >&2; exit 1; }
            targets=()
            for target in $names; do targets+=(--test "$target"); done
            "${tests[@]}" --lib --bins "${targets[@]}" -- "${skips[@]}"
            "${tests[@]}" --doc -- "${skips[@]}"
            ;;
        2/2)
            targets=()
            for target in {{ci_tests_part_2}}; do targets+=(--test "$target"); done
            "${tests[@]}" "${targets[@]}" -- "${skips[@]}"
            ;;
        *) echo "ci-tests: no part {{part}}; give 1/2, 2/2 or nothing" >&2; exit 2 ;;
    esac

# CI passes one of the names above, to run its tests on a runner of their
# own: all on one runner, they took 217 s, the slowest job of a run (#286).
# Run the Real-Phone Checklist's demo runs of group 6, or those whose names contain one of NAMES.
ci-checklist-group-6 names=checklist_group_6_tests:
    cargo build --workspace --bins --locked
    cargo test -p automation --test real_phone_checklist --locked -- {{names}}

# CI passes `1/3` to render part 1 of 3 of the gallery's states; empty, every state.
# Render the gallery through its test, or one part of it.
ci-gallery shard="" look="":
    cargo build --workspace --bins --locked
    GALLERY_SHARD={{shard}} GALLERY_LOOK={{look}} cargo test -p automation --test gallery --locked

# CI passes `--partition count:k/N` to run shard k of N; `just ci-local` runs
# them whole.
# Build the binaries the harness's scenarios run, then run them with cargo-nextest.
# Every scenario starts from a shared Mesa shader cache filled first (#298).
ci-scenarios *args:
    cargo build --workspace --bins --locked
    python3 tools/scenario_shader_cache.py cargo nextest run -p test-harness --locked --no-fail-fast {{args}}

# Judged one scenario at a time as on the Desktop, which runs one app (issue
# #47): in the whole run, every scenario's app at once slows each first paint
# past its target. `just test-file` fails if a file has no ignored scenario
# left, rather than run nothing.
#
# Judged against a Mesa shader cache that warm-up runs have just filled, as
# on a Desktop that has run the app before, where Mesa keeps its compiled
# programs between runs (#282). Without it, each scenario's cache is new and
# empty, and on a machine with no GPU each first frame mostly waits for
# Mesa's software renderer to compile programs. Until #410 a cold-cache pass
# printed the same frames first, judged by nothing: 10 s of CI's slowest job.
# Run the first-frame timing scenarios, one at a time.
ci-first-frame-timings:
    #!/usr/bin/env bash
    set -euo pipefail
    cache="$PWD/target/first-frame-shader-cache"
    rm -rf "$cache"
    mkdir -p "$cache"
    files=(dialer_surface incoming_call_surfaces)
    echo "Warming the shared Mesa shader cache in $cache (not judged)"
    # Twice: Mesa keeps some of what a run compiles only from the run after,
    # so after one warm-up the Dialer's first keystroke still took 33 to 37
    # ms here, and 12 ms from the third run on (#378).
    for pass in 1 2; do
        for file in "${files[@]}"; do
            SCENARIO_SHADER_CACHE="$cache" just test-file "$file" --ignored --test-threads=1 \
                >/dev/null 2>&1 || true
        done
    done
    # The cold-cache scenario among them keeps a cache of its own even here.
    echo "First frames with the warmed cache (judged):"
    for file in "${files[@]}"; do
        SCENARIO_SHADER_CACHE="$cache" just test-file "$file" --ignored --test-threads=1 --nocapture
    done

# Optional: GitHub runs CI on every push to a PR, and its "CI passed" is what
# a merge needs (#286). This runs the same jobs on HEAD, on this machine, to
# find a failure before a push: lint, tests, gallery, scorecard and every
# scenario. It posts and pushes nothing. Refuses a dirty tree. Runs from
# several agents take turns, and a waiting run tests HEAD as it is when its
# turn comes. `just ci-local --cancel` stops this worktree's run, and only it.
# Rules for agents: docs/agents/shared-machine.md. Cache, image and logs:
# ~/.cache/desktop-calls-ci. `just ci-local --help`.
# Run CI's jobs here before a push; optional, nothing is posted.
[positional-arguments]
[no-exit-message]
ci-local *args:
    @python3 tools/ci_local.py "$@"

# `just test-file contacts with_5000`; --ci-like runs them under CI's limits.
# Use it rather than `cargo test --test <file>`. `just test-file --help`.
# Run one harness test file, or only its scenarios whose names contain FILTER.
[positional-arguments]
[no-exit-message]
test-file *args:
    @python3 tools/test_file.py "$@"

# Run the tests under CI's limits, to reproduce a CI-only failure before
# pushing: a cgroup CPU quota, four scenarios at a time, no GPU, CI's
# /dev/shm. Takes a machine-wide lock, so runs from several agents take turns.
# Arguments as for `just test`. `just test-ci-like --help`.
[positional-arguments]
[no-exit-message]
test-ci-like *args:
    @python3 tools/test_ci_like.py "$@"

# Render every surface in every state, light and dark, stock and under an
# Omarchy theme, into the screenshot gallery at target/screenshots/gallery.
# Needs sway and grim. `just screenshot --only call-window-muted --repeat 5`
# redoes one state five times. `just screenshot --help` for options.
[positional-arguments]
[no-exit-message]
screenshot *args:
    cargo build --workspace --bins --locked
    target/debug/automation screenshot "$@"

# Runs the scenarios the scorecard reads (a few minutes, four at a time as
# CI's limits allow, so a deadline isn't missed for load), then scores them
# with the latest real Real-Phone Checklist and the screenshot review. A
# failing scenario fails its item rather than stop the report. The nightly
# run (.github/workflows/nightly.yml) scores the shards' results of CI's
# latest run on main instead (`--scenarios DIR`).
# Report every polish-scorecard item with its status and evidence.
scorecard *args:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --quiet --workspace --bins --locked
    log=target/scorecard-scenarios.log
    names=$(target/debug/automation scorecard --names)
    python3 tools/scenario_shader_cache.py cargo test -p test-harness --test scenarios --locked \
        -- --exact --test-threads 4 $names > "$log" 2>&1 \
        || echo "cargo test exited non-zero: a failed scenario fails its item; anything else is in $log"
    gallery=target/screenshots/gallery/index.html
    [ -f "$gallery" ] || gallery="not rendered here: just screenshot"
    target/debug/automation scorecard --scenarios "$log" --gallery "$gallery" {{args}}

# Run the app against the Simulated Phone in a nested compositor window,
# acting out SCENARIO. Close the window or press Ctrl-C to stop. Needs sway.
[no-exit-message]
demo scenario="crates/simulated-phone/scenarios/demo.scenario":
    @cargo build --quiet --workspace --bins --locked
    @target/debug/automation demo {{scenario}}

# Ring as an incoming Call does, on this computer's speakers, until Ctrl-C:
# to hear the Ringer without a Call. Needs no Phone and touches no service.
[no-exit-message]
ring:
    @cargo build --quiet --locked -p desktop-calls
    @target/debug/desktop-calls ring

# Place one real Call to the Test Number, run HOOK during it, always hang up.
# Stops the installed desktop-calls.service for the run and starts it again
# afterwards, so HOOK may start a dev run of the app (ADR-0006).
# `just test-call --help` for options. Exits 2 if a Call may still be live.
[positional-arguments]
[no-exit-message]
test-call *args:
    @/usr/bin/python3 tools/real-phone/test_call.py "$@"

# Run this checkout's app on the real Phone until Ctrl-C: a dev run, in place
# of the installed desktop-calls.service, which is stopped for the run and
# started again afterwards, even if the run is killed (ADR-0006). Refuses
# while the Phone has a Call. `just run --help`.
[positional-arguments]
[no-exit-message]
run *args:
    @cargo build --quiet --locked -p desktop-calls
    @/usr/bin/python3 tools/real-phone/run.py target/debug/desktop-calls "$@"

# Read the Phone's Contacts and Call History over PBAP and report only their
# shape, never a name or number. Places no Call. Have the Phone unlocked and
# in hand. The report goes to ~/.cache/desktop-calls/. `just pbap-probe --help`.
[positional-arguments]
[no-exit-message]
pbap-probe *args:
    @/usr/bin/python3 tools/real-phone/pbap_probe.py "$@"

# How to land a PR: bring it up to date with origin/main if main has moved by
# code, push it, wait for GitHub's "CI passed" on the head and squash-merge,
# taking turns with other landings so nothing lands in between; then remove
# the worktree's target/ (--keep-target keeps it). Run it from the worktree
# that has the PR's branch. `just land 42 --plan` says what it would do.
# `just land --help`. Tickets #247, #286, #277.
[positional-arguments]
[no-exit-message]
land pr *args:
    @python3 tools/land.py "$@"

# Squash-merge PR once its checks pass on a head containing origin/main: the
# last step of `just land`, and by itself for a PR that is already current.
# It checks more than branch protection's "CI passed", which GitHub's CI
# posts, and refuses a PR that main has moved past, naming `just land`.
# `just merge --help` for options and the conditions it checks.
[positional-arguments]
[no-exit-message]
merge pr *args:
    @python3 tools/merge.py "$@"

# Post a review's record on PR's head, which `just merge` and `just land`
# require (#327): KIND is standards-spec and spec for product or harness
# code (crates/, data/, Cargo.toml, Cargo.lock, rust-toolchain.toml), tooling
# for anything else; MODEL sonnet, opus or haiku. FINDINGS, a file of each
# finding and how it was resolved, follows the record's first line.
[positional-arguments]
[no-exit-message]
review-record pr kind model verdict *findings:
    @python3 tools/review_record.py "$@"

# Say for each PR, open or merged, whether its comments record passed
# reviews for its head, by the rule `just land` applies: one line each,
# exit 1 if any lacks one. The Reviews workflow posts the same verdict as
# the "Reviews recorded" check (tools/review_audit.py).
# Say whether PRs carry passed review records for their heads.
[positional-arguments]
[no-exit-message]
review-audit +prs:
    @python3 tools/review_audit.py "$@"

# Rerun RUN's failed jobs, after posting `Rerun: RUN cause: #ISSUE` on its
# PR (or on the issue, for a run on main). ISSUE holds the failure's cause,
# found by event order; `just land` refuses a rerun PR without the record
# (#396). For a run that already passed on a later attempt, it only records.
# Rerun a red CI run's failed jobs, with the issue holding its cause on record.
[positional-arguments]
[no-exit-message]
ci-rerun run issue:
    @python3 tools/ci_rerun.py "$@"

# Wait on one GitHub CI run (default: the latest for this branch). If it
# passed, print one line. If not, print each failed test's panic and download
# the scenario logs into target/ci/<run-id>/. Then names any run on main
# from the last day past attempt 1 (#396). `just ci-wait --help`.
# Wait on a CI run and say why it failed, and name reruns on main.
[positional-arguments]
[no-exit-message]
ci-wait *args:
    @python3 tools/ci_wait.py "$@"

# Walk through the Real-Phone Checklist one step at a time: all groups, or
# one (`just real-phone-checklist 2`). Run it in your own terminal: it asks
# questions. Results go to ~/.local/state/desktop-calls/real-phone-checklist/;
# a rerun resumes at the first step that didn't pass. `--demo` runs it
# against the Simulated Phone instead. `just real-phone-checklist --help`.
[positional-arguments]
[no-exit-message]
real-phone-checklist *args:
    @cargo build --quiet --workspace --bins --locked
    @target/debug/automation real-phone-checklist "$@"

# Install for this user: the binary in ~/.local/bin, a systemd user unit that
# starts with the graphical session and restarts after a crash, D-Bus
# activation and the desktop file (launcher entry, tel: links). Then starts
# it, now and at every login. With DESTDIR=dir, only stages the files there.
[no-exit-message]
install:
    cargo build --release --locked -p desktop-calls
    /usr/bin/python3 tools/install.py target/release/desktop-calls
    if [ -z "${DESTDIR:-}" ]; then \
        systemctl --user daemon-reload && \
        systemctl --user enable desktop-calls.service && \
        systemctl --user restart desktop-calls.service; \
    fi

# Turn calls back on (unblocking a Phone Desktop Calls blocked, through the
# running service), stop Desktop Calls and remove what `just install`
# installed, and the keybinding and audio drop-in the app added (restoring
# what it commented out). The settings, state and cache stay; it says how to
# remove them.
[no-exit-message]
uninstall:
    /usr/bin/python3 tools/install.py --turn-calls-on
    if [ -z "${DESTDIR:-}" ]; then \
        systemctl --user disable --now desktop-calls.service || true; \
    fi
    /usr/bin/python3 tools/install.py --remove
    if [ -z "${DESTDIR:-}" ]; then systemctl --user daemon-reload; fi

# A Real-Phone Checklist step without a script names the open tickets it
# waits on. Once one closes, the step needs its script, or the runner tells
# the user it waits on a ticket long closed (ticket #120). Asks GitHub, and
# fails if it can't; offline, DESKTOP_CALLS_OFFLINE=1 skips it knowingly.
# `just merge` also refuses a PR that closes a ticket a step still names.
[private]
[no-exit-message]
_checklist-waits-on-open-tickets:
    @python3 tools/test_checklist_tickets.py --quiet
    @python3 tools/checklist_tickets.py

# The core does no I/O and knows no GTK, D-Bus or logging, so none of those
# crates may appear anywhere in its dependency tree.
[private]
[no-exit-message]
_core-is-pure:
    #!/usr/bin/env bash
    set -euo pipefail
    forbidden='^(gtk4|gdk4|gsk4|libadwaita|gtk4-layer-shell|glib|gio|zbus|tokio|async-std|tracing|log|libc|nix|rustix) '
    if found=$(cargo tree --locked -p desktop-calls-core -e normal,build --prefix none | grep -E "$forbidden"); then
        echo "desktop-calls-core must stay pure (CODING_STANDARDS.md), but depends on:" >&2
        echo "$found" | sort -u >&2
        exit 1
    fi

# "Inferred" or "unverified" about the real Phone, in the Simulated Phone or
# the checklist's steps, names its entry in docs/real-phone-unknowns.md, and
# the ledger's entries are well formed and name real steps (retro of
# 2026-11-15, candidate 3).
[private]
[no-exit-message]
_real-phone-unknowns-are-ledgered:
    @python3 tools/unknowns.py --ledger docs/real-phone-unknowns.md

# The open Real-Phone unknowns a checklist group's steps observe, to name
# to the owner before a sitting: `just real-phone-unknowns 1`, or `--list`
# for every group. See docs/real-phone-unknowns.md.
[positional-arguments]
real-phone-unknowns *args:
    @python3 tools/unknowns.py --ledger docs/real-phone-unknowns.md "$@"

# A timing bound in the harness raised, or chosen on whether this is CI,
# names the measurement behind it in a `bound-change:` comment (#398).
[private]
[no-exit-message]
_bound-changes-are-measured:
    @python3 tools/bound_changes.py

# The repo's Python tools pass their own tests, tools/*_test.py.
[private]
_tools-pass-their-tests:
    python3 -B -m unittest discover --start-directory tools --pattern '*_test.py' --quiet

# An agent that reads a whole oversized file spends its context on it: the
# harness's 2,442-line lib.rs took 88k of the 276k characters one agent read
# before its context was compacted (ticket #79). So no .rs file in the repo,
# tracked or new, may be over 1,000 lines. Split one along its seams.
# It walks the tree rather than asking git, because in CI's container git
# refuses a checkout another user owns (exit 128, "dubious ownership").
# It skips build output (target) and hidden directories (.git, and the agent
# worktrees under .claude, which are other checkouts).
[private]
[no-exit-message]
_rust-files-fit:
    #!/usr/bin/env python3
    import os, sys
    LIMIT = 1000
    over = []
    for directory, subdirectories, files in os.walk("."):
        subdirectories[:] = sorted(d for d in subdirectories if d != "target" and not d.startswith("."))
        for name in sorted(files):
            if not name.endswith(".rs"):
                continue
            path = os.path.relpath(os.path.join(directory, name))
            with open(path, encoding="utf-8") as file:
                lines = sum(1 for _ in file)
            if lines > LIMIT:
                over.append(f"  {path}: {lines:,} lines")
    if over:
        print(f"Rust files over {LIMIT:,} lines (CODING_STANDARDS.md); split each along its seams:", file=sys.stderr)
        print("\n".join(over), file=sys.stderr)
        sys.exit(1)

# A D-Bus property Set without an explicit signature lets the library guess
# one. On 2026-11-04 a guessed `ssb` crashed WirePlumber mid-Call (ticket #3).
# So every `Set(` call under tools/ must carry `signature=` inside its
# parentheses. Use `set_property` in tools/real-phone/real_phone.py.
[private]
[no-exit-message]
_dbus-set-is-signed:
    #!/usr/bin/env python3
    import pathlib, re, sys
    unsigned = []
    for path in sorted(pathlib.Path("tools").rglob("*")):
        if not path.is_file():
            continue
        try:
            text = path.read_text()
        except UnicodeDecodeError:
            continue
        for match in re.finditer(r"\bSet\s*\(", text):
            depth, end = 1, match.end()
            while end < len(text) and depth:
                depth += {"(": 1, ")": -1}.get(text[end], 0)
                end += 1
            if not re.search(r"\bsignature\s*=", text[match.end():end]):
                line = text.count("\n", 0, match.start()) + 1
                unsigned.append(f"{path}:{line}")
    if unsigned:
        print("D-Bus Set( without an explicit signature= (use set_property in", file=sys.stderr)
        print("tools/real-phone/real_phone.py, or pass signature=\"ssv\"):", file=sys.stderr)
        for where in unsigned:
            print(f"  {where}", file=sys.stderr)
        sys.exit(1)

# The real-Phone tools need dbus-python and PyGObject, which only the system
# Python has: a bare `python3` may be mise's or a virtualenv's, and fails with
# `No module named 'dbus'` (ticket #54). So in the justfile and in every file
# under tools/real-phone, a real-Phone tool runs only under /usr/bin/python3,
# and every shebang there is `#!/usr/bin/python3`.
[private]
[no-exit-message]
_real-phone-tools-use-system-python:
    #!/usr/bin/env python3
    import pathlib, re, sys
    # A bare python3 (or python, or env python3) followed by a real-Phone tool:
    # any python run on a real-Phone tool, unless it is /usr/bin/python3.
    bare_run = re.compile(r"(?<!/usr/bin/)(?<![\w/.-])python3?(?:\.\d+)?\s+(?:\S*/)?tools/real-phone/")
    files = [pathlib.Path("justfile"), *sorted(pathlib.Path("tools/real-phone").rglob("*"))]
    found = []
    for path in files:
        if not path.is_file():
            continue
        try:
            lines = path.read_text().splitlines()
        except UnicodeDecodeError:
            continue
        for number, line in enumerate(lines, 1):
            wrong_shebang = (path.parent.name == "real-phone" and number == 1
                             and line.startswith("#!") and line != "#!/usr/bin/python3")
            if wrong_shebang or bare_run.search(line):
                found.append(f"  {path}:{number}: {line.strip()}")
    if found:
        print("Real-Phone tools must run under /usr/bin/python3, the only Python with", file=sys.stderr)
        print("dbus-python (ticket #54). Use `#!/usr/bin/python3` and `/usr/bin/python3 tools/real-phone/...`:", file=sys.stderr)
        print("\n".join(found), file=sys.stderr)
        sys.exit(1)

# The repository is public, so no file in it, tracked or new, may carry:
# - a Bluetooth address that isn't a placeholder. Placeholders are
#   AA:BB:CC:DD:EE:FF, 00:11:22:33:44:55, 11:22:33:44:55:66, all zeros, all
#   Fs, and any address whose 4th and 5th octets are 00 (the Simulated
#   Phone's `XX:XX:XX:00:00:NN`), with `:`, `_` or `-` between octets;
# - a home directory (`/home/<user>`, or `-home-<user>-` in a Claude path);
# - the Test Number, when ~/.config/desktop-calls/test-number exists. It
#   matches the last 7 digits with any separators, and never prints them.
# It asks git for the file list, trusting the checkout so CI's container
# (another user owns it) doesn't refuse with "dubious ownership".
[private]
[no-exit-message]
_no-personal-data:
    #!/usr/bin/env python3
    import os, pathlib, re, subprocess, sys
    names = subprocess.run(
        ["git", "-c", "safe.directory=*", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        capture_output=True, check=True, text=True).stdout.split("\0")
    # Six hex octets joined by one separator, used throughout. Written out,
    # because just reads a doubled brace as its own interpolation.
    octet = "[0-9A-Fa-f][0-9A-Fa-f]"
    address = re.compile(r"(?<![0-9A-Za-z])" + octet + r"([:_-])" + (r"(?:" + octet + r"\1)") * 4 + octet + r"(?![0-9A-Za-z])")
    placeholders = {"AA:BB:CC:DD:EE:FF", "00:11:22:33:44:55", "11:22:33:44:55:66", "00:00:00:00:00:00", "FF:FF:FF:FF:FF:FF"}
    home = re.compile(r"(?<![\w.])/home/(?!user\b|<user>)[A-Za-z0-9_][\w.-]*|-home-[a-z_][a-z0-9_]*-")
    config = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    number_file = pathlib.Path(config) / "desktop-calls" / "test-number"
    test_number = None
    if number_file.is_file():
        digits = re.sub(r"\D", "", number_file.read_text())[-7:]
        if len(digits) == 7:
            test_number = re.compile(r"[\s.()/-]{0,2}".join(digits) + r"(?!\d)")
    found = []
    for name in filter(None, names):
        path = pathlib.Path(name)
        if not path.is_file():
            continue
        try:
            text = path.read_text()
        except UnicodeDecodeError:
            continue
        def line_of(match):
            return f"{name}:{text.count(chr(10), 0, match.start()) + 1}"
        for match in address.finditer(text):
            octets = re.split(r"[:_-]", match.group(0).upper())
            if ":".join(octets) not in placeholders and octets[3:5] != ["00", "00"]:
                found.append(f"  {line_of(match)}: Bluetooth address {match.group(0)} (use AA:BB:CC:DD:EE:FF)")
        for match in home.finditer(text):
            found.append(f"  {line_of(match)}: home directory (use ~ or /home/<user>)")
        if test_number:
            for match in test_number.finditer(text):
                found.append(f"  {line_of(match)}: the Test Number (never commit it)")
    if found:
        print("Personal data in a public repository; replace each with a placeholder:", file=sys.stderr)
        print("\n".join(found), file=sys.stderr)
        sys.exit(1)
