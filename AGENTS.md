# AGENTS.md (`shlens`)

## Overview

`shlens` parses a shell command (as an agent sends it to a Bash tool) into a **flow**: the
structure (sequence, `&&`/`||`, pipelines, loops, branches, subshells, substitutions) with an
**operation** on every command ("replace `a` with `b` in f", "query JSON"). Views derived
from the flow: steps, data-flow graph, files, one-line summary, text tree, Mermaid flowchart. Scope: describe
what an agent does; no security analysis, lints or policy rules (owner decision,
2026-12-09; see [PLAN.md](PLAN.md)).

The docs site (`docs/`, `zensical.toml`, published by `docs.yml` to <https://phil65.github.io/shlens/>)
includes sections of the README (`<!-- --8<-- [start:name] -->` markers): edit the text there.
Preview with `uvx zensical serve`. Links between README sections use the site's URL.

The page `docs/examples.md` (what shlens says about typical commands, by kind of tool) is
**generated** by `crates/shlens/tests/docs_examples.rs` and compared by that test: add
examples to the lists there (a new tool gets a row in its section; made-up, neutral names)
and after any change to a phrase run
`UPDATE_DOCS=1 cargo test -p shlens --test docs_examples`, then read the diff. An example
in a "known" section that turns unknown fails the test.

## Layout

- `crates/shlens/` — the library:
  - `parse.rs` — tree-sitter-bash tree → IR (`ir.rs`): structure, working directory,
    wrapper unwrapping (`xargs`, `timeout`, `env`, …; their option tables, notes,
    directories and files in `wrappers.rs`, the runners in `runner.rs`), nested code (`sh -c`, `bash <<EOF`,
    `find -exec`, `ssh host '…'`), and fixes for tree-sitter-bash quirks (see below).
    The flow `ssh` runs is on another machine: every command in it gets a wrapper named
    `ssh` (`mark_remote`), which the views check (`views::remote`: no files, file edges
    only between steps on the same machine); no IR field says "remote".
  - `heredoc.rs` — finds heredocs the way bash does before tree-sitter-bash parses
    (see below).
  - `program.rs` — which program runs: the only place that decides whether a path, a word
    behind a package runner or a `PATH` means the tool of that name (tables of the npm and
    PyPI tools with a handler: a new one gets a row, or `npx NEWTOOL` stays unknown).
    `environ.rs` — the exported variables of the flow (`Vars::environ`; the opposite rule
    of the values: every value a variable *may* have is kept), handed to `annotate.rs` per
    command (`Counters::environs`), and the table of the variables that make a tool run
    code with the values that change nothing. `ops/loads.rs` — options that name code.
    When something can't be told, the command is unknown; a new rule needs the everyday
    values in `tests/what_runs.rs` too.
  - `annotate.rs` — adds an `Operation` to every command, knowing its stdin (pipe, file,
    heredoc) and stdout (pipe, `> file`). The redirects of a block (`{ …; } > f > g`)
    and of a command that runs nested code (`sh -c '…' > f`) are opened where the shell
    is when the block starts, not where a `cd` inside takes it (`Opened`); every file
    they open for writing is an output of the block's first command.
  - `ops/` — the operation registry: `text.rs` (read, sed/awk, sort & co,
    jq/yq/sqlite3), `search.rs` (grep, rg), `xan.rs` (xan), `files.rs` (find, ls, cp/mv/rm, tar, …), `misc.rs` (curl, python,
    sh, cd/export, test, …), `remote.rs` (ssh, scp; `ssh_args` is shared with
    `parse.rs` and `annotate.rs`), `rsync.rs`, `dev/` (test runners, linters, type checkers, build tools and package managers, one file per language: `python.rs`, `js.rs`, `rust.rs`; what they share and the dispatch in `mod.rs`). `Args::parse` is the shared GNU-style option parser.
  - `views.rs` — steps, graph, files, summary; `render.rs` — the text tree; `mermaid.rs` —
    the Mermaid flowchart (`tests/mermaid.rs` parses and lays out every snapshot with the
    `merman` dev-dependency).
- `crates/shlens-cli/` — the `shlens` CLI: a library (`main_from_args`) and a thin binary;
  the Python package runs the same CLI.
- `crates/shlens-py/` — PyO3 + maturin, PyPI `shlens`, import `shlens`. `analyze()` returns
  the flow and all views as JSON; `python/shlens/models.py` holds pydantic models
  **generated** from `shlens::schema()` (`scripts/generate_models.py`, never edit by hand;
  unions are tagged, or pydantic tries every variant at every level).
- `crates/shlens-wasm/` — wasm-bindgen crate (`analyze`, `schema`, `version`) and the npm
  package `shlens` in `npm/`: `src/index.ts` (sync `parse()`; the wasm is embedded as
  base64), `src/types.ts` **generated** from the schema by `scripts/build.ts`.

## Commands

Build through `mbx` (it shims `cargo` on the owner's machine):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
INSTA_UPDATE=always cargo test -p shlens   # rewrite snapshots, then read the diff
cargo run -p shlens --example dump -- '<cmd>'          # rendered flow; TREE=1 adds the raw tree
cargo run --release -p shlens --example corpus -- cmds.json [--prefixes]   # robustness run

cd crates/shlens-py && uv sync && uv run pytest -q
uv sync --reinstall-package shlens          # after Rust changes
uv run python scripts/generate_models.py    # after changing IR / view types (CI runs --check)

cd crates/shlens-wasm/npm && bun install && bun run build && bun run test
bun run check-types                         # src/types.ts up to date (CI)
```

The wasm build needs the `wasm32-unknown-unknown` target, clang with the wasm32 backend and
`wasm-bindgen-cli` at the exact version of the `wasm-bindgen` crate (`=0.2.130`; bump both
together). tree-sitter-bash 0.25.1 has no wasm libc setup: `build.ts` passes
tree-sitter-language's wasm headers and `csrc/shim.h` (its scanner uses `isdigit`) through
`CFLAGS_wasm32_unknown_unknown`. The npm version must equal the Cargo workspace version
(`build.ts` checks).

`corpus` takes a JSON list of commands; the Bash `command` fields of Claude Code session
logs (`~/.claude/projects/*/*.jsonl`) make a good one (~50k commands: 0 panics, ~80 µs each).
Don't commit that corpus (private paths); the committed cases in `tests/cases.rs` are made up.

## tree-sitter-bash quirks handled in `parse.rs`

- A trailing redirect binds to the whole list: `a && b > f` → applied to the last command,
  and read when that command is built (`statements_around`: `X=2 && echo > $X` writes to
  2). When the list ends in a block or an assignment, it is read before the list and
  kept without values if the list may change one it uses.
- `a && b 2>&1 | c` parses as `(a && b) | c`: `splice_pipeline` moves the pipeline onto the
  last command of the list.
- Heredocs: the grammar's scanner ends a body at a line that only starts with the
  delimiter (also indented: `<<'E'` ends at `  Entry,`), drops leading blank lines, and the
  grammar puts everything after `<<'EOF'` on its line inside the heredoc node, `;` as an
  ERROR. `heredoc::prepare` finds the heredocs first with bash's line-based rule (a `<<`
  outside quotes, comments, `[[ ]]`, arithmetic and the subscript of `a[…]=` at the
  start of a command; `$((` is arithmetic only when it closes with `))`; `` `…` `` ends
  at the next unescaped backtick, its text scanned on its own when it has no backslash;
  the delimiter is decoded (`$'…'`); the bodies of a line follow
  it in order, each ending at a line equal to the delimiter (checked by bash 5.2: an
  unquoted body's `\`-continued lines are joined first, by `join_lines`), tabs stripped for `<<-` (also
  from the text the command reads); `EOF)` ends one inside `$(…)`, whose heredocs
  otherwise read the lines after it; a missing delimiter takes the rest and makes the
  flow incomplete). tree-sitter parses a text
  in which every opener is a plain input redirect of the same length (`<______`) and
  every body with its closing line is cut out (not blanked: tree-sitter takes time for
  every token, and a run of spaces quadratic time). `Lower::start`/`end`/`text`/
  `between` map tree positions back to the source (`heredoc::Cut`): never use
  `start_byte()`/`end_byte()`/`self.src[…]` for spans or text. `Lower::heredoc_at`
  recognises an opener; the redirect takes its body from `heredoc::Heredoc`, and the
  `$(…)` / `` `…` `` of an unquoted body are parsed as code of their own
  (`heredoc_substitutions`), its `${P:=x}` / `$((…))` forget values (`risky_body`).
  `heredoc_line` (the rest of an opener line parsed again as `: <rest>`) is left for
  openers tree-sitter still sees: an unfinished quoted delimiter (a prefix of the
  input), a delimiter word with a substitution.
- Line continuations, `$'…'`, backticks and keywords, by the same scan (`heredoc.rs`).
  `join_lines` removes `\`-line breaks before `prepare` where bash does (the grammar joins
  `r\⏎m` to no word; not in `'…'`, `$'…'`, comments, quoted heredocs), so there are two
  sets of cuts: `Lower::cuts` (parsed text → `orig`) and `Lower::joins` (`orig` → the
  source as written, `Lower::written`): `Lower::span_of` maps through both, spans are
  always the source's. `prepare` blanks the text of `$'…'` (the grammar ends `$'a\\'`
  late) and of `` `…` `` (no backtick is read in `${…}`), and `time`, `!` and `coproc` in
  front of a block (`{` or `for` would be a command name): `Prefix`, lowered by
  `prefixed`.
- Every `$(…)`, `` `…` `` and `<(…)` the scan finds must be lowered. The grammar has not all
  of them in its tree: `collect_subst` adds the missing ones (`not_in_tree`), read from
  the source; the ones of a `for` or `case` header go into a step in front of the block
  (`behind_header`). One that ends up nowhere makes the flow incomplete, as does a
  keyword (the end of `Lower::program`).
- `a | b | c && d` parses as `a | ((b | c) && d)`: `splice_tail` moves the stages in
  front of the list onto its first command. `! a | b` negates the first stage: the
  pipeline is negated instead.
- Lists nest left-associatively (`a && b && c` is two lists deep): `Lower::list` lowers a
  chain in a loop, and what walks the tree follows a chain in a loop too (`views::chain`),
  so a link costs no stack.
- Depth budget (`MAX_DEPTH` in `parse.rs`, in levels of the flow's JSON): a chain link is
  1, a statement 3, branches, pipeline stages and `$(…)` add theirs (`Lower::deeper`).
  What lies deeper stays unparsed and makes the flow incomplete. It keeps the JSON under
  the 99 levels pydantic validates and serializes on Windows and PyPy (255 elsewhere;
  serde_json reads 128) and the recursion bounded: 84 chained commands or 14 to 28
  nested statements fit. The wheels are tested on Windows only by `release_python.yml`
  (a manual run builds and tests without publishing) and by CI's Windows Python job. Anything that walks the syntax
  tree or a word must loop, not recurse (words nest without limit: `${a:-${b:-…}}`).
  `tests/robustness.rs` has the shapes; `tests/stack.rs` runs them on a 768 KiB stack
  (alone in its file: glibc reuses the larger stacks of finished test threads). A
  function that recurses per nesting level keeps its arms in functions of their own
  (`views::walk`, `mermaid::Builder::node`): unoptimised, a frame holds every arm's
  temporaries. Output size has budgets too: nested code that copies the rest of the
  line at each level (`ssh a ssh b …`, `fd -x fd -x …`, `find -exec find -exec …`)
  counts against `REMOTE_BUDGET` (past it the command is described, not its steps,
  and the flow is incomplete), calls of the flow's functions against `CALL_BUDGET`.
- Line breaks inside a double-quoted string lie between its `string_content` children:
  `word_parts` adds the text no child covers.
- Words after a redirect's target are further `destination`s (`echo hi > f more`, `a &&
  b 2>&1 c`): they are arguments of the command the redirect belongs to
  (`statements_around`, `redirect_words`); after a block, loop or function (a syntax error
  in bash) the flow is incomplete.
- `cat 0< f`, `0<<EOF`, `0<<<x`: the grammar reads the `0` as an argument (`3< f` as a
  descriptor): an argument of digits that ends where a redirect without one starts is
  its descriptor. Found on the syntax tree (`FdWords`, one walk per parsed tree), whose
  positions hold also in nested code that doesn't map onto the source (`sh -c "cat 0<
  \"f\""`, the words `ssh` joins); `descriptor_words` reads the words as written for
  the rest (`> f 0< g`). `<&3` gets descriptor 0 (`>&3` none), and stdin is
  `/dev/fd/3` for the handlers (ripgrep can't tell a pipe from the terminal there).
- A word tree-sitter-bash can't parse: an ERROR or MISSING node among a command's words,
  or an ERROR right after it on its line (`cp a ${x#{}{b,c}` is `cp a` and an error).
  `Unread` finds them (one walk over the parts of the tree with errors, leaving out the
  ones `heredoc_line` and `assignment_parts` deal with); such a command, declaration,
  test or assignment gets `Call::Unread`: no description, and what it may change is
  forgotten (`Lower::unknown_call`). Its redirects count; a target glued to the error
  is dynamic, with the rest of the word. Not caught: an expansion tree-sitter closes
  too late without an error (`{ cp a ${x#{}{b,c}; }` reads `; }` into the word).
- Brace lists: tree-sitter-bash splits `{a,b}` into words and reads only `{1..3}` as a
  `brace_expression`. `brace_expands` decides from the source as written whether bash
  expands a word into several (`{a,b}`, `'q'{a,b}`, `--include=*.{md,js}`, `{1..3}`; not
  quoted or escaped braces, `{a}`, `${…}`), checked against bash 5.3 with `set +B`; such a
  word is marked `glob` (command words, `for` items; not `[[ ]]`, assignments,
  herestrings), and a declaration's value with one is not its text (`export E={a,b}` is
  `E=b`). Handlers ask `ops::may_split` / `ops::may_expand_braces`.
- A word ends at a `$` no name follows (`$a-$b.c` is `$a-$` and `b.c`) and before a
  `<(…)`: siblings that touch are one word (`glued`), dynamic. Done for arguments, the
  command name, assignment values (also of `export`/`local`), redirect targets,
  herestrings and `for` items; `case`, `[ ]`/`[[ ]]` and arrays are read right.
- `P=new > out.txt` (assignments and redirects, no command) swallows what follows: the
  next commands after `;` (an error node) or on the next lines, a missing command name
  when alone. `assignment_parts` splits it at every `;` and line break. After `&&`,
  `||`, `|`, `!` (`splits_in_place`) and before `&&`, `|`, `&` it is not split: the
  flow is incomplete and the values forgotten (`a && P=new > f; b`). Every tree (nested
  code, the rest of a heredoc line too) is checked with `has_real_error`, which knows
  these errors.
- Known limits of `heredoc` (each fails safe: what it does not read, tree-sitter-bash
  reads as before, and a `<<` it is not sure about makes the flow incomplete,
  `Prepared::complete`): a `<<` in backticks with a backslash in them, in a word
  `a[…<<` that is not at the start of a command (an argument or a later assignment), a
  delimiter word with a substitution (`<<E$(x)`) or a `$'\u…'` above ASCII. It knows
  `case … esac` only well enough to see that a `)` in `$(…)` ends a pattern.

## Conventions

- Rust edition 2024, MSRV 1.95. Sync API (parsing takes microseconds).
- `parse()` never fails or panics, also on every prefix of a command (streaming input);
  `incomplete_input_never_fails` and the corpus `--prefixes` run check it.
- `Flow::complete` is false when something runs that no step shows: a syntax error, but
  also code only known at runtime (`bash -c "$X"`, `eval "$X"`, `xargs -I{} sh -c '{}'`).
  A script in a file or on a pipe (`bash x.sh`, `curl … | sh`) is named by its step.
- Phrases and the views' data keep every character; text that is shown goes through
  `render::visible` (tree, summary; `mermaid::esc` and the CLI's JSON have their own).
- `~`: bash expands it only unquoted at the start of a word as written, up to the
  first unquoted `/` (`~"/x"`, `''~/x`, `"$X"~/x` are the character), after brace
  expansion (`{~/a,b}`: a home folder). `word_tilde` / `tilde_of` read how for each
  word from its own syntax tree (also in nested code), kept by position in `argv`
  (`Pending::tildes`, `Lower::place_tildes`); a variable's value with a `~` in front was
  expanded when it was set (a quoted one is not kept). `cd '~'` goes to `./~`
  (`path::normalize` keeps the `./` in front of a `~` that was not there to begin with),
  a redirect target and a wrapper's word (`env -C '~'`, `time -o '~/f'`) get the `./`
  in their text, and `annotate` describes a command again with `./` in front of the
  arguments at the positions in `Counters::literal_tildes` and takes its files from
  there (each handler resolves them in its own folder: `git -C`). A `~` whose reading is
  not known (`~$USER`, `"$X"~`, a brace list with quotes and a `~`) leaves the command
  unknown (`Call::Unread`; `cd` goes to `$PWD`). `z '~'` is unknown. A brace list in
  front of a path with words that are not relative (`{~/a,b}`, `{/etc/x,y}`) gets the
  folder in front of its relative words only (`annotate::brace_targets`).
- Variables (`vars.rs`, used by `parse.rs`): `Lower` keeps a table of the variables
  with a known literal value (`Lower::vars`, saved and restored with the working
  directory around subshells, `$(…)`, background jobs; a pipeline, a branch, a loop and
  a chain after `&&`/`||` forget what they set, `Vars::forget_since`, except a chain of
  links the flow counts on, `cd DIR && P=x`, `Lower::premise`) and puts a value
  into `Word.text` where a later word expands it (`Lower::value_of`). Rule: when in
  doubt, the word stays dynamic (a wrong value makes shlens state something false about
  a command). Every rule has a test for the case where the value must not be used
  (`tests/variables.rs`); values, names and substituted bytes are capped. Function
  bodies lowered for their definition and loops that may change how a later round reads
  values use none (`in_function`, `VarFlags::suspended`). Accepted gap: arithmetic naming
  a variable this flow never set, whose value from the environment is an assignment
  expression (`((A))` with `A='P=2'` exported).
- Functions (`Lower::call`, `tests/functions.rs`): `Vars` also holds the functions
  defined so far (`Defined::Known` with the definition's text, or `Uncertain`, logged
  like variables so that branches, loops and `&&` / `||` make theirs uncertain) and the
  positional parameters (`Params`: `$1`…, `$#`, `"$@"` as one word per argument
  (`Lower::all_args`), `$0`, `$FUNCNAME`). A call parses the definition's text again and
  lowers its body in a `Lower` sharing the shell state (variables, directory, functions;
  its own `Frame`: locals, `return`), as the call's `inner`; a flow function's name wins
  over wrapper removal (`unwrap_wrappers_until`), handlers and declaration builtins
  (`shadowed_declaration`); which functions code may define is read from its syntax,
  through the functions it calls (`function_changes`); the steps' spans point into
  the definition (several calls share them: never key anything by span alone). The call
  ids go to `annotate` through `Io::calls` (the phrase, and no handler of that name). A
  call that is not followed (uncertain, past `CALL_BUDGET` / `MAX_CALLS` (charged before
  the definition is parsed again) / the depth budget, or a body that hits the depth
  budget, which is undone with its entries in `Counters::calls`) forgets every variable
  and function and sets the directory to `$PWD` (`Lower::unknown_call`). `sh -c CODE
  NAME ARGS…` and `bash -s ARGS…` pass their parameters to the nested flow
  (`Lower::shell_params`).
- Directories after a statement: `Frame::outcome` has them for success and for failure
  (`Lower::outcome`); chains, `if` and `case` merge them (`either_dirs`: the same, or
  `$PWD`). `cd` failing is `unlikely`: it counts only where the command handles it (`||`,
  a condition).
- Phrases: English, lowercase, verb first, values in backticks, paths as written.
  Unknown commands get no operation (rendered as "run `cmd`"), unless a redirect names a
  file they read or write (`ops::unknown`). New commands: add a handler
  in the matching `ops/*.rs` and a case in `tests/cases.rs`.
- Public types are `#[non_exhaustive]` (new categories and fields are no breaking change).
  Spans are UTF-8 bytes in Rust; the bindings get the JSON from `analyze_json`, which
  converts them to what the host language indexes strings by (`Offsets`).
- IR / view types derive `serde` + `schemars`; tagged enum variants carry
  `#[schemars(title = "…")]` so the Python models get readable class names.

## Releases

Version in the workspace `Cargo.toml` (the Python package takes it from there). Publishing:
create a GitHub release for the tag; `release_python.yml` builds abi3 + free-threaded wheels
for Linux, macOS and Windows, tests them, and publishes with Trusted Publishing (PyPI
environment `pypi`). `release_npm.yml` does the same for npm (Trusted Publishing with
provenance, GitHub environment `npm`; the trusted publisher must be set up on npmjs.com
for the first release). `release_crates.yml` publishes `shlens` and then `shlens-cli` to
crates.io (Trusted Publishing, GitHub environment `crates-io`; 0.1.0 was published by hand,
since crates.io only takes a trusted publisher for an existing crate). Bump
`crates/shlens-wasm/npm/package.json` and `shlens-cli`'s `shlens` requirement with the Cargo
version.
Manual runs build and test without publishing.
