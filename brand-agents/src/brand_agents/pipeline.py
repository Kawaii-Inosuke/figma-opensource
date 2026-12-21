"""The run: measure -> scout -> curate -> families -> type -> voice -> synthesize <-> verify/critic -> write.

Every stage saves its result in the run folder; re-running skips finished stages (use --fresh to redo).
That matters with slow local models and flaky APIs: a failure costs one stage, not the whole run.
"""
from __future__ import annotations

import datetime as dt
import json
import random
import shutil
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict
from pathlib import Path

from . import agents, evidence as ev, measure as M, render
from .llm import Asker, Log
from .models import LLMConfig
from .schemas import DESIGN_KINDS, Scout, SheetReview

HERE = Path(__file__).resolve().parents[2]
DEFAULT_INSTALL = HERE.parent / "canvas-mcp" / "design-systems"


class Run:
    def __init__(self, folder: str | Path, brand_id: str, cfg: LLMConfig, out: str | Path | None = None,
                 brand_name: str = "", fresh: bool = False, max_designs: int = 80, install_dir: Path | None = DEFAULT_INSTALL):
        self.folder = Path(folder)
        self.id = brand_id
        self.cfg = cfg
        self.dir = Path(out) if out else HERE / "runs" / brand_id
        if fresh and self.dir.exists():
            for p in self.dir.glob("stage-*.json"):
                p.unlink()
            (self.dir / "agents-log.md").unlink(missing_ok=True)
        self.dir.mkdir(parents=True, exist_ok=True)
        self.brand_name = brand_name
        self.max_designs = max_designs
        self.install_dir = install_dir
        self.log = Log(self.dir / "agents-log.md")
        self.asker = Asker(cfg, self.log)
        self.small = cfg.small
        self.workers = 1 if self.small else 4
        self._designs: dict[str, M.Design] | None = None
        self._images: dict[str, object] = {}
        self._render_lock = threading.Lock()
        self.t0 = time.time()

    # ── plumbing ──
    def say(self, msg: str):
        line = f"[{time.strftime('%H:%M:%S')}] {msg}"
        print(line, flush=True)
        with (self.dir / "progress.log").open("a", encoding="utf-8") as f:
            f.write(line + "\n")

    def stage(self, name: str, fn):
        p = self.dir / f"stage-{name}.json"
        if p.exists():
            self.say(f"{name}: cached")
            return json.loads(p.read_text(encoding="utf-8"))
        self.say(f"{name}: running")
        t = time.time()
        out = fn()
        p.write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
        self.say(f"{name}: done in {time.time() - t:.0f}s")
        return out

    def image(self, key: str):
        # One render at a time: PyMuPDF is not thread-safe and agents run in parallel threads.
        with self._render_lock:
            if key not in self._images:
                if self._designs is None:
                    self._designs = {d.key(): d for d in M.collect(self.folder)}
                self._images[key] = M.render(self._designs[key])
            return self._images[key]

    def sheet(self, keys: list[str], cols: int, cell: int, labels: list[str] | None = None) -> bytes:
        items = [((labels[i] if labels else k), self.image(k)) for i, k in enumerate(keys)]
        return M.contact_sheet(items, cols=cols, cell=cell)

    def pmap(self, fn, items):
        if self.workers == 1:
            return [fn(x) for x in items]
        with ThreadPoolExecutor(self.workers) as ex:
            return list(ex.map(fn, items))

    # ── stages ──
    def run(self) -> dict:
        self.say(f"brand-agents: {self.folder} -> {self.id} with {self.cfg.describe()}")
        facts = self.stage("measure", self._measure)
        designs = [d for d in facts["designs"] if "error" not in d]
        by_key = {d["design"]: d for d in designs}

        scout = Scout(**self.stage("scout", lambda: self._scout(designs).model_dump()))
        if self.brand_name:
            scout.brand_name = self.brand_name
        cur = self.stage("curate", lambda: self._curate(designs, scout))
        kept = [by_key[k] for k in cur["kept"] if k in by_key]
        if len(kept) < 3:  # curator too strict (or blind): fall back to everything rather than to nothing
            self.say(f"curate kept only {len(kept)}; using all designs")
            kept = designs
        canvas = ev.primary_canvas(facts, kept)
        pal = ev.build_palette(facts, kept)
        scale = ev.type_scale(kept, canvas)
        fonts = ev.font_families({"fonts": _fonts_of(kept)})
        self.say(f"palette {len(pal)} colours, type scale {len(scale)} sizes, fonts {[f['family'] for f in fonts] or 'unnamed'}")

        fams = self.stage("families", lambda: self._families(kept, pal, scout))
        font_guess = None
        if not fonts:
            font_guess = self.stage("typographer", lambda: self._typographer(kept))
        voice = self.stage("voice", lambda: self._voice(kept, scout))
        margins_px = _margins_px(kept, canvas)
        type_source = facts.get("type_source", "")
        ctx_text = _synth_context(scout, pal, scale, canvas, fonts, font_guess, fams["families"], voice, margins_px, len(kept))
        synth = self.stage("synthesize", lambda: self._synthesize(ctx_text, fams["families"], pal, scale, kept))

        ctx = {"name": scout.brand_name or self.id, "id": self.id, "spec": synth["spec"], "families": fams["families"],
               "palette": pal, "scale": scale, "canvas": canvas, "fonts": fonts, "font_guess": font_guess,
               "scout": scout.model_dump(), "voice": voice, "margins_px": margins_px, "model": self.cfg.describe(),
               "n_kept": len(kept), "n_total": len(designs), "dropped": cur["dropped"], "unassigned": fams["unassigned"],
               "rounds": synth["rounds"], "open_issues": synth["open_issues"], "type_source": type_source,
               "started": dt.datetime.fromtimestamp(self.t0).strftime("%Y-%m-%d %H:%M"), "calls": self.asker.calls,
               "tokens": self.asker.tokens, "secs": time.time() - self.t0}
        out = self._write(ctx, kept, fams["families"])
        self.say(f"finished in {(time.time() - self.t0) / 60:.1f} min, {self.asker.calls} agent calls this session")
        return out

    def _measure(self):
        facts, _, images = M.measure_folder(self.folder, max_designs=self.max_designs,
                                            progress=lambda i, n, k: self.say(f"measure {i}/{n} {k}") if i % 10 == 1 or i == n else None)
        self._images.update(images)
        return asdict(facts)

    def _scout(self, designs):
        groups = ev.cluster(designs)
        picks = [ev.medoid(g, designs) for g in groups[: (4 if self.small else 6)]]
        keys = [designs[i]["design"] for i in picks]
        return agents.scout(self.asker, self.sheet(keys, cols=2 if self.small else 3, cell=480 if self.small else 420),
                            len(keys), self.brand_name)

    def _curate(self, designs, scout):
        per = 4 if self.small else 9
        cols = 2 if self.small else 3
        batches = [designs[i:i + per] for i in range(0, len(designs), per)]

        def review(batch):
            keys = [d["design"] for d in batch]
            labels = [d["design"][-60:] for d in batch]
            try:
                r: SheetReview = agents.curate(self.asker, self.sheet(keys, cols, 440 if self.small else 380), labels, scout)
                got = {t.n: t for t in r.tiles}
            except Exception as e:  # noqa: BLE001 - an unreadable sheet keeps its designs (benefit of the doubt)
                self.say(f"curate: sheet failed ({e}); keeping its designs")
                got = {}
            res = []
            for i, d in enumerate(batch, 1):
                t = got.get(i)
                res.append({"design": d["design"], "kind": t.kind if t else "unreviewed", "on_brand": t.on_brand if t else True,
                            "description": t.description if t else ""})
            return res

        rows = [r for batch in self.pmap(review, batches) for r in batch]
        kept = [r["design"] for r in rows if r["on_brand"] and (r["kind"] in DESIGN_KINDS or r["kind"] == "unreviewed")]
        dropped = [r for r in rows if r["design"] not in kept]
        self.say(f"curate: kept {len(kept)}, dropped {len(dropped)}")
        return {"kept": kept, "dropped": dropped, "all": rows}

    def _families(self, kept, pal, scout):
        groups = ev.cluster(kept)
        min_size = 3 if len(kept) >= 30 else 2
        fam_groups = [g for g in groups if len(g) >= min_size][:8]
        unassigned = [kept[i]["design"] for g in groups if len(g) < min_size for i in g]
        ptable = ev.palette_table(pal)
        k = 4 if self.small else 6

        def describe(g):
            picks = ev.spread_pick(g, kept, k)
            keys = [kept[i]["design"] for i in picks]
            evid = "\n".join(_design_evidence(kept[i], pal) for i in picks)
            sheet = self.sheet(keys, cols=2 if len(keys) <= 4 else 3, cell=560 if self.small else 460)
            try:
                spec = agents.family(self.asker, sheet, len(keys), evid, ptable, scout).model_dump()
            except Exception as e:  # noqa: BLE001
                self.say(f"family failed ({e}); skipped")
                return None
            valid = {e["id"] for e in pal}
            for key in ("background_ids", "text_ids", "accent_ids"):
                spec[key] = [x.strip().upper() for x in spec[key] if x.strip().upper() in valid]
            for c in spec["components"]:
                c["colors"] = [x.strip().upper() for x in c.get("colors", []) if x.strip().upper() in valid]
            spec["n"] = len(g)
            spec["examples"] = [kept[i]["design"] for i in g]
            return spec

        fams = [f for f in self.pmap(describe, fam_groups) if f]
        self.say(f"families: {len(fams)} ({', '.join(f['name'] for f in fams)}); {len(unassigned)} one-offs")
        return {"families": fams, "unassigned": unassigned}

    def _typographer(self, kept):
        crops = []
        for d in kept:
            boxes = sorted(d.get("text_boxes", []), key=lambda b: -b["h_pct"])[:2]
            for b in boxes:
                if len(b["text"]) < 5:
                    continue
                im = self.image(d["design"])
                W, H = im.size
                pad = b["h_pct"] * H / 100 * 0.3
                box = (max(0, b["x_pct"] * W / 100 - pad), max(0, b["y_pct"] * H / 100 - pad),
                       min(W, (b["x_pct"] + b["w_pct"]) * W / 100 + pad), min(H, (b["y_pct"] + b["h_pct"]) * H / 100 + pad))
                crops.append((b["text"][:30], im.crop(tuple(int(v) for v in box))))
            if len(crops) >= 8:
                break
        if not crops:
            return None
        sheet = M.contact_sheet(crops, cols=2, cell=520)
        return agents.typographer(self.asker, sheet, len(crops)).model_dump()

    def _voice(self, kept, scout):
        lines, seen = [], set()
        for d in kept:
            src = d.get("text") or [s["sample"] for s in d.get("pdf", {}).get("text_sizes_pt", [])]
            for t in src:
                k = t.lower().strip()
                if len(k) >= 8 and k not in seen:
                    seen.add(k)
                    lines.append(t)
        random.Random(7).shuffle(lines)
        return agents.voice(self.asker, lines[: 60 if self.small else 140], scout).model_dump()

    def _synthesize(self, ctx_text, families, pal, scale, kept):
        rounds, feedback, spec, issues = [], "", None, []
        tries = 2 if self.small else 3
        for i in range(tries):
            spec = agents.synthesize(self.asker, ctx_text, feedback).model_dump()
            spec["color_roles"] = [{**r, "id": r["id"].strip().upper()} for r in spec["color_roles"]]
            spec["type_roles"] = [{**r, "id": r["id"].strip().upper()} for r in spec["type_roles"]]
            issues = ev.check_spec(spec, families, pal, scale)
            rounds.append(f"draft {i + 1}: {len(issues)} rule check issue(s)" + (": " + "; ".join(issues[:4]) if issues else ""))
            if not issues:
                break
            feedback = "\n".join(f"- {x}" for x in issues)
        # Visual review: a critic compares the guide with designs it was not built from first.
        review_keys = self._review_keys(kept, families)
        guide = _guide_summary(spec, pal, scale, families)
        sheet = self.sheet(review_keys, cols=2, cell=520 if self.small else 460)
        try:
            rv = agents.critic(self.asker, sheet, len(review_keys), guide)
            rounds.append(f"critic: {rv.verdict}, {len(rv.issues)} issue(s)" +
                          (": " + "; ".join(x.claim[:80] for x in rv.issues[:4]) if rv.issues else ""))
            if rv.verdict == "revise" and rv.issues:
                fb = "\n".join(f"- {x.claim} -> images show: {x.evidence}. Fix: {x.fix}" for x in rv.issues)
                spec2 = agents.synthesize(self.asker, ctx_text, fb + ("\n" + feedback if issues else "")).model_dump()
                spec2["color_roles"] = [{**r, "id": r["id"].strip().upper()} for r in spec2["color_roles"]]
                spec2["type_roles"] = [{**r, "id": r["id"].strip().upper()} for r in spec2["type_roles"]]
                issues2 = ev.check_spec(spec2, families, pal, scale)
                if len(issues2) <= len(issues):
                    spec, issues = spec2, issues2
                    rounds.append(f"revised after critic: {len(issues)} rule check issue(s)")
                else:
                    rounds.append("critic revision broke rule checks; kept the previous draft")
        except Exception as e:  # noqa: BLE001
            rounds.append(f"critic failed: {e}")
        # Last resort for anything still invalid: drop roles pointing nowhere so files stay correct.
        valid_c, valid_t = {e["id"] for e in pal}, {t["id"] for t in scale}
        spec["color_roles"] = [r for r in spec["color_roles"] if r["id"] in valid_c]
        spec["type_roles"] = [r for r in spec["type_roles"] if r["id"] in valid_t]
        return {"spec": spec, "rounds": rounds, "open_issues": issues}

    def _review_keys(self, kept, families):
        used = set()
        for f in families:
            used.update(f["examples"][:1])
        rnd = random.Random(11)
        pool = [d["design"] for d in kept]
        rnd.shuffle(pool)
        # One from each of the biggest families (not its medoid) + random others.
        keys = [f["examples"][-1] for f in families[:4]]
        for k in pool:
            if len(keys) >= 4:
                break
            if k not in keys:
                keys.append(k)
        return keys[:4]

    def _write(self, ctx, kept, families):
        files = {"DESIGN.md": render.design_md(ctx), "critic_rules.md": render.critic_md(ctx), "VOICE.md": render.voice_md(ctx),
                 "ANALYSIS.md": render.analysis_md(ctx), "tokens.json": render.tokens_json(ctx)}
        out = self.dir / "design-system"
        out.mkdir(exist_ok=True)
        for name, text in files.items():
            (out / name).write_text(text, encoding="utf-8")
        past = out / "past"
        if past.exists():
            shutil.rmtree(past)
        past.mkdir()
        # Representative approved work: every family's spread, then the rest, up to 24.
        keys: list[str] = []
        for f in families:
            keys += [k for k in f["examples"][:4] if k not in keys]
        keys += [d["design"] for d in kept if d["design"] not in keys]
        for i, k in enumerate(keys[:24], 1):
            name = "".join(ch if ch.isalnum() or ch in " -_." else "_" for ch in k)[:70].strip()
            (past / f"{i:02d}-{name}.jpg").write_bytes(M.jpeg(self.image(k), 1400))
        self.say(f"wrote {out}")
        result = {"run_dir": str(self.dir), "output": str(out)}
        if self.install_dir:
            dest = Path(self.install_dir) / self.id
            if dest.exists():
                shutil.rmtree(dest)
            shutil.copytree(out, dest, ignore=shutil.ignore_patterns("ANALYSIS.md", "tokens.json"))
            (dest / "source").mkdir(exist_ok=True)
            shutil.copy(out / "ANALYSIS.md", dest / "source" / "ANALYSIS.md")
            shutil.copy(out / "tokens.json", dest / "source" / "tokens.json")
            (dest / "assets" / "fonts").mkdir(parents=True, exist_ok=True)
            result["installed"] = str(dest)
            self.say(f"installed as design system '{self.id}' in {dest}")
        return result


# ── evidence text for the agents ────────────────────────────────────────────────────────────────────

def _fonts_of(designs):
    from collections import Counter

    c: Counter = Counter()
    for d in designs:
        for src in (d.get("pdf", {}).get("fonts") or {}, d.get("svg", {}).get("fonts") or {}):
            for f, n in src.items():
                c[f] += n
    return dict(c)


def _design_evidence(d: dict, pal: list[dict]) -> str:
    cols = []
    for c in d.get("colors", [])[:5]:
        h, pct = c.split()
        cid, de = ev.nearest_id(pal, h)
        cols.append(f"{cid if de < 12 else h} {pct}")
    bg = d.get("background", {})
    if bg.get("type") == "gradient":
        b = f"gradient {bg['direction']} {ev.nearest_id(pal, bg['from'])[0]}->{ev.nearest_id(pal, bg['to'])[0]}"
    elif bg.get("type") == "solid":
        b = f"solid {ev.nearest_id(pal, bg['color'])[0]}" + (f" with {bg['band']}" if bg.get("band") else "")
    else:
        b = "photo / busy"
    line = f"- {d['design']}: {d['size'][0]}x{d['size'][1]}, background {b}; colours {', '.join(cols)}"
    if d.get("pdf"):
        sizes = "; ".join(f"{s['font']} {s['pct_of_height']}%h '{s['sample'][:30]}'" for s in d["pdf"]["text_sizes_pt"][:3])
        tc = ", ".join(f"{ev.nearest_id(pal, c)[0]}" for c in list(d["pdf"]["text_colors"])[:3])
        line += f"; text colours {tc}; text: {sizes}"
    elif d.get("text_boxes"):
        tb = "; ".join(f"'{b['text'][:28]}' at x{b['x_pct']}% y{b['y_pct']}% h{b['h_pct']}%" for b in d["text_boxes"][:4])
        line += f"; text: {tb}"
    return line


def _margins_px(kept, canvas):
    lefts, tops = [], []
    for d in kept:
        if d.get("pdf", {}).get("text_margins_pct"):
            lefts.append(d["pdf"]["text_margins_pct"]["left"])
        elif d.get("text_boxes"):
            real = [b for b in d["text_boxes"] if len(b["text"]) >= 4]
            if real:
                lefts.append(min(b["x_pct"] for b in real))
                tops.append(min(b["y_pct"] for b in real))
    med = lambda v, dflt: sorted(v)[len(v) // 2] if v else dflt  # noqa: E731
    return {"side": round(med(lefts, 6) * canvas["width"] / 100), "top": round(med(tops, 6) * canvas["height"] / 100)}


def _synth_context(scout, pal, scale, canvas, fonts, font_guess, families, voice, margins_px, n_kept) -> str:
    fam_txt = "\n".join(
        f"- {f['name']} ({f['n']} designs): {f['purpose']}. Background: {f['background']}. Text {', '.join(f['text_ids'])}; "
        f"accents {', '.join(f['accent_ids']) or 'none'}. Layout: {f['layout']}. Components: "
        + "; ".join(c["name"] for c in f["components"]) for f in families)
    font_txt = (", ".join(f"{f['family']} weights {f['weights']}" for f in fonts) if fonts else
                f"no file names its font; by eye: {font_guess['best_match']} ({font_guess['classification']})" if font_guess else "unknown")
    return (f"BRAND: {scout.brand_name} - {scout.industry}. Logo: {scout.logo}, {scout.logo_position}. {scout.overall_look}\n"
            f"Designs analysed: {n_kept}. Main canvas {canvas['width']}x{canvas['height']} ({canvas['aspect']}); formats: "
            + "; ".join(f"{f['typical_size']} {f['aspect']} x{f['designs']}" for f in canvas["formats"]) + "\n"
            f"Text margin from the side: ~{margins_px['side']}px; from the top: ~{margins_px['top']}px.\n\n"
            f"PALETTE (ids you must use):\n{ev.palette_table(pal)}\n\n"
            f"TYPE SCALE on the main canvas (ids you must use):\n{ev.type_table(scale)}\nFonts: {font_txt}\n\n"
            f"VISUAL FAMILIES:\n{fam_txt}\n\n"
            f"VOICE: tone {', '.join(voice['tone'])}; casing {voice['casing']}.")


def _guide_summary(spec, pal, scale, families) -> str:
    p = ev.by_id(pal)
    t = {x["id"]: x for x in scale}
    cols = "\n".join(f"- {r['role']}: {p[r['id']]['hex']} {p[r['id']]['name']} - {r['usage']}" for r in spec["color_roles"] if r["id"] in p)
    typ = "\n".join(f"- {r['role']}: {t[r['id']]['px']}px {t[r['id']].get('font') or ''} - {r['usage']}" for r in spec["type_roles"] if r["id"] in t)
    fam = "\n".join(f"- {f['name']}: {render._ids_to_hex(f['background'], p)}" for f in families)
    return (f"{spec['overview']}\nCOLOURS:\n{cols}\nTYPE:\n{typ}\nFAMILIES:\n{fam}\nLAYOUT:\n"
            + "\n".join(f"- {x}" for x in spec["layout_rules"]) + "\nDON'TS:\n" + "\n".join(f"- {x}" for x in spec["donts"]))
