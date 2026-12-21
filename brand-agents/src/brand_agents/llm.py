"""Asking a Strands agent for a typed answer, in a way that also works with small models.

Small models are bad at JSON Schema and at tool-calling-based structured output, but good at copying a
filled-in example. So each request shows the answer's *shape* as an example, the reply is parsed
leniently (code fences, trailing commas, prose around it), validated with pydantic, and on failure the
validation errors go back to the same agent for a corrected answer.
"""
from __future__ import annotations

import json
import re
import threading
import time
import typing
from pathlib import Path
from typing import Any, get_args, get_origin

from pydantic import BaseModel, ValidationError
from strands import Agent

from .models import LLMConfig, make_model

_log_lock = threading.Lock()


class Log:
    """Every agent call, in order, as markdown: what each agent was asked and what it answered."""

    def __init__(self, path: Path | None):
        self.path = path
        self.n = 0
        if path:
            path.parent.mkdir(parents=True, exist_ok=True)

    def write(self, agent: str, prompt: str, images: int, answer: str, secs: float, note: str = ""):
        if not self.path:
            return
        with _log_lock:
            self.n += 1
            with self.path.open("a", encoding="utf-8") as f:
                f.write(f"\n\n## {self.n}. {agent}  ({secs:.0f}s, {images} image(s)){' - ' + note if note else ''}\n\n"
                        f"<details><summary>prompt</summary>\n\n```\n{prompt[:6000]}\n```\n</details>\n\n"
                        f"```\n{answer[:8000]}\n```\n")


def image_block(jpeg: bytes) -> dict:
    return {"image": {"format": "jpeg", "source": {"bytes": jpeg}}}


def shape(model: type[BaseModel], indent: int = 0) -> str:
    """A filled-in example of the model, with each field's description as its value."""
    pad = "  " * (indent + 1)
    lines = ["{"]
    fields = list(model.model_fields.items())
    for i, (name, f) in enumerate(fields):
        lines.append(f'{pad}"{name}": {_example(f.annotation, f.description or name, indent + 1)}{"," if i < len(fields) - 1 else ""}')
    lines.append("  " * indent + "}")
    return "\n".join(lines)


def _example(t: Any, desc: str, indent: int) -> str:
    origin = get_origin(t)
    if origin in (list, typing.List):
        (inner,) = get_args(t) or (str,)
        return f"[{_example(inner, desc, indent)}, ...]"
    if origin is typing.Literal:
        return " | ".join(json.dumps(a) for a in get_args(t))
    if origin in (typing.Union, getattr(__import__("types"), "UnionType", None)):
        args = [a for a in get_args(t) if a is not type(None)]
        return _example(args[0], desc, indent)
    if isinstance(t, type) and issubclass(t, BaseModel):
        return shape(t, indent)
    if t is bool:
        return "true | false"
    if t in (int, float):
        return f"<number: {desc}>"
    return json.dumps(f"<{desc}>")


def parse_json(text: str) -> Any:
    """The first JSON object (or array) in a model reply, forgiving the usual small-model mistakes."""
    text = re.sub(r"<think>.*?</think>", "", text, flags=re.S)
    m = re.search(r"```(?:json)?\s*(.*?)```", text, flags=re.S)
    if m and m.group(1).strip()[:1] in "[{":
        text = m.group(1)
    start = min([i for i in (text.find("{"), text.find("[")) if i >= 0], default=-1)
    if start < 0:
        raise ValueError("no JSON object in the reply")
    s = text[start:]
    end = _balanced_end(s)
    s = s[:end] if end else s
    for attempt in (s, _repair(s), *(_close_truncated(_repair(s)) if not end else [])):
        try:
            return json.loads(attempt)
        except json.JSONDecodeError:
            continue
    raise ValueError("reply is not valid JSON")


def _close_truncated(s: str) -> list[str]:
    """Candidates for a reply cut off at max_tokens: drop the unfinished last element, then close the open brackets.
    Tried from the latest cut point backwards so as much of the answer as possible is kept."""
    stack, in_str, esc, cuts = [], False, False, []
    for i, ch in enumerate(s):
        if in_str:
            esc = (ch == "\\") and not esc
            if ch == '"' and not esc:
                in_str = False
            continue
        if ch == '"':
            in_str = True
        elif ch in "[{":
            stack.append("]" if ch == "[" else "}")
            cuts.append((i + 1, list(stack)))
        elif ch in "]}":
            if stack:
                stack.pop()
            cuts.append((i + 1, list(stack)))
        elif ch == ",":
            cuts.append((i, list(stack)))
    return [s[:i] + "".join(reversed(st)) for i, st in reversed(cuts[-12:])]


def _balanced_end(s: str) -> int:
    depth, in_str, esc = 0, False, False
    for i, ch in enumerate(s):
        if in_str:
            esc = (ch == "\\") and not esc
            if ch == '"' and not esc:
                in_str = False
            continue
        if ch == '"':
            in_str = True
        elif ch in "[{":
            depth += 1
        elif ch in "]}":
            depth -= 1
            if depth == 0:
                return i + 1
    return 0


def _repair(s: str) -> str:
    s = re.sub(r",\s*([}\]])", r"\1", s)                    # trailing commas
    s = s.replace("“", '"').replace("”", '"').replace("’", "'")
    s = re.sub(r"(?m)//[^\n\"]*$", "", s)                   # // comments
    depth = s.count("{") - s.count("}")
    bdepth = s.count("[") - s.count("]")
    return s + "]" * max(0, bdepth) + "}" * max(0, depth)   # a reply cut off at max_tokens


class Asker:
    """Makes Strands agents from one LLM config and asks them for typed answers."""

    def __init__(self, cfg: LLMConfig, log: Log, progress=print):
        self.cfg = cfg
        self.log = log
        self.progress = progress
        self.calls = 0
        self.tokens = {"in": 0, "out": 0}

    def agent(self, system_prompt: str, vision: bool = False, tools: list | None = None, max_tokens: int | None = None) -> Agent:
        return Agent(model=make_model(self.cfg, vision=vision, max_tokens=max_tokens), system_prompt=system_prompt,
                     tools=tools or [], callback_handler=None)

    def ask(self, name: str, system_prompt: str, prompt: str, schema: type[BaseModel], images: list[bytes] = (),
            retries: int = 2, tools: list | None = None, max_tokens: int | None = None) -> BaseModel:
        agent = self.agent(system_prompt, vision=bool(images), tools=tools, max_tokens=max_tokens)
        full = (f"{prompt}\n\nAnswer with ONLY a JSON object in exactly this shape (replace each <...> with the real "
                f"value; keep the keys; no extra text):\n{shape(schema)}")
        content: list[dict] = [image_block(b) for b in images] + [{"text": full}]
        last_err = ""
        for attempt in range(retries + 1):
            t0 = time.time()
            try:
                result = agent(content)
            except Exception as e:  # noqa: BLE001 - network / provider errors: retry, then give up loudly
                last_err = f"{type(e).__name__}: {e}"
                partial = _partial_text(agent) if "MaxTokens" in type(e).__name__ else ""
                self.log.write(name, full, len(images), f"ERROR {last_err}" + (f"\n\npartial:\n{partial}" if partial else ""),
                               time.time() - t0, f"attempt {attempt + 1}")
                if partial:  # cut off mid-answer: the truncation repair in parse_json often still gives a usable object
                    try:
                        return schema.model_validate(_coerce(parse_json(partial), schema))
                    except (ValueError, ValidationError):
                        pass
                if attempt == retries:
                    raise
                time.sleep(3 * (attempt + 1))
                content = [image_block(b) for b in images] + [{"text": full}]
                agent = self.agent(system_prompt, vision=bool(images), tools=tools, max_tokens=max_tokens)
                continue
            self.calls += 1
            self._count(result)
            text = _text_of(result)
            self.log.write(name, full if attempt == 0 else content[0].get("text", ""), len(images) if attempt == 0 else 0,
                           text, time.time() - t0, f"attempt {attempt + 1}")
            try:
                return schema.model_validate(_coerce(parse_json(text), schema))
            except (ValueError, ValidationError) as e:
                last_err = str(e)[:1500]
                # Follow-up turn in the same conversation: the agent sees its own answer and the errors.
                content = [{"text": f"That answer could not be used: {last_err}\nReply again with ONLY the corrected JSON object."}]
        raise RuntimeError(f"{name}: no valid answer after {retries + 1} tries: {last_err}")

    def _count(self, result):
        try:
            u = result.metrics.accumulated_usage
            self.tokens["in"] += u.get("inputTokens", 0)
            self.tokens["out"] += u.get("outputTokens", 0)
        except Exception:  # noqa: BLE001
            pass


def _partial_text(agent) -> str:
    """Text of the last (cut-off) assistant message Strands kept after MaxTokensReachedException."""
    try:
        msg = next(m for m in reversed(agent.messages) if m.get("role") == "assistant")
        return "\n".join(c.get("text", "") for c in msg.get("content", []) if isinstance(c, dict)).strip()
    except (StopIteration, AttributeError):
        return ""


def _text_of(result) -> str:
    msg = getattr(result, "message", None) or {}
    parts = [c.get("text", "") for c in msg.get("content", []) if isinstance(c, dict)]
    return "\n".join(p for p in parts if p) or str(result)


def _coerce(data: Any, schema: type[BaseModel]) -> Any:
    """Small models sometimes wrap the object ({"answer": {...}}) or return a bare list for a one-list model."""
    fields = list(schema.model_fields)
    if isinstance(data, list) and len(fields) == 1:
        return {fields[0]: data}
    if isinstance(data, dict) and len(data) == 1 and not (set(data) & set(fields)):
        inner = next(iter(data.values()))
        if isinstance(inner, dict):
            return inner
        if isinstance(inner, list) and len(fields) == 1:
            return {fields[0]: inner}
    return data
