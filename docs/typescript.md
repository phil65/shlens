# TypeScript

```bash
npm install shlens
```

--8<-- "README.md:typescript"

The WebAssembly module is embedded in the package: no file to serve, nothing to initialise or await.

## API

| | |
|---|---|
| `parse(command, cwd?)` | returns a `Flow`; never throws for broken shell code. `cwd` resolves the paths in `files()` |
| `flow.source`, `flow.complete`, `flow.cwd`, `flow.root` | the command, whether all of it was parsed, the given directory, and the tree |
| `flow.steps()`, `flow.graph()`, `flow.files()` | `Step[]`, `Graph`, `Files` |
| `flow.summary()`, `flow.render()`, `flow.mermaid()` | strings; `flow.mermaid("LR")` lays the flowchart out left to right (default `"TD"`) |
| `schema()` | the JSON Schema of the flow and its views |
| `version()` | the version of the Rust core |

All types are exported and have the same fields as in [the views](views.md).
