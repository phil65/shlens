"""The Python API: `parse()` and the `Flow` with its views."""

from __future__ import annotations

import json
from typing import Any, Literal

from pydantic import PrivateAttr

from . import _shlens, models
from .models import ChangeTarget, Files, Graph, Step


class Flow(models.Flow):
    """A parsed command: the flow tree (`root`) plus its views."""

    _views: dict[str, Any] = PrivateAttr(default_factory=dict)

    def steps(self) -> list[Step]:
        """The flow as a flat list of steps, each with its condition and enclosing blocks."""
        return [Step.model_validate(s) for s in self._views["steps"]]

    def graph(self) -> Graph:
        """Data flow: steps as nodes, edges for pipes, files and substitutions."""
        return Graph.model_validate(self._views["graph"])

    def files(self) -> Files:
        """Files and folders read, written and deleted."""
        return Files.model_validate(self._views["files"])

    def change_targets(self) -> list[ChangeTarget]:
        """Local paths steps may change, keyed by step ID; not observed changes."""
        return [ChangeTarget.model_validate(t) for t in self._views["change_targets"]]

    def summary(self) -> str:
        """One line: "search for `x`, replace `a`, query JSON `.items`"."""
        return self._views["summary"]

    def render(self) -> str:
        """The flow as an indented text tree."""
        return self._views["render"]

    def mermaid(self, direction: Literal["TD", "LR"] = "TD") -> str:
        """The flow as a Mermaid flowchart (control flow, pipes, files, loops).

        Args:
            direction: Top to bottom (`"TD"`, as narrow as the longest phrase) or left to
                right (`"LR"`, for a wide page).
        """
        return _with_direction(self._views["mermaid"], direction)


def _with_direction(chart: str, direction: str) -> str:
    """The chart laid out in `direction`: Mermaid names it in the first line only."""
    if direction not in {"TD", "LR"}:
        msg = f"direction must be 'TD' or 'LR', not {direction!r}"
        raise ValueError(msg)
    first, _, rest = chart.partition("\n")
    if first != "flowchart TD":  # the layout the library emits
        msg = f"unexpected first line of the flowchart: {first!r}"
        raise RuntimeError(msg)
    return f"flowchart {direction}\n{rest}"


def parse(command: str, cwd: str | None = None) -> Flow:
    """Parse a shell command. Never fails: unparsable parts become `opaque` nodes.

    Args:
        command: The command, as an agent would pass it to a shell.
        cwd: The directory the command starts in; used to resolve paths in `files()`.
    """
    data = json.loads(_shlens.analyze(command, cwd))
    flow = Flow.model_validate(data.pop("flow"))
    flow._views = data
    return flow


def schema() -> dict[str, Any]:
    """The JSON Schema of the flow and its views."""
    return json.loads(_shlens.schema())
