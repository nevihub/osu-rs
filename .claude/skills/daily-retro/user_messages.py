"""Prints the user's own messages to osu-rs sessions since a date, for the daily retro.

    python -I .claude/skills/daily-retro/user_messages.py 2026-12-07

Reads the Claude Code session logs on this PC (local only; nothing is sent anywhere). Skips system notifications, tool
results and skill text; for a message that quotes an earlier reply, prints the user's comment on the quote, not the quote.
"""
import json
import re
import sys
from datetime import datetime, timezone
from pathlib import Path

PROJECTS = Path.home() / ".claude" / "projects"
# Every osu-rs session folder: the main checkout, T3 worktrees (`...-t3-worktrees-osu-rs-...`), and on the Mac
# `-Users-nevi-osu-rs` and the `~/wt/<name>` worktrees. 2026-12-15: reading only the main checkout's folder found
# 0 messages on a 28-commit day, because the work ran in worktree and Mac sessions.
LOGS = [d for d in PROJECTS.glob("*") if d.is_dir() and ("osu-rs" in d.name or d.name.startswith("-Users-nevi-wt-"))]


def texts(content):
    if isinstance(content, str):
        yield content
    elif isinstance(content, list):
        for part in content:
            if isinstance(part, dict) and part.get("type") == "text":
                yield part.get("text", "")


MACHINE = (
    "The user linked ", "Linking ", "Note: the T3 server restarted", "You are in a side chat",
    "Note: Stop on this thread", "Context handoff (", "[T3 Code: ",
)

MID_TASK = re.compile(r"The user sent a new message while you were working:\s*(.*?)\s*This is how Claude Code surfaces", re.S)


def all_strings(v):
    """Every string inside a decoded JSON value, joined."""
    if isinstance(v, str):
        return v
    if isinstance(v, dict):
        return "\n".join(all_strings(x) for x in v.values())
    if isinstance(v, list):
        return "\n".join(all_strings(x) for x in v)
    return ""


def own_words(text):
    """The user's words in one message, or None for machine-made messages."""
    t = text.replace("\\n", "\n").strip()
    if not t or t.startswith("<") or "SYSTEM NOTIFICATION" in t or t.startswith("Base directory for this skill"):
        return None
    if t.startswith("Goal check-in") or t.startswith("Delegated task") or t.startswith("This session is being continued"):
        return None
    # T3 Code notes and agent-to-agent briefs are not the user's words
    if not re.search(r"[A-Za-z]", t) or t.startswith(MACHINE) or "sent this message, not the user." in t[:200] or t.startswith("[Request interrupted"):
        return None
    # attachment and thread context blocks T3 Code appends after the user's words
    t = re.sub(r"<t3_context.*?(</t3_context>|$)", "", t, flags=re.S)
    t = re.sub(r"\[Attached (image|file) [^\]]*\]", "", t).strip()
    if not t:
        return None
    comments = re.findall(r'"comment":\s*"((?:[^"\\]|\\.)*)"', t)
    head = re.sub(r"<assistant_citations>.*?</assistant_citations>", "", t, flags=re.S)
    head = re.sub(r"\[assistant-quote-\d+\]", "", head).strip()
    parts = [p for p in [head] + [json.loads(f'"{c}"') for c in comments] if p]
    return " | ".join(parts) if parts else None


def main():
    since = datetime.fromisoformat(sys.argv[1] if len(sys.argv) > 1 else "1970-01-01").replace(tzinfo=timezone.utc)
    rows = []
    for f in (f for d in LOGS for f in d.glob("*.jsonl")):
        if datetime.fromtimestamp(f.stat().st_mtime, timezone.utc) < since:
            continue
        with f.open(encoding="utf-8", errors="replace") as fh:
            for line in fh:
                mid = "sent a new message while you were working" in line
                if not mid and '"type":"user"' not in line.replace(" ", ""):
                    continue
                try:
                    d = json.loads(line)
                except ValueError:
                    continue
                if mid:
                    # a message sent mid-task is stored inside a reminder or tool result, often more than once
                    ts = d.get("timestamp")
                    if ts and datetime.fromisoformat(ts.replace("Z", "+00:00")) >= since:
                        for m in MID_TASK.finditer(all_strings(d)):
                            w = own_words(m.group(1))
                            if w:
                                rows.append((ts, w))
                    continue
                if d.get("type") != "user" or d.get("isMeta"):
                    continue
                ts = d.get("timestamp")
                if not ts or datetime.fromisoformat(ts.replace("Z", "+00:00")) < since:
                    continue
                content = d.get("message", {}).get("content")
                if d.get("toolUseResult") is not None:
                    continue
                for t in texts(content):
                    w = own_words(t)
                    if w:
                        rows.append((ts, w))
    seen = set()
    for ts, w in sorted(rows):
        if w in seen:
            continue
        seen.add(w)
        print(ts[:16].replace("T", " "), w[:400].replace("\n", " "))
    print(f"-- {len(seen)} messages", file=sys.stderr)


if __name__ == "__main__":
    main()
