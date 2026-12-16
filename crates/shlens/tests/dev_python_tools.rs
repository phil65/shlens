//! The other tools of the Python stack: package managers, task runners, servers,
//! profilers, linters and build tools. Each reads its complete option table; an option
//! it doesn't know leaves the command unknown.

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

// ------------------------------------------------------------------ poetry

#[test]
fn poetry() {
    assert_eq!(
        phrase("poetry install"),
        "install the project's dependencies with poetry"
    );
    assert_eq!(category("poetry install"), Some(Category::Fetch));
    assert_eq!(
        phrase("poetry install --no-root --with docs"),
        "install the project's dependencies with poetry"
    );
    assert_eq!(
        phrase("poetry install --dry-run"),
        "check what installing the project's dependencies with poetry would do"
    );
    assert_eq!(
        phrase("poetry sync"),
        "install exactly the locked dependencies with poetry, removing others"
    );
    assert_eq!(
        phrase("poetry add httpx"),
        "add `httpx` to the dependencies with poetry"
    );
    assert_eq!(category("poetry add httpx"), Some(Category::Edit));
    assert_eq!(
        phrase("poetry add -G dev pytest"),
        "add `pytest` to the dependency group `dev` with poetry"
    );
    assert_eq!(
        phrase("poetry remove -D pytest"),
        "remove `pytest` from the dev dependencies with poetry"
    );
    assert_eq!(phrase("poetry lock"), "update the lock file with poetry");
    assert_eq!(
        phrase("poetry update"),
        "upgrade the dependencies with poetry"
    );
    assert_eq!(phrase("poetry update httpx"), "upgrade `httpx` with poetry");
    assert_eq!(phrase("poetry build"), "build the package with poetry");
    let cmd = "poetry build -o build/dist";
    assert_eq!(phrase(cmd), "build the package with poetry into build/dist");
    assert_eq!(written(cmd), ["build/dist"]);
    assert_eq!(phrase("poetry publish"), "publish the package with poetry");
    assert_eq!(category("poetry publish"), Some(Category::Send));
    assert_eq!(read("poetry publish --dist-dir build/dist"), ["build/dist"]);
    assert_eq!(
        phrase("poetry publish --dry-run"),
        "check what publishing the package with poetry would do"
    );
    assert_eq!(phrase("poetry show --tree"), "show the dependency tree");
    assert_eq!(phrase("poetry show httpx"), "show the package `httpx`");
    assert_eq!(phrase("poetry version"), "print the project version");
    assert_eq!(
        phrase("poetry version minor"),
        "bump the project version (minor)"
    );
    assert_eq!(
        phrase("poetry version 1.2.0"),
        "set the project version to 1.2.0"
    );
    assert_eq!(
        phrase("poetry check --lock"),
        "check the project configuration with poetry"
    );
    assert_eq!(phrase("poetry new web1"), "create a Python project in web1");
    assert_eq!(written("poetry new web1"), ["web1"]);
    assert_eq!(phrase("poetry env info"), "show the poetry environment");
    assert_eq!(
        phrase("poetry env remove --all"),
        "remove the poetry environments"
    );
    assert_eq!(
        phrase("poetry cache clear --all pypi"),
        "clear the poetry cache `pypi`"
    );
    assert_eq!(phrase("poetry self update"), "update poetry");
    // `-C`: the paths are relative to that folder.
    let cmd = "poetry -C web1 build -o dist";
    assert_eq!(written(cmd), ["web1/dist"]);
    assert_eq!(
        phrase(cmd),
        "build the package with poetry into dist, in web1"
    );
    assert_eq!(phrase("poetry --version"), "print the poetry version");
    assert_eq!(phrase("poetry add --help"), "show the help of `poetry add`");
    unknown("poetry install --frobnicate");
    unknown("poetry frobnicate");
    unknown("poetry install -G=dev");
}

// ------------------------------------------------------------------ pdm

#[test]
fn pdm() {
    assert_eq!(
        phrase("pdm install"),
        "install the project's dependencies with pdm"
    );
    assert_eq!(
        phrase("pdm sync --clean"),
        "install the locked dependencies with pdm, removing others"
    );
    assert_eq!(
        phrase("pdm add httpx"),
        "add `httpx` to the dependencies with pdm"
    );
    assert_eq!(
        phrase("pdm add -d pytest"),
        "add `pytest` to the dev dependencies with pdm"
    );
    assert_eq!(
        phrase("pdm add -dG test pytest"),
        "add `pytest` to the dependency group `test` with pdm"
    );
    assert_eq!(
        phrase("pdm remove httpx"),
        "remove `httpx` from the dependencies with pdm"
    );
    assert_eq!(phrase("pdm lock"), "update the lock file with pdm");
    assert_eq!(
        phrase("pdm lock --check"),
        "check that the lock file is up to date"
    );
    assert_eq!(phrase("pdm update"), "upgrade the dependencies with pdm");
    let cmd = "pdm build -d build/dist";
    assert_eq!(phrase(cmd), "build the package with pdm into build/dist");
    assert_eq!(written(cmd), ["build/dist"]);
    assert_eq!(
        phrase("pdm publish"),
        "build and publish the package with pdm"
    );
    assert_eq!(
        phrase("pdm publish --no-build"),
        "publish the package with pdm"
    );
    let cmd = "pdm export -o requirements.txt";
    assert_eq!(
        phrase(cmd),
        "export the locked dependencies to requirements.txt"
    );
    assert_eq!(written(cmd), ["requirements.txt"]);
    assert_eq!(phrase("pdm list"), "list the installed packages");
    assert_eq!(phrase("pdm run test"), "run `test` with pdm");
    assert_eq!(phrase("pdm run test -x"), "run `test -x` with pdm");
    assert_eq!(phrase("pdm run -l"), "list the pdm scripts");
    assert_eq!(phrase("pdm --version"), "print the pdm version");
    // argparse: unambiguous abbreviations.
    assert_eq!(
        phrase("pdm install --frozen"),
        "install the project's dependencies with pdm"
    );
    unknown("pdm install --frobnicate");
    unknown("pdm frobnicate");
}

// ------------------------------------------------------------------ pixi

#[test]
fn pixi() {
    assert_eq!(phrase("pixi install"), "install the pixi environment");
    assert_eq!(
        phrase("pixi install -e test"),
        "install the pixi environment `test`"
    );
    assert_eq!(
        phrase("pixi add numpy"),
        "add `numpy` to the pixi dependencies"
    );
    assert_eq!(
        phrase("pixi add --pypi httpx"),
        "add `httpx` to the pixi dependencies (PyPI)"
    );
    assert_eq!(
        phrase("pixi remove numpy"),
        "remove `numpy` from the pixi dependencies"
    );
    assert_eq!(
        phrase("pixi run test"),
        "run `test` in the pixi environment"
    );
    assert_eq!(
        phrase("pixi run -e py314 test -x"),
        "run `test -x` in the pixi environment `py314`"
    );
    assert_eq!(
        phrase("pixi shell"),
        "start a shell in the pixi environment"
    );
    assert_eq!(
        phrase("pixi global install ruff"),
        "install `ruff` globally with pixi"
    );
    assert_eq!(category("pixi global install ruff"), Some(Category::Fetch));
    // `pixi exec`: a runner.
    assert_eq!(
        phrase("pixi exec ruff check src"),
        "lint src with ruff, via pixi"
    );
    assert_eq!(
        phrase("pixi exec --spec ruff=0.17 ruff check src"),
        "lint src with ruff, via pixi from `ruff=0.17`"
    );
    unknown("pixi exec --frobnicate ruff check");
    unknown("pixi add --frobnicate numpy");
    unknown("pixi frobnicate");
}
