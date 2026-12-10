# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
"""Checks the JSON Schemas against JSON Schema 2020-12 and every script in tests/scripts against them.

Usage: python bindings/wasm/tools/check_schemas.py   (needs jsonschema 4.18 or later)
"""

import json
import sys
from pathlib import Path

from jsonschema import Draft202012Validator
from referencing import Registry, Resource

ROOT = Path(__file__).resolve().parents[3]
SCHEMAS = ROOT / "bindings" / "wasm" / "schema"


def main() -> int:
    schemas = [json.loads(p.read_text(encoding="utf-8")) for p in sorted(SCHEMAS.glob("*.schema.json"))]
    for s in schemas:
        Draft202012Validator.check_schema(s)
    registry = Registry().with_resources((s["$id"], Resource.from_contents(s)) for s in schemas)
    script = next(s for s in schemas if s["$id"].endswith("script.schema.json"))
    validator = Draft202012Validator(script, registry=registry)
    failed = 0
    for path in sorted((ROOT / "tests" / "scripts").glob("*.json")):
        errors = list(validator.iter_errors(json.loads(path.read_text(encoding="utf-8"))))
        failed += bool(errors)
        print(f"{path.name}: {'valid' if not errors else errors[0].message}")
    bad = {
        "sampleRate": 48000,
        "frames": 1,
        "messages": [{"block": 1, "control": "rate", "value": 9}],
    }
    if not list(validator.iter_errors(bad)):
        print("a rate of 9 was not refused")
        failed += 1
    print(f"{len(schemas)} schemas checked")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
