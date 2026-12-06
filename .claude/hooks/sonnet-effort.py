"""PreToolUse hook for Agent: a Sonnet helper may run at medium effort at most (user's rule, 2026-12-05)."""
import json, sys

data = json.load(sys.stdin)
inp = data.get("tool_input") or {}
model = str(inp.get("model") or "").lower()
effort = str(inp.get("effort") or "").lower()
if "sonnet" in model and effort in ("high", "xhigh", "max"):
    print(f"Sonnet helpers run at medium effort at most; got effort '{effort}'. Use effort 'medium' (or omit it).", file=sys.stderr)
    sys.exit(2)
sys.exit(0)
