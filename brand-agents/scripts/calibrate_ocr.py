"""Calibrate OCR box height -> font size using PDF pages, where the exact size is known.
Usage: python scripts/calibrate_ocr.py <folder>"""
import statistics
import sys

from brand_agents import measure as M

ratios = []
for d in [d for d in M.collect(sys.argv[1]) if d.kind == "pdf"][:20]:
    pf = M.pdf_facts(d)
    im = M.render(d)
    lines = M.ocr(im)
    for s in pf["text_sizes_pt"]:
        for l in lines:
            if len(l["text"]) >= 6 and l["text"][:12].lower() == s["sample"][:12].lower():
                ratios.append(l["h_pct"] / s["pct_of_height"])
                break
print(len(ratios), "matches; median OCR/font ratio", round(statistics.median(ratios), 3) if ratios else None,
      "quartiles", [round(q, 2) for q in statistics.quantiles(ratios, n=4)] if len(ratios) > 3 else None)
