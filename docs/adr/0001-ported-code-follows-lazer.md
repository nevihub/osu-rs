# ADR 0001: ported code keeps lazer's structure

Status: accepted, 2026-12-07.

## Decision

Code ported from lazer or osu-framework keeps lazer's split into classes, methods and files. Each piece carries its `// lazer: <file> <Class.Method>` marker. Architecture reviews do not propose reshaping it.

This covers `crates/osu-lazer`, `crates/osu-ui`, `crates/osu-judge`, the ported parts of `crates/osu-core` and `crates/osu-pp`, and any other code with a `// lazer:` marker.

## Why

- Every ported line can be checked against its lazer source by its marker. A reshaped module loses that link, and a review of the port has to work out the mapping again.
- When lazer changes upstream, the diff applies to the matching Rust file. A different shape turns each upstream change into a fresh port.
- Oracle tests compare the ported code's output to lazer's. They pass today because the order of operations matches lazer's, down to `f32` and `f64` rounding. A refactor that reorders the maths can break that.

## What stays open

- Code with no lazer original: `crates/osu-app` (joining rules, sound and drawing, the window, the practice tools), `crates/osu-render`, `crates/osu-audio`, `crates/osu-library`, `crates/osu-skin`, `crates/osu-update`, `crates/osu-stretch`, `crates/osu-menu`, and the test helpers.
- A speed change inside ported code that keeps its outputs and its markers, such as caching, an early exit or fewer allocations. The oracle tests must still pass.

## Revisit when

A lazer class turns out to be impossible to port in its own shape (for example, it depends on C# runtime behaviour that Rust can't express). Record that case as a new ADR rather than reshaping silently.
