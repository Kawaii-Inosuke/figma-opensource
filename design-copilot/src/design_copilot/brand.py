"""A design system as the copilot needs it: palette, fonts, text styles, formats, margins, logo, families,
icon style and casing, read from canvas-mcp/design-systems/<id>/ (DESIGN.md front matter + body, rules, voice)."""
from __future__ import annotations

import re
from dataclasses import dataclass, field
from pathlib import Path

import yaml

from .color import is_hex, norm_hex

HERE = Path(__file__).resolve()
DS_ROOT = HERE.parents[3] / "canvas-mcp" / "design-systems"   # figma-opensource/canvas-mcp/design-systems

WEIGHT = {100: "Thin", 200: "ExtraLight", 300: "Light", 400: "Regular", 500: "Medium", 600: "SemiBold", 700: "Bold", 800: "ExtraBold", 900: "Black"}


@dataclass
class Brand:
    id: str
    name: str
    meta: dict
    body: str
    rules: str = ""
    voice: str = ""
    palette: dict[str, str] = field(default_factory=dict)      # role -> #RRGGBB
    fonts: list[str] = field(default_factory=list)
    styles: dict[str, dict] = field(default_factory=dict)      # role -> {fontFamily, fontSize, fontWeight, fontStyle}
    formats: list[dict] = field(default_factory=list)          # {width, height|None, label}
    margin: int = 64
    logo: dict = field(default_factory=dict)
    families: list[dict] = field(default_factory=list)         # {name, use_for, background, colors:[hex], text:[hex], accents:[hex]}
    icon: dict = field(default_factory=dict)                   # {style, color, stroke}
    casing: str = "sentence"
    past: list[str] = field(default_factory=list)

    def summary(self) -> dict:
        return {"id": self.id, "name": self.name, "palette": self.palette, "fonts": self.fonts, "styles": self.styles,
                "formats": self.formats, "margin": self.margin, "logo": self.logo, "families": [f["name"] for f in self.families],
                "icon": self.icon, "casing": self.casing}


def available(root: Path = DS_ROOT) -> list[str]:
    return sorted(p.name for p in root.iterdir() if (p / "DESIGN.md").exists()) if root.exists() else []


def load(id_: str, root: Path = DS_ROOT) -> Brand:
    d = root / id_
    text = (d / "DESIGN.md").read_text(encoding="utf-8")
    m = re.match(r"^---\r?\n(.*?)\r?\n---\r?\n?(.*)$", text, re.S)
    meta = (yaml.safe_load(m.group(1)) if m else None) or {}
    meta["_dir"] = str(d)
    body = m.group(2) if m else text
    read = lambda p: p.read_text(encoding="utf-8") if p.exists() else ""  # noqa: E731
    b = Brand(id=id_, name=meta.get("name", id_), meta=meta, body=body, rules=read(d / "critic_rules.md"), voice=read(d / "VOICE.md"))
    b.palette = {k: norm_hex(v) for k, v in (meta.get("colors") or {}).items() if is_hex(v)}
    for role, t in (meta.get("typography") or {}).items():
        size = _px(t.get("fontSize"))
        w = int(t.get("fontWeight") or 400)
        b.styles[role] = {"fontFamily": t.get("fontFamily"), "fontSize": size, "fontWeight": w, "fontStyle": WEIGHT.get(w, "Regular"),
                          **({"upper": True} if str(t.get("textTransform", "")).lower() == "uppercase" else {})}
    b.fonts = list(dict.fromkeys(s["fontFamily"] for s in b.styles.values() if s["fontFamily"]))
    b.formats = _formats(meta)
    sp = meta.get("spacing") or {}
    b.margin = int(_px(sp.get("page")) or 64)
    b.logo = meta.get("logo") or {}
    b.families = _families(body)
    ic = (meta.get("infographic") or {}).get("icon") or meta.get("icon") or {}
    b.icon = {"style": ic.get("style", "line"), "color": _resolve_color(ic.get("color"), b.palette) or b.palette.get("accent") or b.palette.get("primary"),
              "stroke": ic.get("stroke", 1.5)}
    low = (body + b.voice + b.rules).lower()
    b.casing = "upper" if "all caps" in low and "never all caps" not in low else "title" if "title case" in low and "sentence case" not in low else "sentence"
    past = d / "past"
    b.past = sorted(str(p) for p in past.iterdir()) if past.exists() else []
    return b


def _px(v) -> float | None:
    if v is None:
        return None
    m = re.match(r"\s*([\d.]+)", str(v))
    return float(m.group(1)) if m else None


def _resolve_color(v, palette):
    if not v:
        return None
    if is_hex(v):
        return norm_hex(v)
    return palette.get(str(v))


def _formats(meta: dict) -> list[dict]:
    out = []
    for f in meta.get("formats") or []:
        s = str(f)
        m = re.match(r"\s*(\d+)\s*x\s*(\d+)(?!\s*-)", s)
        if m:
            out.append({"width": int(m.group(1)), "height": int(m.group(2)), "label": s})
        elif (m := re.match(r"\s*(\d+)\s*x", s)):  # "1920 x auto" or "1920 x 561-1502": fixed width, height fits content
            out.append({"width": int(m.group(1)), "height": None, "label": s})
    canvas = meta.get("canvas") or (meta.get("infographic") or {}).get("canvas") or {}
    if canvas.get("width") and not out:
        h = canvas.get("height")
        h = None if h in (None, "auto") else int(_px(h))
        out.append({"width": int(canvas["width"]), "height": h, "label": f"{canvas['width']} x {h or 'auto'}"})
    return out


def _families(body: str) -> list[dict]:
    """### sections under '## Visual families' (written by brand-agents)."""
    sec = re.search(r"^## Visual families\s*$(.*?)(?=^## |\Z)", body, re.S | re.M)
    if not sec:
        return []
    out = []
    for m in re.finditer(r"^### (.+?)(?:\s+\((\d+) designs\))?\s*$(.*?)(?=^### |\Z)", sec.group(1), re.S | re.M):
        name, n, txt = m.group(1).strip(), m.group(2), m.group(3)
        line = lambda key: (re.search(rf"\*{key}:\*\s*(.+)", txt) or [None, ""])[1]  # noqa: E731
        bg, use = line("Background"), line("Use for")
        tx = re.search(r"\*Text:\*\s*(.+?)\.\s*\*Accents:\*\s*(.+)", txt)
        out.append({"name": name, "designs": int(n) if n else None, "use_for": use, "background": bg,
                    "colors": _hexes(bg), "text": _hexes(tx.group(1)) if tx else [], "accents": _hexes(tx.group(2)) if tx else [],
                    "text_block": txt.strip()[:1500]})
    return out


def _hexes(s: str) -> list[str]:
    return [norm_hex(h) for h in re.findall(r"#[0-9A-Fa-f]{6}\b", s or "")]
