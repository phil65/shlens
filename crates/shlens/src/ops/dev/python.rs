//! Python tools: pytest, ruff, ty, mypy, pyright / basedpyright, prek / pre-commit and
//! duty; uv in `uv.rs`, the others of the stack in `pytools.rs`. Each reads its options
//! with the tool's complete table (`pyopts.rs`), from its `--help` (versions at the
//! tables): an option a table doesn't have leaves the command unknown.

use super::pyopts::{self, ARGPARSE, ARGPARSE_EXACT, CLAP, Style};
use super::*;
use crate::ops::system::{help_op, version_op};

/// The Python tools this module and `uv.rs` / `pytools.rs` describe.
pub(super) fn is_tool(name: &str) -> bool {
    matches!(
        name,
        "pytest"
            | "py.test"
            | "ruff"
            | "ty"
            | "mypy"
            | "pyright"
            | "basedpyright"
            | "uv"
            | "uvx"
            | "duty"
            | "prek"
            | "pre-commit"
    ) || super::pytools::is_tool(name)
        || super::pyenv::is_tool(name)
        || super::pytasks::is_tool(name)
        || super::pyapps::is_tool(name)
        || super::pycheck::is_tool(name)
}

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "pytest" | "py.test" => pytest(cx),
        "ruff" => ruff(cx),
        "ty" => ty(cx),
        "mypy" => mypy(cx),
        "pyright" | "basedpyright" => pyright(cx),
        "uv" => super::uv::uv(cx),
        // What `uvx` runs is unwrapped (`runner.rs`); alone it answers help and version.
        "uvx" => match cx.args {
            [w] if matches!(w.text.as_str(), "--help" | "-h") => Some(help_op("uvx")),
            [w] if matches!(w.text.as_str(), "--version" | "-V") => Some(version_op("uvx")),
            _ => None,
        },
        "duty" => duty(cx),
        "prek" => prek(cx),
        "pre-commit" => pre_commit(cx),
        "poetry" | "pdm" | "pixi" => super::pyenv::describe(cx),
        "tox" | "nox" | "coverage" | "twine" => super::pytasks::describe(cx),
        _ if super::pyapps::is_tool(cx.name) => super::pyapps::describe(cx),
        _ if super::pycheck::is_tool(cx.name) => super::pycheck::describe(cx),
        _ => super::pytools::describe(cx),
    }
}

/// The options of `words` read with `table`; the help (of `what`, "uv pip install") or the
/// version (of `tool`) when the first of those flags asks for it.
pub(super) fn read<'a>(words: &'a [Word], table: &'static str, style: Style) -> Option<Args<'a>> {
    pyopts::read(words, table, style)
}

/// The help or version operation when one of the options read asks for it: the tools
/// answer the first one they read. An option of that name with a value is one of the
/// subcommand's own (`uv format --version 0.14.0`: the Ruff version to use).
pub(super) fn asked(a: &Args, tool: &str, what: &str) -> Option<Operation> {
    a.flags.iter().find_map(|(f, v)| match (f.as_str(), v) {
        ("--help", None) => Some(help_op(what)),
        ("--version", None) => Some(version_op(tool)),
        _ => None,
    })
}

/// [`asked`] for a subcommand whose `--version` is a switch of its own (`pdm show
/// --version`: the package's version field).
pub(super) fn asked_help(a: &Args, what: &str) -> Option<Operation> {
    a.flags
        .iter()
        .find_map(|(f, v)| (f == "--help" && v.is_none()).then(|| help_op(what)))
}

/// Reads options and returns the help or version operation from the handler when asked.
macro_rules! opts {
    ($words:expr, $table:expr, $style:expr, $tool:expr, $what:expr) => {{
        let a = $crate::ops::dev::python::read($words, $table, $style)?;
        if let Some(o) = $crate::ops::dev::python::asked(&a, $tool, $what) {
            return Some(o);
        }
        a
    }};
}
pub(super) use opts;

/// A path option's value as an input target, unless it names a device.
pub(super) fn file_targets(cx: &Cx, words: &[&Word]) -> Vec<Target> {
    words
        .iter()
        .filter(|w| !crate::ops::is_device(w))
        .map(|w| cx.target(w))
        .collect()
}

/// `o`, which empties a tool's cache, with the folder the command says that is: by an
/// option, or by the variable `name`. `inside`: the part of it that goes. Everything in
/// there is deleted, whatever it is.
pub(super) fn emptied(
    cx: &Cx,
    mut o: Operation,
    option: Option<&Word>,
    name: &str,
    inside: &str,
) -> Operation {
    let folder = option
        .filter(|w| !w.text.is_empty())
        .or_else(|| variable(cx, name));
    let Some(folder) = folder else { return o };
    let mut folder = folder.clone();
    if !inside.is_empty() {
        folder.text = format!("{}/{inside}", folder.text.trim_end_matches('/'));
    }
    o.phrase
        .push_str(&format!(": {} with everything in it", cx.show(&folder)));
    o.outputs.push(cx.target(&folder));
    o
}

/// ", writing a and b" for the files an option writes, or nothing.
pub(super) fn writing(cx: &Cx, what: &str, words: &[&Word]) -> String {
    let shown: Vec<String> = words
        .iter()
        .filter(|w| !crate::ops::is_device(w))
        .map(|w| cx.show(w))
        .collect();
    if shown.is_empty() {
        String::new()
    } else {
        format!(", writing {what} to {}", list(shown))
    }
}

// ------------------------------------------------------------------ pytest

/// `pytest --help` (pytest 9.2) with the options of pytest-cov, pytest-xdist,
/// pytest-timeout, pytest-asyncio, pytest-rerunfailures, pytest-benchmark,
/// pytest-randomly, pytest-repeat, syrupy and inline-snapshot (their latest releases,
/// 2026-12). An option of another plugin leaves the command unknown.
const PYTEST: &str = "--count= --repeat-scope= \
    -k= -m= --markers --exitfirst|-x --maxfail= --strict-config --strict-markers \
    --strict --fixtures|--funcargs --fixtures-per-test --pdb --pdbcls= --trace \
    --capture= -s --runxfail --lf|--last-failed --ff|--failed-first --nf|--new-first \
    --cache-show=* --cache-clear --lfnf|--last-failed-no-failures= --sw|--stepwise \
    --sw-skip|--stepwise-skip --sw-reset|--stepwise-reset --durations= --durations-min= \
    --verbose|-v --no-header --no-summary --no-fold-skipped --force-short-summary \
    --quiet|-q --verbosity= --report-chars|-r= \
    --disable-warnings|--disable-pytest-warnings --showlocals|-l --no-showlocals --tb= \
    --xfail-tb --show-capture= --full-trace --color= --code-highlight= --pastebin= \
    --junitxml|--junit-xml= --junitprefix|--junit-prefix= --pythonwarnings|-W= \
    --max-warnings= --collect-only|--co --pyargs --ignore= --ignore-glob= --deselect= \
    --confcutdir= --noconftest --keep-duplicates --collect-in-virtualenv \
    --continue-on-collection-errors --import-mode= --doctest-modules --doctest-report= \
    --doctest-glob= --doctest-ignore-import-errors --doctest-continue-on-failure \
    --config-file|-c= --rootdir= --basetemp= --version|-V --help|-h -p= \
    --disable-plugin-autoload --trace-config --debug=* --override-ini|-o= --assert= \
    --setup-only --setup-show --setup-plan --log-level= --log-format= --log-date-format= \
    --log-cli-level= --log-cli-format= --log-cli-date-format= --log-file= \
    --log-file-mode= --log-file-level= --log-file-format= --log-file-date-format= \
    --log-auto-indent= --log-disable= --cov=* --cov-reset --cov-report= --cov-config= \
    --no-cov-on-fail --no-cov --cov-fail-under= --cov-append --cov-branch \
    --cov-precision= --cov-context= --timeout= --timeout_method= --timeout-method= \
    --timeout-disable-debugger-detection --session-timeout= --force-reruns= \
    --only-rerun= --reruns= --reruns-delay= --reruns-delay-backoff-factor= \
    --rerun-except= --rerun-exclude-path= --reruns-mode= --fail-on-flaky \
    --rerun-show-tracebacks --max-suite-reruns= --numprocesses|-n= --maxprocesses= \
    --max-worker-restart= --ramp= --dist= --loadscope-reorder --no-loadscope-reorder \
    --tx= --px= -d --rsyncdir= --rsyncignore= --testrunuid= --maxschedchunk= \
    --looponfail|-f --benchmark-min-time= --benchmark-max-time= --benchmark-min-rounds= \
    --benchmark-precision= --benchmark-confidence= --benchmark-timer= \
    --benchmark-calibration-precision= --benchmark-warmup=* \
    --benchmark-warmup-iterations= --benchmark-disable-gc --benchmark-skip \
    --benchmark-disable --benchmark-enable --benchmark-only --benchmark-save= \
    --benchmark-autosave --benchmark-save-data --benchmark-json= --benchmark-compare=* \
    --benchmark-compare-fail=+ --benchmark-cprofile= --benchmark-cprofile-loops= \
    --benchmark-cprofile-top= --benchmark-cprofile-dump=* --benchmark-storage= \
    --benchmark-netrc=* --benchmark-verbose --benchmark-quiet --benchmark-sort= \
    --benchmark-group-by= --benchmark-columns= --benchmark-name= --benchmark-time-unit= \
    --benchmark-histogram=* --snapshot-update --snapshot-update-new-only \
    --snapshot-warn-unused --snapshot-disable-unused --snapshot-no-cleanup \
    --snapshot-details --snapshot-default-extension= --snapshot-no-colors \
    --snapshot-patch-pycharm-diff --snapshot-diff-mode= \
    --snapshot-ignore-file-extensions= --snapshot-dirname= --snapshot-declaration-order \
    --snapshot-file-lock-timeout= --randomly-seed= --randomly-dont-reset-seed \
    --randomly-dont-reorganize --inline-snapshot= --asyncio-mode= --asyncio-debug";

/// The `--inline-snapshot` modes that change the source of the tests.
const INLINE_SNAPSHOT_EDITS: &[&str] = &["create", "fix", "update", "trim", "review"];

fn pytest(cx: &Cx) -> Option<Operation> {
    // pytest-cov's `--cov-report=` (empty) turns the reports off: no file. The reader
    // refuses other empty values, which would name an empty file.
    let end = cx.args.iter().position(|w| w.text == "--");
    let words: Vec<Word> = cx
        .args
        .iter()
        .enumerate()
        .filter(|(i, w)| end.is_some_and(|e| *i > e) || w.text != "--cov-report=")
        .map(|(_, w)| w.clone())
        .collect();
    let a = opts!(&words, PYTEST, ARGPARSE_EXACT, "pytest", "pytest");
    // pytest-xdist's `--tx` / `--rsyncdir` run the tests on other machines.
    if a.has(&["--tx", "--rsyncdir"]) {
        return None;
    }
    let pyargs = a.has(&["--pyargs"]);
    // `file::Class::test` ids: the file is read. With `--pyargs` the operands may be
    // packages.
    let files: Vec<Word> = if pyargs {
        Vec::new()
    } else {
        a.operands
            .iter()
            .filter_map(|w| {
                let file = w.text.split("::").next().unwrap_or("");
                (!file.is_empty()).then(|| Word {
                    text: file.to_string(),
                    ..(*w).clone()
                })
            })
            .collect()
    };
    let mut inputs: Vec<Target> = files.iter().map(|w| cx.target(w)).collect();
    inputs.extend(file_targets(cx, &a.values(&["--config-file"])));
    let show = |w: &Word| if pyargs { q(&w.text) } else { cx.show(w) };
    if a.has(&["--cache-show"]) {
        return Some(
            op(Category::Print, "show the pytest cache", "show cache")
                .outputs(vec![Target::Stdout]),
        );
    }
    let (verb, what, short) = if a.has(&["--collect-only"]) {
        ("list", "the tests", "list tests")
    } else if a.has(&["--fixtures"]) {
        ("list", "the fixtures of the tests", "list fixtures")
    } else if a.has(&["--fixtures-per-test"]) {
        ("list", "the fixtures of each test", "list fixtures")
    } else if a.has(&["--markers"]) {
        ("list", "the markers of the tests", "list markers")
    } else if a.has(&["--setup-plan"]) {
        ("show", "the setup plan of the tests", "show setup plan")
    } else if a.has(&["--lf"]) {
        ("run", "the tests that failed last time", "run tests")
    } else {
        ("run", "the tests", "run tests")
    };
    let mut phrase = match a.operands.as_slice() {
        // `pytest tests/test_api.py::test_login`
        [one] if verb == "run" && !pyargs && one.text.contains("::") => {
            match (one.text.split_once("::"), files.first()) {
                (Some((_, test)), Some(file)) if !test.is_empty() => {
                    format!("run {} in {}", q(test), cx.show(file))
                }
                _ => format!("{verb} {what} in {}", cx.show(one)),
            }
        }
        [] => format!("{verb} {what}"),
        ops => format!(
            "{verb} {what} in {}",
            list(ops.iter().map(|w| show(w)).collect())
        ),
    };
    if let Some(k) = a.value(&["-k"]) {
        phrase.push_str(&format!(" matching {}", q(&k.text)));
    }
    if let Some(m) = a.value(&["-m"]) {
        phrase.push_str(&format!(" marked {}", q(&m.text)));
    }
    if a.has(&["--looponfail"]) {
        phrase.push_str(" in watch mode");
    }
    if a.has(&["--exitfirst"]) {
        phrase.push_str(", stop at the first failure");
    } else if let Some(n) = a.value(&["--maxfail"]) {
        phrase.push_str(&format!(", stop after {} failures", n.text));
    }
    if a.has(&["--cache-clear"]) {
        phrase.push_str(", clearing the cache first");
    }
    if a.has(&["--snapshot-update"]) {
        phrase.push_str(", updating the snapshots");
    }
    if let Some(mode) = a.value(&["--inline-snapshot"])
        && (mode.dynamic
            || mode
                .text
                .split(',')
                .any(|m| INLINE_SNAPSHOT_EDITS.contains(&m.trim())))
    {
        phrase.push_str(&format!(
            ", changing the inline snapshots in the code ({})",
            q(&mode.text)
        ));
    }
    // Files the run writes.
    let mut outputs = Vec::new();
    if let Some(dir) = a.value(&["--basetemp"]) {
        phrase.push_str(&format!(
            ", in the temporary folder {} (emptied first)",
            cx.show(dir)
        ));
        outputs.push(cx.target(dir));
    }
    let junit = a.values(&["--junitxml"]);
    let reports: Vec<Word> = a
        .values(&["--cov-report"])
        .iter()
        .filter_map(|w| {
            let (_, path) = w.text.split_once(':')?;
            // `term-missing:skip-covered` names no file.
            (!w.text.starts_with("term") && !path.is_empty()).then(|| Word {
                text: path.to_string(),
                ..(*w).clone()
            })
        })
        .collect();
    let mut logs = a.values(&["--log-file", "--benchmark-json"]);
    let debug_log;
    if a.has(&["--debug"]) {
        match a.value(&["--debug"]) {
            Some(f) => logs.push(f),
            None => {
                debug_log = Word {
                    text: "pytestdebug.log".into(),
                    ..cx.cmd.argv[0].clone()
                };
                logs.push(&debug_log);
            }
        }
    }
    phrase.push_str(&writing(cx, "a JUnit report", &junit));
    let report_refs: Vec<&Word> = reports.iter().collect();
    phrase.push_str(&writing(cx, "coverage reports", &report_refs));
    outputs.extend(file_targets(cx, &junit));
    outputs.extend(file_targets(cx, &report_refs));
    outputs.extend(file_targets(cx, &logs));
    Some(
        op(Category::RunCode, &phrase, short)
            .inputs(inputs)
            .outputs(outputs),
    )
}

// ------------------------------------------------------------------ ruff

/// `ruff --help` (ruff 0.17): the options every subcommand takes.
const RUFF_GLOBAL: &str = "--help|-h --version|-V --verbose|-v --quiet|-q --silent|-s --config= \
    --isolated --color=";

/// `ruff check --help` (ruff 0.17), with the hidden options (`--no-*` switches,
/// `--line-length`, `--extend-ignore`, `--add-noqa`'s reason only after `=`), each tried.
const RUFF_CHECK: &str = "--line-length= --extend-ignore= \
    --fix --unsafe-fixes --show-fixes --diff --watch|-w --fix-only --ignore-noqa \
    --output-format= --output-file|-o= --target-version= --preview --extension= \
    --statistics --show-files --show-settings --help|-h --select= --ignore= \
    --extend-select= --per-file-ignores= --extend-per-file-ignores= --fixable= \
    --unfixable= --extend-fixable= --exclude= --extend-exclude= --respect-gitignore \
    --force-exclude --no-cache|-n --cache-dir= --stdin-filename= --exit-zero|-e \
    --exit-non-zero-on-fix --verbose|-v --quiet|-q --silent|-s --config= --isolated \
    --color= --add-noqa=? --dummy-variable-rgx= --no-fix --no-fix-only \
    --no-force-exclude --no-preview --no-respect-gitignore --no-show-fixes \
    --no-unsafe-fixes";

/// `ruff format --help` (ruff 0.17), with the hidden `--no-*` switches.
const RUFF_FORMAT: &str = "--check --diff --extension= --target-version= --preview --output-format= --help|-h \
    --no-cache|-n --cache-dir= --stdin-filename= --exit-non-zero-on-format \
    --respect-gitignore --exclude= --extend-exclude= --force-exclude --line-length= \
    --range= --verbose|-v --quiet|-q --silent|-s --config= --isolated --color= \
    --no-force-exclude --no-preview --no-respect-gitignore";

const RUFF_OUTPUT: &str = "--output-format= --help|-h --verbose|-v --quiet|-q --silent|-s \
    --config= --isolated --color=";

const RUFF_RULE: &str = "--all --output-format= --help|-h --verbose|-v --quiet|-q --silent|-s \
    --config= --isolated --color=";

const RUFF_SERVER: &str = "--untrusted-workspace --preview --no-preview --help|-h \
    --verbose|-v --quiet|-q --silent|-s --config= --isolated --color=";

const RUFF_GRAPH: &str = "--direction= --detect-string-imports --min-dots= --preview \
    --no-preview --target-version= --python= --type-checking-imports \
    --no-type-checking-imports --help|-h --verbose|-v --quiet|-q --silent|-s --config= \
    --isolated --color=";

/// `--config`: a TOML file, or a `KEY = VALUE` setting.
fn config_files(cx: &Cx, values: &[&Word]) -> Vec<Target> {
    let files: Vec<&Word> = values
        .iter()
        .copied()
        .filter(|w| !w.text.contains('='))
        .collect();
    file_targets(cx, &files)
}

/// Whether the settings of `--config` (`KEY = VALUE`) turn `key` on; `None` when none
/// says so. The last one counts. A value only known at runtime may.
fn ruff_setting(settings: &[&Word], key: &str) -> Option<bool> {
    settings.iter().rev().find_map(|w| {
        w.text.split(['\n', ';']).find_map(|line| {
            let (name, value) = line.split_once('=')?;
            let name = name.trim().trim_matches(['"', '\'']);
            let value = value.split('#').next().unwrap_or("").trim();
            (name == key).then(|| value != "false")
        })
    })
}

fn ruff(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, RUFF_GLOBAL, CLAP)?;
    if let Some(o) = asked(&global, "ruff", "ruff") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let rest = cx.args.get(at + 1..).unwrap_or_default();
    let what = format!("ruff {sub}");
    let table = match sub {
        "check" => RUFF_CHECK,
        "format" => RUFF_FORMAT,
        "rule" => RUFF_RULE,
        "config" | "linter" | "version" => RUFF_OUTPUT,
        "clean" => RUFF_GLOBAL,
        "server" => RUFF_SERVER,
        "analyze" => {
            let (a, at) = pyopts::before_operand(rest, RUFF_GLOBAL, CLAP)?;
            if let Some(o) = asked(&a, "ruff", "ruff analyze") {
                return Some(o);
            }
            if rest.get(at)?.text != "graph" {
                return None;
            }
            let a = opts!(
                rest.get(at + 1..).unwrap_or_default(),
                RUFF_GRAPH,
                CLAP,
                "ruff",
                "ruff analyze graph"
            );
            let mut inputs = cx.targets(&a.operands);
            inputs.extend(config_files(cx, &global.values(&["--config"])));
            inputs.extend(config_files(cx, &a.values(&["--config"])));
            return Some(
                op(
                    Category::Print,
                    &format!("show the import graph of {}", place(cx, &a.operands)),
                    "import graph",
                )
                .inputs(inputs)
                .outputs(vec![Target::Stdout]),
            );
        }
        "help" => {
            let topic = rest.first().filter(|w| !w.text.starts_with('-'));
            let what = topic.map_or("ruff".to_string(), |t| format!("ruff {}", t.text));
            return (rest.len() <= 1).then(|| help_op(&what));
        }
        _ => return None,
    };
    let a = opts!(rest, table, CLAP, "ruff", &what);
    let mut configs = config_files(cx, &global.values(&["--config"]));
    configs.extend(config_files(cx, &a.values(&["--config"])));
    let shown = |phrase: &str, short: &str| {
        op(Category::Print, phrase, short).outputs(vec![Target::Stdout])
    };
    Some(match sub {
        "check" => {
            let mut settings = global.values(&["--config"]);
            settings.extend(a.values(&["--config"]));
            // The whole setting is only known at runtime: it may be `fix = true`.
            if settings
                .iter()
                .any(|w| w.dynamic && w.text.starts_with('$'))
            {
                return None;
            }
            ruff_check(cx, &a, configs, &settings)
        }
        "format" => ruff_format(cx, &a, configs),
        "rule" => match (a.operands.as_slice(), a.has(&["--all"])) {
            ([], true) => shown("explain all ruff rules", "explain rules"),
            ([rule], false) => shown(
                &format!("explain the ruff rule {}", q(&rule.text)),
                "explain rule",
            ),
            _ => return None,
        },
        "config" => match a.operands.as_slice() {
            [] => shown("list the ruff settings", "list settings"),
            [key] => shown(
                &format!("explain the ruff setting {}", q(&key.text)),
                "explain setting",
            ),
            _ => return None,
        },
        "linter" if a.operands.is_empty() => {
            shown("list the linters ruff implements", "list linters")
        }
        "version" if a.operands.is_empty() => version_op("ruff"),
        "clean" if a.operands.is_empty() => op(
            Category::Delete,
            &format!("clear the ruff caches in {} and below", cx.here()),
            "clear cache",
        ),
        "server" if a.operands.is_empty() => op(
            Category::Other,
            "start the ruff language server",
            "language server",
        )
        .inputs(configs),
        _ => return None,
    })
}

/// The files ruff works on: the operands, or the input with `--stdin-filename` or `-`.
fn stdin_form(a: &Args) -> bool {
    a.has(&["--stdin-filename"]) || a.operands.iter().any(|w| w.text == "-")
}

/// A variable set for the command, or exported before it.
pub(super) fn variable<'c>(cx: &Cx<'c>, name: &str) -> Option<&'c Word> {
    let set = cx.cmd.env.iter().rev().find(|v| v.name == name)?;
    set.value.as_ref().filter(|w| !w.text.is_empty())
}

fn ruff_check(cx: &Cx, a: &Args, configs: Vec<Target>, settings: &[&Word]) -> Operation {
    // An option wins over a setting: `--config 'fix = true' --no-fix`.
    let on = |yes: &str, no: &str, key: &str| {
        if a.has(&[yes, no]) {
            a.on(&[yes], no)
        } else {
            ruff_setting(settings, key).unwrap_or(false)
        }
    };
    let fix = (on("--fix", "--no-fix", "fix") || on("--fix-only", "--no-fix-only", "fix-only"))
        && !a.has(&["--diff"]);
    let mut outputs = a.values(&["--output-file"]);
    if outputs.is_empty() {
        outputs.extend(variable(cx, "RUFF_OUTPUT_FILE"));
    }
    let mut o = if a.has(&["--show-settings"]) {
        op(
            Category::Print,
            &format!("show the ruff settings for {}", place(cx, &a.operands)),
            "show settings",
        )
        .outputs(vec![Target::Stdout])
    } else if a.has(&["--show-files"]) {
        op(
            Category::Print,
            &format!(
                "list the files ruff would lint in {}",
                place(cx, &a.operands)
            ),
            "list files",
        )
        .outputs(vec![Target::Stdout])
    } else if stdin_form(a) {
        if fix {
            op(
                Category::Transform,
                "lint and fix the input with ruff",
                "lint and fix",
            )
            .inputs(vec![cx.stdin_target()])
            .outputs(vec![Target::Stdout])
        } else {
            op(Category::Other, "lint the input with ruff", "lint").inputs(vec![cx.stdin_target()])
        }
    } else if a.has(&["--add-noqa"]) {
        let targets = paths(cx, &a.operands);
        op(
            Category::Edit,
            &format!(
                "add `noqa` comments for the ruff findings in {}",
                place(cx, &a.operands)
            ),
            "add noqa",
        )
        .inputs(targets.clone())
        .outputs(targets)
    } else {
        let mut o = lint(cx, "ruff", &a.operands, fix);
        if fix && on("--unsafe-fixes", "--no-unsafe-fixes", "unsafe-fixes") {
            o.phrase.push_str(" (unsafe fixes too)");
        }
        if a.has(&["--watch"]) {
            o.phrase.push_str(" in watch mode");
        }
        o
    };
    o.phrase.push_str(&writing(cx, "the report", &outputs));
    o.inputs.extend(configs);
    o.outputs.extend(file_targets(cx, &outputs));
    o
}

fn ruff_format(cx: &Cx, a: &Args, configs: Vec<Target>) -> Operation {
    let check = a.has(&["--check", "--diff"]);
    let mut o = if stdin_form(a) {
        if check {
            op(
                Category::Other,
                "check the formatting of the input with ruff",
                "check formatting",
            )
            .inputs(vec![cx.stdin_target()])
        } else {
            op(Category::Transform, "format the input with ruff", "format")
                .inputs(vec![cx.stdin_target()])
                .outputs(vec![Target::Stdout])
        }
    } else {
        format(cx, "ruff", &a.operands, check)
    };
    o.inputs.extend(configs);
    o
}

// ------------------------------------------------------------------ ty

/// `ty --help` (ty 1.4).
const TY_GLOBAL: &str = "--help|-h --version|-V";

/// `ty check --help` (ty 1.4), with the hidden `--no-*` switches.
const TY_CHECK: &str = "--fix --add-ignore --baseline= --update-baseline --project= --python= --typeshed= \
    --extra-search-path= --python-version= --python-platform= --verbose|-v --quiet|-q \
    --config|-c= --config-file= --output-format= --error-on-warning --exit-zero \
    --exit-zero-on-warning --watch|-W --help|-h --error= --warn= --ignore= \
    --respect-ignore-files --force-exclude --exclude-scripts --exclude= --no-progress \
    --color= --no-force-exclude --no-respect-ignore-files";

const TY_VERSION: &str = "--output-format= --help|-h";

fn ty(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, TY_GLOBAL, CLAP)?;
    if let Some(o) = asked(&global, "ty", "ty") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let rest = cx.args.get(at + 1..).unwrap_or_default();
    let what = format!("ty {sub}");
    match sub {
        "check" => {
            let a = opts!(rest, TY_CHECK, CLAP, "ty", &what);
            let project = a.value(&["--project"]);
            let mut o = if a.has(&["--add-ignore"]) {
                let targets = match (a.operands.is_empty(), project) {
                    (true, Some(p)) => vec![cx.target(p)],
                    _ => paths(cx, &a.operands),
                };
                let what = match (a.operands.is_empty(), project) {
                    (true, Some(p)) => cx.show(p),
                    _ => place(cx, &a.operands),
                };
                op(
                    Category::Edit,
                    &format!("add `ty: ignore` comments for the ty findings in {what}"),
                    "add ignores",
                )
                .inputs(targets.clone())
                .outputs(targets)
            } else {
                let mut o = type_check(cx, "ty", &a.operands, project.map(|p| cx.show(p)));
                if a.has(&["--fix"]) {
                    o.category = Category::Edit;
                    o.phrase = o.phrase.replacen("type-check", "type-check and fix", 1);
                    o.short = "type-check and fix".into();
                    o.outputs = o.inputs.clone();
                    if let Some(p) = project
                        && a.operands.is_empty()
                    {
                        o.outputs.push(cx.target(p));
                    }
                }
                o
            };
            if a.has(&["--watch"]) {
                o.phrase.push_str(" in watch mode");
            }
            if a.has(&["--update-baseline"]) {
                o.phrase.push_str(", updating the baseline");
                o.outputs
                    .extend(file_targets(cx, &a.values(&["--baseline"])));
            }
            if let Some(p) = project
                && a.operands.is_empty()
            {
                o.inputs.push(cx.target(p));
            }
            o.inputs
                .extend(file_targets(cx, &a.values(&["--baseline"])));
            o.inputs
                .extend(file_targets(cx, &a.values(&["--config-file"])));
            Some(o)
        }
        "server" => opts!(rest, TY_GLOBAL, CLAP, "ty", &what)
            .operands
            .is_empty()
            .then(|| {
                op(
                    Category::Other,
                    "start the ty language server",
                    "language server",
                )
            }),
        "version" => {
            let a = opts!(rest, TY_VERSION, CLAP, "ty", &what);
            a.operands.is_empty().then(|| version_op("ty"))
        }
        "explain" => {
            let (a, at) = pyopts::before_operand(rest, TY_GLOBAL, CLAP)?;
            if let Some(o) = asked(&a, "ty", "ty explain") {
                return Some(o);
            }
            if rest.get(at)?.text != "rule" {
                return None;
            }
            let a = opts!(
                rest.get(at + 1..).unwrap_or_default(),
                TY_VERSION,
                CLAP,
                "ty",
                "ty explain rule"
            );
            let phrase = match a.operands.as_slice() {
                [] => "explain all ty rules".to_string(),
                [rule] => format!("explain the ty rule {}", q(&rule.text)),
                _ => return None,
            };
            Some(op(Category::Print, &phrase, "explain rule").outputs(vec![Target::Stdout]))
        }
        "help" => {
            let topic = rest.first().filter(|w| !w.text.starts_with('-'));
            let what = topic.map_or("ty".to_string(), |t| format!("ty {}", t.text));
            (rest.len() <= 1).then(|| help_op(&what))
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ mypy

/// `mypy --help` (mypy 2.4), with the hidden switches and inverse flags it takes (each
/// tried with `mypy OPT -c 'x = 1'`). argparse: long options may be abbreviated.
const MYPY: &str = "--enable-incomplete-feature= --no-native-parser --help|-h --verbose|-v --version|-V \
    --output|-O= --config-file= --warn-unused-configs --no-namespace-packages \
    --ignore-missing-imports --follow-untyped-imports --follow-imports= \
    --python-executable= --no-site-packages --no-silence-site-packages --python-version= \
    --platform= --always-true= --always-false= --disallow-any-expr \
    --disallow-any-decorated --disallow-any-explicit --disallow-any-generics \
    --disallow-any-unimported --disallow-subclassing-any --disallow-untyped-calls \
    --untyped-calls-exclude= --disallow-untyped-defs --disallow-incomplete-defs \
    --check-untyped-defs --disallow-untyped-decorators --implicit-optional \
    --no-strict-optional --warn-redundant-casts --warn-unused-ignores \
    --no-warn-no-return --warn-return-any --warn-unreachable --report-deprecated-as-note \
    --deprecated-calls-exclude= --allow-untyped-globals --allow-redefinition \
    --allow-redefinition-old --allow-redefinition-new --no-implicit-reexport \
    --strict-equality --strict-equality-for-none --no-strict-bytes --extra-checks \
    --strict --disable-error-code= --enable-error-code= --show-error-context \
    --show-column-numbers --show-error-end --hide-error-codes --show-error-code-links \
    --pretty --no-color-output --no-error-summary --show-absolute-path --no-incremental \
    --cache-dir= --sqlite-cache --cache-fine-grained --no-fixed-format-cache \
    --skip-version-check --skip-cache-mtime-checks --pdb --show-traceback|--tb \
    --raise-exceptions --custom-typing-module= --custom-typeshed-dir= \
    --warn-incomplete-stub --shadow-file=2 --num-workers|-n= --any-exprs-report= \
    --cobertura-xml-report= --html-report= --linecount-report= --linecoverage-report= \
    --lineprecision-report= --txt-report= --xml-report= --xslt-html-report= \
    --xslt-txt-report= --junit-xml= --junit-format= --find-occurrences= \
    --scripts-are-modules --install-types --non-interactive --explicit-package-bases \
    --exclude= --exclude-gitignore --module|-m= --package|-p= --command|-c= \
    --allow-empty-bodies --bazel --color-output --debug-cache \
    --disable-bytearray-promotion --disable-expression-cache \
    --disable-memoryview-promotion --disallow-redefinition --dump-deps --dump-graph \
    --error-summary --fast-exit --fixed-format-cache --hide-absolute-path \
    --hide-column-numbers --hide-error-code-links --hide-error-context --hide-error-end \
    --implicit-reexport --incremental --inferstats --line-checking-stats= \
    --local-partial-types --namespace-packages --native-parser --no-check-untyped-defs \
    --no-exclude-gitignore --no-explicit-package-bases --no-extra-checks --no-fast-exit \
    --no-implicit-optional --no-install-types --no-local-partial-types --no-pretty \
    --no-report-deprecated-as-note --no-sqlite-cache --no-strict-equality \
    --no-strict-equality-for-none --no-warn-incomplete-stub --no-warn-redundant-casts \
    --no-warn-return-any --no-warn-unreachable --no-warn-unused-configs \
    --no-warn-unused-ignores --package-root= --semantic-analysis-only --show-error-codes \
    --strict-bytes --strict-concatenate --strict-optional --timing-stats= \
    --warn-no-return --cache-map=+";

/// The reports mypy writes (each a folder, `--junit-xml` a file).
const MYPY_REPORTS: &[&str] = &[
    "--any-exprs-report",
    "--cobertura-xml-report",
    "--html-report",
    "--linecount-report",
    "--linecoverage-report",
    "--lineprecision-report",
    "--txt-report",
    "--xml-report",
    "--xslt-html-report",
    "--xslt-txt-report",
    "--junit-xml",
];

fn mypy(cx: &Cx) -> Option<Operation> {
    let a = opts!(cx.args, MYPY, ARGPARSE, "mypy", "mypy");
    let modules = a.values(&["--package", "--module"]);
    let project = if a.has(&["--command"]) {
        "the given code".to_string()
    } else if !modules.is_empty() {
        list(modules.iter().map(|w| q(&w.text)).collect())
    } else {
        "the project".to_string()
    };
    let mut o = type_check(cx, "mypy", &a.operands, Some(project));
    if a.on(&["--install-types"], "--no-install-types") {
        o.category = Category::Fetch;
        o.phrase.push_str(", installing the missing stub packages");
    }
    let reports = a.values(MYPY_REPORTS);
    o.phrase.push_str(&writing(cx, "reports", &reports));
    o.outputs.extend(file_targets(cx, &reports));
    o.outputs
        .extend(file_targets(cx, &a.values(&["--cache-dir"])));
    o.inputs
        .extend(file_targets(cx, &a.values(&["--config-file"])));
    // `--shadow-file SOURCE SHADOW`: the shadow file is read instead.
    let shadow = a.values(&["--shadow-file"]);
    o.inputs.extend(file_targets(
        cx,
        &shadow
            .iter()
            .skip(1)
            .step_by(2)
            .copied()
            .collect::<Vec<_>>(),
    ));
    Some(o)
}

// ------------------------------------------------------------------ pyright

/// `pyright --help` (pyright 1.1.414) and `basedpyright --help` (1.39): exact names,
/// clusters, `--threads` with an optional count.
const PYRIGHT: &str = "--createstub= --dependencies --help|-h --ignoreexternal --level= \
    --outputjson --project|-p= --pythonplatform= --pythonpath= --pythonversion= \
    --skipunannotated --stats --typeshedpath|-t= --threads=* --venvpath|-v= --verbose \
    --verifytypes= --version --warnings --watch|-w";

/// basedpyright's options on top of pyright's.
const BASEDPYRIGHT: &str = "--createstub= --dependencies --help|-h --ignoreexternal --level= \
    --outputjson --project|-p= --pythonplatform= --pythonpath= --pythonversion= \
    --skipunannotated --stats --typeshedpath|-t= --threads=* --venvpath|-v= --verbose \
    --verifytypes= --version --warnings --watch|-w --gitlabcodequality= --writebaseline \
    --baselinefile=";

fn pyright(cx: &Cx) -> Option<Operation> {
    let table = if cx.name == "basedpyright" {
        BASEDPYRIGHT
    } else {
        PYRIGHT
    };
    let a = opts!(cx.args, table, CLAP, cx.name, cx.name);
    // `-` reads the files to check from the input.
    if a.operands.iter().any(|w| w.text == "-") {
        return None;
    }
    let configs = file_targets(cx, &a.values(&["--project"]));
    if let Some(import) = a.value(&["--createstub"]) {
        return Some(
            op(
                Category::Write,
                &format!("create type stubs for {} with {}", q(&import.text), cx.name),
                "create stubs",
            )
            .inputs(configs),
        );
    }
    if let Some(package) = a.value(&["--verifytypes"]) {
        return Some(
            op(
                Category::Other,
                &format!(
                    "check the type completeness of {} with {}",
                    q(&package.text),
                    cx.name
                ),
                "verify types",
            )
            .inputs(configs),
        );
    }
    let mut o = type_check(cx, cx.name, &a.operands, None);
    // The project named instead of the current folder.
    if a.operands.is_empty() && !cx.io.args_from_stdin && !configs.is_empty() {
        o.inputs.clear();
    }
    if a.has(&["--watch"]) {
        o.phrase.push_str(" in watch mode");
    }
    let quality = a.values(&["--gitlabcodequality"]);
    o.phrase
        .push_str(&writing(cx, "a code quality report", &quality));
    o.outputs.extend(file_targets(cx, &quality));
    if a.has(&["--writebaseline"]) {
        o.phrase.push_str(", updating the baseline");
        o.outputs
            .extend(file_targets(cx, &a.values(&["--baselinefile"])));
    }
    o.inputs.extend(configs);
    o.inputs
        .extend(file_targets(cx, &a.values(&["--baselinefile"])));
    Some(o)
}

// ------------------------------------------------------------------ duty

/// `duty --help` (duty 1.10): its global options, read by argparse before the first
/// task (everything from there on is the tasks' own).
const DUTY: &str = "--duties-file|-d= --list|-l --help|-h=% --completion=* \
    --install-completion=* --version|-V --debug-info --capture|-c= --fmt|--format|-f= \
    --pty|-y --no-pty|-Y --progress|-p --no-progress|-P --quiet|-q --no-quiet|-Q \
    --silent|-s --no-silent|-S --zero|--nofail|-z --no-zero|--strict|-Z";

fn duty(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, DUTY, ARGPARSE)?;
    // `--help [DUTY…]`, `--version`, `--list`, `--completion`: the first one asks.
    for (f, v) in &global.flags {
        match f.as_str() {
            "--help" => {
                let what = match v {
                    Some(task) => format!("the duty task {}", q(&task.text)),
                    None => "duty".to_string(),
                };
                return Some(
                    op(Category::Print, &format!("show the help of {what}"), "help")
                        .outputs(vec![Target::Stdout]),
                );
            }
            "--version" => return Some(version_op("duty")),
            "--list" => {
                return Some(
                    op(Category::Print, "list the duty tasks", "list tasks")
                        .outputs(vec![Target::Stdout]),
                );
            }
            "--completion" => {
                return Some(
                    op(
                        Category::Print,
                        "print the shell completion script of duty",
                        "completion",
                    )
                    .outputs(vec![Target::Stdout]),
                );
            }
            // Writes into the shell's configuration.
            "--install-completion" | "--debug-info" => return None,
            _ => {}
        }
    }
    let task = cx.args.get(at)?;
    let args = cx.args.get(at + 1..).unwrap_or_default();
    let inputs = file_targets(cx, &global.values(&["--duties-file"]));
    Some(
        op(
            Category::RunCode,
            &format!("run the duty task {}{}", q(&task.text), with_args(args)),
            &format!("run {}", q(&task.text)),
        )
        .inputs(inputs),
    )
}

// ------------------------------------------------------------------ prek, pre-commit

/// `prek --help` (prek 0.6): the options of `prek [HOOK]…` (it runs the hooks), and those
/// every subcommand takes; with the hidden ones of pre-commit's `run` it takes, each
/// tried.
const PREK_RUN: &str = "--skip= --stage|--hook-stage= --group= --require-group= --no-group= \
    --all-files|-a --files=% --files0-from= --glob= --directory|-d= --from-ref|--source|-s= \
    --to-ref|--origin|-o= --last-commit --no-fail-fast --remote-branch= --local-branch= \
    --pre-rebase-upstream= --pre-rebase-branch= --commit-msg-filename= \
    --prepare-commit-message-source= --commit-object-name= --remote-name= --remote-url= \
    --checkout-type= --is-squash-merge= --rewrite-command= \
    --show-diff-on-failure --fail-fast --dry-run --hide-status= --no-hide-status \
    --config|-c= --cd|-C= --color= --refresh --help|-h --no-progress --quiet|-q \
    --verbose|-v --log-file= --version|-V";

const PREK_GLOBAL: &str = "--config|-c= --cd|-C= --color= --refresh --help|-h --no-progress \
    --quiet|-q --verbose|-v --log-file= --version|-V";

/// The options of prek's subcommands besides [`PREK_GLOBAL`] (`prek SUB --help`).
fn prek_table(sub: &str) -> Option<&'static str> {
    Some(match sub {
        "run" => PREK_RUN,
        "install" => concat!(
            "--skip= --force|-f --prepare-hooks --install-hooks --hook-type|-t= \
             --hook-command= --allow-missing-config --scope= --git-dir= ",
            "--config|-c= --cd|-C= --color= --refresh --help|-h --no-progress --quiet|-q \
             --verbose|-v --log-file= --version|-V"
        ),
        "uninstall" => concat!(
            "--all --hook-type|-t= --scope= --git-dir= ",
            "--config|-c= --cd|-C= --color= --refresh --help|-h --no-progress --quiet|-q \
             --verbose|-v --log-file= --version|-V"
        ),
        "update" | "autoupdate" => concat!(
            "--bleeding-edge --freeze --include-tag= --exclude-tag= --repo-include-tag= \
             --repo-exclude-tag= --cooldown-days= --repo= --exclude-repo= --dry-run \
             --exit-code --check --jobs|-j= ",
            "--config|-c= --cd|-C= --color= --refresh --help|-h --no-progress --quiet|-q \
             --verbose|-v --log-file= --version|-V"
        ),
        "list" => concat!(
            "--skip= --group= --require-group= --no-group= --hook-stage= --language= \
             --output-format= ",
            "--config|-c= --cd|-C= --color= --refresh --help|-h --no-progress --quiet|-q \
             --verbose|-v --log-file= --version|-V"
        ),
        "gc" => concat!(
            "--dry-run ",
            "--config|-c= --cd|-C= --color= --refresh --help|-h --no-progress --quiet|-q \
             --verbose|-v --log-file= --version|-V"
        ),
        "init" => concat!(
            "--format= --no-install ",
            "--config|-c= --cd|-C= --color= --refresh --help|-h --no-progress --quiet|-q \
             --verbose|-v --log-file= --version|-V"
        ),
        "prepare-hooks" | "install-hooks" | "validate-config" | "validate-manifest" | "clean"
        | "cache" | "self" => PREK_GLOBAL,
        _ => return None,
    })
}

/// "run the pre-commit hooks `a` and `b` on all files": `hooks` named (all without),
/// on the files the options pick.
fn hooks_phrase(cx: &Cx, hooks: &[&Word], a: &Args) -> String {
    let mut phrase = match hooks {
        [] => "run the pre-commit hooks".to_string(),
        [one] => format!("run the pre-commit hook {}", q(&one.text)),
        many => format!("run the pre-commit hooks {}", list(quoted(many))),
    };
    let files = a.values(&["--files"]);
    if a.has(&["--all-files"]) {
        phrase.push_str(" on all files");
    } else if !files.is_empty() {
        phrase.push_str(&format!(
            " on {}",
            list(files.iter().map(|w| cx.show(w)).collect())
        ));
    } else if let Some(d) = a.value(&["--directory"]) {
        phrase.push_str(&format!(" on the files in {}", cx.show(d)));
    } else if a.has(&["--last-commit"]) {
        phrase.push_str(" on the files of the last commit");
    } else if let Some(from) = a.value(&["--from-ref"]) {
        phrase.push_str(&format!(" on the files changed since {}", q(&from.text)));
    }
    phrase
}

/// `prek -C DIR …` / `--cd DIR`: prek works in DIR (the paths are relative to it).
fn prek(cx: &Cx) -> Option<Operation> {
    let mut cd = None;
    for (i, w) in cx.args.iter().enumerate() {
        let t = w.text.as_str();
        if t == "--" {
            break;
        }
        if t == "-C" || t == "--cd" {
            cd = Some(cx.args.get(i + 1)?);
        } else if t.starts_with("--cd=") {
            // An attached value: only the plain form is read.
            return None;
        } else if t.starts_with('-') && !t.starts_with("--") && t.contains('C') {
            // `-CDIR`, `-qC DIR`: not read.
            return None;
        }
    }
    in_dir(cx, cd, prek_here)
}

fn prek_here(cx: &Cx) -> Option<Operation> {
    let (top, at) = pyopts::before_operand(cx.args, PREK_RUN, CLAP)?;
    if let Some(o) = asked(&top, "prek", "prek") {
        return Some(o);
    }
    let sub = cx.args.get(at).map(|w| w.text.as_str());
    let Some(table) = sub.and_then(prek_table) else {
        // `prek [HOOK]…`: the words are hooks (one named like a subcommand would be it).
        let a = read(cx.args, PREK_RUN, CLAP)?;
        if a.operands
            .iter()
            .any(|w| prek_table(&w.text).is_some() || PREK_OTHER.contains(&w.text.as_str()))
        {
            return None;
        }
        return Some(prek_run(cx, &a, &a.operands));
    };
    let sub = sub?;
    let rest = cx.args.get(at + 1..).unwrap_or_default();
    let what = format!("prek {sub}");
    // The options before the subcommand are the global ones.
    if top
        .flags
        .iter()
        .any(|(f, _)| crate::ops::modern::lookup(PREK_GLOBAL, f).is_none())
    {
        return None;
    }
    let a = opts!(rest, table, CLAP, "prek", &what);
    // `--git-dir`: the hooks of another repository: not read.
    if a.has(&["--git-dir"]) {
        return None;
    }
    let mut inputs = file_targets(cx, &top.values(&["--config"]));
    inputs.extend(file_targets(cx, &a.values(&["--config"])));
    let o = match sub {
        "run" => {
            let mut o = prek_run(cx, &a, &a.operands);
            o.inputs.extend(inputs);
            return Some(o);
        }
        "install" if a.has(&["--prepare-hooks", "--install-hooks"]) => op(
            Category::Fetch,
            "install the git hooks and prepare the hook environments",
            "install hooks",
        ),
        "install" => op(Category::Other, "install the git hooks", "install hooks"),
        "uninstall" => op(Category::Other, "remove the git hooks", "remove hooks"),
        "update" | "autoupdate" if a.has(&["--dry-run", "--check"]) => op(
            Category::Fetch,
            "check for newer hook versions",
            "check hook updates",
        ),
        "update" | "autoupdate" => op(Category::Edit, "update the hook versions", "update hooks"),
        "list" => op(Category::Print, "list the hooks", "list hooks").outputs(vec![Target::Stdout]),
        "prepare-hooks" | "install-hooks" => op(
            Category::Fetch,
            "prepare the environments of the hooks",
            "prepare hooks",
        ),
        "validate-config" | "validate-manifest" => {
            let kind = if sub == "validate-config" {
                "configuration"
            } else {
                "hook manifest"
            };
            let what = match a.operands.as_slice() {
                [] => format!("the pre-commit {kind}"),
                files => list(files.iter().map(|w| cx.show(w)).collect()),
            };
            inputs.extend(cx.targets(&a.operands));
            op(
                Category::Other,
                &format!("validate {what}"),
                "validate config",
            )
        }
        "gc" if a.has(&["--dry-run"]) => op(
            Category::Other,
            "check what cleaning up the prek cache would remove",
            "gc (dry run)",
        ),
        "gc" => op(
            Category::Delete,
            "remove unused data from the prek cache",
            "gc",
        ),
        "clean" => emptied(
            cx,
            op(Category::Delete, "clear the prek cache", "clear cache"),
            None,
            "PREK_HOME",
            "",
        ),
        "init" => {
            let (into, outputs) = match a.operands.as_slice() {
                [] => (String::new(), Vec::new()),
                [p] => (format!(" in {}", cx.show(p)), vec![cx.target(p)]),
                _ => return None,
            };
            let hooks = if a.has(&["--no-install"]) {
                ""
            } else {
                " and install the git hooks"
            };
            return Some(
                op(
                    Category::Write,
                    &format!("create a prek configuration{into}{hooks}"),
                    "init",
                )
                .inputs(inputs)
                .outputs(outputs),
            );
        }
        "cache" => match a.operands.as_slice() {
            [w] if w.text == "dir" => {
                op(Category::Print, "print the prek cache folder", "cache dir")
                    .outputs(vec![Target::Stdout])
            }
            [w] if w.text == "size" => op(
                Category::Print,
                "show the size of the prek cache",
                "cache size",
            )
            .outputs(vec![Target::Stdout]),
            [w] if w.text == "clean" => emptied(
                cx,
                op(Category::Delete, "clear the prek cache", "clear cache"),
                None,
                "PREK_HOME",
                "",
            ),
            [w] if w.text == "gc" => op(
                Category::Delete,
                "remove unused data from the prek cache",
                "gc",
            ),
            _ => return None,
        },
        "self" => match a.operands.as_slice() {
            [w] if w.text == "update" => op(Category::Fetch, "update prek", "update prek"),
            _ => return None,
        },
        _ => return None,
    };
    // Subcommands that take no operands.
    let operands_ok = matches!(
        sub,
        "validate-config"
            | "validate-manifest"
            | "cache"
            | "self"
            | "prepare-hooks"
            | "install-hooks"
            | "install"
            | "list"
    ) || a.operands.is_empty();
    // `install`/`prepare-hooks`/`list` take hook or project names.
    operands_ok.then(|| o.inputs(inputs))
}

/// prek's subcommands not described (the words of `prek [HOOK]…` that are none).
const PREK_OTHER: &[&str] = &[
    "exec",
    "try-repo",
    "util",
    "sample-config",
    "hook-impl",
    "init-templatedir",
    "init-template-dir",
    "migrate-config",
    "help",
];

fn prek_run(cx: &Cx, a: &Args, hooks: &[&Word]) -> Operation {
    let mut o = if a.has(&["--dry-run"]) {
        let phrase = hooks_phrase(cx, hooks, a).replacen("run ", "list ", 1);
        op(
            Category::Print,
            &format!("{phrase} without running them"),
            "list hooks",
        )
        .outputs(vec![Target::Stdout])
    } else {
        op(Category::RunCode, &hooks_phrase(cx, hooks, a), "run hooks")
    };
    o.inputs = file_targets(cx, &a.values(&["--config"]));
    o
}

/// `pre-commit --help` and `pre-commit SUB --help` (pre-commit 4.7; argparse).
const PRE_COMMIT_GLOBAL: &str = "--help|-h --version|-V";

const PRE_COMMIT_RUN: &str = "--help|-h --color= --config|-c= --verbose|-v --all-files|-a --files=% \
    --show-diff-on-failure --fail-fast --hook-stage= --remote-branch= --local-branch= \
    --from-ref|--source|-s= --to-ref|--origin|-o= --pre-rebase-upstream= \
    --pre-rebase-branch= --commit-msg-filename= --prepare-commit-message-source= \
    --commit-object-name= --remote-name= --remote-url= --checkout-type= \
    --is-squash-merge= --rewrite-command=";

fn pre_commit_table(sub: &str) -> Option<&'static str> {
    Some(match sub {
        "run" => PRE_COMMIT_RUN,
        "autoupdate" => {
            "--help|-h --color= --config|-c= --bleeding-edge --freeze --repo= --jobs|-j="
        }
        "install" => {
            "--help|-h --color= --config|-c= --overwrite|-f --install-hooks --hook-type|-t= \
            --allow-missing-config"
        }
        "uninstall" => "--help|-h --color= --config|-c= --hook-type|-t=",
        "install-hooks" | "migrate-config" => "--help|-h --color= --config|-c=",
        "clean" | "gc" | "validate-config" | "validate-manifest" | "sample-config" => {
            "--help|-h --color="
        }
        _ => return None,
    })
}

fn pre_commit(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, PRE_COMMIT_GLOBAL, ARGPARSE)?;
    if let Some(o) = asked(&global, "pre-commit", "pre-commit") {
        return Some(o);
    }
    // `pre-commit` alone runs `pre-commit run`.
    if cx.args.is_empty() {
        return Some(op(
            Category::RunCode,
            "run the pre-commit hooks",
            "run hooks",
        ));
    }
    let sub = cx.args.get(at)?.text.as_str();
    let table = pre_commit_table(sub)?;
    let rest = cx.args.get(at + 1..).unwrap_or_default();
    let a = opts!(
        rest,
        table,
        ARGPARSE,
        "pre-commit",
        &format!("pre-commit {sub}")
    );
    let inputs = file_targets(cx, &a.values(&["--config"]));
    let o = match sub {
        "run" => {
            if a.operands.len() > 1 {
                return None;
            }
            op(
                Category::RunCode,
                &hooks_phrase(cx, &a.operands, &a),
                "run hooks",
            )
        }
        "autoupdate" => op(Category::Edit, "update the hook versions", "update hooks"),
        "install" if a.has(&["--install-hooks"]) => op(
            Category::Fetch,
            "install the git hooks and prepare the hook environments",
            "install hooks",
        ),
        "install" => op(Category::Other, "install the git hooks", "install hooks"),
        "uninstall" => op(Category::Other, "remove the git hooks", "remove hooks"),
        "install-hooks" => op(
            Category::Fetch,
            "prepare the environments of the hooks",
            "prepare hooks",
        ),
        "migrate-config" => op(
            Category::Edit,
            "migrate the pre-commit configuration",
            "migrate config",
        ),
        "clean" => emptied(
            cx,
            op(
                Category::Delete,
                "clear the pre-commit cache",
                "clear cache",
            ),
            None,
            "PRE_COMMIT_HOME",
            "",
        ),
        "gc" => op(
            Category::Delete,
            "remove unused repositories from the pre-commit cache",
            "gc",
        ),
        "sample-config" => op(
            Category::Print,
            "print a sample pre-commit configuration",
            "sample config",
        )
        .outputs(vec![Target::Stdout]),
        "validate-config" | "validate-manifest" => {
            let kind = if sub == "validate-config" {
                "configuration"
            } else {
                "hook manifest"
            };
            let what = match a.operands.as_slice() {
                [] => format!("the pre-commit {kind}"),
                files => list(files.iter().map(|w| cx.show(w)).collect()),
            };
            return Some(
                op(
                    Category::Other,
                    &format!("validate {what}"),
                    "validate config",
                )
                .inputs(cx.targets(&a.operands)),
            );
        }
        _ => return None,
    };
    (sub == "run" || a.operands.is_empty()).then(|| o.inputs(inputs))
}

// ------------------------------------------------------------------ python -m

/// The tools a module runs as (`python -m pytest` is pytest): their command-line
/// interface is the same.
const MODULE_TOOLS: &[(&str, &str)] = &[
    ("pytest", "pytest"),
    ("pip", "pip"),
    ("uv", "uv"),
    ("ruff", "ruff"),
    ("mypy", "mypy"),
    ("ty", "ty"),
    ("pyright", "pyright"),
    ("basedpyright", "basedpyright"),
    ("coverage", "coverage"),
    ("twine", "twine"),
    ("maturin", "maturin"),
    ("pre_commit", "pre-commit"),
    ("pip_audit", "pip-audit"),
    ("build", "pyproject-build"),
    ("black", "black"),
    ("isort", "isort"),
    ("flake8", "flake8"),
    ("pylint", "pylint"),
    ("tox", "tox"),
    ("nox", "nox"),
    ("pdm", "pdm"),
    ("poetry", "poetry"),
    ("pipx", "pipx"),
    ("hatch", "hatch"),
    ("uvicorn", "uvicorn"),
    ("alembic", "alembic"),
    ("IPython", "ipython"),
    ("sphinx", "sphinx-build"),
    ("mkdocs", "mkdocs"),
    ("duty", "duty"),
    ("bandit", "bandit"),
    ("vulture", "vulture"),
    ("nbstripout", "nbstripout"),
    ("cibuildwheel", "cibuildwheel"),
    ("griffe", "griffe"),
    ("datamodel_code_generator", "datamodel-codegen"),
    ("cookiecutter", "cookiecutter"),
    ("memray", "memray"),
    ("scalene", "scalene"),
    ("marimo", "marimo"),
    ("streamlit", "streamlit"),
];

/// `python -m MODULE ARGS`: a module that is a known tool is described as the tool,
/// with a note ("via `python -m`"); some modules of the standard library have an
/// operation of their own (`venv`, `http.server`, `json.tool`, …). `None` for others.
pub(crate) fn python_module(cx: &Cx, module: &Word, rest: &[Word]) -> Option<Operation> {
    if module.dynamic {
        return None;
    }
    if let Some(o) = super::pytools::stdlib_module(cx, &module.text, rest) {
        return Some(o);
    }
    let (_, tool) = MODULE_TOOLS.iter().find(|(m, _)| *m == module.text)?;
    // A runner (`python -m coverage run app.py`) is unwrapped by the parser, not here:
    // only "run the module".
    if crate::runner::runner(tool, rest, false).is_some() {
        return None;
    }
    let mut cmd = cx.cmd.clone();
    cmd.argv = std::iter::once(Word {
        text: (*tool).to_string(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: module.span,
    })
    .chain(rest.iter().cloned())
    .collect();
    let mut o = crate::ops::describe(&cmd, cx.io)?;
    // Behind a runner (`uv run -m pytest`) its note is enough.
    if !cx
        .cmd
        .wrappers
        .iter()
        .any(|w| crate::runner::is_runner(&w.name))
    {
        o.phrase.push_str(&format!(", via `{} -m`", cx.name));
    }
    Some(o)
}

/// `f` with the command moved into `dir` (a tool's `--directory`): the paths it names
/// are relative to that folder, and the phrase says so (", in web1").
pub(super) fn in_dir(
    cx: &Cx,
    dir: Option<&Word>,
    f: impl FnOnce(&Cx) -> Option<Operation>,
) -> Option<Operation> {
    let Some(d) = dir.filter(|d| !d.text.is_empty()) else {
        return f(cx);
    };
    if d.dynamic || d.may_split() {
        return None;
    }
    let mut cmd = cx.cmd.clone();
    cmd.cwd = Some(crate::path::join(cx.cmd.cwd.as_deref(), &d.text));
    let moved = Cx {
        cmd: &cmd,
        io: cx.io,
        name: cx.name,
        args: cx.args,
    };
    let mut o = f(&moved)?;
    o.phrase.push_str(&format!(", in {}", d.text));
    Some(o)
}
