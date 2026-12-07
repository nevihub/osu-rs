"""Draws the README roadmap chart: docs/roadmap/roadmap-{light,dark}[-narrow].svg.

Same look as the benchmark chart in docs/bench (fonts, colours, rounded cards). Edit STAGES and run:
    python tools/readme/roadmap.py
The wide chart is four stages left to right; the narrow one (phones) stacks them top to bottom.
"""
import os
import textwrap
from html import escape

STAGES = [
    ("Done", "done", [
        "Lazer's gameplay, HUD and screens, intros to results, plus settings and screen scaling",
        "Every mod except the Fun ones; lazer's pp and stars for every mod; practice tools",
        "Replays, accuracy heatmap, collections, mod presets, screenshots and notifications",
        "Runs without lazer installed; auto-update; beatmap downloads (off by default)",
        "Legacy skins and beatmap skins; offset graph, music ducking",
    ]),
    ("Now", "now", [
        "A 256-row checklist of everything lazer shows: 39% proven against lazer, the rest being checked",
        "Cursor ripples and the last screen differences",
        "Speed: undoing the cost of new features; frame pacing and vsync",
        "Testing: a play-test checklist before each release; code signing through SignPath",
    ]),
    ("Next", "next", [
        "Beta testers on different PCs: a weak laptop, tablet and keyboard players",
        "Quiet-PC benchmark against lazer and stable, audio latency included",
        "osu-rs extras, off by default; speed work: menu frame cap, PGO build, fallback renderer for old GPUs",
        "Import settings from stable or lazer at any time (today lazer's are copied once, on the first start)",
    ]),
    ("Later", "later", [
        "Stable look and stable rules, as a switch",
        "Linux support",
        "macOS support and ARM processors (Apple silicon, Windows on ARM)",
        "1.0 release once every tester report is fixed",
    ]),
]

THEMES = {
    "light": dict(bg="#ffffff", text="#0b0b0b", muted="#6b6b6b", card="#f6f8fa", border="#d0d7de",
                  done="#257de0", now="#f47230", next="#8c959f", later="#8c959f", arrow="#8c959f"),
    "dark": dict(bg="#0d1117", text="#efefef", muted="#9c9c9c", card="#161b22", border="#30363d",
                 done="#338ced", now="#e76624", next="#6e7681", later="#6e7681", arrow="#6e7681"),
}
FONT = 'font-family="Segoe UI, Helvetica, Arial, sans-serif"'
LINE = 17      # px per text line
GAP = 9        # px between bullets


def card(x, y, w, title, kind, items, t, wrap):
    """One stage card. Returns (svg, height)."""
    lines = []
    for it in items:
        for i, ln in enumerate(textwrap.wrap(it, wrap)):
            lines.append((i == 0, ln))
        lines.append(None)
    lines = lines[:-1]
    body_h = sum(GAP if l is None else LINE for l in lines)
    h = 52 + body_h + 14
    c = t[kind]
    out = [f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="10" fill="{t["card"]}" stroke="{t["border"]}"/>',
           f'<rect x="{x}" y="{y}" width="{w}" height="5" rx="2.5" fill="{c}"/>',
           f'<circle cx="{x + 22}" cy="{y + 30}" r="6" fill="{c}"/>',
           f'<text x="{x + 36}" y="{y + 35}" font-size="15" font-weight="600" fill="{t["text"]}">{title}</text>']
    ty = y + 52 + 12
    for l in lines:
        if l is None:
            ty += GAP
            continue
        first, ln = l
        if first:
            out.append(f'<circle cx="{x + 20}" cy="{ty - 4}" r="2.5" fill="{t["muted"]}"/>')
        out.append(f'<text x="{x + 30}" y="{ty}" font-size="12.5" fill="{t["text"]}">{escape(ln)}</text>')
        ty += LINE
    return "\n".join(out), h


def legend(t, y):
    out, x = [], 20
    for label, kind in [("Done", "done"), ("In progress", "now"), ("Planned", "next")]:
        out.append(f'<circle cx="{x + 6}" cy="{y - 4}" r="6" fill="{t[kind]}"/>')
        out.append(f'<text x="{x + 18}" y="{y}" font-size="13" fill="{t["text"]}">{label}</text>')
        x += 18 + len(label) * 6.6 + 20
    return "\n".join(out)


def wide(t):
    W, pad, gap = 880, 20, 28
    cw = (W - 2 * pad - 3 * gap) / 4
    top = 76
    cards, hs = [], []
    for i, (title, kind, items) in enumerate(STAGES):
        svg, h = card(pad + i * (cw + gap), top, cw, title, kind, items, t, 27)
        cards.append(svg)
        hs.append(h)
    H = top + max(hs) + 22
    arrows = []
    for i in range(3):
        x0 = pad + (i + 1) * cw + i * gap + 6
        x1 = x0 + gap - 12
        ay = top + 30
        arrows.append(f'<path d="M{x0},{ay} H{x1 - 5}" stroke="{t["arrow"]}" stroke-width="2" fill="none"/>'
                      f'<path d="M{x1 - 6},{ay - 5} L{x1},{ay} L{x1 - 6},{ay + 5} z" fill="{t["arrow"]}"/>')
    return W, H, cards + arrows


def narrow(t):
    W, pad, gap = 460, 20, 30
    y = 76
    parts = []
    for i, (title, kind, items) in enumerate(STAGES):
        svg, h = card(pad, y, W - 2 * pad, title, kind, items, t, 56)
        parts.append(svg)
        y += h
        if i < len(STAGES) - 1:
            ax = W / 2
            parts.append(f'<path d="M{ax},{y + 5} V{y + gap - 10}" stroke="{t["arrow"]}" stroke-width="2" fill="none"/>'
                         f'<path d="M{ax - 5},{y + gap - 11} L{ax},{y + gap - 5} L{ax + 5},{y + gap - 11} z" fill="{t["arrow"]}"/>')
            y += gap
    return W, y + 22, parts


def render(theme, layout):
    t = THEMES[theme]
    W, H, parts = (wide if layout == "wide" else narrow)(t)
    head = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H:g}" viewBox="0 0 {W} {H:g}" {FONT}>',
            f'<rect width="{W}" height="{H:g}" rx="10" fill="{t["bg"]}"/>',
            f'<text x="20" y="32" font-size="18" font-weight="600" fill="{t["text"]}">Roadmap</text>',
            legend(t, 56)]
    return "\n".join(head + parts + ["</svg>", ""])


def main():
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
    out = os.path.join(root, "docs", "roadmap")
    os.makedirs(out, exist_ok=True)
    for theme in THEMES:
        for layout in ("wide", "narrow"):
            name = f"roadmap-{theme}{'' if layout == 'wide' else '-narrow'}.svg"
            with open(os.path.join(out, name), "w", encoding="utf-8", newline="\n") as f:
                f.write(render(theme, layout))
            print(name)


if __name__ == "__main__":
    main()
