# brand-agents

Point it at a folder of a client's past designs (JPG, PNG, SVG, PDF; subfolders included). It writes that
client's design system and installs it into the canvas app (`../canvas-mcp/design-systems/<id>/`):

| File | What |
|---|---|
| `DESIGN.md` | tokens (colours, typography, spacing, canvas, formats, logo, families, components) + the design language |
| `critic_rules.md` | rules every new design is checked against (formats, fonts, allowed colours, logo, margins, per family) |
| `VOICE.md` | tone, headline patterns, conventions, vocabulary |
| `source/ANALYSIS.md` | how it was derived: what was dropped and why, families, review rounds |
| `source/tokens.json` | DTCG tokens |
| `past/` | representative approved designs |

How it works, and why a small model still gives a good result: [docs/ANALYSIS-NOTES.md](docs/ANALYSIS-NOTES.md).

## Run

From the app: ask Claude to "analyse the designs in D:\…\ClientX". The canvas MCP's `analyze_brand` tool runs this
in the background, and `analyze_brand_status` reports progress.

From a terminal:

```powershell
$env:UV_CACHE_DIR = "D:\91Ninjas work projects\design system\.toolchain\uv-cache"
D:\91Ninjas\uv.exe run brand-agents analyze "D:\91Ninjas work projects\Aptiva" --id aptiva
```

Useful flags:
- `--name "Aptivaa"`: set the brand name when the logo is hard to read.
- `--fresh`: redo the agent steps; measurements are kept.
- `--no-install`: write only to `runs/<id>/design-system/`.
- `--tier small|large`: control how finely the work is split.

## Which model

Put keys in `brand-agents/.env` (or the environment):

```
BRAND_AGENTS_PROVIDER=anthropic        # anthropic | openai | gemini | openrouter | groq | litellm | ollama | openai-compatible
BRAND_AGENTS_MODEL=claude-sonnet-5-5   # optional, each provider has a default
ANTHROPIC_API_KEY=...                  # or OPENAI_API_KEY / GEMINI_API_KEY / OPENROUTER_API_KEY / GROQ_API_KEY
# BRAND_AGENTS_VISION_MODEL=...        # optional different model for the image steps
# BRAND_AGENTS_BASE_URL=...            # for openai-compatible servers
```

If no provider is set, the first API key found picks it. With no key at all, it uses the local Ollama
(`qwen3-vl:4b`) with `tier small`. To start Ollama, run `..\.toolchain\ollama\ollama.exe serve` with
`OLLAMA_MODELS=..\.toolchain\ollama-models`.

## Layout

```
src/brand_agents/
  measure.py    pixels, PDF and SVG -> facts (no model)
  evidence.py   numbered palette C1.., type scale T1.., formats, family clustering, rule checks
  models.py     provider config -> Strands model
  llm.py        typed answers from any model: example-shaped prompts, lenient JSON, repair loop, log
  schemas.py    what each agent answers
  agents.py     scout, curator, family, typographer, voice, synthesizer, critic (Strands agents)
  pipeline.py   the run, cached per stage in runs/<id>/
  render.py     DESIGN.md, critic_rules.md, VOICE.md, ANALYSIS.md, tokens.json
tests/test_offline.py   whole run with a stub model (no key needed)
scripts/                measure_dump, calibrate_ocr, evidence_check
```
