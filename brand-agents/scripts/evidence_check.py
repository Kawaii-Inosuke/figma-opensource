"""Print the deterministic evidence for a facts.json: palette, type scale, formats, families.
    uv run python scripts/evidence_check.py runs/<x>/facts.json"""
import json
import sys

from brand_agents import evidence as ev

facts = json.load(open(sys.argv[1], encoding="utf-8"))
designs = [d for d in facts["designs"] if "error" not in d]
canvas = ev.primary_canvas(facts, designs)
pal = ev.build_palette(facts, designs)
print("CANVAS", canvas)
print("ACCENTS", facts.get("accents"))
print("PALETTE\n" + ev.palette_table(pal))
print("TYPE\n" + ev.type_table(ev.type_scale(designs, canvas)))
print("FONTS", ev.font_families(facts))
groups = ev.cluster(designs, threshold=float(sys.argv[2]) if len(sys.argv) > 2 else 20.0)
for g in groups:
    print(f"FAMILY ({len(g)}):", ", ".join(designs[i]["design"][:28] for i in g[:10]))
