"""Counts the rows of docs/PORT-CHECKLIST.md by status and prints the PROVEN share of in-scope rows."""
import re
from pathlib import Path

text = (Path(__file__).resolve().parent.parent / "docs" / "PORT-CHECKLIST.md").read_text(encoding="utf-8")
rows = re.findall(r"^\|[^|\n]+\|\s*(PROVEN|PORTED|PARTIAL|MISSING|OUT)\s*\|", text, re.M)
counts = {k: rows.count(k) for k in ("PROVEN", "PORTED", "PARTIAL", "MISSING", "OUT")}
in_scope = sum(counts[k] for k in ("PROVEN", "PORTED", "PARTIAL", "MISSING"))
print(", ".join(f"{k} {v}" for k, v in counts.items()), f"| PROVEN {100 * counts['PROVEN'] / in_scope:.1f} % of {in_scope} in-scope rows")
