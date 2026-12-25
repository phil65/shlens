//! Dev tools: test runners, linters, formatters, type checkers, build tools and package
//! managers, alone and behind runners (`uv run`, `npx`, `bunx`).

use shlens::Category;

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn short(cmd: &str) -> String {
    step(cmd).short
}

fn read(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().read
}

fn written(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().written
}

// ------------------------------------------------------------------ tests

#[test]
fn pytest() {
    assert_eq!(phrase("pytest"), "run the tests");
    assert_eq!(
        phrase("pytest -q tests/unit"),
        "run the tests in tests/unit"
    );
    assert_eq!(read("pytest -q tests/unit"), ["tests/unit"]);
    assert_eq!(
        phrase("pytest tests/a.py tests/b.py"),
        "run the tests in tests/a.py and tests/b.py"
    );
    assert_eq!(
        phrase("pytest tests/test_api.py::test_login -x"),
        "run `test_login` in tests/test_api.py, stop at the first failure"
    );
    assert_eq!(
        read("pytest tests/test_api.py::test_login"),
        ["tests/test_api.py"]
    );
    assert_eq!(
        phrase("pytest tests/test_api.py::TestAuth::test_login"),
        "run `TestAuth::test_login` in tests/test_api.py"
    );
    assert_eq!(
        phrase("pytest -k 'login and not slow' tests"),
        "run the tests in tests matching `login and not slow`"
    );
    assert_eq!(
        phrase("pytest -m integration"),
        "run the tests marked `integration`"
    );
    assert_eq!(
        phrase("pytest --lf -q"),
        "run the tests that failed last time"
    );
    assert_eq!(
        phrase("pytest --collect-only -q tests"),
        "list the tests in tests"
    );
    // Option values are not test paths.
    assert_eq!(
        phrase("pytest -p no:cacheprovider --tb=short -o addopts= -n 4 tests"),
        "run the tests in tests"
    );
    assert_eq!(read("pytest --cov src --cov-report term tests"), ["tests"]);
    assert_eq!(category("pytest"), Some(Category::RunCode));
    assert_eq!(short("pytest -q tests"), "run tests");
    assert_eq!(phrase("pytest --version"), "print the pytest version");
}

#[test]
fn js_test_runners() {
    assert_eq!(phrase("vitest run"), "run the tests");
    // Without a terminal (an agent's shell), plain `vitest` runs once.
    assert_eq!(phrase("vitest"), "run the tests");
    assert_eq!(phrase("vitest watch"), "run the tests in watch mode");
    assert_eq!(
        phrase("vitest --watch src"),
        "run the tests in src in watch mode"
    );
    assert_eq!(
        phrase("vitest run --config vitest.unit.config.ts src/lib"),
        "run the tests in src/lib"
    );
    assert_eq!(
        phrase("vitest run -t 'parses input'"),
        "run the tests matching `parses input`"
    );
    // Filters are parts of file names, not certain paths.
    assert!(read("vitest run src/lib").is_empty());
    assert_eq!(
        phrase("vitest related --run src/a.ts src/b.ts"),
        "run the tests related to src/a.ts and src/b.ts"
    );
    assert_eq!(phrase("jest src"), "run the tests in src");
    assert_eq!(phrase("bun test"), "run the tests");
    assert_eq!(phrase("bun test src/parser"), "run the tests in src/parser");
    assert_eq!(phrase("playwright test"), "run the Playwright tests");
    assert_eq!(
        phrase("playwright test e2e/login.spec.ts --project=chromium"),
        "run the Playwright tests in e2e/login.spec.ts, project `chromium`"
    );
    assert_eq!(
        phrase("playwright install chromium"),
        "install the Playwright browser `chromium`"
    );
    assert_eq!(
        phrase("playwright install"),
        "install the Playwright browsers"
    );
    assert_eq!(category("playwright install"), Some(Category::Fetch));
    assert_eq!(category("vitest run"), Some(Category::RunCode));
}

// ------------------------------------------------------------------ lint, format, types

#[test]
fn ruff() {
    assert_eq!(phrase("ruff check"), "lint the current folder with ruff");
    assert_eq!(
        phrase("ruff check src tests"),
        "lint src and tests with ruff"
    );
    assert_eq!(read("ruff check src tests"), ["src", "tests"]);
    assert!(written("ruff check src").is_empty());
    assert_eq!(category("ruff check src"), Some(Category::Other));
    assert_eq!(short("ruff check src"), "lint");
    assert_eq!(phrase("ruff check --fix src"), "lint and fix src with ruff");
    assert_eq!(written("ruff check --fix src"), ["src"]);
    assert_eq!(category("ruff check --fix src"), Some(Category::Edit));
    assert_eq!(
        phrase("ruff check --select I --fix --output-format concise ."),
        "lint and fix the current folder with ruff"
    );
    // `--diff` shows the fixes instead of applying them.
    assert_eq!(phrase("ruff check --fix --diff src"), "lint src with ruff");
    assert_eq!(phrase("ruff format src"), "format src with ruff");
    assert_eq!(written("ruff format src/a.py"), ["src/a.py"]);
    assert_eq!(category("ruff format"), Some(Category::Edit));
    assert_eq!(phrase("ruff format"), "format the current folder with ruff");
    assert_eq!(
        phrase("ruff format --check src"),
        "check the formatting of src with ruff"
    );
    assert!(written("ruff format --check src").is_empty());
    assert_eq!(read("ruff format --check src"), ["src"]);
    assert_eq!(category("ruff format --diff"), Some(Category::Other));
    assert_eq!(phrase("ruff --version"), "print the ruff version");
    assert_eq!(phrase("ruff check -q src"), "lint src with ruff");
    assert_eq!(
        phrase("uv run ruff check src"),
        "lint src with ruff, via uv"
    );
    assert_eq!(phrase("cd pkg && uv run ruff check ."), "go to pkg");
    assert_eq!(
        shlens::parse("cd pkg && uv run ruff check .").steps()[1].phrase,
        "lint pkg with ruff, via uv"
    );
}

#[test]
fn js_linters_and_formatters() {
    assert_eq!(phrase("oxlint"), "lint the current folder with oxlint");
    assert_eq!(phrase("oxlint src e2e"), "lint src and e2e with oxlint");
    assert_eq!(phrase("oxlint --fix src"), "lint and fix src with oxlint");
    assert_eq!(
        phrase("./node_modules/.bin/oxlint src"),
        "lint src with oxlint"
    );
    assert_eq!(phrase("oxfmt src"), "format src with oxfmt");
    assert_eq!(written("oxfmt src"), ["src"]);
    assert_eq!(
        phrase("oxfmt --check src"),
        "check the formatting of src with oxfmt"
    );
    assert_eq!(phrase("eslint --fix src"), "lint and fix src with eslint");
    assert_eq!(
        phrase("eslint -c eslint.config.js src"),
        "lint src with eslint"
    );
    assert_eq!(phrase("prettier --write src"), "format src with prettier");
    assert_eq!(
        phrase("prettier --check src"),
        "check the formatting of src with prettier"
    );
    assert_eq!(
        phrase("prettier src/a.ts"),
        "print src/a.ts formatted with prettier"
    );
    assert_eq!(phrase("biome check src"), "check src with biome");
    assert_eq!(
        phrase("biome check --write src"),
        "check and fix src with biome"
    );
    assert_eq!(category("biome check --write src"), Some(Category::Edit));
    assert_eq!(phrase("biome format --write src"), "format src with biome");
    assert_eq!(
        phrase("biome format src"),
        "check the formatting of src with biome"
    );
    assert_eq!(phrase("biome lint src"), "lint src with biome");
    assert_eq!(phrase("bunx oxfmt src"), "format src with oxfmt, via bunx");
    assert_eq!(
        phrase("bunx oxlint@latest src"),
        "lint src with oxlint, via bunx"
    );
    assert_eq!(phrase("npx eslint@9 src"), "lint src with eslint, via npx");
}

#[test]
fn type_checkers() {
    assert_eq!(phrase("ty check"), "type-check the current folder with ty");
    assert_eq!(phrase("ty check src"), "type-check src with ty");
    assert_eq!(read("ty check src"), ["src"]);
    assert_eq!(
        phrase("ty check --output-format concise --python .venv src"),
        "type-check src with ty"
    );
    assert_eq!(category("ty check"), Some(Category::Other));
    assert_eq!(short("ty check"), "type-check");
    assert_eq!(phrase("mypy src"), "type-check src with mypy");
    assert_eq!(phrase("mypy"), "type-check the project with mypy");
    assert_eq!(phrase("mypy -p mypkg"), "type-check `mypkg` with mypy");
    assert_eq!(phrase("pyright src"), "type-check src with pyright");
    assert_eq!(
        phrase("uvx pyright@latest src"),
        "type-check src with pyright, via uvx"
    );
    assert_eq!(phrase("tsc --noEmit"), "type-check the project with tsc");
    assert_eq!(
        phrase("tsc --noEmit -p tsconfig.app.json"),
        "type-check the project tsconfig.app.json with tsc"
    );
    assert_eq!(
        read("tsc --noEmit -p tsconfig.app.json"),
        ["tsconfig.app.json"]
    );
    assert_eq!(
        phrase("tsgo --noEmit --incremental"),
        "type-check the project with tsgo"
    );
    assert_eq!(phrase("tsc"), "compile the project with tsc");
    assert_eq!(phrase("tsc -b"), "build the project with tsc");
    assert_eq!(
        phrase("npx tsc --noEmit"),
        "type-check the project with tsc, via npx"
    );
}

// ------------------------------------------------------------------ cargo

#[test]
fn cargo() {
    assert_eq!(phrase("cargo build"), "build the project");
    assert_eq!(
        phrase("cargo build --release"),
        "build the project in release mode"
    );
    assert_eq!(phrase("cargo build -p core -q"), "build the crate `core`");
    assert_eq!(phrase("cargo b --workspace"), "build the workspace");
    assert_eq!(
        phrase("cargo check --all-targets"),
        "check the project for errors"
    );
    assert_eq!(
        phrase("cargo clippy --workspace -- -D warnings"),
        "lint the workspace with clippy"
    );
    assert_eq!(
        phrase("cargo clippy --fix"),
        "lint and fix the project with clippy"
    );
    assert_eq!(category("cargo clippy --fix"), Some(Category::Edit));
    assert_eq!(
        phrase("cargo fmt --all"),
        "format the workspace with rustfmt"
    );
    assert_eq!(category("cargo fmt"), Some(Category::Edit));
    assert_eq!(
        phrase("cargo fmt --all --check"),
        "check the formatting of the workspace with rustfmt"
    );
    assert_eq!(category("cargo fmt --check"), Some(Category::Other));
    assert_eq!(phrase("cargo test"), "run the tests");
    assert_eq!(phrase("cargo test -p core"), "run the tests of `core`");
    assert_eq!(
        phrase("cargo test -p core --test parse span"),
        "run the tests of `core` in `parse` matching `span`"
    );
    assert_eq!(
        phrase("cargo test --workspace -q"),
        "run the tests of the workspace"
    );
    assert_eq!(
        phrase("cargo t parse -- --nocapture"),
        "run the tests matching `parse`"
    );
    assert_eq!(category("cargo test"), Some(Category::RunCode));
    assert_eq!(phrase("cargo run"), "build and run the project");
    assert_eq!(
        phrase("cargo run --release --bin server -- --port 8080"),
        "build and run `server` in release mode with `--port 8080`"
    );
    assert_eq!(
        phrase("cargo run -q --example dump -- x"),
        "build and run the example `dump` with `x`"
    );
    assert_eq!(category("cargo run"), Some(Category::RunCode));
    assert_eq!(phrase("cargo add serde"), "add `serde` to the dependencies");
    assert_eq!(
        phrase("cargo add --dev insta -p core"),
        "add `insta` to the dev dependencies of `core`"
    );
    assert_eq!(
        phrase("cargo remove serde"),
        "remove `serde` from the dependencies"
    );
    assert_eq!(
        phrase("cargo update"),
        "update the dependencies in Cargo.lock"
    );
    assert_eq!(phrase("cargo install ripgrep"), "install `ripgrep`");
    assert_eq!(category("cargo install ripgrep"), Some(Category::Fetch));
    assert_eq!(
        phrase("cargo doc --open"),
        "build the docs of the project and open them"
    );
    assert_eq!(
        phrase("cargo +nightly fmt"),
        "format the project with rustfmt"
    );
    assert_eq!(phrase("cargo --version"), "print the cargo version");
    assert_eq!(short("cargo build"), "build");
}

// ------------------------------------------------------------------ package managers

#[test]
fn package_scripts() {
    assert_eq!(phrase("npm run build"), "run the package script `build`");
    assert_eq!(
        phrase("npm run test -- --watch"),
        "run the package script `test` with `--watch`"
    );
    assert_eq!(phrase("npm run -s check"), "run the package script `check`");
    assert_eq!(phrase("npm test"), "run the package script `test`");
    assert_eq!(phrase("npm start"), "run the package script `start`");
    assert_eq!(phrase("pnpm run lint"), "run the package script `lint`");
    assert_eq!(phrase("pnpm lint"), "run the package script `lint`");
    assert_eq!(phrase("yarn build"), "run the package script `build`");
    assert_eq!(phrase("bun run build"), "run the package script `build`");
    assert_eq!(
        phrase("bun check-types"),
        "run the package script `check-types`"
    );
    assert_eq!(
        phrase("bun --env-file .env.local run db:migrate"),
        "run the package script `db:migrate`"
    );
    assert_eq!(category("npm run build"), Some(Category::RunCode));
    assert_eq!(short("npm run build"), "run `build`");
    // A file is run by bun itself.
    assert_eq!(
        phrase("bun run scripts/release.ts --dry"),
        "run the JavaScript script scripts/release.ts with `--dry`"
    );
    assert_eq!(read("bun run scripts/release.ts"), ["scripts/release.ts"]);
    assert_eq!(
        phrase("bun scripts/release.ts"),
        "run the JavaScript script scripts/release.ts"
    );
    // A variable may name a file: bun runs it.
    assert_eq!(
        phrase("bun $SCRIPT x"),
        "run the JavaScript script $SCRIPT with `x`"
    );
    assert_eq!(
        phrase("bun -e 'console.log(1)'"),
        "run JavaScript: `console.log(1)`"
    );
    // `-p` of the script, not bun's `--print`.
    assert_eq!(
        phrase("bun run dev -p 3000"),
        "run the package script `dev` with `-p 3000`"
    );
}

#[test]
fn package_installs() {
    assert_eq!(phrase("npm install"), "install the dependencies");
    assert_eq!(
        phrase("npm ci"),
        "install the dependencies from the lockfile"
    );
    assert_eq!(
        phrase("npm i -D vitest"),
        "install `vitest` as a dev dependency"
    );
    assert_eq!(phrase("npm install -g pnpm"), "install `pnpm` globally");
    assert_eq!(
        phrase("bun install --frozen-lockfile"),
        "install the dependencies"
    );
    assert_eq!(phrase("bun add zod"), "install `zod`");
    assert_eq!(
        phrase("bun add -d typescript @types/node"),
        "install `typescript` and `@types/node` as dev dependencies"
    );
    assert_eq!(phrase("pnpm add zod"), "install `zod`");
    assert_eq!(phrase("yarn"), "install the dependencies");
    assert_eq!(phrase("yarn add zod"), "install `zod`");
    assert_eq!(category("npm install"), Some(Category::Fetch));
    assert_eq!(
        phrase("npm uninstall zod"),
        "remove `zod` from the dependencies"
    );
    assert_eq!(
        phrase("bun remove zod"),
        "remove `zod` from the dependencies"
    );
    assert_eq!(phrase("npm update"), "update the dependencies");
    assert_eq!(phrase("npm outdated"), "list outdated dependencies");
    assert_eq!(
        phrase("npm audit"),
        "audit the dependencies for known vulnerabilities"
    );
    assert_eq!(
        phrase("npm view zod version"),
        "look up `zod` in the npm registry: `version`"
    );
    assert_eq!(phrase("npm view zod"), "look up `zod` in the npm registry");
    assert_eq!(category("npm view zod"), Some(Category::Fetch));
    assert_eq!(phrase("npm publish"), "publish the package");
    assert_eq!(
        phrase("npm pack"),
        "pack the package (running package scripts)"
    );
    assert_eq!(
        phrase("npm version patch"),
        "bump the package version (patch), with a git commit and tag"
    );
    assert_eq!(phrase("npm init -y"), "create package.json");
    assert_eq!(written("npm init -y"), ["package.json"]);
    assert_eq!(phrase("npm --version"), "print the npm version");
}

#[test]
fn uv() {
    assert_eq!(phrase("uv sync"), "install the project's dependencies");
    assert_eq!(
        phrase("uv sync --all-extras -q"),
        "install the project's dependencies"
    );
    assert_eq!(category("uv sync"), Some(Category::Fetch));
    assert_eq!(phrase("uv add httpx"), "add `httpx` to the dependencies");
    assert_eq!(
        phrase("uv add --dev pytest"),
        "add `pytest` to the dev dependencies"
    );
    assert_eq!(
        phrase("uv add --group lint ruff"),
        "add `ruff` to the dependency group `lint`"
    );
    assert_eq!(category("uv add httpx"), Some(Category::Edit));
    assert_eq!(
        phrase("uv remove httpx"),
        "remove `httpx` from the dependencies"
    );
    assert_eq!(phrase("uv lock"), "update the lock file");
    assert_eq!(
        phrase("uv lock --check"),
        "check that the lock file is up to date"
    );
    assert_eq!(
        phrase("uv lock --upgrade"),
        "upgrade all packages in the lock file"
    );
    assert_eq!(
        phrase("uv lock --upgrade-package httpx -P rich"),
        "upgrade `httpx` and `rich` in the lock file"
    );
    assert_eq!(
        phrase("uv pip install httpx rich"),
        "install `httpx` and `rich`"
    );
    assert_eq!(
        phrase("uv pip install -r requirements.txt"),
        "install the packages in requirements.txt"
    );
    assert_eq!(
        read("uv pip install -r requirements.txt"),
        ["requirements.txt"]
    );
    assert_eq!(phrase("uv pip install -e ."), "install `.` (editable)");
    assert_eq!(category("uv pip install httpx"), Some(Category::Fetch));
    assert_eq!(phrase("uv pip list"), "list the installed packages");
    assert_eq!(
        phrase("uv pip show httpx"),
        "show the installed package `httpx`"
    );
    assert_eq!(phrase("uv pip uninstall httpx"), "uninstall `httpx`");
    assert_eq!(phrase("uv build"), "build the package");
    assert_eq!(
        phrase("uv build --package core"),
        "build the package `core`"
    );
    assert_eq!(phrase("uv version"), "print the project version");
    assert_eq!(phrase("uv version --short"), "print the project version");
    assert_eq!(
        phrase("uv version --bump patch --no-sync"),
        "bump the project version (patch)"
    );
    assert_eq!(category("uv version --bump minor"), Some(Category::Edit));
    assert_eq!(phrase("uv publish"), "publish the package");
    assert_eq!(
        phrase("uv tree --invert --package x"),
        "show the dependency tree of the package `x` (inverted)"
    );
    assert_eq!(phrase("uv venv"), "create a virtual environment");
    assert_eq!(
        phrase("uv venv .venv-314 -p 3.14"),
        "create a virtual environment in .venv-314"
    );
    assert_eq!(written("uv venv .venv-314"), [".venv-314"]);
    assert_eq!(phrase("uv python list"), "list the Python versions");
    assert_eq!(phrase("uv python install 3.14"), "install Python 3.14");
    assert_eq!(phrase("uv cache clean"), "clear the uv cache");
    assert_eq!(phrase("uv tool install ruff"), "install the tool `ruff`");
    assert_eq!(
        phrase("uv --directory sub sync"),
        "install the project's dependencies, in sub"
    );
    assert_eq!(phrase("uv -q lock"), "update the lock file");
    assert_eq!(phrase("uv --version"), "print the uv version");
}

// ------------------------------------------------------------------ task runners

#[test]
fn duty_and_hooks() {
    assert_eq!(phrase("duty lint"), "run the duty task `lint`");
    assert_eq!(
        phrase("duty version patch"),
        "run the duty task `version` with `patch`"
    );
    assert_eq!(
        phrase("uv run duty test"),
        "run the duty task `test`, via uv"
    );
    assert_eq!(category("duty lint"), Some(Category::RunCode));
    assert_eq!(phrase("duty -l"), "list the duty tasks");
    assert_eq!(
        phrase("prek run --all-files"),
        "run the pre-commit hooks on all files"
    );
    assert_eq!(phrase("prek"), "run the pre-commit hooks");
    assert_eq!(
        phrase("pre-commit run ruff --files a.py b.py"),
        "run the pre-commit hook `ruff` on a.py and b.py"
    );
    assert_eq!(phrase("prek install"), "install the git hooks");
    assert_eq!(phrase("prek autoupdate"), "update the hook versions");
}

// ------------------------------------------------------------------ robustness

#[test]
fn unknown_subcommands_and_odd_argv_stay_safe() {
    for cmd in [
        "ruff",
        "ruff rule",
        "ty",
        "ty server",
        "cargo",
        "cargo frobnicate",
        "npm",
        "npm run",
        "npm view",
        "bun",
        "bun run",
        "bun x",
        "pnpm",
        "uv",
        "uv pip",
        "uv python",
        "uv tool",
        "duty",
        "prek run --files",
        "pytest -k",
        "pytest ::",
        "pytest a::",
        "vitest run -t",
        "playwright",
        "tsc -p",
        "cargo test --",
        "cargo run --",
        "cargo -p",
        "npm run --",
        "uv lock -P",
        "uv pip install -r",
        "mypy -p",
        "biome",
        "prettier",
    ] {
        let flow = shlens::parse(cmd);
        let _ = (
            flow.steps(),
            flow.render(),
            flow.files(),
            flow.graph(),
            flow.summary(),
        );
    }
    assert_eq!(phrase("ruff rule"), "run `ruff rule`");
    assert_eq!(phrase("cargo frobnicate"), "run `cargo frobnicate`");
    assert_eq!(phrase("uv pip"), "run `uv pip`");
}

#[test]
fn dev_tool_options_never_panic() {
    let heads = [
        "pytest",
        "vitest",
        "jest",
        "playwright",
        "ruff",
        "oxlint",
        "oxfmt",
        "eslint",
        "prettier",
        "biome",
        "ty",
        "mypy",
        "pyright",
        "tsc",
        "cargo",
        "cargo +x",
        "npm",
        "pnpm",
        "yarn",
        "bun",
        "uv",
        "uv pip",
        "uv tool",
        "uv python",
        "duty",
        "prek",
        "next",
        "uv run",
        "bunx",
    ];
    let tokens = [
        "", "--", "-", "run", "test", "check", "format", "--fix", "-p", "-k", "::", "a::",
        "--files", "-e", "é", "$x", "a.ts", "install", "-D",
    ];
    for head in heads {
        for a in tokens {
            for b in tokens {
                let cmd = format!("{head} {a} {b}");
                let flow = shlens::parse(&cmd);
                let _ = (flow.steps(), flow.render(), flow.files(), flow.summary());
            }
        }
    }
}

// ------------------------------------------------------------------ review findings

#[test]
fn rustfmt_check_after_the_dashes() {
    assert_eq!(
        phrase("cargo fmt -- --check"),
        "check the formatting of the project with rustfmt"
    );
    assert_eq!(
        category("cargo fmt --all -- --check"),
        Some(Category::Other)
    );
}

#[test]
fn ruff_fix_only_edits() {
    assert_eq!(
        phrase("ruff check --fix-only src"),
        "lint and fix src with ruff"
    );
    assert_eq!(written("ruff check --fix-only src"), ["src"]);
}

#[test]
fn install_options_of_each_package_manager() {
    // pnpm `-w` is `--workspace-root` (no value); npm `-w` names a workspace.
    assert_eq!(
        phrase("pnpm add -w eslint"),
        "install `eslint` in the workspace root"
    );
    assert_eq!(
        phrase("pnpm add -w -D eslint"),
        "install `eslint` as a dev dependency in the workspace root"
    );
    assert_eq!(
        phrase("pnpm remove -w eslint prettier"),
        "remove `eslint` and `prettier` from the dependencies in the workspace root"
    );
    assert_eq!(
        phrase("pnpm install -C sub"),
        "install the dependencies in sub"
    );
    assert_eq!(
        phrase("pnpm install --dir sub"),
        "install the dependencies in sub"
    );
    assert_eq!(
        phrase("npm install -w web zod"),
        "install `zod` in the workspace `web`"
    );
    assert_eq!(phrase("bun add --cwd web zod"), "install `zod` in web");
    assert_eq!(phrase("yarn add --cwd web zod"), "install `zod` in web");
}

#[test]
fn run_options_of_each_package_manager() {
    for (cmd, place) in [
        ("bun run --cwd packages/api build", " in packages/api"),
        ("bun run --env-file .env build", ""),
        ("yarn run --cwd web build", " in web"),
        ("yarn --cwd web run build", " in web"),
        ("pnpm run -C web build", " in web"),
        ("pnpm --dir web run build", " in web"),
        (
            "pnpm run --filter web build",
            " in the workspace packages matching `web`",
        ),
        ("npm run -w web build", " in the workspace `web`"),
        ("npm run --prefix web build", " in web"),
    ] {
        assert_eq!(
            phrase(cmd),
            format!("run the package script `build`{place}"),
            "{cmd}"
        );
    }
}

#[test]
fn options_with_an_optional_value() {
    // pytest-cov's `--cov` takes a value only when the next word is no option.
    assert_eq!(
        phrase("pytest --cov --cov-report term-missing tests/"),
        "run the tests in tests/"
    );
    assert_eq!(
        read("pytest --cov --cov-report term-missing tests/"),
        ["tests/"]
    );
    assert_eq!(read("pytest --cov src tests"), ["tests"]);
    assert_eq!(phrase("pytest --cov --co tests"), "list the tests in tests");
    // bun's `--sourcemap` takes its value only attached.
    assert_eq!(
        phrase("bun build --sourcemap src/index.ts --outdir dist"),
        "bundle src/index.ts with bun into dist"
    );
    assert_eq!(
        read("bun build --sourcemap --outdir dist src/index.ts"),
        ["src/index.ts"]
    );
    // vitest: `--bail [number]` is optional, `--browser <name>` is not.
    assert_eq!(
        phrase("vitest run --bail -t login"),
        "run the tests matching `login`"
    );
    assert_eq!(
        phrase("vitest run --browser chromium src"),
        "run the tests in src"
    );
    // cargo: `--test [<NAME>]`.
    assert_eq!(phrase("cargo test --test -q"), "run the tests");
}

#[test]
fn bun_upgrade_and_package_versions() {
    assert_eq!(phrase("bun upgrade"), "upgrade bun");
    assert_eq!(category("bun upgrade"), Some(Category::Fetch));
    assert_eq!(phrase("bun update"), "update the dependencies");
    assert_eq!(
        phrase("npm version --prefix sub"),
        "print the package versions"
    );
    assert_eq!(
        phrase("npm version -m 'release %s' patch"),
        "bump the package version (patch), with a git commit and tag"
    );
    assert_eq!(
        phrase("yarn version --new-version 1.2.3"),
        "bump the package version (1.2.3), with a git commit and tag"
    );
    assert_eq!(
        phrase("yarn version --major"),
        "bump the package version (major), with a git commit and tag"
    );
}

#[test]
fn a_help_request_shows_the_help() {
    for (cmd, what) in [
        ("cargo clean --help", "cargo clean"),
        ("cargo fmt -h", "cargo fmt"),
        ("yarn --help", "yarn"),
        ("yarn -h", "yarn"),
        ("uv cache clean --help", "uv cache clean"),
        ("uv pip install -h", "uv pip install"),
        ("ruff format --help", "ruff format"),
        ("npm install --help", "npm install"),
        ("pytest -h", "pytest"),
        ("pytest tests --help", "pytest"),
        ("tsc --help", "tsc"),
        ("prettier --write --help", "prettier"),
    ] {
        assert_eq!(phrase(cmd), format!("show the help of `{what}`"), "{cmd}");
        assert_eq!(category(cmd), Some(Category::Print), "{cmd}");
    }
    assert_eq!(
        phrase("uv run pytest --help"),
        "show the help of `pytest`, via uv"
    );
    // After `--` it belongs to the program.
    assert_eq!(
        phrase("cargo run -- --help"),
        "build and run the project with `--help`"
    );
    assert_eq!(
        phrase("npm run build -- --help"),
        "run the package script `build` with `--help`"
    );
}

#[test]
fn task_runner_options() {
    // `-l` after the task is the task's own.
    assert_eq!(phrase("duty test -l"), "run the duty task `test` with `-l`");
    assert_eq!(phrase("duty -d tasks.py lint"), "run the duty task `lint`");
    assert_eq!(phrase("duty --format tap lint"), "run the duty task `lint`");
    assert_eq!(phrase("prek -c custom.yaml list"), "list the hooks");
    assert_eq!(
        phrase("prek --cd sub install"),
        "install the git hooks, in sub"
    );
    // pre-commit's `-c` belongs to the subcommand.
    assert_eq!(
        phrase("pre-commit install -c x.yaml"),
        "install the git hooks"
    );
    assert_eq!(
        phrase("pre-commit run --color never"),
        "run the pre-commit hooks"
    );
    assert_eq!(
        phrase("prek run --skip mypy --stage manual ruff"),
        "run the pre-commit hook `ruff`"
    );
    assert_eq!(phrase("prek ruff"), "run the pre-commit hook `ruff`");
    // `pre-commit` alone runs `pre-commit run` (its `main` defaults to it).
    assert_eq!(phrase("pre-commit"), "run the pre-commit hooks");
}

#[test]
fn option_tables_follow_the_help() {
    assert_eq!(
        phrase("prettier --write --print-width 100 src"),
        "format src with prettier"
    );
    assert_eq!(phrase("mypy -O json src"), "type-check src with mypy");
    assert_eq!(
        phrase("pyright -v .venv src"),
        "type-check src with pyright"
    );
    assert_eq!(
        phrase("pyright --threads --level error src"),
        "type-check src with pyright"
    );
    assert_eq!(
        phrase("tsc --noEmit --module esnext"),
        "type-check the project with tsc"
    );
    assert_eq!(phrase("tsc -v"), "print the tsc version");
    assert_eq!(
        phrase("playwright test -G slow --workers 2 e2e"),
        "run the Playwright tests in e2e"
    );
    assert_eq!(
        phrase("playwright test -u --workers 2 e2e"),
        "run the Playwright tests in e2e, updating the snapshots"
    );
    assert_eq!(
        phrase("jest --coverageDirectory cov src"),
        "run the tests in src"
    );
    assert_eq!(phrase("oxlint --format json src"), "lint src with oxlint");
    assert_eq!(phrase("eslint --cache-file .c src"), "lint src with eslint");
    assert_eq!(
        phrase("biome check --indent-style space --write src"),
        "check and fix src with biome"
    );
    assert_eq!(phrase("bun test --seed 3 src"), "run the tests in src");
    assert_eq!(phrase("bun test --bail src"), "run the tests in src");
    assert_eq!(
        phrase("uv add --editable ./pkg"),
        "add `./pkg` to the dependencies"
    );
    assert_eq!(
        phrase("uv pip install -e ./pkg"),
        "install `./pkg` (editable)"
    );
    assert_eq!(
        phrase("uv venv -c out"),
        "create a virtual environment in out, replacing an existing one"
    );
    assert_eq!(phrase("uv python install -f 3.14"), "install Python 3.14");
}

// ------------------------------------------------------------------ more cargo and uv

fn unknown_dev(cmd: &str) {
    assert_eq!(category(cmd), None, "{cmd}: {}", phrase(cmd));
}

fn files_at(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/w")).files()
}

#[test]
fn more_cargo_subcommands() {
    assert_eq!(phrase("cargo fetch -q"), "download the dependencies");
    assert_eq!(category("cargo fetch -q"), Some(Category::Fetch));
    assert_eq!(phrase("cargo generate-lockfile"), "generate Cargo.lock");
    assert_eq!(category("cargo generate-lockfile"), Some(Category::Edit));
    let cmd = "cargo metadata --no-deps --format-version 1";
    assert_eq!(
        phrase(cmd),
        "print the package metadata as JSON (without dependencies)"
    );
    assert_eq!(category(cmd), Some(Category::Print));
    assert_eq!(
        phrase("cargo metadata --locked --offline --format-version 1"),
        "print the package metadata as JSON"
    );
    assert_eq!(
        phrase("cargo search serde --limit 3"),
        "search crates.io for `serde`"
    );
    assert_eq!(category("cargo search serde"), Some(Category::Fetch));
    assert_eq!(
        phrase("cargo info -q aho-corasick"),
        "show information about the crate `aho-corasick`"
    );
    assert_eq!(category("cargo info serde"), Some(Category::Fetch));
    let cmd = "cargo new --lib demo -q --vcs none";
    assert_eq!(phrase(cmd), "create the Cargo package demo (library)");
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files_at(cmd).written, ["/w/demo"]);
    assert_eq!(
        phrase("cargo init -q --name probe"),
        "create a Cargo package in the current folder"
    );
    assert_eq!(
        files_at("cargo init -q --name probe").written,
        Vec::<String>::new()
    );
    assert_eq!(files_at("cargo init tools/x").written, ["/w/tools/x"]);
    let cmd = "cargo fix -q --workspace --all-features --all-targets";
    assert_eq!(
        phrase(cmd),
        "apply the compiler's fix suggestions to the workspace"
    );
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(
        phrase("cargo fix --edition --allow-dirty"),
        "migrate the project to the next edition"
    );
    let cmd = "cargo package --list --allow-dirty";
    assert_eq!(phrase(cmd), "list the files that would be packaged");
    assert_eq!(category(cmd), Some(Category::Find));
    assert_eq!(
        phrase("cargo package -p core"),
        "package the crate `core` into a .crate file"
    );
    assert_eq!(category("cargo package"), Some(Category::Archive));
    // Options of these subcommands not in their `--help` leave them unknown.
    unknown_dev("cargo fetch --frob");
    unknown_dev("cargo new --frob x");
    unknown_dev("cargo new");
    unknown_dev("cargo metadata --manifest-path");
    unknown_dev("cargo search");
}

#[test]
fn more_uv_subcommands() {
    assert_eq!(
        phrase("uv pip check"),
        "check that the installed packages have compatible dependencies"
    );
    assert_eq!(category("uv pip check"), Some(Category::Other));
    let cmd = "uv pip tree --invert --package orjson";
    assert_eq!(
        phrase(cmd),
        "show the dependency tree of `orjson` (inverted)"
    );
    assert_eq!(category(cmd), Some(Category::Print));
    let cmd = "uv pip compile -q requirements.in -o requirements.txt --python-version 3.14";
    assert_eq!(
        phrase(cmd),
        "pin the requirements in requirements.in to requirements.txt"
    );
    assert_eq!(category(cmd), Some(Category::Fetch));
    assert_eq!(files_at(cmd).read, ["/w/requirements.in"]);
    assert_eq!(files_at(cmd).written, ["/w/requirements.txt"]);
    assert_eq!(
        phrase("uv pip compile -q --no-header pyproject.toml"),
        "pin the requirements in pyproject.toml"
    );
    assert_eq!(
        shlens::parse("printf 'httpx\\n' | uv pip compile -q - -p 3.14").steps()[1].phrase,
        "pin the requirements in the input"
    );
    // uv has no `pip index` or `pip download`.
    unknown_dev("uv pip index versions httpx");
    unknown_dev("uv pip download httpx");
    // `--directory`: the paths are relative to that folder.
    assert_eq!(
        files_at("uv --directory sub pip compile req.in -o req.txt").written,
        ["/w/sub/req.txt"]
    );

    let cmd = "uv export --all-extras --no-hashes -o requirements.txt";
    assert_eq!(
        phrase(cmd),
        "export the locked dependencies to requirements.txt"
    );
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files_at(cmd).written, ["/w/requirements.txt"]);
    let cmd = "uv export --no-group dev";
    assert_eq!(phrase(cmd), "print the locked dependencies as requirements");
    assert_eq!(category(cmd), Some(Category::Print));
    assert_eq!(phrase("uv help add"), "show the help of `uv add`");
    assert_eq!(phrase("uv help"), "show the help of `uv`");
    assert_eq!(category("uv help lock"), Some(Category::Print));
    assert_eq!(phrase("uv cache dir"), "print the uv cache folder");
    assert_eq!(category("uv cache dir"), Some(Category::Print));
}

#[test]
fn uv_pip_compile_reads_only_documented_options() {
    // Hidden options (`--python-preference`) take a value: not a requirements file.
    assert_eq!(
        files_at("uv pip compile --python-preference only-managed requirements.in").read,
        ["/w/requirements.in"]
    );
    unknown_dev("uv pip compile --frob requirements.in");
    assert_eq!(
        phrase("uv pip compile -q --universal --generate-hashes requirements.in"),
        "pin the requirements in requirements.in"
    );
}
