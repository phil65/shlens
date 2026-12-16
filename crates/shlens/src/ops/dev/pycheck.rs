//! Checkers, profilers and generators of the Python stack: pyrefly, pytest-watch,
//! pip-audit, bandit, vulture, codespell, pyupgrade, nbstripout (they read or change the
//! files named), py-spy attached to a process (`py-spy record -- CMD` and `memray run`
//! are runners, `runner.rs`), cibuildwheel, `pyproject-build`, sphinx-build,
//! datamodel-codegen, cookiecutter and maturin.

use super::pyopts::{self, ARGPARSE, ARGPARSE_EXACT, CLAP, CLICK};
use super::python::{asked, file_targets, opts, writing};
use super::*;

pub(super) fn is_tool(name: &str) -> bool {
    matches!(
        name,
        "pyrefly"
            | "ptw"
            | "pytest-watch"
            | "pip-audit"
            | "bandit"
            | "vulture"
            | "codespell"
            | "pyupgrade"
            | "nbstripout"
            | "py-spy"
            | "cibuildwheel"
            | "pyproject-build"
            | "sphinx-build"
            | "datamodel-codegen"
            | "cookiecutter"
            | "maturin"
    )
}

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "pyrefly" => pyrefly(cx),
        "ptw" | "pytest-watch" => ptw(cx),
        "pip-audit" => pip_audit(cx),
        "bandit" | "vulture" | "codespell" => scanner(cx),
        "pyupgrade" => pyupgrade(cx),
        "nbstripout" => nbstripout(cx),
        "py-spy" => py_spy(cx),
        "cibuildwheel" => cibuildwheel(cx),
        "pyproject-build" => pyproject_build(cx),
        "sphinx-build" => sphinx_build(cx),
        "datamodel-codegen" => datamodel_codegen(cx),
        "cookiecutter" => cookiecutter(cx),
        "maturin" => maturin(cx),
        _ => None,
    }
}

/// The options of `pyrefly check` that write a report to the file they name.
const PYREFLY_REPORTS: &[&str] = &[
    "--debug-info",
    "--report-binding-memory",
    "--report-trace",
    "--dependency-graph",
    "--report-timings",
    "--report-glean",
    "--report-scip",
    "--report-pysa",
    "--report-demand-tree",
];

fn pyrefly(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, "--help|-h --version|-V", CLAP)?;
    if let Some(o) = asked(&global, "pyrefly", "pyrefly") {
        return Some(o);
    }
    if cx.args.get(at)?.text != "check" {
        return None;
    }
    let a = opts!(
        cx.args.get(at + 1..).unwrap_or_default(),
        PYREFLY_CHECK,
        CLAP,
        "pyrefly",
        "pyrefly check"
    );
    let mut o = type_check(cx, "pyrefly", &a.operands, None);
    if a.has(&["--suppress-errors", "--remove-unused-ignores"]) {
        o.category = Category::Edit;
        o.phrase.push_str(", changing the ignore comments");
        o.outputs = o.inputs.clone();
    }
    if a.has(&["--watch"]) {
        o.phrase.push_str(" in watch mode");
    }
    let out = a.values(&["--output"]);
    o.phrase.push_str(&writing(cx, "the report", &out));
    o.outputs.extend(file_targets(cx, &out));
    // The debugging reports, each written to the file named.
    o.outputs
        .extend(file_targets(cx, &a.values(PYREFLY_REPORTS)));
    if a.has(&["--update-baseline"]) {
        o.phrase.push_str(", updating the baseline");
        o.outputs
            .extend(file_targets(cx, &a.values(&["--baseline"])));
    }
    o.inputs.extend(file_targets(cx, &a.values(&["--config"])));
    o.inputs
        .extend(file_targets(cx, &a.values(&["--baseline"])));
    Some(o)
}

/// `ptw --help` (pytest-watch 4.2; docopt): its options, the words after `--` are
/// pytest's.
const PTW: &str = "--ignore= --ext= --config= --clear|-c --nobeep|-n --wait|-w \
    --beforerun= --afterrun= --onpass= --onfail= --onexit= --runner= --pdb --spool= \
    --poll|-p --verbose|-v --quiet|-q --version|-V --help|-h";

fn ptw(cx: &Cx) -> Option<Operation> {
    let (own, pytest) = after_dashdash(cx.args);
    let a = opts!(own, PTW, CLICK, cx.name, cx.name);
    // Commands of its own it runs on events.
    if a.has(&[
        "--beforerun",
        "--afterrun",
        "--onpass",
        "--onfail",
        "--onexit",
        "--runner",
    ]) {
        return None;
    }
    let what = match a.operands.as_slice() {
        [] => String::new(),
        dirs => format!(" in {}", list(dirs.iter().map(|w| cx.show(w)).collect())),
    };
    Some(
        op(
            Category::RunCode,
            &format!("run the tests{what} in watch mode{}", with_args(pytest)),
            "run tests",
        )
        .inputs(cx.targets(&a.operands)),
    )
}

fn pip_audit(cx: &Cx) -> Option<Operation> {
    let a = opts!(cx.args, PIP_AUDIT, ARGPARSE, "pip-audit", "pip-audit");
    let requirements = a.values(&["--requirement"]);
    let mut what = match (requirements.as_slice(), a.operands.as_slice()) {
        ([], []) if a.has(&["--locked"]) => "the locked dependencies".to_string(),
        ([], []) => "the installed packages".to_string(),
        (r, []) => format!(
            "the packages in {}",
            list(r.iter().map(|w| cx.show(w)).collect())
        ),
        ([], [dir]) => format!("the project in {}", cx.show(dir)),
        _ => return None,
    };
    let mut inputs = file_targets(cx, &requirements);
    inputs.extend(cx.targets(&a.operands));
    what.push_str(" for known vulnerabilities");
    if a.has(&["--fix"]) && !a.has(&["--dry-run"]) {
        what.push_str(", upgrading the vulnerable ones");
    }
    let out = a.values(&["--output"]);
    let mut o = op(
        Category::Fetch,
        &format!("check {what}{}", writing(cx, "the report", &out)),
        "audit",
    )
    .inputs(inputs);
    o.outputs = file_targets(cx, &out);
    o.outputs
        .extend(file_targets(cx, &a.values(&["--cache-dir"])));
    Some(o)
}

/// bandit, vulture, codespell: they read the files named (codespell `-w` fixes them).
fn scanner(cx: &Cx) -> Option<Operation> {
    let (table, style) = match cx.name {
        "bandit" => (BANDIT, ARGPARSE),
        "vulture" => (VULTURE, ARGPARSE),
        _ => (CODESPELL, ARGPARSE),
    };
    let a = opts!(cx.args, table, style, cx.name, cx.name);
    let what = place(cx, &a.operands);
    let targets = paths(cx, &a.operands);
    let mut configs = Vec::new();
    for name in [
        "--configfile",
        "--baseline",
        "--ini",
        "--config",
        "--toml",
        "--dictionary",
        "--ignore-words",
        "--exclude-file",
    ] {
        configs.extend(file_targets(cx, &a.values(&[name])));
    }
    let mut o = match cx.name {
        "bandit" => op(
            Category::Other,
            &format!("scan {what} for security issues with bandit"),
            "security scan",
        ),
        "vulture" if a.has(&["--make-whitelist"]) => op(
            Category::Print,
            &format!("print a whitelist of the unused code in {what}"),
            "find unused code",
        )
        .outputs(vec![Target::Stdout]),
        "vulture" => op(
            Category::Other,
            &format!("find unused code in {what} with vulture"),
            "find unused code",
        ),
        _ if a.has(&["--write-changes"]) => op(
            Category::Edit,
            &format!("fix the spelling in {what} with codespell"),
            "fix spelling",
        )
        .outputs(targets.clone()),
        _ => op(
            Category::Other,
            &format!("check the spelling in {what} with codespell"),
            "check spelling",
        ),
    };
    let out = a.values(&["--output"]);
    o.phrase.push_str(&writing(cx, "the report", &out));
    o.outputs.extend(file_targets(cx, &out));
    o.inputs = targets;
    o.inputs.extend(configs);
    Some(o)
}

fn pyupgrade(cx: &Cx) -> Option<Operation> {
    let a = opts!(cx.args, PYUPGRADE, ARGPARSE, "pyupgrade", "pyupgrade");
    if a.operands.is_empty() {
        return None;
    }
    let targets = cx.targets(&a.operands);
    Some(
        op(
            Category::Edit,
            &format!(
                "upgrade the Python syntax of {} with pyupgrade",
                list(a.operands.iter().map(|w| cx.show(w)).collect())
            ),
            "upgrade syntax",
        )
        .inputs(targets.clone())
        .outputs(targets),
    )
}

fn nbstripout(cx: &Cx) -> Option<Operation> {
    let a = opts!(cx.args, NBSTRIPOUT, ARGPARSE, "nbstripout", "nbstripout");
    let files = list(a.operands.iter().map(|w| cx.show(w)).collect());
    let targets = cx.targets(&a.operands);
    Some(if a.has(&["--install"]) {
        op(
            Category::Other,
            "install nbstripout as a git filter",
            "install filter",
        )
    } else if a.has(&["--uninstall"]) {
        op(
            Category::Other,
            "remove the nbstripout git filter",
            "uninstall filter",
        )
    } else if a.has(&["--status", "--is-installed"]) {
        op(
            Category::Print,
            "show whether the nbstripout git filter is installed",
            "status",
        )
        .outputs(vec![Target::Stdout])
    } else if a.operands.is_empty() {
        op(
            Category::Transform,
            "strip the outputs of the notebook from the input",
            "strip outputs",
        )
        .inputs(vec![cx.stdin_target()])
        .outputs(vec![Target::Stdout])
    } else if a.has(&["--dry-run", "--verify", "--textconv"]) {
        op(
            Category::Other,
            &format!("check the outputs of {files}"),
            "check outputs",
        )
        .inputs(targets)
    } else {
        op(
            Category::Edit,
            &format!("strip the outputs of {files}"),
            "strip outputs",
        )
        .inputs(targets.clone())
        .outputs(targets)
    })
}

/// `py-spy top|dump --pid PID`, `py-spy record --pid PID`: attached to a running process.
/// With a program `py-spy record` is a runner.
fn py_spy(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    if matches!(sub, "--version" | "-V") && cx.args.len() == 1 {
        return Some(crate::ops::system::version_op("py-spy"));
    }
    let table = match sub {
        "record" => PY_SPY_RECORD,
        "top" => {
            "--pid|-p= --rate|-r= --subprocesses|-s --full-filenames --gil|-g --idle|-i \
            --native|-n --nonblocking --help|-h"
        }
        "dump" => {
            "--pid|-p= --full-filenames --locals|-l --json|-j --subprocesses|-s \
            --native|-n --nonblocking --help|-h"
        }
        _ => return None,
    };
    let a = opts!(
        cx.args.get(1..).unwrap_or_default(),
        table,
        CLAP,
        "py-spy",
        &format!("py-spy {sub}")
    );
    let pid = a.value(&["--pid"])?;
    if !a.operands.is_empty() {
        return None;
    }
    let p = q(&pid.text);
    Some(match sub {
        "record" => {
            let out = a.values(&["--output"]);
            op(
                Category::Other,
                &format!(
                    "profile the process {p} with py-spy{}",
                    writing(cx, "the profile", &out)
                ),
                "profile",
            )
            .outputs(file_targets(cx, &out))
        }
        "top" => op(
            Category::Other,
            &format!("watch the process {p} with py-spy"),
            "profile",
        ),
        _ => op(
            Category::Print,
            &format!("show the stacks of the process {p} with py-spy"),
            "dump",
        )
        .outputs(vec![Target::Stdout]),
    })
}

fn cibuildwheel(cx: &Cx) -> Option<Operation> {
    let a = opts!(
        cx.args,
        CIBUILDWHEEL,
        ARGPARSE,
        "cibuildwheel",
        "cibuildwheel"
    );
    // `--clean-cache` deletes cibuildwheel's cache.
    if a.has(&["--clean-cache"]) {
        return None;
    }
    if a.has(&["--print-build-identifiers"]) {
        return Some(
            op(
                Category::Print,
                "list the wheels cibuildwheel would build",
                "list builds",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    let (what, inputs) = match a.operands.as_slice() {
        [] => ("the wheels".to_string(), Vec::new()),
        [dir] => (
            format!("the wheels of {}", cx.show(dir)),
            vec![cx.target(dir)],
        ),
        _ => return None,
    };
    let mut inputs = inputs;
    inputs.extend(file_targets(cx, &a.values(&["--config-file"])));
    Some(match a.value(&["--output-dir"]) {
        Some(out) => op(
            Category::RunCode,
            &format!("build {what} with cibuildwheel into {}", cx.show(out)),
            "build wheels",
        )
        .inputs(inputs)
        .outputs(vec![cx.target(out)]),
        None => op(
            Category::RunCode,
            &format!("build {what} with cibuildwheel"),
            "build wheels",
        )
        .inputs(inputs),
    })
}

fn pyproject_build(cx: &Cx) -> Option<Operation> {
    let a = opts!(
        cx.args,
        PYPROJECT_BUILD,
        ARGPARSE,
        "pyproject-build",
        "pyproject-build"
    );
    let (what, inputs) = match a.operands.as_slice() {
        [] => ("the package".to_string(), Vec::new()),
        [dir] => (
            format!("the package in {}", cx.show(dir)),
            vec![cx.target(dir)],
        ),
        _ => return None,
    };
    // `--metadata` prints instead; `--report`, `--env-dir` and `--sdist-extract-dir`
    // write elsewhere: left unknown.
    if a.has(&["--metadata", "--report", "--env-dir", "--sdist-extract-dir"]) {
        return None;
    }
    Some(match a.value(&["--outdir"]) {
        Some(out) => op(
            Category::Write,
            &format!("build {what} into {}", cx.show(out)),
            "build",
        )
        .inputs(inputs)
        .outputs(vec![cx.target(out)]),
        None => op(Category::Other, &format!("build {what}"), "build").inputs(inputs),
    })
}

fn sphinx_build(cx: &Cx) -> Option<Operation> {
    // `sphinx-build -M BUILDER SOURCE OUTPUT`: make mode.
    let (builder, words) = match cx.args {
        [m, b, rest @ ..] if m.text == "-M" => (Some(b), rest),
        _ => (None, cx.args),
    };
    let a = opts!(
        words,
        SPHINX_BUILD,
        ARGPARSE,
        "sphinx-build",
        "sphinx-build"
    );
    let [src, out, files @ ..] = a.operands.as_slice() else {
        return None;
    };
    if builder.is_some() && !files.is_empty() {
        return None;
    }
    let kind = builder
        .or(a.value(&["--builder"]))
        .map_or(String::new(), |b| format!(" ({})", q(&b.text)));
    let mut inputs = vec![cx.target(src)];
    inputs.extend(file_targets(cx, &a.values(&["--conf-dir"])));
    let mut outputs = vec![cx.target(out)];
    outputs.extend(file_targets(cx, &a.values(&["--warning-file"])));
    outputs.extend(file_targets(cx, &a.values(&["--doctree-dir"])));
    Some(
        op(
            Category::Write,
            &format!(
                "build the Sphinx docs in {} into {}{kind}",
                cx.show(src),
                cx.show(out)
            ),
            "build docs",
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

fn datamodel_codegen(cx: &Cx) -> Option<Operation> {
    let a = opts!(
        cx.args,
        DATAMODEL_CODEGEN,
        ARGPARSE_EXACT,
        "datamodel-codegen",
        "datamodel-codegen"
    );
    if !a.operands.is_empty() {
        return None;
    }
    let (from, inputs) = match a.value(&["--input"]) {
        Some(i) => (cx.show(i), vec![cx.target(i)]),
        None => ("the input".to_string(), vec![cx.stdin_target()]),
    };
    Some(match a.value(&["--output"]) {
        Some(out) => op(
            Category::Write,
            &format!("generate data models from {from} into {}", cx.show(out)),
            "generate models",
        )
        .inputs(inputs)
        .outputs(vec![cx.target(out)]),
        None => op(
            Category::Transform,
            &format!("generate data models from {from}"),
            "generate models",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    })
}

fn cookiecutter(cx: &Cx) -> Option<Operation> {
    let a = opts!(cx.args, COOKIECUTTER, CLICK, "cookiecutter", "cookiecutter");
    if a.has(&["--list-installed"]) {
        return Some(
            op(
                Category::Print,
                "list the installed cookiecutter templates",
                "list templates",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    let template = a.operands.first()?;
    let out = a.value(&["--output-dir"]);
    let into = out.map_or(String::new(), |o| format!(" in {}", cx.show(o)));
    // The template's hooks run unless `--accept-hooks no`.
    let hooks = a.value(&["--accept-hooks"]).is_none_or(|v| v.text != "no");
    let category = if hooks {
        Category::RunCode
    } else {
        Category::Write
    };
    let local = !template.text.contains(':') && !template.text.starts_with("gh:");
    let mut inputs = file_targets(cx, &a.values(&["--config-file", "--replay-file"]));
    let debug = file_targets(cx, &a.values(&["--debug-file"]));
    Some(
        op(
            category,
            &format!(
                "create a project from the cookiecutter template {}{into}",
                q(&template.text)
            ),
            "cookiecutter",
        )
        .inputs({
            if local {
                inputs.push(cx.target(template));
            }
            inputs
        })
        .outputs(
            out.map(|o| vec![cx.target(o)])
                .into_iter()
                .flatten()
                .chain(debug)
                .collect(),
        ),
    )
}

// ------------------------------------------------------------------ maturin

fn maturin(cx: &Cx) -> Option<Operation> {
    let (global, at) =
        pyopts::before_operand(cx.args, "--verbose|-v --help|-h --version|-V", CLAP)?;
    if let Some(o) = asked(&global, "maturin", "maturin") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let table = match sub {
        "build" => MATURIN_BUILD,
        "develop" => MATURIN_DEVELOP,
        "sdist" => MATURIN_SDIST,
        "publish" => MATURIN_PUBLISH,
        "upload" => MATURIN_UPLOAD,
        "init" => MATURIN_INIT,
        "new" => MATURIN_NEW,
        "generate-ci" => MATURIN_GENERATE_CI,
        "list-python" => MATURIN_LIST_PYTHON,
        _ => return None,
    };
    let a = opts!(
        cx.args.get(at + 1..).unwrap_or_default(),
        table,
        CLAP,
        "maturin",
        &format!("maturin {sub}")
    );
    let short = format!("maturin {sub}");
    let release = if a.has(&["--release"]) {
        " in release mode"
    } else {
        ""
    };
    let out = a.value(&["--out"]);
    let into = out.map_or(String::new(), |d| format!(" into {}", cx.show(d)));
    let outputs: Vec<Target> = out.map(|d| vec![cx.target(d)]).unwrap_or_default();
    let mut inputs = file_targets(cx, &a.values(&["--manifest-path"]));
    // `-m Cargo.toml`: the crate there; `--target-dir`: cargo's build folder (written).
    let manifest = a.value(&["--manifest-path"]).map_or(String::new(), |m| {
        format!(", for the crate of {}", cx.show(m))
    });
    let target_dir = file_targets(cx, &a.values(&["--target-dir"]));
    let pythons = a.values(&["--interpreter"]);
    let pythons = if pythons.is_empty() {
        String::new()
    } else {
        format!(" (Python {})", list(quoted(&pythons)))
    };
    let none = a.operands.is_empty();
    Some(match sub {
        // The operands of `build`, `develop` and `publish` are rustc's flags.
        "develop" if none => {
            if a.has(&["--skip-install"]) {
                op(Category::Other, &format!("build the Python extension{release}"), &short)
            } else {
                op(
                    Category::Fetch,
                    &format!(
                        "build the Python extension{release} and install it into the virtual environment"
                    ),
                    &short,
                )
            }
        }
        "build" if none => {
            let what = if a.has(&["--sdist"]) {
                "the wheels and a source distribution"
            } else {
                "the wheels"
            };
            let category = if out.is_some() { Category::Write } else { Category::Other };
            op(category, &format!("build {what}{release}{pythons}{into}"), &short)
                .outputs(outputs)
        }
        "sdist" if none => {
            let category = if out.is_some() { Category::Write } else { Category::Other };
            op(category, &format!("build a source distribution{into}"), &short).outputs(outputs)
        }
        "publish" if none => {
            let what = if a.has(&["--no-sdist"]) {
                "the wheels"
            } else {
                "the wheels and a source distribution"
            };
            let to = a
                .value(&["--repository"])
                .map_or(String::new(), |r| format!(" to {}", q(&r.text)));
            op(Category::Send, &format!("build and publish {what}{pythons}{to}"), &short)
                .outputs(outputs)
        }
        "upload" if !none => {
            let to = a
                .value(&["--repository"])
                .map_or("the package index".to_string(), |r| q(&r.text));
            inputs.extend(cx.targets(&a.operands));
            op(
                Category::Send,
                &format!(
                    "upload {} to {to}",
                    list(a.operands.iter().map(|w| cx.show(w)).collect())
                ),
                &short,
            )
        }
        "new" | "init" => {
            let dir = match (sub, a.operands.as_slice()) {
                ("new", [d]) | ("init", [d]) => Some(*d),
                ("init", []) => None,
                _ => return None,
            };
            let (verb, place) = match dir {
                Some(d) if sub == "new" => ("create", cx.show(d)),
                Some(d) => ("set up", cx.show(d)),
                None => ("set up", cx.here()),
            };
            op(
                Category::Write,
                &format!("{verb} a Rust and Python project in {place}"),
                &short,
            )
            .outputs(dir.map(|d| vec![cx.target(d)]).unwrap_or_default())
        }
        "generate-ci" => {
            let [ci] = a.operands.as_slice() else {
                return None;
            };
            match a.value(&["--output"]).filter(|o| o.text != "-") {
                Some(o) => op(
                    Category::Write,
                    &format!("generate a {} CI configuration to {}", q(&ci.text), cx.show(o)),
                    &short,
                )
                .outputs(vec![cx.target(o)]),
                None => op(
                    Category::Print,
                    &format!("print a {} CI configuration", q(&ci.text)),
                    &short,
                )
                .outputs(vec![Target::Stdout]),
            }
        }
        "list-python" if none => op(
            Category::Print,
            "list the Python interpreters maturin finds",
            &short,
        )
        .outputs(vec![Target::Stdout]),
        _ => return None,
    }
    .inputs(inputs))
    .map(|mut o| {
        o.phrase.push_str(&manifest);
        o.outputs.extend(target_dir);
        o
    })
}

// ------------------------------------------------------------------ option tables
/// `maturin build --help` (maturin 1.16).
const MATURIN_BUILD: &str = "--strip=* --sdist --pgo --interpreter|-i=% --find-interpreter|-f --bindings|-b= \
    --compatibility=% --auditwheel= --zig --out|-o= --include-debuginfo --sbom-include=+ \
    --quiet|-q --ignore-rust-version --verbose|-v --color= --config= -Z= \
    --future-incompat-report --compression-method= --compression-level= \
    --compression-enable-large-file-support --generate-stubs --help|-h --release|-r \
    --jobs|-j= --profile= --target= --target-dir= --timings --features|-F= --all-features \
    --no-default-features --manifest-path|-m= --frozen --locked --offline";

/// `maturin develop --help` (maturin 1.16).
const MATURIN_DEVELOP: &str = "--bindings|-b= --pgo --strip --extras|-E= --group|-G= --skip-install --pip-path= \
    --quiet|-q --ignore-rust-version --verbose|-v --color= --config= -Z= \
    --future-incompat-report --uv --compression-method= --compression-level= \
    --compression-enable-large-file-support --generate-stubs --help|-h --release|-r \
    --jobs|-j= --profile= --target= --target-dir= --timings --features|-F= --all-features \
    --no-default-features --manifest-path|-m= --frozen --locked --offline";

/// `maturin sdist --help` (maturin 1.16).
const MATURIN_SDIST: &str = "--manifest-path|-m= --verbose|-v --out|-o= --help|-h";

/// `maturin publish --help` (maturin 1.16).
const MATURIN_PUBLISH: &str = "--debug --no-strip --no-sdist --pgo --repository|-r= --repository-url= --username|-u= \
    --password|-p= --skip-existing --non-interactive --interpreter|-i=% \
    --find-interpreter|-f --bindings|-b= --compatibility=% --auditwheel= --zig --out|-o= \
    --include-debuginfo --sbom-include=+ --quiet|-q --ignore-rust-version --verbose|-v \
    --color= --config= -Z= --future-incompat-report --compression-method= \
    --compression-level= --compression-enable-large-file-support --generate-stubs --help|-h \
    --jobs|-j= --profile= --target= --target-dir= --timings --features|-F= --all-features \
    --no-default-features --manifest-path|-m= --frozen --locked --offline";

/// `maturin upload --help` (maturin 1.16).
const MATURIN_UPLOAD: &str = "--repository|-r= --verbose|-v --repository-url= --username|-u= --password|-p= \
    --skip-existing --non-interactive --help|-h";

/// `maturin init --help` (maturin 1.16).
const MATURIN_INIT: &str = "--name= --verbose|-v --mixed --src --bindings|-b= --help|-h";

/// `maturin new --help` (maturin 1.16).
const MATURIN_NEW: &str = "--name= --verbose|-v --mixed --src --bindings|-b= --help|-h";

/// `maturin generate-ci --help` (maturin 1.16).
const MATURIN_GENERATE_CI: &str = "--manifest-path|-m= --verbose|-v --output|-o= --platform=+ --pytest --zig \
    --skip-attestation --help|-h";

/// `maturin list-python --help` (maturin 1.16).
const MATURIN_LIST_PYTHON: &str = "--target= --verbose|-v --help|-h";

/// `py-spy record --help` (py-spy 0.4.4; clap).
const PY_SPY_RECORD: &str = "--pid|-p= --full-filenames --output|-o= --format|-f= --duration|-d= --rate|-r= \
    --subprocesses|-s --function|-F --nolineno --threads|-t --gil|-g --idle|-i --type-check \
    --native|-n --nonblocking --help|-h";

/// `pyrefly check --help` (pyrefly 1.5.3; clap).
const PYREFLY_CHECK: &str = "--threads|-j= --project-excludes= --color= --extend-project-excludes= --exclude-scripts \
    --verbose|-v --force-exclude --config|-c= --watch --help|-h --output|-o= \
    --output-format= --debug-info= --report-binding-memory= --report-trace= \
    --dependency-graph= --report-timings= --report-glean= --report-glean-ownership \
    --glean-stdlib-root= --report-scip= --report-scip-project-name= \
    --report-scip-project-version= --report-pysa= --report-pysa-format= \
    --report-demand-tree= --only= --progress-bar= --relative-to= --baseline= \
    --baseline-error-level= --update-baseline --prune-baseline --error-stale-baseline \
    --min-severity= --check-all|-a --suppress-errors --expectations --preset|-p= \
    --search-path= --python-version= --python-platform= --site-packages-path= \
    --conda-environment= --python-interpreter-path= --fallback-python-interpreter-name= \
    --skip-interpreter-query --typeshed-path= --module-names= --replace-imports-with-any= \
    --ignore-missing-imports= --replace-untyped-imports-with-any= --script-command= \
    --untyped-def-behavior= --infer-return-types= --enabled-ignores= \
    --type-ignore-unknown-tag-behavior= --error= --warn= --ignore= --info= \
    --recursion-depth-limit= --recursion-overflow-handler= --pytorch-efficiency-lints= \
    --tensor-shapes=";

/// `pip-audit --help` (pip-audit 2.10.1).
const PIP_AUDIT: &str = "--help|-h --version|-V --local|-l --requirement|-r= --locked --format|-f= \
    --vulnerability-service|-s= --osv-url= --dry-run|-d --strict|-S --desc=* --aliases=* \
    --cache-dir= --progress-spinner= --timeout= --path= --verbose|-v --fix --require-hashes \
    --index-url= --extra-index-url= --skip-editable --no-deps --output|-o= --ignore-vuln= \
    --disable-pip";

/// `bandit --help` (bandit 1.9.4).
const BANDIT: &str = "--help|-h --recursive|-r --aggregate|-a= --number|-n= --configfile|-c= --profile|-p= \
    --tests|-t= --skip|-s= --level|-l --severity-level= --confidence|-i --confidence-level= \
    --format|-f= --msg-template= --output|-o=* --verbose|-v --debug|-d --quiet|--silent|-q \
    --ignore-nosec --exclude|-x= --baseline|-b= --ini= --exit-zero --version";

/// `vulture --help` (vulture 2.16).
const VULTURE: &str = "--help|-h --exclude= --ignore-decorators= --ignore-names= --make-whitelist \
    --min-confidence= --sort-by-size --config= --verbose|-v --version";

/// `codespell --help` (codespell 2.4.3).
const CODESPELL: &str = "--help|-h --version --disable-colors|-d --enable-colors|-c --write-changes|-w \
    --dictionary|-D= --builtin= --ignore-regex= --ignore-multiline-regex= --ignore-words|-I= \
    --ignore-words-list|-L= --uri-ignore-words-list= --regex|-r= --uri-regex= --summary|-s \
    --count --skip|-S= --exclude-file|-x= --interactive|-i= --quiet-level|-q= \
    --hard-encoding-detection|-e --check-filenames|-f --check-hidden|-H --after-context|-A= \
    --before-context|-B= --context|-C= --ignore-sic --stdin-single-line --config= --toml=";

/// `pyupgrade --help` (pyupgrade 3.x, 2026-12).
const PYUPGRADE: &str = "--help|-h --exit-zero-even-if-changed --keep-percent-format --keep-mock \
    --keep-runtime-typing --py3-plus|--py3-only --py36-plus --py37-plus --py38-plus \
    --py39-plus --py310-plus --py311-plus --py312-plus --py313-plus --py314-plus \
    --py315-plus";

/// `nbstripout --help` (nbstripout 0.9.2).
const NBSTRIPOUT: &str = "--help|-h --dry-run --install --uninstall --is-installed --status --version --verify \
    --keep-count --keep-output --drop-output-type=+ --keep-output-type=+ --keep-id \
    --extra-keys= --keep-metadata-keys= --drop-empty-cells --drop-tagged-cells= \
    --strip-init-cells --attributes= --global --system --python= --force|-f --max-size= \
    --mode|-m= --textconv|-t --unix-newlines";

/// `cibuildwheel --help` (cibuildwheel 3.x, 2026-12).
const CIBUILDWHEEL: &str = "--help|-h --platform= --archs= --enable= --only= --output-dir= --config-file= \
    --print-build-identifiers --clean-cache --allow-empty --debug-traceback";

/// `pyproject-build --help` (build 1.6.1).
const PYPROJECT_BUILD: &str = "--help|-h --version|-V --quiet|-q --verbose|-v --outdir|-o= --sdist-extract-dir= \
    --sdist|-s --wheel|-w --metadata --report= --config-setting|-C= --config-json= \
    --installer= --no-isolation|-n --env-dir= --dependency-constraints-txt= \
    --skip-dependency-check|-x";

/// `sphinx-build --help` (Sphinx 9.2).
const SPHINX_BUILD: &str = "--help|-h --version --builder|-b= --jobs|-j= --write-all|-a --fresh-env|-E \
    --doctree-dir|-d= --conf-dir|-c= --isolated|-C --define|-D= --html-define|-A= --tag|-t= \
    --nitpicky|-n --verbose|-v --quiet|-q --silent|-Q --color --no-color|-N \
    --warning-file|-w= --fail-on-warning|-W --show-traceback|-T --pdb|-P \
    --exception-on-warning";

/// `datamodel-codegen --help` (datamodel-code-generator 0.112; argparse without
/// abbreviations), without the options with effects beyond writing the models: remote
/// references and the lock of them, custom formatters (code), the `pyproject.toml`
/// jobs, profiles and writers, the client and server generators, skills, checks and
/// watching (the command is unknown with them).
const DATAMODEL_CODEGEN: &str = "--additional-imports= --class-decorators= --external-ref-mapping=+ --formatters=+ \
    --http-backend= --http-headers=+ --http-ignore-tls --http-query-parameters=+ \
    --http-timeout= \
    --ignore-ref-siblings-by-schema-version|--no-ignore-ref-siblings-by-schema-version \
    --input= --input-file-type= --no-formatters --output= --output-model-type= --preset= \
    --read-dynamic-anchors-in-document-order|--no-read-dynamic-anchors-in-document-order \
    --read-escaped-ref-pointers|--no-read-escaped-ref-pointers \
    --read-ids-with-empty-fragment|--no-read-ids-with-empty-fragment \
    --read-input-model-dataclass-fields-by-alias|--no-read-input-model-dataclass-fields-by-alias \
    --read-one-member-combinators-as-their-member|--no-read-one-member-combinators-as-their-member \
    --read-ref-siblings-in-closed-allof-members|--no-read-ref-siblings-in-closed-allof-members \
    --read-refs-in-their-resources|--no-read-refs-in-their-resources \
    --read-schema-version-per-document|--no-read-schema-version-per-document \
    --read-single-allof-refs-in-their-documents|--no-read-single-allof-refs-in-their-documents \
    --read-yaml-1-1-numbers-as-text|--no-read-yaml-1-1-numbers-as-text --schema-version= \
    --schema-version-mode= --strict-refs --untrusted-input|--no-untrusted-input \
    --allof-class-hierarchy= --allof-merge-mode= --base-class= --base-class-map= \
    --disable-future-imports \
    --distribute-allof-over-object-branches|--no-distribute-allof-over-object-branches \
    --distribute-allof-over-unions|--no-distribute-allof-over-unions \
    --enum-field-as-literal= --enum-field-as-literal-map= --field-constraints \
    --filter-literal-values|--no-filter-literal-values --ignore-enum-constraints \
    --import-overrides= --intersect-allof-keywords|--no-intersect-allof-keywords \
    --intersect-combined-schema-keywords|--no-intersect-combined-schema-keywords \
    --intersect-merged-allof-members|--no-intersect-merged-allof-members \
    --keep-constrained-map-roots-as-classes|--no-keep-constrained-map-roots-as-classes \
    --keep-enum-member-values|--no-keep-enum-member-values \
    --keep-string-keywords-beside-formats|--no-keep-string-keywords-beside-formats \
    --merge-shared-variant-tags|--no-merge-shared-variant-tags \
    --omit-redundant-constraints|--no-omit-redundant-constraints --open-enum-base-class-map= \
    --open-enums= \
    --read-allof-parents-as-their-models|--no-read-allof-parents-as-their-models \
    --read-allof-parents-in-mro-order|--no-read-allof-parents-in-mro-order \
    --read-const-beside-enum|--no-read-const-beside-enum \
    --read-format-as-annotation|--no-read-format-as-annotation \
    --read-inherited-property-schemas-in-mro-order|--no-read-inherited-property-schemas-in-mro-order \
    --read-kubernetes-extensions|--no-read-kubernetes-extensions \
    --read-length-keywords-by-type|--no-read-length-keywords-by-type \
    --read-mapping-keys-by-schema-tag-type|--no-read-mapping-keys-by-schema-tag-type \
    --read-msgspec-union-bounds-exactly|--no-read-msgspec-union-bounds-exactly \
    --read-object-keywords-by-type|--no-read-object-keywords-by-type \
    --read-set-item-fields-in-class-order|--no-read-set-item-fields-in-class-order \
    --read-unevaluated-properties|--no-read-unevaluated-properties \
    --read-uuid6-uuid7-uuid8-formats|--no-read-uuid6-uuid7-uuid8-formats \
    --set-default-enum-member --strict-types=+ --type-mappings=+ --type-overrides= \
    --type-overrides-replace-whole-type|--no-type-overrides-replace-whole-type \
    --untyped-value-type= --use-annotated|--no-use-annotated \
    --use-bounds-for-float-const|--no-use-bounds-for-float-const \
    --use-bytes-for-content-media-type|--no-use-bytes-for-content-media-type \
    --use-closed-typed-dict|--no-use-closed-typed-dict --use-decimal-for-multiple-of \
    --use-decimal-in-field-forms|--no-use-decimal-in-field-forms \
    --use-encoded-str-for-constrained-base64|--no-use-encoded-str-for-constrained-base64 \
    --use-enum-values-in-discriminator --use-generic-container-types \
    --use-non-positive-negative-number-constrained-types \
    --use-object-type|--no-use-object-type --use-one-literal-as-default \
    --use-one-model-per-ref-site|--no-use-one-model-per-ref-site \
    --use-plain-alias-for-recursive-models|--no-use-plain-alias-for-recursive-models \
    --use-root-model-type-alias \
    --use-root-types-for-mixed-union-map-keys|--no-use-root-types-for-mixed-union-map-keys \
    --use-serialize-as-any \
    --use-serialize-as-any-for-every-subclass|--no-use-serialize-as-any-for-every-subclass \
    --use-single-dict-for-object-maps|--no-use-single-dict-for-object-maps \
    --use-single-value-enum-as-const|--no-use-single-value-enum-as-const \
    --use-site-models-for-constrained-refs|--no-use-site-models-for-constrained-refs \
    --use-specialized-enum|--no-use-specialized-enum \
    --use-standard-collections|--no-use-standard-collections \
    --use-strict-str-for-base64|--no-use-strict-str-for-base64 \
    --use-subclass-enum|--no-use-subclass-enum --use-total-false-for-typed-dict \
    --use-tuple-for-closed-arrays|--no-use-tuple-for-closed-arrays \
    --use-tuple-for-fixed-items|--no-use-tuple-for-fixed-items \
    --use-tuple-for-fixed-length-arrays --use-type-alias --use-type-alias-type \
    --use-typed-map-values-beside-other-types|--no-use-typed-map-values-beside-other-types \
    --use-typed-nullable-map-values|--no-use-typed-nullable-map-values \
    --use-union-operator|--no-use-union-operator \
    --use-unique-items-as-set|--no-use-unique-items-as-set \
    --use-unique-items-as-set-by-value|--no-use-unique-items-as-set-by-value \
    --use-unmapped-variant-tag-values|--no-use-unmapped-variant-tag-values \
    --use-validate-default-for-root-model-type-aliases|--no-use-validate-default-for-root-model-type-aliases \
    --use-x-python-import-for-every-ref|--no-use-x-python-import-for-every-ref \
    --use-x-python-type-as-written|--no-use-x-python-type-as-written \
    --apply-default-values-to-true-properties|--no-apply-default-values-to-true-properties \
    --apply-field-options-to-every-field|--no-apply-field-options-to-every-field \
    --capitalise-enum-members|--capitalize-enum-members \
    --capitalise-numbered-enum-members|--no-capitalise-numbered-enum-members|--capitalize-numbered-enum-members|--no-capitalize-numbered-enum-members \
    --empty-enum-field-name= --field-extra-keys=+ --field-extra-keys-without-x-prefix=+ \
    --field-include-all-keys --field-type-collision-strategy= --force-optional \
    --keep-defaults-of-inherited-required-fields|--no-keep-defaults-of-inherited-required-fields \
    --keep-field-defaults-off-branch-roots|--no-keep-field-defaults-off-branch-roots \
    --keep-null-of-nullable-items|--no-keep-null-of-nullable-items \
    --keep-reference-null-on-merged-models|--no-keep-reference-null-on-merged-models \
    --model-extra-keys=+ --model-extra-keys-without-x-prefix=+ --no-alias \
    --omit-incomplete-model-defaults|--no-omit-incomplete-model-defaults \
    --omit-redundant-reference-null|--no-omit-redundant-reference-null \
    --original-field-name-delimiter= \
    --read-nullable-beside-type-list|--no-read-nullable-beside-type-list \
    --remove-special-field-name-prefix \
    --rename-fields-hiding-types-from-type-checkers|--no-rename-fields-hiding-types-from-type-checkers \
    --rename-redeclared-fields-hiding-types|--no-rename-redeclared-fields-hiding-types \
    --serialization-aliases= --snake-case-field|--no-snake-case-field \
    --special-field-name-prefix= --strict-nullable|--no-strict-nullable --strip-default-none \
    --union-mode= --use-attribute-docstrings --use-default \
    --use-default-factory-for-optional-nested-models \
    --use-default-kwarg|--no-use-default-kwarg \
    --use-field-description|--no-use-field-description \
    --use-field-description-example|--no-use-field-description-example \
    --use-frozen-field|--no-use-frozen-field --use-inline-field-description \
    --use-missing-sentinel --use-serialization-alias \
    --use-single-line-docstring|--no-use-single-line-docstring --alias-generator= \
    --all-exports-collision-strategy= --all-exports-scope= --allow-extra-fields \
    --allow-leading-underscore-class-name \
    --allow-population-by-field-name|--no-allow-population-by-field-name --class-name= \
    --class-name-affix-scope= --class-name-prefix= --class-name-suffix= \
    --collapse-constrained-root-models-as-annotated|--no-collapse-constrained-root-models-as-annotated \
    --collapse-reuse-models|--no-collapse-reuse-models \
    --collapse-root-models|--no-collapse-root-models --collapse-root-models-name-strategy= \
    --collapse-shared-parent-wrappers|--no-collapse-shared-parent-wrappers \
    --dataclass-arguments= --disable-appending-item-suffix \
    --disable-timestamp|--no-disable-timestamp --duplicate-name-suffix= \
    --enable-command-header --enable-faux-immutability --enable-generated-header-marker \
    --enable-version-header --extra-fields= --frozen-dataclasses \
    --infer-union-discriminators|--no-infer-union-discriminators --infer-union-variant-names \
    --keep-bases-beside-generic-base-class|--no-keep-bases-beside-generic-base-class \
    --keep-bases-of-typed-dicts-listed-before-their-parents|--no-keep-bases-of-typed-dicts-listed-before-their-parents \
    --keep-constrained-root-models-in-every-container|--no-keep-constrained-root-models-in-every-container \
    --keep-discriminators-on-collapsed-root-models|--no-keep-discriminators-on-collapsed-root-models \
    --keep-enum-literal-aliases|--no-keep-enum-literal-aliases \
    --keep-false-dataclass-arguments|--no-keep-false-dataclass-arguments \
    --keep-inherited-dataclass-config|--no-keep-inherited-dataclass-config \
    --keep-model-order \
    --keep-reference-null-on-collapsed-root-models|--no-keep-reference-null-on-collapsed-root-models \
    --keep-root-model-bases-of-fieldless-children|--no-keep-root-model-bases-of-fieldless-children \
    --keep-self-referencing-array-items|--no-keep-self-referencing-array-items \
    --keep-shared-members-on-collapsed-root-models|--no-keep-shared-members-on-collapsed-root-models \
    --keep-singular-words-in-item-names|--no-keep-singular-words-in-item-names \
    --keyword-only --merge-config-of-generated-bases|--no-merge-config-of-generated-bases \
    --merge-message-trait-headers|--no-merge-message-trait-headers \
    --merge-msgspec-str-like-union-members|--no-merge-msgspec-str-like-union-members \
    --model-name-map= --module-split-mode= \
    --name-allof-union-members-after-branches|--no-name-allof-union-members-after-branches \
    --name-converted-payloads-by-message|--no-name-converted-payloads-by-message \
    --naming-strategy= \
    --order-bool-before-float-union-members|--no-order-bool-before-float-union-members \
    --order-constructor-fields-by=+ --output-date-class= --output-datetime-class= \
    --parent-scoped-naming \
    --pin-aliases-with-alias-generator|--no-pin-aliases-with-alias-generator \
    --remove-unused-models-beside-type-overrides|--no-remove-unused-models-beside-type-overrides \
    --rename-submodules-hidden-by-classes|--no-rename-submodules-hidden-by-classes \
    --reuse-model|--no-reuse-model --reuse-scope= --shared-module-name= \
    --singularize-last-word-of-item-names|--no-singularize-last-word-of-item-names \
    --skip-root-model --strict-dotted-module-names|--no-strict-dotted-module-names \
    --tag-msgspec-by-payload-name|--no-tag-msgspec-by-payload-name \
    --target-pydantic-version= --target-python-version= \
    --treat-dot-as-module|--no-treat-dot-as-module \
    --use-duplicate-name-suffix-for-every-collision|--no-use-duplicate-name-suffix-for-every-collision \
    --use-exact-imports --use-generic-base-class \
    --use-msgspec-forbid-unknown-fields|--no-use-msgspec-forbid-unknown-fields \
    --use-msgspec-meta-for-map-keys|--no-use-msgspec-meta-for-map-keys \
    --use-msgspec-nullable-enum-alias --use-msgspec-tagged-unions --use-pendulum \
    --use-root-model-any-for-custom-type-path|--no-use-root-model-any-for-custom-type-path \
    --use-root-model-sequence-interface --use-schema-description|--no-use-schema-description \
    --use-standard-primitive-types|--no-use-standard-primitive-types \
    --use-str-for-formats-msgspec-cannot-decode|--no-use-str-for-formats-msgspec-cannot-decode \
    --use-tag-as-union-variant-name --use-title-as-name|--no-use-title-as-name --aliases= \
    --check-pattern-maps-strictly|--no-check-pattern-maps-strictly --custom-file-header= \
    --custom-file-header-mode= --custom-file-header-path= --custom-template-dir= \
    --default-values= --deserialize-default-values=+ --encoding= --extra-template-data= \
    --generate-schema-validators --no-deserialize-default-values \
    --schema-validator-base-class-name= --schema-validator-type= --use-double-quotes \
    --use-type-checking-imports|--no-use-type-checking-imports --validators= \
    --wrap-string-literal \
    --dedupe-numbered-request-response-variants|--no-dedupe-numbered-request-response-variants \
    --dedupe-request-response-variants|--no-dedupe-request-response-variants \
    --include-path-parameters --keep-content-parameter-refs|--no-keep-content-parameter-refs \
    --keep-first-character-of-path-keys|--no-keep-first-character-of-path-keys \
    --openapi-as-definitions=+ --openapi-include-info-version --openapi-include-paths=+ \
    --openapi-scopes=+ --read-only-write-only-model-type= \
    --skip-path-extension-keys|--no-skip-path-extension-keys \
    --use-enum-field-as-literal-in-operations|--no-use-enum-field-as-literal-in-operations \
    --use-operation-id-as-name --use-status-code-in-response-name --validation \
    --graphql-no-typename --debug --disable-warnings --fail-on-multi-module-stdout \
    --ignore-pyproject --no-color \
    --read-implied-options-from-merged-values|--no-read-implied-options-from-merged-values \
    --version --help|-h";

/// `cookiecutter --help` (cookiecutter 2.7.1; click).
const COOKIECUTTER: &str = "--version|-V --no-input --checkout|-c= --directory= --verbose|-v --replay --replay-file= \
    --overwrite-if-exists|-f --skip-if-file-exists|-s --output-dir|-o= --config-file= \
    --default-config --debug-file= --accept-hooks= --list-installed|-l \
    --keep-project-on-failure --help|-h";
