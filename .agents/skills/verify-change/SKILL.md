---
name: verify-change
description: Run a local verification profile, diagnose failures and recheck repairs in T3. Use when asked to verify a change or run a repair loop. For a read-only review, report findings without editing.
---

# Verify a change

From the project root, inspect the trusted check profile and identify what behavior the request needs to prove. In osu-rs run
`python -I tools/verify/verify.py feedback tools/verify/quick.json`.
On Unix use python3. Other projects need their own profile as described in tools/verify/README.md.

For changes to Vec2::distance or requests to assess mutation coverage, read the mutation
section of tools/verify/README.md. For distance run
`python -I tools/verify/verify.py feedback tools/verify/mutation.json` with a working
native Rust toolchain. Inspect survivors and add a behavior test that distinguishes
the mutant from the original. Recheck the same selection. Report the scope and any
equivalent mutants separately. Keep the required crate and oracle checks.

1. Read the failing check, diagnostic and report. Distinguish a code defect from unavailable tools or inputs. Never lower thresholds, change expected outputs or remove tests to pass.
2. For an authorized fix, reproduce the failure. Add a focused regression case when practical, confirm it fails before the fix, then repair the cause. Repeat the focused check and run the same profile again.
3. If the same failure persists after two attempts, stop repeating the same fix. Investigate a different cause or report the concrete blocker. Preserve the failed attempts.
4. Run the project-required tests for the affected behavior. In osu-rs follow docs/QUALITY.md and AGENTS.md, including the independent review and staged merge gate. Never infer gameplay, speed or merge readiness from the quick profile.
5. Report the checks run, remaining gaps and evidence directory. After further edits rerun affected checks. A missing report, stale snapshot or nonzero exit cannot establish a pass.
