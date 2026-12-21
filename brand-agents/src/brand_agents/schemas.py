"""What each agent answers. Colours are always palette ids (C1, C2, ...) from the measured palette, never
hex values typed by a model, so no agent can invent a colour."""
from __future__ import annotations

from typing import Literal

from pydantic import BaseModel, Field, field_validator

Kind = Literal["social post", "carousel slide", "infographic", "document page", "ad or banner", "presentation slide",
               "product UI screenshot", "photo or stock image", "other brand or template", "other"]
DESIGN_KINDS = {"social post", "carousel slide", "infographic", "document page", "ad or banner", "presentation slide"}


class Scout(BaseModel):
    """First look at the most typical designs: what is this brand?"""
    brand_name: str = Field(description="the brand name as written in the logo")
    logo: str = Field(description="what the logo looks like: wordmark/symbol, colours, any detail like a coloured dot")
    logo_position: str = Field(description="where the logo usually sits, e.g. top-left")
    industry: str = Field(description="what the company does, judged from the content")
    overall_look: str = Field(description="two sentences on the overall visual style")


class Tile(BaseModel):
    n: int = Field(description="the tile number printed above the image")
    kind: str = Field(description="one of: social post, carousel slide, infographic, document page, ad or banner, "
                                  "presentation slide, product UI screenshot, photo or stock image, other brand or template, other")
    on_brand: bool = Field(description="true if it carries this brand's logo or clearly its style")
    description: str = Field(description="one sentence: background, main elements, text colour")

    @field_validator("kind")
    @classmethod
    def _kind(cls, v: str) -> str:
        v = v.strip().lower()
        for k in Kind.__args__:  # type: ignore[attr-defined]
            if v == k or v.split()[0] in k.split():
                return k
        return "other"


class SheetReview(BaseModel):
    tiles: list[Tile] = Field(description="one entry per numbered tile")


class Component(BaseModel):
    name: str = Field(description="short name, e.g. stepper chip row, number badge, photo band")
    description: str = Field(description="what it looks like and where it sits")
    colors: list[str] = Field(default_factory=list, description="palette ids it uses, e.g. C2")


class FamilySpec(BaseModel):
    name: str = Field(description="2-4 word name for this visual family, e.g. Royal blue gradient")
    purpose: str = Field(description="what kind of content uses this family")
    background: str = Field(description="the background: solid/gradient/photo, with palette ids")
    background_ids: list[str] = Field(description="palette ids of the background colours")
    text_ids: list[str] = Field(description="palette ids of the headline and body text colours")
    accent_ids: list[str] = Field(description="palette ids of highlight/accent colours (can be empty)")
    layout: str = Field(description="where logo, headline, body, imagery sit; alignment; margins")
    typography: str = Field(description="headline vs body: weight, size relation, highlighted words, case")
    imagery: str = Field(description="photos, 3D renders, line icons, doodles, charts...; their style")
    components: list[Component] = Field(description="repeating elements in this family")
    dos: list[str] = Field(description="3-5 rules a designer must follow for this family")
    donts: list[str] = Field(description="2-4 things that would break this family")


class Voice(BaseModel):
    tone: list[str] = Field(description="3-5 adjectives for the tone of the copy")
    headline_patterns: list[str] = Field(description="recurring headline shapes, with a real example each")
    casing: str = Field(description="sentence case / title case / caps, and where")
    conventions: list[str] = Field(description="numbering (01, 02), hashtags, CTAs, sign-offs, emoji use, punctuation")
    vocabulary: list[str] = Field(description="words and phrases the brand repeats")
    avoid: list[str] = Field(description="things the copy never does")


class FontGuess(BaseModel):
    classification: str = Field(description="geometric sans | humanist sans | grotesque sans | serif | slab | script | display")
    best_match: str = Field(description="the closest font from the candidate list")
    weights_seen: list[str] = Field(description="weights visible, e.g. Light, Medium, Bold")
    notes: str = Field(description="what gave it away, e.g. round o, single-storey a")


class ColorRole(BaseModel):
    role: str = Field(description="token name in kebab-case, e.g. primary, accent, ink, surface, deep-navy")
    id: str = Field(description="palette id, e.g. C3")
    usage: str = Field(description="where this colour is used")


class TypeRole(BaseModel):
    role: str = Field(description="token name: display, title, heading, body, caption, label...")
    id: str = Field(description="type scale id, e.g. T2")
    usage: str = Field(description="what text uses this style")


class BrandSpec(BaseModel):
    description: str = Field(description="one sentence describing the brand's visual language")
    overview: str = Field(description="3-4 sentences: who the designs are for, the feel, what makes them recognisable")
    color_roles: list[ColorRole] = Field(description="6-12 colour tokens; must include primary, accent, ink (text), surface (background)")
    type_roles: list[TypeRole] = Field(description="3-6 text styles mapped to the measured type scale")
    components: list[Component] = Field(description="4-10 brand-wide components (logo lockup, chips, badges, cards...)")
    layout_rules: list[str] = Field(description="4-8 layout rules: margins, logo spot, alignment, grid, formats")
    dos: list[str] = Field(description="5-8 do's")
    donts: list[str] = Field(description="5-8 don'ts")


class Issue(BaseModel):
    claim: str = Field(description="the statement in the guide that is wrong or missing")
    evidence: str = Field(description="what the images actually show")
    fix: str = Field(description="the corrected statement")


class Review(BaseModel):
    verdict: Literal["pass", "revise"] = Field(description="pass if the guide matches the images")
    issues: list[Issue] = Field(description="problems found (empty if pass)")

    @field_validator("verdict", mode="before")
    @classmethod
    def _verdict(cls, v):
        return "pass" if str(v).strip().lower().startswith("pass") else "revise"
