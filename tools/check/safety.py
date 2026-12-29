#!/usr/bin/env python3
"""Opt-in Miri, sanitizer and concurrency checks for compatible existing code.

Run this explicitly through `tools/check/safety.sh` (or directly); it is not part of
the merge check. Every check names exact tests that exist in headless code whose
toolchain support can be checked up front. A toolchain or platform that cannot
run a check is reported as unsupported and never reported as run. The result
parser also rejects a command that matched no tests, missed a named test or
matched extra tests, so a stale filter cannot pass silently.

Checks:
  miri         Miri UB/leak checks on osu-core's custom `Text` allocation and
               osu-audio's lock-free `TriggerQueue`. Needs a nightly toolchain
               with the `miri` component and `rust-src`.
  asan         AddressSanitizer on the `Text` allocation and `TriggerQueue`.
               Needs Linux x86_64/aarch64, nightly with `rust-src` and
               `-Zbuild-std`.
  tsan         ThreadSanitizer on the concurrent `Text`, clock, trigger queue
               and looping-voice tests. Same nightly/rust-src requirement as asan.
  concurrency  Repeated stress runs of the focused concurrency tests on the
               current toolchain, with no special components.

Usage:
    bash tools/check/safety.sh                    # all runnable checks (unsupported ones reported)
    bash tools/check/safety.sh --only concurrency # one check, or alias `sanitizer` (asan,tsan)
    bash tools/check/safety.sh --only miri --dry-run
    bash tools/check/safety.sh --list             # test names and availability
    bash tools/check/safety.sh --runs 5           # concurrency repetitions (default 3)
    bash tools/check/safety.sh --toolchain nightly-2026-12-01
Set OSU_SAFETY_TOOLCHAIN to change the default nightly toolchain.

If every selected check is unsupported the exit code is 1, because nothing ran.
"""
import argparse
from dataclasses import dataclass
import os
from pathlib import Path
import platform as platform_module
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
CHECK_ORDER = ("miri", "asan", "tsan", "concurrency")
CHECK_ALIASES = {"sanitizer": ("asan", "tsan"), "sanitizers": ("asan", "tsan")}
SANITIZER_FLAGS = {"asan": "address", "tsan": "thread"}
SANITIZER_LABELS = {"asan": "AddressSanitizer", "tsan": "ThreadSanitizer"}
DEFAULT_TOOLCHAIN = "nightly"
DEFAULT_RUNS = 3


@dataclass(frozen=True)
class RunSpec:
    crate: str
    filter: str
    expected: tuple[str, ...]


TEXT_TESTS = (
    "text::tests::a_text_is_one_word_and_so_is_none",
    "text::tests::a_text_reads_as_the_str_it_was_made_from",
    "text::tests::a_clone_shares_the_text_and_outlives_it",
    "text::tests::an_empty_text_is_never_freed",
    "text::tests::threads_share_a_text_and_the_last_one_frees_it",
)

QUEUE_TESTS = (
    "voices::tests::trigger_queue_is_fifo_and_bounded",
    "voices::tests::trigger_queue_survives_many_producers",
    "voices::tests::trigger_queue_small_concurrent_wrap_preserves_every_trigger",
    "voices::tests::trigger_queue_many_producers_and_consumers_keep_each_producers_order",
)

CLOCK_CONCURRENCY_TESTS = (
    "clock::tests::clock_now_ms_never_sees_negative_dt_on_concurrent_update",
    "clock::tests::clock_floor_is_never_poisoned_across_concurrent_seek",
)

STALE_LOOP_TEST = (
    "voices::tests::stale_loop_handle_cannot_stop_a_reused_slot_under_concurrency",
)

MIRI_RUNS = (
    RunSpec("osu-core", "text::tests::", TEXT_TESTS),
    RunSpec(
        "osu-audio",
        "voices::tests::trigger_queue_is_fifo_and_bounded",
        ("voices::tests::trigger_queue_is_fifo_and_bounded",),
    ),
    RunSpec(
        "osu-audio",
        "voices::tests::trigger_queue_small_concurrent_wrap_preserves_every_trigger",
        ("voices::tests::trigger_queue_small_concurrent_wrap_preserves_every_trigger",),
    ),
)

ASAN_RUNS = (
    RunSpec("osu-core", "text::tests::", TEXT_TESTS),
    RunSpec("osu-audio", "voices::tests::trigger_queue_", QUEUE_TESTS),
)

TSAN_RUNS = (
    RunSpec(
        "osu-core",
        "text::tests::threads_share_a_text_and_the_last_one_frees_it",
        ("text::tests::threads_share_a_text_and_the_last_one_frees_it",),
    ),
    RunSpec("osu-audio", "clock::tests::clock_", CLOCK_CONCURRENCY_TESTS),
    RunSpec("osu-audio", "voices::tests::trigger_queue_", QUEUE_TESTS),
    RunSpec("osu-audio", "voices::tests::stale_loop_handle_", STALE_LOOP_TEST),
)

CONCURRENCY_RUNS = TSAN_RUNS

RUNS_BY_CHECK = {
    "miri": MIRI_RUNS,
    "asan": ASAN_RUNS,
    "tsan": TSAN_RUNS,
    "concurrency": CONCURRENCY_RUNS,
}


class SafetyError(Exception):
    """A check failed or its configuration/output could not be trusted."""


@dataclass(frozen=True)
class CommandResult:
    returncode: int
    stdout: str = ""
    stderr: str = ""


class Probe:
    """Runs short toolchain availability commands without building anything."""

    def __init__(self, timeout=30):
        self.timeout = timeout

    def run(self, argv):
        env = dict(os.environ)
        # Preflight must never make rustup download a missing toolchain or component.
        env["RUSTUP_AUTO_INSTALL"] = "0"
        env["RUSTUP_NO_UPDATE_CHECK"] = "1"
        try:
            result = subprocess.run(
                list(argv),
                cwd=str(ROOT),
                env=env,
                capture_output=True,
                text=True,
                encoding="utf8",
                errors="replace",
                timeout=self.timeout,
            )
        except (OSError, subprocess.TimeoutExpired) as exc:
            return CommandResult(127, "", str(exc))
        return CommandResult(result.returncode, result.stdout or "", result.stderr or "")


@dataclass(frozen=True)
class Step:
    crate: str
    filter: str
    expected: tuple[str, ...]
    argv: tuple[str, ...]
    env: dict


@dataclass(frozen=True)
class CheckPlan:
    name: str
    reason: str | None
    steps: tuple[Step, ...]
    repetitions: int = 1


def parse_selection(only):
    """The selected checks in canonical order. `None`/`all` selects everything."""
    if only is None or not str(only).strip() or str(only).strip().lower() == "all":
        return list(CHECK_ORDER)
    selected = set()
    for raw in str(only).split(","):
        name = raw.strip().lower()
        if not name:
            continue
        if name == "all":
            selected.update(CHECK_ORDER)
        elif name in CHECK_ALIASES:
            selected.update(CHECK_ALIASES[name])
        elif name in CHECK_ORDER:
            selected.add(name)
        else:
            known = ", ".join(CHECK_ORDER)
            raise ValueError(f"unknown check `{name}` (known: {known}; alias: sanitizer)")
    if not selected:
        raise ValueError("no checks selected")
    return [check for check in CHECK_ORDER if check in selected]


def default_toolchain(environ=None):
    env = os.environ if environ is None else environ
    value = str(env.get("OSU_SAFETY_TOOLCHAIN", "")).strip()
    return value.lstrip("+") or DEFAULT_TOOLCHAIN


def _snippet(result):
    text = (result.stderr or result.stdout or "").strip()
    if not text:
        return f"exit {result.returncode}"
    return text.splitlines()[-1][:240]


def _installed_components(probe, toolchain):
    result = probe.run(["rustup", "component", "list", "--installed", "--toolchain", toolchain])
    if result.returncode != 0:
        return None
    return {line.split()[0] for line in result.stdout.splitlines() if line.strip()}


def _has_component(components, name):
    return any(c == name or c.startswith(name + "-") for c in components)


def _installed_toolchains(probe):
    result = probe.run(["rustup", "toolchain", "list"])
    if result.returncode != 0:
        return None
    return {line.split()[0] for line in result.stdout.splitlines() if line.strip()}


def _toolchain_installed(installed, requested):
    for name in installed:
        if name == requested:
            return True
        if name.startswith(requested + "-"):
            suffix = name[len(requested) + 1 :]
            if suffix and not suffix[0].isdigit():
                return True
    return False


def _toolchain_missing_reason(probe, toolchain):
    installed = _installed_toolchains(probe)
    if installed is None:
        return None
    if _toolchain_installed(installed, toolchain):
        return None
    return f"toolchain `{toolchain}` is not installed"


HOST_LINE = re.compile(r"^host:\s*(\S+)\s*$", re.MULTILINE)


def host_triple(probe, toolchain):
    result = probe.run(["rustc", f"+{toolchain}", "-vV"])
    if result.returncode != 0:
        return None
    match = HOST_LINE.search(result.stdout) or HOST_LINE.search(result.stderr)
    return match.group(1) if match else None


def _miri_reason(probe, toolchain):
    missing = _toolchain_missing_reason(probe, toolchain)
    if missing:
        return f"Miri is unsupported: {missing}"
    components = _installed_components(probe, toolchain)
    if components is not None:
        if not _has_component(components, "miri"):
            return (
                f"Miri is unsupported: toolchain `{toolchain}` is missing the miri component"
            )
        if not _has_component(components, "rust-src"):
            return (
                f"Miri is unsupported: toolchain `{toolchain}` is missing the rust-src "
                "component needed to build Miri's sysroot"
            )
    result = probe.run(["cargo", f"+{toolchain}", "miri", "--version"])
    if result.returncode != 0:
        return (
            f"Miri is unsupported: toolchain `{toolchain}` has no working miri "
            f"(`cargo +{toolchain} miri --version` failed: {_snippet(result)})"
        )
    return None


def _sanitizer_reason(check, probe, platform, machine, toolchain):
    flag = SANITIZER_FLAGS[check]
    label = SANITIZER_LABELS[check]
    if platform != "linux" or machine not in ("x86_64", "aarch64"):
        return (
            f"{label} is unsupported on {platform}/{machine}: "
            "this check covers Linux x86_64 and aarch64 only"
        )
    missing = _toolchain_missing_reason(probe, toolchain)
    if missing:
        return f"{label} is unsupported: nightly {missing}"
    components = _installed_components(probe, toolchain)
    if components is not None and not _has_component(components, "rust-src"):
        return (
            f"{label} is unsupported: toolchain `{toolchain}` is missing the rust-src "
            "component required by -Zbuild-std"
        )
    result = probe.run(["rustc", f"+{toolchain}", "--version"])
    if result.returncode != 0:
        return (
            f"{label} is unsupported: nightly toolchain `{toolchain}` is not working "
            f"(`rustc +{toolchain} --version` failed: {_snippet(result)})"
        )
    host = host_triple(probe, toolchain)
    if not host:
        return (
            f"{label} is unsupported: could not read the host target triple from "
            f"`rustc +{toolchain} -vV`"
        )
    if not ((host.startswith("x86_64-") or host.startswith("aarch64-")) and "-linux-" in host):
        return (
            f"{label} is unsupported for host target `{host}`: "
            "this check covers Linux x86_64 and aarch64 only"
        )
    result = probe.run(
        ["rustc", f"+{toolchain}", f"-Zsanitizer={flag}", "--print", "sysroot"]
    )
    if result.returncode != 0:
        return (
            f"{label} is unsupported: rustc +{toolchain} rejected "
            f"-Zsanitizer={flag} ({_snippet(result)})"
        )
    return None


def _concurrency_reason(probe):
    result = probe.run(["cargo", "--version"])
    if result.returncode != 0:
        return f"concurrency checks are unsupported: cargo is unavailable ({_snippet(result)})"
    return None


def unsupported_reason(check, *, probe=None, platform=None, machine=None, toolchain=None):
    """Why `check` cannot run on this host, or None when its prerequisites are present."""
    if check not in CHECK_ORDER:
        raise ValueError(f"unknown check: {check}")
    probe = probe or Probe()
    platform = platform if platform is not None else sys.platform
    machine = machine if machine is not None else platform_module.machine()
    toolchain = (toolchain or default_toolchain()).lstrip("+")
    if check == "miri":
        return _miri_reason(probe, toolchain)
    if check in SANITIZER_FLAGS:
        return _sanitizer_reason(check, probe, platform, machine, toolchain)
    return _concurrency_reason(probe)


def preflight(checks, *, probe=None, platform=None, machine=None, toolchain=None):
    """Return {check: unsupported reason or None} for every check."""
    probe = probe or Probe()
    platform = platform if platform is not None else sys.platform
    machine = machine if machine is not None else platform_module.machine()
    toolchain = (toolchain or default_toolchain()).lstrip("+")
    return {
        check: unsupported_reason(
            check, probe=probe, platform=platform, machine=machine, toolchain=toolchain
        )
        for check in checks
    }


def runnable_checks(checks, *, probe=None, platform=None, machine=None, toolchain=None):
    reasons = preflight(
        checks, probe=probe, platform=platform, machine=machine, toolchain=toolchain
    )
    return [check for check in checks if reasons[check] is None]


def _miri_argv(spec, toolchain):
    return (
        "cargo",
        f"+{toolchain}",
        "miri",
        "test",
        "-p",
        spec.crate,
        "--lib",
        spec.filter,
        "--",
        "--test-threads=1",
    )


def _sanitizer_argv(spec, toolchain, host):
    return (
        "cargo",
        f"+{toolchain}",
        "test",
        "-Zbuild-std",
        "--target",
        host,
        "-p",
        spec.crate,
        "--lib",
        spec.filter,
        "--",
        "--test-threads=1",
    )


def _concurrency_argv(spec):
    return (
        "cargo",
        "test",
        "-p",
        spec.crate,
        "--lib",
        spec.filter,
        "--",
        "--test-threads=1",
    )


def build_plan(
    check, *, probe=None, platform=None, machine=None, toolchain=None, runs=DEFAULT_RUNS
):
    """Build one check's command plan, or an explicit unsupported plan."""
    if check not in CHECK_ORDER:
        raise ValueError(f"unknown check: {check}")
    if runs < 1:
        raise ValueError("runs must be positive")
    probe = probe or Probe()
    platform = platform if platform is not None else sys.platform
    machine = machine if machine is not None else platform_module.machine()
    toolchain = (toolchain or default_toolchain()).lstrip("+")
    reason = unsupported_reason(
        check, probe=probe, platform=platform, machine=machine, toolchain=toolchain
    )
    if reason:
        return CheckPlan(check, reason, ())
    specs = RUNS_BY_CHECK[check]
    if check == "miri":
        steps = tuple(
            Step(spec.crate, spec.filter, spec.expected, _miri_argv(spec, toolchain), {})
            for spec in specs
        )
        return CheckPlan(check, None, steps)
    if check in SANITIZER_FLAGS:
        host = host_triple(probe, toolchain)
        if not host:
            return CheckPlan(
                check,
                f"{SANITIZER_LABELS[check]} is unsupported: could not read the host target triple",
                (),
            )
        flag = SANITIZER_FLAGS[check]
        steps = tuple(
            Step(
                spec.crate,
                spec.filter,
                spec.expected,
                _sanitizer_argv(spec, toolchain, host),
                {"RUSTFLAGS": f"-Zsanitizer={flag}"},
            )
            for spec in specs
        )
        return CheckPlan(check, None, steps)
    steps = tuple(
        Step(spec.crate, spec.filter, spec.expected, _concurrency_argv(spec), {})
        for spec in specs
    )
    return CheckPlan(check, None, steps, runs)


FUNCTION_RE = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(")


def test_function_names(crate, root=ROOT):
    """Function names defined anywhere in a crate (including its tests)."""
    names = set()
    crate_dir = Path(root) / "crates" / crate
    if not crate_dir.is_dir():
        return names
    for path in crate_dir.rglob("*.rs"):
        try:
            text = path.read_text(encoding="utf8", errors="replace")
        except OSError:
            continue
        names.update(FUNCTION_RE.findall(text))
    return names


def verify_test_definitions(checks=None, root=ROOT):
    """Reject a check configuration whose named tests are not defined in the repo."""
    checks = list(CHECK_ORDER if checks is None else checks)
    cache = {}
    missing = []
    for check in checks:
        for spec in RUNS_BY_CHECK[check]:
            names = cache.setdefault(spec.crate, test_function_names(spec.crate, root))
            for qualified in spec.expected:
                function = qualified.rsplit("::", 1)[-1]
                if function not in names:
                    missing.append(
                        f"{qualified} (check {check}: no `fn {function}` in crates/{spec.crate})"
                    )
    if missing:
        raise SafetyError(
            "configured test name(s) are not defined in the repository: " + "; ".join(missing)
        )


TEST_LINE_RE = re.compile(
    r"^test[ \t]+(\S+)[ \t]+\.\.\.[ \t]+(ok|FAILED|ignored)(?:[ \t]+.*)?$", re.MULTILINE
)
SUMMARY_RE = re.compile(
    r"^test result:[ \t]+(ok|FAILED)\.[ \t]+(\d+)[ \t]+passed;[ \t]+(\d+)[ \t]+failed;[ \t]+"
    r"(\d+)[ \t]+ignored;[ \t]+(\d+)[ \t]+measured;[ \t]+(\d+)[ \t]+filtered out",
    re.MULTILINE,
)


def _tail(text, lines=25):
    kept = text.splitlines()[-lines:]
    return "\n".join(kept)[-4000:]


def parse_libtest_output(expected, returncode, stdout, stderr=""):
    """Verify a libtest run passed exactly `expected` tests and nothing was skipped."""
    combined = "\n".join(part for part in (stdout, stderr) if part)
    if returncode != 0:
        raise SafetyError(f"command exited with {returncode}:\n{_tail(combined)}")
    summaries = SUMMARY_RE.findall(combined)
    if not summaries:
        raise SafetyError(
            "command exited 0 without a libtest result summary; no test pass can be trusted:\n"
            + _tail(combined)
        )
    passed = []
    failed = []
    ignored = []
    for name, status in TEST_LINE_RE.findall(combined):
        if status == "ok":
            passed.append(name)
        elif status == "FAILED":
            failed.append(name)
        else:
            ignored.append(name)
    if failed or ignored:
        raise SafetyError(
            "test(s) failed or were ignored: "
            + ", ".join(failed + ignored)
            + "\n"
            + _tail(combined)
        )
    summary_passed = sum(int(entry[1]) for entry in summaries)
    summary_failed = sum(int(entry[2]) for entry in summaries)
    summary_ignored = sum(int(entry[3]) for entry in summaries)
    if any(entry[0] != "ok" for entry in summaries) or summary_failed or summary_ignored:
        raise SafetyError(f"libtest summary reported failures/ignores:\n{_tail(combined)}")
    if summary_passed == 0 or not passed:
        raise SafetyError(
            "no tests ran (libtest reported 0 passed); refusing a silent no-test pass"
        )
    if summary_passed != len(passed):
        raise SafetyError(
            f"libtest summary says {summary_passed} passed but {len(passed)} test lines succeeded"
        )
    expected_set = set(expected)
    passed_set = set(passed)
    missing = sorted(expected_set - passed_set)
    if missing:
        raise SafetyError("expected test(s) did not run: " + ", ".join(missing))
    unexpected = sorted(passed_set - expected_set)
    if unexpected:
        raise SafetyError(
            "filter also ran unexpected test(s), keeping the check focused: "
            + ", ".join(unexpected)
        )
    if len(passed) != len(passed_set):
        raise SafetyError("duplicate test names in libtest output")
    return tuple(passed)


def verify_libtest_output(expected, result):
    return parse_libtest_output(expected, result.returncode, result.stdout, result.stderr)


def run_subprocess(argv, env, cwd=ROOT):
    try:
        result = subprocess.run(
            list(argv),
            cwd=str(cwd),
            env=env,
            capture_output=True,
            text=True,
            encoding="utf8",
            errors="replace",
        )
    except OSError as exc:
        return CommandResult(127, "", str(exc))
    return CommandResult(result.returncode, result.stdout or "", result.stderr or "")


def execute_step(step, *, runner=run_subprocess, cwd=ROOT):
    env = dict(os.environ)
    env.update(step.env)
    result = runner(step.argv, env, cwd)
    return verify_libtest_output(step.expected, result)


def main(
    argv=None,
    *,
    probe=None,
    runner=None,
    platform=None,
    machine=None,
    toolchain=None,
    environ=None,
    root=ROOT,
):
    parser = argparse.ArgumentParser(
        description="Focused opt-in Miri, sanitizer and concurrency checks.",
    )
    parser.add_argument(
        "--only",
        metavar="CHECKS",
        help="comma-separated checks: miri, asan, tsan, concurrency; alias: sanitizer",
    )
    parser.add_argument(
        "--list",
        action="store_true",
        help="show selected checks, exact tests and availability without running",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="show the commands that would run without running them",
    )
    parser.add_argument(
        "--runs",
        type=int,
        default=DEFAULT_RUNS,
        help=f"concurrency repetitions (default {DEFAULT_RUNS})",
    )
    parser.add_argument(
        "--toolchain",
        default=None,
        help="nightly toolchain for Miri and sanitizers (default OSU_SAFETY_TOOLCHAIN or nightly)",
    )
    args = parser.parse_args(argv)
    try:
        checks = parse_selection(args.only)
    except ValueError as exc:
        parser.error(str(exc))
    if args.runs < 1:
        parser.error("--runs must be positive")
    probe = probe or Probe()
    runner = runner or run_subprocess
    platform = platform if platform is not None else sys.platform
    machine = machine if machine is not None else platform_module.machine()
    toolchain = (toolchain or args.toolchain or default_toolchain(environ)).lstrip("+")

    try:
        verify_test_definitions(checks, root=root)
    except SafetyError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    plans = [
        build_plan(
            check,
            probe=probe,
            platform=platform,
            machine=machine,
            toolchain=toolchain,
            runs=args.runs,
        )
        for check in checks
    ]

    if args.list:
        for plan in plans:
            if plan.reason:
                print(f"{plan.name}: unsupported — {plan.reason}")
                continue
            count = sum(len(step.expected) for step in plan.steps)
            suffix = f", {plan.repetitions} runs" if plan.repetitions > 1 else ""
            print(
                f"{plan.name}: available — {count} test(s) in {len(plan.steps)} command(s){suffix}"
            )
            for step in plan.steps:
                print(f"  {step.crate} [{step.filter}]: {', '.join(step.expected)}")
                env_prefix = "".join(f"{key}={value} " for key, value in step.env.items())
                print(f"    {env_prefix}{' '.join(step.argv)}")
        return 0

    unsupported = [plan for plan in plans if plan.reason]
    runnable = [plan for plan in plans if not plan.reason]
    for plan in unsupported:
        print(f"note: {plan.reason}; {plan.name} not run", file=sys.stderr)
    if not runnable:
        print(
            "no runnable checks: every selected check is unsupported on this host; nothing was run"
        )
        return 1

    if args.dry_run:
        for plan in runnable:
            count = sum(len(step.expected) for step in plan.steps)
            print(
                f"{plan.name}: would run {count} test(s) in {len(plan.steps)} command(s)"
                + (f" x {plan.repetitions} runs" if plan.repetitions > 1 else "")
            )
            for step in plan.steps:
                env_prefix = "".join(f"{key}={value} " for key, value in step.env.items())
                print(f"  {env_prefix}{' '.join(step.argv)}")
        print("safety: dry run; nothing was run")
        return 0

    failures = 0
    for plan in runnable:
        try:
            for _ in range(plan.repetitions):
                for step in plan.steps:
                    print(f"+ {' '.join(step.argv)}", flush=True)
                    execute_step(step, runner=runner)
            count = sum(len(step.expected) for step in plan.steps)
            suffix = f" x {plan.repetitions} runs" if plan.repetitions > 1 else ""
            print(f"{plan.name}: ok — {count} test(s) passed{suffix}")
        except SafetyError as exc:
            failures += 1
            print(f"{plan.name}: FAIL — {exc}", file=sys.stderr)

    unsupported_names = ", ".join(plan.name for plan in unsupported)
    tail = (
        f" ({unsupported_names} unsupported on this host, not run)" if unsupported else ""
    )
    if failures:
        print(f"{failures} check(s) failed{tail}")
        return 1
    if unsupported:
        print(f"all runnable checks passed{tail}")
    else:
        print("all checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
