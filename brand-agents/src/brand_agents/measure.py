"""Deterministic measurements of a client's past work. No model is involved: these are the facts the
agents reason over, so a small model never has to guess a hex value, a font name or a canvas size.

Inputs: JPG/JPEG/PNG/WEBP rasters, SVG, PDF (each page is a design). Everything returns plain dicts.
"""
from __future__ import annotations

import colorsys
import io
import math
import re
import xml.etree.ElementTree as ET
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont, ImageOps

RASTER = {".jpg", ".jpeg", ".png", ".webp"}
VECTOR = {".svg"}
DOCS = {".pdf"}
SKIP_DIRS = re.compile(r"(?i)^(delete|deleted|old|raw|raw clips.*|reference.*|ref|stock.*|__macosx)$")
Image.MAX_IMAGE_PIXELS = 200_000_000


# ── collecting ──────────────────────────────────────────────────────────────────────────────────────

@dataclass
class Design:
    """One design: a raster file, an SVG, or one page of a PDF."""
    path: Path
    page: int | None = None
    kind: str = "raster"
    label: str = ""

    def key(self) -> str:
        base = self.path.name if self.label in ("", ".") else f"{self.label}/{self.path.name}".replace("\\", "/")
        return base + (f" p{self.page + 1}" if self.page is not None else "")


def collect(folder: str | Path, max_pdf_pages: int = 6) -> list[Design]:
    """Every design under `folder`, skipping folders named delete/raw/reference/stock (not the client's work)."""
    import pymupdf as fitz

    root = Path(folder)
    out: list[Design] = []
    for p in sorted(root.rglob("*")):
        if not p.is_file() or any(SKIP_DIRS.match(part) for part in p.relative_to(root).parts[:-1]):
            continue
        ext = p.suffix.lower()
        label = str(p.relative_to(root).parent)
        if ext in RASTER:
            out.append(Design(p, None, "raster", label))
        elif ext in VECTOR:
            out.append(Design(p, None, "svg", label))
        elif ext in DOCS:
            try:
                with fitz.open(p) as doc:
                    for i in range(min(len(doc), max_pdf_pages)):
                        out.append(Design(p, i, "pdf", label))
            except Exception:  # noqa: BLE001 - a broken PDF is skipped, not fatal
                continue
    return out


def render(d: Design, max_side: int = 1400) -> Image.Image:
    """The design as an RGB image (PDF pages rendered, SVG via its embedded raster fallback if any)."""
    if d.kind == "pdf":
        import pymupdf as fitz

        with fitz.open(d.path) as doc:
            page = doc[d.page or 0]
            zoom = max_side / max(page.rect.width, page.rect.height)
            pix = page.get_pixmap(matrix=fitz.Matrix(zoom, zoom), alpha=False)
            return Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
    if d.kind == "svg":
        import pymupdf as fitz

        with fitz.open(stream=d.path.read_bytes(), filetype="svg") as doc:
            page = doc[0]
            zoom = max_side / max(page.rect.width, page.rect.height)
            pix = page.get_pixmap(matrix=fitz.Matrix(zoom, zoom), alpha=False)
            return Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
    im = Image.open(d.path)
    im = ImageOps.exif_transpose(im).convert("RGB")
    im.thumbnail((max_side, max_side))
    return im


def native_size(d: Design) -> tuple[int, int]:
    if d.kind == "raster":
        with Image.open(d.path) as im:
            return ImageOps.exif_transpose(im).size
    if d.kind == "pdf":
        import pymupdf as fitz

        with fitz.open(d.path) as doc:
            r = doc[d.page or 0].rect
            return round(r.width), round(r.height)
    root = ET.parse(d.path).getroot()
    vb = (root.get("viewBox") or "").split()
    if len(vb) == 4:
        return round(float(vb[2])), round(float(vb[3]))
    return round(_num(root.get("width")) or 0), round(_num(root.get("height")) or 0)


# ── colour ──────────────────────────────────────────────────────────────────────────────────────────

def hexc(rgb) -> str:
    return "#{:02X}{:02X}{:02X}".format(*[int(round(c)) for c in rgb[:3]])


def rgb_of(h: str) -> tuple[int, int, int]:
    h = h.lstrip("#")
    return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)


def _lab(rgb):
    def lin(c):
        c /= 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    r, g, b = (lin(c) for c in rgb)
    x, y, z = (r * 0.4124 + g * 0.3576 + b * 0.1805) / 0.95047, r * 0.2126 + g * 0.7152 + b * 0.0722, (r * 0.0193 + g * 0.1192 + b * 0.9505) / 1.08883
    f = lambda t: t ** (1 / 3) if t > 0.008856 else 7.787 * t + 16 / 116  # noqa: E731
    return 116 * f(y) - 16, 500 * (f(x) - f(y)), 200 * (f(y) - f(z))


def delta_e(a, b) -> float:
    return math.dist(_lab(a), _lab(b))


def image_colors(im: Image.Image, k: int = 16) -> list[dict]:
    """Main colours of one image with the share of pixels each covers (anti-aliasing merged away)."""
    small = im.copy()
    small.thumbnail((320, 320))
    q = small.quantize(colors=k, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    pal = q.getpalette()[: k * 3]
    counts = sorted(q.getcolors(), reverse=True)
    total = sum(c for c, _ in counts)
    out = []
    for c, idx in counts:
        rgb = tuple(pal[idx * 3: idx * 3 + 3])
        out.append({"hex": hexc(rgb), "share": c / total})
    return _merge(out, 6.0)


def _merge(cols: list[dict], tol: float) -> list[dict]:
    merged: list[dict] = []
    for c in sorted(cols, key=lambda c: -c["share"]):
        for m in merged:
            if delta_e(rgb_of(m["hex"]), rgb_of(c["hex"])) < tol:
                m["share"] += c["share"]
                break
        else:
            merged.append(dict(c))
    return merged


def describe_color(h: str) -> str:
    r, g, b = (c / 255 for c in rgb_of(h))
    hh, l, s = colorsys.rgb_to_hls(r, g, b)
    if s < 0.12 or l < 0.06 or l > 0.97:
        return "white" if l > 0.93 else "black" if l < 0.12 else "grey"
    names = [(15, "red"), (40, "orange"), (65, "yellow"), (160, "green"), (195, "teal"), (255, "blue"), (290, "purple"), (335, "pink"), (360, "red")]
    deg = hh * 360
    name = next(n for lim, n in names if deg <= lim)
    return ("dark " if l < 0.3 else "light " if l > 0.75 else "") + name


def corpus_colors(per_design: list[list[dict]], tol: float = 9.0) -> list[dict]:
    """Colours across all designs: how much area they cover on average and in how many designs they appear."""
    clusters: list[dict] = []
    for i, cols in enumerate(per_design):
        for c in cols:
            if c["share"] < 0.004:
                continue
            for cl in clusters:
                if delta_e(rgb_of(cl["hex"]), rgb_of(c["hex"])) < tol:
                    cl["area"] += c["share"]
                    cl["designs"].add(i)
                    if c["share"] > cl["_best"]:
                        cl["hex"], cl["_best"] = c["hex"], c["share"]
                    break
            else:
                clusters.append({"hex": c["hex"], "area": c["share"], "designs": {i}, "_best": c["share"]})
    n = max(1, len(per_design))
    out = [{"hex": c["hex"], "name": describe_color(c["hex"]), "avg_area_pct": round(100 * c["area"] / n, 2),
            "in_designs_pct": round(100 * len(c["designs"]) / n)} for c in clusters]
    out.sort(key=lambda c: -(c["avg_area_pct"] + c["in_designs_pct"] / 10))
    return out


def saturation(h: str) -> float:
    r, g, b = (c / 255 for c in rgb_of(h))
    _, l, s = colorsys.rgb_to_hls(r, g, b)
    return s if 0.15 < l < 0.9 else 0.0


def vivid_hues(im: Image.Image, bin_deg: int = 15) -> list[dict]:
    """Saturated colours by hue, however little area they cover (a highlighted word, a logo dot).
    Quantising a whole image to 16 colours drops these when one hue dominates; a hue histogram keeps them."""
    import numpy as np

    small = im.copy()
    small.thumbnail((400, 400))
    rgb = np.asarray(small.convert("RGB"), dtype=float) / 255
    hsv = np.asarray(small.convert("HSV"), dtype=float) / 255
    mask = (hsv[..., 1] > 0.5) & (hsv[..., 2] > 0.45)
    total = mask.size
    out = []
    if not mask.any():
        return out
    hue = (hsv[..., 0] * 360)[mask]
    px = rgb[mask]
    bins = (hue // bin_deg).astype(int)
    for b in np.unique(bins):
        sel = bins == b
        share = sel.sum() / total
        if share < 0.0005:
            continue
        out.append({"hex": hexc(np.median(px[sel], axis=0) * 255), "share": float(share)})
    return out


def accent_colors(per_design: list[list[dict]], main: list[dict], tol: float = 12.0) -> list[dict]:
    """Small but vivid colours that recur (highlight words, tags, logo dots): area is tiny, so the main
    palette misses them. Ranked by how many designs use them. Input: vivid_hues() per design."""
    clusters: list[dict] = []
    for i, cols in enumerate(per_design):
        for c in cols:
            if c["share"] < 0.0005 or saturation(c["hex"]) < 0.45:
                continue
            for cl in clusters:
                if delta_e(rgb_of(cl["hex"]), rgb_of(c["hex"])) < tol:
                    cl["area"] += c["share"]
                    cl["designs"].add(i)
                    if saturation(c["hex"]) > saturation(cl["hex"]):
                        cl["hex"] = c["hex"]
                    break
            else:
                clusters.append({"hex": c["hex"], "area": c["share"], "designs": {i}})
    n = max(1, len(per_design))
    big = [rgb_of(m["hex"]) for m in main[:6]]
    vivid_main = [m for m in main if saturation(m["hex"]) > 0.35]
    dom = hue_of(vivid_main[0]["hex"]) if vivid_main else None
    out = [{"hex": c["hex"], "name": describe_color(c["hex"]), "avg_area_pct": round(100 * c["area"] / n, 2),
            "in_designs_pct": round(100 * len(c["designs"]) / n)}
           for c in clusters if len(c["designs"]) >= 2 and all(delta_e(rgb_of(c["hex"]), b) > 15 for b in big)]
    # A hue far from the brand's dominant hue is what a designer calls "the accent": rank those first.
    far = lambda c: dom is not None and min(abs(hue_of(c["hex"]) - dom), 360 - abs(hue_of(c["hex"]) - dom)) > 40  # noqa: E731
    for c in out:
        c["contrasting_hue"] = far(c)
    return sorted(out, key=lambda c: -(c["in_designs_pct"] * (2.5 if c["contrasting_hue"] else 1)))[:8]


def hue_of(h: str) -> float:
    r, g, b = (c / 255 for c in rgb_of(h))
    return colorsys.rgb_to_hls(r, g, b)[0] * 360


def background_style(im: Image.Image) -> dict:
    """Solid, gradient (with direction and ends) or photo, from patches at the edges and centre."""
    small = im.copy().convert("RGB")
    small.thumbnail((200, 200))
    w, h = small.size

    def patch(cx, cy):
        x0, y0 = int(cx * (w - 8)), int(cy * (h - 8))
        box = small.crop((x0, y0, x0 + 8, y0 + 8)).resize((1, 1), Image.Resampling.BOX)
        return box.getpixel((0, 0))

    tl, tr, bl, br = patch(0, 0), patch(1, 0), patch(0, 1), patch(1, 1)
    top, bottom, left, right = patch(0.5, 0), patch(0.5, 1), patch(0, 0.5), patch(1, 0.5)
    corners = [tl, tr, bl, br]
    spread = max(delta_e(a, b) for a in corners for b in corners)
    # Photo: lots of fine detail along the edges.
    edge = small.crop((0, 0, w, max(2, h // 10))).convert("L")
    import numpy as np

    arr = np.asarray(edge, dtype=float)
    busy = float(np.abs(np.diff(arr, axis=1)).mean()) if arr.shape[1] > 1 else 0.0
    if busy > 9:
        return {"type": "photo/busy"}
    if spread < 7:
        return {"type": "solid", "color": hexc(tl)}
    vert, horiz = delta_e(top, bottom), delta_e(left, right)
    # A header/footer band on a flat page looks like a gradient at the corners; the middle tells them apart.
    mid = patch(0.5, 0.5)
    lower, upper = patch(0.5, 0.75), patch(0.5, 0.25)
    if vert > horiz and delta_e(upper, lower) < 4 and delta_e(mid, lower) < 4:
        band = "top" if delta_e(top, mid) > delta_e(bottom, mid) else "bottom"
        return {"type": "solid", "color": hexc(mid), "band": f"{band} band {hexc(top if band == 'top' else bottom)}"}
    diag1, diag2 = delta_e(tl, br), delta_e(tr, bl)
    if max(diag1, diag2) > 1.3 * max(vert, horiz):
        a, b = (tl, br) if diag1 >= diag2 else (tr, bl)
        direction = "diagonal"
    elif vert >= horiz:
        a, b, direction = top, bottom, "top→bottom"
    else:
        a, b, direction = left, right, "left→right"
    return {"type": "gradient", "direction": direction, "from": hexc(a), "to": hexc(b)}


# ── PDF / SVG exact facts ───────────────────────────────────────────────────────────────────────────

def pdf_facts(d: Design) -> dict:
    """Exact fonts, sizes and colours of the text on a PDF page, and the fills of its shapes."""
    import pymupdf as fitz

    fonts: Counter = Counter()
    text_colors: Counter = Counter()
    sizes: list[tuple[float, str, str]] = []
    fills: Counter = Counter()
    xs: list[tuple[float, float]] = []
    with fitz.open(d.path) as doc:
        page = doc[d.page or 0]
        h, w = page.rect.height, page.rect.width
        for b in page.get_text("dict")["blocks"]:
            for line in b.get("lines", []):
                for s in line.get("spans", []):
                    t = s["text"].strip()
                    if not t:
                        continue
                    x0, _, x1, _ = s["bbox"]
                    xs.append((100 * x0 / w, 100 * (w - x1) / w))
                    font = _clean_font(s["font"])
                    fonts[font] += len(t)
                    col = "#{:06X}".format(s["color"])
                    text_colors[col] += len(t)
                    sizes.append((round(s["size"], 1), font, t[:60]))
        for dr in page.get_drawings():
            if dr.get("fill"):
                fills[hexc([c * 255 for c in dr["fill"]])] += 1
    out = {"fonts": dict(fonts.most_common(8)), "text_colors": dict(text_colors.most_common(8)),
           "text_sizes_pt": _size_summary(sizes, h), "shape_fills": dict(fills.most_common(10))}
    if xs:
        out["text_margins_pct"] = {"left": round(min(a for a, _ in xs), 1), "right": round(min(b for _, b in xs), 1)}
    return out


def _clean_font(name: str) -> str:
    name = re.sub(r"^[A-Z]{6}\+", "", name)  # subset prefix ABCDEF+Inter-Bold
    return "(outlined / unnamed font)" if name.startswith("Type3") else name


def _size_summary(sizes, page_h) -> list[dict]:
    by: dict = defaultdict(lambda: {"chars": 0, "fonts": Counter(), "sample": ""})
    for size, font, text in sizes:
        e = by[size]
        e["chars"] += len(text)
        e["fonts"][font] += 1
        e["sample"] = e["sample"] or text
    out = [{"size": s, "pct_of_height": round(100 * s / page_h, 2), "chars": e["chars"], "font": e["fonts"].most_common(1)[0][0], "sample": e["sample"]}
           for s, e in by.items()]
    return sorted(out, key=lambda x: -x["size"])[:8]


def _num(v):
    if v is None:
        return None
    m = re.match(r"\s*(-?[\d.]+)", str(v))
    return float(m.group(1)) if m else None


def svg_facts(d: Design) -> dict:
    """Fonts, font sizes, fills, strokes and corner radii written in an SVG."""
    txt = d.path.read_text(errors="ignore")
    fonts = Counter(f.strip().strip("'\"").split(",")[0] for f in re.findall(r"font-family[:=]\s*[\"']?([^;\"'>]+)", txt))
    sizes = Counter(round(float(s)) for s in re.findall(r"font-size[:=]\s*[\"']?([\d.]+)", txt))
    weights = Counter(re.findall(r"font-weight[:=]\s*[\"']?(\d{3}|bold|normal)", txt))
    fills = Counter(c.upper() for c in re.findall(r"(?:fill|stop-color)[:=]\s*[\"']?(#[0-9A-Fa-f]{6})\b", txt))
    strokes = Counter(c.upper() for c in re.findall(r"stroke[:=]\s*[\"']?(#[0-9A-Fa-f]{6})\b", txt))
    radii = Counter(round(float(r)) for r in re.findall(r"\brx=[\"']([\d.]+)", txt))
    sw = Counter(round(float(s), 1) for s in re.findall(r"stroke-width[:=]\s*[\"']?([\d.]+)", txt))
    return {"fonts": dict(fonts.most_common(6)), "font_sizes": dict(sizes.most_common(10)), "font_weights": dict(weights.most_common(6)),
            "fills": dict(fills.most_common(12)), "strokes": dict(strokes.most_common(6)), "corner_radii": dict(radii.most_common(6)),
            "stroke_widths": dict(sw.most_common(5))}


# ── text (OCR) ──────────────────────────────────────────────────────────────────────────────────────

_ocr = None


def ocr(im: Image.Image) -> list[dict]:
    """Text lines with their box height as a share of the image height (≈ type scale)."""
    global _ocr
    if _ocr is None:
        from rapidocr_onnxruntime import RapidOCR
        _ocr = RapidOCR()
    import numpy as np

    res, _ = _ocr(np.asarray(im))
    out = []
    for box, text, conf in res or []:
        if conf < 0.6 or not text.strip():
            continue
        ys = [p[1] for p in box]
        xs = [p[0] for p in box]
        out.append({"text": text.strip(), "h_pct": round(100 * (max(ys) - min(ys)) / im.height, 2),
                    "x_pct": round(100 * min(xs) / im.width, 1), "y_pct": round(100 * min(ys) / im.height, 1),
                    "w_pct": round(100 * (max(xs) - min(xs)) / im.width, 1)})
    return out


def text_case(lines: list[str]) -> str:
    words = [w for l in lines for w in re.findall(r"[A-Za-z]{3,}", l)]
    if not words:
        return "n/a"
    upper = sum(w.isupper() for w in words) / len(words)
    title = sum(w[0].isupper() and not w.isupper() for w in words) / len(words)
    return "mostly UPPERCASE" if upper > 0.5 else "mostly Title Case" if title > 0.55 else "mostly sentence case"


# ── layout ──────────────────────────────────────────────────────────────────────────────────────────

def margins(im: Image.Image) -> dict:
    """Empty border around the content (share of width/height), from the background colour."""
    small = im.copy()
    small.thumbnail((400, 400))
    px = small.load()
    w, h = small.size
    bg = Counter(px[x, y] for x in (0, w - 1) for y in range(0, h, 4)).most_common(1)[0][0]
    def busy_col(x): return any(delta_e(px[x, y], bg) > 12 for y in range(0, h, 2))
    def busy_row(y): return any(delta_e(px[x, y], bg) > 12 for x in range(0, w, 2))
    left = next((x for x in range(w) if busy_col(x)), 0)
    right = next((x for x in range(w - 1, -1, -1) if busy_col(x)), w - 1)
    top = next((y for y in range(h) if busy_row(y)), 0)
    bottom = next((y for y in range(h - 1, -1, -1) if busy_row(y)), h - 1)
    return {"background": hexc(bg), "left_pct": round(100 * left / w, 1), "right_pct": round(100 * (w - 1 - right) / w, 1),
            "top_pct": round(100 * top / h, 1), "bottom_pct": round(100 * (h - 1 - bottom) / h, 1)}


def aspect_name(w: int, h: int) -> str:
    r = w / h if h else 0
    for name, v in [("1:1 square", 1), ("4:5 portrait", 0.8), ("9:16 story", 0.5625), ("16:9 landscape", 1.7778), ("1.91:1 link", 1.91), ("3:4 portrait", 0.75), ("A4 portrait", 0.707)]:
        if abs(r - v) < 0.03:
            return name
    return f"{r:.2f}:1"


# ── sheets for vision models ────────────────────────────────────────────────────────────────────────

def contact_sheet(items: list[tuple[str, Image.Image]], cols: int = 4, cell: int = 360) -> bytes:
    """A labelled grid of designs as one JPEG, so a vision model sees many at once cheaply."""
    rows = math.ceil(len(items) / cols)
    pad, lab = 10, 22
    sheet = Image.new("RGB", (cols * (cell + pad) + pad, rows * (cell + lab + pad) + pad), "white")
    draw = ImageDraw.Draw(sheet)
    try:
        font = ImageFont.truetype("arial.ttf", 14)
    except OSError:
        font = ImageFont.load_default()
    for i, (label, im) in enumerate(items):
        t = im.copy()
        t.thumbnail((cell, cell))
        x = pad + (i % cols) * (cell + pad)
        y = pad + (i // cols) * (cell + lab + pad)
        name = label if len(label) <= 44 else "…" + label[-43:]  # keep the file name, drop the folder path
        draw.text((x, y), f"{i + 1}. {name}", fill="black", font=font)
        sheet.paste(t, (x + (cell - t.width) // 2, y + lab + (cell - t.height) // 2))
    buf = io.BytesIO()
    sheet.save(buf, "JPEG", quality=82)
    return buf.getvalue()


def jpeg(im: Image.Image, max_side: int = 1100, q: int = 85) -> bytes:
    t = im.copy()
    t.thumbnail((max_side, max_side))
    buf = io.BytesIO()
    t.save(buf, "JPEG", quality=q)
    return buf.getvalue()


# ── one pass over a folder ──────────────────────────────────────────────────────────────────────────

@dataclass
class Facts:
    designs: list[dict] = field(default_factory=list)
    colors: list[dict] = field(default_factory=list)
    fonts: dict = field(default_factory=dict)
    canvases: dict = field(default_factory=dict)
    text_case: str = ""
    type_scale_pct: list[dict] = field(default_factory=list)
    margins_pct: dict = field(default_factory=dict)
    backgrounds: dict = field(default_factory=dict)
    accents: list[dict] = field(default_factory=list)
    text_margins_pct: dict = field(default_factory=dict)
    background_styles: dict = field(default_factory=dict)
    type_source: str = ""


def measure_folder(folder: str | Path, max_designs: int = 80, use_ocr: bool = True, progress=None) -> tuple[Facts, list[Design], dict]:
    """All facts for a folder. Returns (facts, designs, images by design key) — images are kept for sheets."""
    ds = collect(folder)[:max_designs]
    facts = Facts()
    per_colors, per_vivid, all_lines, heights, fonts = [], [], [], [], Counter()
    sizes, mar, bgs = Counter(), defaultdict(list), Counter()
    tmar, bstyles, pdf_heights = defaultdict(list), Counter(), []
    images: dict[str, Image.Image] = {}
    for n, d in enumerate(ds):
        if progress:
            progress(n + 1, len(ds), d.key())
        try:
            im = render(d)
        except Exception as e:  # noqa: BLE001
            facts.designs.append({"design": d.key(), "error": str(e)})
            continue
        images[d.key()] = im
        w, h = native_size(d)
        entry: dict = {"design": d.key(), "folder": d.label, "kind": d.kind, "size": [w, h], "aspect": aspect_name(w, h)}
        cols = image_colors(im)
        per_colors.append(cols)
        per_vivid.append(vivid_hues(im))
        entry["colors"] = [f"{c['hex']} {round(100 * c['share'])}%" for c in cols[:6]]
        m = margins(im)
        bgs[m.pop("background")] += 1
        for k, v in m.items():
            mar[k].append(v)
        bs = background_style(im)
        entry["background"] = bs
        bstyles[bs["type"] + (f" {bs['from']}→{bs['to']}" if bs["type"] == "gradient" else f" {bs['color']}" if bs["type"] == "solid" else "")] += 1
        if d.kind == "pdf":
            pf = pdf_facts(d)
            entry["pdf"] = pf
            for f, c in pf["fonts"].items():
                fonts[f] += c
            pdf_heights += [s["pct_of_height"] for s in pf["text_sizes_pt"] for _ in range(max(1, s["chars"] // 20))]
            for k, v in pf.get("text_margins_pct", {}).items():
                tmar[k].append(v)
        elif d.kind == "svg":
            sf = svg_facts(d)
            entry["svg"] = sf
            for f, c in sf["fonts"].items():
                fonts[f] += c
        if use_ocr and d.kind != "pdf":
            lines = ocr(im)
            entry["text"] = [l["text"] for l in lines][:14]
            entry["text_boxes"] = [{k: l[k] for k in ("text", "x_pct", "y_pct", "w_pct", "h_pct")} for l in lines[:10]]
            all_lines += [l["text"] for l in lines]
            # OCR box height ~ font size (calibrated against exact PDF sizes, scripts/calibrate_ocr.py).
            heights += [round(l["h_pct"] / OCR_BOX_TO_FONT, 2) for l in lines]
            real = [l for l in lines if len(l["text"]) >= 4]
            if real:
                tmar["left"].append(min(l["x_pct"] for l in real))
                tmar["right"].append(max(0.0, min(100 - l["x_pct"] - l["w_pct"] for l in real)))
        elif d.kind == "pdf":
            all_lines += [s["sample"] for s in entry["pdf"]["text_sizes_pt"]]
            heights += [s["pct_of_height"] for s in entry["pdf"]["text_sizes_pt"]]
        sizes[f"{w}x{h} ({entry['aspect']})"] += 1
        facts.designs.append(entry)
    facts.colors = corpus_colors(per_colors)[:16]
    facts.accents = accent_colors(per_vivid, facts.colors)
    facts.fonts = dict(fonts.most_common(10))
    facts.canvases = dict(sizes.most_common(8))
    facts.text_case = text_case(all_lines)
    # Exact PDF sizes beat OCR estimates when there are enough of them.
    if len(pdf_heights) >= 12:
        facts.type_scale_pct, facts.type_source = _type_scale(pdf_heights), "exact (PDF text)"
    else:
        facts.type_scale_pct, facts.type_source = _type_scale(heights), "estimated from OCR (about +-10%)"
    facts.margins_pct = {k: round(sorted(v)[len(v) // 2], 1) for k, v in mar.items() if v}
    facts.text_margins_pct = {k: round(sorted(v)[len(v) // 2], 1) for k, v in tmar.items() if v}
    facts.backgrounds = dict(bgs.most_common(6))
    facts.background_styles = dict(bstyles.most_common(10))
    return facts, ds, images


OCR_BOX_TO_FONT = 1.12  # OCR box / font size: 1.02 on Aptiva PDFs (Poppins), ~1.25 on FCC (Inter); split the difference


def _type_scale(heights: list[float]) -> list[dict]:
    """Group text heights (share of canvas height) into the few sizes the brand really uses."""
    hs = sorted(h for h in heights if h > 0.3)
    groups: list[list[float]] = []
    for h in hs:
        if groups and h <= groups[-1][0] * 1.18:
            groups[-1].append(h)
        else:
            groups.append([h])
    out = [{"text_height_pct": round(sorted(g)[len(g) // 2], 2), "lines": len(g)} for g in groups if len(g) >= 2]
    return sorted(out, key=lambda g: -g["text_height_pct"])[:6]
