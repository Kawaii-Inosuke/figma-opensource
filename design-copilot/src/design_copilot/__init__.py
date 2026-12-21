"""design-copilot: script agents (no LLM, no API key) that plan, fetch and colour-grade images and icons for, and
review, the designs an LLM makes through the canvas MCP.

    design-copilot serve                      JSON-lines worker (what the MCP starts)
    design-copilot call <method> '<json>'     one call, for trying things out, e.g.
    design-copilot call plan '{"brief": "carousel on model risk", "design_system": "fcc"}'
"""
from __future__ import annotations

import json
import os
import sys
from pathlib import Path


def load_env_file() -> None:
    """KEY=value lines from design-copilot/.env (optional free image-site keys); real environment wins."""
    f = Path(__file__).resolve().parents[2] / ".env"
    if f.exists():
        for line in f.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if line and not line.startswith("#") and "=" in line:
                k, v = line.split("=", 1)
                os.environ.setdefault(k.strip(), v.strip().strip("'\""))


def main(argv: list[str] | None = None) -> int:
    load_env_file()
    args = argv if argv is not None else sys.argv[1:]
    if not args or args[0] in ("-h", "--help"):
        print(__doc__)
        return 0
    from . import server

    if args[0] == "serve":
        server.main()
        return 0
    if args[0] == "call" and len(args) >= 2:
        params = json.loads(args[2]) if len(args) > 2 else {}
        print(json.dumps(server.METHODS[args[1]](**params), indent=1, ensure_ascii=False))
        return 0
    print(__doc__)
    return 2
