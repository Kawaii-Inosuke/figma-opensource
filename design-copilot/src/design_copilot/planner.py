"""Planner agent: turns the user's brief + the design system into a concrete plan before the LLM draws anything,
so nothing the brand requires is forgotten: format and canvas, family, text styles, colours, safe area, logo spot,
checklist (from critic rules), slide count, and image/icon search terms."""
from __future__ import annotations

import re

from .brand import Brand
from .color import contrast, luminance

STOP = set("""a an the and or of to in on for with by at from as is are be this that these those it its into about our your their
we you they i me my make create design post posts carousel slide slides infographic story stories banner image images
please new one two three four five six seven eight nine ten using use brand about how why what when who which more less
linkedin instagram facebook twitter x social square portrait landscape version versions""".split())

FORMAT_WORDS = [
    (("story", "stories", "reel", "reels", "tiktok", "9:16"), "9:16"),
    (("carousel", "slides", "swipe", "4:5", "portrait"), "4:5"),
    (("banner", "cover", "header", "youtube", "thumbnail", "16:9", "landscape", "presentation"), "16:9"),
    (("infographic", "explainer", "long"), "infographic"),
    (("post", "square", "1:1", "instagram", "linkedin"), "1:1"),
]
# Words that name a shape outright; anything else in FORMAT_WORDS is only a hint and yields to the brand's formats.
EXPLICIT = {"9:16", "4:5", "16:9", "1:1", "portrait", "landscape", "square", "story", "stories", "reel", "reels"}
NUMBER_WORDS = {w: i for i, w in enumerate("one two three four five six seven eight nine ten".split(), 1)}
ASPECT = {"9:16": 9 / 16, "4:5": 0.8, "16:9": 16 / 9, "1:1": 1.0}
DEFAULT_SIZE = {"9:16": (1080, 1920), "4:5": (1080, 1350), "16:9": (1920, 1080), "1:1": (1080, 1080)}


def plan(brief: str, brand: Brand, n_slides: int | None = None) -> dict:
    words = re.findall(r"[a-z0-9:]+", brief.lower())
    fmt = next((f for keys, f in FORMAT_WORDS if any(k in words for k in keys)), None)
    explicit = fmt and any(w in EXPLICIT for w in words)
    width, height, fmt_note = _canvas(fmt, brand, explicit)
    if fmt_note.startswith("the brief suggests"):
        fmt = brand.formats[0]["label"]
    family = _family(words, brand)
    points = _points(brief)
    slides = n_slides or _slide_count(brief) or (min(10, max(3, len(points) + 2))
                                                  if "carousel" in words else 1)
    m = brand.margin
    styles = {k: {kk: v[kk] for kk in ("fontFamily", "fontSize", "fontStyle")} for k, v in brand.styles.items()}
    bg = (family or {}).get("colors", [None])[0] or brand.palette.get("surface") or "#FFFFFF"
    text_on_bg = max(brand.palette.values(), key=lambda h: contrast(h, bg)) if brand.palette else "#000000"
    plan = {
        "brand": brand.name,
        "format": fmt or "brand default",
        "canvas": {"width": width, "height": height or "hug (fits content)", "note": fmt_note},
        "slides": slides,
        "family": family["name"] if family else None,
        "family_guide": family["text_block"] if family else None,
        "background": bg,
        "text_color_on_background": text_on_bg,
        "safe_area": {"x": m, "y": m, "width": width - 2 * m, "height": (height - 2 * m) if height else None},
        "logo": {"where": brand.logo.get("position", "top-left"), "what": brand.logo.get("description", ""),
                 "suggested_box": {"x": m, "y": m, "height": round((height or width) * 0.045)}},
        "text_styles": styles,
        "colors": brand.palette,
        "casing": brand.casing,
        "content_points": points,
        "image_queries": _image_queries(words, brand),
        "icon_queries": [_icon_query(p) for p in points][:8],
        "icon_style": brand.icon,
        "checklist": _checklist(brand, width, height, m),
    }
    return plan


def _slide_count(brief: str) -> int | None:
    """'3 slides', 'three-slide carousel', '5 posts' -> the number the user asked for."""
    m = re.search(r"\b(\d{1,2}|" + "|".join(NUMBER_WORDS) + r")[\s-]*(?:slides?|frames?|pages?|posts?|cards?)\b",
                  brief.lower())
    if not m:
        return None
    n = m.group(1)
    return int(n) if n.isdigit() else NUMBER_WORDS[n]


def _canvas(fmt, brand: Brand, explicit=False):
    fs = brand.formats
    if fmt in ASPECT and fs and not explicit:
        # Generic words ("slides", "post", "banner") only hint at a size: a brand format with that shape wins,
        # and otherwise the brand's own main format does, because brands keep their formats.
        want = ASPECT[fmt]
        best = min((f for f in fs if f["height"]), key=lambda f: abs(f["width"] / f["height"] - want), default=None)
        if not (best and abs(best["width"] / best["height"] - want) < 0.05):
            return fs[0]["width"], fs[0]["height"], (f"the brief suggests {fmt}, but the brand only uses "
                                                     f"{', '.join(f['label'] for f in fs)}; brand format used "
                                                     f"(ask for '{fmt}' explicitly to override)")
    if fmt == "infographic":
        f = next((f for f in fs if f["height"] is None), None) or (fs[0] if fs else {"width": 1920, "height": None})
        return f["width"], f["height"], "brand infographic canvas"
    if fmt in ASPECT and fs:
        want = ASPECT[fmt]
        best = min((f for f in fs if f["height"]), key=lambda f: abs(f["width"] / f["height"] - want), default=None)
        if best and abs(best["width"] / best["height"] - want) < 0.05:
            return best["width"], best["height"], f"brand {fmt} format"
        w, h = DEFAULT_SIZE[fmt]
        return w, h, f"{fmt} is not among the brand's formats ({', '.join(f['label'] for f in fs)}); standard size used"
    if fmt in DEFAULT_SIZE:
        w, h = DEFAULT_SIZE[fmt]
        return w, h, "standard size"
    if fs:
        return fs[0]["width"], fs[0]["height"], "the brand's main format"
    return 1080, 1080, "default square"


def _family(words, brand: Brand):
    if not brand.families:
        return None
    ws = {w for w in words if w not in STOP and len(w) > 2}

    def score(f):
        text = (f["name"] + " " + f["use_for"] + " " + f["text_block"][:400]).lower()
        return sum(1 for w in ws if w[:5] in text) + (f["designs"] or 0) / 100
    return max(brand.families, key=score)


def _points(brief: str) -> list[str]:
    """Items the brief lists: numbered/bulleted lines, or a comma list after a colon."""
    lines = [re.sub(r"^\s*(?:[-*•]|\d+[.)])\s*", "", l).strip() for l in brief.splitlines() if re.match(r"^\s*(?:[-*•]|\d+[.)])\s+", l)]
    if lines:
        return lines
    m = re.search(r":\s*(.+)$", brief.strip(), re.S)
    if m and m.group(1).count(",") >= 2:
        return [p.strip(" .") for p in re.split(r",|\band\b", m.group(1)) if p.strip(" .")]
    return []


def _keywords(words):
    return [w for w in words if w not in STOP and len(w) > 2 and not w.isdigit()]


def _image_queries(words, brand: Brand) -> list[str]:
    kw = _keywords(words)
    base = " ".join(kw[:3]) or "business team"
    return list(dict.fromkeys([base, " ".join(kw[:2]) + " office" if kw else "modern office", "abstract " + (kw[0] if kw else "technology")]))


def _icon_query(point: str) -> str:
    kw = _keywords(re.findall(r"[a-z]+", point.lower()))
    return kw[0] if kw else point.split()[0].lower()


def _checklist(brand: Brand, width, height, m) -> list[str]:
    out = [f"Canvas {width} x {height or 'auto'}; text stays >= {m}px from the edges.",
           f"Fonts: {', '.join(brand.fonts) or 'the brand font'} only; use the text styles above.",
           f"Colours only from the palette ({len(brand.palette)} tokens); photos colour-graded to the brand.",
           f"Copy in {brand.casing} case."]
    if brand.logo:
        out.append(f"Logo: {brand.logo.get('description', '')} at {brand.logo.get('position', 'top-left')}.")
    locked = re.search(r"## Locked.*?\n(.*?)(?=\n## |\Z)", brand.rules, re.S)
    if locked:
        out += [l.strip() for l in locked.group(1).splitlines() if re.match(r"\s*[A-Z]+\d+\.", l)][:10]
    return out
