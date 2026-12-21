"""Checks every copilot agent. Network parts (image/icon search) are skipped with --offline.
    uv run python tests/test_copilot.py [--offline] [--sheet out.jpg <photo>]"""
from __future__ import annotations

import json
import sys
from pathlib import Path

from design_copilot import brand as B, grade, observer, planner, server

HERE = Path(__file__).parent
offline = "--offline" in sys.argv


def check(cond, msg):
    print(("ok   " if cond else "FAIL ") + msg)
    if not cond:
        check.failed += 1


check.failed = 0

# Brand loading (FCC is hand-written; any brand-agents output has the same shape).
fcc = B.load("fcc")
check(fcc.palette.get("primary") == "#0164F0" and "Inter" in fcc.fonts, f"fcc brand: {fcc.palette.get('primary')}, fonts {fcc.fonts}")
check(fcc.formats and fcc.formats[0]["width"] == 1920 and fcc.formats[0]["height"] is None, f"fcc formats {fcc.formats}")
check(fcc.icon["style"] == "line" and fcc.icon["color"] == "#4E93F5", f"fcc icon style {fcc.icon}")

# Planner
p = planner.plan("Infographic: five ways to lower procurement costs:\n1. Consolidate suppliers\n2. Automate purchase orders\n"
                 "3. Negotiate volume discounts\n4. Track spend analytics\n5. Reduce maverick buying", fcc)
check(p["canvas"]["width"] == 1920 and len(p["content_points"]) == 5, f"plan canvas {p['canvas']}, {len(p['content_points'])} points")
check(p["icon_queries"][:2] == ["consolidate", "automate"], f"icon queries {p['icon_queries']}")
check(any(c.startswith("F1.") for c in p["checklist"]), "checklist carries the locked critic rules")

# Observer on the real app tree (made by canvas-mcp/test/fixture-dump.js)
tree = json.loads((HERE / "fixture-tree.json").read_text())["tree"]
r = observer.review(tree, fcc)
rules = {f["rule"] for f in r["findings"]}
for want in ("palette", "font", "contrast", "casing", "margin", "cut-off", "logo", "format"):
    check(want in rules, f"observer finds {want}")
check(r["verdict"] == "needs fixes" and r["fix_commands"], f"score {r['score']}, {len(r['fix_commands'])} fix commands")
check("image-grade" not in rules, "graded photo (brand colour + luminosity) is recognised as graded")
cmds = {c["command"] for c in r["fix_commands"]}
check(cmds <= {"fill.set", "stroke.set", "node.set", "text.set", "node.delete"}, f"fix commands are engine commands: {cmds}")

# Grading
opts = grade.auto(fcc, background="#0B1F4B")
check(opts["recommended"] == "mono" and opts["recipe"]["blend"] == "luminosity", f"dark background -> {opts['recommended']}")
check(grade.auto(fcc, background="#FFFFFF")["recommended"] == "wash", "light background -> wash")
cmds = grade.app_commands(5, opts["recipe"])
check(cmds[0]["params"]["blend"] == "luminosity" and cmds[1]["command"] == "image.adjust", "editable grade commands")

if "--sheet" in sys.argv:
    out, photo = sys.argv[sys.argv.index("--sheet") + 1: sys.argv.index("--sheet") + 3]
    from PIL import Image, ImageDraw
    tiles = [("original", Image.open(photo).convert("RGB"))]
    for mode, rcp in opts["options"].items():
        tiles.append((mode, Image.open(grade.bake(photo, rcp, max_side=600)["path"])))
    w = 420
    sheet = Image.new("RGB", (w * 3 + 40, (w + 30) * 2 + 20), "white")
    for i, (name, im) in enumerate(tiles):
        im.thumbnail((w, w))
        x, y = 10 + (i % 3) * (w + 10), 10 + (i // 3) * (w + 40)
        sheet.paste(im, (x, y + 24))
        ImageDraw.Draw(sheet).text((x, y + 4), name, fill="black")
    sheet.save(out)
    print("grade sheet:", out)

if not offline:
    ic = server.find_icons("chart", design_system="fcc")
    check(ic["icons"] and all(":" in i["icon"] for i in ic["icons"]), f"icons: {[i['icon'] for i in ic['icons'][:4]]}")
    svg = server.get_icon(ic["icons"][0]["icon"], design_system="fcc")
    text = Path(svg["path"]).read_text()
    check("#4E93F5" in text.upper() or "4e93f5" in text, f"icon recoloured to the brand accent: {svg['path']}")
    im = server.find_images("business team meeting", orientation="landscape", n=5, design_system="fcc")
    check(im["results"], f"images from {im['sources']}: {[(r['source'], r['brand_fit']) for r in im['results']]} errors {im['errors']}")
    if im["results"]:
        got = server.get_image(im["results"][0])
        check(Path(got["path"]).stat().st_size > 10_000, f"downloaded {got['path']} ({got['credit']['license']})")
        g = server.grade_image(got["path"], "fcc", mode="mono")
        check(Path(g["path"]).exists(), f"graded {g['path']}")

print("FAILED" if check.failed else "ALL PASSED", check.failed)
sys.exit(1 if check.failed else 0)
