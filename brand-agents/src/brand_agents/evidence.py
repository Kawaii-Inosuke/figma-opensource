"""Deterministic evidence built from the measurements: the numbered palette (C1..), the type scale (T1..),
formats, margins, visual-family clusters, and the checks run on what the agents write.

Everything here is exact or measured; the agents only interpret it. That is what lets a small model write
a precise guide: it picks "C3", the code writes "#0045D4".
"""
from __future__ import annotations

import re
from collections import Counter, defaultdict

from .measure import OCR_BOX_TO_FONT, delta_e, describe_color, rgb_of

WEIGHTS = {"thin": 100, "hairline": 100, "extralight": 200, "ultralight": 200, "light": 300, "regular": 400,
           "normal": 400, "book": 400, "roman": 400, "medium": 500, "semibold": 600, "demibold": 600, "bold": 700,
           "extrabold": 800, "ultrabold": 800, "heavy": 800, "black": 900}


# ── palette ─────────────────────────────────────────────────────────────────────────────────────────

def build_palette(facts: dict, designs: list[dict] | None = None, max_colors: int = 20) -> list[dict]:
    """Main colours + recurring accents + exact vector colours, merged, numbered C1.. by importance."""
    designs = designs if designs is not None else facts["designs"]
    exact: Counter = Counter()
    for d in designs:
        for col, n in (d.get("pdf", {}).get("text_colors") or {}).items():
            exact[col.upper()] += n
        for col, n in (d.get("pdf", {}).get("shape_fills") or {}).items():
            exact[col.upper()] += n
        for col, n in (d.get("svg", {}).get("fills") or {}).items():
            exact[col.upper()] += n
        for col, n in (d.get("svg", {}).get("strokes") or {}).items():
            exact[col.upper()] += n
    entries: list[dict] = []

    def add(hex_, tol=6.0, **info):
        for e in entries:
            if delta_e(rgb_of(e["hex"]), rgb_of(hex_)) < tol:
                for k, v in info.items():
                    e.setdefault(k, v)
                return e, False
        e = {"hex": hex_.upper(), **info}
        entries.append(e)
        return e, True

    # Quotas so each kind of evidence gets a voice: big areas, vivid accents, exact vector values.
    main = sorted(facts.get("colors", []), key=lambda c: -(2 * c["avg_area_pct"] + c["in_designs_pct"] / 5))
    for c in main[:12]:
        add(c["hex"], area_pct=c["avg_area_pct"], designs_pct=c["in_designs_pct"])
    added = 0
    for c in facts.get("accents", []):
        if added >= 4:
            break
        e, new = add(c["hex"], tol=10, accent=True, area_pct=c["avg_area_pct"], designs_pct=c["in_designs_pct"])
        e["accent"] = True
        added += new
    total = sum(exact.values()) or 1
    added = 0
    for col, n in exact.most_common(14):
        if n / total < 0.02 or added >= 4:
            break
        e, new = add(col, tol=4, exact_uses=n)
        e["exact_uses"] = n
        added += new
        # A vector file states the exact value; the raster estimate of the same colour gives way to it.
        if not new and e["hex"] != col and delta_e(rgb_of(e["hex"]), rgb_of(col)) < 3:
            e["measured_as"], e["hex"] = e["hex"], col
    for e in entries:
        e["name"] = describe_color(e["hex"])
        e["score"] = 2 * e.get("area_pct", 0) + e.get("designs_pct", 0) / 5 + (3 if e.get("exact_uses") else 0) + (3 if e.get("accent") else 0)
    entries.sort(key=lambda e: -e["score"])
    entries = entries[:max_colors]
    for i, e in enumerate(entries):
        e["id"] = f"C{i + 1}"
    return entries


def palette_table(pal: list[dict]) -> str:
    rows = []
    for e in pal:
        bits = [f"{e['id']}  {e['hex']}  {e['name']}"]
        if "area_pct" in e:
            bits.append(f"avg {e['area_pct']}% of area, in {e['designs_pct']}% of designs")
        if e.get("accent"):
            bits.append("small vivid accent")
        if e.get("exact_uses"):
            bits.append("exact value from PDF/SVG")
        rows.append(" | ".join(bits))
    return "\n".join(rows)


def by_id(pal: list[dict]) -> dict[str, dict]:
    return {e["id"]: e for e in pal}


def nearest_id(pal: list[dict], hex_: str) -> tuple[str, float]:
    best = min(pal, key=lambda e: delta_e(rgb_of(e["hex"]), rgb_of(hex_)))
    return best["id"], delta_e(rgb_of(best["hex"]), rgb_of(hex_))


def ids_in(text: str) -> list[str]:
    return re.findall(r"\bC\d{1,2}\b", text or "")


# ── type ────────────────────────────────────────────────────────────────────────────────────────────

def split_font(name: str) -> tuple[str, int, bool]:
    """'Poppins-SemiBoldItalic' -> ('Poppins', 600, True)."""
    if name.startswith("("):
        return name, 400, False
    parts = re.split(r"[-,]", name, maxsplit=1)
    base, style = parts[0], (parts[1] if len(parts) > 1 else "")
    style_l = style.lower().replace(" ", "")
    italic = "italic" in style_l or "oblique" in style_l
    style_l = style_l.replace("italic", "").replace("oblique", "")
    weight = WEIGHTS.get(style_l, 400)
    family = re.sub(r"(?<=[a-z])(?=[A-Z])", " ", base).replace("MT", "").strip()
    return family, weight, italic


def font_families(facts: dict) -> list[dict]:
    fam: dict = defaultdict(lambda: {"chars": 0, "weights": Counter()})
    for name, n in (facts.get("fonts") or {}).items():
        if name.startswith("("):
            continue
        f, w, _ = split_font(name)
        fam[f]["chars"] += n
        fam[f]["weights"][w] += n
    out = [{"family": f, "chars": v["chars"], "weights": sorted(v["weights"])} for f, v in fam.items()]
    return sorted(out, key=lambda x: -x["chars"])


def primary_canvas(facts: dict, designs: list[dict] | None = None) -> dict:
    designs = designs if designs is not None else facts["designs"]
    aspects = Counter(d["aspect"] for d in designs if "aspect" in d)
    if not aspects:
        return {"width": 1080, "height": 1080, "aspect": "1:1 square", "formats": []}
    top, top_n = aspects.most_common(1)[0]
    widths = Counter(d["size"][0] for d in designs if d.get("size"))
    w0, w_n = widths.most_common(1)[0]
    if top_n < 0.4 * len(designs) and w_n >= 0.6 * len(designs):
        # Infographic-style: one fixed width, height grows with the content.
        hs = sorted(d["size"][1] for d in designs if d.get("size") and d["size"][0] == w0)
        return {"width": w0, "height": hs[len(hs) // 2], "aspect": "fixed width, height fits content", "variable_height": True,
                "formats": [{"aspect": "fixed width, height fits content", "designs": w_n,
                             "typical_size": f"{w0} x {hs[0]}-{hs[-1]}"}]}
    sizes = Counter(tuple(d["size"]) for d in designs if d.get("aspect") == top)
    # Prefer a common social size over a print-resolution export of the same aspect.
    w, h = min(sizes.most_common(3), key=lambda s: (-s[1] // 3, abs(s[0][0] - 1080)))[0]
    formats = []
    for a, n in aspects.most_common(6):
        if n < 2 and formats:
            continue  # one-off crops are not a format
        sz = Counter(tuple(d["size"]) for d in designs if d.get("aspect") == a).most_common(1)[0][0]
        formats.append({"aspect": a, "designs": n, "typical_size": f"{sz[0]}x{sz[1]}"})
    return {"width": w, "height": h, "aspect": top, "formats": formats}


def type_scale(designs: list[dict], canvas: dict, min_lines: int = 2) -> list[dict]:
    """Text sizes the brand really uses (T1 = largest), in px on the primary canvas (each design scaled to
    the primary canvas width), with the font that sets them when a PDF/SVG says so."""
    samples: list[tuple[float, str | None, str]] = []
    for d in designs:
        if not d.get("size") or not d["size"][0]:
            continue
        w, h = d["size"]
        to_px = lambda pct: pct / 100 * h * canvas["width"] / w  # noqa: E731
        if d.get("pdf") and d["pdf"]["text_sizes_pt"]:
            for s in d["pdf"]["text_sizes_pt"]:
                for _ in range(max(1, min(6, s["chars"] // 15))):
                    samples.append((to_px(s["pct_of_height"]), s["font"], s["sample"]))
        elif d.get("svg", {}).get("font_sizes"):
            for size, n in d["svg"]["font_sizes"].items():
                for _ in range(min(6, n)):
                    samples.append((float(size) * canvas["width"] / w, None, ""))
        else:
            for b in d.get("text_boxes", []):
                if len(b["text"]) >= 3:
                    samples.append((to_px(b["h_pct"] / OCR_BOX_TO_FONT), None, b["text"]))
    samples = sorted((s for s in samples if s[0] > 6), key=lambda s: s[0])
    groups: list[list] = []
    for s in samples:
        if groups and s[0] <= groups[-1][0][0] * 1.15:
            groups[-1].append(s)
        else:
            groups.append([s])
    out = []
    for g in groups:
        if len(g) < min_lines:
            continue
        px = sorted(x[0] for x in g)[len(g) // 2]
        fonts = Counter(x[1] for x in g if x[1] and not x[1].startswith("("))
        font = fonts.most_common(1)[0][0] if fonts else None
        fam, wt, _ = split_font(font) if font else (None, None, False)
        examples = list(dict.fromkeys(x[2] for x in g if x[2]))[:3]
        out.append({"px": round(px), "count": len(g), "font": fam, "weight": wt, "examples": examples})
    out.sort(key=lambda x: -x["px"])
    out = [o for o in out if o["count"] >= max(2, len(samples) // 60)][:8]
    for i, o in enumerate(out):
        o["id"] = f"T{i + 1}"
    return out


def type_table(scale: list[dict]) -> str:
    return "\n".join(
        f"{t['id']}  {t['px']}px  x{t['count']}"
        + (f"  font {t['font']} {t['weight']}" if t["font"] else "")
        + (f"  e.g. {' / '.join(repr(e[:40]) for e in t['examples'])}" if t["examples"] else "")
        for t in scale)


# ── families (clustering) ───────────────────────────────────────────────────────────────────────────

def _feat(d: dict) -> dict:
    cols = []
    for c in d.get("colors", []):
        h, pct = c.split()
        cols.append((rgb_of(h), float(pct.rstrip("%")) / 100))
    bg = d.get("background", {})
    if bg.get("type") == "gradient":
        ends = (rgb_of(bg["from"]), rgb_of(bg["to"]))
    elif bg.get("type") == "solid":
        ends = (rgb_of(bg["color"]),) * 2
    else:
        ends = (cols[0][0],) * 2 if cols else ((128, 128, 128),) * 2
    return {"ends": ends, "cols": cols[:5], "type": bg.get("type", "?"), "file": d["design"].rsplit(" p", 1)[0]}


def _dist(a: dict, b: dict) -> float:
    (a0, a1), (b0, b1) = a["ends"], b["ends"]
    bg = min(delta_e(a0, b0) + delta_e(a1, b1), delta_e(a0, b1) + delta_e(a1, b0)) / 2

    def pal(x, y):
        if not x["cols"] or not y["cols"]:
            return 50.0
        return sum(w * min(delta_e(c, c2) for c2, _ in y["cols"]) for c, w in x["cols"]) / (sum(w for _, w in x["cols"]) or 1)

    d = 0.6 * bg + 0.4 * (pal(a, b) + pal(b, a)) / 2
    if a["type"] != b["type"] and "photo/busy" in (a["type"], b["type"]):
        d += 8
    if a["file"] == b["file"]:
        d *= 0.35  # pages of one carousel/PDF belong together
    return d


def cluster(designs: list[dict], threshold: float = 13.0) -> list[list[int]]:
    """Average-linkage clustering of designs by background and palette. Returns lists of indexes into
    `designs`, biggest family first; designs that fit nowhere end up in single-member groups."""
    feats = [_feat(d) for d in designs]
    n = len(feats)
    D = [[_dist(feats[i], feats[j]) if i != j else 0.0 for j in range(n)] for i in range(n)]
    groups = [[i] for i in range(n)]

    def link(g, h):
        return sum(D[i][j] for i in g for j in h) / (len(g) * len(h))

    while len(groups) > 1:
        best = min(((link(g, h), a, b) for a, g in enumerate(groups) for b, h in enumerate(groups) if a < b), key=lambda x: x[0])
        if best[0] > threshold:
            break
        _, a, b = best
        groups[a] = groups[a] + groups[b]
        del groups[b]
    groups.sort(key=len, reverse=True)
    return groups


def medoid(group: list[int], designs: list[dict]) -> int:
    feats = {i: _feat(designs[i]) for i in group}
    return min(group, key=lambda i: sum(_dist(feats[i], feats[j]) for j in group))


def spread_pick(group: list[int], designs: list[dict], k: int) -> list[int]:
    """k members that show the family's range: the medoid, then the most different ones in turn,
    preferring different source files."""
    if len(group) <= k:
        return list(group)
    feats = {i: _feat(designs[i]) for i in group}
    picked = [medoid(group, designs)]
    while len(picked) < k:
        files = {feats[p]["file"] for p in picked}
        nxt = max((i for i in group if i not in picked),
                  key=lambda i: min(_dist(feats[i], feats[p]) for p in picked) + (15 if feats[i]["file"] not in files else 0))
        picked.append(nxt)
    return picked


# ── checks on what the agents wrote ─────────────────────────────────────────────────────────────────

def luminance(h: str) -> float:
    def ch(c):
        c /= 255
        return c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4
    r, g, b = (ch(c) for c in rgb_of(h))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a: str, b: str) -> float:
    la, lb = sorted((luminance(a), luminance(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def check_spec(spec: dict, families: list[dict], pal: list[dict], scale: list[dict]) -> list[str]:
    """Problems a reviewer would catch without looking at a single image."""
    ids = by_id(pal)
    tids = {t["id"] for t in scale}
    issues = []
    roles = {r["role"]: r for r in spec.get("color_roles", [])}
    for r in spec.get("color_roles", []):
        if r["id"] not in ids:
            issues.append(f"colour role '{r['role']}' uses {r['id']}, which is not in the palette (use C1..C{len(pal)})")
    for need in ("primary", "accent", "ink", "surface"):
        if need not in roles:
            issues.append(f"colour role '{need}' is missing")
    if len(set(r["id"] for r in spec.get("color_roles", []))) < len(spec.get("color_roles", [])) - 1:
        issues.append("several colour roles point to the same palette id; give each role its own colour or drop duplicates")
    ink, surface = roles.get("ink"), roles.get("surface")
    if ink and surface and ink["id"] in ids and surface["id"] in ids:
        c = contrast(ids[ink["id"]]["hex"], ids[surface["id"]]["hex"])
        if c < 4.5:
            issues.append(f"ink {ids[ink['id']]['hex']} on surface {ids[surface['id']]['hex']} has contrast {c:.1f}:1 (< 4.5:1); ink should be the dark body-text colour")
    for t in spec.get("type_roles", []):
        if t["id"] not in tids:
            issues.append(f"type role '{t['role']}' uses {t['id']}, not in the type scale ({', '.join(sorted(tids))})")
    used = {r["id"] for r in spec.get("color_roles", [])}
    for f in families:
        for cid in f.get("background_ids", []) + f.get("text_ids", []):
            if cid in ids and cid not in used and ids[cid].get("designs_pct", 0) >= 10:
                issues.append(f"family '{f['name']}' relies on {cid} ({ids[cid]['hex']}) but no colour role covers it")
                used.add(cid)
    for key in ("dos", "donts", "layout_rules"):
        for line in spec.get(key, []):
            for h in re.findall(r"#[0-9A-Fa-f]{6}\b", line):
                cid, de = nearest_id(pal, h)
                if de > 8:
                    issues.append(f"'{line[:60]}' names {h}, which was not measured in any design")
    return issues
