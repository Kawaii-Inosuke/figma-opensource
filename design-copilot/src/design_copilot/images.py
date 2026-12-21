"""Image agent: finds photos for a design on free sources and downloads them with their licence.

Keyless by default:
  openverse   CC-licensed images from Flickr, Wikimedia and museums (https://openverse.org); commercial-use filter on
  wikimedia   Wikimedia Commons
Used first when their free key is set (plain download keys, not LLM keys; better for corporate/stock looks):
  pexels      PEXELS_API_KEY        https://www.pexels.com/api/
  unsplash    UNSPLASH_ACCESS_KEY   https://unsplash.com/developers
  pixabay     PIXABAY_API_KEY       https://pixabay.com/api/docs/   (also has illustrations and 3D-style images)
"""
from __future__ import annotations

import hashlib
import json
import os
import re
from pathlib import Path

from .net import CACHE, get, get_json

QUALITY = {"pexels": 1.0, "unsplash": 1.0, "pixabay": 0.9, "openverse": 0.6, "wikimedia": 0.5}


def providers() -> list[str]:
    out = [p for p, k in (("pexels", "PEXELS_API_KEY"), ("unsplash", "UNSPLASH_ACCESS_KEY"), ("pixabay", "PIXABAY_API_KEY")) if os.environ.get(k)]
    return out + ["openverse", "wikimedia"]


def search(query: str, orientation: str | None = None, n: int = 12, kind: str = "photo") -> dict:
    """Ranked results from every available source. orientation: landscape | portrait | square."""
    results, errors = [], {}
    for p in providers():
        try:
            results += globals()[f"_{p}"](query, orientation, kind)
        except Exception as e:  # noqa: BLE001 - one source down shouldn't stop the others
            errors[p] = str(e)[:200]
        if len([r for r in results if QUALITY[r["source"]] >= 0.9]) >= n:
            break  # the key-based sources already gave enough good ones
    words = set(re.findall(r"[a-z]{3,}", query.lower()))
    for r in results:
        w, h = r["width"] or 1, r["height"] or 1
        ratio = w / h
        orient = 1.0 if not orientation else {"landscape": ratio > 1.15, "portrait": ratio < 0.87, "square": 0.87 <= ratio <= 1.15}[orientation] * 1.0
        res = min(1.0, min(w, h) / 1200)
        rel = len(words & set(re.findall(r"[a-z]{3,}", (r["title"] + " " + " ".join(r.get("tags", []))).lower()))) / max(1, len(words))
        r["score"] = round(QUALITY[r["source"]] * 2 + orient + res + rel, 3)
    results.sort(key=lambda r: -r["score"])
    return {"query": query, "sources": providers(), "errors": errors, "results": results[:n]}


def fetch(result: dict) -> dict:
    """Download a search result into the cache; records its licence and credit in cache/credits.json."""
    folder = CACHE / "images"
    folder.mkdir(parents=True, exist_ok=True)
    ext = re.search(r"\.(jpe?g|png|webp)(?:\?|$)", result["url"].lower())
    name = f"{result['source']}-{hashlib.sha1(result['url'].encode()).hexdigest()[:12]}.{ext.group(1) if ext else 'jpg'}"
    path = folder / name
    if not path.exists():
        path.write_bytes(get(result["url"], timeout=60))
    credits = CACHE / "credits.json"
    data = json.loads(credits.read_text(encoding="utf-8")) if credits.exists() else {}
    data[name] = {k: result.get(k) for k in ("source", "title", "author", "license", "page_url", "attribution")}
    credits.write_text(json.dumps(data, indent=1), encoding="utf-8")
    return {"path": str(path), "credit": data[name]}


# ── sources ──────────────────────────────────────────────────────────────────────────────────────────

def _r(source, id_, title, url, thumb, w, h, author, license_, page, tags=()):
    attribution = f"{title or 'Image'} by {author or 'unknown'} ({license_}) via {source}"
    return {"source": source, "id": str(id_), "title": title or "", "url": url, "thumb": thumb, "width": w or 0, "height": h or 0,
            "author": author or "", "license": license_, "page_url": page, "attribution": attribution, "tags": list(tags)}


def _openverse(q, orientation, kind):
    p = {"q": q, "license_type": "commercial", "page_size": 20, "mature": "false",
         "category": "illustration" if kind == "illustration" else "photograph",
         "aspect_ratio": {"landscape": "wide", "portrait": "tall", "square": "square"}.get(orientation or "")}
    data = get_json("https://api.openverse.org/v1/images/", p)
    return [_r("openverse", x["id"], x.get("title"), x["url"], x.get("thumbnail"), x.get("width"), x.get("height"),
               x.get("creator"), _cc(x.get("license", ""), x.get("license_version", "")), x.get("foreign_landing_url"),
               [t.get("name", "") for t in x.get("tags") or []]) for x in data.get("results", []) if x.get("url")]


def _cc(code: str, version: str) -> str:
    code = (code or "").lower()
    if code in ("cc0", "pdm"):
        return "CC0 (public domain)" if code == "cc0" else "Public domain"
    return f"CC {code.upper()} {version}".strip()


def _wikimedia(q, orientation, kind):
    data = get_json("https://commons.wikimedia.org/w/api.php", {
        "action": "query", "generator": "search", "gsrsearch": q, "gsrnamespace": 6, "gsrlimit": 20, "prop": "imageinfo",
        "iiprop": "url|size|extmetadata|mime", "iiurlwidth": 1800, "format": "json"})
    out = []
    for page in (data.get("query") or {}).get("pages", {}).values():
        ii = (page.get("imageinfo") or [{}])[0]
        if not ii.get("mime", "").startswith("image/") or ii.get("mime") == "image/svg+xml":
            continue
        meta = ii.get("extmetadata") or {}
        lic = (meta.get("LicenseShortName") or {}).get("value", "see page")
        author = re.sub("<[^>]+>", "", (meta.get("Artist") or {}).get("value", ""))[:80]
        out.append(_r("wikimedia", page.get("pageid"), page.get("title", "").removeprefix("File:"), ii.get("thumburl") or ii.get("url"),
                      ii.get("thumburl"), ii.get("thumbwidth") or ii.get("width"), ii.get("thumbheight") or ii.get("height"),
                      author, lic, ii.get("descriptionurl")))
    return out


def _pexels(q, orientation, kind):
    data = get_json("https://api.pexels.com/v1/search", {"query": q, "per_page": 20, "orientation": orientation},
                    {"Authorization": os.environ["PEXELS_API_KEY"]})
    return [_r("pexels", x["id"], x.get("alt"), x["src"]["large2x"], x["src"]["medium"], x["width"], x["height"],
               x.get("photographer"), "Pexels License (free, no attribution required)", x.get("url")) for x in data.get("photos", [])]


def _unsplash(q, orientation, kind):
    data = get_json("https://api.unsplash.com/search/photos", {"query": q, "per_page": 20, "orientation": {"square": "squarish"}.get(orientation or "", orientation)},
                    {"Authorization": f"Client-ID {os.environ['UNSPLASH_ACCESS_KEY']}"})
    return [_r("unsplash", x["id"], x.get("alt_description") or x.get("description"), x["urls"]["regular"], x["urls"]["small"], x["width"], x["height"],
               (x.get("user") or {}).get("name"), "Unsplash License (free; credit appreciated)", (x.get("links") or {}).get("html"),
               [t.get("title", "") for t in x.get("tags") or []]) for x in data.get("results", [])]


def _pixabay(q, orientation, kind):
    data = get_json("https://pixabay.com/api/", {"key": os.environ["PIXABAY_API_KEY"], "q": q, "per_page": 20, "safesearch": "true",
                                                "image_type": "illustration" if kind == "illustration" else "photo",
                                                "orientation": {"landscape": "horizontal", "portrait": "vertical"}.get(orientation or "", "all")})
    return [_r("pixabay", x["id"], x.get("tags"), x.get("largeImageURL"), x.get("webformatURL"), x.get("imageWidth"), x.get("imageHeight"),
               x.get("user"), "Pixabay Content License (free, no attribution required)", x.get("pageURL"), (x.get("tags") or "").split(", "))
            for x in data.get("hits", [])]
