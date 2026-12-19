"""Tests of the Python bindings (the Rust crate has the detailed phrase tests)."""

from __future__ import annotations

import json
import subprocess
import sys
import time

import pytest
import shlens
from shlens import models


def test_parse_returns_flow_with_views() -> None:
    flow = shlens.parse("cd src && rg -l old_name | xargs sed -i 's/old_name/new_name/g'")
    assert flow.complete
    assert isinstance(flow.root, models.AndNode)
    assert flow.render().startswith("in src\n")
    assert flow.summary() == "search for `old_name`, replace `old_name`"

    steps = flow.steps()
    assert [s.argv[0] for s in steps] == ["cd", "rg", "sed"]
    assert isinstance(steps[1].condition, models.OnSuccessCondition)
    assert isinstance(steps[2].condition, models.PipeCondition)
    assert steps[2].condition.from_ == steps[1].id
    assert [w.name for w in steps[2].wrappers] == ["xargs"]
    op = steps[2].op
    assert op is not None
    assert op.category == shlens.Category.edit
    assert isinstance(op.details, models.ReplaceDetails)
    assert (op.details.pattern, op.details.replacement) == ("old_name", "new_name")


def test_spans_index_the_python_string() -> None:
    src = 'echo "Grüße 🎉" && rm -rf build && sh -c "ls ö"'
    steps = shlens.parse(src).steps()
    assert [s.argv[0] for s in steps] == ["echo", "rm", "sh", "ls"]
    for step in steps:
        assert src[step.span.start : step.span.end] == step.text


def test_wrappers_and_redirects_of_unknown_commands() -> None:
    flow = shlens.parse("sudo timeout 30 mytool status > out.txt")
    step = flow.steps()[0]
    assert [(w.name, w.note) for w in step.wrappers] == [
        ("sudo", "as root"),
        ("timeout", "for at most 30 seconds"),
    ]
    assert step.phrase == "run `mytool status`, save to out.txt, as root, for at most 30 seconds"
    assert flow.files().written == ["out.txt"]


def test_files_and_graph() -> None:
    flow = shlens.parse("echo x > a.txt && sort a.txt > b.txt && rm a.txt", cwd="/repo")
    files = flow.files()
    assert files.read == ["/repo/a.txt"]
    assert files.written == ["/repo/a.txt", "/repo/b.txt"]
    assert files.deleted == ["/repo/a.txt"]
    edges = flow.graph().edges
    assert [(e.kind, e.label) for e in edges] == [(models.EdgeKind.file, "/repo/a.txt")]
    targets = flow.change_targets()
    assert [t.step_id for t in targets] == [s.id for s in flow.steps()]
    assert [t.target.resolved for t in targets if isinstance(t.target, models.PathTarget)] == [
        "/repo/a.txt",
        "/repo/b.txt",
        "/repo/a.txt",
    ]


def test_deleted_matching() -> None:
    flow = shlens.parse("find out -name '*.png' -mtime +7 -delete && rm -rf build", cwd="/repo")
    files = flow.files()
    assert files.deleted == ["/repo/build"]
    [entries] = files.deleted_matching
    assert (entries.resolved, entries.patterns, entries.recursive, entries.conditions) == (
        "/repo/out",
        ["*.png"],
        True,
        ["modified more than 7 days ago"],
    )
    op = flow.steps()[0].op
    assert op is not None
    assert isinstance(op.outputs[0], models.MatchingTarget)
    assert op.outputs[0].path == "out"


def test_incomplete_input() -> None:
    flow = shlens.parse('grep -rn foo src && echo "unfinished')
    assert not flow.complete
    assert flow.steps()[0].phrase == "search src for `foo`"


def _nesting(value: object) -> int:
    """How deep dicts and lists nest in a JSON value."""
    if isinstance(value, dict):
        return 1 + max(map(_nesting, value.values()), default=0)
    if isinstance(value, list):
        return 1 + max(map(_nesting, value), default=0)
    return 0


@pytest.mark.parametrize(
    "command",
    [
        " && ".join(f"c{i}" for i in range(3000)),
        "echo " + "$(a; echo " * 3000 + "x" + ")" * 3000,
        "if a; then b; " * 3000 + "x" + "; fi" * 3000,
        "( a | " * 3000 + "x" + " )" * 3000,
    ],
)
def test_deep_input_is_cut_off(command: str) -> None:
    flow = shlens.parse(command)
    assert not flow.complete
    assert any(step.opaque for step in flow.steps())
    assert flow.render()
    # Shallow enough for pydantic, which validates and serializes 255 nested levels,
    # but only 99 on Windows and PyPy.
    dumped = flow.model_dump_json(by_alias=True)
    assert _nesting(json.loads(dumped)) < 99
    again = models.Flow.model_validate_json(dumped)
    assert again.root == flow.root


def test_a_chain_is_validated_once_per_link() -> None:
    # Without tagged unions pydantic tried `AndNode` and `OrNode` at every level:
    # 16 commands took two seconds, 24 minutes.
    command = " && ".join(f"c{i}" for i in range(16))
    start = time.perf_counter()
    flow = shlens.parse(command)
    assert time.perf_counter() - start < 0.5
    assert len(flow.steps()) == 16


@pytest.mark.parametrize(
    ("command", "phrase"),
    [
        ("jq '.items[].name' data.json", "query JSON in data.json: `.items[].name`"),
        ("sed -n '10,40p' src/lib.rs", "show lines 10–40 of src/lib.rs"),
        ("find . -name '*.py' -delete", "delete `*.py` files under the current folder"),
        ("git push origin main", "push main to origin"),
        ("mytool status", "run `mytool status`"),
    ],
)
def test_phrases(command: str, phrase: str) -> None:
    assert shlens.parse(command).steps()[0].phrase == phrase


def test_mermaid() -> None:
    chart = shlens.parse("cat a.txt | wc -l && echo 'done | \"ok\"'").mermaid()
    assert chart.splitlines() == [
        "flowchart TD",
        '    s1["read a.txt"]',
        '    s2["count lines"]',
        '    s3["print #96;done #124; #quot;ok#quot;#96;"]',
        "    s1 ==> s2",
        '    s2 -->|"then"| s3',
    ]
    assert "(incomplete)" in shlens.parse("for f in a b; do").mermaid()


def test_mermaid_direction() -> None:
    flow = shlens.parse("cat a.txt | wc -l && echo done")
    down, right = flow.mermaid(), flow.mermaid(direction="LR")
    assert down.splitlines()[0] == "flowchart TD"
    assert right.splitlines()[0] == "flowchart LR"
    assert right.splitlines()[1:] == down.splitlines()[1:]
    assert flow.mermaid(direction="TD") == down
    with pytest.raises(ValueError, match="direction"):
        flow.mermaid(direction="sideways")  # ty: ignore[invalid-argument-type]


def test_cli_mermaid_direction() -> None:
    out = subprocess.run(
        [sys.executable, "-m", "shlens", "explain", "-f", "mermaid", "--direction", "lr", "a || b"],
        capture_output=True,
        text=True,
        check=True,
    )
    assert out.stdout.splitlines()[0] == "flowchart LR"
    assert out.stdout.splitlines()[-1] == '    s1 -->|"if it fails"| s2'


def test_flow_json_round_trip() -> None:
    flow = shlens.parse('for f in *.md; do wc -l "$f"; done')
    again = models.Flow.model_validate_json(flow.model_dump_json(by_alias=True))
    assert again.root == flow.root


def test_schema() -> None:
    schema = shlens.schema()
    assert {"Flow", "Node", "Step", "Operation"} <= set(schema["$defs"])


def test_cli_mermaid() -> None:
    out = subprocess.run(
        [sys.executable, "-m", "shlens", "explain", "-f", "mermaid", "a || b"],
        capture_output=True,
        text=True,
        check=True,
    )
    assert out.stdout.splitlines()[0] == "flowchart TD"
    assert out.stdout.splitlines()[-1] == '    s1 -->|"if it fails"| s2'


def test_cli() -> None:
    out = subprocess.run(
        [sys.executable, "-m", "shlens", "explain", "-f", "summary", "cat a | wc -l"],
        capture_output=True,
        text=True,
        check=True,
    )
    assert out.stdout.strip() == "read a, count lines"
