"""Dump the measurements and contact sheets for a folder (what an analyst looks at first).
    uv run python scripts/measure_dump.py <folder> <out_dir>
"""
import json
import sys
from dataclasses import asdict
from pathlib import Path

from brand_agents.measure import contact_sheet, measure_folder

folder, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
facts, designs, images = measure_folder(folder, progress=lambda i, n, k: print(f"[{i}/{n}] {k}", flush=True))
(out / "facts.json").write_text(json.dumps(asdict(facts), indent=1))
keys = list(images)
for s in range(0, len(keys), 12):
    batch = [(k, images[k]) for k in keys[s:s + 12]]
    (out / f"sheet-{s // 12 + 1}.jpg").write_bytes(contact_sheet(batch, cols=4, cell=300))
print("designs:", len(designs), "sheets:", (len(keys) + 11) // 12)
