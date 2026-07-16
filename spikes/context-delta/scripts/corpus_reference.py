#!/usr/bin/env python3
"""The mandatory scripted reference client (PRD corpus roster): the openai
Python SDK driving the five scripted cases through the capture tap. The SDK's
deterministic serialization anchors G1 — it separates "canonicalization is
unsound" from "this client is weird".

SYNTHETIC CONTENT ONLY. Every message is generated here; no real conversation
ever flows through the tap (PRD contract).

Run (tap must be up with --client openai-python-sdk):
    scripts/.venv/bin/python scripts/corpus_reference.py \
        [--tap http://127.0.0.1:8940] [--model google/gemma-4-e2b]

Cases (each resets the tap's case label + turn counter):
  long-text          50 turns, text-only          (the G1 window)
  multimodal         8 turns, the SAME synthetic PNG at turns 0 and 4
                     (repeat-attachment: blob collapse evidence)
  edited-history     10 turns, then user turn index 3 is EDITED, +3 turns
  regenerate         10 turns, then the last assistant reply is dropped and
                     regenerated, +2 turns
  system-prompt-edit 6 turns, the system prompt is REWRITTEN, +4 turns
"""

import argparse
import base64
import json
import struct
import sys
import urllib.request
import zlib

from openai import OpenAI

SYSTEM = "You are a terse synthetic-corpus assistant. Answer in one short sentence."
SYSTEM_EDITED = (
    "You are a terse synthetic-corpus assistant. Answer in one short sentence. "
    "Prefer nautical metaphors."
)

WORDS = [
    "amber", "basalt", "cedar", "delta", "ember", "fjord", "garnet", "harbor",
    "isthmus", "juniper", "krill", "lantern", "meridian", "nadir", "obsidian",
    "pumice", "quarry", "rivulet", "sandbar", "tundra",
]

# Overridable by wrappers (corpus_openwebui): reply-token budget and a case
# label suffix so a re-run never overwrites captured evidence (append-only).
MAX_TOKENS = 60
CASE_SUFFIX = ""


def user_text(i: int) -> str:
    w = WORDS[i % len(WORDS)]
    return (
        f"Synthetic corpus turn {i}: say one short sentence that mentions "
        f"the word '{w}' and the number {i}."
    )


def synthetic_png() -> bytes:
    """A deterministic 16x16 PNG (no PIL). Constant bytes across runs."""
    w = h = 16
    raw = b""
    for y in range(h):
        raw += b"\x00" + bytes(
            v for x in range(w) for v in ((x * 16) % 256, (y * 16) % 256, 128)
        )

    def chunk(tag: bytes, data: bytes) -> bytes:
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


def set_case(tap: str, case: str) -> None:
    case = case + CASE_SUFFIX
    req = urllib.request.Request(
        f"{tap}/spike/case",
        data=json.dumps({"case": case}).encode(),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    urllib.request.urlopen(req).read()
    print(f"== case: {case}")


def turn(client: OpenAI, model: str, messages: list) -> str:
    """One streamed request through the tap; returns the accumulated content —
    exactly what a straightforward app appends back as the assistant echo."""
    stream = client.chat.completions.create(
        model=model,
        messages=messages,
        max_tokens=MAX_TOKENS,
        stream=True,
        extra_body={"reasoning": "off"},
    )
    content = ""
    for chunk in stream:
        delta = chunk.choices[0].delta if chunk.choices else None
        if delta and delta.content:
            content += delta.content
    return content


def run_case_long_text(client, model, tap):
    set_case(tap, "long-text")
    messages = [{"role": "system", "content": SYSTEM}]
    for i in range(50):
        messages.append({"role": "user", "content": user_text(i)})
        reply = turn(client, model, messages)
        messages.append({"role": "assistant", "content": reply})
        print(f"  turn {i}: {len(reply)}B reply, history {len(messages)} msgs")


def run_case_multimodal(client, model, tap):
    set_case(tap, "multimodal")
    png_b64 = base64.b64encode(synthetic_png()).decode()
    image_part = {
        "type": "image_url",
        "image_url": {"url": f"data:image/png;base64,{png_b64}"},
    }
    messages = [{"role": "system", "content": SYSTEM}]
    for i in range(8):
        if i in (0, 4):  # the SAME image, twice — repeat-attachment evidence
            content = [
                {"type": "text", "text": user_text(100 + i) + " (see image)"},
                image_part,
            ]
        else:
            content = user_text(100 + i)
        messages.append({"role": "user", "content": content})
        reply = turn(client, model, messages)
        messages.append({"role": "assistant", "content": reply})
        print(f"  turn {i}: {len(reply)}B reply")


def run_case_edited_history(client, model, tap):
    set_case(tap, "edited-history")
    messages = [{"role": "system", "content": SYSTEM}]
    for i in range(10):
        messages.append({"role": "user", "content": user_text(200 + i)})
        reply = turn(client, model, messages)
        messages.append({"role": "assistant", "content": reply})
    # The client edits an EARLIER user message (index 7 = user turn 3) and
    # replays from there — history after the edit point is discarded.
    edit_idx = 7
    messages = messages[: edit_idx + 1]
    messages[edit_idx] = {
        "role": "user",
        "content": user_text(200 + 3) + " (EDITED: mention granite instead)",
    }
    reply = turn(client, model, messages)
    messages.append({"role": "assistant", "content": reply})
    print(f"  edited msg[{edit_idx}], replayed")
    for i in range(3):
        messages.append({"role": "user", "content": user_text(250 + i)})
        reply = turn(client, model, messages)
        messages.append({"role": "assistant", "content": reply})
        print(f"  post-edit turn {i}: {len(reply)}B reply")


def run_case_regenerate(client, model, tap):
    set_case(tap, "regenerate")
    messages = [{"role": "system", "content": SYSTEM}]
    for i in range(10):
        messages.append({"role": "user", "content": user_text(300 + i)})
        reply = turn(client, model, messages)
        messages.append({"role": "assistant", "content": reply})
    # Regenerate: drop the last assistant reply, re-ask the same request.
    messages = messages[:-1]
    reply = turn(client, model, messages)
    messages.append({"role": "assistant", "content": reply})
    print("  regenerated the last reply")
    for i in range(2):
        messages.append({"role": "user", "content": user_text(350 + i)})
        reply = turn(client, model, messages)
        messages.append({"role": "assistant", "content": reply})
        print(f"  post-regen turn {i}: {len(reply)}B reply")


def run_case_system_prompt_edit(client, model, tap):
    set_case(tap, "system-prompt-edit")
    messages = [{"role": "system", "content": SYSTEM}]
    for i in range(6):
        messages.append({"role": "user", "content": user_text(400 + i)})
        reply = turn(client, model, messages)
        messages.append({"role": "assistant", "content": reply})
    messages[0] = {"role": "system", "content": SYSTEM_EDITED}
    print("  system prompt edited mid-conversation")
    for i in range(4):
        messages.append({"role": "user", "content": user_text(450 + i)})
        reply = turn(client, model, messages)
        messages.append({"role": "assistant", "content": reply})
        print(f"  post-edit turn {i}: {len(reply)}B reply")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tap", default="http://127.0.0.1:8940")
    ap.add_argument("--model", default="google/gemma-4-e2b")
    ap.add_argument("--cases", default="all", help="comma list or 'all'")
    args = ap.parse_args()

    client = OpenAI(base_url=f"{args.tap}/v1", api_key="spike-synthetic-key")
    cases = {
        "long-text": run_case_long_text,
        "multimodal": run_case_multimodal,
        "edited-history": run_case_edited_history,
        "regenerate": run_case_regenerate,
        "system-prompt-edit": run_case_system_prompt_edit,
    }
    selected = list(cases) if args.cases == "all" else args.cases.split(",")
    for name in selected:
        cases[name](client, args.model, args.tap)
    print("corpus reference: done")


if __name__ == "__main__":
    sys.exit(main())
