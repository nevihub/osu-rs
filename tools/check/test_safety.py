"""Tests for selection, preflight, command plans and silent-no-test rejection in safety.py.

Run: python3 -I tools/check/test_safety.py
No cargo command or build is run: toolchain probes and test runners are faked.
"""
import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import safety  # noqa: E402


def result(returncode=0, stdout="", stderr=""):
    return safety.CommandResult(returncode, stdout, stderr)


class FakeProbe:
    """Answers prefix-matched toolchain probes and records every command."""

    def __init__(self, rules=()):
        self.rules = [(tuple(prefix), answer) for prefix, answer in rules]
        self.seen = []

    def run(self, argv):
        argv = list(argv)
        self.seen.append(argv)
        for prefix, answer in self.rules:
            if tuple(argv[: len(prefix)]) == prefix:
                return answer
        return result(127, "", "unexpected command: " + " ".join(argv))


def miri_probe(*, miri_ok=True, components="rust-src\nmiri\n", toolchain="nightly"):
    rules = [
        (
            ("rustup", "toolchain", "list"),
            result(0, f"{toolchain}-x86_64-unknown-linux-gnu (default)\n"),
        ),
        (
            ("cargo", f"+{toolchain}", "miri", "--version"),
            result(0, "cargo-miri 0.1.100\n") if miri_ok else result(1, "", "miri failed"),
        ),
    ]
    if components is not None:
        rules.append((("rustup", "component", "list"), result(0, components)))
    return FakeProbe(rules)


def sanitizer_probe(
    check,
    *,
    nightly=True,
    components="rust-src\n",
    host="x86_64-unknown-linux-gnu",
    accepts_flag=True,
    toolchain="nightly",
):
    flag = safety.SANITIZER_FLAGS[check]
    rules = [
        (
            ("rustup", "toolchain", "list"),
            result(
                0,
                (f"{toolchain}-x86_64-unknown-linux-gnu\n" if nightly else "stable-x86_64-unknown-linux-gnu\n"),
            ),
        ),
        (
            ("rustc", f"+{toolchain}", "--version"),
            result(0, "rustc 1.100.0-nightly\n") if nightly else result(1, "", "toolchain not installed"),
        ),
        (
            ("rustc", f"+{toolchain}", "-vV"),
            result(0, f"rustc 1.100.0-nightly\nhost: {host}\n"),
        ),
        (
            ("rustc", f"+{toolchain}", f"-Zsanitizer={flag}"),
            result(0, "/sysroot\n") if accepts_flag else result(1, "", "error: sanitizer unsupported"),
        ),
    ]
    if components is not None:
        rules.append((("rustup", "component", "list"), result(0, components)))
    return FakeProbe(rules)


def cargo_probe(*, cargo_ok=True):
    return FakeProbe(
        [
            (
                ("cargo", "--version"),
                result(0, "cargo 1.100.1\n") if cargo_ok else result(127, "", "cargo: not found"),
            )
        ]
    )


def libtest_ok(names):
    lines = ["running %d tests" % len(names)]
    lines.extend(f"test {name} ... ok" for name in names)
    lines.append(
        f"test result: ok. {len(names)} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; "
        "finished in 0.00s"
    )
    return result(0, "\n".join(lines), "")


def expected_for_argv(argv):
    argv = list(argv)
    if "--lib" not in argv:
        return None
    index = argv.index("--lib")
    if index + 1 >= len(argv):
        return None
    filt = argv[index + 1]
    for specs in safety.RUNS_BY_CHECK.values():
        for spec in specs:
            if spec.filter == filt:
                return spec.expected
    return None


class FakeRunner:
    def __init__(self, answer=None):
        self.calls = []
        self.answer = answer

    def __call__(self, argv, env, cwd):
        self.calls.append((list(argv), dict(env), cwd))
        if self.answer is not None:
            return self.answer
        expected = expected_for_argv(argv)
        if expected is None:
            return result(1, "", "unexpected command: " + " ".join(argv))
        return libtest_ok(expected)


class Selection(unittest.TestCase):
    def test_default_selects_every_check_in_canonical_order(self):
        self.assertEqual(safety.parse_selection(None), list(safety.CHECK_ORDER))
        self.assertEqual(safety.parse_selection("all"), list(safety.CHECK_ORDER))

    def test_sanitizer_alias_expands_and_duplicates_are_dropped(self):
        self.assertEqual(
            safety.parse_selection(" sanitizer , miri , miri "),
            ["miri", "asan", "tsan"],
        )
        self.assertEqual(safety.parse_selection("concurrency"), ["concurrency"])

    def test_unknown_or_empty_selection_is_an_error(self):
        with self.assertRaisesRegex(ValueError, "unknown check"):
            safety.parse_selection("bogus")
        with self.assertRaisesRegex(ValueError, "unknown check"):
            safety.parse_selection("miri,sanitise")
        with self.assertRaisesRegex(ValueError, "no checks selected"):
            safety.parse_selection(",")

    def test_toolchain_environment_override_is_normalized(self):
        self.assertEqual(
            safety.default_toolchain({"OSU_SAFETY_TOOLCHAIN": "+nightly-2026-12-01"}),
            "nightly-2026-12-01",
        )
        self.assertEqual(safety.default_toolchain({}), "nightly")


class Preflight(unittest.TestCase):
    def test_miri_supported_with_miri_and_rust_src(self):
        self.assertIsNone(
            safety.unsupported_reason(
                "miri", probe=miri_probe(), platform="linux", machine="x86_64", toolchain="nightly"
            )
        )
        # A target-suffixed rust-src component name also counts.
        self.assertIsNone(
            safety.unsupported_reason(
                "miri",
                probe=miri_probe(components="miri\nrust-src-x86_64-unknown-linux-gnu\n"),
                platform="linux",
                machine="x86_64",
                toolchain="nightly",
            )
        )

    def test_miri_missing_toolchain_is_explicitly_unsupported(self):
        why = safety.unsupported_reason(
            "miri", probe=miri_probe(miri_ok=False), platform="linux", machine="x86_64", toolchain="nightly"
        )
        self.assertTrue(why)
        self.assertIn("unsupported", why)
        self.assertIn("Miri", why)
        self.assertIn("miri", why)

    def test_missing_nightly_toolchain_is_reported_without_running_it(self):
        probe = FakeProbe(
            [(("rustup", "toolchain", "list"), result(0, "stable-x86_64-unknown-linux-gnu\n"))]
        )
        for check in ("miri", "asan", "tsan"):
            why = safety.unsupported_reason(
                check, probe=probe, platform="linux", machine="x86_64", toolchain="nightly"
            )
            self.assertIn("unsupported", why)
            self.assertIn("not installed", why)
        self.assertTrue(probe.seen)
        self.assertTrue(all("+nightly" not in " ".join(cmd) for cmd in probe.seen))

    def test_dated_nightly_does_not_satisfy_the_plain_nightly_channel(self):
        self.assertFalse(
            safety._toolchain_installed(
                {"nightly-2026-12-01-x86_64-unknown-linux-gnu"}, "nightly"
            )
        )
        self.assertTrue(
            safety._toolchain_installed(
                {"nightly-2026-12-01-x86_64-unknown-linux-gnu"}, "nightly-2026-12-01"
            )
        )
        self.assertTrue(
            safety._toolchain_installed({"nightly-x86_64-unknown-linux-gnu"}, "nightly")
        )

    def test_miri_missing_component_is_explicitly_unsupported(self):
        why = safety.unsupported_reason(
            "miri",
            probe=miri_probe(components="rust-src\n"),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertIn("unsupported", why)
        self.assertIn("miri component", why)

        why = safety.unsupported_reason(
            "miri",
            probe=miri_probe(components="miri\nrustc-x86_64-unknown-linux-gnu\n"),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertTrue(why)
        self.assertIn("unsupported", why)
        self.assertIn("rust-src", why)

        probe = miri_probe(components="rust-src\n")
        why = safety.unsupported_reason(
            "miri", probe=probe, platform="linux", machine="x86_64", toolchain="nightly"
        )
        # Preflight must not even ask cargo to run the miri subcommand without the component.
        self.assertNotIn(
            ["cargo", "+nightly", "miri", "--version"],
            probe.seen,
        )
        self.assertTrue(why)

    def test_sanitizers_supported_on_linux_with_nightly_rust_src_and_host_target(self):
        for check in ("asan", "tsan"):
            self.assertIsNone(
                safety.unsupported_reason(
                    check,
                    probe=sanitizer_probe(check),
                    platform="linux",
                    machine="x86_64",
                    toolchain="nightly",
                )
            )
        self.assertIsNone(
            safety.unsupported_reason(
                "asan",
                probe=sanitizer_probe("asan", host="aarch64-unknown-linux-gnu"),
                platform="linux",
                machine="aarch64",
                toolchain="nightly",
            )
        )

    def test_sanitizers_report_platform_and_arch_unsupported(self):
        for platform, machine in (("darwin", "arm64"), ("win32", "x86_64"), ("linux", "riscv64")):
            for check in ("asan", "tsan"):
                probe = FakeProbe()
                why = safety.unsupported_reason(
                    check, probe=probe, platform=platform, machine=machine, toolchain="nightly"
                )
                self.assertTrue(why)
                self.assertIn("unsupported", why)
                self.assertIn(safety.SANITIZER_LABELS[check], why)
                self.assertEqual(probe.seen, [])

    def test_sanitizers_report_missing_nightly_and_rust_src(self):
        why = safety.unsupported_reason(
            "asan",
            probe=sanitizer_probe("asan", nightly=False),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertIn("unsupported", why)
        self.assertIn("nightly", why)
        self.assertIn("not installed", why)

        why = safety.unsupported_reason(
            "tsan",
            probe=sanitizer_probe("tsan", components="rustc-x86_64-unknown-linux-gnu\n"),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertIn("unsupported", why)
        self.assertIn("rust-src", why)

    def test_sanitizers_report_unsupported_host_triple_or_flag(self):
        why = safety.unsupported_reason(
            "asan",
            probe=sanitizer_probe("asan", host="x86_64-pc-windows-msvc"),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertIn("unsupported", why)
        self.assertIn("x86_64-pc-windows-msvc", why)

        why = safety.unsupported_reason(
            "tsan",
            probe=sanitizer_probe("tsan", accepts_flag=False),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertIn("unsupported", why)
        self.assertIn("-Zsanitizer=thread", why)

    def test_concurrency_supported_with_cargo_and_reports_missing_cargo(self):
        self.assertIsNone(safety.unsupported_reason("concurrency", probe=cargo_probe()))
        why = safety.unsupported_reason("concurrency", probe=cargo_probe(cargo_ok=False))
        self.assertIn("unsupported", why)
        self.assertIn("cargo", why)

    def test_preflight_and_runnable_checks_filter_unsupported(self):
        probe = FakeProbe(
            [
                (("cargo", "+nightly", "miri", "--version"), result(1, "", "no miri")),
                (("cargo", "--version"), result(0, "cargo 1.100.1\n")),
            ]
        )
        checks = ("miri", "asan", "tsan", "concurrency")
        reasons = safety.preflight(
            checks, probe=probe, platform="darwin", machine="arm64", toolchain="nightly"
        )
        self.assertEqual(set(reasons), set(checks))
        self.assertTrue(all(reasons[c] for c in ("miri", "asan", "tsan")))
        self.assertIsNone(reasons["concurrency"])
        self.assertEqual(
            safety.runnable_checks(
                checks, probe=probe, platform="darwin", machine="arm64", toolchain="nightly"
            ),
            ["concurrency"],
        )


class CommandSelection(unittest.TestCase):
    def test_miri_commands_name_exact_tests_and_run_one_test_thread(self):
        plan = safety.build_plan(
            "miri",
            probe=miri_probe(),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertIsNone(plan.reason)
        self.assertEqual(plan.repetitions, 1)
        self.assertEqual(
            [(step.crate, step.filter, step.expected) for step in plan.steps],
            [(spec.crate, spec.filter, spec.expected) for spec in safety.MIRI_RUNS],
        )
        for step in plan.steps:
            self.assertEqual(step.argv[:5], ("cargo", "+nightly", "miri", "test", "-p"))
            self.assertIn("--lib", step.argv)
            self.assertIn("--test-threads=1", step.argv)
            self.assertEqual(step.env, {})
        core = plan.steps[0]
        self.assertEqual(core.crate, "osu-core")
        self.assertEqual(core.filter, "text::tests::")
        self.assertEqual(core.expected, safety.TEXT_TESTS)
        self.assertIn("text::tests::threads_share_a_text_and_the_last_one_frees_it", core.expected)
        self.assertIn(
            "voices::tests::trigger_queue_small_concurrent_wrap_preserves_every_trigger",
            plan.steps[2].expected,
        )

    def test_sanitizer_commands_use_nightly_build_std_target_and_sanitizer_flag(self):
        host = "x86_64-unknown-linux-gnu"
        for check, flag in (("asan", "address"), ("tsan", "thread")):
            plan = safety.build_plan(
                check,
                probe=sanitizer_probe(check, host=host),
                platform="linux",
                machine="x86_64",
                toolchain="nightly",
            )
            self.assertIsNone(plan.reason)
            self.assertEqual(
                [(step.crate, step.filter, step.expected) for step in plan.steps],
                [(spec.crate, spec.filter, spec.expected) for spec in safety.RUNS_BY_CHECK[check]],
            )
            for step in plan.steps:
                self.assertEqual(step.argv[:2], ("cargo", "+nightly"))
                self.assertIn("-Zbuild-std", step.argv)
                target = step.argv.index("--target")
                self.assertEqual(step.argv[target + 1], host)
                self.assertIn("--lib", step.argv)
                self.assertIn("--test-threads=1", step.argv)
                self.assertEqual(step.env, {"RUSTFLAGS": f"-Zsanitizer={flag}"})

    def test_unsupported_sanitizer_plan_names_reason_and_has_no_steps(self):
        plan = safety.build_plan(
            "tsan",
            probe=sanitizer_probe("tsan", accepts_flag=False),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertTrue(plan.reason)
        self.assertIn("unsupported", plan.reason)
        self.assertEqual(plan.steps, ())

    def test_concurrency_commands_use_current_toolchain_and_repeat(self):
        plan = safety.build_plan(
            "concurrency",
            probe=cargo_probe(),
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
            runs=5,
        )
        self.assertIsNone(plan.reason)
        self.assertEqual(plan.repetitions, 5)
        self.assertEqual(
            [(step.crate, step.filter, step.expected) for step in plan.steps],
            [(spec.crate, spec.filter, spec.expected) for spec in safety.CONCURRENCY_RUNS],
        )
        queue = [step for step in plan.steps if "trigger_queue_" in step.filter][0]
        self.assertEqual(queue.argv[:2], ("cargo", "test"))
        self.assertNotIn("+nightly", queue.argv)
        self.assertNotIn("-Zbuild-std", queue.argv)
        self.assertEqual(queue.env, {})
        self.assertIn("--test-threads=1", queue.argv)
        self.assertEqual(
            queue.expected,
            (
                "voices::tests::trigger_queue_is_fifo_and_bounded",
                "voices::tests::trigger_queue_survives_many_producers",
                "voices::tests::trigger_queue_small_concurrent_wrap_preserves_every_trigger",
                "voices::tests::trigger_queue_many_producers_and_consumers_keep_each_producers_order",
            ),
        )
        with self.assertRaisesRegex(ValueError, "runs must be positive"):
            safety.build_plan("concurrency", probe=cargo_probe(), runs=0)

    def test_configured_test_names_are_real_definitions_in_the_repository(self):
        safety.verify_test_definitions()
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(safety.SafetyError, "not defined"):
                safety.verify_test_definitions(["miri"], root=Path(tmp))


class OutputVerification(unittest.TestCase):
    def test_exact_expected_tests_pass(self):
        names = ("mod::tests::one", "mod::tests::two")
        passed = safety.verify_libtest_output(names, libtest_ok(names))
        self.assertEqual(set(passed), set(names))

    def test_zero_tests_with_exit_zero_is_rejected(self):
        text = (
            "running 0 tests\n\n"
            "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 12 filtered out; finished in 0.00s\n"
        )
        with self.assertRaisesRegex(safety.SafetyError, "no tests ran"):
            safety.verify_libtest_output(("mod::tests::one",), result(0, text, ""))

    def test_missing_summary_is_rejected(self):
        with self.assertRaisesRegex(safety.SafetyError, "without a libtest result summary"):
            safety.verify_libtest_output(
                ("mod::tests::one",), result(0, "test mod::tests::one ... ok\n", "")
            )

    def test_nonzero_exit_is_rejected_even_with_ok_lines(self):
        with self.assertRaisesRegex(safety.SafetyError, "exited with 101"):
            safety.verify_libtest_output(("mod::tests::one",), result(101, *self._ok_parts(("mod::tests::one",))))

    @staticmethod
    def _ok_parts(names):
        out = libtest_ok(names)
        return out.stdout, out.stderr

    def test_failed_or_ignored_test_is_rejected(self):
        good = libtest_ok(("mod::tests::one",)).stdout
        for status, summary_word in (("FAILED", "FAILED"), ("ignored", "ok")):
            text = good.replace("test mod::tests::one ... ok", f"test mod::tests::one ... {status}")
            if summary_word == "FAILED":
                text = text.replace("0 failed", "1 failed").replace("1 passed", "0 passed")
            else:
                text = text.replace("0 ignored", "1 ignored").replace("1 passed", "0 passed")
            text = text.replace("test result: ok.", f"test result: {summary_word}.")
            with self.assertRaisesRegex(safety.SafetyError, "failed or were ignored"):
                safety.verify_libtest_output(("mod::tests::one",), result(0, text, ""))

    def test_missing_named_test_is_rejected(self):
        with self.assertRaisesRegex(safety.SafetyError, "expected test\\(s\\) did not run"):
            safety.verify_libtest_output(
                ("mod::tests::one", "mod::tests::two"), libtest_ok(("mod::tests::one",))
            )

    def test_extra_unexpected_test_is_rejected(self):
        with self.assertRaisesRegex(safety.SafetyError, "unexpected test"):
            safety.verify_libtest_output(
                ("mod::tests::one",), libtest_ok(("mod::tests::one", "mod::tests::stowaway"))
            )

    def test_summary_count_mismatch_is_rejected(self):
        text = (
            "running 1 test\n"
            "test mod::tests::one ... ok\n"
            "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"
        )
        with self.assertRaisesRegex(safety.SafetyError, "summary says 2 passed"):
            safety.verify_libtest_output(("mod::tests::one",), result(0, text, ""))


class MainBehaviour(unittest.TestCase):
    def run_main(self, args, **kwargs):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = safety.main(args, **kwargs)
        return code, out.getvalue(), err.getvalue()

    def test_all_selected_unsupported_exits_one_and_runs_nothing(self):
        runner = FakeRunner()
        code, out, err = self.run_main(
            ["--only", "miri"],
            probe=miri_probe(miri_ok=False),
            runner=runner,
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertEqual(code, 1)
        self.assertEqual(runner.calls, [])
        self.assertIn("unsupported", err)
        self.assertIn("not run", err)
        self.assertIn("nothing was run", out)

    def test_full_run_reports_unsupported_and_passes_runnable_concurrency(self):
        probe = FakeProbe(
            [
                (("cargo", "+nightly", "miri", "--version"), result(1, "", "no miri")),
                (("cargo", "--version"), result(0, "cargo 1.100.1\n")),
            ]
        )
        runner = FakeRunner()
        code, out, err = self.run_main(
            ["--runs", "2"],
            probe=probe,
            runner=runner,
            platform="darwin",
            machine="arm64",
            toolchain="nightly",
        )
        self.assertEqual(code, 0)
        self.assertEqual(len(runner.calls), len(safety.CONCURRENCY_RUNS) * 2)
        self.assertIn("concurrency: ok", out)
        self.assertIn("8 test(s) passed x 2 runs", out)
        self.assertIn("miri not run", err)
        self.assertIn("asan not run", err)
        self.assertIn("tsan not run", err)
        self.assertIn("miri, asan, tsan unsupported on this host, not run", out)

    def test_no_test_pass_from_runner_fails_the_check(self):
        zero = (
            "running 0 tests\n\n"
            "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 0.00s\n"
        )
        runner = FakeRunner(result(0, zero, ""))
        code, _out, err = self.run_main(
            ["--only", "concurrency"],
            probe=cargo_probe(),
            runner=runner,
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertEqual(code, 1)
        self.assertEqual(len(runner.calls), 1)
        self.assertIn("FAIL", err)
        self.assertIn("no tests ran", err)

    def test_concurrency_dry_run_prints_commands_and_runs_nothing(self):
        runner = FakeRunner()
        code, out, _err = self.run_main(
            ["--only", "concurrency", "--dry-run"],
            probe=cargo_probe(),
            runner=runner,
            platform="linux",
            machine="x86_64",
            toolchain="nightly",
        )
        self.assertEqual(code, 0)
        self.assertEqual(runner.calls, [])
        self.assertIn(
            "cargo test -p osu-audio --lib voices::tests::trigger_queue_ -- --test-threads=1",
            out,
        )
        self.assertIn("safety: dry run; nothing was run", out)

    def test_list_shows_exact_tests_and_availability_without_running(self):
        probe = FakeProbe(
            [
                (("cargo", "+nightly", "miri", "--version"), result(1, "", "no miri")),
                (("cargo", "--version"), result(0, "cargo 1.100.1\n")),
            ]
        )
        runner = FakeRunner()
        code, out, _err = self.run_main(
            ["--list"],
            probe=probe,
            runner=runner,
            platform="darwin",
            machine="arm64",
            toolchain="nightly",
        )
        self.assertEqual(code, 0)
        self.assertEqual(runner.calls, [])
        self.assertIn("miri: unsupported", out)
        self.assertIn("asan: unsupported", out)
        self.assertIn("concurrency: available", out)
        self.assertIn(
            "voices::tests::trigger_queue_small_concurrent_wrap_preserves_every_trigger", out
        )

    def test_bad_selection_and_runs_exit_through_argparse(self):
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as cm:
                safety.main(["--only", "bogus"], probe=cargo_probe(), runner=FakeRunner())
        self.assertEqual(cm.exception.code, 2)
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as cm:
                safety.main(["--runs", "0", "--only", "concurrency"], probe=cargo_probe(), runner=FakeRunner())
        self.assertEqual(cm.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
