"""HTTP with the standard library: JSON GET, file download, a polite user agent, retries."""
from __future__ import annotations

import json
import time
import urllib.parse
import urllib.request
from pathlib import Path

UA = "design-copilot/0.1 (local design tool; https://github.com)"
CACHE = Path(__file__).resolve().parents[2] / "cache"


def get(url: str, params: dict | None = None, headers: dict | None = None, timeout: int = 25, retries: int = 2) -> bytes:
    if params:
        url += ("&" if "?" in url else "?") + urllib.parse.urlencode({k: v for k, v in params.items() if v is not None})
    req = urllib.request.Request(url, headers={"User-Agent": UA, **(headers or {})})
    err = None
    for i in range(retries + 1):
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                return r.read()
        except Exception as e:  # noqa: BLE001 - network: retry, then raise the last error
            err = e
            time.sleep(1.5 * (i + 1))
    raise RuntimeError(f"GET {url.split('?')[0]} failed: {err}")


def get_json(url: str, params: dict | None = None, headers: dict | None = None) -> dict:
    return json.loads(get(url, params, headers))
