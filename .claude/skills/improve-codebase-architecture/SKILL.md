---
name: improve-codebase-architecture
description: Scan osu-rs code that is not a lazer port for deepening opportunities, show them as a visual HTML report, then grill through whichever one the user picks.
disable-model-invocation: true
---

# Improve codebase architecture

Find architectural friction and propose **deepening opportunities**: refactors that turn shallow modules into deep ones. The aim is testability, AI navigation and speed. A run ends with one chosen candidate and its decisions recorded. The refactor itself goes to a helper afterwards (`helper-loop`).

Call the Skill tool with "codebase-design" for the vocabulary (**module**, **interface**, **depth**, **seam**, **adapter**, **leverage**, **locality**) and its principles (the deletion test, "the interface is the test surface", "one adapter = hypothetical seam, two = real"). Use those terms exactly. Domain words come from `GLOSSARY.md`, `docs/ARCHITECTURE.md` and lazer's class names ("the player loader", "the gameplay clock").

## Rules for osu-rs

- **ADRs first.** Read every file in `docs/adr/`. ADR 0001 keeps ported code in lazer's shape, so reshaping it is never a candidate. A speed change inside ported code that keeps outputs and `// lazer:` markers is allowed.
- **Speed counts.** The target is 2 to 3x better than lazer (`docs/LAZER-PORT.md`). A candidate that adds an indirection, an allocation or dynamic dispatch on a per-frame or per-hit path says so on its card and loses strength.
- **Folder owners.** One helper owns one folder (AGENTS.md). A candidate that spans folders names each one.
- **Models.** Read-only sub-agents (the scan, design-it-twice drafts) run on Haiku 5.5 with the `Explore` type, per AGENTS.md.

## Steps

### 1. Explore

1. **Scope.** Take the user's direction if they named one. Otherwise rank hot spots by recent churn: `git log --since=<three weeks ago> --name-only --format= | grep '\.rs$'`, counted by folder, then by file, inside the folders ADR 0001 leaves open. Done when you have at most 15 files or modules, worst churn first.
2. **Scan.** Start one read-only sub-agent with a fresh context, the vocabulary and the scope list. Ask for at most 12 findings with `file:line` and no fixes:
   - Where does one concept need jumps through many small modules?
   - Which modules are shallow, with an interface nearly as complex as the implementation?
   - Where were pure functions pulled out for testing while the bugs live in how they are called (no locality)?
   - Where do modules leak across their seams: reaching into another module's fields, or relying on a call order nothing enforces?
   - Which parts have no tests, or can only be tested with a window open?
   - Which per-frame paths go through more layers than they need?
3. **Verify.** Open each cited `file:line` yourself and apply the deletion test. Drop what the code contradicts. Done when each surviving finding has a verdict and a proof level (PROVEN, STRONG, LEAD).

### 2. Report

Build the page from [HTML-REPORT.md](HTML-REPORT.md). Write it to the scratchpad directory as `architecture-review-<yyyymmdd-hhmm>.html`, show it with `html_preview` and then `html_render`, and give the user its absolute path. Pin Mermaid to an exact version (`mermaid@11.4.1`).

Each candidate card has the fields HTML-REPORT.md lists (files, problem, solution, benefits in locality and leverage, before and after diagrams, a `Strong`, `Worth exploring` or `Speculative` badge), plus:
- **Owners:** the folder of each file.
- **Speed:** the effect on per-frame or per-hit paths (none, better or worse) and why.

Leave interfaces out of the cards. End with **Top recommendation**. A candidate that contradicts an ADR appears only when the friction justifies reopening it, inside a warning box.

Then ask: "Which of these would you like to explore?"

### 3. Grill the chosen candidate

Call the Skill tool with "grilling" and with "domain-modeling". Walk the design tree with the user: constraints (speed, folder owners, ADRs), what sits behind the seam, the shape of the deepened module, which tests survive and which are new, and the order of helper steps.

Record decisions as they settle:
- **A deepened module named after a term not in `GLOSSARY.md`:** add the term (create the file at the repo root when needed).
- **A fuzzy term made sharp:** update `GLOSSARY.md` there and then.
- **The user rejects the candidate for a reason a future review would need:** offer an ADR: "Want me to record this as an ADR so future reviews don't suggest it again?"
- **Alternative interfaces worth comparing:** use the design-it-twice pattern from "codebase-design".

Done when the frontier is empty and the user confirms the plan: interface, tests, folders and helper steps. Then follow CLAUDE.md's keep-going rule: start the helper, or list what blocks it under "Blocked on me".

<!-- Adapted from github.com/mattpocock/skills (MIT), 2026-12-07. -->
