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
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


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


def _strip_constraints(node: Any) -> Any:
    """Drop `format` / `minimum` (Rust's uint): they only add wrapper classes."""
    if isinstance(node, dict):
        return {k: _strip_constraints(v) for k, v in node.items() if k not in {"format", "minimum"}}
    if isinstance(node, list):
        return [_strip_constraints(v) for v in node]
    return node


def _normalize(node: Any) -> Any:
    """Rewrite schemars shapes datamodel-codegen handles badly.

    - A `oneOf` of documented string constants (a Rust enum of unit variants) becomes one
      string `enum`, so it turns into a single `Literal[...]`.
    - A tagged newtype variant (`$ref` next to `properties`) becomes `allOf`, so the
      generated class keeps its `type` tag.
    - A `oneOf` of tagged variants gets a `discriminator`, so pydantic reads the tag
      instead of trying every variant.
    """
    if isinstance(node, list):
        return [_normalize(v) for v in node]
    if not isinstance(node, dict):
        return node
    node = {k: _normalize(v) for k, v in node.items()}
    variants = node.get("oneOf")
    if variants and all(
        v.get("type") == "string" and ("const" in v or "enum" in v) for v in variants
    ):
        values: list[str] = []
        docs: list[str] = []
        for v in variants:
            vals = [v["const"]] if "const" in v else list(v["enum"])
            values.extend(vals)
            if v.get("description"):
                docs.extend(f"- `{x}`: {v['description']}" for x in vals)
        out = {k: v for k, v in node.items() if k != "oneOf"}
        out["type"] = "string"
        out["enum"] = values
        if docs:
            out["description"] = "\n".join(filter(None, [node.get("description", ""), *docs]))
        return out
    if "$ref" in node and "properties" in node:
        ref = node.pop("$ref")
        node["allOf"] = [{"$ref": ref}]
    if variants and (tag := _tag(variants)):
        node["discriminator"] = {"propertyName": tag}
    return node


def _tag(variants: list[Any]) -> str | None:
    """The property whose constant tells the variants of a `oneOf` apart (serde's tag).

    Without it pydantic tries every variant: `AndNode` and `OrNode` differ in the tag
    only, so each level of a chain was validated twice, a chain of 20 a million times.
    A tag is required in every variant and has a different string in each.
    """
    if len(variants) < 2 or not all(isinstance(v, dict) for v in variants):
        return None
    for name in sorted(variants[0].get("properties", {})):
        values = [
            v.get("properties", {}).get(name, {}).get("const")
            for v in variants
            if name in v.get("required", [])
        ]
        strings = {value for value in values if isinstance(value, str)}
        if len(values) == len(variants) == len(strings):
            return name
    return None


def generate() -> str:
    schema = _normalize(_strip_constraints(json.loads(_load_extension().schema())))
    schema["title"] = "Analysis"
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / "schema.json"
        out = Path(tmp) / "models.py"
        src.write_text(json.dumps(schema, indent=2))
        subprocess.run(
            [
                sys.executable,
                "-m",
                "datamodel_code_generator",
                "--input",
                str(src),
                "--input-file-type",
                "jsonschema",
                "--output",
                str(out),
                "--output-model-type",
                "pydantic_v2.BaseModel",
                "--target-python-version",
                "3.14",
                "--use-title-as-name",
                "--use-annotated",
                "--use-union-operator",
                "--use-standard-collections",
                "--use-schema-description",
                "--use-field-description",
                "--use-subclass-enum",
                "--collapse-root-models",
                "--disable-timestamp",
                "--formatters",
                "ruff-format",
            ],
            check=True,
            capture_output=True,
            text=True,
        )
        body = out.read_text()
    lines = [line for line in body.splitlines() if not line.startswith("#   filename:")]
    marker = "# generated by datamodel-codegen"
    body = "\n".join(line for line in lines if not line.startswith(marker))
    return HEADER + body.lstrip("\n").rstrip() + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail when models.py is out of date")
    args = parser.parse_args()
    new = generate()
    if args.check:
        old = OUTPUT.read_text() if OUTPUT.exists() else ""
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
    OUTPUT.write_text(new)
    print(f"wrote {OUTPUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
