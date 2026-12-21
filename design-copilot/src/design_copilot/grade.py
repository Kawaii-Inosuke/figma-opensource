"""Colour-grade agent: makes any photo look like the brand's own.

The same recipe works two ways:
  editable (in the app)  the designer's Figma method: a layer filled with the brand colour, the photo added on top of
                         its fills with a blend mode and opacity, plus image adjustments. It stays editable.
  baked (a new file)     the identical maths applied to the pixels (W3C blend modes), for exports or other tools.

Recipes (`mode`):
  mono      photo luminosity over the brand colour: a one-colour brand photo (dark royal-blue photo bands)
  wash      photo at partial opacity over the brand colour, slightly desaturated: a brand-tinted photo
  duotone   grey photo screened over a dark brand colour: dark brand shadows, light highlights
  multiply  grey photo multiplied onto a light brand colour: brand-coloured highlights, dark shadows
  gradient  (baked only) exact gradient map through 2-3 brand colours
"""
from __future__ import annotations

import hashlib
from pathlib import Path

import numpy as np
from PIL import Image, ImageOps

from .brand import Brand
from .color import contrast, darkest, hexc, lightest, luminance, rgb
from .net import CACHE

RECIPES = {
    "mono": {"blend": "luminosity", "opacity": 1.0, "filters": {"contrast": 0.15}},
    "wash": {"blend": "normal", "opacity": 0.7, "filters": {"saturation": -0.4}},
    "duotone": {"blend": "screen", "opacity": 1.0, "filters": {"saturation": -1.0, "contrast": 0.1}},
    "multiply": {"blend": "multiply", "opacity": 1.0, "filters": {"saturation": -1.0, "contrast": 0.1}},
}


def recipe(mode: str, color: str, stops: list[str] | None = None, opacity: float | None = None) -> dict:
    if mode == "gradient":
        return {"mode": "gradient", "stops": stops or [color, "#FFFFFF"]}
    r = {"mode": mode, "color": color, **{k: (dict(v) if isinstance(v, dict) else v) for k, v in RECIPES[mode].items()}}
    if opacity is not None:
        r["opacity"] = opacity
    return r


def auto(brand: Brand, background: str | None = None, family: str | None = None) -> dict:
    """The recipe that fits where the photo goes, plus the alternatives (for the LLM or the designer to pick)."""
    pal = brand.palette
    fam = next((f for f in brand.families if family and family.lower() in f["name"].lower()), None)
    vivid = [h for h in (fam["colors"] + fam["accents"] if fam else []) + list(pal.values()) if _sat(h) > 0.45 and 0.05 < luminance(h) < 0.5]
    brand_color = pal.get("primary") or (vivid[0] if vivid else darkest(pal))
    if vivid and _sat(brand_color) < 0.45:
        brand_color = vivid[0]
    # Ends of the tone range must be brand-coloured: a grey ink or pure white would just make the photo grey.
    tinted = [h for h in pal.values() if _sat(h) > 0.3]
    dark = min((h for h in tinted if luminance(h) < 0.05), key=luminance, default=None) or _darken(brand_color, 0.72)
    light = max((h for h in tinted if luminance(h) > 0.6), key=luminance, default=None) or _lighten(brand_color, 0.85)
    bg = background or (fam["colors"][0] if fam and fam["colors"] else pal.get("surface") or light)
    options = {
        "mono": recipe("mono", brand_color),
        "wash": recipe("wash", brand_color),
        "duotone": recipe("duotone", dark),
        "multiply": recipe("multiply", _lighten(brand_color, 0.75)),
        "gradient": recipe("gradient", brand_color, [dark, brand_color, light if contrast(light, dark) > 3 else "#FFFFFF"]),
    }
    best = "mono" if luminance(bg) < 0.2 else "wash"
    return {"recommended": best, "why": f"background {bg} is {'dark' if luminance(bg) < 0.2 else 'light'}", "recipe": options[best], "options": options}


def app_commands(layer_id, r: dict) -> list[dict]:
    """Engine commands that grade the photo already placed on top of `layer_id`'s brand-colour fill (index 1)."""
    if r["mode"] == "gradient":
        raise ValueError("gradient is baked only; use mono/wash/duotone/multiply for an editable grade")
    return [{"command": "fill.set", "params": {"ids": [layer_id], "index": 1, "blend": r["blend"], "opacity": r["opacity"]}},
            {"command": "image.adjust", "params": {"ids": [layer_id], "index": 1, "filters": r["filters"]}}]


# ── baking ───────────────────────────────────────────────────────────────────────────────────────────

def bake(path: str, r: dict, max_side: int = 2400, out: str | None = None) -> dict:
    im = ImageOps.exif_transpose(Image.open(path)).convert("RGB")
    im.thumbnail((max_side, max_side))
    a = np.asarray(im, dtype=np.float32) / 255
    if r["mode"] == "gradient":
        res = _gradient_map(a, [np.array(rgb(h), dtype=np.float32) / 255 for h in r["stops"]])
    else:
        src = _filters(a, r.get("filters", {}))
        base = np.broadcast_to(np.array(rgb(r["color"]), dtype=np.float32) / 255, a.shape)
        blended = BLEND[r["blend"]](base, src)
        res = (1 - r["opacity"]) * base + r["opacity"] * blended
    key = hashlib.sha1(f"{path}{sorted(r.items())}".encode()).hexdigest()[:12]
    dest = Path(out) if out else CACHE / "graded" / f"{Path(path).stem[:40]}-{r['mode']}-{key}.jpg"
    dest.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray((np.clip(res, 0, 1) * 255).astype(np.uint8)).save(dest, quality=90)
    return {"path": str(dest), "recipe": r, "width": im.width, "height": im.height}


def _filters(a, f):
    out = a
    s = f.get("saturation", 0)
    if s:
        grey = _lum(out)[..., None]
        out = grey + (out - grey) * (1 + s)
    c = f.get("contrast", 0)
    if c:
        out = (out - 0.5) * (1 + c) + 0.5
    e = f.get("exposure", 0)
    if e:
        out = out * (2 ** e)
    return np.clip(out, 0, 1)


def _lum(c):
    return 0.3 * c[..., 0] + 0.59 * c[..., 1] + 0.11 * c[..., 2]


def _clip_color(c):
    l = _lum(c)[..., None]
    n = c.min(axis=-1, keepdims=True)
    x = c.max(axis=-1, keepdims=True)
    c = np.where(n < 0, l + (c - l) * l / np.maximum(l - n, 1e-6), c)
    c = np.where(x > 1, l + (c - l) * (1 - l) / np.maximum(x - l, 1e-6), c)
    return c


def _set_lum(c, l):
    return _clip_color(c + (l - _lum(c))[..., None])


BLEND = {
    "normal": lambda b, s: s,
    "multiply": lambda b, s: b * s,
    "screen": lambda b, s: b + s - b * s,
    "luminosity": lambda b, s: _set_lum(b, _lum(s)),
    "color": lambda b, s: _set_lum(s, _lum(b)),
}


def _gradient_map(a, stops):
    l = np.clip(_lum(a), 0, 1)
    lo, hi = np.percentile(l, 2), np.percentile(l, 98)
    l = np.clip((l - lo) / max(hi - lo, 1e-3), 0, 1)
    pos = l * (len(stops) - 1)
    i = np.minimum(pos.astype(int), len(stops) - 2)
    t = (pos - i)[..., None]
    s = np.stack(stops)
    return s[i] * (1 - t) + s[i + 1] * t


# ── how well a photo already fits the brand ─────────────────────────────────────────────────────────

def brand_fit(path_or_img, brand: Brand) -> float:
    """0..1: share of the photo's colourful pixels whose hue is near a brand hue (neutral pixels count as fitting)."""
    im = path_or_img if isinstance(path_or_img, Image.Image) else Image.open(path_or_img)
    small = im.convert("RGB")
    small.thumbnail((96, 96))
    hsv = np.asarray(small.convert("HSV"), dtype=np.float32) / 255
    sat = hsv[..., 1] > 0.25
    if sat.mean() < 0.05:
        return 0.9
    hues = hsv[..., 0][sat] * 360
    brand_hues = [_hue(h) for h in brand.palette.values() if _sat(h) > 0.3]
    if not brand_hues:
        return 0.5
    d = np.min([np.minimum(abs(hues - bh), 360 - abs(hues - bh)) for bh in brand_hues], axis=0)
    return float(round((d < 30).mean() * sat.mean() + (1 - sat.mean()), 3))


def _hue(h):
    import colorsys
    r, g, b = (x / 255 for x in rgb(h))
    return colorsys.rgb_to_hls(r, g, b)[0] * 360


def _sat(h):
    import colorsys
    r, g, b = (x / 255 for x in rgb(h))
    _, l, s = colorsys.rgb_to_hls(r, g, b)
    return s if 0.08 < l < 0.92 else 0.0


def _darken(h, t):
    return hexc(np.array(rgb(h), dtype=np.float32) * (1 - t))


def _lighten(h, t):
    c = np.array(rgb(h), dtype=np.float32)
    return hexc(c + (255 - c) * t)
