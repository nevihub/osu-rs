---
name: improve-codebase-architecture
description: Scan osu-rs code that is not a lazer port for deepening opportunities, show them as a visual HTML report, then question the user through whichever one they pick.
disable-model-invocation: true
---

# Improve codebase architecture

Find architectural friction and propose **deepening opportunities**: refactors that turn shallow modules into deep ones. The aim is testability, AI navigation and speed. A run ends with one chosen candidate and its decisions recorded. The refactor itself goes to a helper afterwards (`helper-loop`).

## Vocabulary

Use these terms exactly, in the report and in the conversation. Avoid "component", "service", "API" and "boundary".

- **Module:** a unit with an interface and a body: a crate, a Rust module, a type with its methods.
- **Interface:** everything a caller must know to use the module: signatures, invariants, call order, errors, the `Scene` it writes.
- **Depth:** how much behaviour sits behind how little interface. A deep module has a small interface over a large body. A shallow module has an interface nearly as large as its body.
- **Seam:** a place where behaviour can be swapped without editing callers, such as a trait, a function pointer or a fake device. One adapter makes a hypothetical seam; two adapters (a real one and a test fake, for example) make a real seam.
- **Adapter:** one implementation behind a seam.
- **Leverage:** how many callers or future changes benefit from one module being deep.
- **Locality:** how much of a concept you can understand and change in one place.
- **Deletion test:** imagine deleting the module and inlining it into its callers. If that would concentrate complexity, the module is too shallow to earn its interface. If it would spread complexity across callers, the module earns its place.
- **The interface is the test surface:** tests drive a module through its interface. A pure function pulled out only for testing, while the bugs live in how it is called, has no locality.

## Rules for osu-rs

- **ADRs come first.** Read every file in `docs/adr/`. ADR 0001 keeps ported code in lazer's shape: reshaping it is not a candidate. A speed change inside ported code that keeps outputs and `// lazer:` markers is allowed.
- **Speed counts.** The target is 2 to 3x better than lazer (`docs/LAZER-PORT.md`). A candidate that adds an indirection, an allocation or dynamic dispatch on a per-frame or per-hit path costs points; say so on its card.
- **Folder owners.** A candidate that spans folders names each folder, since one helper owns one folder (AGENTS.md).
- **Domain words** come from `docs/GLOSSARY.md` (create it when the first term is needed), `docs/ARCHITECTURE.md` and lazer's class names: "the player loader", "the HUD", "the gameplay clock", never an invented name.

## Steps

### 1. Explore

1. **Scope.** Take the user's direction if they named one. Otherwise rank hot spots by recent churn: `git log --since=<three weeks ago> --name-only --format= | grep '\.rs$'`, counted by folder and then by file, inside the folders ADR 0001 leaves open. Done when you have a list of at most 15 files or modules to look at, worst churn first.
2. **Scan.** Start one read-only helper (Agent tool, Haiku 5.5, `Explore` type, foreground) with the vocabulary above, the scope list and these questions. Ask it for findings with `file:line`, at most 12, and no fixes.
   - Where does one concept need jumps through many small modules?
   - Which modules are shallow, with an interface nearly as complex as the body?
   - Where do modules leak across their seams: reaching into another module's fields, or depending on a call order nobody enforces?
   - Which parts have no tests, or can only be tested by opening a window?
   - Which per-frame paths go through more layers than they need?
3. **Verify.** Open each cited `file:line` yourself. Apply the deletion test. Drop what the code contradicts. Done when each surviving finding has a verdict and its proof level (PROVEN, STRONG, LEAD).

### 2. Report

Write one self-contained HTML file to the scratchpad directory: `architecture-review-<yyyymmdd-hhmm>.html`. Show it with `html_preview` and then `html_render`, and give the user its absolute path. Load Tailwind from `https://cdn.tailwindcss.com` and Mermaid from `https://cdn.jsdelivr.net/npm/mermaid@11.4.1/dist/mermaid.min.js`. Use Mermaid for call graphs and sequences. Use hand-drawn divs or SVG for depth (interface width over body height).

Give each candidate one card with:
- **Files:** the files and modules involved, with their folder owner.
- **Problem:** why the current structure causes friction, with `file:line`.
- **Solution:** in plain words, what would change. Leave interfaces out; that comes in step 3.
- **Benefits:** in terms of locality and leverage, and which tests would get simpler or become possible.
- **Speed:** the effect on per-frame or per-hit paths: none, better or worse, and why.
- **Before and after:** two diagrams side by side.
- **Strength:** a badge reading `Strong`, `Worth exploring` or `Speculative`.

End with **Top recommendation**: which candidate to do first and why. Mark a candidate that contradicts an ADR with a warning box, and include it only when the friction justifies reopening that ADR.

Then ask the user, with `AskUserQuestion`: "Which of these would you like to explore?" List the candidates as options.

### 3. Question the chosen candidate

Ask one question at a time with `AskUserQuestion`, each with your recommended answer first. Walk the decision tree in this order: constraints (speed, folder owners, ADRs), what moves behind the seam, the deepened module's interface, which tests survive and which are new, and the order of the helper steps. Stop when every branch has an answer.

Record decisions as they settle:
- **A new name for a deepened module:** add it to `docs/GLOSSARY.md` with a one-line definition.
- **A fuzzy term made sharp:** update `docs/GLOSSARY.md` there and then.
- **The user rejects the candidate for a reason a future review would need:** offer an ADR: "Want me to record this as an ADR so future reviews don't suggest it again?" Skip passing reasons ("not now") and obvious ones.
- **Two interface shapes worth comparing:** start two read-only helpers (Haiku 5.5) in parallel, each drafting one shape against the same callers, and compare their drafts on locality, leverage and speed.

Done when the chosen candidate has a written plan: interface, tests, folders and helper steps. Put it under "Blocked on me" or start the helper, following CLAUDE.md's keep-going rule.
