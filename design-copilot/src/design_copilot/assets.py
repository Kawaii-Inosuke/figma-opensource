"""Asset agent: the design LLM says what it needs ("a photo of bankers reviewing a report, landscape, for the bottom
band"; "an icon for validation"), and this fetches all of it in parallel, before any drawing starts:

- images: search every free source, rank by relevance + quality + how close the colours already are to the brand,
  download the best one (falling back to the next if a download fails), and bake a preview with the grade it will
  get on the canvas, so the LLM sees the photo the way it will look in the design. 2 alternatives come back too.
- icons: search the brand's icon style, recolour the best match to the brand's icon colour and stroke, plus 3
  alternatives.
- one contact sheet (JPEG) showing everything with its name, so the LLM can look before placing.

No LLM: the choice of WHAT to fetch is the design LLM's; the searching, ranking, grading and checking is this script's.
"""
from __future__ import annotations

import hashlib
import time
from concurrent.futures import ThreadPoolExecutor
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont, ImageOps

from . import grade, icons, images
from .brand import Brand, _px
from .net import CACHE, get

ALTERNATIVES = 2
ICON_ALTERNATIVES = 3


def fetch_assets(brand: Brand, image_needs: list[dict] | None = None, icon_needs: list[dict] | None = None) -> dict:
    image_needs = [_need(n, "image", i) for i, n in enumerate(image_needs or [])]
    icon_needs = [_need(n, "icon", i) for i, n in enumerate(icon_needs or [])]
    t0 = time.time()
    with ThreadPoolExecutor(8) as ex:
        img_jobs = [ex.submit(_one_image, brand, n) for n in image_needs]
        ico_jobs = [ex.submit(_one_icon, brand, n) for n in icon_needs]
        imgs = [j.result() for j in img_jobs]
        icos = [j.result() for j in ico_jobs]
    sheet = _sheet(imgs, icos, brand)
    return {"images": imgs, "icons": icos, "sheet": sheet, "seconds": round(time.time() - t0, 1),
            "missing": [x["name"] for x in imgs + icos if x.get("error")]}


def _need(n, kind: str, i: int) -> dict:
    if isinstance(n, str):
        n = {"query": n}
    n = dict(n)
    n.setdefault("name", f"{kind}{i + 1}")
    if not n.get("query"):
        raise ValueError(f"{kind} need {n['name']!r} has no query")
    return n


# ── images ───────────────────────────────────────────────────────────────────────────────────────────

def _one_image(brand: Brand, need: dict) -> dict:
    out = {"name": need["name"], "query": need["query"], "use": need.get("use", "")}
    try:
        # Free sources match every word, so long LLM queries often find nothing: retry with fewer words.
        # Pool the first two variants that return anything, then rank everything against the FULL request, so a photo
        # whose title shares one word ("financial report" -> a 1977 steelworks report) loses to one matching more.
        pool, used, res = {}, [], {"results": [], "errors": {}, "sources": images.providers()}
        for q in _simpler(need["query"]):
            r = images.search(q, need.get("orientation"), n=10, kind=need.get("kind", "photo"))
            res["errors"].update(r["errors"])
            if r["results"]:
                used.append(q)
                for x in r["results"]:
                    pool.setdefault(x["url"], x)
            if len(used) == 2:
                break
        out["searched_as"] = used
        words = {w for w in need["query"].lower().split() if w not in FILLER and len(w) > 2}
        for x in pool.values():
            text = (x["title"] + " " + " ".join(x.get("tags", []))).lower()
            hit = sum(1 for w in words if w[:5] in text) / max(1, len(words))
            x["score"] = round(x["score"] + 1.5 * hit - (0.6 if re_year(x["title"]) else 0), 3)  # old archive scans rarely fit
        cands = sorted(pool.values(), key=lambda x: -x["score"])[:10]
        res["results"] = cands
        if not cands:
            return {**out, "error": f"no results ({', '.join(f'{k}: {v}' for k, v in res['errors'].items()) or 'try simpler words'})"}
        with ThreadPoolExecutor(6) as ex:
            fits = list(ex.map(lambda r: _fit(r, brand), cands))
        for r, f in zip(cands, fits):
            r["brand_fit"] = f
        cands.sort(key=lambda r: -(r["score"] + (r["brand_fit"] or 0)))
        chosen, err = None, ""
        for r in cands[:4]:  # the best one that actually downloads and opens
            try:
                got = images.fetch(r)
                Image.open(got["path"]).verify()
                chosen = {**r, "path": got["path"], "credit": got["credit"]}
                break
            except Exception as e:  # noqa: BLE001
                err = str(e)[:150]
        if not chosen:
            return {**out, "error": f"downloads failed: {err}"}
        g = grade.auto(brand, need.get("background"), need.get("family"))
        mode = need.get("grade") or g["recommended"]
        recipe = g["options"].get(mode, g["recipe"]) if mode != "none" else None
        preview = grade.bake(chosen["path"], recipe, max_side=900)["path"] if recipe else chosen["path"]
        alts = [r for r in cands if r is not chosen and r.get("url") != chosen.get("url")][:ALTERNATIVES]
        return {**out, "chosen": _slim(chosen), "path": chosen["path"], "preview": preview,
                "grade": {"mode": mode, "why": g["why"]} if recipe else {"mode": "none"},
                "alternatives": [_slim(a) for a in alts], "sources": res["sources"]}
    except Exception as e:  # noqa: BLE001 - one bad need must not sink the others
        return {**out, "error": f"{type(e).__name__}: {e}"[:200]}


FILLER = set("a an the of for with and in on at to by from about reviewing looking using showing working".split())


def re_year(title: str) -> bool:
    import re

    return bool(re.search(r"\b(18|19)\d\d\b", title or ""))


def _simpler(q: str) -> list[str]:
    """'bank analyst reviewing financial report' -> itself, 'bank analyst financial report', 'financial report',
    'bank analyst', 'report': the full query first, then shorter ones that still carry the nouns."""
    words = q.split()
    core = [w for w in words if w.lower() not in FILLER] or words
    out = [q, " ".join(core), " ".join(core[-2:]), " ".join(core[:2]), core[-1]]
    return list(dict.fromkeys(x for x in out if x))


def _fit(r, brand):
    try:
        return grade.brand_fit(Image.open(BytesIO(get(r["thumb"] or r["url"], timeout=15, retries=0))), brand)
    except Exception:  # noqa: BLE001
        return None


def _slim(r: dict) -> dict:
    keep = ("source", "id", "title", "url", "thumb", "width", "height", "author", "license", "page_url", "attribution", "brand_fit", "score")
    return {k: r.get(k) for k in keep if k in r}


# ── icons ────────────────────────────────────────────────────────────────────────────────────────────

def _one_icon(brand: Brand, need: dict) -> dict:
    out = {"name": need["name"], "query": need["query"], "use": need.get("use", "")}
    try:
        style = need.get("style") or brand.icon.get("style", "line")
        found = icons.search(need["query"], style, n=1 + ICON_ALTERNATIVES)["icons"]
        if not found and " " in need["query"]:  # "risk assessment" -> try the last, most concrete word
            found = icons.search(need["query"].split()[-1], style, n=1 + ICON_ALTERNATIVES)["icons"]
        if not found:
            return {**out, "error": "no icon found; try a simpler noun (e.g. 'shield', 'chart', 'bank')"}
        color = need.get("color") or brand.icon.get("color") or "#000000"
        got = icons.fetch(found[0]["icon"], color, 96, brand.icon.get("stroke"))
        return {**out, "icon": found[0]["icon"], "path": got["path"], "color": color, "license": got["license"],
                "alternatives": [f["icon"] for f in found[1:]]}
    except Exception as e:  # noqa: BLE001
        return {**out, "error": f"{type(e).__name__}: {e}"[:200]}


# ── contact sheet ────────────────────────────────────────────────────────────────────────────────────

def _font(size):
    for f in ("arial.ttf", "DejaVuSans.ttf"):
        try:
            return ImageFont.truetype(f, size)
        except OSError:
            continue
    return ImageFont.load_default()


def _sheet(imgs: list[dict], icos: list[dict], brand: Brand) -> str | None:
    if not imgs and not icos:
        return None
    W, PAD, BIG, SMALL = 1200, 16, 360, 170
    f, fs = _font(18), _font(14)
    rows = []
    for x in imgs:  # one row per image need: graded preview, then the alternatives (ungraded thumbs)
        row = Image.new("RGB", (W, BIG + 2 * PAD + 26), "#F4F5F7")
        d = ImageDraw.Draw(row)
        d.text((PAD, 6), f"{x['name']}: {x['query']}" + (f"  ({x['use']})" if x.get("use") else ""), fill="#111", font=f)
        if x.get("error"):
            d.text((PAD, 60), "NOT FOUND: " + x["error"], fill="#B00020", font=f)
        else:
            _paste(row, x["preview"], (PAD, 30), (BIG * 16 // 10, BIG))
            d.text((PAD, BIG + 32), f"chosen, graded {x['grade']['mode']} · {x['chosen']['source']} · {x['chosen']['license']}", fill="#333", font=fs)
            ax = PAD + BIG * 16 // 10 + PAD
            for i, a in enumerate(x["alternatives"]):
                try:
                    _paste(row, BytesIO(get(a["thumb"] or a["url"], timeout=15, retries=0)), (ax, 30), (SMALL * 3 // 2, SMALL))
                except Exception:  # noqa: BLE001
                    d.rectangle((ax, 30, ax + SMALL * 3 // 2, 30 + SMALL), outline="#999")
                d.text((ax, 32 + SMALL), f"alt {x['name']}.{i + 2}", fill="#333", font=fs)
                ax += SMALL * 3 // 2 + PAD
        rows.append(row)
    if icos:
        tile = 162  # 4 icons per half row: 88px icon + room for a two-line label
        groups = list(icos)
        lines = (len(groups) + 1) // 2
        sec = Image.new("RGB", (W, lines * (tile + 30) + 30), "#FFFFFF")
        d = ImageDraw.Draw(sec)
        d.text((PAD, 6), "Icons (brand colour + stroke). First = chosen; the others are alternatives.", fill="#111", font=f)
        for k, x in enumerate(groups):
            ox, oy = PAD + (k % 2) * (W // 2), 32 + (k // 2) * (tile + 30)
            d.text((ox, oy), f"{x['name']}: {x['query']}", fill="#111", font=fs)
            if x.get("error"):
                d.text((ox, oy + 30), "NOT FOUND", fill="#B00020", font=f)
                continue
            for j, name in enumerate([x["icon"]] + x["alternatives"][:3]):
                try:
                    p = x["path"] if j == 0 else icons.fetch(name, x["color"], 96, brand.icon.get("stroke"))["path"]
                    _paste(sec, _svg_png(p, 88), (ox + j * 140 + 20, oy + 20), (88, 88))
                except Exception:  # noqa: BLE001
                    pass
                d.text((ox + j * 140, oy + 114), "CHOSEN" if j == 0 else f"{x['name']}.{j + 1}", fill="#000" if j == 0 else "#444", font=_font(12))
                d.text((ox + j * 140, oy + 130), name[:21], fill="#555", font=_font(11))
        rows.append(sec)
    out = Image.new("RGB", (W, sum(r.height for r in rows)), "white")
    y = 0
    for r in rows:
        out.paste(r, (0, y)); y += r.height
    key = hashlib.sha1(repr([(x["name"], x.get("path")) for x in imgs + icos]).encode()).hexdigest()[:10]
    dest = CACHE / "sheets" / f"assets-{key}.jpg"
    dest.parent.mkdir(parents=True, exist_ok=True)
    out.save(dest, quality=82)
    return str(dest)


def _paste(canvas: Image.Image, src, xy, box):
    im = ImageOps.exif_transpose(Image.open(src))
    im = im.convert("RGBA")
    im.thumbnail(box)
    canvas.paste(im, xy, im)


def _svg_png(path: str, px: int) -> BytesIO:
    import pymupdf as fitz

    doc = fitz.open(path)
    page = doc[0]
    z = px / max(page.rect.width, page.rect.height)
    pix = page.get_pixmap(matrix=fitz.Matrix(z, z), alpha=True)
    return BytesIO(pix.tobytes("png"))


def logo(brand: Brand, background: str | None) -> dict:
    """The brand's logo file for this background (light logo on light backgrounds, dark on dark)."""
    from .color import luminance

    files = (brand.logo or {}).get("files") or {}
    if not files:
        raise ValueError(f"{brand.id} has no logo files (add logo.files in DESIGN.md)")
    dark_bg = background is not None and luminance(background) < 0.35
    rel = files.get("dark" if dark_bg else "light") or next(iter(files.values()))
    path = (Path(brand.meta.get("_dir", "")) / rel) if brand.meta.get("_dir") else None
    return {"path": str(path), "variant": "dark" if dark_bg else "light", "position": brand.logo.get("position", "top-left"),
            "height": _px(brand.logo.get("height"))}
