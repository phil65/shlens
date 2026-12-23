#!/usr/bin/env python3
"""Generate the pydantic models in `python/shlens/models.py` from `shlens.schema()`.

Usage:
    uv run python scripts/generate_models.py          # regenerate models.py
    uv run python scripts/generate_models.py --check  # exit 1 when models.py is stale
"""

from __future__ import annotations

import argparse
import difflib
import importlib.machinery
import importlib.util
import json
import sys
from pathlib import Path
from typing import Any

import oxmodel


def _load_extension() -> Any:
    """Load `shlens._shlens` without running `shlens/__init__.py` (it imports models.py)."""
    spec = importlib.util.find_spec("shlens")
    if spec is None or not spec.submodule_search_locations:
        raise SystemExit("shlens is not installed: run `uv sync` first")
    for folder in spec.submodule_search_locations:
        for path in Path(folder).glob("_shlens*"):
            if path.suffix in {".so", ".pyd"}:
                loader = importlib.machinery.ExtensionFileLoader("shlens._shlens", str(path))
                ext_spec = importlib.util.spec_from_loader("shlens._shlens", loader)
                assert ext_spec is not None
                module = importlib.util.module_from_spec(ext_spec)
                loader.exec_module(module)
                return module
    raise SystemExit("shlens._shlens not found: run `uv sync` first")


OUTPUT = Path(__file__).resolve().parents[1] / "python" / "shlens" / "models.py"
HEADER = (
    '"""Pydantic models of the shlens flow (generated from the Rust JSON Schema: do not edit).\n'
    "\n"
    "Regenerate with `uv run python scripts/generate_models.py`.\n"
    '"""\n\n'
)


def generate() -> str:
    schema = json.loads(_load_extension().schema())
    return HEADER + oxmodel.generate(schema, class_name="Analysis", line_length=100).code


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail when models.py is out of date")
    args = parser.parse_args()
    new = generate()
    if args.check:
        old = OUTPUT.read_text(encoding="utf-8") if OUTPUT.exists() else ""
        if old != new:
            diff = difflib.unified_diff(
                old.splitlines(keepends=True),
                new.splitlines(keepends=True),
                "models.py",
                "generated",
            )
            sys.stdout.writelines(diff)
            print("\nmodels.py is out of date: run scripts/generate_models.py", file=sys.stderr)
            return 1
        return 0
    OUTPUT.write_text(new, encoding="utf-8")
    print(f"wrote {OUTPUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
