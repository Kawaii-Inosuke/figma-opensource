"""Observer agent: reads the layer tree the LLM just made (node.get output) and checks it against the design system.
Every finding comes with the engine command that fixes it, so the LLM (or the MCP, with fix=true) can apply it
in one undo step. No model involved: the checks are geometry, colour maths and the brand's own tokens.

Checks: canvas format, off-palette colours, fonts, text sizes vs the type scale, text contrast, safe margins,
layers outside the artboard, logo present, casing, placeholder text, photos not colour-graded.
"""
from __future__ import annotations

import re

from .brand import Brand
from .color import contrast, delta_e, is_hex, luminance, nearest, norm_hex

SEVERITY = {"error": 12, "warn": 5, "info": 1}


def review(tree: dict, brand: Brand, copy: str | None = None) -> dict:
    frame = tree
    fb = _bounds(frame)
    nodes = list(_walk(frame))          # paint order: parents before children, earlier siblings below later ones
    findings: list[dict] = []

    def add(sev, rule, node, msg, fix=None):
        findings.append({"severity": sev, "rule": rule, "node": node.get("id") if node else None,
                         "name": node.get("name") if node else None, "message": msg, **({"fix": fix} if fix else {})})

    _check_canvas(frame, brand, add)
    for n in nodes:
        _check_colors(n, brand, add)
        if n.get("type") == "TEXT":
            _check_text(n, nodes, frame, fb, brand, add)
        if n is not frame:
            _check_bounds(n, fb, frame, brand, add)
        _check_images(n, add)
    _check_logo(nodes, brand, add)
    _check_overlap(nodes, add)
    _check_edges(nodes, frame, add)
    _check_wrap(nodes, frame, brand, add)
    banded = _check_banding(frame, nodes, add)
    if banded:  # the bands go away with the gradient fix: don't also report (and "fix") each band's colour
        findings[:] = [f for f in findings if not (f["rule"] == "palette" and f["node"] in banded)]
    if copy:
        _check_copy(nodes, brand, copy, add)

    per_rule: dict[str, int] = {}
    for f in findings:
        per_rule[f["rule"]] = per_rule.get(f["rule"], 0) + SEVERITY[f["severity"]]
    score = max(0, 100 - sum(min(v, RULE_CAP) for v in per_rule.values()))
    fixes = [c for f in findings if f.get("fix") for c in (f["fix"] if isinstance(f["fix"], list) else [f["fix"]])]
    return {"design": frame.get("name"), "id": frame.get("id"), "score": score,
            "verdict": "on brand" if score >= 85 and not any(f["severity"] == "error" for f in findings) else "needs fixes",
            "findings": sorted(findings, key=lambda f: -SEVERITY[f["severity"]]),
            "fix_commands": fixes}


# ── helpers ─────────────────────────────────────────────────────────────────────────────────────────

RULE_CAP = 30  # most a single rule can take off the score, however many layers break it
WORD = re.compile(r"[a-z0-9]+(?:['’][a-z]+)?")


def _words(t: str) -> list[str]:
    return WORD.findall((t or "").lower().replace("’", "'"))


def _check_copy(nodes, brand, copy, add):
    """Pre-approved content: every word on the canvas must come from the given copy or the brand's fixed text
    (hashtags, component labels...). Page numbers and step numbers are allowed. Also reports approved text that is missing."""
    allowed = set(_words(copy))
    fixed = brand.meta.get("fixed_text") or []
    for f in fixed:
        allowed |= set(_words(str(f)))
    allowed |= set(_words(brand.name))
    phrases = " " + " | ".join(" ".join(_words(x)) for x in [copy, brand.name, *map(str, fixed)]) + " "
    placed = set()
    for n in nodes:
        if n.get("type") != "TEXT":
            continue
        ws = _words(n.get("characters"))
        placed |= set(ws)
        extra = [w for w in ws if w not in allowed and not w.isdigit()]
        if extra:
            add("error", "content", n, f"text not in the approved copy: '{' '.join(dict.fromkeys(extra))}'. Use only the user's text "
                f"verbatim (remove this layer or replace it with given text)")
        elif len([w for w in ws if not w.isdigit()]) >= 2 and f" {' '.join(ws)} " not in phrases:
            # every word exists somewhere in the copy, but not this phrase: a new label made of copy words
            add("error", "content", n, f"'{(n.get('characters') or '').strip()[:60]}' is not a phrase from the approved copy "
                f"(the words are, in another order or context). Use the copy's text as written, or remove this layer")
    # a label cut out of text that is already on the slide ("Risk grade" under "Approve if risk grade is 4 or better")
    texts = [(n, " ".join(_words(n.get("characters")))) for n in nodes if n.get("type") == "TEXT"]
    fixed_n = {" ".join(_words(str(f))) for f in fixed}
    for n, ph in texts:
        if len(ph.split()) < 2 or ph in fixed_n or any(ph in f for f in fixed_n):
            continue
        host = next((m for m, other in texts if m is not n and len(other) > len(ph) and f" {ph} " in f" {other} "), None)
        if host is not None and f" {ph} " not in " " + phrases.replace(" | ", " ").replace(f" {' '.join(_words(host.get('characters')))} ", " ", 1) + " ":
            add("error", "content", n, f"'{(n.get('characters') or '').strip()[:40]}' repeats words from '{host.get('name')}' as a new "
                f"label; the copy doesn't give it on its own. Remove this layer")
    missing = [w for w in dict.fromkeys(_words(copy)) if w not in placed and len(w) > 3 and w not in INSTRUCTION_WORDS]
    if missing and len(missing) / max(1, len({w for w in _words(copy) if len(w) > 3})) > 0.2:
        add("warn", "content", nodes[0], f"approved text missing from the design: {' '.join(missing[:12])}")


INSTRUCTION_WORDS = set("make create design post carousel cover slide slides banner infographic instagram linkedin using brand system aptiva aptivaa please square portrait landscape story element content kicker headline sub-line subline footer visual record stage highlighted logo navy creative copy close".split())


def _check_banding(frame, nodes, add):
    """A gradient faked with many stacked same-size rectangles in stepping colours (in the artboard or any frame/group
    inside it): should be ONE gradient fill on that container."""
    from collections import Counter

    out = set()
    for box in [n for n in nodes if n.get("type") in ("FRAME", "GROUP", "COMPONENT", "INSTANCE")]:
        kids = [c for c in box.get("children") or [] if c.get("type") == "RECTANGLE" and len(_solid_fills(c)) == 1]
        if len(kids) < 6:
            continue
        w, count = Counter(round(_bounds(c)[2]) for c in kids).most_common(1)[0]
        if count < 6:
            continue
        bands = sorted((c for c in kids if round(_bounds(c)[2]) == w), key=lambda c: (_bounds(c)[1], _bounds(c)[0]))
        first, last = _solid_fills(bands[0])[0][1], _solid_fills(bands[-1])[0][1]
        vertical = _bounds(bands[-1])[1] - _bounds(bands[0])[1] >= _bounds(bands[-1])[0] - _bounds(bands[0])[0]
        paint = {"type": "linearGradient", "stops": [first, last], "from": [0.5, 0] if vertical else [0, 0.5], "to": [0.5, 1] if vertical else [1, 0.5]}
        cmds = [{"command": "edit.delete", "params": {"ids": [b["id"] for b in bands]}},
                {"command": "node.set", "params": {"ids": [box["id"]], "props": {"fills": [paint]}}}]
        add("error", "banding", box, f"{len(bands)} stacked rectangles in '{box.get('name')}' fake a gradient ({first} → {last}); "
            f"use ONE gradient fill on it instead (editable, no seams)", cmds)
        out |= {b["id"] for b in bands}
    return out


def _scale(frame, brand):
    return (frame.get("width") or 0) / brand.formats[0]["width"] if brand.formats and brand.formats[0]["width"] and frame.get("width") else 1


def _check_overlap(nodes, add):
    """Text layers that run into each other (a headline growing over the body below it is the usual case). The fix
    moves the lower layer below the upper one, then pushes down only the layers under it that would now collide."""
    parent = {c["id"]: n for n in nodes for c in n.get("children") or []}
    texts = [n for n in nodes if n.get("type") == "TEXT" and (n.get("characters") or "").strip() and n.get("visible", True) is not False]
    seen = set()
    for i, a in enumerate(texts):
        ax, ay, aw, ah = _bounds(a)
        for b in texts[i + 1:]:
            bx, by, bw, bh = _bounds(b)
            ix = min(ax + aw, bx + bw) - max(ax, bx)
            iy = min(ay + ah, by + bh) - max(ay, by)
            if not (ix > 4 and iy > 4 and ix * iy > 0.04 * min(aw * ah, bw * bh)):
                continue
            upper, lower = (a, b) if ay <= by else (b, a)
            if lower["id"] in seen:
                continue
            seen.add(lower["id"])
            ux, uy, uw, uh = _bounds(upper)
            gap = 16
            moves, bottom = {}, uy + uh + gap
            # the lower layer, then its siblings below it, in order, each only as far as needed
            sib = [c for c in (parent.get(lower["id"], {}).get("children") or []) if c["id"] not in (upper["id"],)]
            for c in sorted(sib, key=lambda c: _bounds(c)[1]):
                cx, cy, cw, ch = _bounds(c)
                if c is not lower and cy < _bounds(lower)[1]:
                    continue
                horizontal = min(cx + cw, ux + uw) - max(cx, ux) > 4 or moves
                if c is lower or (horizontal and cy < bottom):
                    dy = round(bottom - cy) if cy < bottom else 0
                    if dy > 0:
                        moves[c["id"]] = dy
                        bottom = cy + dy + ch + gap
                    else:
                        bottom = max(bottom, cy + ch + gap)
                if c is not lower and cy >= bottom:
                    break
            fixes = [{"command": "transform.move", "params": {"ids": [k], "dx": 0, "dy": v}} for k, v in moves.items()]
            add("error", "overlap", lower, f"text overlaps '{upper.get('name')}' by {round(iy)}px; move it (and what is under it) down", fixes or None)


def _walk(n):
    yield n
    for c in n.get("children") or []:
        yield from _walk(c)


def _bounds(n):
    b = n.get("absoluteBounds") or {}
    return (b.get("x", n.get("x", 0)), b.get("y", n.get("y", 0)), b.get("width", n.get("width", 0)), b.get("height", n.get("height", 0)))


def _solid_fills(n):
    return [(i, norm_hex(f["color"])) for i, f in enumerate(n.get("fills") or [])
            if f.get("type") == "solid" and is_hex(f.get("color", "")) and f.get("visible", True) is not False]


def _contains(outer, inner):
    ox, oy, ow, oh = outer
    ix, iy, iw, ih = inner
    cx, cy = ix + iw / 2, iy + ih / 2
    return ox <= cx <= ox + ow and oy <= cy <= oy + oh


# ── checks ──────────────────────────────────────────────────────────────────────────────────────────

def _check_canvas(frame, brand, add):
    w, h = frame.get("width"), frame.get("height")
    if not brand.formats or not w:
        return
    ok = any(abs(f["width"] - w) <= 2 and (f["height"] is None or abs(f["height"] - h) <= 2) for f in brand.formats)
    same_ratio = any(f["height"] and abs(f["width"] / f["height"] - w / h) < 0.02 for f in brand.formats)
    if not ok:
        best = min(brand.formats, key=lambda f: abs((f["height"] or h) / f["width"] - h / w))
        add("info" if same_ratio else "warn", "format", frame,
            f"artboard {w}x{h} is not a brand format ({', '.join(f['label'] for f in brand.formats)}); closest: {best['label']}")


def _check_colors(n, brand, add):
    if not brand.palette:
        return
    for key, items in (("fill", _solid_fills(n)), ("stroke", [(i, norm_hex(s["color"])) for i, s in enumerate(n.get("strokes") or [])
                                                               if s.get("type") == "solid" and is_hex(s.get("color", ""))])):
        for i, hx in items:
            if hx == "#FFFFFF":
                continue  # white is always allowed (text on dark, page backgrounds)
            role, target, de = nearest(hx, brand.palette)
            if de > 6:
                cmd = "fill.set" if key == "fill" else "stroke.set"
                add("error" if de > 20 else "warn", "palette", n,
                    f"{key} {hx} is not a brand colour (nearest: {role} {target}, ΔE {de:.0f})",
                    {"command": cmd, "params": {"ids": [n["id"]], "index": i, "color": target}})


def _check_text(n, nodes, frame, fb, brand, add):
    text = n.get("characters") or ""
    fam, size = n.get("fontFamily"), n.get("fontSize")
    if brand.fonts and fam and fam not in brand.fonts:
        style = _closest_style(size, brand)
        add("error", "font", n, f"font {fam} is not a brand font ({', '.join(brand.fonts)})",
            {"command": "node.set", "params": {"ids": [n["id"]], "props": {"fontFamily": style["fontFamily"], "fontStyle": style["fontStyle"]}}})
    if size and brand.styles:
        # Brand sizes are for the brand's main canvas; on another width they scale with it.
        scale = brand.formats and frame.get("width") and brand.formats[0]["width"] and frame["width"] / brand.formats[0]["width"] or 1
        style_name, style = min(brand.styles.items(), key=lambda kv: abs((kv[1]["fontSize"] or 0) * scale - size))
        want = (style["fontSize"] or size) * scale
        if want and abs(size - want) / want > 0.12:
            add("info", "type-scale", n, f"{size}px is between text styles; nearest is {style_name} ({round(want)}px)",
                {"command": "node.set", "params": {"ids": [n["id"]], "props": {"fontSize": round(want)}}})
    # Contrast against what is underneath (topmost solid fill below the text's centre).
    fills = _solid_fills(n)
    if fills:
        bg = _background_under(n, nodes, frame)
        if bg:
            c = contrast(fills[0][1], bg)
            large = (size or 0) >= 24
            need = 3.0 if large else 4.5
            if c < need and _accepted_pair(brand, fills[0][1], bg):
                add("info", "contrast", n, f"text {fills[0][1]} on {bg} is {c:.1f}:1, below {need}:1, but the brand uses this pair on purpose (accepted_contrast)")
            elif c < need:
                best = max(list(brand.palette.values()) + ["#FFFFFF"], key=lambda h: contrast(h, bg))
                add("error", "contrast", n, f"text {fills[0][1]} on {bg} has contrast {c:.1f}:1 (needs {need}:1)",
                    {"command": "fill.set", "params": {"ids": [n["id"]], "index": fills[0][0], "color": best}})
    # Casing
    words = re.findall(r"[A-Za-z]{2,}", text)
    caps_style = [st for st in brand.styles.values() if st.get("upper")]
    size = n.get("fontSize") or 0
    is_caps_role = any(st["fontSize"] and abs(size - st["fontSize"] * _scale(frame, brand)) <= max(3, 0.25 * st["fontSize"]) for st in caps_style)
    if brand.casing == "sentence" and len(words) >= 3 and all(w.isupper() for w in words) and not is_caps_role:
        add("warn", "casing", n, "all caps, but the brand writes in sentence case",
            {"command": "text.set", "params": {"id": n["id"], "text": _sentence(text)}})
    if re.search(r"(?i)lorem ipsum|\b(text here|title here|your text|placeholder|xxx+)\b", text) or (text.strip() in ("Title", "Text", "Heading", "Body")):
        add("warn", "placeholder", n, f"placeholder text left in: {text[:40]!r}")


def _closest_style(size, brand):
    return min(brand.styles.values(), key=lambda s: abs((s["fontSize"] or 0) - (size or 0)))


def _background_under(n, nodes, frame):
    nb = _bounds(n)
    under = None
    for m in nodes:
        if m is n:
            break
        if m.get("type") == "TEXT":
            continue
        if _contains(_bounds(m), nb):
            fills = [f for f in (m.get("fills") or []) if f.get("visible", True) is not False]
            if fills and fills[-1].get("type") == "image":
                under = None  # a photo: unknown, don't judge
            elif _solid_fills(m):
                under = _solid_fills(m)[-1][1]
    return under


def _check_bounds(n, fb, frame, brand, add):
    x, y, w, h = _bounds(n)
    fx, fy, fw, fh = fb
    if x >= fx + fw or y >= fy + fh or x + w <= fx or y + h <= fy:
        add("error", "off-canvas", n, "layer is entirely outside the artboard",
            {"command": "node.delete", "params": {"ids": [n["id"]]}})
        return
    out = (x < fx - 1) or (y < fy - 1) or (x + w > fx + fw + 1) or (y + h > fy + fh + 1)
    full_bleed = w >= fw * 0.9 or h >= fh * 0.9
    if out and not full_bleed and frame.get("clip"):
        add("warn", "cut-off", n, "layer runs past the artboard edge and is cut off")
    if n.get("type") == "TEXT":
        m = brand.margin * (fw / brand.formats[0]["width"] if brand.formats and brand.formats[0]["width"] else 1)
        left, right = x - fx, fx + fw - (x + w)
        if left < m * 0.85:
            add("warn", "margin", n, f"text starts {round(left)}px from the left edge (brand margin {round(m)}px)",
                {"command": "node.set", "params": {"ids": [n["id"]], "props": {"x": round(m + (n.get("x", 0) - left))}}})
        elif right < m * 0.85 and n.get("textAutoResize") != "widthAndHeight":
            add("warn", "margin", n, f"text box ends {round(right)}px from the right edge (brand margin {round(m)}px)",
                {"command": "node.set", "params": {"ids": [n["id"]], "props": {"width": round(w - (m - right))}}})


def _check_images(n, add):
    fills = [f for f in (n.get("fills") or []) if f.get("visible", True) is not False]
    imgs = [i for i, f in enumerate(fills) if f.get("type") == "image"]
    if not imgs:
        return
    i = imgs[-1]
    graded = i > 0 and fills[i - 1].get("type") == "solid" and (fills[i].get("blend", "normal") != "normal" or fills[i].get("opacity", 1) < 0.95)
    if not graded and "graded" not in (n.get("name") or "").lower():
        add("info", "image-grade", n, "photo is not colour-graded to the brand; use grade_image (or place_image with grade) on this layer")


def _check_logo(nodes, brand, add):
    if not brand.logo and not brand.name:
        return
    name = re.sub(r"\(.*?\)", "", brand.name).strip().lower()
    short = name.split()[0] if name else ""
    has = any("logo" in (n.get("name") or "").lower() or (short and short in (n.get("characters") or "").lower()[:40]) for n in nodes)
    if not has:
        where = brand.logo.get("position", "top-left") if brand.logo else "top-left"
        add("warn", "logo", nodes[0], f"no logo found; the brand places it {where} (name a layer 'Logo')")


ACRONYMS = {"AI", "ML", "API", "APIS", "B2B", "B2C", "D2C", "CEO", "CFO", "CTO", "CRO", "CRM", "ERP", "ESG", "KPI", "KPIS", "ROI",
            "UI", "UX", "US", "UK", "EU", "IT", "HR", "IPO", "GDP", "SME", "SMES", "NBFC", "NBFCS", "IFRS", "GST", "RBI", "SEO",
            "SaaS", "SAAS", "FAQ", "PDF", "LLM", "LLMS", "GPU", "IOT", "Q1", "Q2", "Q3", "Q4", "FY", "YOY", "MOM", "OTP", "UPI"}


def _sentence(t: str) -> str:
    """ALL CAPS -> Sentence case, keeping acronyms (AI, ESG, NBFC...) in capitals."""
    out = re.sub(r"[A-Za-z0-9]+", lambda m: m.group(0) if m.group(0).upper() in ACRONYMS else m.group(0).lower(), t)
    return re.sub(r"(^\s*[a-z]|[.!?]\s+[a-z])", lambda m: m.group(1).upper(), out)


def _accepted_pair(brand, text_hex: str, bg_hex: str) -> bool:
    """True when DESIGN.md lists this text-on-background pair under accepted_contrast (brand practice wins)."""
    def hx(v):
        v = brand.palette.get(v, v) if isinstance(v, str) else None
        return norm_hex(v) if v and is_hex(v) else None
    t, b = norm_hex(text_hex), norm_hex(bg_hex)
    for pair in brand.meta.get("accepted_contrast") or []:
        if isinstance(pair, dict) and hx(pair.get("text")) and hx(pair.get("bg")):
            if delta_e(hx(pair["text"]), t) < 4 and delta_e(hx(pair["bg"]), b) < 4:
                return True
    return False


def _check_edges(nodes, frame, add):
    """Text inside a card (a filled or outlined shape under it) must stay inside it with some padding."""
    order = {n["id"]: i for i, n in enumerate(nodes)}
    cards = [n for n in nodes if n is not frame and n.get("type") in ("RECTANGLE", "FRAME", "COMPONENT", "INSTANCE")
             and n.get("visible", True) is not False and (_solid_fills(n) or n.get("fills") or n.get("strokes"))]
    fw = _bounds(frame)[2] or 1
    for t in nodes:
        if t.get("type") != "TEXT" or not (t.get("characters") or "").strip():
            continue
        tb = _bounds(t)
        under = [c for c in cards if order[c["id"]] < order[t["id"]] and _contains(_bounds(c), tb)
                 and _bounds(c)[2] * _bounds(c)[3] > tb[2] * tb[3] * 1.2 and _bounds(c)[2] < fw * 0.99]
        if not under:
            continue
        c = min(under, key=lambda c: _bounds(c)[2] * _bounds(c)[3])
        cx, cy, cw, ch = _bounds(c)
        tx, ty, tw, th = tb
        out = max(cx - tx, cy - ty, tx + tw - (cx + cw), ty + th - (cy + ch))
        pad = min(tx - cx, ty - cy, cx + cw - tx - tw, cy + ch - ty - th)
        if out > 1:
            add("error", "edges", t, f"text runs {round(out)}px past the edge of '{c.get('name')}'; make the card bigger or the text smaller")
        elif pad < 12 and min(cw, ch) > 3 * (t.get("fontSize") or 16):
            add("warn", "edges", t, f"text is {round(pad)}px from the edge of '{c.get('name')}'; keep at least 24px of padding inside cards")


def _check_wrap(nodes, frame, brand, add):
    """Big text that wraps more than it needs: a box narrower than the content width, or sentences split mid-way."""
    fx, fy, fw, fh = _bounds(frame)
    margin = (brand.margin or 0) * _scale(frame, brand) if hasattr(brand, "margin") else 0
    margin = margin or fw * 0.05
    for t in nodes:
        size = t.get("fontSize") or 0
        text = (t.get("characters") or "").strip()
        if t.get("type") != "TEXT" or size < 40 or not text or "\n" in text:
            continue
        tx, ty, tw, th = _bounds(t)
        lh = t.get("lineHeight")
        lh_px = lh.get("value") if isinstance(lh, dict) and lh.get("unit") == "PIXELS" else \
            (lh if isinstance(lh, (int, float)) and lh > 3 else size * (lh if isinstance(lh, (int, float)) else 1.2))
        lines = max(1, round(th / max(1, lh_px)))
        if lines < 2:
            continue
        avail = round(fx + fw - margin - tx)
        if tw < 0.85 * avail and avail > tw + 40:
            add("warn", "wrap", t, f"'{text[:40]}' wraps to {lines} lines in a {round(tw)}px box; the content width here is "
                f"{avail}px. Widen the box so it needs fewer lines",
                {"command": "node.set", "params": {"ids": [t["id"]], "props": {"width": avail}}})
            continue
        sentences = [x for x in re.split(r"(?<=[.!?])\s+", text) if x]
        if len(sentences) >= 2 and lines > len(sentences):
            add("warn", "wrap", t, f"'{text[:40]}' is {len(sentences)} sentences on {lines} lines; break after each sentence "
                f"(one sentence per line) instead of mid-sentence",
                {"command": "text.set", "params": {"id": t["id"], "characters": "\n".join(sentences)}})

