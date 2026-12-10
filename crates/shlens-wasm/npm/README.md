# shlens

See what a shell command does before it runs.

Agents send long chained shell commands. shlens parses one into a structured **flow**:
which operations run, in which order, under which condition, and where data goes. Each
command becomes an operation in plain terms: `sed -i 's/a/b/' f` is "replace `a` with `b`
in f", `jq '.items[]' x.json` is "query JSON". It describes commands; it doesn't judge them.

The Rust crate [shlens](https://github.com/phil65/shlens) compiled to WebAssembly, with
TypeScript types. The wasm is embedded, so `parse()` is synchronous and works the same in
Node, Bun, Deno and browsers.

```ts
import { parse } from "shlens";

const flow = parse("cd src && rg -l old_name | xargs sed -i 's/old_name/new_name/g'");
console.log(flow.render());
// in src
// ① search src for `old_name`, list matching files
//   → replace `old_name` with `new_name` in each listed file

flow.summary();      // "search for `old_name`, replace `old_name`"
flow.files().read;   // ["src"]
flow.mermaid();      // Mermaid flowchart: 'flowchart TD\n    s1["go to src"]\n …'
for (const step of flow.steps()) {
  console.log(step.condition.kind, step.op?.category, step.phrase);
}
```

`parse(command, cwd?)` never throws: unfinished input (a tool call still streaming in)
gives a partial flow with `complete === false`. All types (`Flow`, `Node`, `Step`,
`Operation`, …) are exported, generated from the Rust JSON Schema (`schema()`).
