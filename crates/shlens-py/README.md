# shlens

See what a shell command does before it runs.

Agents send long chained shell commands. shlens parses one into a structured **flow**:
which operations run, in which order, under which condition, and where data goes. Each
command becomes an operation in plain terms: `sed -i 's/a/b/' f` is "replace `a` with `b`
in f", `jq '.items[]' x.json` is "query JSON". It describes commands; it doesn't judge them.

Python bindings of the Rust crate [shlens](https://github.com/phil65/shlens).

```python
import shlens

flow = shlens.parse("cd src && rg -l old_name | xargs sed -i 's/old_name/new_name/g'")
print(flow.render())
# in src
# ① search src for `old_name`, list matching files
#   → replace `old_name` with `new_name` in each listed file

flow.summary()  # "search for `old_name`, replace `old_name`"
flow.files().read  # ['src']
flow.mermaid()  # Mermaid flowchart: 'flowchart TD\n    s1["go to src"]\n …'
for step in flow.steps():
    print(step.condition.kind, step.op.category if step.op else None, step.phrase)
```

`parse()` never fails: unfinished input (a tool call still streaming in) gives a partial flow
with `flow.complete == False`. The models are pydantic, generated from the Rust JSON Schema
(`shlens.schema()`).

The package also installs the `shlens` command: `shlens explain '<cmd>' [--format json]`.
