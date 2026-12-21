"""The agents. Each one is a Strands agent with one narrow job, a short system prompt, and the measured
evidence in front of it, so it interprets instead of guessing. Order (see pipeline.py):

    scout        looks at the most typical designs: brand name, logo, industry, overall look
    curator      sorts every design: is it the brand's own design work, and what kind of piece is it
    family       one per visual family: background, text colours, layout, imagery, components, rules
    typographer  only when no PDF/SVG names the fonts: classifies the type from crops of real text
    voice        reads all the text found in the designs: tone, headline patterns, conventions
    synthesizer  turns families + palette + type scale into the brand-wide guide (tokens and rules)
    critic       compares the written guide with designs and lists what is wrong; synthesizer fixes it
"""
from __future__ import annotations

from .llm import Asker
from .schemas import BrandSpec, FamilySpec, FontGuess, Review, Scout, SheetReview, Voice

BASE = ("You are part of a team of brand designers reverse-engineering a client's design system from their past "
        "designs. Be concrete and visual: name colours by palette id, positions by where they are on the canvas, "
        "sizes relative to the canvas. Never invent what you cannot see. Keep sentences short.")


def scout(a: Asker, sheet: bytes, n: int, brand_hint: str = "") -> Scout:
    hint = f"The client is called '{brand_hint}'. " if brand_hint else ""
    return a.ask("scout", BASE + " You do the first look.",
                 f"{hint}These {n} numbered tiles are the most typical designs from one client's folder. "
                 "Identify the brand: read the logo, describe it, say where it sits, what the company does, and the overall look.",
                 Scout, images=[sheet])


def curate(a: Asker, sheet: bytes, labels: list[str], brand: Scout) -> SheetReview:
    listing = "\n".join(f"{i + 1}. {l}" for i, l in enumerate(labels))
    return a.ask("curator", BASE + " You sort designs: which are the brand's own finished design work.",
                 f"Brand: {brand.brand_name}. Logo: {brand.logo}, usually {brand.logo_position}. Look: {brand.overall_look}\n\n"
                 f"The image shows {len(labels)} numbered tiles (file names below; a name like 'delete' or 'copy' means "
                 "the designer doubted it, but judge the picture, not the name):\n" + listing + "\n\n"
                 "For EVERY tile: what kind of piece it is, whether it is this brand's own design (its logo or clearly its "
                 "style; a generic template, a stock photo, a screenshot of another site or another brand's post is NOT), "
                 "and one sentence describing it.",
                 SheetReview, images=[sheet], max_tokens=300 + 140 * len(labels))


def family(a: Asker, sheet: bytes, n: int, evidence: str, palette: str, brand: Scout) -> FamilySpec:
    return a.ask("family", BASE + " You document one visual family (a sub-style the brand uses repeatedly).",
                 f"Brand: {brand.brand_name}. Logo: {brand.logo}.\n\nThe image shows {n} designs from ONE visual family. "
                 f"Measured palette (refer to colours ONLY by these ids):\n{palette}\n\n"
                 f"Measurements of these designs:\n{evidence}\n\n"
                 "Describe this family precisely enough that a designer could make a new design in it: background, "
                 "text colours, accents, layout (where logo, headline, body, imagery go), typography, imagery style, "
                 "repeating components, and rules. Use palette ids (C1, C2...) for every colour.",
                 FamilySpec, images=[sheet], max_tokens=1800)


FONT_CANDIDATES = ["Poppins", "Montserrat", "Inter", "Roboto", "Open Sans", "Lato", "Nunito", "Raleway", "Work Sans",
                   "DM Sans", "Manrope", "Plus Jakarta Sans", "Source Sans 3", "Helvetica / Arial", "Futura", "Gotham",
                   "Avenir", "Proxima Nova", "Outfit", "Urbanist", "Sora", "Playfair Display", "Merriweather", "Lora",
                   "Georgia", "Libre Baskerville", "Bebas Neue", "Oswald", "Anton", "a script / handwritten face"]


def typographer(a: Asker, crops: bytes, n: int) -> FontGuess:
    return a.ask("typographer", BASE + " You identify typefaces.",
                 f"The image shows {n} crops of real text lines from the brand's designs. Classify the main typeface and "
                 f"pick the closest match from this list: {', '.join(FONT_CANDIDATES)}. Check: is 'a' single- or "
                 "double-storey, is 'o' a perfect circle, are terminals flat or angled, is 'G' spurred.",
                 FontGuess, images=[crops], max_tokens=600)


def voice(a: Asker, lines: list[str], brand: Scout) -> Voice:
    text = "\n".join(f"- {l}" for l in lines)
    return a.ask("voice", BASE + " You are the brand's copy editor.",
                 f"Brand: {brand.brand_name} ({brand.industry}). These are text lines read from its designs "
                 f"(OCR, so ignore small typos):\n{text}\n\nDescribe how the brand writes.",
                 Voice, max_tokens=1500)


def synthesize(a: Asker, context: str, feedback: str = "") -> BrandSpec:
    fb = f"\n\nYOUR PREVIOUS DRAFT HAD THESE PROBLEMS - fix every one:\n{feedback}" if feedback else ""
    return a.ask("synthesizer", BASE + " You are the lead designer writing the brand's design system.",
                 "Write the brand-wide design system from the evidence below. Colour roles and type roles MUST use the "
                 "palette ids (C1..) and type scale ids (T1..) given; the code turns them into exact values. Rules must be "
                 "specific and checkable (e.g. 'logo top-left, ~5% from the edges'), not generic advice.\n\n"
                 + context + fb, BrandSpec, max_tokens=3500)


def critic(a: Asker, sheet: bytes, n: int, guide: str) -> Review:
    return a.ask("critic", BASE + " You are a strict design reviewer checking a written brand guide against real designs.",
                 f"The image shows {n} real designs by this brand. Here is the guide written about them:\n\n{guide}\n\n"
                 "Find statements in the guide that these designs contradict, and important things the designs show "
                 "that the guide misses (a colour, a component, a layout habit). At most 6 issues, most important first. "
                 "If the guide is accurate, verdict pass with no issues.",
                 Review, images=[sheet], max_tokens=1500)
