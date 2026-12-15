# Operations

--8<-- "README.md:operations"

## Details

Some operations have `details`, told apart by `details.kind`:

| Kind | Fields | From |
|---|---|---|
| `search` | `pattern`, `fixed`, `ignore_case`, `invert` | grep, rg, git grep |
| `replace` | `pattern`, `replacement`, `global` (of the first `s` command) | sed |
| `query` | `language` (`jq`, `yq`, `xan`, `sql`), `expression` | jq, yq, xan, sqlite3 |
| `find` | `names`, `file_type` (`file`, `dir` or null) | find |
| `code` | `language`, `source` (null when it runs a file) | python, node, ruby, perl, sh |
| `fetch` | `url`, `method` | curl, wget |

## Dev tools

| Tool | Category | Phrase |
|---|---|---|
| pytest, vitest, jest, `bun test`, `playwright test`, `cargo test` | `run_code` | "run the tests in tests/unit matching `login`", "run `test_login` in tests/test_api.py" (pytest paths are inputs) |
| ruff, oxlint, eslint, `biome lint`, `cargo clippy`, `next lint` | `other`; `edit` with `--fix` | "lint src with ruff", "lint and fix src with oxlint" (the paths are inputs, and outputs when fixed) |
| `ruff format`, oxfmt, `prettier --write`, `biome format --write`, `cargo fmt` | `edit`; `other` with `--check` | "format src with ruff", "check the formatting of src with oxfmt" |
| `ty check`, mypy, pyright, `tsc` / `tsgo` | `other` | "type-check src with ty", "type-check the project with tsc" |
| `cargo build` / `check` / `run` / `doc` / `add` / `update` / `install` | `other`, `run_code`, `edit`, `fetch` | "build the crate `core` in release mode", "build and run `server` with `--port 8080`" |
| `npm` / `pnpm` / `yarn` / `bun run SCRIPT`, `npm test` | `run_code` | "run the package script `build`" (`bun run file.ts` runs the file) |
| `npm install`, `bun add`, `uv sync`, `uv pip install`, `npm view` | `fetch` | "install `zod` as a dev dependency", "look up `zod` in the npm registry" |
| `uv add` / `remove` / `lock` / `version --bump`, `npm version` | `edit` | "add `httpx` to the dependencies", "upgrade `httpx` in the lock file" |
| duty, prek / pre-commit | `run_code` | "run the duty task `lint`", "run the pre-commit hooks on all files" |

Behind a runner (`uv run`, `npx`, `bunx`, …) the tool is described the same way, with a
note ("lint src with ruff, via uv"); a version after the name (`bunx oxlint@latest`) is
ignored. `--help` / `-h` before `--` asks for the tool's help (`print`: "show the help of
`cargo clean`"). The command runs in a runner's directory (`uv run --directory sub`,
`env -C sub`), its redirects stay where the shell is.

## Inputs and outputs

Each entry of `inputs` and `outputs` has a `kind`:

| Kind | |
|---|---|
| `path` | a file or folder: `path` as written, `resolved` against the working directory, `glob`, and `dynamic` when the value is only known at runtime (`$x`) |
| `matching` | the entries of a folder that match a filter (`find out -name '*.png'`, `rm build/*.log`): `path`, `resolved`, `patterns`, `file_type`, `recursive`, `conditions` |
| `url` | `url` |
| `stdin`, `stdout` | the pipeline, a heredoc or the terminal |

## git

`git` is described per subcommand; an unknown subcommand (mostly plumbing such as
`hash-object` or `update-index`) stays unknown. Global options before the subcommand are
skipped; `git -C DIR` resolves paths against DIR and adds "in DIR" to the phrase.

| Subcommands | Category | Example |
|---|---|---|
| status, log, show, blame, reflog, shortlog, cherry; listing branches, tags, remotes, stashes, worktrees | `read` | `git log --oneline -5`: "show the last 5 commits (one line each)" |
| diff | `compare` | `git diff --stat main..HEAD`: "summarize changes between main and HEAD" |
| grep | `search` | `git grep -n foo -- src`: "search src for `foo`" |
| ls-files, ls-tree, check-ignore, `clean -n` | `find` | `git ls-files '*.py'`: "list tracked files matching `*.py`" |
| add, commit, merge, rebase, reset, cherry-pick, revert, stash, apply, restore and `checkout -- FILES`; creating branches and tags, config and remote changes | `edit` | `git checkout -- a.txt`: "discard changes to a.txt" |
| checkout / switch to a branch | `navigate` | `git switch main`: "switch to main" |
| push, pull, fetch, clone, ls-remote, `submodule update` | `fetch` | `git push origin main`: "push main to origin" |
| rm, clean; deleting branches, tags, remotes, stashes, worktrees | `delete` | `git rm a.txt`: "delete a.txt and stop tracking it" |
| mv, `worktree move` | `move` | `git mv a.txt docs/`: "move a.txt to docs/" |
| init, `worktree add`, format-patch | `write` | `git worktree add ../wt`: "create a worktree at ../wt" |
| rev-parse, describe, merge-base, `rev-list --count`, `branch --show-current`, `config KEY`, `remote get-url` | `print` | `git rev-parse --short HEAD`: "print the short hash of the current commit" |
| bisect, `merge-base --is-ancestor`, `apply --check`, `worktree prune`, gc | `other` | `git bisect bad`: "mark the current commit as bad" |

Whether an operand is a revision or a path is something git decides by looking into the
repository; shlens goes by its shape (`main..HEAD`, `HEAD~2`, `origin/x`, a hash, `v1.2`
are revisions; `./x`, `x/`, `a.txt`, globs are paths) and by position (revisions come
first, everything after `--` is a path). A word that could be either (`main`, `src`) is
named in the phrase but never becomes a target. Targets are only what is certain: the
files `add`, `diff -- PATHS`, `log -- PATHS`, `blame`, `apply` and `commit -F` read, the
files `checkout -- FILES` and `restore` write, what `rm` deletes, what `mv` moves, the
folder `clone` and `worktree add` create (and `worktree remove` deletes), the untracked
entries `clean` deletes (as `matching` with the condition `untracked`), and the URL of a
remote given as one.
