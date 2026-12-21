"""End-to-end run with the LLM replaced by a stub: checks measuring, clustering, checks, rendering and install
without any model or API key.  uv run python tests/test_offline.py <folder-of-designs>"""
from __future__ import annotations

import sys
import tempfile
import typing
from pathlib import Path

import yaml

from brand_agents import llm, schemas
from brand_agents.models import LLMConfig
from brand_agents.pipeline import Run
from brand_agents.llm import parse_json, shape


def fake(schema):
    if schema is schemas.BrandSpec:
        return schemas.BrandSpec(
            description="d", overview="o",
            color_roles=[schemas.ColorRole(role=r, id=i, usage="u") for r, i in
                         [("primary", "C2"), ("accent", "C3"), ("ink", "C4"), ("surface", "C1"), ("bogus", "C99")]],
            type_roles=[schemas.TypeRole(role="title", id="T1", usage="u"), schemas.TypeRole(role="body", id="T3", usage="u")],
            components=[schemas.Component(name="card", description="uses C2", colors=["C2"])],
            layout_rules=["logo top-left"], dos=["Do keep C2"], donts=["Don't use #FF00FF"])
    if schema is schemas.Review:
        return schemas.Review(verdict="pass", issues=[])
    if schema is schemas.SheetReview:
        return schemas.SheetReview(tiles=[schemas.Tile(n=i, kind="social post", on_brand=i != 2, description="t") for i in range(1, 10)])
    vals = {}
    for name, f in schema.model_fields.items():
        t = f.annotation
        if t is bool:
            vals[name] = True
        elif typing.get_origin(t) is list:
            inner = typing.get_args(t)[0]
            vals[name] = [fake(inner)] if isinstance(inner, type) and issubclass(inner, schemas.BaseModel) else ["C1"]
        else:
            vals[name] = "x"
    return schema(**vals)


def main(folder: str) -> None:
    # 1. JSON parsing of typical small-model replies.
    assert parse_json('Sure! ```json\n{"a": [1, 2,],}\n``` hope it helps') == {"a": [1, 2]}
    assert parse_json('<think>hmm {no}</think>{"a": "b"') == {"a": "b"}            # cut off + thinking block
    assert parse_json('Here: [{"n": 1}]') == [{"n": 1}]
    assert '"tiles": [{' in shape(schemas.SheetReview)
    assert schemas.Tile(n=1, kind="Carousel", on_brand=True, description="").kind == "carousel slide"
    assert schemas.Review(verdict="Pass.", issues=[]).verdict == "pass"

    # 2. The whole run with a stub model.
    llm.Asker.ask = lambda self, name, system, prompt, schema, **kw: fake(schema)  # type: ignore[assignment]
    with tempfile.TemporaryDirectory() as tmp:
        cfg = LLMConfig(provider="ollama", model="stub", tier="small")
        run = Run(folder, "offline-test", cfg, out=Path(tmp) / "run", install_dir=Path(tmp) / "ds")
        res = run.run()
        out = Path(res["output"])
        design = (out / "DESIGN.md").read_text(encoding="utf-8")
        meta = yaml.safe_load(design.split("---")[1])
        assert meta["colors"]["primary"].startswith("#") and "bogus" not in meta["colors"], meta["colors"]
        assert meta["typography"], "no typography tokens"
        assert (out / "critic_rules.md").read_text(encoding="utf-8").count("R1.") == 1
        assert (Path(tmp) / "ds" / "offline-test" / "DESIGN.md").exists()
        assert (Path(tmp) / "ds" / "offline-test" / "source" / "ANALYSIS.md").exists()
        assert len(list((out / "past").glob("*.jpg"))) >= 3
        analysis = (out / "ANALYSIS.md").read_text(encoding="utf-8")
        assert "rule check issue" in analysis  # the bogus C99 role and the unmeasured #FF00FF were caught
        print(design[:1500])
        print("...\nOK: offline run passed;", len(meta["colors"]), "colours,", len(meta["typography"]), "text styles,",
              len(meta["families"]), "families")


if __name__ == "__main__":
    main(sys.argv[1])
