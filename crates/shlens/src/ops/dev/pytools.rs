//! The other tools of the Python stack: hatch, and the modules of the standard library
//! with an operation of their own (`python -m venv`, `http.server`, `json.tool`, …).

use super::pyopts::{self, ARGPARSE, CLICK};
use super::python::{asked, file_targets, opts};
use super::*;
use crate::ops::system::help_op;

pub(super) fn is_tool(name: &str) -> bool {
    matches!(name, "hatch")
}

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "hatch" => hatch(cx),
        _ => None,
    }
}

// ------------------------------------------------------------------ hatch

/// `hatch --help` (hatch 1.18.2; click): the options before the subcommand.
const HATCH: &str = "--env|-e= --project|-p= --verbose|-v --quiet|-q --color --no-color \
    --interactive --no-interactive --data-dir= --cache-dir= --config= --version --help|-h";

/// `hatch SUB --help` (hatch 1.18.2).
fn hatch_table(sub: &str) -> Option<&'static str> {
    Some(match sub {
        "test" => {
            "--randomize|-r --parallel|-p --retries= --retry-delay= --cover|-c \
            --cover-quiet --cover-xml --cover-xml-output= --all|-a --python|-py= \
            --include|-i= --exclude|-x= --show|-s --help|-h"
        }
        "fmt" => "--check --linter|-l --formatter|-f --sync --help|-h",
        "build" => {
            "--target|-t= --all|-a --hooks-only --no-hooks --ext --clean|-c \
            --clean-hooks-after --help|-h"
        }
        "clean" => "--target|-t= --hooks-only --no-hooks --ext --help|-h",
        "version" => "--force|-f --help|-h",
        "publish" => {
            "--repo|-r= --user|-u= --auth|-a= --ca-cert= --client-cert= \
            --client-key= --no-prompt|-n --initialize-auth --publisher|-p= --option|-o= \
            --yes|-y --help|-h"
        }
        "shell" => "--name= --path= --help|-h",
        "new" => "--interactive|-i --cli --init --help|-h",
        "status" | "env" | "python" => "--help|-h",
        _ => return None,
    })
}

/// The version parts `hatch version` bumps (hatchling's standard scheme).
const HATCH_BUMPS: &[&str] = &[
    "major", "minor", "micro", "patch", "fix", "a", "alpha", "b", "beta", "c", "rc", "pre",
    "preview", "r", "rev", "post", "dev", "release",
];

fn hatch(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, HATCH, CLICK)?;
    if let Some(o) = asked(&global, "hatch", "hatch") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let rest = cx.args.get(at + 1..).unwrap_or_default();
    let env = global.value(&["--env"]);
    let in_env = |env: Option<&str>| match env {
        Some(e) => format!("in the hatch environment {}", q(e)),
        None => "in a hatch environment".to_string(),
    };
    let project = global.value(&["--project"]).map_or(String::new(), |p| {
        format!(", in the project {}", q(&p.text))
    });
    let what = format!("hatch {sub}");
    let mut o = match sub {
        // `hatch run [±SELECTOR]… [ENV:]NAME ARGS`: no options of its own; NAME is a
        // script of the environment or a command.
        "run" => {
            let start = rest
                .iter()
                .position(|w| !(w.text.starts_with('+') || w.text.starts_with('-')))?;
            let words = rest.get(start..).unwrap_or_default();
            let first = words.first()?;
            if first.dynamic {
                return None;
            }
            let (env, name) = match first.text.split_once(':') {
                Some((e, n)) if !e.is_empty() => (Some(e), n.to_string()),
                _ => (env.map(|e| e.text.as_str()), first.text.clone()),
            };
            let shown: Vec<&str> = std::iter::once(name.as_str())
                .chain(
                    words
                        .get(1..)
                        .unwrap_or_default()
                        .iter()
                        .map(|w| w.text.as_str()),
                )
                .collect();
            op(
                Category::RunCode,
                &format!("run {} {}", q(&shown.join(" ")), in_env(env)),
                "hatch run",
            )
        }
        "test" => {
            // Unknown options and the arguments go to pytest.
            let (a, args) = hatch_args(rest, hatch_table(sub)?)?;
            if let Some(o) = asked(&a, "hatch", &what) {
                return Some(o);
            }
            if a.has(&["--show"]) {
                return Some(
                    op(
                        Category::Print,
                        "show the hatch test environments",
                        "show envs",
                    )
                    .outputs(vec![Target::Stdout]),
                );
            }
            let mut phrase = "run the tests with hatch".to_string();
            if a.has(&["--all"]) {
                phrase.push_str(" in all environments");
            }
            phrase.push_str(&with_args(args));
            if a.has(&["--cover"]) || a.has(&["--cover-xml"]) {
                phrase.push_str(", measuring coverage");
            }
            op(Category::RunCode, &phrase, "run tests")
                .outputs(file_targets(cx, &a.values(&["--cover-xml-output"])))
        }
        "fmt" => {
            let a = opts!(rest, hatch_table(sub)?, CLICK, "hatch", &what);
            // The arguments go to ruff: only paths are read here.
            if a.operands.iter().any(|w| w.text.starts_with('-')) {
                return None;
            }
            let what = place(cx, &a.operands);
            let targets = paths(cx, &a.operands);
            let (fix, check) = match (a.has(&["--linter"]), a.has(&["--formatter"])) {
                (true, false) => ("lint and fix", "lint"),
                (false, true) => ("format", "check the formatting of"),
                _ => ("format and lint-fix", "check the formatting and lint"),
            };
            let what = if a.operands.is_empty() {
                "the project".to_string()
            } else {
                what
            };
            if a.has(&["--check"]) {
                op(
                    Category::Other,
                    &format!("{check} {what} with hatch"),
                    "check formatting",
                )
                .inputs(targets)
            } else {
                op(
                    Category::Edit,
                    &format!("{fix} {what} with hatch"),
                    "format",
                )
                .inputs(targets.clone())
                .outputs(targets)
            }
        }
        "build" => {
            let a = opts!(rest, hatch_table(sub)?, CLICK, "hatch", &what);
            let targets = a
                .values(&["--target"])
                .iter()
                .map(|t| q(&t.text))
                .collect::<Vec<_>>();
            let kind = if targets.is_empty() {
                String::new()
            } else {
                format!(" ({})", targets.join(", "))
            };
            match a.operands.as_slice() {
                [] => op(
                    Category::Other,
                    &format!("build the package with hatch{kind}"),
                    "build",
                ),
                [dir] => op(
                    Category::Write,
                    &format!("build the package with hatch{kind} into {}", cx.show(dir)),
                    "build",
                )
                .outputs(vec![cx.target(dir)]),
                _ => return None,
            }
        }
        "clean" => {
            let a = opts!(rest, hatch_table(sub)?, CLICK, "hatch", &what);
            match a.operands.as_slice() {
                [] => op(
                    Category::Delete,
                    "remove the build artifacts with hatch",
                    "clean",
                ),
                [dir] => op(
                    Category::Delete,
                    &format!("remove the build artifacts in {} with hatch", cx.show(dir)),
                    "clean",
                ),
                _ => return None,
            }
        }
        "version" => {
            let a = opts!(rest, hatch_table(sub)?, CLICK, "hatch", &what);
            match a.operands.as_slice() {
                [] => op(Category::Print, "print the project version", "version")
                    .outputs(vec![Target::Stdout]),
                [v] if v.text.split(',').all(|part| HATCH_BUMPS.contains(&part)) => op(
                    Category::Edit,
                    &format!("bump the project version ({})", v.text),
                    "bump version",
                ),
                [v] if !v.dynamic => op(
                    Category::Edit,
                    &format!("set the project version to {}", v.text),
                    "set version",
                ),
                _ => return None,
            }
        }
        "publish" => {
            let a = opts!(rest, hatch_table(sub)?, CLICK, "hatch", &what);
            let what = match a.operands.as_slice() {
                [] => "the package".to_string(),
                files => list(files.iter().map(|w| cx.show(w)).collect()),
            };
            op(Category::Send, &format!("publish {what}"), "publish")
                .inputs(cx.targets(&a.operands))
        }
        "shell" => {
            let a = opts!(rest, hatch_table(sub)?, CLICK, "hatch", &what);
            let env = match a.operands.as_slice() {
                [] => env.map(|e| e.text.as_str()),
                [e] => Some(e.text.as_str()),
                _ => return None,
            };
            op(
                Category::RunCode,
                &format!("start a shell {}", in_env(env)),
                "shell",
            )
        }
        "env" => {
            let (a, at) = pyopts::before_operand(rest, "--help|-h", CLICK)?;
            if let Some(o) = asked(&a, "hatch", "hatch env") {
                return Some(o);
            }
            let inner = rest.get(at)?.text.as_str();
            let table = match inner {
                "show" => "--ascii --json --internal|-i --help|-h",
                "create" | "remove" | "prune" | "find" => "--help|-h",
                _ => return None,
            };
            let a = opts!(
                rest.get(at + 1..).unwrap_or_default(),
                table,
                CLICK,
                "hatch",
                &format!("hatch env {inner}")
            );
            let named = match a.operands.as_slice() {
                [] => None,
                [e] if inner != "prune" => Some(e.text.as_str()),
                _ if inner == "show" => None,
                _ => return None,
            };
            let the = |e: Option<&str>| match e.or(env.map(|e| e.text.as_str())) {
                Some(e) => format!("the hatch environment {}", q(e)),
                None => "the default hatch environment".to_string(),
            };
            match inner {
                "create" => op(
                    Category::Fetch,
                    &format!("create {}", the(named)),
                    "create env",
                ),
                "remove" => op(
                    Category::Delete,
                    &format!("remove {}", the(named)),
                    "remove env",
                ),
                "prune" => op(
                    Category::Delete,
                    "remove all hatch environments",
                    "prune envs",
                ),
                "find" => op(
                    Category::Print,
                    &format!("print the folder of {}", the(named)),
                    "find env",
                )
                .outputs(vec![Target::Stdout]),
                _ => op(Category::Print, "list the hatch environments", "show envs")
                    .outputs(vec![Target::Stdout]),
            }
        }
        "status" => {
            let a = opts!(rest, hatch_table(sub)?, CLICK, "hatch", &what);
            if !a.operands.is_empty() {
                return None;
            }
            op(Category::Print, "show the hatch project status", "status")
                .outputs(vec![Target::Stdout])
        }
        "new" => {
            let a = opts!(rest, hatch_table(sub)?, CLICK, "hatch", &what);
            match a.operands.as_slice() {
                [] if a.has(&["--init"]) => op(
                    Category::Write,
                    &format!("turn {} into a hatch project", cx.here()),
                    "init project",
                ),
                [name] => op(
                    Category::Write,
                    &format!("create the Python project {}", q(&name.text)),
                    "new project",
                ),
                [name, dir] => op(
                    Category::Write,
                    &format!(
                        "create the Python project {} in {}",
                        q(&name.text),
                        cx.show(dir)
                    ),
                    "new project",
                )
                .outputs(vec![cx.target(dir)]),
                _ => return None,
            }
        }
        "python" => {
            let (a, at) = pyopts::before_operand(rest, "--help|-h", CLICK)?;
            if let Some(o) = asked(&a, "hatch", "hatch python") {
                return Some(o);
            }
            let inner = rest.get(at)?.text.as_str();
            let table = match inner {
                "install" => "--private --update|-u --dir|-d= --help|-h",
                "remove" | "update" => "--dir|-d= --help|-h",
                "show" => "--ascii --dir|-d= --help|-h",
                _ => return None,
            };
            let a = opts!(
                rest.get(at + 1..).unwrap_or_default(),
                table,
                CLICK,
                "hatch",
                &format!("hatch python {inner}")
            );
            // `-d DIR`: Pythons in another folder: not read.
            if a.has(&["--dir"]) {
                return None;
            }
            let names = texts(&a.operands).join(", ");
            match inner {
                "show" if a.operands.is_empty() => op(
                    Category::Print,
                    "list the Python versions hatch manages",
                    "list Pythons",
                )
                .outputs(vec![Target::Stdout]),
                "install" if !names.is_empty() => op(
                    Category::Fetch,
                    &format!("install Python {names}"),
                    "install Python",
                ),
                "update" if !names.is_empty() => op(
                    Category::Fetch,
                    &format!("update Python {names}"),
                    "update Python",
                ),
                "remove" if !names.is_empty() => op(
                    Category::Delete,
                    &format!("uninstall Python {names}"),
                    "uninstall Python",
                ),
                _ => return None,
            }
        }
        "help" => return (rest.len() <= 1).then(|| help_op("hatch")),
        _ => return None,
    };
    o.phrase.push_str(&project);
    o.inputs
        .extend(file_targets(cx, &global.values(&["--config"])));
    Some(o)
}

/// `hatch test`'s own options, up to the first word that is none of them: that word
/// and the rest go to pytest.
fn hatch_args<'a>(words: &'a [Word], table: &'static str) -> Option<(Args<'a>, &'a [Word])> {
    let mut end = 0;
    while let Some(w) = words.get(end) {
        if w.text == "--" {
            let a = pyopts::read(&words[..end], table, CLICK)?;
            return Some((a, words.get(end + 1..).unwrap_or_default()));
        }
        let name = w.text.split('=').next().unwrap_or_default();
        let Some(o) = crate::ops::modern::lookup(table, name) else {
            break;
        };
        end += 1;
        if o.takes != crate::ops::modern::Takes::Nothing && !w.text.contains('=') {
            end += 1;
        }
    }
    let end = end.min(words.len());
    let a = pyopts::read(&words[..end], table, CLICK)?;
    Some((a, words.get(end..).unwrap_or_default()))
}

// ------------------------------------------------------------------ python -m (stdlib)

/// `python3 -m venv --help` (Python 3.15).
const VENV: &str = "--help|-h --system-site-packages --symlinks --copies --clear --upgrade \
    --without-pip --prompt= --upgrade-deps --without-scm-ignore-files";

/// `python3 -m http.server --help` (Python 3.15).
const HTTP_SERVER: &str = "--help|-h --bind|-b= --directory|-d= --protocol|-p= --content-type= \
    --tls-cert= --tls-key= --tls-password-file= --header|-H=2 --cgi";

/// `python3 -m json.tool --help` (Python 3.15).
const JSON_TOOL: &str = "--help|-h --sort-keys --no-ensure-ascii --json-lines --indent= --tab \
    --no-indent --compact --color --no-color";

/// `python3 -m unittest --help`, `… discover --help` (Python 3.15).
const UNITTEST: &str = "--help|-h --verbose|-v --quiet|-q --locals --durations= \
    --failfast|-f --catch|-c --buffer|-b -k= --no-color";

const UNITTEST_DISCOVER: &str = "--help|-h --verbose|-v --quiet|-q --locals --durations= \
    --failfast|-f --catch|-c --buffer|-b -k= --no-color --start-directory|-s= \
    --pattern|-p= --top-level-directory|-t=";

/// `python3 -m compileall --help` (Python 3.15).
const COMPILEALL: &str = "--help|-h -l -r= -f -q -b -d= -s= -p= -x= -i= --workers|-j= \
    --invalidation-mode= -o= -e= --hardlink-dupes";

/// `python3 -m zipfile --help` (Python 3.15).
const ZIPFILE: &str = "--help|-h --list|-l= --extract|-e=2 --create|-c=+ --test|-t= \
    --metadata-encoding=";

/// A module of the standard library with an operation of its own; `None` for others.
pub(super) fn stdlib_module(cx: &Cx, module: &str, rest: &[Word]) -> Option<Operation> {
    let what = format!("python -m {module}");
    let shown = |phrase: &str, short: &str| {
        op(Category::Print, phrase, short).outputs(vec![Target::Stdout])
    };
    Some(match module {
        "venv" => {
            let a = opts!(rest, VENV, ARGPARSE, "python", &what);
            if a.operands.is_empty() {
                return None;
            }
            let replace = if a.has(&["--clear"]) {
                ", replacing an existing one"
            } else if a.has(&["--upgrade"]) {
                ", upgrading an existing one"
            } else {
                ""
            };
            op(
                Category::Write,
                &format!(
                    "create a virtual environment in {}{replace}",
                    list(a.operands.iter().map(|w| cx.show(w)).collect())
                ),
                "create venv",
            )
            .outputs(cx.targets(&a.operands))
        }
        "http.server" => {
            let a = opts!(rest, HTTP_SERVER, ARGPARSE, "python", &what);
            let port = match a.operands.as_slice() {
                [] => "8000".to_string(),
                [p] => p.text.clone(),
                _ => return None,
            };
            let dir = a.value(&["--directory"]);
            let place = dir.map_or_else(|| cx.here(), |d| cx.show(d));
            let mut inputs: Vec<Target> = dir.map(|d| vec![cx.target(d)]).unwrap_or_default();
            for name in ["--tls-cert", "--tls-key", "--tls-password-file"] {
                inputs.extend(file_targets(cx, &a.values(&[name])));
            }
            let scheme = if a.has(&["--tls-cert"]) {
                "HTTPS"
            } else {
                "HTTP"
            };
            op(
                Category::Other,
                &format!("serve {place} over {scheme} on port {port}"),
                "serve files",
            )
            .inputs(inputs)
        }
        "json.tool" => {
            let a = opts!(rest, JSON_TOOL, ARGPARSE, "python", &what);
            let (input, output) = match a.operands.as_slice() {
                [] => (None, None),
                [i] => (Some(*i), None),
                [i, o] => (Some(*i), Some(*o)),
                _ => return None,
            };
            let input = input.filter(|w| w.text != "-");
            let from = match input {
                Some(i) => format!(" in {}", cx.show(i)),
                None => match &cx.io.stdin {
                    crate::ops::Stdin::File(f) => format!(" in {}", f.text),
                    crate::ops::Stdin::Text(_) => " in the given text".to_string(),
                    crate::ops::Stdin::Pipe => " from the input".to_string(),
                    crate::ops::Stdin::Terminal => " from stdin".to_string(),
                },
            };
            let inputs = match input {
                Some(i) => vec![cx.target(i)],
                None => vec![cx.stdin_target()],
            };
            match output.filter(|w| w.text != "-") {
                Some(out) => op(
                    Category::Write,
                    &format!("pretty-print the JSON{from} to {}", cx.show(out)),
                    "format JSON",
                )
                .inputs(inputs)
                .outputs(vec![cx.target(out)]),
                None => op(
                    Category::Transform,
                    &format!("pretty-print the JSON{from}"),
                    "format JSON",
                )
                .inputs(inputs)
                .outputs(vec![Target::Stdout]),
            }
        }
        "unittest" => {
            let discover = rest.first().is_some_and(|w| w.text == "discover");
            if discover {
                let a = opts!(
                    rest.get(1..).unwrap_or_default(),
                    UNITTEST_DISCOVER,
                    ARGPARSE,
                    "python",
                    &what
                );
                let start = a
                    .value(&["--start-directory"])
                    .or(a.operands.first().copied());
                let (phrase, inputs) = match start {
                    Some(s) => (
                        format!("run the tests in {} with unittest", cx.show(s)),
                        vec![cx.target(s)],
                    ),
                    None => ("run the tests with unittest".to_string(), Vec::new()),
                };
                if a.operands.len() > 3 {
                    return None;
                }
                op(Category::RunCode, &phrase, "run tests").inputs(inputs)
            } else {
                let a = opts!(rest, UNITTEST, ARGPARSE, "python", &what);
                let phrase = match a.operands.as_slice() {
                    [] => "run the tests with unittest".to_string(),
                    tests => format!("run the tests {} with unittest", list(quoted(tests))),
                };
                op(Category::RunCode, &phrase, "run tests")
            }
        }
        "compileall" => {
            let a = opts!(rest, COMPILEALL, ARGPARSE, "python", &what);
            let what = place(cx, &a.operands);
            op(
                Category::Other,
                &format!("compile the Python files in {what} to bytecode"),
                "compile",
            )
            .inputs(paths(cx, &a.operands))
        }
        "py_compile" => {
            let a = opts!(rest, "--help|-h --quiet|-q", ARGPARSE, "python", &what);
            if a.operands.is_empty() {
                return None;
            }
            op(
                Category::Other,
                &format!(
                    "compile {} to bytecode",
                    list(a.operands.iter().map(|w| cx.show(w)).collect())
                ),
                "compile",
            )
            .inputs(cx.targets(&a.operands))
        }
        "zipfile" => {
            let a = opts!(rest, ZIPFILE, ARGPARSE, "python", &what);
            let (first, more) = match a.flags.as_slice() {
                [(f, _), ..] => (f.as_str(), &a.flags),
                [] => return None,
            };
            let values: Vec<&Word> = more.iter().filter_map(|(_, v)| v.as_ref()).collect();
            if more
                .iter()
                .any(|(f, _)| f != first && f != "--metadata-encoding")
            {
                return None;
            }
            match (first, values.as_slice(), a.operands.as_slice()) {
                ("--list", [z], []) => shown(
                    &format!("list the contents of {}", cx.show(z)),
                    "list archive",
                )
                .inputs(vec![cx.target(z)]),
                ("--test", [z], []) => op(
                    Category::Archive,
                    &format!("test the archive {}", cx.show(z)),
                    "test archive",
                )
                .inputs(vec![cx.target(z)]),
                ("--extract", [z, dir], []) => op(
                    Category::Archive,
                    &format!("extract {} into {}", cx.show(z), cx.show(dir)),
                    "extract",
                )
                .inputs(vec![cx.target(z)])
                .outputs(vec![cx.target(dir)]),
                ("--create", [z, files @ ..], extra) if !files.is_empty() || !extra.is_empty() => {
                    let files: Vec<&Word> =
                        files.iter().copied().chain(extra.iter().copied()).collect();
                    op(
                        Category::Archive,
                        &format!(
                            "pack {} into {}",
                            list(files.iter().map(|w| cx.show(w)).collect()),
                            cx.show(z)
                        ),
                        "pack",
                    )
                    .inputs(cx.targets(&files))
                    .outputs(vec![cx.target(z)])
                }
                _ => return None,
            }
        }
        _ => return None,
    })
}
