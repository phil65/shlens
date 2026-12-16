//! Review findings for the Python tools: no panics on any prefix, help and version only
//! where the tool means them, everything after a runner's program is the program's, the
//! files a runner writes, empty attached values, options that move a tool elsewhere,
//! negations, and options with effects of their own.

mod common;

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

fn files_at(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/w")).files()
}

#[track_caller]
fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

// ------------------------------------------------------------------ 1. no panics

/// The tools of the Python stack, each with its subcommands alone.
const HEADS: &[&str] = &[
    "uv",
    "uv pip",
    "uv tool",
    "uv python",
    "uv cache",
    "uv self",
    "uv auth",
    "uv workspace",
    "uv run",
    "uvx",
    "pytest",
    "ruff",
    "ruff analyze",
    "ty",
    "ty explain",
    "mypy",
    "pyright",
    "basedpyright",
    "duty",
    "prek",
    "prek cache",
    "prek self",
    "prek run",
    "pre-commit",
    "pre-commit run",
    "hatch",
    "hatch run",
    "hatch env",
    "hatch python",
    "hatch test",
    "poetry",
    "poetry env",
    "poetry cache",
    "poetry self",
    "poetry run",
    "pdm",
    "pdm run",
    "pdm venv",
    "pdm python",
    "pdm cache",
    "pdm self",
    "pixi",
    "pixi run",
    "pixi exec",
    "pixi global",
    "tox",
    "tox run",
    "tox exec",
    "tox -e",
    "nox",
    "nox -s",
    "coverage",
    "coverage run",
    "twine",
    "twine upload",
    "uvicorn",
    "gunicorn",
    "granian",
    "hypercorn",
    "fastapi",
    "fastapi dev",
    "streamlit",
    "streamlit run",
    "marimo",
    "marimo export",
    "jupyter",
    "jupyter nbconvert",
    "jupyter-nbconvert",
    "ipython",
    "alembic",
    "pyrefly",
    "ptw",
    "pip-audit",
    "bandit",
    "vulture",
    "codespell",
    "pyupgrade",
    "nbstripout",
    "py-spy",
    "py-spy record",
    "memray",
    "memray run",
    "cibuildwheel",
    "pyproject-build",
    "sphinx-build",
    "sphinx-build -M",
    "datamodel-codegen",
    "cookiecutter",
    "maturin",
    "python -m",
    "python3 -m",
    "python -m venv",
    "python -m zipfile",
    "python -m unittest",
    "python -m json.tool",
    "python -m http.server",
    "python -m coverage",
];

const TOKENS: &[&str] = &[
    "",
    "--",
    "-",
    "-o=",
    "--help",
    "-h",
    "--version",
    "-V",
    "run",
    "dir",
    "update",
    "-e",
    "x",
    "-m",
    "a.py",
    "$x",
    "é",
    "--x=",
    "-",
];

/// Every word-prefix of every command of the Python tests, and each head with two
/// tokens: no panic, and every view walks the flow.
#[test]
fn no_prefix_panics() {
    let sources = [
        include_str!("dev_python.rs"),
        include_str!("dev_python_tools.rs"),
        include_str!("dev_python_review.rs"),
    ];
    let mut commands: Vec<String> = Vec::new();
    for src in sources {
        for literal in string_literals(src) {
            let first = literal.split_whitespace().next().unwrap_or_default();
            if HEADS.iter().any(|h| h.split(' ').next() == Some(first)) {
                commands.push(literal);
            }
        }
    }
    assert!(commands.len() > 300, "{}", commands.len());
    for cmd in &commands {
        let words: Vec<&str> = cmd.split_whitespace().collect();
        for n in 1..=words.len() {
            let prefix = words[..n].join(" ");
            common::exercise(&shlens::parse(&prefix));
        }
    }
    for head in HEADS {
        for a in TOKENS {
            for b in TOKENS {
                common::exercise(&shlens::parse(&format!("{head} {a} {b}")));
            }
        }
    }
}

/// The contents of the `"…"` literals of a Rust source (escapes left as written).
fn string_literals(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(n) = chars.next() {
                        s.push(n);
                    }
                }
                '"' => break,
                c => s.push(c),
            }
        }
        out.push(s);
    }
    out
}

#[test]
fn prek_groups_alone() {
    unknown("prek cache");
    unknown("prek self");
    assert_eq!(phrase("prek cache -q dir"), "print the prek cache folder");
}

// ------------------------------------------------------------------ 2. help and version

#[test]
fn version_options_of_their_own() {
    let cmd = "uv format --version 0.14.0";
    assert_eq!(phrase(cmd), "format the project with ruff");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(
        phrase("pdm show --version httpx"),
        "show the package `httpx`"
    );
    assert_eq!(
        phrase("pdm show --version"),
        "show the project's package information"
    );
    assert_eq!(phrase("pdm --version"), "print the pdm version");
    assert_eq!(phrase("uv --version"), "print the uv version");
}

// ------------------------------------------------------------------ 3, 4. runners

#[test]
fn after_the_program_everything_is_its_own() {
    // Behind `python -m` the runner is not unwrapped: only "run the module".
    assert_eq!(
        phrase("python -m coverage run app.py --version"),
        "run the Python module `coverage run app.py --version`"
    );
    assert_eq!(
        category("python -m coverage run -m pytest"),
        Some(Category::RunCode)
    );
    assert_ne!(
        category("coverage run app.py --version"),
        Some(Category::Print)
    );
    assert_eq!(
        phrase("coverage run app.py --version"),
        "run the Python script app.py with `--version`, via coverage"
    );
    // `--` before a program that looks like an option: python would read it as one.
    unknown("coverage run -- --version");
    unknown("uv run -- -x.py");
    unknown("memray run -o out.bin -- --version");
    unknown("coverage debug sys --version");
    assert_eq!(phrase("coverage --version"), "print the coverage version");
}

// ------------------------------------------------------------------ 5. effects of options

#[test]
fn datamodel_codegen_effects() {
    for cmd in [
        "datamodel-codegen --input schema.json --write-pyproject-config",
        "datamodel-codegen --input schema.json --custom-formatters web1.fmt",
        "datamodel-codegen --install-skill claude",
        "datamodel-codegen --input schema.json --update-lock",
        "datamodel-codegen --input schema.json --lockfile refs.lock",
        "datamodel-codegen --input api.yaml --generate-client --client-output build/client",
        "datamodel-codegen --input schema.json --allow-remote-refs",
        "datamodel-codegen --all-jobs",
        "datamodel-codegen --job models",
        "datamodel-codegen --profile strict --input schema.json",
        "datamodel-codegen --input schema.json --emit-model-metadata build/meta.json",
        "datamodel-codegen --input schema.json --check",
    ] {
        unknown(cmd);
    }
    assert_eq!(
        phrase("datamodel-codegen --input schema.json --use-annotated --output models.py"),
        "generate data models from schema.json into models.py"
    );
}

#[test]
fn other_options_with_effects() {
    // Files the servers write.
    assert_eq!(
        written("gunicorn --pid build/app.pid --access-logfile build/access.log web1.wsgi:app"),
        ["build/app.pid", "build/access.log"]
    );
    assert_eq!(
        phrase("gunicorn -D web1.wsgi:app"),
        "serve the app `web1.wsgi:app` with gunicorn, in the background"
    );
    assert_eq!(
        written("granian --pid-file build/app.pid main:app"),
        ["build/app.pid"]
    );
    assert_eq!(
        written("hypercorn --pid build/app.pid main:app"),
        ["build/app.pid"]
    );
    assert_eq!(
        read("uvicorn --ssl-certfile cert.pem --ssl-keyfile key.pem main:app"),
        ["key.pem", "cert.pem"]
    );
    // IPython's log file.
    assert_eq!(
        written("ipython --logfile build/session.py"),
        ["build/session.py"]
    );
    // bandit and pip-audit read their files.
    assert_eq!(
        written("pip-audit --cache-dir build/cache -r requirements.txt"),
        ["build/cache"]
    );
}

// ------------------------------------------------------------------ 6. files of runners

#[test]
fn files_runners_write() {
    let cmd = "py-spy record -o prof.svg -- python app.py";
    assert_eq!(files_at(cmd).written, ["/w/prof.svg"]);
    let cmd = "memray run -f -o out.bin -m pytest";
    assert_eq!(files_at(cmd).written, ["/w/out.bin"]);
    let cmd = "cd sub && memray run -o out.bin app.py";
    assert_eq!(files_at(cmd).written, ["/w/sub/out.bin"]);
    assert_eq!(
        files_at("coverage run --data-file build/.coverage -m pytest").written,
        ["/w/build/.coverage"]
    );
    // Without `-o` they write a file named at runtime.
    unknown("py-spy record -- python app.py");
    unknown("memray run app.py");
}

// ------------------------------------------------------------------ 7. empty attached values

#[test]
fn empty_attached_value() {
    unknown("ruff check -o= src/app.py");
    unknown("uv pip compile -o= requirements.in");
    unknown("mypy --junit-xml= src");
    assert_eq!(read("ruff check --output-format=concise src"), ["src"]);
    // pytest-cov documents `--cov-report=` as "no report".
    let cmd = "pytest --cov=src --cov-report= tests";
    assert_eq!(phrase(cmd), "run the tests in tests");
    assert!(files_at(cmd).written.is_empty());
}

// ------------------------------------------------------------------ 8. elsewhere

#[test]
fn options_that_move_a_tool() {
    let cmd = "prek -C web1 init .pre-commit-config.yaml";
    assert_eq!(files_at(cmd).written, ["/w/web1/.pre-commit-config.yaml"]);
    assert!(phrase(cmd).ends_with(", in web1"), "{}", phrase(cmd));
    assert_eq!(
        phrase("prek --cd web1 run -a"),
        "run the pre-commit hooks on all files, in web1"
    );
    assert_eq!(read("prek --config ci/hooks.yaml run"), ["ci/hooks.yaml"]);
    assert_eq!(
        phrase("pdm publish -p ../web1"),
        "build and publish the package with pdm, for the project in ../web1"
    );
    assert_eq!(
        phrase("pdm install -g"),
        "install the project's dependencies with pdm, for the global project"
    );
    assert_eq!(
        phrase("pdm run --working-dir web1 test"),
        "run `test` with pdm, in web1"
    );
    assert_eq!(
        phrase("poetry -P ../web1 publish"),
        "publish the package with poetry, for the project in ../web1"
    );
    assert_eq!(
        phrase("pixi run -m web1/pixi.toml test"),
        "run `test` in the pixi environment, for the workspace of web1/pixi.toml"
    );
    assert_eq!(
        read("pixi install --manifest-path web1/pixi.toml"),
        ["web1/pixi.toml"]
    );
    assert_eq!(
        phrase("pixi add -w web1 numpy"),
        "add `numpy` to the pixi dependencies, for the workspace `web1`"
    );
    assert_eq!(
        phrase("uv venv --project web1"),
        "create a virtual environment, for the project in web1"
    );
    assert_eq!(
        phrase("uv pip install --project web1 httpx"),
        "install `httpx`, for the project in web1"
    );
    assert_eq!(
        phrase("tox --root web1 -e lint"),
        "run the tox environment `lint`, for the project in web1"
    );
    assert_eq!(read("tox -c web1/tox.ini -e lint"), ["web1/tox.ini"]);
    assert_eq!(
        phrase("nox -f web1/noxfile.py"),
        "run the nox sessions, in web1"
    );
    assert_eq!(
        phrase("hatch -p web1 build"),
        "build the package with hatch, in the project `web1`"
    );
    assert_eq!(
        phrase("maturin build -m web1/Cargo.toml"),
        "build the wheels, for the crate of web1/Cargo.toml"
    );
    assert_eq!(
        read("maturin build -m web1/Cargo.toml"),
        ["web1/Cargo.toml"]
    );
    assert_eq!(
        phrase("granian --working-dir web1 main:app"),
        "serve the app `main:app` with granian, from web1"
    );
}

// ------------------------------------------------------------------ 9. nbconvert

#[test]
fn nbconvert_effects() {
    let cmd = "jupyter nbconvert --execute --clear-output notes.ipynb";
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(written(cmd), ["notes.ipynb"]);
    unknown("jupyter nbconvert --clear-output --to html notes.ipynb");
    unknown("jupyter nbconvert --to html --output report notes.ipynb");
    unknown("jupyter nbconvert --config web1/nbconfig.py --to html notes.ipynb");
    assert_eq!(
        phrase("jupyter nbconvert --clear-output notes.ipynb"),
        "clear the outputs of notes.ipynb"
    );
}

// ------------------------------------------------------------------ 10. negations

#[test]
fn negations_and_missed_effects() {
    assert_eq!(
        phrase("uv lock --locked --no-locked"),
        "update the lock file"
    );
    assert_eq!(
        phrase("uv lock --frozen --no-frozen"),
        "update the lock file"
    );
    assert_eq!(
        phrase("uv lock --upgrade --no-upgrade"),
        "update the lock file"
    );
    let cmd = "uv workspace metadata --sync";
    assert_eq!(category(cmd), Some(Category::Fetch));
    assert_eq!(
        phrase("pdm update --without dev"),
        "upgrade the dependencies with pdm"
    );
    assert_eq!(
        phrase("pdm install --without dev"),
        "install the project's dependencies with pdm"
    );
    unknown("pdm init --cookiecutter gh:example/template");
    unknown("pdm init --copier gh:example/template");
    unknown("pdm init minimal");
    assert_eq!(phrase("pdm init"), "create a pyproject.toml with pdm");
}

// ------------------------------------------------------------------ smaller

#[test]
fn one_note_and_singular_names() {
    assert_eq!(
        phrase("uv run python -m pytest -q"),
        "run the tests, via uv"
    );
    assert_eq!(
        phrase("uv run -m pytest tests"),
        "run the tests in tests, via uv"
    );
    assert_eq!(
        phrase("coverage run -m pytest"),
        "run the tests, via coverage"
    );
    assert_eq!(
        phrase("python -m pytest -q"),
        "run the tests, via `python -m`"
    );
    assert_eq!(phrase("tox -e py314"), "run the tox environment `py314`");
    assert_eq!(
        phrase("tox -e py314,lint"),
        "run the tox environments `py314,lint`"
    );
    assert_eq!(phrase("nox -s tests"), "run the nox session `tests`");
}
