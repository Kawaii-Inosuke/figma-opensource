"""JSON-lines worker for the canvas MCP: one request per line on stdin {id, method, params}, one reply per line on
stdout {id, result} | {id, error}. Started once by the MCP and kept warm."""
from __future__ import annotations

import json
import sys
import traceback
from concurrent.futures import ThreadPoolExecutor

from . import assets, brand as B, grade, icons, images, observer, planner
from .net import get

_brands: dict[str, tuple[float, B.Brand]] = {}


def brand(id_: str) -> B.Brand:
    p = B.DS_ROOT / id_ / "DESIGN.md"
    mtime = p.stat().st_mtime if p.exists() else 0
    if id_ not in _brands or _brands[id_][0] != mtime:
        _brands[id_] = (mtime, B.load(id_))
    return _brands[id_][1]


def find_images(query, orientation=None, n=8, design_system=None, kind="photo"):
    res = images.search(query, orientation, n=max(n, 8), kind=kind)
    if design_system and res["results"]:
        b = brand(design_system)
        from io import BytesIO
        from PIL import Image

        def fit(r):
            try:
                r["brand_fit"] = grade.brand_fit(Image.open(BytesIO(get(r["thumb"] or r["url"], timeout=15, retries=0))), b)
            except Exception:  # noqa: BLE001
                r["brand_fit"] = None
            return r
        with ThreadPoolExecutor(6) as ex:
            res["results"] = list(ex.map(fit, res["results"]))
        # Photos whose colours already sit near the brand need less grading: nudge them up.
        res["results"].sort(key=lambda r: -(r["score"] + (r["brand_fit"] or 0)))
    res["results"] = res["results"][:n]
    return res


def get_image(result):
    return images.fetch(result)


def grade_options(design_system, background=None, family=None):
    return grade.auto(brand(design_system), background, family)


def grade_image(path, design_system=None, mode=None, color=None, background=None, family=None):
    if design_system:
        opts = grade.auto(brand(design_system), background, family)
        r = opts["options"][mode] if mode else opts["recipe"]
    else:
        if not color:
            raise ValueError("pass design_system (the brand's colours are used) or color")
        r = grade.recipe(mode or "mono", color)
    if color and r["mode"] != "gradient":
        r = {**r, "color": color}
    return grade.bake(path, r)


def editable_grade(layer_id, design_system, mode=None, background=None, family=None, color=None):
    opts = grade.auto(brand(design_system), background, family)
    r = dict(opts["options"][mode] if mode else opts["recipe"])
    if color:
        r["color"] = color
    return {"recipe": r, "base_color": r["color"], "commands": grade.app_commands(layer_id, r)}


def find_icons(query, style=None, n=12, design_system=None):
    if design_system and not style:
        style = brand(design_system).icon.get("style", "line")
    return icons.search(query, style or "line", n)


def get_icon(icon, color=None, size=96, stroke=None, design_system=None):
    if design_system:
        b = brand(design_system)
        color = color or b.icon.get("color") or "#000000"
        stroke = stroke or b.icon.get("stroke")
    return icons.fetch(icon, color or "#000000", size, stroke)


def fetch_assets(design_system, images=None, icons=None):
    return assets.fetch_assets(brand(design_system), images, icons)


def logo(design_system, background=None):
    return assets.logo(brand(design_system), background)


METHODS = {
    "fetch_assets": fetch_assets,
    "logo": logo,
    "brands": lambda: B.available(),
    "brand": lambda design_system: brand(design_system).summary(),
    "plan": lambda brief, design_system, slides=None: planner.plan(brief, brand(design_system), slides),
    "find_images": find_images,
    "get_image": get_image,
    "grade_options": grade_options,
    "grade_image": grade_image,
    "editable_grade": editable_grade,
    "find_icons": find_icons,
    "get_icon": get_icon,
    "review": lambda tree, design_system, copy=None: observer.review(tree, brand(design_system), copy),
    "ping": lambda: "pong",
}


def main() -> None:
    out = sys.stdout
    sys.stdout = sys.stderr  # stray prints must not corrupt the protocol
    for line in sys.stdin:
        if not line.strip():
            continue
        req = {}
        try:
            req = json.loads(line)
            result = METHODS[req["method"]](**(req.get("params") or {}))
            reply = {"id": req.get("id"), "result": result}
        except Exception as e:  # noqa: BLE001
            traceback.print_exc()
            reply = {"id": req.get("id"), "error": f"{type(e).__name__}: {e}"}
        out.write(json.dumps(reply, ensure_ascii=False) + "\n")
        out.flush()


if __name__ == "__main__":
    main()
