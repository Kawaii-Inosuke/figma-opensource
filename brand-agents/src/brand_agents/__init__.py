"""brand-agents: turn a folder of a client's past designs into a design system (DESIGN.md, critic rules, voice)."""
from __future__ import annotations

import argparse
import json
import re
import sys


def load_env_file() -> None:
    """KEY=value lines from brand-agents/.env (API keys, provider choice); real environment variables win."""
    import os
    from pathlib import Path

    f = Path(__file__).resolve().parents[2] / ".env"
    if not f.exists():
        return
    for line in f.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line and not line.startswith("#") and "=" in line:
            k, v = line.split("=", 1)
            os.environ.setdefault(k.strip(), v.strip().strip('"').strip("'"))


def main(argv: list[str] | None = None) -> int:
    load_env_file()
    p = argparse.ArgumentParser(prog="brand-agents", description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("analyze", help="analyse a folder of designs and write/install a design system")
    a.add_argument("folder", help="folder with the client's designs (jpg, png, svg, pdf; subfolders included)")
    a.add_argument("--id", help="design system id, e.g. aptiva (default: from the folder name)")
    a.add_argument("--name", default="", help="brand name, if the logo is hard to read")
    a.add_argument("--provider", default="", help="anthropic | openai | gemini | litellm | openrouter | groq | ollama | openai-compatible")
    a.add_argument("--model", default="", help="model id for the provider")
    a.add_argument("--vision-model", default="", help="different model for the steps that look at images")
    a.add_argument("--base-url", default="")
    a.add_argument("--tier", default="", choices=["", "small", "large"], help="small = more, smaller steps for weak models")
    a.add_argument("--out", default="", help="run folder (default runs/<id>)")
    a.add_argument("--max-designs", type=int, default=80)
    a.add_argument("--fresh", action="store_true", help="redo every agent stage (keeps the measurements)")
    a.add_argument("--no-install", action="store_true", help="don't copy the result into canvas-mcp/design-systems")
    m = sub.add_parser("measure", help="only the measurements (no model): facts.json")
    m.add_argument("folder")
    m.add_argument("out")
    args = p.parse_args(argv)

    if args.cmd == "measure":
        from dataclasses import asdict
        from pathlib import Path

        from .measure import measure_folder

        facts, _, _ = measure_folder(args.folder, progress=lambda i, n, k: print(f"[{i}/{n}] {k}", flush=True))
        Path(args.out).mkdir(parents=True, exist_ok=True)
        (Path(args.out) / "facts.json").write_text(json.dumps(asdict(facts), indent=1))
        return 0

    from pathlib import Path

    from .models import LLMConfig
    from .pipeline import DEFAULT_INSTALL, Run

    try:
        cfg = LLMConfig.from_env(provider=args.provider, model=args.model, vision_model=args.vision_model,
                                 base_url=args.base_url, tier=args.tier)
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    brand_id = args.id or re.sub(r"[^a-z0-9]+", "-", Path(args.folder).name.lower()).strip("-")
    run = Run(args.folder, brand_id, cfg, out=args.out or None, brand_name=args.name, fresh=args.fresh,
              max_designs=args.max_designs, install_dir=None if args.no_install else DEFAULT_INSTALL)
    print(json.dumps(run.run(), indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
