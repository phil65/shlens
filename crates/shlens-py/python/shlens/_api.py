"""The Python API: `parse()` and the `Flow` with its views."""

from __future__ import annotations

import json
from typing import Any

from pydantic import PrivateAttr

from . import _shlens, models
from .models import Files, Graph, Step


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

    def summary(self) -> str:
        """One line: "search for `x`, replace `a`, query JSON `.items`"."""
        return self._views["summary"]

    def render(self) -> str:
        """The flow as an indented text tree."""
        return self._views["render"]

    def mermaid(self) -> str:
        """The flow as a Mermaid flowchart (control flow, pipes, files, loops)."""
        return self._views["mermaid"]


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
