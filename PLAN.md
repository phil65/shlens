# shlens: plan

Turns a shell command (as an agent sends it to a Bash tool) into a structured **flow**
that a chat UI can render for humans: which operations run, in which order, under which
condition, and where data goes. Each command becomes an **operation** in plain terms:
`sed -i 's/a/b/' f` is "search & replace in f", `jq '.items[]' x.json` is "query JSON",
`grep -rn foo src` is "search src for foo".

Status (2026-12-09): milestones 1–4 built (core, CLI, Python bindings, release workflows)
plus the wasm/npm package. 0.1.0 released on PyPI, npm and crates.io (`shlens`,
`shlens-cli`; crates.io by hand, later releases via `release_crates.yml`). First user:
agentpool-rs (shell tool call summaries and hover cards). Next: milestone 5 (Claude Code
hook, ACP `_meta` in acptui).

## Scope

**In:** making visible what an agent does or plans to do. Structure, operations,
the files and folders involved.

**Out:** security analysis, lints, policy / allow-deny rules, judging whether a command
is safe or correct. shlens describes; it does not judge.

## Why

Agents send long chained commands (`cd x && find . -name '*.py' | xargs grep -l foo | head`).
The user sees the raw string and has to parse it in their head. The agent's own
`description` is a claim; the parsed structure is what actually runs. Show both.

## Shape (mirrors docler-rs)

```
shlens/
  Cargo.toml              workspace, edition 2024, rust-version 1.95, resolver 3
  crates/
    shlens/               core: parser → flow IR, context tracking, operation registry
    shlens-cli/           `shlens explain '<cmd>'` → tree (default) / --json
    shlens-py/            pyo3 0.30 abi3-py314, maturin, PyPI `shlens`, import `shlens`
                          python/shlens/: pydantic models generated from the JSON Schema
    (shlens-wasm/)        later, for web chat UIs (and contexter, which is TS)
  .github/workflows/      ci.yml + release_python.yml, adapted from docler-rs
```

Differences to docler-rs: **sync API, no tokio / pyo3-async-runtimes** (parsing is
microseconds). IR types derive `serde` + `schemars`; the JSON Schema is the single source
for the Python models (no hand-kept duplicate).

## Parser

**tree-sitter-bash** (crate `tree-sitter-bash` 0.25, `tree-sitter` 0.27).
Reasons: error tolerant, so it works on **partial input while the tool call streams in**;
byte spans for free (highlight the raw command from a flow node). Unknown/ERROR nodes
become `Opaque` in the IR, never a failure.

Alternative kept in mind: `brush-parser` (0.5, from the brush shell) is more faithful to
bash semantics but wants complete, valid input. Not for v1.

## Flow IR (sketch)

```rust
enum Node {
    Seq(Vec<Node>),                    // a ; b ; newline
    And(Box<Node>, Box<Node>),         // b only if a succeeds
    Or(Box<Node>, Box<Node>),          // b is the fallback
    Pipeline { stages: Vec<Node>, negated: bool },
    Command(Command),
    Subshell(Box<Node>),               // ( … ) — context changes don't leak out
    Group(Box<Node>),                  // { … }
    Loop { kind: For|While|Until, items: Option<Vec<Word>>, body: Box<Node> },
    If { branches: Vec<(Node, Node)>, else_: Option<Box<Node>> },
    Case { … },
    FunctionDef { name, body },
    Background(Box<Node>),             // a &
    Opaque { reason },
}
struct Command {
    argv: Vec<Word>,                   // Word: literal | has expansions ($VAR, $(…), globs)
    env: Vec<(String, Word)>,          // VAR=1 cmd
    redirects: Vec<Redirect>,          // > >> < 2>&1 heredoc
    substitutions: Vec<Node>,          // $(…), <(…) as nested flows
    embedded: Option<Embedded>,        // heredoc / -c body with detected language
    context: Context,                  // cwd + env in effect (see below)
    op: Option<Operation>,             // from the operation registry
    span: Range<usize>,
}
```

Every node carries its byte span.

## Operations

The core of the value. Each known command maps to a typed operation with its key
arguments pulled out, plus an English phrase (English only, plain strings: owner decision).
UIs can render the category as an icon and the phrase as text.

```rust
struct Operation {
    category: Category,       // see below
    phrase: String,           // "replace `foo` with `bar` in src/main.rs"
    inputs: Vec<Target>,      // files / dirs / stdin / url
    outputs: Vec<Target>,     // files written (incl. in-place edits, redirects), stdout
    details: Details,         // per-category typed fields (pattern, query, replacement, …)
}
```

Categories (first cut, adjust while writing the registry):

| Category | Commands (just-bash set) | Example phrase |
|---|---|---|
| read | cat, head, tail, tac, nl, od, strings, zcat | "show first 20 lines of x.log" |
| search | grep, fgrep, egrep, rg | "search src for `foo` (regex, recursive)" |
| find / list | find, ls, tree, du, stat, file, which, readlink | "find `*.py` files under src" |
| edit (search & replace) | sed (-i / s///), awk with output to file | "replace `a` with `b` in f" |
| transform text | sed (stream), awk, cut, tr, rev, fold, expand, unexpand, paste, column, sort, uniq, comm, join, wc | "count lines", "sort, unique" |
| query structured data | jq, yq, xan, sqlite3 | "query JSON: `.items[].name`" |
| compare | diff, comm, md5sum, sha*sum | "compare a and b" |
| write / create | echo/printf > f, tee, touch, mkdir, mktemp, cp, ln, split | "write to f", "create dir x" |
| move / delete | mv, rm, rmdir | "delete build/" |
| archive / encode | tar, gzip, gunzip, base64, html-to-markdown | "pack x into x.tar.gz" |
| fetch | curl | "download URL to file" |
| run code | python3/python, js-exec/node, bash/sh (recursive parse) | "run Python (12 lines)" |
| control / misc | xargs, timeout, time, env, sleep, seq, expr, date, true, false, yes, … | wrappers are unwrapped: `xargs grep -l foo` → search, per input |

Coverage target for v1: **the just-bash command set** (contexter dependency, 3.6.2,
`dist/commands/registry.d.ts`: ~90 commands incl. curl, python3, js-exec). Unknown
commands: no operation, the UI shows the argv. Common tools outside that set (git, gh,
uv, cargo, npm) come later.

Wrappers (`xargs`, `timeout`, `time`, `env`, `sh -c`, `bash -c`) are unwrapped: the
operation is the wrapped command's, with a note on how it is applied.

Flag parsing per command: data-driven tables (which flags take a value, which change the
operation, e.g. `sed -i` turns transform into edit) rather than one hand-written parser
per command.

## Context tracking

Follow the effective working directory and env through the flow:
`cd x &&`, `pushd`, `git -C x`, `VAR=1 cmd`, `export`. Subshells and pipeline stages
don't leak context. Show "in ~/dev/oss/foo" as a header, not on every step.

## Embedded code

Heredocs and `-c` / `-e` bodies (`python3 -c`, `python - <<'EOF'`, `node -e`, `sh -c`,
`bash -c`, `jq '…'`, `awk '…'`): record language + span so UIs can highlight it.
`sh -c` / `bash -c` / `xargs sh -c` with a literal body: parse again, recursively.

## Rendering

Core ships a plain-text tree renderer (used by the CLI):

```
in ~/dev/oss/foo
① find `*.py` files under .
   → search each for `foo`, list matching files
   → keep the first 10
② then  replace `foo` with `bar` in src/a.py, src/b.py
③ then  query JSON in out.json: `.items[].name`
```

Rich UIs (acptui, agentpool-rs, web) render the JSON themselves.

## Consumers

- **ACP**: tool calls have `kind` and `locations`; shlens fills `locations` (files read
  and written) and ships the flow in `_meta` or a content block. acptui / agentpool-rs
  use the core crate directly.
- **Claude Code hook**: a PreToolUse hook running `shlens explain` on every Bash call:
  the cheapest way to try it on real agent traffic.
- Python consumers (agentpool) via `shlens-py`; contexter later via wasm.

## Tests

- Fixture corpus from real agent commands: Bash `command` fields in Claude Code session
  logs (`~/.claude/projects/*/*.jsonl`, ~700 files). Extract, dedupe, keep the
  interesting ones (chains, loops, heredocs, pipes); scrub paths/secrets before committing.
- Snapshot tests (`insta`) of IR JSON and the text tree.
- Partial-input tests: every prefix of a fixture must produce a flow without panicking.

## Milestones

1. Workspace skeleton (core + cli), tree-sitter → IR for the structure, spans,
   `Opaque` fallback, text renderer, snapshot tests on the fixture corpus.
2. Context tracking + embedded code + recursive `sh -c` + wrapper unwrapping.
3. Operation registry for the just-bash set (categories, phrases, inputs/outputs).
4. `shlens-py` (pyo3, schema → pydantic), PyPI release workflow from docler-rs.
5. Claude Code hook / ACP `_meta` integration in acptui. Later: wasm, git/gh/uv/cargo
   operations, runtime tracing (which branch actually ran, per-step exit codes).

## Decisions (owner, 2026-12-09)

- Shell dialect: bash only for v1 (tree-sitter-bash covers most sh/zsh one-liners too).
- Describer phrases: English only, plain strings.
- Scope: describe what the agent does, no security analysis / lints / policy rules.
- Command coverage v1: the just-bash command set.
