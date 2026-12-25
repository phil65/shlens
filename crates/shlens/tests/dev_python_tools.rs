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
    assert_eq!(
        phrase(cmd),
        "build the package with pdm into build/dist (emptied first)"
    );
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

// ------------------------------------------------------------------ tox, nox, coverage, twine

#[test]
fn tox_and_nox() {
    assert_eq!(phrase("tox"), "run the default tox environments");
    assert_eq!(category("tox"), Some(Category::RunCode));
    assert_eq!(
        phrase("tox -e py314,lint"),
        "run the tox environments `py314,lint`"
    );
    assert_eq!(
        phrase("tox run -e py314 -- -x tests"),
        "run the tox environment `py314` with `-x tests`"
    );
    assert_eq!(
        phrase("tox p -m test"),
        "run the tox environments labelled `test`"
    );
    assert_eq!(phrase("tox -l"), "list the tox environments");
    assert_eq!(phrase("tox list"), "list the tox environments");
    assert_eq!(read("tox -c ci/tox.ini -e lint"), ["ci/tox.ini"]);
    assert_eq!(
        written("tox run --result-json build/tox.json"),
        ["build/tox.json"]
    );
    assert_eq!(
        phrase("tox exec -e py314 -- python -V"),
        "run `python -V` in the tox environment `py314`"
    );
    assert_eq!(
        phrase("tox --recrea -e lint"),
        "run the tox environment `lint`"
    );
    unknown("tox --frobnicate");
    assert_eq!(phrase("nox"), "run the nox sessions");
    assert_eq!(
        phrase("nox -s tests lint"),
        "run the nox sessions `tests` and `lint`"
    );
    assert_eq!(
        phrase("nox -s tests -- -x"),
        "run the nox session `tests` with `-x`"
    );
    assert_eq!(
        phrase("nox -k 'not slow'"),
        "run the nox sessions matching `not slow`"
    );
    assert_eq!(phrase("nox -l"), "list the nox sessions");
    assert_eq!(read("nox -f ci/noxfile.py"), ["ci/noxfile.py"]);
    assert_eq!(
        phrase("nox --install-only -s tests"),
        "install the dependencies of the nox session `tests`"
    );
    unknown("nox --list-sess");
}

#[test]
fn coverage_and_twine() {
    assert_eq!(
        phrase("coverage run -m pytest -x"),
        "run the tests, stop at the first failure, via coverage"
    );
    assert_eq!(
        phrase("coverage run --branch tools/gen.py"),
        "run the Python script tools/gen.py, via coverage"
    );
    assert_eq!(phrase("coverage report -m"), "show the coverage report");
    assert_eq!(phrase("coverage html"), "write the HTML coverage report");
    let cmd = "coverage html -d build/htmlcov";
    assert_eq!(
        phrase(cmd),
        "write the HTML coverage report to build/htmlcov"
    );
    assert_eq!(written(cmd), ["build/htmlcov"]);
    let cmd = "coverage xml -o build/coverage.xml";
    assert_eq!(
        phrase(cmd),
        "write the XML coverage report to build/coverage.xml"
    );
    assert_eq!(written(cmd), ["build/coverage.xml"]);
    assert_eq!(phrase("coverage json"), "write the JSON coverage report");
    assert_eq!(
        phrase("coverage combine"),
        "combine the coverage data files"
    );
    assert_eq!(phrase("coverage erase"), "erase the coverage data");
    assert_eq!(category("coverage erase"), Some(Category::Delete));
    assert_eq!(
        read("coverage report --data-file build/.coverage"),
        ["build/.coverage"]
    );
    assert_eq!(
        phrase("coverage report --show-miss"),
        "show the coverage report"
    );
    unknown("coverage report --frobnicate");
    let cmd = "twine upload dist/*";
    assert_eq!(phrase(cmd), "upload dist/* to the package index");
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(
        phrase("twine upload -r testpypi dist/web1-1.0.tar.gz"),
        "upload dist/web1-1.0.tar.gz to the repository `testpypi`"
    );
    assert_eq!(
        phrase("twine check --strict dist/*"),
        "check the distributions dist/*"
    );
    assert_eq!(
        read("twine check dist/web1-1.0.tar.gz"),
        ["dist/web1-1.0.tar.gz"]
    );
    unknown("twine upload --frobnicate dist/*");
    unknown("twine upload");
}

// ------------------------------------------------------------------ servers, notebooks, migrations

#[test]
fn app_servers_run_code() {
    let cmd = "uvicorn web1.main:app --reload --port 8001";
    assert_eq!(
        phrase(cmd),
        "serve the app `web1.main:app` with uvicorn, reloading on changes"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(read("uvicorn main:app --env-file .env.test"), [".env.test"]);
    assert_eq!(
        phrase("uvicorn --app-dir src main:app"),
        "serve the app `main:app` with uvicorn, from src"
    );
    unknown("uvicorn --frobnicate main:app");
    unknown("uvicorn");
    assert_eq!(
        phrase("gunicorn -w 4 -b 0.0.0.0:8000 web1.wsgi:app"),
        "serve the app `web1.wsgi:app` with gunicorn"
    );
    assert_eq!(
        read("gunicorn -c ci/gunicorn.py web1.wsgi:app"),
        ["ci/gunicorn.py"]
    );
    assert_eq!(
        phrase("granian --interface asgi main:app"),
        "serve the app `main:app` with granian"
    );
    assert_eq!(
        phrase("hypercorn main:app --bind 0.0.0.0:8000"),
        "serve the app `main:app` with hypercorn"
    );
    assert_eq!(
        phrase("fastapi dev"),
        "serve the FastAPI app with fastapi, reloading on changes"
    );
    let cmd = "fastapi run src/main.py --port 80";
    assert_eq!(
        phrase(cmd),
        "serve the FastAPI app in src/main.py with fastapi"
    );
    assert_eq!(read(cmd), ["src/main.py"]);
    let cmd = "streamlit run app.py --server.port 8502";
    assert_eq!(phrase(cmd), "run the Streamlit app app.py");
    assert_eq!(read(cmd), ["app.py"]);
    assert_eq!(
        phrase("streamlit run app.py -- --limit 3"),
        "run the Streamlit app app.py with `--limit 3`"
    );
    unknown("streamlit run --frobnicate app.py");
}

#[test]
fn notebooks() {
    assert_eq!(
        phrase("marimo edit notes.py"),
        "edit the marimo notebook notes.py"
    );
    assert_eq!(category("marimo edit notes.py"), Some(Category::RunCode));
    assert_eq!(
        phrase("marimo run notes.py --port 2719"),
        "run the marimo notebook notes.py as an app"
    );
    let cmd = "marimo export html notes.py -o build/notes.html";
    assert_eq!(
        phrase(cmd),
        "export the marimo notebook notes.py as HTML to build/notes.html"
    );
    assert_eq!(written(cmd), ["build/notes.html"]);
    assert_eq!(read(cmd), ["notes.py"]);
    let cmd = "marimo convert notes.ipynb -o notes.py";
    assert_eq!(
        phrase(cmd),
        "convert notes.ipynb to a marimo notebook in notes.py"
    );
    assert_eq!(written(cmd), ["notes.py"]);
    assert_eq!(
        phrase("marimo check notes.py"),
        "check the marimo notebook notes.py"
    );
    assert_eq!(
        phrase("marimo check --fix notes.py"),
        "check and fix the marimo notebook notes.py"
    );
    assert_eq!(phrase("marimo --version"), "print the marimo version");
    let cmd = "jupyter nbconvert --to html notes.ipynb";
    assert_eq!(phrase(cmd), "convert notes.ipynb to `html`");
    assert_eq!(read(cmd), ["notes.ipynb"]);
    assert_eq!(category(cmd), Some(Category::Write));
    let cmd = "jupyter nbconvert --to notebook --execute --inplace notes.ipynb";
    assert_eq!(phrase(cmd), "run notes.ipynb and save the results in place");
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(written(cmd), ["notes.ipynb"]);
    assert_eq!(
        phrase("jupyter nbconvert --clear-output notes.ipynb"),
        "clear the outputs of notes.ipynb"
    );
    assert_eq!(
        written("jupyter nbconvert --to html --output-dir build notes.ipynb"),
        ["build"]
    );
    unknown("jupyter nbconvert --HTMLExporter.theme=dark notes.ipynb");
    assert_eq!(phrase("jupyter lab"), "start JupyterLab");
    assert_eq!(phrase("ipython"), "start IPython");
    assert_eq!(
        phrase("ipython tools/gen.py -x"),
        "run the Python script tools/gen.py with `-x`, with IPython"
    );
    assert_eq!(read("ipython tools/gen.py"), ["tools/gen.py"]);
}

#[test]
fn alembic() {
    let cmd = "alembic upgrade head";
    assert_eq!(phrase(cmd), "migrate the database to `head` with alembic");
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(
        phrase("alembic downgrade -1"),
        "migrate the database back to `-1` with alembic"
    );
    assert_eq!(
        phrase("alembic upgrade head --sql"),
        "print the SQL to migrate the database to `head` with alembic"
    );
    assert_eq!(
        phrase("alembic revision -m 'add users'"),
        "create the migration `add users` with alembic"
    );
    assert_eq!(
        category("alembic revision -m 'add users'"),
        Some(Category::Write)
    );
    assert_eq!(
        category("alembic revision --autogenerate -m 'add users'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        phrase("alembic current"),
        "show the current database revision with alembic"
    );
    assert_eq!(
        phrase("alembic history"),
        "show the migration history with alembic"
    );
    assert_eq!(
        read("alembic -c ci/alembic.ini upgrade head"),
        ["ci/alembic.ini"]
    );
    unknown("alembic upgrade --frobnicate head");
}

// ------------------------------------------------------------------ checkers, profilers, generators

#[test]
fn checkers() {
    assert_eq!(phrase("pyrefly check src"), "type-check src with pyrefly");
    assert_eq!(
        phrase("pyrefly check --suppress-errors src"),
        "type-check src with pyrefly, changing the ignore comments"
    );
    assert_eq!(written("pyrefly check --suppress-errors src"), ["src"]);
    assert_eq!(
        read("pyrefly check -c ci/pyrefly.toml"),
        [".", "ci/pyrefly.toml"]
    );
    unknown("pyrefly check --frobnicate");
    assert_eq!(
        phrase("ptw tests -- -x"),
        "run the tests in tests in watch mode with `-x`"
    );
    unknown("ptw --onfail 'notify-send x'");
    assert_eq!(
        phrase("pip-audit"),
        "check the installed packages for known vulnerabilities"
    );
    assert_eq!(category("pip-audit"), Some(Category::Fetch));
    assert_eq!(read("pip-audit -r requirements.txt"), ["requirements.txt"]);
    assert_eq!(
        phrase("pip-audit --fix"),
        "check the installed packages for known vulnerabilities, upgrading the vulnerable ones"
    );
    assert_eq!(
        phrase("bandit -r src"),
        "scan src for security issues with bandit"
    );
    assert_eq!(
        written("bandit -r src -f json -o build/bandit.json"),
        ["build/bandit.json"]
    );
    assert_eq!(
        phrase("vulture src"),
        "find unused code in src with vulture"
    );
    assert_eq!(
        phrase("codespell src"),
        "check the spelling in src with codespell"
    );
    let cmd = "codespell -w src";
    assert_eq!(phrase(cmd), "fix the spelling in src with codespell");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(written(cmd), ["src"]);
    assert_eq!(
        read("codespell -I ci/words.txt src"),
        ["src", "ci/words.txt"]
    );
    let cmd = "pyupgrade --py314-plus src/a.py";
    assert_eq!(
        phrase(cmd),
        "upgrade the Python syntax of src/a.py with pyupgrade"
    );
    assert_eq!(written(cmd), ["src/a.py"]);
    let cmd = "nbstripout notes.ipynb";
    assert_eq!(phrase(cmd), "strip the outputs of notes.ipynb");
    assert_eq!(written(cmd), ["notes.ipynb"]);
    assert_eq!(
        phrase("nbstripout --install"),
        "install nbstripout as a git filter"
    );
    unknown("bandit --frobnicate src");
}

#[test]
fn profilers_wrap_commands() {
    assert_eq!(
        phrase("py-spy record -o build/profile.svg -- python tools/gen.py"),
        "run the Python script tools/gen.py, via py-spy"
    );
    assert_eq!(
        phrase("py-spy record --pid 4242 -o build/profile.svg"),
        "profile the process `4242` with py-spy, writing the profile to build/profile.svg"
    );
    assert_eq!(
        written("py-spy record --pid 4242 -o build/profile.svg"),
        ["build/profile.svg"]
    );
    assert_eq!(
        phrase("py-spy dump --pid 4242"),
        "show the stacks of the process `4242` with py-spy"
    );
    assert_eq!(
        phrase("memray run -o build/run.bin tools/gen.py --fast"),
        "run the Python script tools/gen.py with `--fast`, via memray"
    );
    assert_eq!(
        phrase("memray run -o build/run.bin -m pytest"),
        "run the tests, via memray"
    );
    unknown("memray run -c 'import x'");
}

#[test]
fn builders_and_generators() {
    assert_eq!(
        phrase("cibuildwheel --output-dir build/wheels"),
        "build the wheels with cibuildwheel into build/wheels"
    );
    assert_eq!(
        written("cibuildwheel --output-dir build/wheels"),
        ["build/wheels"]
    );
    assert_eq!(phrase("pyproject-build"), "build the package");
    assert_eq!(
        phrase("pyproject-build -o build/dist web1"),
        "build the package in web1 into build/dist"
    );
    assert_eq!(
        phrase("python -m build --wheel"),
        "build the package, via `python -m`"
    );
    let cmd = "sphinx-build -b html docs build/html";
    assert_eq!(
        phrase(cmd),
        "build the Sphinx docs in docs into build/html (`html`)"
    );
    assert_eq!(read(cmd), ["docs"]);
    assert_eq!(written(cmd), ["build/html"]);
    assert_eq!(
        phrase("sphinx-build -M html docs build"),
        "build the Sphinx docs in docs into build (`html`)"
    );
    let cmd =
        "datamodel-codegen --input schema.json --input-file-type jsonschema --output models.py";
    assert_eq!(
        phrase(cmd),
        "generate data models from schema.json into models.py"
    );
    assert_eq!(read(cmd), ["schema.json"]);
    assert_eq!(written(cmd), ["models.py"]);
    unknown("datamodel-codegen --inp schema.json");
    unknown("datamodel-codegen --url https://example.org/schema.json");
    let cmd = "cookiecutter gh:example/template --no-input -o build";
    assert_eq!(
        phrase(cmd),
        "create a project from the cookiecutter template `gh:example/template` in build"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
}

// ------------------------------------------------------------------ maturin

#[test]
fn maturin() {
    assert_eq!(
        phrase("maturin build -i 3.13 3.14 --release"),
        "build the wheels in release mode (Python `3.13` and `3.14`)"
    );
    assert_eq!(
        phrase("maturin build --strip --out dist"),
        "build the wheels into dist"
    );
    assert_eq!(
        phrase("maturin publish"),
        "build and publish the wheels and a source distribution"
    );
    assert_eq!(category("maturin publish"), Some(Category::Send));
    assert_eq!(
        phrase("maturin publish --no-sdist -r testpypi"),
        "build and publish the wheels to `testpypi`"
    );
    let cmd = "maturin upload dist/web1-1.0.tar.gz";
    assert_eq!(
        phrase(cmd),
        "upload dist/web1-1.0.tar.gz to the package index"
    );
    assert_eq!(read(cmd), ["dist/web1-1.0.tar.gz"]);
    let cmd = "maturin new --mixed web1";
    assert_eq!(phrase(cmd), "create a Rust and Python project in web1");
    assert_eq!(written(cmd), ["web1"]);
    assert_eq!(
        phrase("maturin init"),
        "set up a Rust and Python project in the current folder"
    );
    let cmd = "maturin generate-ci github -o .github/workflows/ci.yml";
    assert_eq!(
        phrase(cmd),
        "generate a `github` CI configuration to .github/workflows/ci.yml"
    );
    assert_eq!(written(cmd), [".github/workflows/ci.yml"]);
    assert_eq!(
        phrase("maturin list-python"),
        "list the Python interpreters maturin finds"
    );
    assert_eq!(
        phrase("maturin develop --uv -E test"),
        "build the Python extension and install it into the virtual environment"
    );
    assert_eq!(
        phrase("maturin build --help"),
        "show the help of `maturin build`"
    );
    unknown("maturin build --frobnicate");
    unknown("maturin build -- -C opt-level=3");
}

#[test]
fn help_and_version_of_runners_alone() {
    assert_eq!(phrase("uvx --help"), "show the help of `uvx`");
    assert_eq!(phrase("uvx -V"), "print the uvx version");
    assert_eq!(
        phrase("marimo export --help"),
        "show the help of `marimo export`"
    );
    unknown("uvx");
}
