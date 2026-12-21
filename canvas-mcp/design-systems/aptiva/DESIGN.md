---
version: alpha
name: Aptivaa
brand_version: 1.0.0
updated: 2026-12-19
description: >
  B2B risk-and-model-governance thought leadership for banks. A blue world that runs from bright royal blue to
  near-black navy, light airy explainers on white and pale blue, Poppins throughout, and one warm orange that
  marks the key word, the current step or the number that matters.
colors:
  primary: "#0045D4"           # royal blue: cover backgrounds, light end of dark gradients, filled chips, festive posts
  navy: "#003680"              # mid navy: gradient middles, dark cards
  deep-navy: "#011F49"         # dark gradient end, dark glass cards
  midnight: "#010827"          # darkest end of the dark editorial series
  indigo: "#141646"            # violet-indigo glow in the dark editorial series (also #11155F, #060062)
  headline: "#133C64"          # headlines on light backgrounds (exact, PDF)
  link-blue: "#0077B3"         # highlighted words / sub-heads on light backgrounds, line icons
  accent: "#FF9702"            # THE accent: current step chip, eyebrow, key number, "MISMATCH" tag, logo dot
  accent-yellow: "#F9B002"     # highlighted headline words and bullets on dark (exact, PDF)
  cyan: "#00BEF2"              # tiny highlights in 3D illustrations and charts only
  ink: "#231F20"               # body text on light (exact, PDF)
  ink-soft: "#3A3A3A"          # footer / follow line on light
  number-ghost: "#2E303B"      # giant series numbers on dark (01, 02...)
  surface: "#FFFFFF"
  tint: "#E2E8F9"              # pale blue glow and panels on light slides
  cream: "#FFF2DD"             # people & culture series background
  culture-yellow: "#FAD887"    # 3 Rules of Thumb gradient end
  coffee-brown: "#421A00"      # Coffee chats script text and doodles only (exact, PDF)
  on-dark: "#FFFFFF"
  # --- #ManageEveryModel campaign (measured from the designer's 2026 carousel PDF, exact) ---
  campaign-navy: "#163D70"     # campaign headlines, body, kicker and bar text on light slides
  campaign-blue: "#006ECF"     # second half of a campaign headline on light slides
  chip-blue: "#0C77D6"         # inactive stage chips, EXAMPLE tag, page number on light
  chip-border: "#3D8EE9"       # 1px border of chips, record bar and cards
  card-tint: "#E2EDFB"         # rule/chart card fill on light slides
  stepper-navy: "#03285B"      # stepper circle fill on the dark cover
  on-dark-soft: "#D6E8FF"      # body text on dark campaign slides
  page-on-dark: "#C1D8F2"      # page number on dark
typography:
  display:   {fontFamily: Poppins, fontSize: 85px, fontWeight: 500, lineHeight: 1.1}   # cover headline
  title:     {fontFamily: Poppins, fontSize: 50px, fontWeight: 500, lineHeight: 1.2}   # slide headline
  subtitle:  {fontFamily: Poppins, fontSize: 40px, fontWeight: 300, lineHeight: 1.3}
  body:      {fontFamily: Poppins, fontSize: 30px, fontWeight: 300, lineHeight: 1.4}
  small:     {fontFamily: Poppins, fontSize: 25px, fontWeight: 300, lineHeight: 1.4}
  eyebrow:   {fontFamily: Poppins, fontSize: 18px, fontWeight: 600, lineHeight: 1.2, letterSpacing: 0.12em, textTransform: uppercase}
  label:     {fontFamily: Poppins, fontSize: 21px, fontWeight: 400, lineHeight: 1.2}   # footer, hashtag, page number
  stat:      {fontFamily: Poppins, fontSize: 135px, fontWeight: 600, lineHeight: 1}    # 700 / 690, $27
  series-number: {fontFamily: Poppins, fontSize: 176px, fontWeight: 500, lineHeight: 1} # ghost 01, 02 on dark
  # campaign carousel (1080x1350), exact from the designer's PDF
  cover-headline: {fontFamily: Poppins, fontSize: 86px, fontWeight: 600, lineHeight: 1.12}
  slide-headline: {fontFamily: Poppins, fontSize: 76px, fontWeight: 600, lineHeight: 1.12}
  card-statement: {fontFamily: Poppins, fontSize: 86px, fontWeight: 600, lineHeight: 1.12}
  cover-body: {fontFamily: Poppins, fontSize: 32px, fontWeight: 300, lineHeight: 1.4}
  slide-body: {fontFamily: Poppins, fontSize: 28px, fontWeight: 400, lineHeight: 1.4}
  kicker:    {fontFamily: Poppins, fontSize: 18px, fontWeight: 500, lineHeight: 1.2, letterSpacing: 0.18em, textTransform: uppercase}
  cover-kicker: {fontFamily: Poppins, fontSize: 30px, fontWeight: 500, lineHeight: 1.2, letterSpacing: 0.12em, textTransform: uppercase}
  bar-label: {fontFamily: Poppins, fontSize: 15px, fontWeight: 400, lineHeight: 1.2, letterSpacing: 0.08em, textTransform: uppercase}
  bar-name:  {fontFamily: Poppins, fontSize: 22px, fontWeight: 400, lineHeight: 1.2}
  chip:      {fontFamily: Poppins, fontSize: 15px, fontWeight: 400, lineHeight: 1.2}
  card-label: {fontFamily: Poppins, fontSize: 38px, fontWeight: 400, lineHeight: 1.2}
  tag:       {fontFamily: Poppins, fontSize: 14px, fontWeight: 600, lineHeight: 1.2, letterSpacing: 0.08em, textTransform: uppercase}
  stepper-number: {fontFamily: Poppins, fontSize: 40px, fontWeight: 500, lineHeight: 1}
  stepper-label: {fontFamily: Poppins, fontSize: 24px, fontWeight: 400, lineHeight: 1.2}
  footer:    {fontFamily: Poppins, fontSize: 20px, fontWeight: 400, lineHeight: 1.2}
  script:    {fontFamily: Shortcake, fontSize: 50px, fontWeight: 400, lineHeight: 1.2} # Coffee chats ONLY
rounded:
  sm: 8px
  md: 16px
  lg: 24px
  full: 999px
spacing:
  page: 54px                    # 5% of width: the campaign carousel's measured margin (left, right, logo)
  section: 64px
  item: 24px
formats:                        # first = default
  - "1080x1350 (4:5 carousel)"  # all recent carousels / campaign slides
  - "1200x1200 (1:1 post)"      # most common single post
  - "595x842 (A4 paper)"        # ILAAP papers / ebooks: documents, not social
logo:
  position: top-left
  description: "Aptivaa wordmark: 'Apt' navy #133C64 + 'ivaa' blue #0179B3 on light; all white on dark; the dot on the i is #F3AC1C"
  height: 49px                  # on 1080 width; logo top-left at x 54, y 53 on every campaign slide except the closer
  files: {light: assets/logo-on-light.svg, dark: assets/logo-on-dark.svg}   # light = for light backgrounds
accepted_contrast:              # text-on-background pairs the brand uses on purpose; the observer accepts them
  - {text: accent, bg: primary}         # orange eyebrow on royal blue (campaign covers)
  - {text: accent, bg: link-blue}
  - {text: accent-yellow, bg: primary}
  - {text: "#FFFFFF", bg: accent}       # white chip labels on orange chips (campaign record bar)
  - {text: "#FFFFFF", bg: chip-blue}
  - {text: chip-blue, bg: "#FFFFFF"}    # page number on light
fixed_text:                     # brand elements that may appear without being in the client's copy; nothing else may
  - "#ManageEveryModel with Aptivaa"      # campaign hashtag (footer)
  - "THE UNMANAGED MODEL"                 # campaign eyebrow
  - "MODEL RECORD"                        # model-record bar label
  - "Inventory Development Validation Production Monitoring"   # the 5 lifecycle stages (Platform X)
infographic:
  canvas: {width: 1080, height: 1350}
  icon: {style: line, color: link-blue, stroke: 1.5, container: [none, glass_tile]}
---

# Aptivaa

Hand-written by Claude from the 80 designs in `D:\91Ninjas work projects\Aptiva` (2026). The colours, fonts and sizes
were measured: exact values from PDF text, and clustered raster colours for everything else. The families come
from looking at every post. This guide is the reference for judging the brand-agents output.

## Overview
Aptivaa sells credit-risk and model-risk software (Platform X) to banks, mostly in the Middle East and India.
The social work is expert, calm thought leadership about regulation, AI in credit and model governance, plus
a smaller people & culture stream and occasion posts. Every piece looks like a bank would trust it: clean grids,
lots of air, blue everywhere, one warm accent used sparingly.

## Colors
- **Blue carries the brand.** Royal blue #0045D4 for bright covers and festive posts. Navy #003680 → #011F49 →
  midnight #010827 for dark, serious slides. White plus pale blue #E2E8F9 for explainers.
- **One warm accent.** Orange #FF9702 (on chips, tags and eyebrows) and its sister yellow-orange #F9B002 (highlighted
  words and bullets on dark). It marks *the one thing to look at*: the current lifecycle step, the number that
  changed, the second line of a headline. It never fills a background, and appears at most 2–3 times per slide.
- **Text:** white on dark. On light: headlines navy #133C64, highlighted words link-blue #0077B3, body ink #231F20.
- **Never:** red, green or other hues for meaning; pure black backgrounds (dark is always a blue-black gradient).
- The culture series is the only warm world: cream #FFF2DD, soft yellow #FAD887, coffee brown #421A00.

## Typography
Poppins only (Shortcake script is reserved for Coffee chats).
- Headlines **Poppins Medium (500)**, sentence case, 2–3 short lines.
- Body is **Poppins Light (300)**. The light body weight is part of the look; don't set body in Regular.
- Eyebrows are small uppercase letter-spaced SemiBold in orange ("THE UNMANAGED MODEL").
- Big numbers: stats in SemiBold (700 / 690, $27); series numbers 01–05 are giant and ghosted on dark.
- Highlight 1–4 words of a headline in a second colour rather than bolding: blue #0077B3 on light, orange/yellow on dark.
- Sizes above are for the 1080px canvas (measured on 1200px posts and scaled); on 1200px multiply by 1.11.

## Layout
- Logo top-left at the page margin on every slide (a big logo bottom-right/left only on campaign closers).
- Left-aligned text block starting ~4.5% from the left; text stays in the left ~85% (right margin ~15%).
- Headline in the top third; visual (photo, 3D illustration, UI, cards) in the lower half.
- Carousels: page number "1/6" bottom-left, hashtag "#ManageEveryModel with Aptivaa" bottom-right; dark series
  use a swipe arrow (→ with orange dashes) top-right or bottom-right.

## Visual families
### Unmanaged Model campaign (#ManageEveryModel)
*Use for:* model governance, model risk, credit models, AI models, model lifecycle, checkpoints, validation, regulation, product (Platform X) carousels and statics  
*Background:* cover #0045D4 → #011F49 gradient; inner slides #FFFFFF → #E2E8F9  
*Text:* #FFFFFF on dark; #133C64 headline, #0077B3 highlight, #231F20 body on light. *Accents:* #FF9702 active step, eyebrow, contrast number

Exact layout of the 2026 carousel (1080x1350, measured from the designer's PDF; every slide uses the same grid):
- **Logo** top-left, x 54 / y 53, 49px tall (dark-on-light file on light slides, white on dark). Not on the closer,
  which has a big white wordmark instead.
- **Model-record bar** x 52, y 148, 976x100, radius 16, 1px border #3D8EE9, fill #014DCA at 55-60% opacity on dark
  (on light slides it reads as a pale blue tint, #DDE9FB). Left: "MODEL RECORD" (bar-label, uppercase, tracked) at
  y 172, the model name below it (bar-name 22px, as given in the copy, e.g. "SME lending"). Text #163D70 on light,
  #F6F9FF on dark. Right: **5 chips with the stage names as text** (not numbers), 43px tall, radius 8, 18px side
  padding, 12px gaps, right edge at x 1000: inactive #0C77D6 fill with a #3D8EE9 1px border, active #FF9700 with a
  #FFB13F border, labels white 15px. The copy's "Stage highlighted" says which chips are orange ("All five" = all
  orange). The stage names come from the copy (if the copy says "Live", the chip says "Live").
- **Kicker** at y 299: kicker style, UPPERCASE and letter-spaced (via textCase upper, the text itself stays as
  given), #163D70 on light. Cover and closer: cover-kicker, orange #FF9700.
- **Headline** at y 340 (cover 417), slide-headline 76px SemiBold, ONE text layer, full content width (972px), line
  height ~85px. On light slides it is two-tone: the first part #163D70, the last phrase #006ECF (style the range
  with text.style start/end textFills; the words do not change). On dark it is all #F6F9FF.
  Break lines at sentence or clause ends: "Every model on record." / "Every model checked." is two lines, never
  three.
- **Body** 24px under the headline: slide-body 28px #163D70 on light, max width ~860px; cover body 32px Light
  #D6E8FF.
- **Visual** in the lower half, y ~705-1175, full content width: a card x 54, w 972, radius 24, fill #E2EDFB,
  1px #3D8EE9 border. Rule card: a small label top-left (card-label 38px #163D70), an EXAMPLE tag top-right (#0C77D6
  fill, white 14px uppercase, 88x28, radius 4), the statement in card-statement 86px #163D70 with the key phrase in
  #FF9700. Chart card: legend top-left (22px, a 34x8 swatch each), a status tag top-right (#FF9700 fill, #11365B
  14px uppercase text), curves 4px (#0C67B8 solid with a soft blue gradient under it, #FF9700 dashed), a dashed
  vertical cut-off line with its label in a white box with a #3D8EE9 border.
  Screenshots (Platform X screens) are images the client supplies, placed in a dark window frame with orange
  outline highlights. If the screenshot was not supplied, leave an empty named image frame; never rebuild the
  screen with made-up fields or values.
- **Backgrounds:** light slides are #FFFFFD with two soft, blurred light-blue glows (top-right and bottom-left
  corners, ~#A9CBEF fading to transparent); never flat white. Cover and closer: a diagonal linear gradient, bright
  #0059D2 at the top-right to #021A45 at the bottom-left.
- **Cover stepper** (y 887-1011): five circles 120px, fill #03285B, 2px #FF9700 ring, a 140px #FF9700 halo at 10%;
  numbers 01-05 in white stepper-number; centres at x 151, 346, 540, 734, 929; joined by a 3px line that runs from
  blue #3D8EE9 to orange; labels under them (stepper-label 24px #F6F9FF, centred, y 1041).
- **Footer** y 1292: page number "n/N" bottom-left (footer 20px, #0C77D6 on light, #C1D8F2 on dark); the hashtag
  right-aligned to x 1019 (#163D70 on light, white on dark). Closer: "Bringing clarity to a world of risk | aptivaa.com"
  right-aligned, white.
- **Closer:** dark gradient, record bar with all chips orange, orange cover-kicker, white headline, body, then a
  196x8 orange bar at y 1007 and the big white wordmark (x 54, y 1060, ~516 wide).
- **Data slides:** dark glass cards (deep-navy fill, thin lighter border, radius ~16) with a tiny status badge
  (APPROVED in blue, LIVE in orange), a big number in white and its contrast number in orange, and an orange
  "MISMATCH" tag on a bracket connector.

### Dark editorial series
*Use for:* numbered thought-leadership carousels: trends, shifts, outlooks, regulation round-ups  
*Background:* #010827 → #141646 gradient (indigo glow), cover is a darkened navy photo  
*Text:* #FFFFFF headings and body; #2E303B giant numbers. *Accents:* #F9B002 highlighted line and bullets

For example "The Evolving Risk Landscape" and "The Shift from Risk Reporting to Risk Response".
- **Background:** near-black navy → indigo/violet glow (#010827 → #141646/#060062).
- **Cover:** a darkened duotone photo in navy.
- **Text:** a white headline whose second line is yellow-orange #F9B002.
- **Inner slides:** a giant ghost number (#2E303B, ~176px), a yellow dot bullet, a white Medium heading and Light
  body. A faint indigo line icon sits bottom-right, with a swipe arrow top-right.

### Royal-blue photo series
*Use for:* single-topic posts with a strong photo: AI, credit, markets  
*Background:* #0045D4 flat top half, blue-graded photo bottom half  
*Text:* #FFFFFF. *Accents:* #00BEF2 glow details only

For example "AI is changing credit risk modeling".
- **Layout:** text on flat royal blue #0045D4 in the top half; the bottom half is a photo graded to blue
  (blue mono/duotone, glowing data overlays).
- **Text:** a white headline and Light subline, with an arrow bottom-right.

### Light airy explainer
*Use for:* explainers, comparisons, stats, lists, 'did you know' posts, research summaries  
*Background:* #FFFFFF with #E2E8F9 corner glows  
*Text:* #133C64 headline, #0077B3 highlight, #231F20 body. *Accents:* #0077B3 numbers and lines; #FF9702 only for one key mark

For example "Same portfolio. Different provisions.", "Your borrower has borrowers" and the "$27" stat.
- **Background:** white with soft pale-blue glows in the corners.
- **Text:** headline in navy #133C64 or blue #0077B3, Light ink body.
- **Visuals:** frosted-glass 3D illustrations in blue (documents, charts, banks), numbered lists (01, 02…) with
  thin grey dividers, outlined flow boxes with thin arrows, and blue-mono photos in the bottom half.

### Quiz / engagement
*Use for:* quizzes, spot the odd one out, crosswords, polls  
*Background:* #0045D4 → #003680 gradient  
*Text:* #FFFFFF on the card; #133C64 on white option pills. *Accents:* #0045D4 letter circles

For example "Spot the odd one out" and the crossword.
- **Layout:** a royal-blue background with glass 3D question marks and a frosted dark card.
- **Options:** white pill options with a lettered circle (A–D) in blue.

### Event / webinar
*Use for:* webinars, events, launches, speaker announcements, registrations  
*Background:* #0045D4 → #011F49 gradient  
*Text:* #FFFFFF. *Accents:* #00BEF2 highlighted words; white register pill

- **Background:** a blue gradient with a glass 3D bank/AI illustration.
- **Content:** a big white headline with the key words in light blue, and speakers as round photos with name, role
  and company.
- **Footer:** a date | time bar and a "Register now →" pill. Co-brands are allowed here.

### People & culture
*Use for:* employees, culture, coffee chats, rules of thumb, onboarding, team stories  
*Background:* #FFF2DD cream → #FAD887 soft yellow  
*Text:* #133C64 (Rules of Thumb), #421A00 (Coffee chats). *Accents:* #0045D4 labels; #421A00 doodles

- **3 Rules of Thumb:** a cream → soft yellow gradient with hand-drawn doodles (paper plane, magnifier), a
  polaroid-style photo with a light frame, a blue Medium headline, "#1 Productivity" label boxes, and the
  hashtag #3RulesOfThumb.
- **Coffee chats:** a cream background with the Shortcake script in brown #421A00, polaroid photos with tape,
  brown hand-drawn coffee doodles and the hashtag #coffee chats.

### Occasion days
*Use for:* festivals, national days, awareness days, greetings  
*Background:* #0045D4 full bleed  
*Text:* #FFFFFF. *Accents:* #FF9702 small glow detail

- **Layout:** full-bleed royal blue with one white line illustration or a big logo.
- **Text:** a short line that ties the day to foresight or risk ("Light travels ahead. So does foresight.").

## Imagery
- Photos are **always graded blue**: a monochrome or duotone navy → bright blue grade, often with data or chart
  glow overlays. Untreated stock photos do not appear. On light slides the graded photo sits as a full-bleed
  bottom band.
- 3D illustrations are frosted glass in blues with small cyan or white highlights.
- Product screenshots are real Platform X UI in a dark window frame, with orange highlight outlines on the part
  being discussed.
- People photos (culture) keep natural colour inside a polaroid frame. This is the only untreated photography.

## Components
- **Model-record bar:** an outlined panel with "MODEL RECORD" as the label, the model name and 5 stage chips; the
  active stage is orange, the others blue.
- **Status badge:** tiny uppercase chip (APPROVED in blue, LIVE in orange).
- **Glass card:** deep-navy fill, 1px lighter border, radius 16.
- **Numbered stepper:** circles outlined in orange, joined by a line, with labels under them.
- **Option pill:** white pill with a lettered blue circle.
- **Footer:** page number bottom-left, campaign hashtag bottom-right, both in the label style. The copy may list
  "Aptivaa logo" under Footer; the logo still goes top-left (the brand decides placement, the copy decides words).

## Content
The client's copy is pre-approved. Put it on the design word for word. Never add eyebrows, labels, taglines, numbers
or captions of your own. Only the `fixed_text` items above may be added without being in the copy. If a component
needs text that was not given (for example the model name in the model-record bar), leave that part out.
Copy tables: the Element column (Kicker, Headline, Sub-line, Footer) says which text it is, not where it goes;
placement follows this guide. A Visual row is a description: only words in quotes are text to place. Don't add
extra rows, labels, axis values, sample data, scales or captions to a visual (e.g. a "Risk grade 1-7" row under a
rule card that only gives the rule).

## Do's and Don'ts
- Do highlight only the key words, in blue on light and orange/yellow on dark.
- Do keep body text in Poppins Light, and headlines in sentence case.
- Do grade every stock photo to the brand blues.
- Don't use orange for backgrounds or large areas; don't use more than one warm accent per slide.
- Don't use pure black or flat grey backgrounds; dark means a blue-black gradient.
- Don't use Shortcake or the warm palette outside people & culture posts.
- Don't crowd the slide: one idea per slide, and short lines.
