//! Test and release tools of the Python stack: tox, nox, coverage (`coverage run` is a
//! runner, `runner.rs`) and twine.

use super::pyopts::{self, ARGPARSE, ARGPARSE_EXACT, OPTPARSE};
use super::python::{asked, file_targets, opts};
use super::*;

pub(super) fn is_tool(name: &str) -> bool {
    matches!(name, "tox" | "nox" | "coverage" | "twine")
}

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "tox" => tox(cx),
        "nox" => nox(cx),
        "coverage" => coverage(cx),
        "twine" => twine(cx),
        _ => None,
    }
}

fn shown(phrase: &str, short: &str) -> Operation {
    op(Category::Print, phrase, short).outputs(vec![Target::Stdout])
}

// ------------------------------------------------------------------ tox

/// The subcommands of tox (`tox --help`) and their tables.
fn tox_table(sub: &str) -> Option<(&'static str, &'static str)> {
    Some(match sub {
        "run" | "r" => ("run", TOX_RUN),
        "run-parallel" | "p" => ("run-parallel", TOX_PARALLEL),
        "list" | "l" => ("list", TOX_LIST),
        "exec" | "e" => ("exec", TOX_EXEC),
        "legacy" | "le" => ("legacy", TOX),
        _ => return None,
    })
}

fn tox(cx: &Cx) -> Option<Operation> {
    // Without a subcommand tox runs `legacy`; the words after `--` are the commands'
    // own (posargs).
    let (own, posargs) = after_dashdash(cx.args);
    let (sub, table, words) = match own.first().and_then(|w| tox_table(&w.text)) {
        Some((sub, table)) => (sub, table, own.get(1..).unwrap_or_default()),
        None => ("legacy", TOX, own),
    };
    let what = if sub == "legacy" {
        "tox".to_string()
    } else {
        format!("tox {sub}")
    };
    let a = opts!(words, table, ARGPARSE, "tox", &what);
    if !a.operands.is_empty() {
        return None;
    }
    let inputs = file_targets(cx, &a.values(&["--conf"]));
    // The environments live in `--workdir` (written).
    let mut outputs = file_targets(cx, &a.values(&["--result-json"]));
    outputs.extend(file_targets(cx, &a.values(&["--workdir"])));
    let root = a.value(&["--root"]).map_or(String::new(), |r| {
        format!(", for the project in {}", r.text)
    });
    let envs = if let Some(e) = a.value(&["-e"]) {
        let s = if e.text.contains(',') || e.dynamic {
            "s"
        } else {
            ""
        };
        format!("the tox environment{s} {}", q(&e.text))
    } else if !a.values(&["-m"]).is_empty() {
        format!(
            "the tox environments labelled {}",
            list(quoted(&a.values(&["-m"])))
        )
    } else if !a.values(&["-f"]).is_empty() {
        format!(
            "the tox environments with the factors {}",
            list(quoted(&a.values(&["-f"])))
        )
    } else {
        "the default tox environments".to_string()
    };
    if sub == "list" || a.has(&["--listenvs", "--listenvs-all"]) {
        return Some(shown("list the tox environments", "list envs").inputs(inputs));
    }
    if sub == "legacy"
        && (a.has(&["--showconfig", "--help-ini"]) || a.value(&["--devenv"]).is_some())
    {
        return None;
    }
    if sub == "exec" {
        if posargs.is_empty() {
            return None;
        }
        let env = a.value(&["-e"])?;
        return Some(
            op(
                Category::RunCode,
                &format!(
                    "run {} in the tox environment {}{root}",
                    q(&texts(&posargs.iter().collect::<Vec<_>>()).join(" ")),
                    q(&env.text)
                ),
                "tox exec",
            )
            .inputs(inputs)
            .outputs(outputs),
        );
    }
    let o = if a.has(&["--notest"]) {
        op(
            Category::Fetch,
            &format!("set up {envs} without running them{root}"),
            "set up envs",
        )
    } else {
        op(
            Category::RunCode,
            &format!("run {envs}{}{root}", with_args(posargs)),
            "run tox",
        )
    };
    Some(o.inputs(inputs).outputs(outputs))
}

// ------------------------------------------------------------------ nox

fn nox(cx: &Cx) -> Option<Operation> {
    let (own, posargs) = after_dashdash(cx.args);
    let a = opts!(own, NOX, ARGPARSE_EXACT, "nox", "nox");
    if !a.operands.is_empty() {
        return None;
    }
    let inputs = file_targets(cx, &a.values(&["--noxfile"]));
    // nox runs in the folder of its noxfile; the sessions' environments go to `--envdir`.
    let place = a
        .value(&["--noxfile"])
        .and_then(|f| f.text.rsplit_once('/'))
        .map_or(String::new(), |(dir, _)| {
            format!(", in {}", if dir.is_empty() { "/" } else { dir })
        });
    let envdirs = file_targets(cx, &a.values(&["--envdir"]));
    if a.has(&["--list-sessions"]) || a.value(&["--usage"]).is_some() {
        return Some(shown("list the nox sessions", "list sessions").inputs(inputs));
    }
    let sessions = a.values(&["--sessions"]);
    let mut what = match sessions.as_slice() {
        [] => "the nox sessions".to_string(),
        [one] => format!("the nox session {}", q(&one.text)),
        many => format!("the nox sessions {}", list(quoted(many))),
    };
    if let Some(k) = a.value(&["--keywords"]) {
        what.push_str(&format!(" matching {}", q(&k.text)));
    }
    let tags = a.values(&["--tags"]);
    if !tags.is_empty() {
        what.push_str(&format!(" tagged {}", list(quoted(&tags))));
    }
    let o = if a.has(&["--install-only"]) {
        op(
            Category::Fetch,
            &format!("install the dependencies of {what}{place}"),
            "install",
        )
    } else {
        op(
            Category::RunCode,
            &format!("run {what}{}{place}", with_args(posargs)),
            "run nox",
        )
    };
    Some(o.inputs(inputs).outputs(envdirs))
}

// ------------------------------------------------------------------ coverage

fn coverage(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    let table = match sub {
        "report" => COVERAGE_REPORT,
        "html" => COVERAGE_HTML,
        "xml" => COVERAGE_XML,
        "json" => COVERAGE_JSON,
        "lcov" => COVERAGE_LCOV,
        "combine" => COVERAGE_COMBINE,
        "erase" => COVERAGE_ERASE,
        "help" => return (rest.len() <= 1).then(|| crate::ops::system::help_op("coverage")),
        // `coverage run` is a runner; alone, coverage answers help and version.
        _ => {
            return match cx.args {
                [w] if matches!(w.text.as_str(), "--help" | "-h") => {
                    Some(crate::ops::system::help_op("coverage"))
                }
                [w] if w.text == "--version" => Some(crate::ops::system::version_op("coverage")),
                _ => None,
            };
        }
    };
    let a = opts!(
        rest,
        table,
        OPTPARSE,
        "coverage",
        &format!("coverage {sub}")
    );
    let mut inputs = file_targets(cx, &a.values(&["--data-file"]));
    inputs.extend(file_targets(cx, &a.values(&["--rcfile"])));
    let report = |kind: &str, out: Option<&Word>| -> Operation {
        match out.filter(|o| o.text != "-") {
            Some(o) => op(
                Category::Write,
                &format!("write the {kind} coverage report to {}", cx.show(o)),
                "coverage report",
            )
            .outputs(vec![cx.target(o)]),
            None if out.is_some() => shown(
                &format!("print the {kind} coverage report"),
                "coverage report",
            ),
            None => op(
                Category::Write,
                &format!("write the {kind} coverage report"),
                "coverage report",
            ),
        }
    };
    let none = a.operands.is_empty();
    let o = match sub {
        "report" => shown("show the coverage report", "coverage report"),
        "html" => report("HTML", a.value(&["--directory"])),
        "xml" => report("XML", a.value(&["-o"])),
        "json" => report("JSON", a.value(&["-o"])),
        "lcov" => report("LCOV", a.value(&["-o"])),
        "combine" => {
            inputs.extend(cx.targets(&a.operands));
            op(Category::Edit, "combine the coverage data files", "combine")
        }
        "erase" if none => {
            // The file named is deleted, not read.
            let data = a
                .value(&["--data-file"])
                .or_else(|| super::python::variable(cx, "COVERAGE_FILE"));
            let mut o = op(Category::Delete, "erase the coverage data", "erase");
            if let Some(f) = data {
                o.phrase.push_str(&format!(" in {}", cx.show(f)));
                o.outputs.push(cx.target(f));
            }
            return Some(o.inputs(file_targets(cx, &a.values(&["--rcfile"]))));
        }
        _ => return None,
    };
    // The reports take the source files to report on as operands.
    if sub != "combine" {
        inputs.extend(cx.targets(&a.operands));
    }
    Some(o.inputs(inputs))
}

// ------------------------------------------------------------------ twine

fn twine(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, "--help|-h --version --no-color", ARGPARSE)?;
    if let Some(o) = asked(&global, "twine", "twine") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let rest = cx.args.get(at + 1..).unwrap_or_default();
    let table = match sub {
        "upload" => TWINE_UPLOAD,
        "check" => TWINE_CHECK,
        _ => return None,
    };
    let a = opts!(rest, table, ARGPARSE, "twine", &format!("twine {sub}"));
    if a.operands.is_empty() {
        return None;
    }
    let files = list(a.operands.iter().map(|w| cx.show(w)).collect());
    let mut inputs = cx.targets(&a.operands);
    inputs.extend(file_targets(cx, &a.values(&["--config-file"])));
    Some(
        match sub {
            "upload" => {
                let to = match (a.value(&["--repository"]), a.value(&["--repository-url"])) {
                    (Some(r), _) => format!("the repository {}", q(&r.text)),
                    (None, Some(u)) => q(&u.text),
                    (None, None) => "the package index".to_string(),
                };
                op(Category::Send, &format!("upload {files} to {to}"), "upload")
            }
            _ => op(
                Category::Other,
                &format!("check the distributions {files}"),
                "check",
            ),
        }
        .inputs(inputs),
    )
}

// ------------------------------------------------------------------ option tables

/// `tox legacy --help` (tox 4; the form without a subcommand).
const TOX: &str = "--help|-h --colored= --stderr-color= --exit-and-dump-after= --conf|-c= --workdir= \
    --root= --runner= --version --result-json= --no-capture|-i --hashseed= --discover=+ \
    --list-dependencies --no-list-dependencies --help-ini|--hi --showconfig \
    --listenvs-all|-a --listenvs|-l --devenv= --skip-missing-interpreters|-s=* --notest|-n \
    --pkg-only|--sdistonly|-b --installpkg= --fail-fast --develop --no-recreate-pkg \
    --skip-pkg-install --skip-env-install --parallel|-p=* --parallel-live|-o \
    --parallel-no-spinner --pre --force-dep= --sitepackages --alwayscopy --no-provision=* \
    --no-recreate-provision --recreate|-r --override|-x= --verbose|-v --quiet|-q -e= -m=+ \
    -f=+ --skip-env=";

/// `tox run --help`.
const TOX_RUN: &str = "--help|-h --colored= --stderr-color= --exit-and-dump-after= --conf|-c= --workdir= \
    --root= --runner= --result-json= --no-capture|-i --hashseed= --discover=+ \
    --list-dependencies --no-list-dependencies --skip-missing-interpreters|-s=* --notest|-n \
    --pkg-only|--sdistonly|-b --installpkg= --fail-fast --develop --no-recreate-pkg \
    --skip-pkg-install --skip-env-install --version --no-provision=* --no-recreate-provision \
    --recreate|-r --override|-x= --verbose|-v --quiet|-q -e= -m=+ -f=+ --skip-env=";

/// `tox run-parallel --help`.
const TOX_PARALLEL: &str = "--help|-h --colored= --stderr-color= --exit-and-dump-after= --conf|-c= --workdir= \
    --root= --runner= --result-json= --no-capture|-i --hashseed= --discover=+ \
    --list-dependencies --no-list-dependencies --skip-missing-interpreters|-s=* --notest|-n \
    --pkg-only|--sdistonly|-b --installpkg= --fail-fast --develop --no-recreate-pkg \
    --skip-pkg-install --skip-env-install --parallel|-p= --parallel-live|-o \
    --parallel-no-spinner --version --no-provision=* --no-recreate-provision --recreate|-r \
    --override|-x= --verbose|-v --quiet|-q -e= -m=+ -f=+ --skip-env=";

/// `tox list --help`.
const TOX_LIST: &str = "--help|-h --colored= --stderr-color= --exit-and-dump-after= --conf|-c= --workdir= \
    --root= --runner= --no-desc --version --no-provision=* --no-recreate-provision \
    --recreate|-r --override|-x= --verbose|-v --quiet|-q -m=+ -f=+ --skip-env= -d";

/// `tox exec --help`.
const TOX_EXEC: &str = "--help|-h --colored= --stderr-color= --exit-and-dump-after= --conf|-c= --workdir= \
    --root= --runner= --result-json= --hashseed= --discover=+ --list-dependencies \
    --no-list-dependencies -e= --skip-env= --skip-missing-interpreters|-s=* --notest|-n \
    --pkg-only|--sdistonly|-b --installpkg= --fail-fast --develop --no-recreate-pkg \
    --skip-pkg-install --skip-env-install --version --no-provision=* --no-recreate-provision \
    --recreate|-r --override|-x= --verbose|-v --quiet|-q";

/// `nox --help` (nox 2026.10.20).
const NOX: &str = "--help|-h --version --script-mode= --script-venv-backend= --noxfile|-f= --keywords|-k= \
    --sessions|--session|-s|-e=% --tags|-t=% --list-sessions|--list|-l --usage= --json \
    --download-python= --pythons|--python|-p=% --extra-pythons|--extra-python=% \
    --force-pythons|--force-python|-P=% --default-venv-backend|-db= --envdir= \
    --force-venv-backend|-fb= --reuse-existing-virtualenvs|-r \
    --no-reuse-existing-virtualenvs|-N --reuse-venv= --no-venv -R --allow-parallel \
    --no-allow-parallel --error-on-external-run --no-error-on-external-run \
    --error-on-missing-interpreters --no-error-on-missing-interpreters --parallel|-j= \
    --stop-on-first-error|-x --no-stop-on-first-error --no-dependencies --install-only \
    --no-install --non-interactive --report= --verbose|-v --no-verbose --add-timestamp|-ts \
    --nocolor|--no-color --forcecolor|--force-color";

/// `coverage report --help` (coverage 7.18; optparse).
const COVERAGE_REPORT: &str = "--contexts= --data-file= --fail-under= --format= --ignore-errors|-i --include= \
    --keep-combined --omit= --precision= --sort= --show-missing|-m --skip-covered \
    --no-skip-covered --skip-empty --debug= --help|-h --rcfile=";

/// `coverage html --help` (coverage 7.18; optparse).
const COVERAGE_HTML: &str = "--contexts= --directory|-d= --data-file= --fail-under= --ignore-errors|-i --include= \
    --keep-combined --omit= --precision= --quiet|-q --show-contexts --skip-covered \
    --no-skip-covered --skip-empty --title= --debug= --help|-h --rcfile=";

/// `coverage xml --help` (coverage 7.18; optparse).
const COVERAGE_XML: &str = "--data-file= --fail-under= --ignore-errors|-i --include= --keep-combined --omit= -o= \
    --quiet|-q --skip-empty --debug= --help|-h --rcfile=";

/// `coverage json --help` (coverage 7.18; optparse).
const COVERAGE_JSON: &str = "--contexts= --data-file= --fail-under= --ignore-errors|-i --include= --keep-combined \
    --omit= -o= --pretty-print --quiet|-q --show-contexts --debug= --help|-h --rcfile=";

/// `coverage lcov --help` (coverage 7.18; optparse).
const COVERAGE_LCOV: &str = "--data-file= --fail-under= --ignore-errors|-i --include= --keep-combined -o= --omit= \
    --quiet|-q --debug= --help|-h --rcfile=";

/// `coverage combine --help` (coverage 7.18; optparse).
const COVERAGE_COMBINE: &str =
    "--append|-a --data-file= --keep --quiet|-q --debug= --help|-h --rcfile=";

/// `coverage erase --help` (coverage 7.18; optparse).
const COVERAGE_ERASE: &str = "--data-file= --debug= --help|-h --rcfile=";

/// `twine upload --help` (twine 7.0).
const TWINE_UPLOAD: &str = "--help|-h --repository|-r= --repository-url= --attestations --sign|-s --sign-with= \
    --identity|-i= --username|-u= --password|-p= --non-interactive --comment|-c= \
    --config-file= --skip-existing --cert= --client-cert= --verbose --disable-progress-bar";

/// `twine check --help`.
const TWINE_CHECK: &str = "--help|-h --strict";
