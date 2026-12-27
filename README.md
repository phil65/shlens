# shlens

See what a shell command does before it runs.

Documentation: <https://phil65.github.io/shlens/> · Rust API: <https://docs.rs/shlens>

<!-- --8<-- [start:intro] -->

Agents send long chained shell commands. shlens parses one into a structured **flow**:
which operations run, in which order, under which condition, and where data goes.
Each command becomes an operation in plain terms. `sed -i 's/a/b/' f` is "replace `a`
with `b` in f", and `jq '.items[]' x.json` is "query JSON".

shlens describes commands; it doesn't judge them. It is not a security tool.

```console
$ shlens explain "cd src && rg -l 'old_name' | xargs sed -i 's/old_name/new_name/g' && cat out.json | jq '.items[].id'"
in src
① search src for `old_name`, list matching files
  → replace `old_name` with `new_name` in each listed file
② then read out.json
  → query JSON: `.items[].id`
```

<!-- --8<-- [end:intro] -->

## One parse, several views

<!-- --8<-- [start:views] -->

`parse()` returns a `Flow`: the tree of the command's structure with an operation on
every command. Everything else is derived from it:

| View | What | For |
|---|---|---|
| `flow` (tree) | the structure: sequence, `&&` / `\|\|`, pipelines, loops, subshells, with spans | exact rendering, tooling |
| `steps()` | flat list of commands, each with its operation, its condition ("then", "if ① fails", "reads the output of …") and the blocks around it (loop, branch, subshell, `$(…)`) | chat UIs: one row per step |
| `graph()` | data flow: steps as nodes, edges for pipes, files (written by one step, read by a later one), `$(…)` and `find -exec` | visualising where data goes |
| `files()` | files and folders of this machine read / written / deleted, resolved against each step's working directory; entries deleted inside a folder that stays (`find out -name '*.png' -delete`, `rm build/*.log`) as the folder with its filter; nothing of what runs on another machine (`ssh host '…'`) | ACP `locations`, "touched files" lists |
| `change_targets()` / `changeTargets()` | local paths a step may change, with its step ID; includes both ends of a move and matching entries for patterned deletes | choose files to capture before a Bash call, then associate observed diffs with possible steps |
| `summary()` | one line: "find `*.py` files, search for `TODO`, first 5 lines" | collapsed tool-call headers |
| `render()` | the text tree shown above | CLI, logs, hooks |
| `mermaid()` | a Mermaid flowchart: control flow (`;`, "then", "if it fails", branches), pipes and `$(…)` as thick arrows, files handed between steps as dotted arrows, loops and subshells as subgraphs; top to bottom, or left to right on request (`mermaid(direction="LR")` in Python, `mermaid("LR")` in TypeScript, `mermaid_with(Direction::LeftRight)` in Rust, `--direction lr` on the command line) | Markdown, docs, chat UIs that render Mermaid |

`shlens explain -f mermaid "curl -s localhost:3000/health > h.json && jq .status h.json | grep -q ok || echo down"`:

```mermaid
flowchart TD
    s1["fetch localhost:3000/health, save to h.json"]
    s2["query JSON in h.json: #96;.status#96;"]
    s3["check whether the input contains #96;ok#96;"]
    s4["print #96;down#96;"]
    s1 -->|"then"| s2
    s1 -.->|"h.json"| s2
    s1 -->|"if it fails"| s4
    s2 ==> s3
    s3 -->|"if it fails"| s4
```

Input may be **incomplete** (a tool call still streaming in): `parse()` never fails,
unfinished or unknown parts become `opaque` nodes and `flow.complete` is false. It is also
false when code runs that is only known at runtime (`bash -c "$CMD"`, `eval "$CMD"`,
`xargs -I{} sh -c '{}'`). Control characters and bidirectional controls in the text output
(tree, summary) are shown as escapes (`\x1b`, `\u{202e}`); the data keeps them.

`change_targets()` lists **candidates**, not actual changes. An app can save these paths
before running a Bash call, compare them afterward, and show the observed diff on the
whole call. A target may belong to several steps; an unknown command or embedded script
may change a path that is not listed. In TypeScript the method is `changeTargets()`.

<!-- --8<-- [end:views] -->

## Variables

<!-- --8<-- [start:variables] -->

A variable the command sets itself is followed: in `P=.venv/bin/python; $P -m pytest`
the second step is "run the Python module `pytest`", and in
`OUT=build/out; rm -rf "$OUT"` the deleted folder is `build/out`. The value is used in
`argv`, file targets, the phrase and the working directory (`cd "$DIR"`); `text` and
`span` keep the command as written.

A value is known after a plain assignment (also `export`, `local`, `declare`,
`readonly`) whose value is literal or built from known values (`B=$A/lib`), and used in
`$P`, `${P}`, `"$P/…"`, `${P:-x}`. shlens leaves a word dynamic when it is not sure:

- the value comes from the environment, `$(…)`, arithmetic or an unknown variable;
  special variables (`PATH`, `HOME`, `IFS`, `PWD`, `$?`, …) are never followed, and the
  arguments (`$1`, `"$@"`) only in a function call, after `set --` and in
  `sh -c '…' NAME ARGS…` (see
  [Functions](https://phil65.github.io/shlens/views/#functions));
- `P=x cmd` sets `P` for `cmd` only; `read`, `unset`, `for P in`, `getopts`,
  `mapfile`, `printf -v`, `((P++))`, `${P:=x}` and attributes (`declare -i`, `-n`)
  change a value in ways shlens doesn't follow;
- after a branch or loop that assigns it (`if`, `case`, `a && P=x`, `while`; not
  `cd DIR && P=x`: the flow counts on the `cd`, as for the directory), after `eval`,
  `source`, a function call that is not followed or a command whose name is a variable
  only known at runtime; arithmetic
  naming a variable whose value may be an expression (`A=$(…); ((A))`: bash evaluates
  it, and it may assign);
- inside a loop that may change how a later round reads values (it defines a function,
  sets an attribute, uses `trap`, `eval` or `read "$V"`), in the steps of a function's
  definition (they run when called; a call runs them with the values of that time) and
  in code run by another shell (`sh -c '…'`, `ssh host '…'`,
  where a value set outside is not known and one set inside stays there); a subshell,
  pipeline stage, `$(…)` or background job sees the values, but what it sets stays
  there;
- unquoted, when the value would be split or globbed (`P='a b'; rm $P`) or `IFS` was
  changed; other expansions (`${#P}`, `${P%x}`, `${!P}`) stay as written.

<!-- --8<-- [end:variables] -->

## Functions

<!-- --8<-- [start:functions] -->

A function the command defines is shown with its steps under "define the function f:".
A call runs the body again, as the call's inner flow, with the variables and working
directory of that moment and the call's arguments as `$1`, `$2`, … (`"$@"` is one word
per argument): `chk() { curl -s "$1" | jq . > out.json; }; chk a; chk b` is "call the
function `chk` with `a`:" followed by "fetch a" and "pretty-print JSON, save to
out.json", then the same for `b`. The body runs in the calling shell: a `cd` or an
assignment in it stays after the call (not a `local` or `declare` one, and not when the
call runs in a subshell: `f | cat`, `f &`, `$(f)`, `( f )`, a body in `( … )`).
`return` ends the body (unless it may fail: several words, a redirect). A function
shadows every command and builtin of its name (`echo() { …; }`, `sudo() { …; }`,
`cd() { …; }`); `command f`, `builtin f` and wrappers that run a program (`sudo f`,
`env f`, `xargs f`) don't call it, `time f` and `! f` do. `sh -c '…' NAME ARGS…` gets NAME as `$0` and ARGS as
`$1`, …; a nested shell (`sh -c`, `bash <<EOF`, `ssh host '…'`) doesn't see the
functions defined outside.

A call is not followed, and afterwards no variable and no working directory is known,
when the function is not certain at that point (defined or unset under a condition, in a
loop, in a subshell, by `eval` or `source`; a command name only known at runtime), and
past the limits for recursion and for the work calls may add in one command.

<!-- --8<-- [end:functions] -->

## Python

<!-- --8<-- [start:python] -->

```python
import shlens

flow = shlens.parse("find . -name '*.py' | xargs grep -l TODO | head -5")

flow.summary()
# 'find `*.py` files, search for `TODO`, first 5 lines'

for step in flow.steps():
    print(step.group, step.condition.kind, step.op.category if step.op else None, step.phrase)
# 1 start find   find `*.py` files under the current folder
# 1 pipe  search search each listed file for `TODO`, list matching files
# 1 pipe  read   keep the first 5 lines

flow.files()
# Files(deleted=[], deleted_matching=[], read=['.'], written=[])

# Deleting entries inside a folder names the folder and the filter, not the folder alone:
shlens.parse("find out -name '*.png' -mtime +7 -delete", cwd="/repo").files().deleted_matching
# [Matching(conditions=['modified more than 7 days ago'], dynamic=False, file_type=None,
#           path='out', patterns=['*.png'], recursive=True, resolved='/repo/out')]

flow.model_dump_json()   # the full tree (pydantic models, generated from the JSON Schema)
```

`shlens.parse(command, cwd="/repo")` resolves the paths in `files()` against `/repo`.

<!-- --8<-- [end:python] -->

## TypeScript

<!-- --8<-- [start:typescript] -->

```ts
import { parse } from "shlens";   // npm: the Rust core as WebAssembly, sync, Node / Bun / Deno / browsers

const flow = parse("cat package.json | jq -r '.dependencies | keys[]' | sort");
flow.summary();   // "read package.json, query JSON `.dependencies | keys[]`, sort"
for (const step of flow.steps()) console.log(step.op?.category, step.phrase);
```

<!-- --8<-- [end:typescript] -->

## Rust

<!-- --8<-- [start:rust] -->

```rust
let flow = shlens::parse("cd src && sed -i 's/a/b/' main.rs");

println!("{}", flow.render());
for step in flow.steps() {
    println!("{:?} {}", step.op.as_ref().map(|o| o.category), step.phrase);
}
let json = serde_json::to_string(&flow)?;   // JSON Schema: shlens::schema()
```

<!-- --8<-- [end:rust] -->

## Operations

<!-- --8<-- [start:operations] -->

Every known command maps to an `Operation`:

```text
category   read | search | find | edit | transform | query | compare | write | print
           | move | delete | archive | fetch | send | run_code | navigate | other
phrase     "replace `a` with `b` in main.rs"
short      "replace `a`"                      (for summaries)
inputs     files, dirs, stdin, URLs
outputs    files written (incl. in-place edits and redirects), stdout
details    per-category fields: pattern, replacement, query, language, …
```

Options are read the way each tool reads them, from its complete option table (checked
against the real tool): a value is never taken for a file (`cp --suffix .bak a b`,
`tail -s 2 -f log`), options that change what a command touches are followed (`cp -t
DIR`, `sed -i.bak`, `tar -C DIR`, `curl -c jar`), and an option shlens doesn't know
leaves the command unknown (see
[Operations](https://phil65.github.io/shlens/operations/#files-and-text)).

`fetch` gets something from the network or reads from a remote (`curl URL`, `git pull`,
`gh pr view`, installs); `send` changes something outside this machine (`git push`,
`gh pr merge`, `curl -X POST`, `npm publish`). When that cannot be told (`curl -X "$M"`,
a GraphQL document from a file), it is `send`.

Coverage: the command set of [just-bash](https://github.com/vercel-labs/just-bash)
(grep, rg, sed, awk, jq, yq, xan, sqlite3, find, xargs, tar, curl, python3, …), plus shell
builtins (cd, export, test / `[ ]`, read, …), and the common dev tools: test runners
(pytest, vitest, jest, `bun test`, `node --test`, `deno test`, Playwright, `cargo test`),
linters and formatters (ruff, oxlint, oxfmt, eslint, prettier, biome, `deno fmt` / `lint`,
clippy, rustfmt), type checkers (ty, mypy, pyright, tsc / tsgo), cargo, package managers
(uv, npm, pnpm, yarn 1 and 2+, bun, deno, corepack; where they work: "in the workspace
`web`"), the JavaScript runtimes (node, bun, deno with the permissions it grants), build
tools (vite, tsup, tsdown, esbuild, `bun build`, `deno compile`), task runners (duty, prek
/ pre-commit, turbo, `deno task`), drizzle-kit, changeset, wrangler, project templates
(copier), docs builders (mkdocs, mknodes, zensical), tombi, deptry, knip, dpkg-deb and tsx
("lint and fix src with ruff", "run `test_login` in tests/test_api.py", "deploy the Worker
to Cloudflare"), the modern Python stack beyond that: every
subcommand of uv, ruff, ty and prek, poetry, pdm, pixi, hatch, tox, nox, coverage, twine,
maturin, pyrefly, the app servers (uvicorn, gunicorn, granian, hypercorn, `fastapi`,
`streamlit run`), marimo, Jupyter's nbconvert, IPython, alembic, profilers (py-spy,
memray), checkers (pip-audit, bandit, vulture, codespell, pyupgrade, nbstripout),
builders and generators (cibuildwheel, `pyproject-build`, sphinx-build,
datamodel-codegen, cookiecutter) and `python -m` of these tools and of `venv`,
`http.server`, `json.tool`, `unittest` and `zipfile` ("add `httpx` to the dependency group
`lint`", "serve the app `main:app` with uvicorn"; see
[Operations](https://phil65.github.io/shlens/operations/#python-tools)),
the Rust toolchain: cargo with every built-in
subcommand, mbx, cross, rustup, rustc, rustdoc, cargo plugins (nextest, insta, binstall, llvm-cov,
miri, upgrade, semver-checks, bloat, release, msrv, mutants, flamegraph, …), wasm-bindgen, wasm-opt, wasm-pack and mdbook ("run the tests of `parser`, via mbx"; see
[Operations](https://phil65.github.io/shlens/operations/#rust)), the task runners make,
task, mise, cmake and ninja ("run the make target `install`, in sub"), and
system tools: sockets and processes (ss, netstat, lsof, ps, pgrep, pkill, killall, top),
the machine (uptime, free, df, nproc, uname, lscpu, lsblk), the network (ip, dig, host,
nslookup, ping), services and logs (systemctl, journalctl) and tmux ("list the listening
TCP sockets (with processes)"; see
[Operations](https://phil65.github.io/shlens/operations/#system)), docker / podman
with Compose ("run `cat /etc/hosts` in the container `web`"; see
[Operations](https://phil65.github.io/shlens/operations/#docker)), media tools: ffmpeg,
ffprobe, ImageMagick and poppler (pdfinfo, pdftotext, pdftoppm) ("convert in.png to out.png (resize `50%`)"; see
[Operations](https://phil65.github.io/shlens/operations/#media)), and browser automation
with `playwright-cli` ("click the element `e12` in the browser"; see
[Operations](https://phil65.github.io/shlens/operations/#browser)).
The modern replacements of the classic tools are described like them: fd, eza / exa,
lsd, bat, dust, dua, duf, procs, tokei, sd, choose, jaq, hexyl, delta, difft, rga,
ast-grep, xh, fzf, sk, jless, qsv, xsv, nu, fnm, typos, taplo, dprint, git-cliff,
htmlq, tldr, glow, mdcat, btm, hyperfine, watchexec, just, zoxide (`z`), trash, rip
and ouch ("find `.rs` files under src", "replace `foo` with `bar` in src/main.rs"; see
[Operations](https://phil65.github.io/shlens/operations/#modern-tools)).

Wrappers like `xargs`, `timeout`, `env`, `sudo` and `time` are unwrapped and described by
the command they run; one that changes how it runs adds a note (`sudo rm -rf x`: "delete x
(with everything inside), as root"), and `env -C DIR` / `sudo -D DIR` run it in DIR. Their
options are read as the tools read them: one they don't know leaves the command unknown
(see [Operations](https://phil65.github.io/shlens/operations/#wrappers)).
Runners are wrappers too: `uv run`, `uvx`, `npx` / `npm exec`, `bunx`, `pnpm exec` /
`dlx`, `yarn exec` / `dlx`, `deno x` / `dx`, `corepack pnpm`, `cross-env`, `dotenv`,
`fnm exec`, `pipx run`, `poetry run`, `pixi exec`, `coverage run`,
`py-spy record`, `memray run`, `mise exec --`, `bundle exec`, `rustup run TOOLCHAIN` and
`mbx` (`mbx test` is `cargo test`) ("search src for `foo`, via uv"; `hatch run`, `pdm run` and `pixi run` may run a script of the project and are described
instead). Their own options are read (one they
don't have leaves the command unknown),
`uv run --directory DIR` runs the command in DIR, `uv run script.py` and `uv run -m mod`
are described like `python script.py`, and the note names extra packages and the Python
version (`uv run --with httpx -p 3.14 …`: "via uv with Python 3.14 and `httpx`").
A program that only has the name of a known tool (`./git`, `/tmp/x/ls`, `PATH=/tmp/x:$PATH
ls`, `npx ls`, `npx tsc@npm:other`) is unknown, and variables and options that make a tool
run code are named (see
[Which program runs](https://phil65.github.io/shlens/operations/#which-program-runs)).
`sh -c '…'`, `bash <<EOF`, `find -exec` and calls of the command's own functions (see
[Functions](https://phil65.github.io/shlens/views/#functions)) are parsed as nested flows, and so is
`ssh host '…'`: the text the shell there parses, with each step marked as running there
("delete cache (with everything inside), on `web1`"; a wrapper named `ssh`). Its paths are
not files of this machine: `files()` leaves them out; `scp` uploads (`send`, the local
files read) and downloads (`fetch`, the local target written) (see
[Operations](https://phil65.github.io/shlens/operations/#ssh-and-scp)), and so does
`rsync`, which also says what `--delete` and `--remove-source-files` delete (see
[Operations](https://phil65.github.io/shlens/operations/#rsync)). Unknown commands
keep their argv and no operation (shown as "run `mytool status`"); when a redirect names a file
(`mytool status > out.txt`), they get an operation with that file as output. Code in heredocs
and `python -c` is kept as embedded code with its language. `git` is described per
subcommand (`git commit -qm 'fix: typo'`: "commit staged changes: `fix: typo`"; see
[Operations](https://phil65.github.io/shlens/operations/#git)).
So is `gh` (`gh run view 123 --log-failed`: "show the failed log of run 123"; see
[Operations](https://phil65.github.io/shlens/operations/#gh)).

The working directory is followed through the flow (`cd x &&`, `pushd`), so paths in
`files()` are resolved against where each command actually runs. After `&&` / `||`, `if` and
`case` it is known only when every way through ends in the same directory (`cd a || exit`),
else it is `$PWD` (`[ -d a ] && cd a; rm x`); `cd` itself is counted on to succeed.

<!-- --8<-- [end:operations] -->

## Command line

<!-- --8<-- [start:cli] -->

```console
$ shlens explain '<cmd>'                 # text tree
$ shlens explain -f summary '<cmd>'      # one line
$ shlens explain -f json|steps|graph|files '<cmd>'
$ shlens explain -f mermaid '<cmd>'      # Mermaid flowchart (--direction lr: left to right)
$ echo '<cmd>' | shlens explain          # from stdin
$ shlens hook                            # PreToolUse / BeforeTool hook (JSON on stdin)
$ shlens hook --print-config             # settings.json snippet for Claude Code (or gemini, codex)
$ shlens schema                          # JSON Schema
```

<!-- --8<-- [end:cli] -->

## Crates and packages

| | |
|---|---|
| `shlens` | Rust core (crate) |
| `shlens-cli` | the `shlens` binary |
| `shlens` (PyPI) | Python bindings with pydantic models; also installs the `shlens` command |
| `shlens` (npm) | WebAssembly build with TypeScript types (`crates/shlens-wasm`) |

Bash only. MIT.
