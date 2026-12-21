# design-copilot

The second agent system. It guides and observes Claude or OpenAI while they build a design in Frameforge.
It works for any brand that has a design system in `../canvas-mcp/design-systems/<id>/`. Those systems are written by `brand-agents`.

**It uses no LLM and no AI key.** Every agent is a plain script: rules, colour maths and image processing.
The only keys it reads are optional free image-site keys.

## What it does

| Agent | Module | Job |
|---|---|---|
| Brand reader | `brand.py` | Loads a brand's DESIGN.md: palette, fonts, text styles, formats, margins, logo, visual families, icon style, casing |
| Planner | `planner.py` | Takes a brief and a brand and returns a plan: canvas, slide count, family and its guide, background, text colour, safe area, logo box, text styles, image and icon searches, and a checklist that includes the critic's locked rules |
| Asset agent | `assets.py` | The first step of a brand design. The design LLM decides which photos and icons it needs (what each shows, where it goes); this fetches them all in parallel. For each image: search, rank (relevance to the full request, quality, brand-colour fit), download, and bake a graded preview the way it will look on the canvas, plus 2 alternatives. For each icon: the brand style, recoloured, plus 3 alternatives. Then one contact sheet. Long queries are shortened automatically. It also picks the brand's logo file for a background (`logo`) |
| Image agent | `images.py` | Searches free sources, ranks the results (quality, orientation, resolution, relevance, fit to the brand colours), downloads them and records credits in `cache/credits.json` |
| Icon agent | `icons.py` | Searches the Iconify sets (line: lucide/tabler, filled/duotone: phosphor/mdi) and returns the SVG recoloured to the brand |
| Colour grader | `grade.py` | Grades images to the brand, the Figma way: a brand-colour box with the image on top and the image settings adjusted. It is editable in the app, or baked into a file |
| Observer | `observer.py` | Reviews the layer tree of a finished design. It checks format, off-brand colours, fonts, type scale, contrast, casing, placeholder text, cut-off or off-canvas items, margins, ungraded images and the logo. It returns a score, the findings and fix commands |

### Image sources

| Source | Key | Notes |
|---|---|---|
| Openverse | none | CC-licensed photos and illustrations |
| Wikimedia Commons | none | CC and public-domain images |
| Pexels | `PEXELS_API_KEY` (free) | Good corporate stock |
| Unsplash | `UNSPLASH_ACCESS_KEY` (free) | Good corporate stock |
| Pixabay | `PIXABAY_API_KEY` (free) | Photos and vectors |

Put keys in `design-copilot/.env`, one `KEY=value` per line. The file is git-ignored. Sources without a key are skipped.

### Grade modes

| Mode | Recipe | Default for |
|---|---|---|
| `mono` | Image in luminosity blend over the brand colour, contrast +0.15 | Dark backgrounds |
| `wash` | Image at 70% normal blend over the brand colour, saturation −0.4 | Light backgrounds |
| `duotone` | Desaturated, screen blend, brand-tinted dark and light ends | |
| `multiply` | Multiply over the brand colour | |
| `gradient` | Baked brand gradient map (file only) | |

`auto` picks `mono` or `wash` from the background.

## How it is used

The MCP server (`../canvas-mcp/src/copilot.js`) runs `uv run design-copilot serve` as a long-lived worker that speaks JSON lines. These MCP tools call it:

- `plan_design`
- `fetch_assets`: the LLM's list of image and icon needs. It returns refs (the LLM's own names; alternatives are `name.2`, `name.3`) and the contact sheet as an image
- `place_image {ref}` and `place_icon {ref}` (graded or recoloured on the canvas), and `place_logo` (the brand logo variant for the background, at the brand's position and size)
- `find_images` and `place_image` (download, grade, insert), still available for single searches
- `find_icons` and `place_icon`
- `review_design`

`create_design` and `edit_design` also add the observer's summary to their results. Session events are logged to `cache/session-log.jsonl`.

### Worker methods

`brands`, `brand`, `plan`, `fetch_assets`, `logo`, `find_images`, `get_image`, `grade_options`, `grade_image`, `editable_grade`, `find_icons`, `get_icon`, `review`, `ping`.

Each request is one line, `{"id": 1, "method": "plan", "params": {...}}`. Each reply is one line, `{"id": 1, "result": ...}` or `{"id": 1, "error": "..."}`.

## Commands

Set up the environment (on this machine the uv cache and Python live in `../../.toolchain`):

```
uv sync
```

Call one method from the command line:

```
uv run design-copilot call plan "{\"brief\": \"3 slides on NBFC growth\", \"design_system\": \"fcc\"}"
```

Run the tests (offline and online checks). Add `--sheet` to also write a preview of the grades:

```
uv run python tests/test_copilot.py
```

Run the live tests, which need the Frameforge build in `../target/release`:

```
node ../canvas-mcp/test/copilot-live.js     # observer and grading (FCC)
node ../canvas-mcp/test/assets-live.js      # plan, fetch_assets, design, place by ref, logo (Aptiva)
```

**Photo quality:** without keys, only Openverse and Wikimedia are searched. They are fine for generic scenes but weak for
corporate stock (bankers, offices, finance). A free `PEXELS_API_KEY` or `UNSPLASH_ACCESS_KEY` in `.env` fixes that.

## Files

- `cache/` holds downloaded images, icons, credits and the session log. It is git-ignored.
- `tests/fixture-tree.json` is a real app layer tree used to test the observer. It was regenerated by `../canvas-mcp/test/fixture-dump.js`.
