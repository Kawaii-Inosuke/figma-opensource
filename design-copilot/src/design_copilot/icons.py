"""Icon agent: open-source icons from Iconify (no key; 200k+ icons from Lucide, Tabler, Phosphor, Material...),
matched to the brand's icon style and recoloured to the brand colour with the brand's stroke weight."""
from __future__ import annotations

import re

from .net import CACHE, get, get_json

# Which icon sets fit which style; each set's licence (all allow commercial use).
STYLE_SETS = {
    "line": ["lucide", "tabler", "ph"],
    "filled": ["ph", "mdi", "tabler"],
    "duotone": ["ph"],
}
LICENSE = {"lucide": "ISC", "tabler": "MIT", "ph": "MIT (Phosphor)", "mdi": "Apache 2.0 (Material Design Icons)"}
VARIANT = re.compile(r"-(fill|filled|bold|duotone|thin|light|outline|sharp|rounded|circle|square|off)$")


def search(query: str, style: str = "line", n: int = 12) -> dict:
    style = style if style in STYLE_SETS else "line"
    data = get_json("https://api.iconify.design/search", {"query": query, "limit": 96, "prefixes": ",".join(STYLE_SETS[style])})
    icons = data.get("icons", [])

    def fits(icon: str) -> bool:
        name = icon.split(":", 1)[1]
        m = VARIANT.search(name)
        if style == "line":
            return not m or m.group(1) in ("outline",)
        if style == "filled":
            return icon.startswith("mdi:") or (m is not None and m.group(1) in ("fill", "filled"))
        return m is not None and m.group(1) == "duotone"

    words = query.lower().split()
    picked = [i for i in icons if fits(i)]
    # Exact name matches first, then the preferred set order.
    picked.sort(key=lambda i: (not any(i.split(":")[1].startswith(w) for w in words), STYLE_SETS[style].index(i.split(":")[0])))
    return {"query": query, "style": style, "icons": [{"icon": i, "license": LICENSE.get(i.split(":")[0], "see iconify")} for i in picked[:n]]}


def fetch(icon: str, color: str = "#000000", size: int = 96, stroke: float | None = None) -> dict:
    """SVG of `icon` (prefix:name) in `color`, `size` px; stroke width set when the icon is a line icon."""
    prefix, name = icon.split(":", 1)
    folder = CACHE / "icons"
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / f"{prefix}-{name}-{color.lstrip('#')}-{size}{'-s' + str(stroke) if stroke else ''}.svg"
    if not path.exists():
        svg = get(f"https://api.iconify.design/{prefix}/{name}.svg", {"color": color, "height": size}).decode("utf-8")
        if stroke and 'stroke-width="' in svg:
            # Brand stroke weights are in the icon grid's units (Lucide/Tabler draw at 2 on a 24 grid).
            svg = re.sub(r'stroke-width="[\d.]+"', f'stroke-width="{stroke}"', svg)
        path.write_text(svg, encoding="utf-8")
    return {"path": str(path), "icon": icon, "license": LICENSE.get(prefix, "see iconify"), "color": color, "size": size}
