# Python

```bash
pip install shlens
```

--8<-- "README.md:python"

## API

| | |
|---|---|
| `shlens.parse(command, cwd=None)` | returns a `Flow`; never raises for broken shell code |
| `shlens.schema()` | the JSON Schema of the flow and its views, as a dict |
| `flow.source`, `flow.complete`, `flow.cwd`, `flow.root` | the command, whether all of it was parsed, the given directory, and the tree |
| `flow.steps()` | `list[Step]` |
| `flow.graph()` | `Graph` with `nodes` and `edges` |
| `flow.files()` | `Files` with `read`, `written`, `deleted` and `deleted_matching` |
| `flow.summary()`, `flow.render()`, `flow.mermaid()` | strings; `flow.mermaid(direction="LR")` lays the flowchart out left to right (default `"TD"`) |

`Flow`, `Step`, `Operation`, `Category`, `Graph`, `GraphNode`, `Edge` and `Files` can be imported from
`shlens`; the other models (tree nodes, conditions, blocks, details) are in `shlens.models`.
[The views](views.md) describes the fields.

Names that would clash in Python have a trailing underscore (`edge.from_`,
`details.global_`); the JSON uses the plain name, and `flow.model_dump_json()` writes JSON that
matches the schema. `Category` and the kinds of edges, loops and redirects are `Literal` types: compare with
the plain string (`step.op.category == "edit"`).
