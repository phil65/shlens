# shlens: plan

Turns a shell command (as an agent sends it to a Bash tool) into a structured **flow**
that a chat UI can render for humans: which operations run, in which order, under which
condition, and where data goes. Each command becomes an **operation** in plain terms:
`sed -i 's/a/b/' f` is "search & replace in f", `jq '.items[]' x.json` is "query JSON",
`grep -rn foo src` is "search src for foo".

Status (2026-12-15): milestones 1–4 are built, plus the wasm/npm package. Released on
crates.io (`shlens`, `shlens-cli`), PyPI and npm (`release_crates.yml`,
`release_python.yml`, `release_npm.yml`, started by a GitHub release). Beyond the
just-bash set the registry covers git, gh, docker / podman, ssh / scp / rsync, the dev
tools (cargo, uv, npm, pytest, …), media and browser tools, xan and the modern
replacements (fd, bat, sd, …): see `docs/operations.md`. Calls to functions defined in
the command are followed. Users: agentpool-rs, contexter, repodeck.

The sections up to "Decisions" are the design of 2026-12-09. Where the code went
another way, the code and `docs/` are right (the IR is `crates/shlens/src/ir.rs`).
Milestone 5 (Claude Code hook, ACP `_meta` in acptui) is not started. What is left is
in [Open work](#open-work-2026-12-15) at the end.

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

## Open work (2026-12-15)

What is left after 0.3.5, most useful first. The short checklist is
[issue #1](https://github.com/phil65/shlens/issues/1); this section has the detail.

The rule behind all of it: a description may be vaguer than the command, never more
harmless. File targets, values and the working directory are never wrong, and an option
a handler does not know leaves the command unknown.

How work is picked and measured: a private set of about 64,000 real agent commands
(`cargo run --release -p shlens --example corpus -- <file>`; the set is not in the repo
and nothing from it goes into tests, docs or commit messages). After 0.3.5: 99.3 % of
the steps get a description, 13 blocks are left unparsed, no panics. A second set, about
12,600 commands of another agent (Antigravity's `run_command` calls), is at 98.7 %; it
showed a misread the first set had too (a line end after `a | b | c` before a list),
so a new source of commands is worth a run.

### 1. Strict options in the older handlers

The first handlers took any unknown option as a switch, so a value option they didn't
know made its value an operand (as `podman rm --time 5 web` once deleted the container
`5`). Since 0.3.3 the newer ones are strict, each built from the real tool's option set
and checked against the binary: ssh, scp, rsync, docker / podman / Compose, xan,
grep / rg, the modern tools (`ops/modern/`), the wrappers and runners (`wrappers.rs`,
`runner.rs`). Since then also `ops/files.rs`, `ops/text.rs` and curl / wget in
`ops/misc.rs`, with `ops::strict` (a strict sibling of `Args::parse`: the complete table,
abbreviations, options after operands, `--no-NAME`; see the operations docs, "Files and
text").

Since 0.3.5 the dev tools of the three stacks are strict too (`ops/dev/`): the Python
tools (uv, pytest, ruff, ty, mypy, pyright, prek, duty, hatch, maturin, poetry, pdm,
pixi, tox, nox, coverage, the app servers and more; `pyopts.rs`), the JavaScript and
TypeScript tools (the test runners, linters, formatters, tsc, npm, pnpm, yarn, bun,
corepack, node, deno, vite, tsup, tsdown, turbo, drizzle-kit, changeset, wrangler; each
with its parser's rules, `jsargs.rs`) and the Rust tools (every cargo subcommand, mbx,
rustup, rustc, cargo plugins, make, task, mise, `cmake --build`, ninja). See the
operations docs for what each reads.

Since then also `ops/git/` (every subcommand and global options against git 2.53.0),
`ops/system.rs` (`ss`, `netstat`, `pgrep`, `pkill`, `killall`, `top`, `uptime`, `free`,
`nproc`, `uname`, `lscpu`, `lsblk`, `df`, `host`, `ping`, `journalctl`, `systemctl`,
`tmux`) and `read` in `ops/misc.rs` are strict (2026-12-17), and lenient `Args::parse` /
`Args::parse_optional` / `Cx::parse` have been removed from `ops/mod.rs`.

Still to look at for strictness, with readers of their own: `find` (`FindExpr` in
`files.rs`), `awk` (its script is found by `parse::awk_script`), `echo`, and `gh.rs`,
`media.rs`, `tools.rs` and `browser.rs`. `install` (coreutils) has no handler.

Tools of the three stacks that are not done (unknown, or with the gaps named):

- Python: `pip`, `pipx` (but `pipx run`), black, isort, flake8, pylint, conda / mamba
  (not started); scalene, griffe, `jupyter lab` options, the rest of pixi's subcommands
  (`update`, `upgrade`, `lock`, `global` but `install`, `list`, `tree`, `clean`, `init`,
  `info`, `task`) and of poetry / pdm (`source`, `debug`, `config`, `search`, `self` but
  `update`); pixi's tables come from its CLI reference, not the binary. The runner
  tables of `uv run` / `uvx` (`runner.rs`) lack the hidden switches found since
  (`--no-frozen`, `--compile`, …): such a command stays unknown.
- JavaScript: `c8` / `nyc` (yargs arrays: the inner command's start is unclear without a
  tested table), `concurrently` (shell code per argument), `nodemon`, `npm-run-all` /
  `run-s` / `run-p`, `wait-on`, `env-cmd`, rollup / rolldown / webpack / rspack / parcel
  / swc / unbuild / pkgroll, nx / lerna, prisma (its CLI was rewritten as the Prisma
  Platform CLI), astro, svelte-kit, nuxt, remix, expo, vercel / netlify, `ts-node`,
  storybook, cypress, mocha, ava, husky, lint-staged, commitlint, typedoc, publint,
  attw, size-limit, ncu / taze / syncpack, degit / giget, stylelint, markdownlint,
  cspell, tailwindcss, sass, postcss, openapi-typescript, graphql-codegen, zx, pm2, nvm
  / fnm / volta, electron, tauri; wrangler beyond deploy / dev / pages deploy / d1
  execute / migrations apply / kv key put / secret put / tail / types / login; `npm
  team` / `org` / `profile` / `hook` / `access` / `token`; deno's `--unstable-*` feature
  flags; yarn plugin commands.
- Rust and task runners: rustdoc and rust-analyzer alone; the cargo plugins watch (clap
  2, its own command forms), hack (passes unknown options on to cargo), semver-checks,
  release, dist, generate, make, fuzz, zigbuild, tauri, deb, msrv, bloat, flamegraph,
  criterion, mutants, public-api, doc2readme, readme, sort, sqlx, leptos, shuttle,
  workspaces, smart-release, cyclonedx, vet, geiger, careful, ndk, component, pgrx;
  wasm-pack, wasm-tools, trunk, cross, sccache, rust-gdb / rust-lldb, evcxr, sqlx,
  diesel, sea-orm-cli, meson, `cmake` outside `--build`, `mise watch` / `set` /
  `settings` and the `mise TASK` shorthand.

Per family: the full option set from the real tool (getopt string or `--help`, checked
by running every option), one table, and a run over the real commands to see that valid
options don't turn commands unknown.

### 2. Smaller known gaps

Parser and views:
- `a && P=new > f; b` (an assignment with a redirect and no command, after `&&` / `||`
  and followed by more on its line) is still read as the grammar has it and marked
  incomplete
- An expansion tree-sitter-bash closes too late without an error (`{ cp a
  ${x#{}{b,c}; }` reads `; }` into the word) is not caught as a word it can't parse
- A line end the grammar reads as a blank is put right for simple commands (after
  `a | b | c` before a list); other node kinds are not checked for it
- Heredocs: a `<<` in backticks with a backslash, `name[…<<` outside the start of a
  command, a delimiter with a substitution (all marked incomplete, not misread)

Handlers:
- `split big.txt part_` lists no written files
- `tar -xzf a.tgz` without `-C` lists no written folder
- `install`, `dd`, `truncate` and `shred` have no handler
- `kill -9 PID` reads "stop the process" (the signal is not named)
- A quoted `~` is a literal folder name and its target is right (`./~/notes.txt`), but
  the phrase shows `~/notes.txt`
- `Word.text` drops the escapes of a sed script (`parse.rs`): scripts with escaped
  delimiters are refused rather than read
- `cargo +nightly build` and `cargo llvm-cov --html` are vaguer than they could be (the
  toolchain and the report folder are not named)
- docker / podman `build`: `--secret src=`, `--ssh`, `--build-context`,
  `--cache-from/to type=local` are no file targets; `docker run $OPTS …` with a variable
  that may split is not refused
- `nohup` writes `nohup.out` when stdout is a terminal: not listed
- `xargs`: under `-I` the command's real input is `/dev/null`, shlens takes it for the
  pipe; with `-a FILE` and no `-I`, a command that reads its input and also gets
  arguments is shown reading the list
- `xh --session NAME` (a bare name) writes into xh's config folder: no target
- `ast-grep -p {}` behind `xargs` shows `{}` as the pattern
- `fd -x` / `find -exec`: what the command reads or writes besides the found file is
  not known per file; fd's `{.}`, `{/}`, `{//}`, `{/.}` leave the command as text
- `watchexec` runs its command with `$SHELL`; shlens reads it as `sh` would (as for
  `script -c`)
- zoxide's `z#` prefix form is unknown
- `chroot`, `strace` (`-o |cmd`, `-ff`) and `systemd-run` services are unknown;
  `systemd-run --scope --setenv` too (not verified that the two combine)

Read from source or documentation only, never run against a binary: sudo and sudo-rs,
OpenDoas, sshpass, su, runuser, pkexec, systemd-run; the options of npm, pnpm, poetry,
mise and bundler; the config-folder refusals of rga and xh (by analogy with bat and
delta); the pager of procs (its config format has one, the binary never started it).

### 3. Modern tools, second set

Unknown today: `fzf` / `sk` (`--preview` and `--bind …execute(…)` run commands), `tldr`,
`glow` / `mdcat`, `jless`, `htmlq`, `qsv` / `xsv`, `typos -w`, `taplo fmt`, `dprint fmt`,
`nu -c`, `mise` / `fnm`, `git-cliff`, `btm`. Same way as the first set: binaries in a
sandbox, every option probed, edits and written files as targets.

### 4. Schema additions for 0.4.0

0.3.x made no change to the IR or the JSON schema. Collected for one 0.4.0:

- **Function calls**: a marker on commands that call a function of the flow (followed
  or not) and a link to the definition, so views don't depend on the phrase or on
  repeated spans
- **Directory unknown**: a real state instead of the `$PWD` text (after a call that is
  not followed, `sudo -i`, `z`)
- **Words**: a "was quoted" mark; "expands by braces" apart from "glob" (both are
  `Word.glob` today, and its doc comment still says "unquoted glob pattern")
- **Remote**: a `remote` field on commands and steps instead of the synthetic `ssh`
  wrapper; the host on path targets
- `substitutions` on groups and loops
- **Variables** of a command, for UIs and permission rules:
  - `env` on steps: what the command sets for itself (`NODE_ENV=production npm run
    build`, `env FOO=1 cmd`, `sudo FOO=1 cmd`); the flow tree has it, the steps view not
  - the variables a command reads (`$API_TOKEN`, `${HOME}`), each marked as set earlier
    in the flow (value known) or coming from the outside environment
  - with it, a "resolved from a variable" mark on words (`X=build; rm -rf $X` shows
    `build` today without a trace of `$X`)

### 5. Ideas

- **`shlens hook`** (milestone 5 above): a ready-made hook for agent CLIs (Claude Code
  PreToolUse first) that shows the described flow before a Bash call runs. It describes;
  allow / deny rules stay with whoever uses the output (categories, file targets and,
  from 0.4.0, variables are what such rules need).
- **Session view**: several commands of one session as one flow, with the directory and
  the variables carried from one call to the next.
- **Coverage command** in the CLI: the share of known steps over a file of commands and
  the most frequent unknown ones (what `examples/corpus.rs` does today).
- **Variables, a second pass** over what the first one leaves unknown.
- **Git aliases.**

### 6. Users

Nobody has to move: within 0.3.x the API and the JSON schema are the same, only the
output got better (phrases, categories, file targets; some commands that had a wrong
description are unknown now, some steps gained inner steps).

- repodeck (`^0.3.1`, lock at 0.3.1) and contexter (0.3.3): a lock or one-line update
  when the repo is touched next; snapshot tests there may need new expectations.
- agentpool-rs pins 0.2.0 (`crates/agentpool-core`): 0.3.0 was the breaking release
  (structured wrappers, `#[non_exhaustive]` types, category `send`), so this one is a
  small migration.
