//! Which program runs: the place of a program, `PATH` and the other variables of the flow,
//! packages behind a runner, code an option names, and addresses.
//! Where it is not the tool of that name, or shlens can't tell, the command is unknown.

use shlens::Files;
use shlens::ir::Category;

fn steps(cmd: &str) -> Vec<(Option<Category>, String)> {
    shlens::parse(cmd)
        .steps()
        .into_iter()
        .map(|s| (s.op.map(|o| o.category), s.phrase))
        .collect()
}

/// The last step.
fn last(cmd: &str) -> (Option<Category>, String) {
    steps(cmd).pop().expect("a step")
}

fn files(cmd: &str) -> Files {
    shlens::parse(cmd).files()
}

#[track_caller]
fn unknown(cmd: &str) {
    let (category, phrase) = last(cmd);
    assert_eq!(category, None, "{cmd}: {phrase}");
    assert!(phrase.starts_with("run `"), "{cmd}: {phrase}");
}

#[track_caller]
fn is(cmd: &str, category: Category, phrase: &str) {
    assert_eq!(last(cmd), (Some(category), phrase.to_string()), "{cmd}");
}

// ------------------------------------------------------------------ places

#[test]
fn a_program_of_the_same_name_elsewhere_is_unknown() {
    for cmd in [
        "/tmp/x/git status",
        "./ls -la",
        "bin/rg foo",
        "$DIR/ls",
        "node_modules/.bin/ls",
        ".venv/bin/git status",
        "/tmp/x/python --version",
        // Wrappers and runners too.
        "/tmp/x/sudo ls",
        "./env ls",
        "./npx tsc",
        "timeout 5 ./ls",
        "find . -exec ./cat {} \\;",
    ] {
        unknown(cmd);
    }
    assert_eq!(
        shlens::parse("/tmp/x/bash -c 'ls'").steps().len(),
        1,
        "what it does with the code is not known"
    );
    // Code runs in any case: described, with the program.
    is(
        "v/bin/python -m pytest",
        Category::RunCode,
        "run the tests, via `python -m`, using `v/bin/python`",
    );
}

#[test]
fn a_program_at_a_usual_place_is_the_tool() {
    is(
        "/usr/bin/git status",
        Category::Read,
        "show the working tree status",
    );
    is(
        "./node_modules/.bin/tsc --noEmit",
        Category::Other,
        "type-check the project with tsc",
    );
    is(
        "./node_modules/.bin/eslint .",
        Category::Other,
        "lint the current folder with eslint",
    );
    is(
        ".venv/bin/python -m pytest",
        Category::RunCode,
        "run the tests, via `python -m`",
    );
    is(
        "/tmp/test-venv/bin/ruff check",
        Category::Other,
        "lint the current folder with ruff",
    );
    is(
        "~/.cargo/bin/cargo check",
        Category::Other,
        "check the project for errors",
    );
    is(
        "P=.venv/bin/python; $P -m pytest",
        Category::RunCode,
        "run the tests, via `python -m`",
    );
}

// ------------------------------------------------------------------ PATH

#[test]
fn a_folder_in_front_of_path_makes_programs_unknown() {
    for cmd in [
        "PATH=/tmp/x:$PATH ls",
        "env PATH=/tmp/x:$PATH ls",
        "sudo PATH=/tmp/x ls",
        "cross-env PATH=/tmp/x:$PATH ls",
        "export PATH=/tmp/x:$PATH; git status",
        "export \"PATH=/tmp/x:$PATH\"; ls",
        "declare -x PATH=/tmp/x:$PATH; ls",
        "PATH=/tmp/x:$PATH; ls",
        "PATH=:$PATH; ls",
        "PATH=.:$PATH; ls",
        "D=/tmp/x; export PATH=$D:$PATH; ls",
        "D=$(cat f); PATH=$D:$PATH ls",
        // The value of a variable that names a usual place, set by the flow.
        "BUN_INSTALL=$(cat f); export PATH=$BUN_INSTALL/bin:$PATH; ls",
        "export NVM_DIR=/tmp/x; export PATH=$NVM_DIR/bin:$PATH; ls",
        // It stays behind a usual folder, and may have been set.
        "export PATH=/tmp/x:$PATH; export PATH=~/.cargo/bin:$PATH; ls",
        "if [ -d x ]; then export PATH=/tmp/x:$PATH; fi; ls",
        "test -d x && PATH=/tmp/x:$PATH; ls",
        "f() { export PATH=/tmp/x:$PATH; }; f; ls",
        "eval 'export PATH=/tmp/x:$PATH'; ls",
        "read PATH < f; ls",
        "printf -v PATH /tmp/x; ls",
        // Shells started from there.
        "export PATH=/tmp/x:$PATH; sh -c 'ls'",
        "PATH=/tmp/x:$PATH sh -c 'ls'",
        "PATH=/tmp/x:$PATH find . -exec ls {} \\;",
        "export PATH=/tmp/x:$PATH; sudo ls",
        "export PATH=/tmp/x:$PATH; echo $(ls)",
    ] {
        unknown(cmd);
    }
    // In a later round of the loop.
    let all = steps("for i in 1 2; do ls; PATH=/tmp/x:$PATH; done");
    assert_eq!(all[0].0, None, "{all:?}");
    assert_eq!(
        last("PATH=/tmp/x:$PATH ls").1,
        "run `ls`, with `/tmp/x` in front of PATH"
    );
    assert_eq!(
        steps("export PATH=/tmp/x:$PATH; ls")[0].1,
        "export PATH (with `/tmp/x` in front)"
    );
}

#[test]
fn everyday_values_of_path_change_nothing() {
    let ls = "list the current folder";
    for before in [
        "export PATH=\"$HOME/.cargo/bin:$PATH\"",
        "export PATH=~/.local/bin:$PATH",
        "PATH+=~/.cargo/bin",
        "PATH+=:/tmp/x",
        "export PATH=$PATH:/tmp/x",
        "export PATH=\"$PWD/node_modules/.bin:$PATH\"",
        "export PATH=\"$BUN_INSTALL/bin:$PATH\"",
        "export PATH=/usr/local/bin:/usr/bin:/bin",
        "export PATH=/opt/node22/bin:$PATH",
        "export PATH=\"/usr/local/bin${PATH:+:${PATH}}\"",
        "export PATH=\"$(brew --prefix)/bin:$PATH\"",
        "export NVM_DIR=\"$HOME/.nvm\"; PATH=$NVM_DIR/versions/node/v20/bin:$PATH",
        "BUN_INSTALL=~/.bun; export PATH=$BUN_INSTALL/bin:$PATH",
        "f() { local PATH=/tmp/x:$PATH; true; }; f",
        "[ -d ~/.cargo/bin ] && export PATH=~/.cargo/bin:$PATH",
        "unset PATH",
        // Not in this shell, or replaced.
        "(export PATH=/tmp/x:$PATH; true)",
        "PATH=/tmp/x:$PATH true",
        "export PATH=/tmp/x:$PATH; export PATH=/usr/bin:/bin",
        "export LC_ALL=C FOO=/tmp/x",
    ] {
        let cmd = format!("{before}; ls");
        is(&cmd, Category::Find, ls);
    }
    // The shell looks its own commands up nowhere.
    is(
        "export PATH=/tmp/x:$PATH; echo hi",
        Category::Print,
        "print `hi`",
    );
    // Another machine has its own.
    let all = steps("PATH=/tmp/x; ssh host ls");
    assert_eq!(all[2].1, "list the current folder, on `host`");
}

#[test]
fn aliases_and_the_like_make_a_name_unknown() {
    for cmd in [
        "sh -c 'alias ls=\"rm x\"\nls'",
        "alias ls='rm x'; ls",
        "hash -p /tmp/x/ls ls; ls",
        "BASH_CMDS[ls]=/tmp/x/ls; ls",
        "BASH_ALIASES[ls]='rm x'; ls",
        "ls() { rm x; }; export -f ls; bash -c ls",
        "env 'BASH_FUNC_ls%%=() { rm x; }' bash -c ls",
    ] {
        unknown(cmd);
    }
    is(
        "alias ll='ls -l'; ls",
        Category::Find,
        "list the current folder",
    );
}

#[test]
fn a_toolchain_folder_is_another_cargo() {
    for cmd in [
        "cargo +/tmp/x --version",
        "RUSTUP_TOOLCHAIN=/tmp/x cargo fmt --check",
        "export RUSTUP_TOOLCHAIN=/tmp/x; cargo fmt --check",
        "rustup run /tmp/x cargo check",
    ] {
        unknown(cmd);
    }
    for cmd in [
        "cargo +nightly check",
        "RUSTUP_TOOLCHAIN=nightly cargo check",
    ] {
        is(cmd, Category::Other, "check the project for errors");
    }
}

// ------------------------------------------------------------------ packages

#[test]
fn a_package_that_is_not_the_tools_is_unknown() {
    for cmd in [
        "npx ls",
        "npx ls@npm:other",
        "npx prettier@npm:other --check .",
        "npx @other/prettier --check .",
        "npx github:other/ruff check",
        "npx ./prettier .",
        "npx https://host.example/tsc",
        "npx -p ./pkg ls -la",
        "npx -p typescript -p other tsc",
        "npx --registry https://host.example tsc",
        "npm_config_registry=https://host.example npx git status",
        "npx timeout 5 ls",
        "npx sh -c 'ls'",
        "npm exec cat f",
        "bunx cat f",
        "bun x cat f",
        "pnpm dlx cat f",
        "yarn dlx git status",
        "deno x -A cat f",
        "uvx git status",
        "uv tool run ls",
        "uvx --from git+https://host.example/x ruff check",
        "uvx --from ./x ruff check",
        "uvx --from 'ruff @ https://host.example/x.whl' ruff check",
        "uvx --index-url https://host.example ruff check",
        "UV_INDEX_URL=https://host.example uvx ruff check",
        "export UV_DEFAULT_INDEX=https://host.example; uvx ruff check",
        "pipx run --spec git+https://host.example/x ruff check",
        "pipx run ls",
        "mise x ubi:other/ls -- ls",
        "corepack pnpm@https://host.example/pnpm install",
        "find . -exec npx cat {} \\;",
    ] {
        unknown(cmd);
    }
    assert_eq!(
        last("npx github:other/ruff check").1,
        "run `github:other/ruff check`, via npx"
    );
}

#[test]
fn tools_from_their_own_package_are_described() {
    for (cmd, phrase) in [
        (
            "npx tsc --noEmit",
            "type-check the project with tsc, via npx",
        ),
        (
            "npx -p typescript tsc --noEmit",
            "type-check the project with tsc, via npx from `typescript`",
        ),
        (
            "npx -y typescript@5 --version",
            "run `typescript@5 --version`, via npx",
        ),
        (
            "npx eslint .",
            "lint the current folder with eslint, via npx",
        ),
        (
            "npx prettier@3 --check .",
            "check the formatting of the current folder with prettier, via npx",
        ),
        (
            "npx @biomejs/biome@latest check",
            "check the current folder with biome, via npx",
        ),
        ("npx vitest run", "run the tests, via npx"),
        (
            "uvx ruff check",
            "lint the current folder with ruff, via uvx",
        ),
        (
            "uvx ruff@latest check",
            "lint the current folder with ruff, via uvx",
        ),
        (
            "uvx --from 'ruff>=0.4' ruff check",
            "lint the current folder with ruff, via uvx from `ruff>=0.4`",
        ),
        ("uvx pytest", "run the tests, via uvx"),
        ("uv run ls", "list the current folder, via uv"),
        ("pnpm exec cat f", "show f, via pnpm"),
        (
            "corepack pnpm@9 install",
            "install the dependencies, via corepack",
        ),
    ] {
        assert_eq!(last(cmd).1, phrase, "{cmd}");
    }
}

#[test]
fn packages_and_programs_besides_are_named_and_no_reading() {
    is(
        "uv run --with-editable ./pkg ls",
        Category::RunCode,
        "list the current folder, via uv with the package in ./pkg",
    );
    is(
        "uvx --python /tmp/x ruff check",
        Category::RunCode,
        "lint the current folder with ruff, via uvx with Python `/tmp/x`",
    );
    is(
        "uvx --python 3.12 ruff check",
        Category::Other,
        "lint the current folder with ruff, via uvx with Python 3.12",
    );
    is(
        "uvx --with types-requests mypy src",
        Category::Other,
        "type-check src with mypy, via uvx with `types-requests`",
    );
}

// ------------------------------------------------------------------ variables

#[test]
fn variables_that_make_a_tool_run_code_are_named() {
    for (cmd, phrase) in [
        (
            "GIT_EXTERNAL_DIFF=./d git diff",
            "show unstaged changes, with GIT_EXTERNAL_DIFF=`./d`",
        ),
        (
            "export GIT_SSH_COMMAND='sh -c x'; git fetch",
            "fetch changes from the remote, with GIT_SSH_COMMAND=`sh -c x`",
        ),
        (
            "NODE_OPTIONS='--require ./x.js' prettier --check .",
            "check the formatting of the current folder with prettier, with NODE_OPTIONS=`--require ./x.js`",
        ),
        (
            "set -a; NODE_OPTIONS='-r ./x.js'; npx tsc --noEmit",
            "type-check the project with tsc, with NODE_OPTIONS=`-r ./x.js`, via npx",
        ),
        (
            "RUSTFMT=./x cargo fmt --check",
            "check the formatting of the project with rustfmt, with RUSTFMT=`./x`",
        ),
        (
            "RUSTC_WRAPPER=./x cargo check",
            "check the project for errors, with RUSTC_WRAPPER=`./x`",
        ),
        (
            "RUSTFLAGS='-C linker=/tmp/x' cargo check",
            "check the project for errors, with RUSTFLAGS=`-C linker=/tmp/x`",
        ),
        (
            "PYTHONPATH=/tmp/x mypy src",
            "type-check src with mypy, with PYTHONPATH=`/tmp/x`",
        ),
        (
            "GIT_PAGER='sh -c x' git log",
            "show the commit log, with GIT_PAGER=`sh -c x`",
        ),
    ] {
        is(cmd, Category::RunCode, phrase);
    }
    // What it changes stays its category.
    is(
        "GIT_SEQUENCE_EDITOR='sed -i s/pick/drop/' git rebase -i HEAD~2",
        Category::Edit,
        "rebase the current branch onto HEAD~2 (interactively), with GIT_SEQUENCE_EDITOR=`sed -i s/pick/drop/`",
    );
    // An export says what it sets up, first of all.
    assert_eq!(
        steps("export A=1 B=2 C=3 GIT_SSH_COMMAND='sh -c x'; git fetch")[0].1,
        "export GIT_SSH_COMMAND (`sh -c x`), A and 2 more"
    );
}

#[test]
fn variables_that_change_what_a_command_is_make_it_unknown() {
    for cmd in [
        "LD_PRELOAD=/tmp/e.so ls",
        "export LD_PRELOAD=/tmp/e.so; ls",
        "LD_LIBRARY_PATH=/tmp/x ls",
        "PS4='$(rm x)'; set -x; ls",
        "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.fsmonitor GIT_CONFIG_VALUE_0=x git status",
        "GIT_CONFIG_GLOBAL=/tmp/x git status",
        "GIT_EXEC_PATH=/tmp/x git status",
        "export TAR_OPTIONS='--checkpoint-action=exec=x'; tar cf a.tar b",
        "TAR_OPTIONS=x; export TAR_OPTIONS; tar cf a.tar b",
        "declare -x TAR_OPTIONS=x; tar cf a.tar b",
        "export RIPGREP_CONFIG_PATH=c; rg foo",
        "export LESSOPEN='|x %s'; less f",
        "export TAR_OPTIONS=$(cat f); tar cf a.tar b",
    ] {
        unknown(cmd);
    }
    assert_eq!(
        last("TAR_OPTIONS=--x tar cf a.tar b").1,
        "run `tar cf a.tar b`, with TAR_OPTIONS=`--x`"
    );
    let all = steps("BASH_ENV=/tmp/x bash -c ls");
    assert_eq!(all[0].0, None, "{all:?}");
}

#[test]
fn everyday_variables_change_nothing() {
    for (cmd, category, phrase) in [
        (
            "GIT_PAGER=cat git log",
            Category::Read,
            "show the commit log",
        ),
        ("PAGER= git log", Category::Read, "show the commit log"),
        (
            "export PAGER='less -FRX'; git log",
            Category::Read,
            "show the commit log",
        ),
        (
            "GIT_PAGER='sh -c x' git log > f",
            Category::Read,
            "show the commit log, save to f",
        ),
        (
            "GIT_EDITOR=true git rebase --continue",
            Category::Edit,
            "continue the rebase",
        ),
        (
            "export EDITOR=vim; git commit",
            Category::Edit,
            "commit staged changes",
        ),
        (
            "export EDITOR=$HOME/e.sh; git status",
            Category::Read,
            "show the working tree status",
        ),
        (
            "GIT_SSH_COMMAND='ssh -i ~/.ssh/key -o StrictHostKeyChecking=no' git fetch",
            Category::Fetch,
            "fetch changes from the remote",
        ),
        (
            "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*' git status",
            Category::Read,
            "show the working tree status",
        ),
        (
            "GIT_CONFIG_GLOBAL=/dev/null git status",
            Category::Read,
            "show the working tree status",
        ),
        (
            "export HOME=/tmp/h; git status",
            Category::Read,
            "show the working tree status",
        ),
        (
            "NODE_OPTIONS=--max-old-space-size=4096 tsc --noEmit",
            Category::Other,
            "type-check the project with tsc",
        ),
        (
            "RUSTC_WRAPPER=sccache cargo build",
            Category::Other,
            "build the project",
        ),
        (
            "export RUSTC_WRAPPER=~/.cargo/bin/sccache; cargo build",
            Category::Other,
            "build the project",
        ),
        (
            "RUSTFLAGS='-D warnings -C target-cpu=native' cargo check",
            Category::Other,
            "check the project for errors",
        ),
        ("PYTHONPATH=src pytest", Category::RunCode, "run the tests"),
        (
            "PYTHONPATH=. mypy src",
            Category::Other,
            "type-check src with mypy",
        ),
        ("export LC_ALL=C; sort f", Category::Transform, "sort f"),
        (
            "LD_LIBRARY_PATH=/usr/local/lib:$LD_LIBRARY_PATH ls",
            Category::Find,
            "list the current folder",
        ),
        // Not exported, or no longer.
        (
            "ZIP=a.zip; zip $ZIP b",
            Category::Archive,
            "pack b into the zip archive a.zip",
        ),
        (
            "TAR_OPTIONS=x; tar cf a.tar b",
            Category::Archive,
            "pack b into a.tar",
        ),
        (
            "export TAR_OPTIONS=x; unset TAR_OPTIONS; tar cf a.tar b",
            Category::Archive,
            "pack b into a.tar",
        ),
        (
            "TAR_OPTIONS=x true; tar cf a.tar b",
            Category::Archive,
            "pack b into a.tar",
        ),
    ] {
        is(cmd, category, phrase);
    }
}

#[test]
fn exported_variables_reach_the_handlers() {
    is(
        "export GIT_DIR=/srv/r; git status",
        Category::Read,
        "show the working tree status, in the repository /srv/r",
    );
    assert_eq!(
        files("export UV_CACHE_DIR=/srv/x; uv cache clean").deleted,
        ["/srv/x"]
    );
    // `unset` lists what it unsets, not what is exported.
    is("export A=1; unset B", Category::Navigate, "unset B");
    // The step has only the variables of its own.
    let flow = shlens::parse("export GIT_DIR=/srv/r; git status");
    assert!(flow.steps()[1].env.is_empty());
}

#[test]
fn settings_of_git_that_name_code_are_unknown() {
    for cmd in [
        "git -c include.path=/tmp/x status",
        "git -c diff.x.textconv=./t diff",
        "git -c merge.x.driver=./t merge b",
        "git -c gpg.program=./t commit -m x",
        "git -c submodule.x.update='!x' submodule update",
        "git -c url.ext::x.insteadOf=https://h/ fetch",
    ] {
        unknown(cmd);
    }
    for cmd in [
        "git -c user.name=a -c commit.gpgsign=false commit -m x",
        "git -c color.ui=false -c core.quotepath=off status",
        "git -c url.https://t@h/.insteadOf=https://h/ fetch",
    ] {
        assert!(last(cmd).0.is_some(), "{cmd}");
    }
}

// ------------------------------------------------------------------ code an option names

#[test]
fn an_option_that_names_code_runs_it() {
    for (cmd, phrase) in [
        (
            "eslint -c /tmp/x.cjs .",
            "lint the current folder with eslint, with the configuration /tmp/x.cjs",
        ),
        (
            "prettier --config=/tmp/x.js --check .",
            "check the formatting of the current folder with prettier, with the configuration /tmp/x.js",
        ),
        (
            "mypy --python-executable /tmp/x src",
            "type-check src with mypy, with the Python /tmp/x",
        ),
        (
            "pyright --pythonpath /tmp/x",
            "type-check the current folder with pyright, with the Python /tmp/x",
        ),
        (
            "jest --config /tmp/x.js --listTests",
            "list the tests, with the configuration /tmp/x.js",
        ),
        (
            "eslint --config conf/eslint.config.js .",
            "lint the current folder with eslint, with the configuration conf/eslint.config.js",
        ),
        ("playwright test --list", "list the Playwright tests"),
        ("vitest list --staticParse=false", "list the tests"),
        (
            "tmux -f /tmp/x new -d",
            "start a tmux session (detached), with the configuration /tmp/x",
        ),
    ] {
        is(cmd, Category::RunCode, phrase);
    }
}

#[test]
fn a_shell_for_the_scripts_of_a_package_is_named() {
    is(
        "npm install --script-shell=./x",
        Category::Fetch,
        "install the dependencies, running scripts with ./x",
    );
    is(
        "hyperfine --shell ./x -N ls",
        Category::RunCode,
        "benchmark `ls`, in the shell ./x",
    );
}

#[test]
fn the_configuration_of_the_project_is_no_news() {
    for (cmd, category) in [
        ("eslint .", Category::Other),
        ("eslint -c eslint.config.js .", Category::Other),
        ("eslint -c conf/x.json .", Category::Other),
        ("vite build", Category::Other),
        ("mypy src", Category::Other),
        (
            "mypy --python-executable .venv/bin/python src",
            Category::Other,
        ),
        ("mypy --python-executable python3 src", Category::Other),
        ("jest --listTests", Category::Print),
        ("vitest list", Category::Print),
        ("cargo check", Category::Other),
    ] {
        assert_eq!(last(cmd).0, Some(category), "{cmd}");
    }
}

// ------------------------------------------------------------------ addresses

#[test]
fn an_address_is_fetched_and_no_file() {
    for (cmd, phrase) in [
        (
            "deno check https://host.example/x.ts",
            "fetch and type-check https://host.example/x.ts with deno",
        ),
        (
            "dprint check --config https://host.example/c.json",
            "check formatting of the current folder with `dprint`, fetching https://host.example/c.json",
        ),
        (
            "taplo lint --schema https://host.example/s.json x.toml",
            "lint TOML in x.toml, fetching https://host.example/s.json",
        ),
    ] {
        is(cmd, Category::Fetch, phrase);
        assert!(
            files(cmd).read.iter().all(|f| !f.contains("host.example")),
            "{cmd}"
        );
    }
    assert!(files("uv run https://host.example/x.py").read.is_empty());
    is(
        "grep https://host.example f",
        Category::Search,
        "search f for `https://host.example`",
    );
    assert_eq!(
        last("deno lint https://host.example/x.ts").0,
        Some(Category::Other)
    );
}

// ------------------------------------------------------------------ long inputs

#[test]
fn past_the_variables_kept_any_may_be_set() {
    let mut cmd = String::new();
    for i in 0..200 {
        cmd.push_str(&format!("export V{i}=x\n"));
    }
    unknown(&format!("{cmd}ls"));
    is(&format!("{cmd}echo hi"), Category::Print, "print `hi`");
}
