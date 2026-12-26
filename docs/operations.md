# Operations

--8<-- "README.md:operations"

## Details

Some operations have `details`, told apart by `details.kind`:

| Kind | Fields | From |
|---|---|---|
| `search` | `pattern`, `fixed`, `ignore_case`, `invert` | grep, rg, git grep |
| `replace` | `pattern`, `replacement`, `global` (of the first `s` command) | sed |
| `query` | `language` (`jq`, `yq`, `xan`, `xsv`, `qsv`, `sql`), `expression` | jq, yq, xan, xsv, qsv, sqlite3 (category `edit`, the database written, unless every statement is known to read or `-readonly` is given) |
| `find` | `names`, `file_type` (`file`, `dir` or null) | find |
| `code` | `language`, `source` (null when it runs a file) | python, node, ruby, perl (these two with `-i`: "edit f in place with Perl: …", the files written), sh, nu, xan (`run`, expressions from a file, preprocessing) |
| `fetch` | `url`, `method` | curl, wget (category `fetch` for GET and HEAD, `send` for another method or with a body or upload: `-d`, `-F`, `-T`, `--post-data`, …; `curl -G -d` puts the data in the URL and stays a GET; options from a file (curl's `-K`, wget's `--config`), a `-w` format from a file or known only at runtime and wget's `-e` settings beyond how it talks to the server leave it unknown) |

## Wrappers

A wrapper is taken off the front of the command (`step.wrappers`: name, its own words, a
`note`) and the command behind it is described as usual. Each wrapper's options are read
the way the tool reads them (clusters, attached values, `--opt=v`, long options
abbreviated where getopt allows it, `--`, options up to the first other word), from
tables checked against GNU coreutils 9.7, GNU time, GNU findutils (`xargs`),
util-linux 2.42, sudo 1.9.17 and sudo-rs 0.2.13, systemd 259, polkit 127 and bash 5.3
(OpenDoas and sshpass from their sources). An option a table doesn't know, a missing
value, an option word only known at runtime or a value the shell may split leave the whole
command unknown: the wrapper stays and nothing behind it is described.

| Wrapper | What it changes |
|---|---|
| `sudo`, `doas` | "as root" / "as www" (`-u`); `-D DIR` runs the command in DIR; `VAR=value` words set its environment (only where sudo 1.9 and sudo-rs agree); `-b`: "in the background". Unknown: `-R` (another root), `-h HOST`, `-l`, `-v`, `-k` / `-K` alone, `-V`, `SUDO_ASKPASS=prog sudo -A` (runs `prog`) |
| `sudo -e`, `sudoedit` | an operation of their own: "edit /etc/hosts, as root" (`edit`; the files read and written, whatever editor `SUDO_EDITOR` / `VISUAL` / `EDITOR` names: it edits a copy that sudo writes back) |
| `sudo -s CMD`, `sudo -i CMD` | the words joined as sudo joins them (every character but letters, digits, `_`, `-` and `$` escaped) are parsed as shell code: "run in a shell, as root:" and the steps; a login shell (`-i`) starts in the home folder when it can, so its directory is `$PWD` |
| `env` | options, then `NAME=VALUE` words (the command's environment), then the command; `-C DIR` runs it in DIR; `-i` / `-`: "with an empty environment"; `-S 'cmd args'` is split when it is plain words; without a command: "print the environment" |
| `timeout` | "for at most 30 seconds" (not for 0); a duration in another form (`1e3`, `0x10`) or an option after it (uutils reads one, GNU runs it) leaves it unknown |
| `time` | the bash keyword takes `-p` only (`time -o f cmd` runs `-o`); the program (`/usr/bin/time`, `X=1 time`, `command time`) writes its report with `-o FILE` (a file written, "timed (written to t.txt)") |
| `nice` | "with lower priority" / "with higher priority" (`-n`, `-NUM`, `--NUM`, the last one counts) |
| `nohup`, `exec`, `command`, `builtin` | "keeps running when the shell exits" (writes `nohup.out` when stdout is not redirected), "in place of the shell" (`exec -c`: "with an empty environment"); `command -v` / `-V` look the name up |
| `xargs` | the inputs become arguments ("each listed file") after the written ones; a command that does something else with more words (`git checkout --`, `git tag`, `npm run`, `bash`, `mv a b`) is unknown, but a file it names as its output (`tar czf a.tgz`, `curl -o out`) is written; giving the command `/dev/null` as stdin (or `/dev/tty` with `-o`); `-I R` / `-i`: the placeholder; `-a FILE`: the inputs come from the file (read), and the command keeps xargs' stdin; `-p`: "asking before each run" |
| `sshpass` | `-f FILE` is read |
| `stdbuf`, `setsid`, `taskset`, `chrt` | nothing to say; `taskset -p`, `chrt -p` (a running process) stay unknown |
| `ionice` | `-c 3`: "with idle I/O priority"; `-p` / `-P` / `-u` stay unknown |
| `flock FILE` | "holding a lock on FILE" (the lock file is written: created when missing); `flock FILE -c CODE`: the code is parsed as shell code |
| `pkexec` | "as root, in the home folder of root": it runs the command there unless `--keep-cwd` |
| `runuser -u USER -- CMD` | "as USER" (without `--`, a word of the command starting with `-` would be runuser's: unknown) |
| `su -c CODE`, `runuser USER -c CODE`, `script -c CODE [FILE]` | the code is parsed as shell code ("run in a login shell, as www:" for `su -`); `script` writes its log (`typescript` by default) |
| `systemd-run --scope` | "in a systemd scope"; a service (without `--scope`) runs in the service manager's environment: unknown |
| `chroot` | unknown (the paths are inside another root) |

A `cd` behind a wrapper that runs a program (`sudo cd /srv`, `env cd x`) does not move
the shell; behind `builtin`, `command` and the `time` keyword it does. `cd -` goes back to
the folder before the last `cd`; before any, the folder is the inherited `$OLDPWD`, not
known. The files a
wrapper opens (`time -o`, `flock`, `xargs -a`, `sshpass -f`) are resolved where that
wrapper runs, the redirects where the shell is. A word the shell makes several (`env {A=1,rm} …`, `flock lk -c *`) is no assignment,
value or code of a wrapper: the command stays unknown. Runner options that run the
command elsewhere leave it unknown too: `pnpm -w` / `-r` / `--filter`, `npm exec -w` /
`--workspaces` / `--prefix`, `bun --filter`. A function of the flow with a wrapper's
name shadows the wrapper (`sudo() { …; }`), and a wrapper runs a program, not a function
(`sudo f`).

## Which program runs

A handler describes the tool of a name. Where something else of that name may run, the
command is unknown ("run `./ls -la`"):

- **Places.** A name is the tool when it stands alone or in a folder programs are installed
  in: the system's (`/usr/bin`, `/usr/local/bin`, `/opt/homebrew/bin`, any `bin` below
  `/usr` or `/opt`), a tool installer's (`~/.cargo/bin`, `~/.local/bin`,
  `$BUN_INSTALL/bin`, nvm, pyenv, mise, …). In a project's `node_modules/.bin` and in a
  virtual environment (a folder named like one: `.venv/bin`, `/tmp/test-venv/bin`,
  `.tox/py312/bin`) only the tools npm and PyPI install there are (`tsc`, `ruff`,
  `python`; not `ls`). `./git`, `/tmp/x/ls`, `$DIR/rg` are unknown, and so is what
  `./sudo` runs. A program elsewhere that runs code anyway keeps its description with a
  note ("run the tests, via `python -m`, using `v/bin/python`").
- **`PATH`.** With another folder in front (`PATH=/tmp/x:$PATH ls`, or exported before,
  also in a branch that may have run) every program is unknown, the shell's own commands
  (`cd`, `echo`, `test`) are not. The usual folders above, a project's `node_modules/.bin`
  and `.venv/bin` in front, and folders behind `$PATH`, change nothing. The assignment
  says so: "export PATH (with `/tmp/x` in front)".
- **Other names for a command.** After `alias NAME=…`, `hash -p FILE NAME` or
  `BASH_CMDS[NAME]=…` in the flow NAME is unknown; a function exported with `export -f`
  shadows the command in the shells started after it.
- **Toolchains.** `cargo +/dir`, `RUSTUP_TOOLCHAIN=/dir`, `rustup run /dir`: unknown.
  `+nightly` is a toolchain.
- **Packages.** A runner that downloads (`npx`, `npm exec`, `bunx`, `pnpm dlx`, `yarn dlx`,
  `deno x`, `uvx`, `pipx run`, `pixi exec`) runs what is in a package. The tool is
  described when the word names its own package, with nothing but a version or tag
  (`tsc`, `prettier@3`, `@biomejs/biome@latest`, `ruff@0.16`, `--from 'ruff>=0.16'`): the
  tables are in `program.rs`. System commands (`npx ls`), aliases (`x@npm:y`), other
  scopes, git sources, addresses, folders and other registries (`--registry`,
  `--index-url`, `UV_INDEX_URL`) leave it unknown. Packages installed besides
  (`--with`, `--with-editable`) and a Python from a folder are named, and the category is
  no longer one that only reads.

Variables of the flow, in front of a command or exported before it (`export`, `declare
-x`, `set -a`), are read by the handlers alike. Some make a tool run code:

| Variables | Effect |
|---|---|
| `LD_PRELOAD`, `LD_LIBRARY_PATH`, `LD_AUDIT`, `DYLD_*`, `OPENSSL_CONF`; `PS4` with a `$(…)` | any program is unknown |
| `GIT_EXTERNAL_DIFF`, `GIT_SSH`, `GIT_SSH_COMMAND`, `GIT_ASKPASS`, `GIT_EDITOR`, `GIT_SEQUENCE_EDITOR`, `EDITOR`, `GIT_PAGER`, `PAGER` | git runs it: "show unstaged changes, with GIT_EXTERNAL_DIFF=`./d`" (`run_code`; what changes something keeps its category). A pager only when the output goes to the terminal, an editor only for subcommands that open one |
| `GIT_CONFIG_KEY_n`, `GIT_CONFIG_GLOBAL`, `GIT_EXEC_PATH`, `BASH_ENV` | git with settings that run code (as for `git -c`), another configuration, a shell with code of its own: unknown |
| `NODE_OPTIONS` with `--require`, `--import`, `--loader` | the npm tools run it (`run_code`) |
| `RUSTC`, `RUSTC_WRAPPER`, `RUSTFMT`, `CARGO_TARGET_*_RUNNER` / `_LINKER`, a `linker=` in `RUSTFLAGS` | cargo runs it (`run_code`) |
| an absolute `PYTHONPATH`, `PYTHONHOME` | the Python tools load from there (`run_code`) |

Values that change nothing are no news: `GIT_PAGER=cat`, `EDITOR=vim`,
`GIT_SSH_COMMAND='ssh -i KEY'`, `NODE_OPTIONS=--max-old-space-size=4096`,
`RUSTC_WRAPPER=sccache`, `PYTHONPATH=src`. Not read: files that set variables (`source
env.sh`, `uv run --env-file`, `dotenv -e`; the step that reads one is shown), `HOME` for
git, `CARGO_HOME`, and what the environment holds already.

Options that name code are part of the phrase, with the category `run_code`: a program
(`mypy --python-executable X`, `pyright --pythonpath X`: "…, with the Python X"; `npm
--script-shell X`) and a configuration that is a script (`eslint -c /tmp/x.cjs .`: "lint
the current folder with eslint, with the configuration /tmp/x.cjs"). The configuration a
tool finds by itself (`eslint .`, `eslint -c eslint.config.js .`, `vite build`, `cargo
check` with a build script) is not said: `other` does not mean that no code of the project
runs.

An address (`https://…`) where a file is expected is a `url` target, no file. A tool that
downloads it is `fetch` ("fetch and type-check https://host/x.ts with deno"), or says so
("…, fetching https://host/c.json" for the configuration of dprint or a schema of taplo).

## Dev tools

| Tool | Category | Phrase |
|---|---|---|
| pytest, vitest, jest, `bun test`, `playwright test`, `cargo test` | `run_code` | "run the tests in tests/unit matching `login`", "run `test_login` in tests/test_api.py" (pytest paths are inputs) |
| ruff, oxlint, eslint, `biome lint`, `cargo clippy`, `next lint` | `other`; `edit` with `--fix` | "lint src with ruff", "lint and fix src with oxlint" (the paths are inputs, and outputs when fixed) |
| `ruff format`, oxfmt, `prettier --write`, `biome format --write`, `cargo fmt` | `edit`; `other` with `--check` | "format src with ruff", "check the formatting of src with oxfmt" |
| `ty check`, mypy, pyright, `tsc` / `tsgo` | `other` | "type-check src with ty", "type-check the project with tsc" |
| `npm` / `pnpm` / `yarn` / `bun run SCRIPT`, `npm test`, `node --run`, `deno task`, `turbo run TASK…` | `run_code` | "run the package script `build` in the workspace `web`", "run the tasks `build` and `test` in the workspace packages matching `web`" (`bun run file.ts` runs the file) |
| `npm install` / `ci`, `bun add`, `pnpm add`, `yarn add`, `deno add`, `npm view` | `fetch`; with `--dry-run` `other` | "install `zod` as a dev dependency globally", "install the dependencies from the lockfile in web", "check what installing `zod` would do" |
| `npm` / `pnpm` / `yarn` / `bun publish`, `yarn npm publish`, `deno publish`, `changeset publish`, `wrangler deploy` / `secret put`, `drizzle-kit migrate` / `push` | `send`; with `--dry-run` `other` | "publish the package", "deploy the Worker to Cloudflare", "change the database to match the schema" |
| `npm version` (with a git commit and tag unless `--no-git-tag-version`), `npm pkg set`, `npm config set`, `changeset version` | `edit` | "bump the package version (patch), with a git commit and tag", "set `scripts.lint=eslint` in package.json" |
| npm `ls` / `why` / `root` / `prefix` / `query` / `sbom` / `config get`, pnpm `list` / `why` / `licenses`, `bun pm ls` / `bin` / `untrusted`, `bun why` | `print` | "list the installed versions of `zod`", "explain why `zod` is installed" |
| `npm init PKG` / `create`, `pnpm create`, `bun create`, `deno init --npm` | `run_code` | "run the project initializer `create-vite` with `web`" (`npm init` alone writes package.json) |
| `npm cache clean`, `pnpm store prune`, `bun pm cache rm`, `yarn cache clean`, `deno clean`, `npm prune` | `delete` | "delete the npm cache"; a folder named by an option or a variable (`npm --cache DIR`, `uv --cache-dir DIR`, `PRE_COMMIT_HOME=DIR`): "clear the uv cache: DIR with everything in it", listed as deleted |
| `npm login` / `logout` / `dist-tag add` / `deprecate` / `unpublish` / `owner add` / `star` | `send` | "deprecate `zod@1` in the npm registry" |
| `deno run` / `serve` / `SCRIPT` / `eval`, `node`, `bun FILE` | `run_code` | "run the JavaScript script main.ts, with all permissions", "fetch and run the script `https://…`", "run the JavaScript script x.ts, loading `tsx` first" |
| `deno test` / `bench` / `fmt` / `lint` / `check` / `compile -o` / `bundle -o`, `node --test` / `--check`, `bun check` / `fmt` | as the test runners, formatters, linters; `write` | "compile main.ts into an executable build/app" (`bun check` / `fmt` run the package script of that name if there is one) |
| `vite` / `dev` / `preview`, `vite build`, tsup, tsdown, `bun build` | `run_code`; `write` / `other` | "start the Vite development server", "build the Vite app into build", "bundle src/index.ts with tsup into dist" |
| `drizzle-kit generate` / `pull`, `changeset` / `add`, `wrangler types` | `write` | "generate SQL migrations from the schema into migrations", "write a changeset" |
| `wrangler dev`, `d1 execute`, `kv key put`, `tail` | `run_code`; `send` with `--remote`; `fetch` | "run the SQL `select 1` on the remote D1 database `web1`" |
| `corepack enable` / `use` / `prepare`; `corepack pnpm …`, `cross-env A=1 …`, `dotenv -e F -- …`, `deno x` / `dx` (runners) | `write`, `edit`, `fetch` | "install the dependencies, via corepack", "build the Vite app, via cross-env with `NODE_ENV=production`" |
| cargo and the Rust toolchain | see [Rust](#rust) | "build the crate `core` in release mode", "build and run `server` with `--port 8080`" |
| `copier copy` / `update` / `recopy` | `write` / `edit`; `run_code` with `--trust` (also with `--pretend`: the template's extensions run while rendering); `other` with `--pretend` | "render the template ../tpl into demo", "update the current folder from its template, trusting its code" |
| `mkdocs build`, `mknodes` / `mkdocs-mknodes` `build` / `generate`, `zensical build`, `mkdocs new`, `zensical new` | `write` | "build the MkDocs site into out (strict)", "generate the MkNodes pages into gen" |
| `mkdocs serve`, `mknodes serve`, `zensical serve`, `esbuild --serve` | `run_code` | "start the MkDocs development server at 0.0.0.0:9000" |
| `mkdocs gh-deploy` | `send` | "build the MkDocs site and push it to GitHub Pages" |
| `tombi format` (`--check`: `other`; `-` formats stdin to stdout: `transform`), `tombi lint`, deptry (`-o`: `write`), knip (`--fix`, also implied by `--fix-type` and `--allow-remove-files`: `edit`; removing files: `delete`) | `edit` / `other` | "format Cargo.toml with tombi", "check the dependencies of src with deptry", "remove unused code found by knip (`exports,types`)" |
| esbuild | `write` with `--outfile` / `--outdir`, `--metafile` or `--mangle-cache`; `transform` to stdout | "bundle src/app.ts into dist/app.js (minified)" |
| `dpkg-deb -c` / `-I` / `-f` / `-W` | `read` | "show the fields Package and Version of tool.deb" |
| `dpkg-deb -b` / `-x` / `-X` / `-R` / `-e` | `archive` | "build the package dist/tool.deb from pkgroot", "extract tool.deb into out" |
| `rustfmt [+TOOLCHAIN] FILES` (`--check`: `other`; without files or with `--emit stdout`: `transform`) | `edit` | "format src/lib.rs with rustfmt" |
| `tsx SCRIPT`, `tsx watch SCRIPT`, `tsx -e CODE` | `run_code` | "run the TypeScript script scripts/gen.ts with `--dry-run`", "run TypeScript: `console.log(1)`" |

The JavaScript tools read their options with the parser each uses (`ops/dev/jsargs.rs`):
cac (vitest, vite, tsup, tsdown, changeset: `--kebab-case` names the camel-case option,
`[value]` takes the next word unless it is an option: `vitest -u src` updates with the
value `src`), yargs (jest, wrangler: `[array]` options take every word up to the next
option), commander (playwright, next), bpaf / clap (biome, oxlint, oxfmt, bun, deno,
turbo), nopt (npm, pnpm: every configuration key, anywhere; abbreviations, which nopt
also resolves, leave the command unknown) and TypeScript's own (tsc, tsgo, vue-tsc: names
in any case, a boolean may take `true` / `false`). The tables follow the tools' `--help`
(vitest 5.1, jest 30.5, Playwright 1.66, prettier 3.10, biome 2.6, oxlint 1.97, oxfmt
0.83, eslint 10.17, TypeScript 7.0 and 5.9, Next.js 16.5, npm 11.6, pnpm 10.12, yarn 1.22
and 4.12 (an option both lines read), bun 1.4.5, deno 2.9.9, node 24.0 with its V8 flags,
vite 8.4, tsup 9.0, tsdown 0.23, turbo 2.11, drizzle-kit 0.31, @changesets/cli 3.2,
wrangler 4.175, corepack 0.34, dotenv-cli 11.1); another option leaves the command
unknown. The last of a switch and its negation counts (`--dry-run --no-dry-run` is no dry
run, `--help --no-help` no help), also with a `true` / `false` after a short switch (`-h
false`). Where a package manager works is part of its phrase: `--prefix` / `-C` / `--dir`
/ `--cwd` ("in web"), `-w` / `--workspace` ("in the workspace `web`"), `--workspaces` /
`-r` ("in every workspace package"), `--filter` ("in the workspace packages matching
`web`"), `-g` ("globally"). What a command writes is read: snapshot updates ("updating the
snapshots"), `--outputFile`, tsc `--outDir` / `--outFile` (not with `--noEmit`), `tsc
--init`, `tsc -b --clean` (`delete`), `playwright codegen -o`, `eslint -o`, `biome init` /
`migrate --write`, `oxfmt --migrate`, `bun build --outfile` / `--outdir` / `--compile`,
`npm pack --pack-destination`, `npm shrinkwrap`, `pnpm import` / `deploy`, eslint's
suppressions (`--suppress-all`, `--prune-suppressions`) and caches, wrangler's
`--outfile` / `--metafile`, biome's `--reporter-file` / `--log-file`, `deno coverage
--html`. Code a tool loads besides is part of the phrase ("loading `./plugin.js`"): eslint
`--plugin` / `--parser` / a formatter that is not built in, prettier `--plugin`, and node's,
bun's and deno's preloads (`--require`, `--import`, `--preload`), in every mode (`node -r
./x.js --check app.js` runs code). The words after a package script's name are the
script's (`pnpm build --watch`: "run the package script `build` with `--watch`"). A bun command
bun refuses (an unknown option) is no package script of that name, and a file named like
one (`bun pm.ts`) is the file. node's and bun's options before the script are read too:
a value option's value is no script (`node --inspect-port 9229 x.js`).

The project tools of the rows from copier on take only the options of their `--help`
(copier 9.19, mkdocs 1.6, mknodes 4, zensical, tombi 1.12, deptry, knip, esbuild, dpkg-deb,
tsx, rustfmt); another option or a wrong number of operands leaves the command unknown.
A help flag is help only as an option among the options, read with the tool's value
table (`mkdocs gh-deploy -m --help` deploys with that message); a short option with
`=` (`-d=site`, which click and getopt read as the folder `=site`) leaves it unknown. Targets are
the folder copier renders into (the template is read: a folder, or a `url` for `gh:` and
git URLs), the site folder of `mkdocs build -d` (only without `-f`: it is relative to the
config's folder), of `mknodes build -d` and `generate --generated-dir`, the files and
folders tombi, deptry (`-o` is written) and esbuild (`--outfile`, `--outdir`, `--metafile`)
work on, the package and folder of dpkg-deb (`-b` without a file name names the package
itself: no target) and the script tsx runs.

Behind a runner (`uv run`, `npx`, `bunx`, …) the tool is described the same way, with a
note ("lint src with ruff, via uv"), when it is that tool that runs (see [Which program
runs](#which-program-runs)); a version after the name (`bunx oxlint@latest`) is ignored. `--help` / `-h` before `--` asks for the tool's help (`print`: "show the help of
`npm install`"). The command runs in a runner's directory (`uv run --directory sub`,
`env -C sub`), its redirects stay where the shell is.

## Python tools

The Python tools read their options with each tool's complete table, the way its parser
reads them (`ops/dev/pyopts.rs`): argparse (abbreviated long options where the tool allows
them, no option word as a value, `-k=v`), click (exact names, the next word is the value
whatever it looks like), optparse, cleo (poetry) and clap. The tables come from `--help`
of the tools (uv 0.13.15, ruff 0.17, ty 1.4, mypy 2.4, pyright 1.1.414, prek 0.6, duty 1.10,
hatch 1.18, maturin 1.16 installed here; pytest 9.2 with pytest-cov, -xdist, -timeout,
-asyncio, -rerunfailures, -benchmark, -randomly, -repeat, syrupy and inline-snapshot,
pre-commit 4.7, poetry 2.5, pdm 2.29, tox 4, nox, coverage 7.18, twine 7.0, marimo 0.26,
uvicorn 0.58, gunicorn 27, granian 2.8, hypercorn, streamlit 1.68, fastapi-cli, alembic 1.20,
nbconvert 7.18, IPython 9.19, pyrefly 1.5, py-spy 0.4, memray 1.21, pip-audit 2.10, bandit 1.9,
vulture 2.16, codespell 2.4, pyupgrade, nbstripout 0.9, cibuildwheel, build 1.6, Sphinx 9.2,
datamodel-code-generator 0.112, cookiecutter 2.7 read with `uvx`; pixi from its CLI
reference), with the hidden options the tools take where they could be tried (uv's
aliases and `--no-*` negations, mypy's inverse flags, ruff's `--line-length`, prek's
pre-commit compatibility options). An option not in a table, an option of a pytest plugin
not listed, a value given to a switch or a missing value leave the command unknown.

| Tool | Category | Phrase |
|---|---|---|
| uv `sync` / `add` / `remove` / `lock` / `version` / `export` / `tree` / `build` / `publish` / `venv` / `init` / `format` / `check` / `audit` | `fetch`, `edit`, `print` / `write` (`-o`), `send`, `write`, `run_code` | "install the dependencies of the script tools/gen.py", "add `httpx` to the dependency group `lint`", "check that the lock file is up to date", "build the package into build/dist" |
| `uv pip install` / `sync` / `uninstall` / `compile` / `list` / `freeze` / `show` / `tree` / `check` | `fetch`, `other`, `print` | "install `httpx` into build/lib", "install exactly the packages in requirements.txt, removing others" |
| `uv tool`, `uv python`, `uv cache`, `uv self`, `uv auth`, `uv workspace` | `fetch`, `delete`, `edit` (`update-shell`), `print` | "upgrade the installed Python versions", "remove `httpx` from the uv cache" |
| pytest | `run_code` (also `--co`, `--fixtures`: collecting imports the tests) | "run the tests in tests, writing a JUnit report to build/junit.xml", "run the tests, changing the inline snapshots in the code (`fix`)" |
| ruff `check` / `format` / `rule` / `config` / `linter` / `clean` / `server` / `analyze graph` / `version` | `other`; `edit` (`--fix`, `--add-noqa`, `format`); `delete` (`clean`); `print` | "add `noqa` comments for the ruff findings in src", "explain the ruff rule `E501`" |
| `ty check` / `server` / `version` / `explain rule`, mypy, pyright / basedpyright, `pyrefly check` | `other`; `edit` (`ty --fix` / `--add-ignore`, pyrefly `--suppress-errors`); `fetch` (`mypy --install-types`); `write` (`pyright --createstub`) | "type-check and fix src with ty", "type-check src with mypy, writing reports to build/mypy" |
| prek / pre-commit, duty, hatch (`run`, `test`, `fmt`, `build`, `clean`, `version`, `publish`, `shell`, `env`, `new`, `python`) | `run_code`, `other`, `edit`, `delete`, `fetch`, `send` | "run the pre-commit hooks on the files of the last commit", "run `cov` in the hatch environment `test`" |
| poetry, pdm, pixi | `fetch`, `edit`, `other` / `write`, `send`, `print`, `run_code` | "add `pytest` to the dev dependencies with poetry", "run `test -x` in the pixi environment `py314`" |
| tox, nox | `run_code`; `print` (`-l`); `fetch` (`--notest`, `--install-only`) | "run the tox environments `py314` with `-x tests`", "run the nox sessions `tests`" |
| coverage `report` / `html` / `xml` / `json` / `lcov` / `combine` / `erase`, twine `upload` / `check` | `print`, `write`, `edit`, `delete`; `send` | "write the XML coverage report to build/coverage.xml", "upload dist/* to the repository `testpypi`" |
| uvicorn, gunicorn, granian, hypercorn, `fastapi dev` / `run`, `streamlit run` | `run_code` | "serve the app `main:app` with uvicorn, reloading on changes" |
| marimo, `jupyter nbconvert` / `lab` / `notebook`, IPython | `run_code` (the notebook runs), `write`, `edit` (`--inplace`, `--clear-output`, `marimo check --fix`) | "export the marimo notebook notes.py as HTML to build/notes.html", "run notes.ipynb and save the results in place" |
| alembic `upgrade` / `downgrade` / `stamp` / `current` / `check` / `revision` / `history` / `heads` | `run_code` (the project's env.py runs); `write` (`revision`); `print` (`--sql`, `history`) | "migrate the database to `head` with alembic" |
| pip-audit, bandit, vulture, codespell (`-w`: `edit`), pyupgrade, nbstripout (`edit`) | `fetch` / `other` / `edit` | "fix the spelling in src with codespell", "strip the outputs of notes.ipynb" |
| py-spy `record` / `top` / `dump` with `--pid`, cibuildwheel, pyproject-build, sphinx-build, datamodel-codegen, cookiecutter (its hooks run), maturin | `other`, `run_code`, `write`, `transform`, `send` (`maturin publish` / `upload`) | "build the Sphinx docs in docs into build/html (`html`)", "generate data models from schema.json into models.py" |
| `python -m MODULE` | as the tool, "via `python -m`"; `venv` `write`, `http.server` `other`, `json.tool` `transform` / `write`, `unittest` `run_code`, `compileall` / `py_compile` `other`, `zipfile` `archive` / `print` | "run the tests, via `python -m`", "create a virtual environment in .venv", "serve the current folder over HTTP on port 8000" |

Runners among them: `coverage run` (around `python`: `coverage run -m pytest` runs the
tests; `--data-file F` is listed as written), `pixi exec`, `py-spy record -o F [--] CMD`,
`memray run -o F` (without `-o` the file name depends on the process: unknown), and
`poetry run`; `hatch run NAME`, `pdm run NAME` and `pixi run NAME` are not unwrapped,
since NAME may be a script or task of the project. The options that change what is read,
written, installed or where a command runs are read: uv `--directory` (the paths are
relative to it, ", in web1") / `--project` / `--script`, `poetry -C` / `-P`, `pdm -p` /
`-g`, `pixi -m` / `-w`, `prek -C`, `tox --root`, `nox -f`, `maturin -m`, `-o` / `--out-dir` / `--target`
and the files a tool names (`pytest --junitxml`, `--cov-report=xml:F`, `--basetemp`, `-c`;
`ruff --config FILE` (a `KEY = VALUE` is no file), `--output-file`; mypy's report folders;
`tox --result-json`; `uvicorn --env-file`). Not read: the default files a tool writes
when a configuration may move them (`.coverage`, `htmlcov/`, `.ruff_cache`), and a
configuration that turns on fixing (`fix = true` in ruff's settings: `ruff check` is
still "lint").
## Rust

cargo 1.100.1 reads its options with clap, and so does shlens: every built-in
subcommand has the table of its `cargo SUB --help` (with the hidden options found by
trying names on the binary). An option not in the table, a value given to a switch, a
missing value, a second test name or a subcommand cargo doesn't have leaves the command
unknown; so does `--config` (it can set aliases, runners and compiler wrappers), and a `-Z`
flag outside the few whose effect is known (`build-std`, `unstable-options`,
`minimal-versions`, …). The compiler flags after `cargo rustc --` and `cargo clippy --`
are read with rustc's table: lint levels and the `-C` options of optimization, debug
info and the target are known; `-o`, `--out-dir`, `--emit`, `--print`, `@FILE`, `-C
linker=` / `ar=` / `incremental=` / `link-arg=` and words known only at runtime leave the
command unknown (`cargo rustdoc --`: only rustdoc's options that write nowhere else and run
no tests). A
`[<VALUE>]` option (`-p`, `--bin`, `--test`, `--target`) takes the next word only when it
is no option. `+TOOLCHAIN` in front is rustup's.

| Command | Category | Phrase |
|---|---|---|
| `cargo build` / `check` / `doc` (`--open`) / `rustc` / `rustdoc` | `other` | "build the crate `core` in release mode", "build the project with the profile `dist` for `x86_64-unknown-linux-gnu`" |
| `cargo test` / `bench` (`--no-run`: `other`) | `run_code` | "run the tests of `parser` in `parse` matching `span`", "run the ignored tests" (the harness's own arguments after `--`: filters, `--ignored`, `--skip`; others are shown as they are) |
| `cargo run` | `run_code` | "build and run `server` in release mode with `--port 8080`" (the first operand ends cargo's options: `cargo run x --release` passes `--release` on) |
| `cargo clippy` (`--fix`: `edit`), `cargo fmt` (`--check`: `other`) | `other` / `edit` | "lint the workspace with clippy", "format the project and src/lib.rs with rustfmt" (rustfmt's options after `--`) |
| `cargo add` / `remove` / `update` / `fix` / `generate-lockfile` | `edit`; with `--dry-run` `other` | "add `serde` to the dependencies", "update `serde` to `1.0.200` in Cargo.lock" |
| `cargo install` / `fetch` / `search` / `info`, `cargo owner --list` | `fetch` | "install `ripgrep` version `14.1.0`", "build and install the crate in the current folder, into build/tools" |
| `cargo publish`, `login` / `logout` / `owner` / `yank` | `send`; `publish --dry-run`: `other` | "publish the crate `parser`", "yank `parser@1.0.1` from the registry" |
| `cargo clean` / `uninstall` | `delete`; with `--dry-run` `other` | "delete the release build output of `parser`", "uninstall `ripgrep`" |
| `cargo new` / `init` / `vendor`; `package` (`--list`: `find`) | `write`; `archive` | "create the Cargo package demo (library)", "copy the sources of the dependencies into vendor" |
| `cargo tree` / `metadata` / `locate-project` / `pkgid` / `config get` / `report future-incompatibilities` / `help` / `version`, `--explain`, `--list` | `print` | "show what depends on `serde`", "explain the compiler error `E0308`" |

`cargo -C DIR` runs in DIR (", in DIR"; paths resolve there); `--manifest-path` names the
project ("the project at sub/Cargo.toml", an input); `--target-dir` and `--artifact-dir`
are written folders. Behind `mbx` (1.32.0, a build cache and cargo shim) a cargo command is
described as cargo's with a note: `mbx [+TOOLCHAIN] test -p parser` is "run the tests of
`parser`, via mbx"; `mbx exec CMD`, `mbx reserve [FLAGS] CMD` and `mbx explain CARGO_SUB`
run their command too. mbx's own commands: `clean`, `gc`, `cache remove` (`delete`;
`--dry-run`: `other`), `cache export` / `import` (`archive`), `settings set` / `unset`,
`setup`, `edit` (`edit`), `adopt` (`move`), `prefetch` (`fetch`), `doctor`, `cache
verify` (`other`), `stats`, `tui`, `analyze`, `explain --last`, `cache dir` / `stats` /
`largest` / `projects` / `trace`, `settings get` / `ls`, `completion` (`print`). `mbx
cargo …` runs cargo's (missing) `cargo` subcommand: unknown.

| Command | Category | Phrase |
|---|---|---|
| `rustup update` / `install` / `toolchain install`, `target add`, `component add`, `check`, `self update` | `fetch` | "install the target `wasm32-unknown-unknown` for the toolchain `nightly`" |
| `rustup uninstall`, `target remove`, `component remove`, `self uninstall` | `delete` | "uninstall the toolchain `1.80.0`" |
| `rustup default TC`, `override set` / `unset`, `set`, `toolchain link` | `edit` | "make `nightly` the default toolchain", "use the toolchain `nightly` in web" |
| `rustup show`, `toolchain` / `target` / `component list`, `which`, `man`, `completions`; `doc` (`other`) | `print` | "list the installed targets", "print the path of `cargo`" |
| `rustup run [--install] TC CMD…` | (the command's) | a runner: "build the project in release mode, via rustup with the toolchain `nightly`" (", installing it when missing") |
| `rustc FILE` (rustc 1.100.1) | `other` | "compile src/main.rs into build/app" (`-o`, else the crate name in `--out-dir` or here, a library the `--out-dir`); `--explain`, `--print INFO`: `print`; `--emit`, `--print KIND=PATH`, `@FILE` and the `-C` options that run or write something: unknown |
| `rustdoc FILE` (rustdoc 1.100.1) | `write`; `--test`: `run_code`; `--check-theme`: `other` | "build the docs of src/lib.rs into target/doc" (`-o`/`--out-dir`, else `doc`); "run the doc tests of src/lib.rs" (`-Z`, `--test-runtool`, `--test-builder`, `@FILE` stay unknown) |
| `cargo binstall` (1.17.5) | `fetch` | "install `ripgrep` from a prebuilt binary" (`--root` / `--install-path` / `--bin-dir` written; `--pkg-url`, `--git` and another registry named) |
| `cargo outdated` (0.17.0), `cargo install-update` (cargo-update 18.0.0) | `fetch` | "check the dependencies of the workspace for newer versions", "update the installed cargo binaries" |
| `cargo upgrade` / `set-version` (cargo-edit 0.13.8) | `edit`; with `--dry-run` `other` | "upgrade `serde` in Cargo.toml, to incompatible versions too", "bump the version of the crate `parser` (minor)" |
| `cargo about generate` (0.8.4) | `write` with `-o`, else `print` | "write the licenses of the dependencies to licenses.html" |
| `cargo llvm-cov` (0.9.4, read from its source) | `run_code`; `report`: `write` / `print`; `clean`: `delete` | "run the tests of the workspace and measure their code coverage, writing the report to lcov.info" |
| `cargo miri test` / `run` (cargo's options), `setup`, `clean` | `run_code`; `fetch`; `delete` | "run the tests of `parser` in the Miri interpreter" |
| `cargo nextest run` / `list` / `archive` (0.9.154, read from its source) | `run_code`; `other`; `archive` | "run the ignored tests matching `tokens` with nextest", "run the tests matching the filter `test(lexer)` with nextest" |
| `cargo insta test` / `review` / `accept` / `reject` / `pending-snapshots` / `show` (1.49.0, from its source; `review --diff-tool` runs a program: unknown) | `run_code`; `edit`; `delete`; `print` / `read` | "run the tests and accept the new snapshots", "accept the pending snapshots of the workspace at ../other" |
| `cargo audit` (`fix`: `edit`), `cargo deny check` / `fetch` (`init`: `write`), `cargo udeps`, `cargo expand`, `cargo machete` (`--fix`: `edit`), `bacon [JOB]` (from their source) | `fetch`, `other`, `run_code` | "check Cargo.lock for crates with security advisories", "show the macro-expanded code of `parser::span`", "run the bacon job `test` each time a file changes" |
| `cargo semver-checks` (0.52.0), `cargo bloat` (0.12.1), `cargo release` (1.1.7; dry run by default, `send` with `--execute` / `-x`, `hook` is `run_code`), `cargo msrv` (0.20), `cargo mutants` (27.1.0; `--list`: `find`, writes `mutants.out`), `cargo flamegraph` / `flamegraph` (0.6.15; writes `flamegraph.svg`) (from their source) | `fetch`, `other`, `send`, `edit`, `run_code`, `find`, `write` | "check the project for semver violations", "check what releasing the project (`patch`) would do", "run mutation tests", "profile the project and write the flamegraph to flamegraph.svg" |
| `wasm-bindgen` (0.2.129), `wasm-opt IN -o OUT` (Binaryen 116), `wasm-pack` (0.15.2, from its source: `build`, `test`, `pack`, `publish`, `new`, `login`) | `write`, `run_code`, `archive`, `send` | "generate the JavaScript bindings of app.wasm into pkg", "optimize in.wasm into out.wasm", "build the WebAssembly package of the project into pkg" |
| `cross` (0.2.5, from its source: delegates cargo subcommands) | (cargo's) | "run the tests, via cross" |
| `mdbook build` / `watch` / `init`, `serve`, `test`, `clean` (0.5.4) | `write`, `other`, `run_code`, `delete` | "build the book in guide into ../site" (`-d` is relative to the book) |
| `tspin FILE` (5.5.0; `--exec` and `--pager` run commands: unknown) | `read` | "follow app.log with log highlighting" |

A cargo plugin without a table (`cargo watch`, `cargo hack`, …) and an
alias from the configuration (`cargo xtask`) are unknown.

## Task runners

Reading a makefile or a Taskfile already runs code (`$(shell …)`, `+` lines, Task's `sh:`
variables), so their dry runs, up-to-date checks, `make -t` and Task's listings are
`run_code` too, and no phrase says that nothing runs.

| Command | Category | Phrase |
|---|---|---|
| `make [TARGET…] [VAR=value…]` (GNU make 4.4.1) | `run_code` | "run the make target `install`, in sub", "show the commands of the make target `deploy`" (`-n`), "check whether the make target `build` is up to date" (`-q`), "mark the make target `build` as up to date" (`-t`) |
| `task [TASK…] [VAR=value…] [-- ARGS]` (Task 3.55) | `run_code`; `--init`: `write` | "run the task `build` of ci.yml", "list the tasks, in web", "create a Taskfile at sub" (`--init PATH`; `-d` doesn't move it) |
| `mise run TASK [ARGS]`, `install`, `use`, `ls`, `tasks`, `trust`, `upgrade`, `prune` (from mise's documentation) | `run_code`, `fetch`, `edit`, `print`, `delete` | "run the mise task `lint`, in web", "use `node@24` in the mise config" |
| `just RECIPE` | `run_code` | see [Modern tools](#modern-tools) |
| `cmake --build DIR` (CMake 4.2.3), `ninja` (1.12, from its documentation) | `run_code`; `ninja -n`: `other` | "build the target `server` of the CMake project in build", "build the ninja target `test`, in build" |

make reads its options as getopt_long does (abbreviated long names; `-j` and `-l` take
the next word when it is a number: not after `--` or as another option's value); `MAKEFLAGS`, `GNUMAKEFLAGS`, `MFLAGS` or `MAKEFILES`
set for the command leave it unknown, and so does a target the shell may split; `--eval`
is named ("with the make code `X := 1`"). `-C DIR` (", in DIR") also moves the `-f` files.
Task's switches take a value only after `=` (`--dry=false` turns one off). For mise,
`run --on HOST` (SSH), `--at` / `--at-setup`, `--shell`, `--all` (a picker), `--tag`,
`install --system`, `upgrade --pr*` and the `mise TASK` shorthand stay unknown; `-C DIR`
moves the files it names, `trust --all` names the folders above, `use --remove` the
removed tools.

## Inputs and outputs

Each entry of `inputs` and `outputs` has a `kind`:

| Kind | |
|---|---|
| `path` | a file or folder: `path` as written, `resolved` against the working directory, `glob` (an unquoted glob, or a brace list the shell expands into several words: `{a,b}.txt`), and `dynamic` when the value is only known at runtime (`$x`) |
| `matching` | the entries of a folder that match a filter (`find out -name '*.png'`, `rm build/*.log`, `rm build/{a,b}.log`): `path`, `resolved`, `patterns`, `file_type`, `recursive`, `conditions` |
| `url` | `url` |
| `stdin`, `stdout` | the pipeline, a heredoc or the terminal (also the archive of `tar` without `-f` or with `-f -`: "pack dir to stdout", "unpack the input") |

## Files and text

The file and text tools (`find`, `echo`, `ls`, `cp`, `mv`, `ln`, `rm`, `install`, `dd`,
`truncate`, `shred`, `chmod`, `tar`, the compressors,
`zip` / `unzip`, `cat`, `head`, `tail`, `sed`, `awk` / `gawk` / `mawk` / `nawk`, `sort`,
`uniq`, `cut`, `wc`, `diff`, `jq`,
`yq`, `sqlite3`, …) and `curl` / `wget` read their options from tables of the real
tools: GNU coreutils 9.7 and uutils 0.10.0 (an option only one of them has counts where
the other gives it no other meaning; one they read differently counts only with its value
attached: `mkdir --context=X`), GNU findutils 4.10.0 (`find`), GNU tar 1.35 without what bsdtar reads otherwise
(`-s`, `-H`, `-L`, `-n`, `-W`), gzip 1.14, bzip2 1.0.8, xz 5.8, zstd 1.6, Info-ZIP zip 3.0
and UnZip 6.0, GNU sed 4.9 (and BSD's `-i ''`), GNU awk 5.3.2 / mawk 1.3.4 / nawk, diffutils 3.12, util-linux 2.42, binutils
2.46 (`strings`), less 668, xxd, jq 1.8.1, sqlite3 3.54, curl 8.23 and GNU Wget 1.25 (yq from
the documentation of its Go and Python versions, where both mean the same). Long options
are abbreviated where the tool allows it (`--recurs`), options may follow operands
(not after `--`; with `POSIXLY_CORRECT` set where GNU and uutils then differ, the command
stays unknown), the obsolete counts are read (`head -20`, `tail +3`, `tar czf`'s values
in order). A short option whose long form takes an optional value is a switch unless the
tool reads an attached value there too (`tail -f`, `ls -F`, `sort -c` are switches; `sed
-i.bak`, `od -w16`, `hexdump -Lnever` are not); `--no-NAME` (curl, wget) only turns off a
switch of the table. An option not in a table, a missing value, an option word only known
at runtime (`-$FLAGS`) or one the shell may glob (an unquoted `-?`), or a value the shell
may split leaves the command unknown.

What options change is followed: `find`'s `-fprint` / `-fprint0` / `-fprintf` / `-fls`
(category `write`, targets listed), `-files0-from` (read), `-delete`, and all `-exec` /
`-execdir` / `-ok` / `-okdir` actions (with `-execdir` / `-okdir` leaving the inner
command's working directory unknown rather than `find`'s), `awk -f` (`run_code`, reading
script and data files), `echo -n` alone ("print nothing"; bash builtin `echo --help` prints
`--help`, external `/bin/echo --help` shows help), `cp` / `mv` / `ln` with `-t DIR`, backups (`-b`, `-S`,
`--backup`: "…, keeping backups of replaced files"), `cp -l` / `-s` (links), `mv
--exchange` ("swap a and b"), a symlink's text (read from the link's folder: not a file
read here unless absolute or `-r`), `chmod --reference` and modes with a dash (`chmod
-x f`), `rmdir -p` (the parents), `tar -C DIR` for the names after it, `-T` / `-X` lists,
`--add-file`, `--remove-files` (a `move`, also with `-r` / `-u`), `--delete`, `-O`, `-P`;
what the compressors write and delete (`gzip f`: "compress f into f.gz (replacing it)", a
`move`; `-k` keeps it, `-c` writes stdout only, `-d` takes the suffix off, `-S` changes it,
zstd keeps the original unless `--rm`; where the name isn't certain, `-r`, a glob,
`gunzip -N`, an unknown suffix, the phrase says so and no file is listed), `zstd -o`,
`unzip -d` (the names after the archive are inside it), `zip -m` / `-d` (a lone `@` ends a
`-x` / `-i` list); `sed -i SUFFIX` (the backups are written;
`-in` is the suffix `n`), `sed -f`, `sort -o` / `-c` / `--files0-from`, `uniq IN OUT`, `wc
--files0-from`, `cmp`'s skip counts, `jq -f` (the filter file is the first operand),
`--slurpfile` / `--rawfile`, the values after `--args`; curl's `-o` / `-O` with
`--output-dir`, `-c`, `-D`, `--trace`, `--stderr`, `-b FILE`, `@file` data, headers and
`-F name=@file;type=…`; wget's `-P`, `-o` / `-a` logs, `-i`, cookies, and no single file
name for `-r`, `-E`, `--content-disposition`, `--spider`.

Left unknown on purpose: options that run programs (`tar --to-command`, `-I`,
`--checkpoint-action`, `install --strip-program`, `split --filter`, `sort --compress-program`, `diff -l`, `zip -TT`,
`wget --use-askpass`) or write files shlens doesn't name (`tar -g`, `--index-file`,
`tree -R`, `file -C`, `less -o`, curl's `-w '%output{…}'` (also a format from a file, `-w @f`, or one that is only a variable, `-w "$FMT"`; a variable next to curl's own `%{…}` is a label and stays known), wget's WARC options and `-b`),
sed scripts with `r`, `R`, `w`, `W`, `e` or `s///w` / `s///e` and those sed's rules
don't read to the end (the reader fails closed; an expansion may stand for an address or
a number or be part of a pattern, replacement or text, not a command or flags: `sed
"$CMD"` is unknown, `sed -n "${A},${B}p"` is not), awk options that load code, edit in
place or write files (`-i` / `--include` incl. `-i inplace`, `-l` / `--load`, `-E` /
`--exec`, `-o`, `-p`, `-d`, `-D`, `-W`) and inline awk programs that call `system()`, use
`@` directives/indirect calls, pipe (`|`, `|&`), redirect output (`>` / `>>` in `print` /
`printf`), read files (`getline <`), or expand at runtime, `find` predicates or actions not
in GNU findutils 4.10.0, unterminated `-exec`, and dynamic or splittable start paths or
predicate arguments that could inject `-delete` or `-exec`, sqlite3 dot-commands beyond those that
show things (`.output`, `.import`, `.shell`, …), SQL that starts with an expansion (it may
be a dot-command), `-init`, `tar --recursive-unlink`, options
from the environment (`TAR_OPTIONS`, `GZIP`, `XZ_OPT`, `UNZIP`, `ZIPOPT`, `LESS`,
`LESSOPEN`, `CURL_HOME`, `WGETRC`) and options two implementations read differently
(`uniq +1`, `od -w 16`, `ls -T`, `yq -s`).

## grep and ripgrep

GNU grep (3.12; `egrep` and `fgrep` are grep with `-E` / `-F`) and ripgrep (`rg`, 15.1.0)
are `search`: "search src for `TODO` (ignoring case, only py files)", "keep lines matching
`x`" (from a pipe), "check whether notes.txt contains `x`" (`-q`), with notes for `-i`,
`-F`, `-w` / `-x`, `--include` / `-g` / `-t` ("skipping `*.min.js` files" for `-g
'!*.min.js'`), `rg --hidden` / `--no-ignore` / `-u` ("including hidden and ignored files")
and `-z` ("also in compressed files"), and `-l`, `-L` (`--files-without-match` in rg),
`-c`, `-o`, `-m`, rg `-r` ("showing `X` in place of each match") and `--json` after them.

| Command | Category | Example |
|---|---|---|
| `rg --pre CMD` (with `--pre-glob`) | `run_code` | "search docs for `TODO`, each file run through `./convert.sh` first" (not for the standard input or `--files`) |
| `rg --hostname-bin CMD` | `run_code` | "…, running `./h` for the host name" (in every mode but help and version) |
| `rg --files` | `find` | "list `*.rs` files under src" |
| `rg --type-list`, `--generate KIND`, `--version`, `--pcre2-version`, `-h`; grep `--version`, `--help` | `print` | "list the file types of `rg`", "print the zsh completion script of `rg`" (nothing is read) |

- Files: the operands after the pattern (the first operand, unless `-e` or `-f` gave
  one), pattern files (`-f`, `-` is the standard input), `rg --ignore-file` (also with
  `--files`) and grep `--exclude-from` are read. Without files grep reads the standard
  input, with `-r`, `-R` or `-d recurse` the current folder (also when stdin is a pipe);
  ripgrep reads a pipe, a heredoc or a `< file`, else the current folder: also after `-f
  -` and for a `<` from a device (`/dev/null`, `/dev/tty`) or a folder (`< src/`); a `<`
  whose target is only known at runtime (`< "$F"`, `/dev/stdin`) leaves it unknown. `-`
  is the standard input for both, also next to files.
- The option tables follow `grep --help` and grep's `long_options`, and ripgrep's flag
  definitions (`rg --help`, with its hidden aliases and `--no-*` negations); a probe ran
  every option against both binaries. grep reads them with getopt: clusters, `-A3` /
  `-A 3`, long options abbreviated to an unambiguous prefix (`--inc='*.py'`; `--fi` is
  ambiguous), `--color` takes a value only after `=` (`grep --color never x` searches x for
  `never`), `-NUM` is the context, options may follow operands unless `POSIXLY_CORRECT`
  is set, `-e=x` searches for `=x`; `--version` wins over `--help`, and an unknown
  `--color` value anywhere shows the help. ripgrep takes no abbreviations, `-A=3` is `-A
  3`, the last of a switch and its `--no-*` form counts (also `--pre` against `-z`), and
  so does the last mode (`--files -l x` searches). `GREP_OPTIONS` is ignored (grep 3.12
  does).
- Unknown: an option not in the table (also an ambiguous abbreviation, `-uuuu`), a missing
  value or one the tool rejects (`-A x`, `-d RECURSE`, `rg --sort bogus`), two different
  matchers (`grep -E -F`, `egrep -F`), a missing pattern (also under `xargs`, whose words
  would become it), `RIPGREP_CONFIG_PATH` set on the command without `--no-config`, `rg
  -f - -`, smart case (`-S`) with patterns shlens can't read, and a word the shell may
  make several as the pattern or as an option's value: an unquoted glob (`rg *.txt`, `rg
  -g *.rs x`; attached to its option, `--include=*.py`, it names no file and stays) or a
  brace list (`-e{a,b}`, `--pre={a,b}`, `'foo'{a,b}`); a quoted one (`'{ name, content
  }'`, `"a{2,}"`) is one word. As a file a glob or brace list stays.

## git

`git` is described per subcommand; an unknown subcommand (mostly plumbing such as
`mktag` or `pack-objects`) stays unknown. Every subcommand and the global options before
it read only the options of git 2.53.0 (`ops/git/`): `parse-options` commands accept
abbreviated long names and `--no-*` negations (the last flag wins), while global options
and `setup_revisions` / `diff_opt_parse` commands (`log`, `diff`, `show`, `rev-list`,
`shortlog`, `format-patch`, `reflog`, `rev-parse`) take exact long names only. An option
not in a subcommand's table, an ambiguous abbreviation, a missing or unexpected value, a
splittable option value (`-m {a,b}`), or an option omitted because it runs another program
or touches unaccounted files (`--receive-pack`, `--upload-pack`, `archive --exec`, `grep
-O`, `--pathspec-from-file` on `checkout` / `restore` / `rm`, `apply --build-fake-ancestor`,
`clone --bundle-uri`, `read-tree --index-output`, `merge-tree --stdin`, `cat-file --batch`,
`show-ref --exclude-existing`, `git --exec-path=DIR`, and `-c` overrides such as
`core.fsmonitor`, `core.sshCommand`, `core.hooksPath`, `diff.external`, `include.path`,
`*.textconv`, `*.driver` or an arbitrary `core.pager`) leaves the command unknown. `git -C DIR` resolves paths against DIR and adds
"in DIR" to the phrase. So does the work tree of `--work-tree` / `GIT_WORK_TREE`, unless
the command starts inside of it. Whether it does may not be known (`--work-tree=$HOME`):
paths are under `$PWD` then. Another repository (`--git-dir` / `GIT_DIR`) is named too.
`--help` / `-h` is recognized as an option (not when consumed as another option's
value: `git commit -m --help` commits with that message, and `git grep -h pat` uses
`grep`'s `-h`).

| Subcommands | Category | Example |
|---|---|---|
| status, log, show, blame, reflog, shortlog, cherry; listing branches, tags, remotes, stashes, worktrees | `read` | `git log --oneline -5`: "show the last 5 commits (one line each)" |
| diff | `compare` | `git diff --stat main..HEAD`: "summarize changes between main and HEAD" |
| grep | `search` | `git grep -n foo -- src`: "search src for `foo`" |
| ls-files, ls-tree, check-ignore, `clean -n` | `find` | `git ls-files '*.py'`: "list tracked files matching `*.py`" |
| add, commit, merge, rebase (`-x` / `--exec`: `run_code`), reset, cherry-pick, revert, stash, apply, restore and `checkout -- FILES`; creating branches and tags, config and remote changes | `edit` | `git checkout -- a.txt`: "discard changes to a.txt" |
| checkout / switch to a branch | `navigate` | `git switch main`: "switch to main" |
| pull, fetch, clone, ls-remote, `submodule update` | `fetch` | `git pull --rebase origin main`: "pull main from origin (rebasing local commits)" |
| push (also `--delete`, `--tags`, `--force`) | `send` | `git push origin main`: "push main to origin" |
| rm, clean; deleting branches, tags, remotes, stashes, worktrees | `delete` | `git rm a.txt`: "delete a.txt and stop tracking it" |
| mv, `worktree move` | `move` | `git mv a.txt docs/`: "move a.txt to docs/" |
| init, `worktree add`, format-patch | `write` | `git worktree add ../wt`: "create a worktree at ../wt" |
| rev-parse, describe, merge-base, `rev-list --count`, `branch --show-current`, `config KEY`, `remote get-url` | `print` | `git rev-parse --short HEAD`: "print the short hash of the current commit" |
| bisect, `merge-base --is-ancestor`, `apply --check`, `worktree prune`, gc; `push` / `pull` / `fetch` with `--dry-run` | `other` | `git bisect bad`: "mark the current commit as bad" |
| plumbing that writes objects and prints their hash: hash-object, write-tree, commit-tree, `merge-tree --write-tree`, `stash create` | `print` | `git merge-tree --write-tree main topic`: "merge main and topic in memory and print the resulting tree" |
| plumbing that changes the index, refs or sparse checkout: update-index, update-ref, read-tree, `bundle unbundle`, sparse-checkout `set` / `add` / `init` / `disable` / `reapply` | `edit` (`update-ref -d`: `delete`) | `git update-index --assume-unchanged a.cfg`: "mark a.cfg as assumed unchanged" |
| `bundle create` | `archive` | `git bundle create ../r.bundle --all`: "pack all refs into the bundle ../r.bundle" |
| `bundle verify`, `show-ref --verify -q` / `--exists`, fsck, `merge-tree --quiet`, `read-tree -n`; `bundle list-heads`, show-ref, `sparse-checkout list` are `read` | `other` | `git fsck`: "check the integrity of the repository" |

The objects the plumbing commands store are no change anyone sees (no ref moves), so they
are `print`; `fsck --lost-found` writes the dangling objects into `.git/lost-found`
(`write`).

Whether an operand is a revision or a path is something git decides by looking into the
repository; shlens goes by its shape (`main..HEAD`, `HEAD~2`, `origin/x`, a hash, `v1.2`
are revisions; `./x`, `x/`, `a.txt`, globs are paths) and by position (revisions come
first, everything after `--` is a path). A word that could be either (`main`, `src`) is
named in the phrase but never becomes a target. Targets are only what is certain: the
files `add`, `diff -- PATHS`, `log -- PATHS`, `blame` (`--contents`, `--ignore-revs-file`,
`-S`), `grep -f`, `ls-files -X`, `apply`, `commit` (`-F`, `-t`), `tag -F`, `merge -F`,
`diff`/`log`/`show -O`, `archive --add-file`, `format-patch` (`--description-file`,
`--signature-file`), `bisect replay` and `--pathspec-from-file` read; the files
`checkout -- FILES`, `restore`, `diff`/`log`/`show --output`, `archive -o` and
`init`/`clone --separate-git-dir` write; the bundle file of `bundle` (written by
`create`, read otherwise); the files `hash-object`, `update-index FILE` and `commit-tree -F`
read; what `rm` deletes, what `mv` moves, the folder `clone` and `worktree add` create
(and `worktree remove` deletes), the untracked entries `clean` deletes (as `matching` with
the condition `untracked`), and the URL of a remote given as one.

## gh

`gh` (the GitHub CLI) is described per subcommand, with the complete option table (both
value options and switches) of each from
`gh <command> <subcommand> --help` (gh 2.97.0); an unknown command, subcommand (`gh
codespace`, `gh project`, an extension), unknown option, missing value, invalid boolean, or
dynamic/splittable option word stays unknown. Options are read the way gh (pflag) reads
them: a value option takes the next word whatever it is (`--body --help` is a body),
`-L5`, `-L=5`, `--limit=5` and clusters (`-sd`) work, and switches take pflag's booleans
(`--draft=false`, `=0`, `=F` turn them off). `--help`, or `-h` where the subcommand has
no `-h` of its own, shows help and changes nothing. The repository of `-R/--repo` (also before the subcommand:
`gh pr -R o/r view 12`), of `GH_REPO` or of a URL argument
(`https://github.com/o/r/pull/12`) is named in the phrase ("in o/r"). `--json`, `--jq` and
`--template` are noted.

| Subcommands | Category | Example |
|---|---|---|
| reading from GitHub: `pr view/list/checks/diff/status`, `run list/view/watch`, `issue view/list/status`, `release view/list`, `repo view/list/read-file/read-dir`, `api` with GET, a GraphQL query, `search`, `workflow list/view`, `secret/variable list`, `variable get`, `secret set --no-store`, `label list`, `gist list/view`, `cache list`, `status` | `fetch` | `gh run view 123 --log-failed`: "show the failed log of run 123" |
| downloading: `pr checkout`, `release download`, `run download`, `repo clone`, `gist clone`, `repo read-file -o`, `repo sync` without a repository (updates the local one), `extension install/upgrade` | `fetch` | `gh release download v1.2 -p '*.whl' -D dist`: "download the assets matching `*.whl` of release v1.2 into dist" |
| changing something there: `pr create/merge/comment/review/edit/close/reopen/ready/update-branch/revert/lock`, `run rerun/cancel/delete`, `issue create/comment/close/reopen/edit/delete/transfer/develop/pin/lock`, `release create/upload/edit/delete/delete-asset`, `repo create/fork/edit/archive/delete/rename`, `repo sync owner/fork`, `repo deploy-key add/delete`, `api` with another method or a GraphQL mutation, `workflow run/enable/disable`, `secret/variable set/delete`, `label create/edit/delete/clone`, `gist create/edit/rename/delete`, `cache delete` | `send` | `gh pr merge 12 --squash`: "merge pull request 12 (squash)" |
| `--web`, `browse`, `extension browse`; `pr create --dry-run`, `extension upgrade --dry-run`; `auth login/logout/refresh/switch` | `other` | `gh pr view 12 --web`: "open pull request 12 in the browser" |
| `auth status`, `auth token`, `browse -n`, `repo set-default -v`, `extension list`, `--version`, help | `print` | `gh auth token`: "print the GitHub token" |
| `repo set-default`, `auth setup-git` (local git settings) | `edit` | `gh repo set-default o/r`: "set o/r as the default repository" |
| `extension remove` | `delete` | `gh extension remove dash`: "remove the gh extension dash" |
| `extension create` | `write` | `gh extension create tool`: "create the gh extension tool" |

Reading from GitHub and downloading from it is `fetch`, like `curl URL` and `git pull`;
changing something there is `send`, like `curl -X POST` and `git push`. The phrase says
what ("show", "list", "download" or "merge", "delete", "publish"). `gh api` names the
method (`GET`, `POST` once fields `-f/-F` or `--input` are given, or `-X`) and the
endpoint as written (`{owner}/{repo}` placeholders stay); it is `fetch` only with GET or
HEAD (a method from a variable is `send`). `gh api graphql` is "query" (`fetch`) only
when the text of the last `query` field is known and never says `mutation`; a mutation is
named, and a text from a file, stdin or a variable is just a request (both `send`).
Targets are only what is certain: the files gh reads (`--body-file`, `-F` of
`pr`/`issue` subcommands, `--notes-file`, release assets, `gh api --input` and
`-F key=@file` (also of `workflow run`; `-f` sends `@file` as text), `secret set -f`,
`gist edit ID FILE`, `repo create --source`, `gist create` files; `-` is
stdin) and writes (`release download -D/-O`, `run download -D`, `repo read-file -o`, the
folder `repo clone` and `gist clone` create), and the URL of `repo clone URL`.

## System

Read-only system information is described by what the options select, with the option
tables of each tool's `--help`; options or combinations that aren't understood leave the
command unknown. `--help` and `--version` (in each tool's spelling: `-h` is help for
`ss`, but human-readable sizes for `df` and `free`) are `print`.

| Tools | Category | Example |
|---|---|---|
| `ss`, `netstat`, `lsof`, `ps`, `pgrep`, `lsblk`; `systemctl list-*`, `tmux ls` | `find` | `ss -tlnp`: "list the listening TCP sockets (with processes)", `pgrep -f NAME`: "find processes whose command line matches `NAME`", `lsof -ti :3000`: "list the IDs of the processes using port 3000" |
| `uptime`, `free`, `df`, `top`, `lscpu`, `ip` (show), `netstat -r/-i/-s`, `journalctl`, `systemctl status/show/cat/is-*`, `tmux capture-pane -p` | `read` | `df -h /srv`: "show the free disk space of /srv", `journalctl -u app -n 50`: "show the last 50 log entries of the unit `app`" |
| `nproc`, `uname`, `uptime -s`, `systemctl get-default`, `tmux display -p` | `print` | `uname -r`: "print the kernel release" |
| `dig`, `host`, `nslookup`, `ping` | `fetch` | `dig +short example.com MX`: "look up the MX records of example.com" |
| `pkill`, `killall`, `ss -K`; `systemctl start/stop/restart/reload/enable/disable/mask/kill/daemon-reload/reboot/poweroff`; `ip … add/del/set/flush`; `tmux kill-session/kill-server/kill-window/kill-pane/has-session/attach` | `other` | `pkill -9 -f server`: "kill processes whose command line matches `server`", `systemctl enable --now app`: "enable and start the service `app`" |
| `tmux new-session` / `new-window` with a command, `tmux send-keys` | `run_code` | `tmux send-keys -t web 'npm test' Enter`: "send `npm test` and Enter to the tmux pane `web`" |
| `journalctl --vacuum-*` | `delete` | `journalctl --vacuum-time=2d`: "delete journal files older than `2d`" |

A signal that doesn't stop a process is named (`pkill -HUP nginx`: "send the signal `HUP`
to processes whose name matches `nginx`"). `systemctl --user` names the user service,
`-H HOST` adds "on HOST", `--dry-run` is "show what `systemctl reboot` would do".
Commands `ip netns exec`, `ip -batch`, `tmux -c`, `tmux run-shell`, a tmux format with a
command in it (`tmux list-panes -F '#(cmd)'`) and several tmux
commands joined with `\;` run other commands and stay unknown. The command a tmux pane
runs and the keys sent to it are quoted, not parsed: their paths are no targets. Targets
are the files `ss -F` reads and `ss -D` writes, `journalctl --file`/`-D`, `pgrep`/`pkill
-F` and `tmux -f`; the paths of `df`, `lsof` and `tmux new -c` are named, not read.

## docker

`docker` and `podman` are described per subcommand, with the options of each from
`<tool> <command> --help` of the tool that was typed (Docker 28.5, Podman 5.7, Compose 2.40;
`podman rm -t 5 web` waits 5 seconds, `docker rm` has no `-t`); the group forms (`docker
container ls`, `docker image rm`, `docker buildx build`) are the same as the short ones.
Every option must be in the table: an unknown one may take a value, so the operands can't
be told and the command stays unknown. Options are read as the tools read them (`-fv`,
`-n5`, `-n=5`, `--tail=5`, `--force=false`, `--` before operands, options after operands
except for `run`, `create`, `exec` and `top`); a value missing at the end leaves the
command unknown. Global options go before the subcommand (podman's storage and logging
options also after it). `--help`, or `-h` where the subcommand has no `-h` of its own
(`docker run -h NAME` sets the host name), shows help. An unknown subcommand stays
unknown, and so do podman's options that pick containers by a file, a filter or
`--latest`, options that run another program, and `podman compose` / `podman-compose`
(whose options depend on the provider). podman's `--all` ("delete all containers") and
its `-f` of `rmi`, `volume rm` and `network rm` (which deletes the containers that use
them) are in the phrase.

| Subcommands | Category | Example |
|---|---|---|
| `ps`, `images`, `top`, `network ls`, `volume ls`, `context ls`; compose `ps`, `ls`, `images`, `top`, `config --services` | `find` | `docker ps -a`: "list all containers" |
| `logs`, `inspect`, `stats`, `info`, `system df`, `port`, `diff`, `history`, `events`; compose `logs`, `config`, `port`, `events` | `read` | `docker logs --tail 50 web`: "show the last 50 log lines of the container `web`" |
| `run`, `exec`; compose `up`, `run`, `exec` | `run_code` | `docker exec web cat /etc/hosts`: "run `cat /etc/hosts` in the container `web`" |
| `start`, `stop`, `restart`, `kill`, `pause`, `create`, `tag`, `rename`, `commit`, `build`, `login`, `network`/`volume create`, `network connect`; compose `start`, `stop`, `restart`, `kill`, `build`, `create`, `--dry-run` | `other` | `docker build -t app .`: "build the image `app` from the current folder" |
| `rm`, `rmi`, `network`/`volume rm`, `system`/`image`/`container`/`network`/`volume`/`builder prune`; compose `down`, `rm` | `delete` | `docker system prune -af`: "delete unused Docker data (stopped containers, unused networks, unused images, build cache)" |
| `pull`, `search`, `manifest inspect`, `buildx imagetools inspect`; compose `pull` | `fetch` | `docker pull nginx:1.27`: "pull the image `nginx:1.27`" |
| `push`, `build --push`; compose `push`, `build --push` | `send` | `docker push registry.example.com/app:1`: "push the image `registry.example.com/app:1`" |
| `cp`, compose `cp` and `config -o` | `write` | `docker cp web:/etc/app.conf .`: "copy /etc/app.conf from the container `web` to the current folder" |
| `save`, `load`, `export` | `archive` | `docker save -o app.tar app:1`: "save the image `app:1` to app.tar" |

The command a container runs (`docker run IMAGE CMD…`, `docker exec C CMD…`, `compose
run`/`exec`) is quoted in one step, not parsed: its paths are inside the container and
never targets. Options of `run`, `create` and `exec` end at the image or container (`docker
run alpine ls --help` runs `ls --help`); a variable or expansion where an option could
stand (`docker run $OPTS …`) leaves the command unknown. Options that open the host are
named: `--privileged`, `--pid` / `--ipc` / `--uts` / `--userns=host`, `--device`, `--cap-add`
and a `--security-opt` that turns a protection off. Targets are the files of this machine: the build
context, `-f Dockerfile`, `--secret src=…`, `--ssh id=…`, `--build-context name=…` and
`--cache-from type=local,src=…` (`-o DIR`, `--cache-to type=local,dest=…`, `--iidfile` and
`--metadata-file` are written; a URL context is a `url`), the host side of bind mounts (`-v ./src:/src`, `--mount
type=bind,source=…`; read, and written unless read-only; named volumes are no files, and
with `-H` / `--context` or `DOCKER_HOST` the paths are the daemon's, so none), `--env-file`,
`--label-file`, `--cidfile`, a `< file` passed on with `exec -i`, the local side of `docker
cp` (read when copying into the container, written when copying out), `save -o`, `load
-i`, and Compose's `-f` and `--env-file`. Compose (`docker compose`, `docker-compose`)
names the services ("restart the service `web`"; without names "the services").

## ssh and scp

`ssh host CMD…` joins its command words with blanks, and the shell on the host parses the
text again: shlens does the same and describes the result as a flow on the host, one step
per command, under the `ssh` step ("run on `web1`:"). Every step there carries a wrapper
named `ssh` (its `args`: ssh's options and the destination; its `note`: "on `web1`"), so
its phrase and short form say where it runs ("delete cache (with everything inside), on
`web1`"). The steps there keep their own categories; the `ssh` step is `fetch` when every
step there is known and only reads (`read`, `search`, `find`, `transform`, `query`,
`compare`, `print`, `navigate`, no file written) and nothing of this machine is sent
(no input, no forwarding) or written (`-E` log), else `send`. Local files of ssh are
targets: the keys (`-i`, `-o IdentityFile`) and the configuration (`-F`) are read, the
log (`-E`) is written.

| Command | Category | Example |
|---|---|---|
| `ssh host 'CMD'`, `ssh host CMD ARG…` | `send` / `fetch` | `ssh web1 'cd /srv/app && rm -rf cache'`: "run on `web1`:", then "go to /srv/app, on `web1`" and "delete cache (with everything inside), on `web1`" |
| `ssh host "… $UNKNOWN …"`, `ssh host ls *.log` | `send` | "run `rm -rf $DIR/cache` on `web1`": what the local shell expands is not known, so neither is the text there |
| `ssh host 'bash -s' <<EOF`, `ssh host <<EOF`, `ssh host python3 - <<EOF` | `send` / `fetch` | the heredoc is code there (the program of the shell or interpreter, or of the login shell without a command) |
| `ssh host < script.sh`, `… \| ssh host` | `send` | "run the commands in script.sh on `web1`", "run shell code from the input on `web1`" |
| `ssh host` | `send` | "open a shell on `web1`" |
| `ssh -N -L 8080:localhost:80 host`, `-R`, `-D` | `send` | "forward local port 8080 to `localhost:80` via `web1`", "open a SOCKS proxy on local port 1080 via `web1`" |
| `ssh -G host`, `ssh -V`, `ssh -Q what` | `print` | "print the ssh configuration for `web1`" |
| `scp FILE… host:DIR` | `send` | "upload app.tar.gz to `deploy@build-host:/srv/releases/`" |
| `scp host:FILE DIR` | `fetch` | "download `web1:/var/log/app.log` to logs/" |
| `scp a:FILE b:DIR`; only local operands | `send`; `write` | "copy `a:/x` to `b:/y`"; "copy a.txt to b.txt" |

What runs where:

- The local shell expands first: in `ssh web1 "rm -rf $DIR/cache"` and `ssh web1 rm $DIR`,
  `$DIR` is the local variable (its known value is used), in `ssh web1 'rm -rf $DIR'` the
  remote one (not known: the flow there starts without values, and what it sets stays
  there). An unquoted glob, `~` or brace list (`/srv/{a,b}`, `{1..3}`), `$(…)`, an
  unknown value, `$'…'` next to other text, or a known value holding a `~` (bash expanded it when it was
  assigned) make the text unknown: the command is quoted in one step, not parsed, and the
  flow is incomplete. So do
  words a runner adds at runtime (`xargs ssh host …`, `find -exec ssh host cat {} \;`):
  then ssh is unknown. The local quotes are gone there: `ssh web1
  rm -rf "a b"` deletes `a` and `b`.
- Redirects and pipes of the `ssh` command are local (`> out.txt` is written here,
  `< local.txt` read here); the steps there get what ssh sends as their input (`-n` and
  `-f` send none; the last redirect of stdin counts) and no local files.
- Paths there are no files of this machine: `files()` leaves out every step with the `ssh`
  wrapper, their paths are not resolved against the local working directory (the flow
  there starts in an unknown folder, the home folder there, and follows its own `cd`), and
  the graph links files only between steps on the same machine.
- Options follow `man ssh` (OpenSSH 10.2), before and after the destination, up to the
  first word that is none (or `--`; after `--` and the destination ssh reads no more
  options: `ssh -G -- web1 -p 2222` keeps port 22). Of an `-o` keyword given twice the
  first value counts; `-n`, `-f` and `-N` count whatever came before (as `ssh -G`
  shows). An unknown option, a missing value, a word before the command that is only
  known at runtime or may be several words or an option (`ssh $OPTS host`,
  `ssh "$HOST" …`, a glob, a brace list), `-s` (subsystem), `-O`, `-W`, `-w`, `-I`
  (a PKCS#11 library), `-N` with a command (which doesn't run), `-f` without one or `-N`
  after another session type (errors), and the `-o` keywords that run a program or load a
  library here or run a command there (`ProxyCommand`, `LocalCommand`,
  `PermitLocalCommand`, `KnownHostsCommand`, `XAuthLocation`, `PKCS11Provider`,
  `SecurityKeyProvider`, `RemoteCommand`) or read more options (`Include`) leave the
  command unknown.
- `sshpass -p … ssh …` is a wrapper; a further hop (`ssh bastion ssh web1 '…'`) is
  parsed again, its steps run on the last host. Each hop parses the rest of the line
  again: past 64 KiB of such text in one command, the command is quoted, not parsed.
- `scp` operands are remote as scp reads them: `[user@]host:[path]` (a colon before any
  slash, `[…]` around an IPv6 address) or `scp://…`. Local sources, keys (`-i`) and the
  configuration (`-F`) are read, a local target is written; a dynamic operand (local or
  remote is not known), a brace list, `$'…'`, a glob as the target or in an option,
  operands added by `xargs`, and `-S` and `-D` (another program) leave scp unknown. `ssh-keygen`, `ssh-add` and `ssh-copy-id` are not described.

## rsync

Operands are remote as rsync reads them: `rsync://…`, or a colon before any slash
(`host:path` over a remote shell, `host::module` from a daemon; `./a:b` is local).
Remote paths are no files of this machine. Local sources and the files options read
(`--files-from`, `--exclude-from`, `--include-from`, `--password-file`, `--early-input`,
`--filter='merge FILE'`, the keys and configuration of `-e ssh …`) are read; a local
destination, `--log-file` and `--write-batch` (FILE and FILE.sh) are written; with a local
destination, absolute `--backup-dir`, `--temp-dir` and `--partial-dir` are written and
absolute `--compare-dest`, `--copy-dest` and `--link-dest` read.

| Command | Category | Example |
|---|---|---|
| `rsync SRC… host:DIR` | `send` | `rsync -a src/ web1:/srv/app/`: "upload src/ to `web1:/srv/app/` (with everything inside)" |
| `rsync host:SRC DIR` | `fetch` (`send` with `--rsync-path` or `--remove-source-files`) | "download `web1:/var/log/app/` to logs/ (with everything inside)" |
| `rsync SRC… DIR` | `write` | "copy src/ to backup/ (with everything inside)" |
| `--delete` (and `--del`, `--delete-*`) into a local folder | `delete` | "copy src/ to backup/ (with everything inside), deleting the files in backup/ that are not in the source": the entries of backup/ "not in the source" are a `matching` target (`deleted_matching`) |
| `--remove-source-files` from local sources | `move` | "move out/ to `web1:/srv/inbox/` (with everything inside)": the sources are deleted |
| `-n` / `--dry-run` | `other`; `fetch` with a remote (`send` with `--rsync-path`) | "show what `rsync -an --delete src/ backup/` would do" |
| one source, or `--list-only` | `find`; `fetch` for a remote | `rsync web1:/srv/`: "list `web1:/srv/`" |

- The option table follows `rsync --help` and `man rsync` (3.5.2) with the hidden aliases
  rsync accepts (`--del`, `--remove-sent-files`, `--log-format`, the `--no-OPTION` forms
  it has); there are no abbreviations. Options may follow operands; `--` ends them.
- `-e` / `--rsh` and `RSYNC_RSH` must be `ssh` with options the ssh handler knows to change
  nothing about what runs where (no `ProxyCommand`, forwards or command of its own);
  `--rsync-path` runs a command on the other machine and is named in the phrase.
- Unknown: an unknown option, a missing value, `-M` (an option for the other side only),
  `--only-write-batch`, `--read-batch`, daemon and server options, `RSYNC_CONNECT_PROG`, a
  dynamic operand (local or remote is not known), a brace list, `$'…'`, a glob as the
  destination (also a single glob without `--list-only`: `rsync dir/*` copies one match
  into another) or as an option value of its own word, a tab or line break in `-e`,
  a relative `--partial-dir` with `..`, operands added by `xargs`, sources
  on both sides or from two hosts, both sides remote, and what a step can't say: relative
  `--backup-dir`, `--temp-dir` and `--*-dest` with a local destination, files written
  besides a local `--delete` (`--log-file`), files read besides `--remove-source-files`.

## Media

| Tools | Category | Example |
|---|---|---|
| `ffmpeg` | `write`; `send` with a URL output; `other` for `-f null`; `read` without an output | `ffmpeg -i in.mp4 out.webm`: "convert in.mp4 to out.webm", `ffmpeg -ss 5 -i in.mp4 -frames:v 1 f.png`: "extract a frame of in.mp4 at `5` to f.png" |
| `ffprobe`, `identify` / `magick identify`, `magick … info:` | `read`; `write` for `ffprobe -o` | `ffprobe -show_streams in.mp4`: "show the media information of in.mp4" |
| `magick` / `convert`, `montage` | `write` | `magick in.png -resize 50% out.png`: "convert in.png to out.png (resize `50%`)" |
| `mogrify` | `edit` (in place); `write` with `-path` / `-format` | `mogrify -resize 50% a.png`: "change a.png in place (resize `50%`)" |
| `pdfinfo` | `read` | `pdfinfo a.pdf`: "show the information of a.pdf" |
| `pdftotext` | `write` (`read` with the output `-`) | `pdftotext -f 2 -l 3 a.pdf out.txt`: "extract the text of a.pdf to out.txt (pages 2 to 3)" |
| `pdftoppm` | `write` | `pdftoppm -png -singlefile a.pdf p`: "render page 1 of a.pdf to p.png" |

ffmpeg's inputs are the values of `-i` (a device or generated source after `-f lavfi`,
`-f x11grab`, … is no file; `-` is stdin) and its outputs the words that are no option or
value; every option takes a value except ffmpeg's switches (`-y`, `-an`, `-shortest`,
`-hide_banner`, `-noX`, …). Side outputs (`-vstats_file`, `-print_graphs_file`, `-sdp_file`,
`-dump_attachment`, `-hls_segment_filename`, `-progress` to a file, `FFREPORT=file=F`,
`ffprobe -o`) are tracked as written, and so are the files filters name (`-vf
metadata=print:file=F`, `psnr=stats_file=F`, `libvmaf=log_path=F`; `subtitles=F`,
`movie=F` are read), while
unpredictable file writers (`-report`, `-vstats`, `-pass`, `-passlogfile`, `-f tee`),
a filter only known at runtime, one that loads code (`ladspa`, `frei0r`) or has an option
that looks like a file and isn't in the table,
missing or splittable option values, and dynamic option words stay unknown. ImageMagick options take as many values as `magick -help`
lists (per tool: `montage` and `identify` have tables of their own); an option not in the
table, a missing value, `@file` arg lists, an image that is a command (`'|cmd'`, `msl:`),
or a splittable output image leaves the command unknown. The last image is the output, the others are inputs;
`-write FILE` writes another one. Pseudo-images (`xc:white`, `label:Hi`, `info:`) are no
files, `png:out.png` names out.png and `in.gif[0]` names in.gif.

The poppler tools (`pdfinfo`, `pdftotext`, `pdftoppm`) take whole-word options from their
`-h` (`-f 2`, not `-f2`). Without an output `pdftotext` writes the file next to the PDF
(`a.pdf` → `a.txt`, `.html` with `-htmlmeta` / `-bbox`, `.tsv` with `-tsv`): a target only
when the name ends in `.pdf`. `pdftoppm -singlefile` writes `PREFIX.png` (or the extension
of the format); other pages are numbered by the tool: no targets.

## Browser

`playwright-cli` (`@playwright/cli`, browser automation from the terminal) is described
per command, with the options and argument counts of its `help.json` (`playwright-cli
--help <command>`). Options are read the way its parser (minimist) reads them: anywhere
on the line, `--x v` and `--x=v`, a boolean takes a following `true` / `false`, `--no-x`
turns it off, everything after `--` is an argument; the session (`-s=NAME`, `--session
NAME`) is named ("…, in the browser session `admin`"). An unknown command or option, or
a wrong number of arguments, leaves the command unknown.

| Commands | Category | Example |
|---|---|---|
| `open URL`, `goto`, `tab-new URL`, `reload`, `go-back`, `go-forward`, `install-browser` | `fetch` | `playwright-cli goto https://example.com`: "go to https://example.com" |
| `snapshot`, `console`, `requests`, `request`, `tab-list`, `list`, cookie and storage `-list` / `-get`, `route-list` | `read` | `playwright-cli console error`: "show the console messages of the page (level `error` and above)" |
| `find` | `search` | `playwright-cli find 'Sign in'`: "search the page for `Sign in`" |
| `screenshot`, `pdf`, `state-save`, `video-start FILE`; anything with `--filename` that saves (`snapshot`, `find`, `eval`, `request`) | `write` | `playwright-cli screenshot --filename shot.png`: "save a screenshot of the page to shot.png" |
| `eval`, `run-code` | `run_code` | `playwright-cli eval 'document.title'`: "run JavaScript in the page: `document.title`" |
| `click`, `dblclick`, `press Enter` (also in a combination like `Control+Enter`, or a key from a variable), `keydown` / `keyup` of Enter, `type` / `fill` with `--submit`, `drag`, `drop`, `upload`, `mousedown`, `mouseup`, `dialog-accept`, `webmcp-call` | `send` | `playwright-cli click e12`: "click the element `e12` in the browser" |
| `cookie-delete`, `cookie-clear`, storage `-delete` / `-clear`, `delete-data` | `delete` | `playwright-cli cookie-clear`: "delete all cookies" |
| `fill`, `type` without `--submit`, `press` / `keydown` / `keyup` of other keys, `select`, `check`, `uncheck`, `hover`, `mousemove`, `mousewheel`, `dialog-dismiss`; `open` (no URL), `close`, `close-all`, `kill-all`, `resize`, `tab-select`, `tab-close`, `state-load`, `cookie-set`, storage `-set`, `route`, emulation (`set-*`, `clear-*`) | `other` | `playwright-cli resize 1280 720`: "resize the browser window to 1280×720" |

Page interactions are classified by what they conventionally do, the way a GET is `fetch`
and a POST is `send`: a click, Enter, typing with `--submit`, an upload, a drag or
accepting a dialog triggers or confirms something on the site (`send`); filling a field,
selecting, checking, hovering, other keys or dismissing a dialog only change the page in
front of you (`other`). What can't be placed (`mousedown`, `mouseup`) is `send`. With a
session the phrase says where: "click the element `e12` in the browser session `admin`".

The code of `eval` and `run-code` is quoted, not parsed (`run-code --filename F` reads F). Targets are the files of this
machine: `--filename` (written; read by `run-code`), the files `upload` and `drop --path`
send, `state-load` reads, `state-save` and `video-start` write, `open --config` (read)
and `--profile` (read and written), `route --body-file`. A screenshot or PDF without
`--filename` goes to a file the tool names: no target.

## xan

`xan` (the CSV toolkit) is described per subcommand, with the options and usage lines of
`xan <command> --help` (0.61.0): options anywhere, no abbreviations, the first usage line
that fits the operands decides which one is a table. An option or subcommand not in them,
a glob or brace list (also as an option's value) whose extra words would fit another slot
or usage line, operands added by `xargs` and an expression only known at runtime leave it
unknown.

| Subcommands | Category | Example |
|---|---|---|
| tables to stdout (`sort`, `search`, `select`, `view`, `stats`, …) | `query`; `write` with `-o` | `xan sort -s age people.csv -o sorted.csv`: "sort rows of people.csv by `age`, save to sorted.csv" |
| `split`, `partition`, `parallel map` | `write` (the folder, or the files next to each input) | `xan partition country people.csv`: "split people.csv into one file per `country` value in the current folder" |
| `fmt -i` | `edit` | "change the CSV format of people.csv in place" |
| `run`, `-f` expression files, `-P` / `-H` / `--run` preprocessing of `cat` and `parallel` | `run_code` | `xan run 'search -s name ann \| count' people.csv`: "run the xan pipeline `search -s name ann \| count` on people.csv" |

Tables are read from the operands (stdin without one, or `-`), and so are the files of
`--paths`, `--patterns`, `-x`, `--stoplist`, `-V`, `--nodes`, `--docs`, `--run`; a
`--glob` pattern is a glob input. Expressions (`map`, `filter`, `agg`, `groupby`, `select
-e`, `dedup -C`, …) that call `cmd` or `shell` are `run_code` ("(runs commands)"),
`write`, `copy` or `move` make them `write` ("(writes files)"), `read`, `read_csv`,
`read_json` add "(reads files)". `compgen`, `heatmap --green-hills` and `spark debate`
are not described.

## Modern tools

The modern replacements of the classic tools are described like their classic
counterparts ("find `.rs` files under src", "show src/main.rs"), so a reader doesn't have
to know the tool. Their option tables follow each tool's `--help` and its hidden options,
checked against the binary (every option run as `TOOL OPT=v --zzprobe`: clap fails while
reading the arguments, before the tool does anything). They are read as clap reads them:
options anywhere, exact long names, clusters, `-n5` / `-n=5`, `--`; a value of its own
word that starts with `-`, an option not in the table, an unquoted glob or brace list where
an extra word would change the meaning (the pattern of `fd`, an option's value), and a
configuration a prefix assignment or `env` points the tool to when it can add options or
commands, leave the command unknown.

| Tool | Category | Example |
|---|---|---|
| `fd` / `fdfind` (10.5.2) | `find` (with `-x` / `-X` as `find -exec`: the commands are steps of their own); `run_code` with `-x` / `-X` commands shlens can't follow | `fd -e rs . src`: "find `.rs` files under src"; `fd -e tmp -x rm`: "find `.tmp` files under the current folder", then "delete each found file" |
| `eza` (0.23.5), `exa` (0.10.1, its own table), `lsd` (1.2.0) | `find`; `transform` for `eza --code` | `eza -la src`: "list src (with details, including hidden files)"; `eza -T -L 2`: "show the folder tree of the current folder (2 levels deep)" |
| `bat` / `batcat` (0.27) | `read`; `run_code` with a `--pager` that runs (paging `always`, or `auto` on a terminal); `write` / `delete` for `bat cache --build` / `--clear` and `--generate-config-file` | `bat -r 30:40 src/main.rs`: "show lines 30–40 of src/main.rs" |
| `dust` (1.2.8), `dua` (3.2.0) | `find`; `delete` for `dua interactive` / `clean` (the view can delete what it shows: everything inside the folders) | `dust -d 2 target`: "show the disk usage of target (2 levels deep)" |
| `duf` (0.9.1, Go flags: they end at the first operand) | `read` | "show the free disk space of all file systems" |
| `procs` (0.14.12) | `find`; `write` for `--gen-completion` (a file in the current folder) | `procs -o zsh bash`: "list the processes matching `zsh` or `bash`" |
| `tokei` (15.0.0) | `transform` | `tokei -f src`: "count the lines of code in src (per file)" |
| `sd` (1.0.0) | `edit` with files (it edits them in place), `transform` on the input or with `-p` | `sd foo bar src/main.rs`: "replace `foo` with `bar` in src/main.rs" |
| `choose` (1.3.7) | `transform` | `choose -f , 1 3`: "extract fields `1` and `3` (counting from 0, split on `,`)" |
| `jaq` (3.2.0, its own parser) | `query`; `edit` with `-i`; `write` with `-o` | `jaq .name data.json`: "query JSON in data.json: `.name`" |
| `hexyl` (0.17.0) | `read` | `hexyl -n 64 app.bin`: "dump the first 64 bytes of app.bin" |
| `delta` (git-delta 0.23.0) | `read` (a diff from the input), `compare` (two files); `run_code` with a `--pager` that runs | `git diff \| delta -s`: "show the diff (side by side)" |
| `difft` (0.72.0) | `compare` | `difft old.rs new.rs`: "compare old.rs and new.rs" |
| `rga` (ripgrep-all 0.10.10) | as ripgrep (`search`, …) | `rga invoice docs`: "search docs for `invoice`, also inside documents and archives" |
| `ast-grep` / `sg` (0.51.4) | `search`; `edit` with `-r … -U` or `-i`; `scan`: `other`, `edit` with `-U` / `-i`; `test`: `other`, `write` with `-U` / `-i`; `new`: `write`; `run_code` with `--custom-languages allow` / `trust` | `ast-grep -p 'foo($A)' -r 'bar($A)' -U src`: "rewrite the code pattern `foo($A)` to `bar($A)` in src" |
| `xh` / `xhs` (0.26.3) | `fetch` for GET and HEAD without a body and with `-I`; `send` otherwise; `print` with `--offline`, `--curl` | `xh -I api.example.com/users name=ann`: "send a POST request to api.example.com/users" |
| `hyperfine` (1.19.0) | `run_code` (each command and hook a step of its own) | `hyperfine -p 'make clean' make`: "benchmark `make`, running `make clean` before each run", then "run `make clean`", "run `make`" |
| `watchexec` (2.9.1) | `run_code` (its command a step of its own) | `watchexec -w src -e rs cargo test`: "run `cargo test` each time a `.rs` file under src changes", then "run the tests" |
| `just` (1.59.0) | `run_code` (recipes, `-c`, `--choose`, `--evaluate`, which runs the backticks); `print` / `read` for `--list`, `--summary`, `--show`, `--dump`, `--variables`; `edit` for `--fmt` and `--edit`, `write` for `--init`; `other` for `-n` and `--fmt --check` | `just test`: "run the recipe `test` of the justfile" |
| `zoxide` (0.9.7), `z` / `zi` | `navigate` (`z`, `zi`: later commands run in a folder not known); `find` (`query`); `write` (`add`, `remove`, `import`, `edit`: the database); `print` (`init`) | `z proj`: "go to the folder zoxide finds for `proj`"; `z ..`: "go to .." |
| `trash` / `trash-put`, `rip` | `delete` (the files moved to the trash); `rip -d`: `delete`; `rip -u`: `write` | `trash old.log`: "move old.log to the trash" |
| `ouch` (0.8.3) | `archive`; `delete` with `decompress -r` (the archive) | `ouch c src out.zip`: "pack src into out.zip"; `ouch d a.zip`: "unpack a.zip into the current folder" |
| `fzf` (0.67.0) | `find` / `transform`; `run_code` with `--preview`, `--info-command`, or command-running `--bind` actions (`execute`, `become`, `reload`, `transform*`, …); `--history` is read and written; `FZF_DEFAULT_OPTS*`, `FZF_DEFAULT_COMMAND`, `SHELL` and `--listen` stay unknown | `fzf --multi --preview 'bat {}'`: "fuzzy-find files under the current folder interactively (multi-select), previewing with `bat {}`" |
| `typos` (from its source) | `other`; `edit` with `-w` / `--write-changes`; `write` with `--dump-config FILE` | `typos -w src`: "fix typos in src" |
| `taplo` (from its source) | `fmt`: `edit` (`--check`: `other`, `-`: `transform`); `lint` / `check`: `other`; `get`: `query` | `taplo fmt Cargo.toml`: "format TOML in Cargo.toml" |
| `dprint` (from its source; `--plugins` stays unknown) | `fmt`: `edit` (`--stdin`: `transform`); `check`: `other`; `init`: `write`; `output-*`: `print` | `dprint fmt`: "format the current folder with `dprint`" |
| `git-cliff` (from its source) | `print`; `write` with `-o` / `--init`; `edit` with `-p` / `--prepend` | `git-cliff -o CHANGELOG.md`: "generate a changelog and write it to CHANGELOG.md" |
| `htmlq` (from its source) | `query`; `write` with `-o` | `htmlq -f index.html 'a'`: "query HTML in index.html: `a`" |
| `tldr` (tealdeer & tlrc, from their source) | `read`; `fetch` with `-u`; `delete` with `--clear-cache`; `search` with `-s` | `tldr rg`: "show the tldr page for `rg`" |
| `glow`, `mdcat` (from their source) | `read`; `fetch` for `glow` URLs | `glow README.md`: "render markdown from README.md" |
| `btm` (from its source) | `read` | `btm`: "monitor system resources with `btm`" |
| `sk` (skim 5.9.0, from its source) | `find` / `transform`; `run_code` with `--preview`, `-c`/`--cmd`, `-i`/`--interactive`, or command-running `--bind` actions (`execute`, `reload`, `set-cmd`, …); `--history` / `--cmd-history` read and written, `--pre-select-file` read, `--log-file` written; `SKIM_*`, `SHELL`, `--listen`, `--remote`, `--info-command`, `--with-shell` stay unknown | `ls \| sk --preview 'bat {}'`: "fuzzy-filter input interactively, previewing with `bat {}`" |
| `jless` (0.9.0, from its source) | `read` | `jless data.json`: "view JSON in data.json" |
| `xsv` (0.13.0, from its source), `qsv` (30.0.0, from its source) | `query`; `write` (`-o`, `index`, `partition`, `split`, `schema`, `dedup -D`, `join --keys-output`, `searchset --unmatched-output`, `validate --sarif`); `edit` (`qsv edit -i`); `compare` (`qsv diff`); `read` (`qsv lens`); `delete` (`qsv clean`); `fetch` (`qsv sniff`/`sample` URLs); `qsv` code/API/sidecar forms (`foreach`, `luau`, `py`, `apply`, `sqlp`, `fetch`, `describegpt`, `geocode`, `prompt`, `clipboard`, `to`, `viz`, `extsort`, `split --filter`, `frequency --stats-filter`, `stats --stats-jsonl`, `QSV_AUTOINDEX_SIZE`, …) stay unknown | `qsv select 1-3 users.csv -o subset.csv`: "select columns `1-3` from users.csv, save to subset.csv" |
| `nu` (Nushell 0.117.1, from its source) | `run_code` (`-c`/`--commands`, `-e`/`--execute`, scripts, heredocs, `--mcp`/`--lsp`/`--dap`; code recorded in `embedded` as `nushell`, not parsed as bash); `other`/`print` (`--ide-check`, `--ide-ast`, `--help`, `-v`); `--plugins` and `--plugin-config` stay unknown | `nu -c 'ls \| where size > 1mb'`: "run Nushell: `ls \| where size > 1mb`" |
| `fnm` (1.39.0, from its source) | `fetch` (`install`, `ls-remote`, `use --install-if-missing`), `edit` (`use`, `alias`, `default VER`), `delete` (`uninstall`, `unalias`), `print` (`ls`, `env`, `completions`, `current`, `default`); `fnm exec` is unwrapped as a runner | `fnm exec --using=20 node --version`: "print the node version, via fnm with Node `20`" |

The files a tool reads through options are inputs (`fd --ignore-file`, `lsd
--config-file`, `dust --config` / `-I` / `--files-from`, `dua --ignore-from` /
`--import`), the files it writes are outputs (`dua --log-file` / `--export`, `bat cache
--target`). A configuration that can name a pager or another program leaves the command
unknown (checked with a marker pager): `BAT_CONFIG_PATH`, `BAT_CONFIG_DIR`, `BAT_OPTS`,
`BAT_PAGER` and `PAGER` (bat), `PAGER` and `--load-config` (procs: `[pager] command`),
`DELTA_*`, `GIT_CONFIG*`, `BAT_PAGER`, `PAGER` and `--config` (delta: a gitconfig with
`[delta] pager`), and `HOME` / `XDG_CONFIG_HOME` for bat, delta, procs, rga and xh (where
they find their configuration); git-delta doesn't read `GIT_PAGER`. Every `DUA_*`
variable (dua) leaves it unknown too; `DFT_*` (difft) only change how a diff looks. A
pager runs for `bat --list-languages`, `--list-themes` and `--diagnostic` as for a file;
delta's `--show-*` / `--list-*` modes print without one. `VISUAL` / `EDITOR` set for `just
--edit` or `ast-grep -i` (which can open an editor) leave them unknown. Files read through
options: `jaq -f` (the filter operand is the file), `--slurpfile`, `--rawfile`, `-L`;
`choose -i`. `jaq -o` writes its output to a file.

Words `xargs` appends are read where they go (`xargs fd main`: "find files matching
`main` under each listed file"); where they would fill a slot that changes the meaning (a
pattern, the arguments of an unterminated `fd -x`, keywords of `procs` or `zoxide query`,
files of `delta`, `rip -u`), and where the `{}` of `find -exec` / `xargs -I` stands in
such a slot (a pattern, a subcommand, a recipe, the method or URL of xh), the command is
unknown; so is a word only known at runtime, or one the shell may split, where a
subcommand stands (`dua "$mode"`, `dua {i,src}`). After `--` there is no subcommand:
`dua -- interactive` measures the folder `interactive`. A `delta` whose first operand is a
subcommand of another program named `delta` (`blame`, `note`, `thread`, …) stays
unknown, and so do `delta --tui` and `--diff-args`, `difft` called as git's external diff
(seven or nine operands), and `jaq -i` without files.

rga hands every word but its own `--rga-…` options (which take a value only after `=`) to
ripgrep, read by the ripgrep handler, with `--pre rga-preproc`: its adapters run fixed
converters (pdftotext, pandoc, ffmpeg, decompressors) on the files searched, as `rg -z`
runs decompressors, so it stays a search. Adapters from a configuration file
(`--rga-config-file`, `RGA_CONFIG`) can run any program, and ripgrep's own `--pre` /
`-z` compete with rga's: unknown. `--rga-cache-path` is written.

ast-grep runs `run` when the first word is an option (`sg` is also shadow's command that
runs a command as a group: as `sg`, only the forms starting with an option are read); a rewrite (`-r`) without `-U` or
`-i` only shows the result. xh reads its standard input as the body when it is no
terminal and `-I` is not given (a POST then): without `-I` and without a redirect or
pipe, it is `send` ("send a request to example.com (a POST of the input, unless it is a
terminal)", no `details`). A first word of letters before another is the method; items
`k=v`, `k:=json` and `@file` are a body (POST), `k==v` and `Header:v` are not; files
named by items (`f@file`, `k=@file`, `Header:@file`) are read, `-o` written (with
`--offline` too: the request), `-d` without `-o` writes a file in the current folder (named
after the URL or the response: the folder is the output), a `--session` path (or bare
session name in `~/.config/xh/sessions/<host>/<name>.json`) is read and
written. A first word only known at runtime before another may be the method: unknown. `XH_CONFIG_DIR` (its config can add options) leaves
the command unknown.

hyperfine, watchexec and `just -c` run commands: they are `run_code`, name the command
text, and the commands are steps of their own (an inner flow, as for `sh -c`), unless
shlens can't know them (below). hyperfine's `--setup`, `--prepare`, `--conclude`,
`--cleanup` and `--reference` run commands too; `--export-*` and `--output` (a path with a
`/`) are written, `--input` read; `--prepare`, `--conclude` and `--output` may be given
once per command, and each is read. watchexec takes every word from the first operand on as
its command (also options), and an optional value (`-c`, `-N`, `--poll`, `--log-file`)
takes the next word when it is no option: `watchexec -c make` is an invalid `--clear`
mode, unknown. `--log-file` without a path writes a file in the current folder. just takes the words from the first argument on as recipes and their
arguments (`NAME=VALUE` before them are overrides); `--dotenv-command` runs a command, `-f`
and `--dotenv-path` are read. A dry run (`-n`) evaluates nothing (checked: no backtick or
`shell()` runs); `--evaluate` runs the backticks. `WATCHEXEC_*` and `JUST_*` variables leave the command
unknown.

What the commands are, checked with each binary:

- `fd -x CMD… \;` / `-X`: the words up to `;` (or the end) run directly, no shell, for
  each found file (`-x`) or once with all of them (`-X`); several `-x` each run. They run
  where fd runs (`-C`: its base folder). `{}` is the found path; without it fd adds the
  path at the end. The step reads as `find -exec`'s ("delete each found file") and the
  views show it per found file: what it deletes or writes are the files fd finds there
  (`deleted_matching`), the same as `find`'s. `fd -x sh -c '…' _ {}` is read as with
  find. The other placeholders (`{/}`, `{//}`, `{.}`, `{/.}`), `{{` / `}}`, `-x` with
  `-X` (fd refuses it), a word only known at runtime (its value may be a placeholder, so
  fd adds no path, or the `;` that ends the command), the found file as the program
  (`fd -x ./{}`) and a word the shell may split leave the command in fd's phrase ("… and run `convert {} {.}.png` on each").
- hyperfine: each command, `--setup`, `--reference`, `--prepare`, `--conclude` and
  `--cleanup` is code for a shell of its own (`sh -c`: `echo $0` prints `sh`; a `cd` in
  `--prepare` doesn't reach the command), in the order hyperfine runs them; `-S` naming
  `sh`, `bash`, `dash` or `zsh` (a name or a path) reads alike; another shell, or a
  command line (`-S 'bash -e'`, `-S 'ssh host /bin/sh'`), leaves the code as text, and so
  does `-N` with `-S` (hyperfine refuses both). `-N` / `--shell=none` splits the text into words
  (quotes taken away, nothing expanded: `-N "printf '%s|' 'a b' \$HOME"` prints `a
  b|$HOME|`) and runs them directly: a step only when a shell would read the same words
  (no `$`, glob, operator, escape, reserved word or assignment: `-N 'A=1 env'` runs a
  program named `A=1`). A command with a parameter (`{name}` of `-L` / `-P`; with a name
  only known at runtime, any `{…}`) is only known at runtime: all stay text.
- watchexec joins its words with blanks (no quoting: `watchexec -- printf '%s|' 'a b'`
  runs `printf %s| a b`) and runs the text with `$SHELL`, or `sh` when it is not set; the
  flow reads it as `sh`'s (as for `script -c`), and a `SHELL` set for the command leaves
  it text. `--shell` reads as hyperfine's `-S`; `-n` / `--shell=none` run the words as
  they are (one word is the program's name, blanks and all: text). `--workdir` is where
  it runs.
- `just -c CMD…` runs the words directly (no shell: `just -c 'echo $0'` fails to find a
  program of that name). `-c` takes every word after it, options and `--` too (`just -c
  -- rm x` runs a program named `--`): a first word starting with `-` stays text. It runs
  in the justfile's folder: `-d`, the folder of `-f` (`-f -`, a justfile from stdin: the
  current folder), else the one just finds the justfile in (this one or one above): not
  known, the commands after it are in `$PWD`, as with a `-d` / `-f` only known at
  runtime. A justfile's `set working-directory` is for its recipes, not for `-c`
  (checked). With `--shell-command` the first word is code for the shell the
  justfile sets (`set shell`): text.

The commands are not followed when `xargs` adds words, and they count against the same
budgets as `ssh`'s text and nested shells: past them they stay text and the flow is not
complete.

`z` / `zi` are shell functions `zoxide init` defines (also under the names of `--cmd`,
when the flow runs `zoxide init --cmd NAME`): after them the directory is one zoxide's
database knows, so the later commands run in `$PWD` (as after a function the flow can't
follow). What the function does without asking the database is a plain `cd` (checked in
zoxide 0.9.7's bash function): `z` alone goes home, `z -` back (as `cd -`: to `$OLDPWD`
when the flow doesn't know the previous folder), `z -- DIR` to DIR, and one word that is
a folder wherever the shell is (`..`, `/`, an unquoted `~`) there; any other word, `'~'`
too, may be a keyword. Behind a wrapper (`sudo z`, `command z`) it is a program of that name and
changes nothing; `zoxide` itself never changes the directory.

`zi` and `zoxide query -i` / `edit`
run fzf, and `_ZO_FZF_OPTS` / `FZF_DEFAULT_OPTS` (fzf options can run commands) leave them
unknown. `trash` is several tools (trash-cli, trashy, macOS, the npm package): files and
the `rm`-style switches they all take are described; a first operand that is a trashy
subcommand (`put`, `list`, `empty`, `restore`, …) and any other option leave it unknown.
`rip` reads the options rm-improved 0.13 and rip2 share; rip2's subcommands
(`graveyard`, `completions`) are files for rip: unknown. `ouch compress` packs every
operand but the last into the last; `decompress` writes into `--dir` or the current
folder. Left unknown on purpose: `bat cache` alone (a file named `cache` is shown
instead when there is one), `eza --color-scale` (any number of values), `tokei -i`, `dua`
`diff` / `stacks` / `flamegraph` / `completions` / `config`, `fd --gen-completions`.
