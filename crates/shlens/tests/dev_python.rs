//! The Python tools read their options from the tools' complete tables: a value option's
//! value is never a path or a package, an option they don't know leaves the command
//! unknown, and the options that change what is read, written, installed or where it
//! runs are read.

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

fn read(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().read
}

fn written(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().written
}

#[track_caller]
fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

// ------------------------------------------------------------------ pytest

#[test]
fn pytest_values_are_no_paths() {
    assert_eq!(read("pytest --timeout 30 tests"), ["tests"]);
    assert_eq!(read("pytest -n auto --dist loadscope tests"), ["tests"]);
    assert_eq!(read("pytest --reruns 2 -p no:randomly tests"), ["tests"]);
    assert_eq!(read("pytest --randomly-seed 7 tests"), ["tests"]);
    assert_eq!(read("pytest --benchmark-min-rounds 3 tests"), ["tests"]);
    assert_eq!(read("pytest --asyncio-mode auto tests"), ["tests"]);
    assert_eq!(read("pytest -W error::DeprecationWarning tests"), ["tests"]);
    assert_eq!(
        phrase("pytest -k=login tests"),
        "run the tests in tests matching `login`"
    );
    assert_eq!(phrase("pytest -klogin"), "run the tests matching `login`");
    assert_eq!(
        phrase("pytest -xvs tests"),
        "run the tests in tests, stop at the first failure"
    );
    assert_eq!(
        phrase("pytest --maxfail 3 tests"),
        "run the tests in tests, stop after 3 failures"
    );
}

#[test]
fn pytest_unknown_options() {
    // No abbreviations (pytest turns them off), no plugin it doesn't know, no option as
    // a value (argparse refuses it).
    unknown("pytest --exitf tests");
    unknown("pytest --frobnicate tests");
    unknown("pytest -k -x tests");
    unknown("pytest --html=report.html tests");
    unknown("pytest -Z");
}

#[test]
fn pytest_files_written_and_read() {
    let cmd = "pytest --junitxml=build/junit.xml tests";
    assert_eq!(written(cmd), ["build/junit.xml"]);
    assert_eq!(
        phrase(cmd),
        "run the tests in tests, writing a JUnit report to build/junit.xml"
    );
    let cmd = "pytest --cov=src --cov-report=xml:build/cov.xml --cov-report term";
    assert_eq!(written(cmd), ["build/cov.xml"]);
    assert_eq!(
        phrase(cmd),
        "run the tests, writing coverage reports to build/cov.xml"
    );
    assert!(written("pytest --cov --cov-report html").is_empty());
    assert!(written("pytest --cov-report term-missing:skip-covered").is_empty());
    let cmd = "pytest --basetemp build/tmp tests";
    assert_eq!(written(cmd), ["build/tmp"]);
    assert_eq!(
        phrase(cmd),
        "run the tests in tests, in the temporary folder build/tmp (emptied first)"
    );
    assert_eq!(read("pytest -c ci.ini tests"), ["tests", "ci.ini"]);
    assert_eq!(read("pytest --config-file=ci.ini"), ["ci.ini"]);
    assert_eq!(
        written("pytest --log-file build/run.log"),
        ["build/run.log"]
    );
    assert_eq!(written("pytest --debug"), ["pytestdebug.log"]);
    assert_eq!(
        written("pytest --debug=build/debug.log"),
        ["build/debug.log"]
    );
    assert_eq!(
        written("pytest --benchmark-json build/bench.json"),
        ["build/bench.json"]
    );
}

#[test]
fn pytest_modes() {
    assert_eq!(phrase("pytest --co -q tests"), "list the tests in tests");
    assert_eq!(category("pytest --co"), Some(Category::RunCode));
    assert_eq!(
        phrase("pytest --fixtures"),
        "list the fixtures of the tests"
    );
    assert_eq!(phrase("pytest --markers"), "list the markers of the tests");
    assert_eq!(phrase("pytest --cache-show"), "show the pytest cache");
    assert_eq!(category("pytest --cache-show"), Some(Category::Print));
    assert_eq!(
        phrase("pytest --cache-clear tests"),
        "run the tests in tests, clearing the cache first"
    );
    assert_eq!(
        phrase("pytest --snapshot-update tests"),
        "run the tests in tests, updating the snapshots"
    );
    assert_eq!(
        phrase("pytest --inline-snapshot=fix tests"),
        "run the tests in tests, changing the inline snapshots in the code (`fix`)"
    );
    assert_eq!(
        phrase("pytest --inline-snapshot create,report"),
        "run the tests, changing the inline snapshots in the code (`create,report`)"
    );
    assert_eq!(
        phrase("pytest --inline-snapshot=report tests"),
        "run the tests in tests"
    );
    assert_eq!(
        phrase("pytest -f tests"),
        "run the tests in tests in watch mode"
    );
    assert_eq!(phrase("pytest --pyargs web1"), "run the tests in `web1`");
    assert!(read("pytest --pyargs web1").is_empty());
    assert_eq!(phrase("pytest -V"), "print the pytest version");
    assert_eq!(phrase("pytest -h"), "show the help of `pytest`");
}

// ------------------------------------------------------------------ ruff

#[test]
fn ruff_check_options() {
    assert_eq!(read("ruff check --select E501 src"), ["src"]);
    unknown("ruff check --frobnicate src");
    unknown("ruff check --fix=true src");
    unknown("ruff check --select -E src");
    let cmd = "ruff check --output-file build/lint.txt src";
    assert_eq!(written(cmd), ["build/lint.txt"]);
    assert_eq!(
        phrase(cmd),
        "lint src with ruff, writing the report to build/lint.txt"
    );
    assert_eq!(
        read("ruff check --config ruff.toml src"),
        ["src", "ruff.toml"]
    );
    assert_eq!(
        read("ruff --config ruff.toml check src"),
        ["src", "ruff.toml"]
    );
    assert_eq!(read("ruff check --config 'line-length = 100' src"), ["src"]);
    assert_eq!(
        phrase("ruff check --fix --unsafe-fixes src"),
        "lint and fix src with ruff (unsafe fixes too)"
    );
    assert_eq!(
        phrase("ruff check --fix --no-fix src"),
        "lint src with ruff"
    );
    assert_eq!(
        phrase("ruff check -w src"),
        "lint src with ruff in watch mode"
    );
    let cmd = "ruff check --add-noqa src";
    assert_eq!(
        phrase(cmd),
        "add `noqa` comments for the ruff findings in src"
    );
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(written(cmd), ["src"]);
    assert_eq!(
        phrase("ruff check --add-noqa=legacy src"),
        "add `noqa` comments for the ruff findings in src"
    );
    assert_eq!(
        phrase("ruff check --show-settings src"),
        "show the ruff settings for src"
    );
    assert_eq!(
        phrase("ruff check --show-files"),
        "list the files ruff would lint in the current folder"
    );
    assert_eq!(
        phrase("ruff check --stdin-filename notes.py"),
        "lint the input with ruff"
    );
    assert!(
        read("ruff check --stdin-filename notes.py < notes.py")
            .iter()
            .all(|f| f == "notes.py")
    );
    assert_eq!(
        category("ruff check --fix --stdin-filename notes.py"),
        Some(Category::Transform)
    );
    assert_eq!(phrase("ruff -q check src"), "lint src with ruff");
    assert_eq!(phrase("ruff check --help"), "show the help of `ruff check`");
}

#[test]
fn ruff_format_options() {
    assert_eq!(read("ruff format --line-length 100 src"), ["src"]);
    assert_eq!(read("ruff format --range 1:10 src/a.py"), ["src/a.py"]);
    unknown("ruff format --fix src");
    assert_eq!(
        phrase("ruff format --stdin-filename notes.py"),
        "format the input with ruff"
    );
    assert_eq!(
        phrase("ruff format --diff src"),
        "check the formatting of src with ruff"
    );
}

#[test]
fn ruff_subcommands() {
    assert_eq!(phrase("ruff rule E501"), "explain the ruff rule `E501`");
    assert_eq!(phrase("ruff rule --all"), "explain all ruff rules");
    assert_eq!(phrase("ruff config"), "list the ruff settings");
    assert_eq!(
        phrase("ruff config lint.select"),
        "explain the ruff setting `lint.select`"
    );
    assert_eq!(phrase("ruff linter"), "list the linters ruff implements");
    assert_eq!(
        phrase("ruff clean"),
        "clear the ruff caches in the current folder and below"
    );
    assert_eq!(category("ruff clean"), Some(Category::Delete));
    assert_eq!(phrase("ruff server"), "start the ruff language server");
    assert_eq!(
        phrase("ruff analyze graph src"),
        "show the import graph of src"
    );
    assert_eq!(phrase("ruff version"), "print the ruff version");
    assert_eq!(phrase("ruff help format"), "show the help of `ruff format`");
    unknown("ruff");
    unknown("ruff src");
    unknown("ruff rule");
    unknown("ruff analyze");
}

// ------------------------------------------------------------------ ty, mypy, pyright

#[test]
fn ty_options() {
    assert_eq!(read("ty check --python .venv src"), ["src"]);
    assert_eq!(
        read("ty check --config-file ci/ty.toml src"),
        ["src", "ci/ty.toml"]
    );
    assert_eq!(read("ty check -c 'rules.x = \"ignore\"' src"), ["src"]);
    unknown("ty check --frobnicate src");
    unknown("ty -q check");
    let cmd = "ty check --fix src";
    assert_eq!(phrase(cmd), "type-check and fix src with ty");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(written(cmd), ["src"]);
    let cmd = "ty check --add-ignore src";
    assert_eq!(
        phrase(cmd),
        "add `ty: ignore` comments for the ty findings in src"
    );
    assert_eq!(written(cmd), ["src"]);
    assert_eq!(phrase("ty check --project web1"), "type-check web1 with ty");
    assert_eq!(
        phrase("ty check --watch"),
        "type-check the current folder with ty in watch mode"
    );
    let cmd = "ty check --baseline ci/baseline.json --update-baseline";
    assert_eq!(
        phrase(cmd),
        "type-check the current folder with ty, updating the baseline"
    );
    assert_eq!(written(cmd), ["ci/baseline.json"]);
    assert_eq!(phrase("ty server"), "start the ty language server");
    assert_eq!(phrase("ty version"), "print the ty version");
    assert_eq!(phrase("ty explain rule"), "explain all ty rules");
    assert_eq!(
        phrase("ty explain rule unresolved-import"),
        "explain the ty rule `unresolved-import`"
    );
    assert_eq!(phrase("ty check --help"), "show the help of `ty check`");
    assert_eq!(phrase("ty -V"), "print the ty version");
}

#[test]
fn mypy_options() {
    assert_eq!(read("mypy --python-version 3.14 src"), ["src"]);
    assert_eq!(read("mypy --exclude build src"), ["src"]);
    assert_eq!(
        read("mypy --config-file ci/mypy.ini src"),
        ["src", "ci/mypy.ini"]
    );
    // argparse takes unambiguous abbreviations.
    assert_eq!(
        phrase("mypy --no-implicit-re src"),
        "type-check src with mypy"
    );
    unknown("mypy --frobnicate src");
    // Ambiguous: `--no-warn-no-return`, `--no-warn-unused-ignores`, …
    unknown("mypy --no-warn src");
    let cmd = "mypy --install-types --non-interactive src";
    assert_eq!(
        phrase(cmd),
        "type-check src with mypy, installing the missing stub packages"
    );
    assert_eq!(category(cmd), Some(Category::Fetch));
    let cmd = "mypy --junit-xml build/mypy.xml --html-report build/mypy src";
    assert_eq!(written(cmd), ["build/mypy.xml", "build/mypy"]);
    assert_eq!(
        phrase(cmd),
        "type-check src with mypy, writing reports to build/mypy.xml and build/mypy"
    );
    assert_eq!(
        read("mypy --shadow-file src/a.py tmp/a.py src"),
        ["src", "tmp/a.py"]
    );
    assert_eq!(
        phrase("mypy -c 'x: int = 1'"),
        "type-check the given code with mypy"
    );
    assert!(written("mypy --cache-dir=/dev/null src").is_empty());
}

#[test]
fn pyright_options() {
    assert_eq!(read("pyright --pythonversion 3.14 src"), ["src"]);
    assert_eq!(
        read("pyright -p ci/pyrightconfig.json src"),
        ["src", "ci/pyrightconfig.json"]
    );
    unknown("pyright --frobnicate src");
    unknown("pyright --writebaseline src");
    assert_eq!(
        phrase("pyright --outputjson src"),
        "type-check src with pyright"
    );
    let cmd = "pyright --createstub httpx";
    assert_eq!(phrase(cmd), "create type stubs for `httpx` with pyright");
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(
        phrase("pyright --verifytypes web1"),
        "check the type completeness of `web1` with pyright"
    );
    assert_eq!(
        phrase("basedpyright --writebaseline src"),
        "type-check src with basedpyright, updating the baseline"
    );
    assert_eq!(
        written("basedpyright --gitlabcodequality build/quality.json"),
        ["build/quality.json"]
    );
    assert_eq!(
        phrase("pyright -w src"),
        "type-check src with pyright in watch mode"
    );
    unknown("pyright -");
}

// ------------------------------------------------------------------ prek, pre-commit, duty

#[test]
fn prek_subcommands() {
    assert_eq!(
        phrase("prek run --last-commit"),
        "run the pre-commit hooks on the files of the last commit"
    );
    assert_eq!(
        phrase("prek run --from-ref main --to-ref HEAD"),
        "run the pre-commit hooks on the files changed since `main`"
    );
    assert_eq!(
        phrase("prek run -d src ruff"),
        "run the pre-commit hook `ruff` on the files in src"
    );
    assert_eq!(
        phrase("prek run --dry-run"),
        "list the pre-commit hooks without running them"
    );
    assert_eq!(read("prek run -c ci/hooks.yaml"), ["ci/hooks.yaml"]);
    assert_eq!(
        phrase("prek validate-config"),
        "validate the pre-commit configuration"
    );
    assert_eq!(
        read("prek validate-config ci/hooks.yaml"),
        ["ci/hooks.yaml"]
    );
    assert_eq!(phrase("prek cache clean"), "clear the prek cache");
    assert_eq!(phrase("prek cache dir"), "print the prek cache folder");
    assert_eq!(phrase("prek gc"), "remove unused data from the prek cache");
    assert_eq!(category("prek clean"), Some(Category::Delete));
    assert_eq!(phrase("prek uninstall"), "remove the git hooks");
    assert_eq!(
        phrase("prek install --prepare-hooks"),
        "install the git hooks and prepare the hook environments"
    );
    assert_eq!(
        phrase("prek prepare-hooks"),
        "prepare the environments of the hooks"
    );
    assert_eq!(
        phrase("prek update --check"),
        "check for newer hook versions"
    );
    assert_eq!(phrase("prek self update"), "update prek");
    assert_eq!(phrase("prek -V"), "print the prek version");
    unknown("prek --frobnicate");
    unknown("prek run --frobnicate");
    unknown("prek exec ruff -- ruff check");
}

#[test]
fn pre_commit_subcommands() {
    assert_eq!(
        phrase("pre-commit install --install-hooks"),
        "install the git hooks and prepare the hook environments"
    );
    assert_eq!(phrase("pre-commit clean"), "clear the pre-commit cache");
    assert_eq!(
        phrase("pre-commit gc"),
        "remove unused repositories from the pre-commit cache"
    );
    assert_eq!(
        phrase("pre-commit run -a"),
        "run the pre-commit hooks on all files"
    );
    assert_eq!(
        phrase("pre-commit run --all"),
        "run the pre-commit hooks on all files"
    );
    assert_eq!(read("pre-commit run -c ci/hooks.yaml"), ["ci/hooks.yaml"]);
    assert_eq!(
        phrase("pre-commit --version"),
        "print the pre-commit version"
    );
    // pre-commit has no options before the subcommand but `-h` and `-V`.
    unknown("pre-commit -c ci/hooks.yaml install");
    unknown("pre-commit run ruff mypy");
    unknown("pre-commit run --frobnicate");
}

#[test]
fn duty_options() {
    assert_eq!(read("duty -d ci/duties.py lint"), ["ci/duties.py"]);
    assert_eq!(phrase("duty -q lint"), "run the duty task `lint`");
    assert_eq!(
        phrase("duty --help lint"),
        "show the help of the duty task `lint`"
    );
    assert_eq!(phrase("duty -V"), "print the duty version");
    unknown("duty --frobnicate lint");
    unknown("duty --install-completion");
}

// ------------------------------------------------------------------ uv

#[test]
fn uv_values_are_no_operands() {
    assert_eq!(
        phrase("uv add --bounds major httpx"),
        "add `httpx` to the dependencies"
    );
    assert_eq!(
        phrase("uv add --marker 'python_version < \"3.15\"' httpx"),
        "add `httpx` to the dependencies"
    );
    assert_eq!(
        phrase("uv pip install --python-version 3.14 httpx"),
        "install `httpx`"
    );
    assert_eq!(
        phrase("uv sync --frozen"),
        "install the project's dependencies"
    );
    assert_eq!(
        phrase("uv sync --no-frozen --compile"),
        "install the project's dependencies"
    );
    assert_eq!(
        phrase("uv --preview sync"),
        "install the project's dependencies"
    );
    assert_eq!(
        phrase("uv --python-preference only-managed sync"),
        "install the project's dependencies"
    );
    unknown("uv sync --frobnicate");
    unknown("uv --frobnicate sync");
    unknown("uv sync --frozen=1");
    unknown("uv sync extra");
    unknown("uv --frozen sync");
    unknown("uv lock --python -p");
}

#[test]
fn uv_project_options() {
    assert_eq!(
        phrase("uv sync --locked"),
        "install the project's dependencies"
    );
    assert_eq!(
        phrase("uv sync --check"),
        "check that the environment has the locked dependencies"
    );
    assert_eq!(
        phrase("uv sync --dry-run"),
        "check what installing the project's dependencies would do"
    );
    let cmd = "uv sync --script tools/gen.py";
    assert_eq!(
        phrase(cmd),
        "install the dependencies of the script tools/gen.py"
    );
    assert_eq!(read(cmd), ["tools/gen.py"]);
    assert_eq!(
        phrase("uv sync --package web1"),
        "install the dependencies of the package `web1`"
    );
    let cmd = "uv add --script tools/gen.py httpx";
    assert_eq!(
        phrase(cmd),
        "add `httpx` to the dependencies of the script tools/gen.py"
    );
    assert_eq!(written(cmd), ["tools/gen.py"]);
    let cmd = "uv add -r requirements.txt";
    assert_eq!(
        phrase(cmd),
        "add the packages in requirements.txt to the dependencies"
    );
    assert_eq!(read(cmd), ["requirements.txt"]);
    let cmd = "uv lock --script tools/gen.py";
    assert_eq!(
        phrase(cmd),
        "update the lock file of the script tools/gen.py"
    );
    assert_eq!(written(cmd), ["tools/gen.py.lock"]);
    assert_eq!(
        phrase("uv lock --check-exists"),
        "check that the lock file exists"
    );
    assert_eq!(
        phrase("uv lock --dry-run"),
        "check what updating the lock file would do"
    );
    assert_eq!(
        phrase("uv version --bump patch --dry-run"),
        "show what bumping the project version (patch) would give"
    );
    assert_eq!(
        phrase("uv version 1.2.0 --package web1"),
        "set the project version of the package `web1` to 1.2.0"
    );
    assert_eq!(
        phrase("uv tree --package web1 --invert"),
        "show the dependency tree of the package `web1` (inverted)"
    );
    assert_eq!(
        phrase("uv sync --project web1"),
        "install the project's dependencies, for the project in web1"
    );
}

#[test]
fn uv_directory_moves_the_paths() {
    let cmd = "uv --directory web1 export -o requirements.txt";
    assert_eq!(
        phrase(cmd),
        "export the locked dependencies to requirements.txt, in web1"
    );
    assert_eq!(written(cmd), ["web1/requirements.txt"]);
    let cmd = "uv export --directory=web1 --output-file requirements.txt";
    assert_eq!(written(cmd), ["web1/requirements.txt"]);
    assert_eq!(
        phrase("uv --directory web1 sync"),
        "install the project's dependencies, in web1"
    );
    let cmd = "uv --directory web1 pip compile requirements.in -o requirements.txt";
    assert_eq!(read(cmd), ["web1/requirements.in"]);
    assert_eq!(written(cmd), ["web1/requirements.txt"]);
    unknown("uv --directory $D sync");
}

#[test]
fn uv_build_and_publish() {
    let cmd = "uv build -o build/dist";
    assert_eq!(phrase(cmd), "build the package into build/dist");
    assert_eq!(written(cmd), ["build/dist"]);
    assert_eq!(phrase("uv build --wheel"), "build the package");
    assert_eq!(phrase("uv build web1"), "build the package in web1");
    assert_eq!(
        phrase("uv build --all-packages"),
        "build all workspace packages"
    );
    let cmd = "uv publish dist/web1-1.0.tar.gz";
    assert_eq!(phrase(cmd), "publish dist/web1-1.0.tar.gz");
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(read(cmd), ["dist/web1-1.0.tar.gz"]);
    assert_eq!(
        phrase("uv publish --index testpypi"),
        "publish the package to the index `testpypi`"
    );
    assert_eq!(
        phrase("uv publish --dry-run"),
        "check what publishing the package would do"
    );
    unknown("uv publish --frobnicate");
}

#[test]
fn uv_pip() {
    let cmd = "uv pip install --target build/lib httpx";
    assert_eq!(phrase(cmd), "install `httpx` into build/lib");
    assert_eq!(written(cmd), ["build/lib"]);
    assert_eq!(
        read("uv pip install -c constraints.txt httpx"),
        ["constraints.txt"]
    );
    assert_eq!(
        phrase("uv pip install --dry-run httpx"),
        "check what installing `httpx` would do"
    );
    let cmd = "uv pip sync requirements.txt";
    assert_eq!(
        phrase(cmd),
        "install exactly the packages in requirements.txt, removing others"
    );
    assert_eq!(read(cmd), ["requirements.txt"]);
    assert_eq!(
        phrase("uv pip uninstall -r requirements.txt"),
        "uninstall the packages in requirements.txt"
    );
    assert_eq!(phrase("uv pip freeze"), "list the installed packages");
    assert_eq!(
        phrase("uv pip list --outdated"),
        "list the outdated installed packages"
    );
    assert_eq!(
        phrase("uv pip show -f httpx"),
        "show the installed package `httpx`"
    );
    unknown("uv pip install --frobnicate httpx");
    unknown("uv pip download httpx");
}

#[test]
fn uv_other_subcommands() {
    assert_eq!(phrase("uv cache size"), "show the size of the uv cache");
    assert_eq!(phrase("uv cache prune --ci"), "prune the uv cache");
    assert_eq!(
        phrase("uv cache clean httpx"),
        "remove `httpx` from the uv cache"
    );
    assert_eq!(phrase("uv self version"), "print the uv version");
    assert_eq!(
        phrase("uv self update --dry-run"),
        "check what updating uv would do"
    );
    assert_eq!(phrase("uv self update 0.14.0"), "update uv to 0.14.0");
    assert_eq!(phrase("uv tool list"), "list the installed tools");
    assert_eq!(
        phrase("uv tool dir --bin"),
        "print the uv tool executable folder"
    );
    assert_eq!(
        phrase("uv tool update-shell"),
        "add the uv tool folder to the PATH in the shell configuration"
    );
    assert_eq!(category("uv tool update-shell"), Some(Category::Edit));
    assert_eq!(phrase("uv tool uninstall --all"), "uninstall all tools");
    assert_eq!(
        phrase("uv tool install -e ./web1"),
        "install the tool `./web1` (editable)"
    );
    assert_eq!(
        phrase("uv tool audit"),
        "check the installed tools for known vulnerabilities"
    );
    assert_eq!(
        phrase("uv python list --only-installed"),
        "list the Python versions"
    );
    assert_eq!(
        phrase("uv python dir"),
        "print the uv Python installation folder"
    );
    assert_eq!(phrase("uv python uninstall 3.12"), "uninstall Python 3.12");
    assert_eq!(
        phrase("uv python upgrade"),
        "upgrade the installed Python versions"
    );
    assert_eq!(
        phrase("uv python pin --rm"),
        "remove the Python version pin"
    );
    assert_eq!(phrase("uv python pin"), "print the Python version pin");
    assert_eq!(
        phrase("uv init --lib web1"),
        "create a Python project in web1"
    );
    let cmd = "uv init --script tools/gen.py";
    assert_eq!(phrase(cmd), "create the Python script tools/gen.py");
    assert_eq!(written(cmd), ["tools/gen.py"]);
    assert_eq!(phrase("uv format"), "format the project with ruff");
    assert_eq!(category("uv format"), Some(Category::Edit));
    assert_eq!(
        phrase("uv format --check"),
        "check the formatting of the project with ruff"
    );
    unknown("uv format -- src");
    assert_eq!(phrase("uv check"), "type-check the project with ty");
    assert_eq!(
        phrase("uv check --fix"),
        "type-check and fix the project with ty"
    );
    assert_eq!(
        phrase("uv audit"),
        "check the project's dependencies for known vulnerabilities"
    );
    assert_eq!(
        phrase("uv auth login example.org"),
        "log in to `example.org` with uv"
    );
    assert_eq!(
        phrase("uv auth token example.org"),
        "print the uv token for `example.org`"
    );
    assert_eq!(phrase("uv auth dir"), "print the uv credentials folder");
    assert_eq!(phrase("uv workspace list"), "list the workspace members");
    assert_eq!(
        phrase("uv workspace dir --package web1"),
        "print the folder of the workspace member `web1`"
    );
    assert_eq!(
        phrase("uv help pip install"),
        "show the help of `uv pip install`"
    );
    assert_eq!(
        phrase("uv pip install --help"),
        "show the help of `uv pip install`"
    );
    assert_eq!(phrase("uv -V"), "print the uv version");
    unknown("uv frobnicate");
    unknown("uv pip frobnicate");
    unknown("uv pip -x install httpx");
}

// ------------------------------------------------------------------ python -m

#[test]
fn python_module_tools() {
    assert_eq!(
        phrase("python -m pytest -q"),
        "run the tests, via `python -m`"
    );
    assert_eq!(
        phrase("python3 -m pytest tests -x"),
        "run the tests in tests, stop at the first failure, via `python3 -m`"
    );
    assert_eq!(
        read("python -m pytest -c ci.ini tests"),
        ["tests", "ci.ini"]
    );
    assert_eq!(
        phrase("python -m mypy src"),
        "type-check src with mypy, via `python -m`"
    );
    assert_eq!(
        phrase("python -m ruff check --fix src"),
        "lint and fix src with ruff, via `python -m`"
    );
    assert_eq!(
        phrase("uv run -m pytest tests"),
        "run the tests in tests, via `python -m`, via uv"
    );
    // A module that is no tool shlens knows, or an option of the tool it doesn't know.
    assert_eq!(
        phrase("python -m web1.cli serve"),
        "run the Python module `web1.cli serve`"
    );
    assert_eq!(
        phrase("python -m pytest --frobnicate"),
        "run the Python module `pytest --frobnicate`"
    );
}

// ------------------------------------------------------------------ hatch

#[test]
fn hatch_run_names_a_script_or_a_command() {
    // The word after `hatch run` may be a script of the project's hatch configuration:
    // what it runs is not known.
    assert_eq!(
        phrase("hatch run test"),
        "run `test` in a hatch environment"
    );
    assert_eq!(step("hatch run test").argv, ["hatch", "run", "test"]);
    assert_eq!(category("hatch run test"), Some(Category::RunCode));
    assert_eq!(
        phrase("hatch run lint:check src"),
        "run `check src` in the hatch environment `lint`"
    );
    assert_eq!(
        phrase("hatch -e docs run build"),
        "run `build` in the hatch environment `docs`"
    );
    assert_eq!(
        phrase("hatch run +py=3.14 test"),
        "run `test` in a hatch environment"
    );
    // `hatch run` has no options: a leading `-x` selects matrix variables.
    assert_eq!(
        phrase("hatch run -i py=3.14 pytest"),
        "run `py=3.14 pytest` in a hatch environment"
    );
    assert_eq!(
        phrase("hatch -p web1 run test"),
        "run `test` in a hatch environment, in the project `web1`"
    );
    assert!(shlens::parse("hatch run rm x").files().deleted.is_empty());
    unknown("hatch run");
    unknown("hatch --frobnicate run test");
}

#[test]
fn hatch_subcommands() {
    assert_eq!(phrase("hatch test"), "run the tests with hatch");
    assert_eq!(
        phrase("hatch test -a -c"),
        "run the tests with hatch in all environments, measuring coverage"
    );
    assert_eq!(
        phrase("hatch test -k login"),
        "run the tests with hatch with `-k login`"
    );
    let cmd = "hatch test --cover-xml --cover-xml-output build/cov.xml";
    assert_eq!(written(cmd), ["build/cov.xml"]);
    assert_eq!(
        phrase("hatch test --show"),
        "show the hatch test environments"
    );
    let cmd = "hatch fmt";
    assert_eq!(phrase(cmd), "format and lint-fix the project with hatch");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(
        phrase("hatch fmt --check"),
        "check the formatting and lint the project with hatch"
    );
    assert_eq!(category("hatch fmt --check"), Some(Category::Other));
    assert_eq!(
        phrase("hatch fmt src"),
        "format and lint-fix src with hatch"
    );
    assert_eq!(written("hatch fmt src"), ["src"]);
    unknown("hatch fmt --select E501 src");
    assert_eq!(phrase("hatch build"), "build the package with hatch");
    assert_eq!(
        phrase("hatch build -t wheel"),
        "build the package with hatch (`wheel`)"
    );
    let cmd = "hatch build build/dist";
    assert_eq!(phrase(cmd), "build the package with hatch into build/dist");
    assert_eq!(written(cmd), ["build/dist"]);
    assert_eq!(
        phrase("hatch clean"),
        "remove the build artifacts with hatch"
    );
    assert_eq!(category("hatch clean"), Some(Category::Delete));
    assert_eq!(phrase("hatch version"), "print the project version");
    assert_eq!(
        phrase("hatch version minor"),
        "bump the project version (minor)"
    );
    assert_eq!(
        phrase("hatch version 1.2.0"),
        "set the project version to 1.2.0"
    );
    assert_eq!(phrase("hatch publish"), "publish the package");
    assert_eq!(category("hatch publish"), Some(Category::Send));
    assert_eq!(
        read("hatch publish dist/web1-1.0.tar.gz"),
        ["dist/web1-1.0.tar.gz"]
    );
    assert_eq!(
        phrase("hatch shell"),
        "start a shell in a hatch environment"
    );
    assert_eq!(
        phrase("hatch env create docs"),
        "create the hatch environment `docs`"
    );
    assert_eq!(
        phrase("hatch env remove docs"),
        "remove the hatch environment `docs`"
    );
    assert_eq!(phrase("hatch env prune"), "remove all hatch environments");
    assert_eq!(phrase("hatch env show"), "list the hatch environments");
    assert_eq!(phrase("hatch status"), "show the hatch project status");
    assert_eq!(phrase("hatch new web1"), "create the Python project `web1`");
    assert_eq!(
        phrase("hatch new --init"),
        "turn the current folder into a hatch project"
    );
    assert_eq!(phrase("hatch python install 3.14"), "install Python 3.14");
    assert_eq!(phrase("hatch --version"), "print the hatch version");
    assert_eq!(
        phrase("hatch build --help"),
        "show the help of `hatch build`"
    );
    unknown("hatch frobnicate");
}

#[test]
fn python_stdlib_modules() {
    let cmd = "python -m venv .venv";
    assert_eq!(phrase(cmd), "create a virtual environment in .venv");
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(written(cmd), [".venv"]);
    assert_eq!(
        phrase("python3 -m venv --clear --upgrade-deps .venv"),
        "create a virtual environment in .venv, replacing an existing one"
    );
    // An option the module doesn't have: only "run the module".
    assert_eq!(
        phrase("python -m venv --frobnicate .venv"),
        "run the Python module `venv --frobnicate .venv`"
    );
    assert!(written("python -m venv --frobnicate .venv").is_empty());
    let cmd = "python -m http.server 8000";
    assert_eq!(
        phrase(cmd),
        "serve the current folder over HTTP on port 8000"
    );
    assert_eq!(
        phrase("python3 -m http.server -d build/site -b 127.0.0.1"),
        "serve build/site over HTTP on port 8000"
    );
    assert_eq!(
        read("python3 -m http.server --directory build/site"),
        ["build/site"]
    );
    let cmd = "python -m json.tool notes.json";
    assert_eq!(phrase(cmd), "pretty-print the JSON in notes.json");
    assert_eq!(read(cmd), ["notes.json"]);
    let cmd = "python -m json.tool --sort-keys notes.json out.json";
    assert_eq!(
        phrase(cmd),
        "pretty-print the JSON in notes.json to out.json"
    );
    assert_eq!(written(cmd), ["out.json"]);
    assert_eq!(
        shlens::parse("cat notes.json | python3 -m json.tool").steps()[1].phrase,
        "pretty-print the JSON from the input"
    );
    assert_eq!(phrase("python -m unittest"), "run the tests with unittest");
    assert_eq!(
        phrase("python -m unittest discover -s tests"),
        "run the tests in tests with unittest"
    );
    assert_eq!(
        phrase("python -m unittest tests.test_api"),
        "run the tests `tests.test_api` with unittest"
    );
    let cmd = "python -m compileall -q src";
    assert_eq!(phrase(cmd), "compile the Python files in src to bytecode");
    assert_eq!(read(cmd), ["src"]);
    assert_eq!(
        phrase("python -m py_compile src/a.py"),
        "compile src/a.py to bytecode"
    );
    assert_eq!(
        phrase("python -m zipfile -l web1.zip"),
        "list the contents of web1.zip"
    );
    let cmd = "python -m zipfile -e web1.zip build";
    assert_eq!(phrase(cmd), "extract web1.zip into build");
    assert_eq!(written(cmd), ["build"]);
    let cmd = "python -m zipfile -c web1.zip src notes.txt";
    assert_eq!(phrase(cmd), "pack src and notes.txt into web1.zip");
    assert_eq!(written(cmd), ["web1.zip"]);
}
