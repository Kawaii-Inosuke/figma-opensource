# Analysing a client's design work by hand, and what the agents copy from it

These notes record the manual analysis of the Aptiva(a) folder (`D:\91Ninjas work projects\Aptiva`).
They cover every step taken, why it was needed, what it found, and which agent or tool now does it.
FCC (`canvas-mcp/design-systems/fcc`, written earlier by hand with Claude) was the reference for what a
finished design system should contain.

---

## Step 1. Look at what is in the folder before trusting any of it

**Done:** listed every file and rendered each into a contact sheet (12 per sheet, file name on each tile,
`scripts/measure_dump.py`).

**Found:**
- 80 designs: JPG/PNG posts, multi-page PDF carousels (each page is a design), and a few SVGs.
- The folder is **not clean**. Files named `delete…` are mostly not client work: a Black Friday template,
  a Pinterest screenshot, a generic Christmas post. But `delete.pdf` is a real Aptivaa newsletter.
  **File names cannot decide what is on-brand; the picture has to.**
- Some files are product UI screenshots (Platform X dashboards). They are real Aptivaa material but not
  social design, so they should not shape the social design language.
- Folders named `raw`, `reference`, `stock`, `delete` hold source material, not finished work.

**Became:**
- `measure.collect()` skips source-material folders and turns every PDF page into a design.
- The **curator** agent sorts every design using the image (with the file name only as a hint).
  It returns the kind of piece (social post, carousel slide, UI screenshot, stock, another brand…) and whether it is on-brand.

## Step 2. Identify the brand before judging anything

**Done:** looked at the most typical designs first.

**Found:** the logo is the wordmark "Aptivaa" in navy/blue with an **orange dot on the i**. It sits top-left
in almost every post. Industry: credit-risk and model-risk software for banks, so the content is B2B thought leadership.

**Became:** the **scout** agent. It sees the medoid (most typical member) of each of the biggest visual
clusters, and it reports brand name, logo, logo position, industry and overall look. Every later agent gets this
as context, which is how the curator knows what "on-brand" means.

## Step 3. Measure everything that can be measured, so nothing has to be guessed

**Done:** colours, fonts, sizes, canvas sizes, margins and backgrounds, all measured by code (`measure.py`). No
model is involved in this step.

| What | How | Aptiva result |
|---|---|---|
| Fonts | PDF text spans state the real font name | **Poppins** Light 300 (body), Medium 500 (headlines), Regular, SemiBold; **Shortcake** (script, coffee-chat series only); some text is outlined (no name) |
| Text sizes | PDF span size ÷ page height, scaled to the main canvas | headline ≈ 55px, body ≈ 36–40px, big series numbers ≈ 196px on 1200px |
| Text colours | PDF span colour | white on dark families, #231F20/#133C64 on light, #481700 brown in coffee chats |
| Canvas | pixel size of each file / page | 1:1 square (1200×1200 most common), 4:5 portrait 1080×1350 carousels, A4 newsletter |
| Main colours | median-cut quantisation per design, then clustered across designs (ΔE in Lab) | white, many navy→royal blue gradient steps, light blue #E2E8F9, cream #FFF2DD |
| Accent colours | **hue histogram of saturated pixels** | the orange/yellow accent; it covers <1% of area, so plain quantisation drops it |
| Background | colour at the corners, edges and centre | solid / gradient (with direction and both ends) / photo / solid with a header band |
| Margins | position of the text (PDF spans, OCR boxes) | text starts ~4–5% from the left edge |
| Text (for images) | OCR (RapidOCR) | headlines, hashtags (`#ManageEveryModel with Aptivaa`), numbering (`01`–`05`) |

**Surprises that changed the code:**
1. **Edge-based margins read 0** on full-bleed gradients. Margins now come from where the text is.
2. **The orange accent was missing.** It is a highlighted word or a logo dot covering tiny area, and the quantiser
   merged it into blues. It is now found by a separate hue histogram that ranks hues far from the
   dominant one first.
3. **OCR box height vs real font size.** OCR boxes were calibrated against exact PDF sizes
   (`scripts/calibrate_ocr.py`): the ratio is 1.02 for Poppins and about 1.25 for FCC's Inter. 1.12 is used, so
   raster-only size estimates are within ~10%, and they are labelled as estimates.
4. **FCC's tinted header bar looked like a gradient** at the corners. The centre sample now tells a band from
   a gradient.
5. **Exact beats estimated.** When a PDF/SVG states a colour (#0164F0), it replaces the JPEG estimate of the
   same colour. Unrelated close colours (white #FFFFFF vs cell grey #F2F2F2) are kept apart.
6. **Two files can share a name** (`delete.pdf` in two folders). Designs are keyed by folder + name.

**Became:** `measure.py` and `evidence.py`. The colours become a **numbered palette (C1, C2, …)** and the text
sizes a **numbered type scale (T1, T2, …)**. Agents choose ids; code writes the exact hex/px. **This
is the main reason a small model can produce a precise guide: it never types a colour value.**

## Step 4. Find the sub-styles ("visual families")

**Done:** grouped the kept designs by eye.

**Found (Aptiva):**
- **(a) Deep royal-blue gradient.** #0045D4 → navy, with photos or 3D finance imagery, white text, a photo band at the bottom.
- **(b) Light airy.** White → pale blue, frosted-glass 3D icons, navy text.
- **(c) Dark numbered series.** Navy → black with an indigo glow, big "01–05" numbers, a yellow/orange
  bullet accent, faint line icons bottom-right ("The Evolving Risk Landscape").
- **(d) "Manage Every Model" carousel.** Light card UI, a model-lifecycle stepper chip row with an orange highlight,
  blue and orange line charts, hashtag footer, page numbers.
- **(e) People and culture.** "3 Rules of Thumb" in warm yellow with doodles and polaroid photos; "Coffee
  chats" in cream with brown hand-drawn doodles and the script font.
- **(f)** festive/day posts; **(g)** product UI screenshots (not social design).
- Shared by all: logo top-left; Poppins; sentence case with an accent colour on key words; swipe arrows
  on carousels; consistent left margin.

**Became:**
- `evidence.cluster()` does average-linkage clustering on background (solid/gradient ends) plus palette.
  Pages of the same PDF are pulled together, because a carousel is one family.
  A threshold of 13 gives series-level families for Aptiva, a single family for FCC, and FCC's 20 infographics are all one style.
- One **family** agent per cluster sees 4–6 members chosen to show the family's range (`spread_pick`: the
  medoid, then the most different members, preferring other files). It also gets those designs' measurements, and it
  writes background, text colours, accents, layout, type, imagery, components and do/don't, using palette ids only.

## Step 5. Typography

**Done:** read font names out of the PDFs; compared sizes and weights by role.

**Found:** headlines are Poppins Medium, body is Poppins Light (an unusual, airy choice that is part of the look),
and the script face appears only in the culture series.

**Became:** fully deterministic when a PDF/SVG names the fonts (Aptiva). When nothing names them (FCC SVGs are
outlined, and JPG-only clients), the **typographer** agent sees crops of the largest real text lines. It answers a
multiple-choice question (classification + closest of ~30 common fonts + tell-tale letterforms), which a small model
can do reliably.

## Step 6. Voice

**Done:** read all text in the designs.

**Found:** B2B, calm, expert; sentence-case headlines that state a shift or a tension ("AI is changing credit.
Governance will decide who does it well"); numbered series; campaign hashtags; few or no emoji.

**Became:** the **voice** agent gets every OCR/PDF text line (deduplicated) and writes VOICE.md: tone, headline
patterns with real examples, conventions, vocabulary, and what to avoid.

## Step 7. Write the system, then check it against the evidence and the pictures

**Done (FCC, earlier):** wrote DESIGN.md (YAML tokens + prose) and critic_rules.md, then corrected the source rules
against the past designs ("where they disagree, the past work wins").

**Became:**
- **synthesizer** agent: brand-wide colour roles (primary, accent, ink, surface, …), type roles, components,
  layout rules, and do's/don'ts, all as palette/type ids.
- **deterministic checks** (`evidence.check_spec`):
  - every id exists
  - the required roles are present
  - ink on surface ≥ 4.5:1 contrast
  - every colour a family relies on has a role
  - no hex in the prose that was never measured
  
  Problems go back to the synthesizer (up to 3 drafts).
- **critic** agent: sees designs (one per family plus random ones, not the medoids the families were built from)
  next to the written guide, and lists contradictions and omissions. One revision round follows; the revision is kept
  only if it does not break the rule checks.
- **renderer** (code): turns ids into exact values and writes:
  - DESIGN.md (same front-matter format as FCC, so the canvas MCP loads it unchanged)
  - critic_rules.md (locked rules generated from measurements: formats, fonts, allowed colours, logo, margins, casing, contrast)
  - VOICE.md, tokens.json (DTCG)
  - ANALYSIS.md (what was dropped and why, the families, every round of review)
  - past/ (representative designs)

---

## Why this works with weaker models

- **Measure, don't ask.** Hex values, font names, sizes, formats and margins come from code. A model only interprets.
- **Ids, not values.** Agents pick C3/T2; code writes #0045D4/55px. An invalid id is caught and sent back.
- **Small, single-purpose calls.** Each agent has one job and a short prompt. With `--tier small` (default for local
  models) sheets carry 4 designs instead of 9, cells are larger, and answers are shorter.
- **Examples instead of schemas.** Each request shows the answer as a filled-in JSON example; replies are parsed
  leniently (fences, trailing commas, truncated output) and validated. Errors go back to the same agent for a fix.
- **Checks after every creative step**, by code first and by a vision critic second.
- **Graceful failure.** A sheet the curator can't read keeps its designs. A family that fails is skipped. Every stage
  is cached, so a re-run continues where it stopped.
- **Everything is logged** (`agents-log.md`): every prompt and answer, so a designer can see why the guide says what it says.
