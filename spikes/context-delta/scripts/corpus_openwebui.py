#!/usr/bin/env python3
"""The Open WebUI scripted corpus leg (client label: open-webui-api).

Open WebUI runs on Odin with its OpenAI connection pointed at the Mac tap;
this script drives Open WebUI's `/api/chat/completions` (the scriptable
surface, PRD roster note) so Open WebUI ITSELF makes the upstream call — the
re-serialization/param-injection on that hop is the corpus evidence. The
browser-driven GUI leg (its own history reconstruction) stays a separate,
pending capture labeled `open-webui`.

SYNTHETIC CONTENT ONLY (PRD contract).

    scripts/.venv/bin/python scripts/corpus_openwebui.py \
        --owui http://192.168.1.107:3000 --tap http://127.0.0.1:8941 \
        [--model google/gemma-4-e2b]
"""

import argparse
import json
import sys
import urllib.request

from openai import OpenAI

from corpus_reference import (
    run_case_edited_history,
    run_case_long_text,
    run_case_multimodal,
    run_case_regenerate,
    run_case_system_prompt_edit,
)

SIGNUP = {"name": "spike", "email": "spike@synthetic.test", "password": "spike-synthetic-pass"}


def owui_token(owui: str) -> str:
    """First boot: signup creates the admin account; afterwards, signin."""
    for path in ("/api/v1/auths/signup", "/api/v1/auths/signin"):
        try:
            req = urllib.request.Request(
                f"{owui}{path}",
                data=json.dumps(SIGNUP).encode(),
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req) as resp:
                token = json.loads(resp.read()).get("token")
                if token:
                    print(f"auth via {path}")
                    return token
        except Exception as e:  # noqa: BLE001 — fall through to signin
            print(f"{path}: {e}")
    raise SystemExit("could not authenticate against Open WebUI")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--owui", default="http://192.168.1.107:3000")
    ap.add_argument("--tap", default="http://127.0.0.1:8941",
                    help="the tap's case-control address (Mac-local)")
    ap.add_argument("--model", default="google/gemma-4-e2b")
    ap.add_argument("--cases", default="all")
    ap.add_argument("--max-tokens", type=int, default=60)
    ap.add_argument("--case-suffix", default="",
                    help="append to case labels so re-runs never overwrite evidence")
    args = ap.parse_args()

    import corpus_reference
    corpus_reference.MAX_TOKENS = args.max_tokens
    corpus_reference.CASE_SUFFIX = args.case_suffix

    token = owui_token(args.owui)
    # The OpenAI SDK against Open WebUI's OpenAI-compatible surface: the
    # bearer is Open WebUI's own session token (it never reaches the tap's
    # evidence — and the tap strips auth anyway).
    client = OpenAI(base_url=f"{args.owui}/api", api_key=token)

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
    print("open-webui-api corpus: done")


if __name__ == "__main__":
    sys.exit(main())
