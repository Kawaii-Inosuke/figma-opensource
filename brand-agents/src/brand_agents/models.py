"""Which LLM the agents run on. Any provider works: the agents never depend on one model's quirks.

Pick with environment variables (or the CLI flags of the same meaning):
    BRAND_AGENTS_PROVIDER   anthropic | openai | gemini | litellm | openrouter | groq | ollama | openai-compatible
    BRAND_AGENTS_MODEL      model id for that provider (a default is used if unset)
    BRAND_AGENTS_VISION_MODEL   optional: a different model for the steps that look at images
    BRAND_AGENTS_BASE_URL   for openai-compatible servers (LM Studio, vLLM, Together, ...)
    BRAND_AGENTS_API_KEY    key for that provider; else the provider's usual variable
                            (ANTHROPIC_API_KEY, OPENAI_API_KEY, GEMINI_API_KEY, OPENROUTER_API_KEY, GROQ_API_KEY)
    BRAND_AGENTS_TIER       small | large. "small" (default for ollama) makes the agents work in smaller
                            pieces: fewer images per call, shorter answers, more checking.
"""
from __future__ import annotations

import os
from dataclasses import dataclass

DEFAULT_MODEL = {
    "anthropic": "claude-sonnet-5-5",
    "openai": "gpt-5-mini",
    "gemini": "gemini-2.5-flash",
    "litellm": "openai/gpt-5-mini",
    "openrouter": "google/gemini-2.5-flash",
    "groq": "meta-llama/llama-4-scout-17b-16e-instruct",
    "ollama": "qwen3-vl:4b",
    "openai-compatible": "",
}
KEY_ENV = {
    "anthropic": "ANTHROPIC_API_KEY", "openai": "OPENAI_API_KEY", "gemini": "GEMINI_API_KEY",
    "openrouter": "OPENROUTER_API_KEY", "groq": "GROQ_API_KEY",
}
BASE_URL = {
    "openrouter": "https://openrouter.ai/api/v1",
    "groq": "https://api.groq.com/openai/v1",
    "ollama": "http://127.0.0.1:11434/v1",
}


@dataclass
class LLMConfig:
    provider: str = "anthropic"
    model: str = ""
    vision_model: str = ""
    api_key: str = ""
    base_url: str = ""
    tier: str = ""             # small | large
    max_tokens: int = 4096
    temperature: float = 0.2
    # Extra output room for models that think before answering (qwen3, deepseek-r1 ...): their reasoning counts
    # against max_tokens, and on local models it cannot always be switched off. -1 = auto (3000 for ollama).
    think_tokens: int = -1

    @classmethod
    def from_env(cls, **override) -> "LLMConfig":
        e = os.environ.get
        c = cls(provider=e("BRAND_AGENTS_PROVIDER", "") or _guess_provider(), model=e("BRAND_AGENTS_MODEL", ""),
                vision_model=e("BRAND_AGENTS_VISION_MODEL", ""), api_key=e("BRAND_AGENTS_API_KEY", ""),
                base_url=e("BRAND_AGENTS_BASE_URL", ""), tier=e("BRAND_AGENTS_TIER", ""),
                think_tokens=int(e("BRAND_AGENTS_THINK_TOKENS", "-1")))
        for k, v in override.items():
            if v not in (None, ""):
                setattr(c, k, v)
        c.provider = c.provider.lower()
        if c.provider not in DEFAULT_MODEL:
            raise ValueError(f"unknown provider {c.provider!r}; use one of {', '.join(DEFAULT_MODEL)}")
        c.model = c.model or DEFAULT_MODEL[c.provider]
        if not c.model:
            raise ValueError("set BRAND_AGENTS_MODEL (no default for openai-compatible)")
        c.api_key = c.api_key or os.environ.get(KEY_ENV.get(c.provider, ""), "")
        c.base_url = c.base_url or BASE_URL.get(c.provider, "")
        c.tier = c.tier or ("small" if c.provider == "ollama" else "large")
        if c.think_tokens < 0:
            c.think_tokens = 3000 if c.provider == "ollama" else 0
        if c.provider in KEY_ENV and not c.api_key:
            raise ValueError(f"no API key: set {KEY_ENV[c.provider]} or BRAND_AGENTS_API_KEY")
        return c

    @property
    def small(self) -> bool:
        return self.tier == "small"

    def describe(self) -> str:
        v = f", vision: {self.vision_model}" if self.vision_model and self.vision_model != self.model else ""
        return f"{self.provider}:{self.model}{v} (tier {self.tier})"


def _guess_provider() -> str:
    for p in ("anthropic", "openai", "gemini", "openrouter", "groq"):
        if os.environ.get(KEY_ENV[p]):
            return p
    return "ollama"


def make_model(c: LLMConfig, vision: bool = False, max_tokens: int | None = None):
    """A Strands model object for this config."""
    model_id = (c.vision_model if vision and c.vision_model else c.model)
    mt = (max_tokens or c.max_tokens) + c.think_tokens
    if c.provider == "anthropic":
        from strands.models.anthropic import AnthropicModel

        return AnthropicModel(client_args={"api_key": c.api_key}, model_id=model_id, max_tokens=mt,
                              params={"temperature": c.temperature})
    if c.provider == "gemini":
        from strands.models.gemini import GeminiModel

        return GeminiModel(client_args={"api_key": c.api_key}, model_id=model_id,
                           params={"temperature": c.temperature, "max_output_tokens": mt})
    if c.provider == "litellm":
        from strands.models.litellm import LiteLLMModel

        args = {"api_key": c.api_key} if c.api_key else {}
        if c.base_url:
            args["api_base"] = c.base_url
        return LiteLLMModel(client_args=args, model_id=model_id, params={"max_tokens": mt, "temperature": c.temperature})
    # openai, openrouter, groq, ollama, openai-compatible: all speak the OpenAI chat API.
    from strands.models.openai import OpenAIModel

    args = {"api_key": c.api_key or "not-needed"}
    if c.base_url:
        args["base_url"] = c.base_url
    params: dict = {"max_completion_tokens" if c.provider == "openai" else "max_tokens": mt}
    if not (c.provider == "openai" and model_id.startswith(("gpt-5", "o"))):
        params["temperature"] = c.temperature  # reasoning models reject temperature
    return OpenAIModel(client_args=args, model_id=model_id, params=params)
