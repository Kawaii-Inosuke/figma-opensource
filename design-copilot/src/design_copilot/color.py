"""Colour helpers: hex, Lab distance, contrast."""
from __future__ import annotations

import math
import re


def is_hex(v) -> bool:
    return isinstance(v, str) and bool(re.fullmatch(r"#?[0-9A-Fa-f]{3}([0-9A-Fa-f]{3})?([0-9A-Fa-f]{2})?", v.strip()))


def norm_hex(v: str) -> str:
    """#abc -> #AABBCC; #RRGGBBAA -> #RRGGBB (alpha dropped for comparisons)."""
    h = v.strip().lstrip("#")
    if len(h) == 3:
        h = "".join(c * 2 for c in h)
    return "#" + h[:6].upper()


def rgb(h: str) -> tuple[int, int, int]:
    h = norm_hex(h).lstrip("#")
    return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)


def hexc(c) -> str:
    return "#{:02X}{:02X}{:02X}".format(*[max(0, min(255, int(round(x)))) for x in c[:3]])


def lab(c):
    def lin(x):
        x /= 255
        return x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4
    r, g, b = (lin(x) for x in c)
    x, y, z = (r * 0.4124 + g * 0.3576 + b * 0.1805) / 0.95047, r * 0.2126 + g * 0.7152 + b * 0.0722, (r * 0.0193 + g * 0.1192 + b * 0.9505) / 1.08883
    f = lambda t: t ** (1 / 3) if t > 0.008856 else 7.787 * t + 16 / 116  # noqa: E731
    return 116 * f(y) - 16, 500 * (f(x) - f(y)), 200 * (f(y) - f(z))


def delta_e(a: str, b: str) -> float:
    return math.dist(lab(rgb(a)), lab(rgb(b)))


def luminance(h: str) -> float:
    def ch(x):
        x /= 255
        return x / 12.92 if x <= 0.03928 else ((x + 0.055) / 1.055) ** 2.4
    r, g, b = (ch(x) for x in rgb(h))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a: str, b: str) -> float:
    la, lb = sorted((luminance(a), luminance(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def nearest(h: str, palette: dict[str, str]) -> tuple[str, str, float]:
    """(role, hex, deltaE) of the closest palette colour."""
    role, hx = min(palette.items(), key=lambda kv: delta_e(h, kv[1]))
    return role, hx, delta_e(h, hx)


def darkest(palette: dict[str, str]) -> str:
    return min(palette.values(), key=luminance)


def lightest(palette: dict[str, str]) -> str:
    return max(palette.values(), key=luminance)
