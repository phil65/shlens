//! Dev tools: test runners (pytest, vitest, cargo test), linters and formatters (ruff,
//! oxlint, eslint, prettier, biome, rustfmt), type checkers (ty, mypy, pyright, tsc), build
//! tools (cargo) and package managers (uv, npm, pnpm, yarn, bun), and task runners (duty,
//! prek). Usually behind a runner (`uv run pytest`, `bunx oxlint`), which the parser
//! unwraps.

use super::{Args, Cx, OpExt, list, misc, op, q};
use crate::ir::{Category, Operation, Target, Word};
use crate::runner::{
    BUN_VALUE, NPM_VALUE, PNPM_VALUE, UV_GLOBAL_VALUE, UV_RUN_VALUE, UV_TOOL_RUN_VALUE, YARN_VALUE,
};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    if is_tool(cx.name) && is_version(cx) {
        return Some(
            op(
                Category::Print,
                &format!("print the {} version", cx.name),
                "version",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    match cx.name {
        "pytest" | "py.test" => Some(pytest(cx)),
        "vitest" => Some(vitest(cx)),
        "jest" => Some(jest(cx)),
        "playwright" => playwright(cx),
        "ruff" => ruff(cx),
        "oxlint" => {
            let a = cx.parse(OXLINT_VALUE);
            let fix = a.has(&["--fix", "--fix-suggestions", "--fix-dangerously"]);
            Some(lint(cx, "oxlint", &a.operands, fix))
        }
        "eslint" => {
            let a = cx.parse(ESLINT_VALUE);
            Some(lint(cx, "eslint", &a.operands, a.has(&["--fix"])))
        }
        "oxfmt" => {
            let a = cx.parse(&["-c", "--config", "--ignore-path", "--threads"]);
            let check = a.has(&["--check", "--list-different"]);
            Some(format(cx, "oxfmt", &a.operands, check))
        }
        "prettier" => Some(prettier(cx)),
        "biome" => biome(cx),
        "ty" => {
            if cx.args.first()?.text != "check" {
                return None;
            }
            let a = Args::parse(cx.args.get(1..)?, TY_VALUE);
            Some(type_check(cx, "ty", &a.operands, None))
        }
        "mypy" => Some(mypy(cx)),
        "pyright" | "basedpyright" => {
            let a = cx.parse(PYRIGHT_VALUE);
            Some(type_check(cx, cx.name, &a.operands, None))
        }
        "tsc" | "tsgo" | "vue-tsc" => Some(tsc(cx)),
        "cargo" => cargo(cx),
        "npm" | "pnpm" | "yarn" | "bun" => package_manager(cx),
        "uv" => uv(cx),
        "duty" => duty(cx),
        "prek" | "pre-commit" => prek(cx),
        "next" => next(cx),
        _ => None,
    }
}

/// The tools described here (for `--version`).
fn is_tool(name: &str) -> bool {
    matches!(
        name,
        "pytest"
            | "py.test"
            | "vitest"
            | "jest"
            | "playwright"
            | "ruff"
            | "oxlint"
            | "eslint"
            | "oxfmt"
            | "prettier"
            | "biome"
            | "ty"
            | "mypy"
            | "pyright"
            | "basedpyright"
            | "tsc"
            | "tsgo"
            | "vue-tsc"
            | "cargo"
            | "npm"
            | "pnpm"
            | "yarn"
            | "bun"
            | "uv"
            | "duty"
            | "prek"
            | "pre-commit"
            | "next"
    )
}

/// `tool --version` (also `-V`, and `-v` for the JavaScript package managers).
fn is_version(cx: &Cx) -> bool {
    match cx.args {
        [w] => match w.text.as_str() {
            "--version" | "-V" => true,
            "-v" => matches!(cx.name, "npm" | "pnpm" | "yarn" | "bun"),
            _ => false,
        },
        _ => false,
    }
}

// ------------------------------------------------------------------ shared phrases

/// What a tool works on: the paths given, else the current folder.
fn place(cx: &Cx, operands: &[&Word]) -> String {
    cx.files_phrase(operands).unwrap_or_else(|| cx.here())
}

/// The paths a tool works on as targets (`xargs`: each input).
fn paths(cx: &Cx, operands: &[&Word]) -> Vec<Target> {
    if operands.is_empty() && cx.io.args_from_stdin {
        return vec![Target::Stdin];
    }
    cx.targets(operands)
}

/// "lint src with ruff"; with `fix`, the files are changed.
fn lint(cx: &Cx, tool: &str, operands: &[&Word], fix: bool) -> Operation {
    let what = place(cx, operands);
    let targets = paths(cx, operands);
    if fix {
        return op(
            Category::Edit,
            &format!("lint and fix {what} with {tool}"),
            "lint and fix",
        )
        .inputs(targets.clone())
        .outputs(targets);
    }
    op(Category::Other, &format!("lint {what} with {tool}"), "lint").inputs(targets)
}

/// "format src with ruff" (changes the files); with `check`, only reports.
fn format(cx: &Cx, tool: &str, operands: &[&Word], check: bool) -> Operation {
    let what = place(cx, operands);
    let targets = paths(cx, operands);
    if check {
        return op(
            Category::Other,
            &format!("check the formatting of {what} with {tool}"),
            "check formatting",
        )
        .inputs(targets);
    }
    op(
        Category::Edit,
        &format!("format {what} with {tool}"),
        "format",
    )
    .inputs(targets.clone())
    .outputs(targets)
}

/// "type-check src with ty"; `project` names what to check when no paths are given
/// (otherwise the current folder).
fn type_check(cx: &Cx, tool: &str, operands: &[&Word], project: Option<String>) -> Operation {
    let what = match (cx.files_phrase(operands), project) {
        (Some(files), _) => files,
        (None, Some(p)) => p,
        (None, None) => cx.here(),
    };
    op(
        Category::Other,
        &format!("type-check {what} with {tool}"),
        "type-check",
    )
    .inputs(paths(cx, operands))
}

/// "run the tests in src matching `x`": the shared phrase of the test runners.
struct Tests<'a> {
    what: &'a str,
    /// How the filters attach: "in" (paths, parts of file names) or "related to".
    prep: &'a str,
    filters: Vec<String>,
    matching: Option<String>,
    watch: bool,
    extra: Option<String>,
}

impl Tests<'_> {
    fn op(self) -> Operation {
        let mut phrase = format!("run {}", self.what);
        if !self.filters.is_empty() {
            phrase.push_str(&format!(" {} {}", self.prep, list(self.filters)));
        }
        if let Some(m) = self.matching {
            phrase.push_str(&format!(" matching {}", q(&m)));
        }
        if self.watch {
            phrase.push_str(" in watch mode");
        }
        if let Some(e) = self.extra {
            phrase.push_str(&format!(", {e}"));
        }
        op(Category::RunCode, &phrase, "run tests")
    }
}

/// The words after the first `--` (the program's own arguments), or none.
fn after_dashdash(words: &[Word]) -> (&[Word], &[Word]) {
    match words.iter().position(|w| w.text == "--") {
        Some(i) => (
            words.get(..i).unwrap_or_default(),
            words.get(i + 1..).unwrap_or_default(),
        ),
        None => (words, &[]),
    }
}

fn texts(words: &[&Word]) -> Vec<String> {
    words.iter().map(|w| w.text.clone()).collect()
}

fn quoted(words: &[&Word]) -> Vec<String> {
    words.iter().map(|w| q(&w.text)).collect()
}

/// " with `a b`" for the arguments a script or program gets.
fn with_args(words: &[Word]) -> String {
    if words.is_empty() {
        return String::new();
    }
    let joined: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    format!(" with {}", q(&joined.join(" ")))
}

/// The index of the subcommand: the first word that is no option, skipping the values of
/// `value` options and `+toolchain` words.
fn subcommand(args: &[Word], value: &[&str]) -> Option<usize> {
    let mut i = 0;
    while let Some(w) = args.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            return None;
        }
        if t.starts_with('+') || (t.starts_with('-') && t != "-") {
            i += if value.contains(&t) { 2 } else { 1 };
            continue;
        }
        return Some(i);
    }
    None
}

// ------------------------------------------------------------------ test runners

fn pytest(cx: &Cx) -> Operation {
    let a = cx.parse(PYTEST_VALUE);
    let listing = a.has(&["--collect-only", "--co"]);
    let what = if listing {
        "the tests"
    } else if a.has(&["--lf", "--last-failed"]) {
        "the tests that failed last time"
    } else {
        "the tests"
    };
    // `file::Class::test` ids: the file is read.
    let files: Vec<Word> = a
        .operands
        .iter()
        .filter_map(|w| {
            let file = w.text.split("::").next().unwrap_or("");
            (!file.is_empty()).then(|| Word {
                text: file.to_string(),
                ..(*w).clone()
            })
        })
        .collect();
    let inputs = files.iter().map(|w| cx.target(w)).collect();
    let tail = |phrase: String| -> String {
        let mut phrase = phrase;
        if let Some(k) = a.value(&["-k"]) {
            phrase.push_str(&format!(" matching {}", q(&k.text)));
        }
        if let Some(m) = a.value(&["-m"]) {
            phrase.push_str(&format!(" marked {}", q(&m.text)));
        }
        if a.has(&["-x", "--exitfirst"]) {
            phrase.push_str(", stop at the first failure");
        }
        phrase
    };
    let verb = if listing { "list" } else { "run" };
    let head = match a.operands.as_slice() {
        // `pytest tests/test_api.py::test_login`
        [one] if !listing && one.text.contains("::") => {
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
            list(ops.iter().map(|w| cx.show(w)).collect())
        ),
    };
    let short = if listing { "list tests" } else { "run tests" };
    let category = if listing {
        Category::Other
    } else {
        Category::RunCode
    };
    op(category, &tail(head), short).inputs(inputs)
}

fn vitest(cx: &Cx) -> Operation {
    let a = cx.parse(VITEST_VALUE);
    let mut filters = a.operands.clone();
    let mut watch = a.has(&["-w", "--watch"]);
    let mut what = "the tests";
    let mut prep = "in";
    match filters.first().map(|w| w.text.as_str()) {
        Some("run") => {
            filters.remove(0);
        }
        Some("watch" | "dev") => {
            filters.remove(0);
            watch = true;
        }
        Some("bench") => {
            filters.remove(0);
            what = "the benchmarks";
        }
        // `vitest related a.ts b.ts`: the tests that import these files.
        Some("related") => {
            filters.remove(0);
            prep = "related to";
        }
        _ => {}
    }
    Tests {
        what,
        prep,
        filters: texts(&filters),
        matching: a
            .value(&["-t", "--testNamePattern"])
            .map(|w| w.text.clone()),
        watch,
        extra: None,
    }
    .op()
}

fn jest(cx: &Cx) -> Operation {
    let a = cx.parse(JEST_VALUE);
    Tests {
        what: "the tests",
        prep: "in",
        filters: texts(&a.operands),
        matching: a
            .value(&["-t", "--testNamePattern"])
            .map(|w| w.text.clone()),
        watch: a.has(&["--watch", "--watchAll"]),
        extra: None,
    }
    .op()
}

/// `bun test`: `rest` are the words after `test`.
fn bun_test(rest: &[Word]) -> Operation {
    let a = Args::parse(rest, BUN_TEST_VALUE);
    Tests {
        what: "the tests",
        prep: "in",
        filters: texts(&a.operands),
        matching: a
            .value(&["-t", "--test-name-pattern"])
            .map(|w| w.text.clone()),
        watch: a.has(&["--watch"]),
        extra: None,
    }
    .op()
}

fn playwright(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    match sub {
        "test" => {
            let a = Args::parse(rest, PLAYWRIGHT_VALUE);
            let projects = a.values(&["--project"]);
            let extra = (!projects.is_empty()).then(|| {
                let names: Vec<&Word> = projects.into_iter().collect();
                let word = if names.len() == 1 {
                    "project"
                } else {
                    "projects"
                };
                format!("{word} {}", list(quoted(&names)))
            });
            Some(
                Tests {
                    what: "the Playwright tests",
                    prep: "in",
                    filters: texts(&a.operands),
                    matching: a.value(&["-g", "--grep"]).map(|w| w.text.clone()),
                    watch: false,
                    extra,
                }
                .op(),
            )
        }
        "install" => {
            let a = Args::parse(rest, &[]);
            let phrase = match a.operands.as_slice() {
                [] => "install the Playwright browsers".to_string(),
                [one] => format!("install the Playwright browser {}", q(&one.text)),
                many => format!("install the Playwright browsers {}", list(quoted(many))),
            };
            Some(op(Category::Fetch, &phrase, "install browsers"))
        }
        "show-report" => Some(op(
            Category::Other,
            "show the Playwright test report",
            "show report",
        )),
        _ => None,
    }
}

// ------------------------------------------------------------------ lint, format, types

fn ruff(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    let a = Args::parse(rest, RUFF_VALUE);
    match sub {
        "check" => {
            let fix = a.has(&["--fix"]) && !a.has(&["--no-fix", "--diff"]);
            Some(lint(cx, "ruff", &a.operands, fix))
        }
        "format" => {
            let check = a.has(&["--check", "--diff"]);
            Some(format(cx, "ruff", &a.operands, check))
        }
        _ => None,
    }
}

fn prettier(cx: &Cx) -> Operation {
    let a = cx.parse(PRETTIER_VALUE);
    if a.has(&["-w", "--write"]) {
        return format(cx, "prettier", &a.operands, false);
    }
    if a.has(&["-c", "--check", "-l", "--list-different"]) {
        return format(cx, "prettier", &a.operands, true);
    }
    let what = place(cx, &a.operands);
    op(
        Category::Transform,
        &format!("print {what} formatted with prettier"),
        "format",
    )
    .inputs(paths(cx, &a.operands))
    .outputs(vec![Target::Stdout])
}

fn biome(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let a = Args::parse(cx.args.get(1..).unwrap_or_default(), BIOME_VALUE);
    let write = a.has(&["--write", "--fix", "--apply", "--apply-unsafe"]);
    match sub {
        "lint" => Some(lint(cx, "biome", &a.operands, write)),
        "format" => Some(format(cx, "biome", &a.operands, !write)),
        "check" | "ci" => {
            let what = place(cx, &a.operands);
            let targets = paths(cx, &a.operands);
            if write && sub == "check" {
                return Some(
                    op(
                        Category::Edit,
                        &format!("check and fix {what} with biome"),
                        "check and fix",
                    )
                    .inputs(targets.clone())
                    .outputs(targets),
                );
            }
            Some(
                op(
                    Category::Other,
                    &format!("check {what} with biome"),
                    "check",
                )
                .inputs(targets),
            )
        }
        _ => None,
    }
}

fn mypy(cx: &Cx) -> Operation {
    let a = cx.parse(MYPY_VALUE);
    let modules = a.values(&["-p", "--package", "-m", "--module"]);
    let project = if a.has(&["-c", "--command"]) {
        "the given code".to_string()
    } else if !modules.is_empty() {
        list(modules.iter().map(|w| q(&w.text)).collect())
    } else {
        "the project".to_string()
    };
    type_check(cx, "mypy", &a.operands, Some(project))
}

fn tsc(cx: &Cx) -> Operation {
    let a = cx.parse(TSC_VALUE);
    let project = a.value(&["-p", "--project"]);
    if a.has(&["--init"]) {
        let file = Word {
            text: "tsconfig.json".into(),
            dynamic: false,
            glob: false,
            span: cx.cmd.span,
        };
        return op(
            Category::Write,
            "create tsconfig.json",
            "create tsconfig.json",
        )
        .outputs(vec![cx.target(&file)]);
    }
    let what = match (cx.files_phrase(&a.operands), project) {
        (Some(files), _) => files,
        (None, Some(p)) => format!("the project {}", cx.show(p)),
        (None, None) => "the project".to_string(),
    };
    let mut inputs: Vec<Target> = project.map(|p| cx.target(p)).into_iter().collect();
    inputs.extend(cx.targets(&a.operands));
    let (verb, short) = if a.has(&["-b", "--build"]) {
        ("build", "build")
    } else if a.has(&["--noEmit"]) {
        ("type-check", "type-check")
    } else {
        ("compile", "compile")
    };
    op(
        Category::Other,
        &format!("{verb} {what} with {}", cx.name),
        short,
    )
    .inputs(inputs)
}

fn next(cx: &Cx) -> Option<Operation> {
    Some(match cx.args.first()?.text.as_str() {
        "build" => op(Category::Other, "build the Next.js app", "build"),
        "dev" => op(
            Category::RunCode,
            "start the Next.js development server",
            "start dev server",
        ),
        "start" => op(
            Category::RunCode,
            "start the Next.js server",
            "start server",
        ),
        "lint" => {
            let a = Args::parse(cx.args.get(1..).unwrap_or_default(), &["--dir", "-d"]);
            lint(cx, "next", &a.operands, a.has(&["--fix"]))
        }
        "typegen" => op(
            Category::Other,
            "generate the Next.js route types",
            "generate types",
        ),
        _ => return None,
    })
}

// ------------------------------------------------------------------ cargo

fn cargo(cx: &Cx) -> Option<Operation> {
    let i = subcommand(cx.args, CARGO_GLOBAL_VALUE)?;
    let sub = cx.args.get(i)?.text.as_str();
    let (own, program) = after_dashdash(cx.args.get(i + 1..).unwrap_or_default());
    let a = Args::parse(own, CARGO_VALUE);
    let crates = a.values(&["-p", "--package"]);
    let workspace = a.has(&["--workspace", "--all"]);
    let release = if a.has(&["--release", "-r"]) {
        " in release mode"
    } else {
        ""
    };
    // "the crate `core`", "the workspace", "the project"
    let what = || match crates.as_slice() {
        [] if workspace => "the workspace".to_string(),
        [] => "the project".to_string(),
        [one] => format!("the crate {}", q(&one.text)),
        many => format!("the crates {}", list(quoted(many))),
    };
    // " of `core`", " of the workspace", ""
    let of = || match crates.as_slice() {
        [] if workspace => " of the workspace".to_string(),
        [] => String::new(),
        many => format!(" of {}", list(quoted(many))),
    };
    Some(match sub {
        "build" | "b" => op(
            Category::Other,
            &format!("build {}{release}", what()),
            "build",
        ),
        "check" | "c" => op(
            Category::Other,
            &format!("check {} for errors", what()),
            "check",
        ),
        "clippy" => {
            if a.has(&["--fix"]) {
                op(
                    Category::Edit,
                    &format!("lint and fix {} with clippy", what()),
                    "lint and fix",
                )
            } else {
                op(
                    Category::Other,
                    &format!("lint {} with clippy", what()),
                    "lint",
                )
            }
        }
        "fmt" => {
            if a.has(&["--check"]) {
                op(
                    Category::Other,
                    &format!("check the formatting of {} with rustfmt", what()),
                    "check formatting",
                )
            } else {
                op(
                    Category::Edit,
                    &format!("format {} with rustfmt", what()),
                    "format",
                )
            }
        }
        "test" | "t" | "bench" => {
            let tests = a.values(&["--test", "--bench"]);
            let kind = if sub == "bench" {
                "the benchmarks"
            } else {
                "the tests"
            };
            let mut phrase = format!("run {kind}{}", of());
            if !tests.is_empty() {
                phrase.push_str(&format!(" in {}", list(quoted(&tests))));
            }
            if let Some(filter) = a.operands.first() {
                phrase.push_str(&format!(" matching {}", q(&filter.text)));
            }
            op(Category::RunCode, &phrase, "run tests")
        }
        "run" | "r" => {
            let target = if let Some(bin) = a.value(&["--bin"]) {
                q(&bin.text)
            } else if let Some(example) = a.value(&["--example"]) {
                format!("the example {}", q(&example.text))
            } else {
                what()
            };
            let mut args: Vec<Word> = a.operands.iter().map(|w| (*w).clone()).collect();
            args.extend(program.iter().cloned());
            op(
                Category::RunCode,
                &format!("build and run {target}{release}{}", with_args(&args)),
                "run",
            )
        }
        "doc" | "d" => op(
            Category::Other,
            &format!("build the docs of {}", what()),
            "build docs",
        ),
        "add" | "remove" | "rm" => {
            if a.operands.is_empty() {
                return None;
            }
            let kind = if a.has(&["--dev", "-D"]) {
                "dev dependencies"
            } else if a.has(&["--build", "-B"]) {
                "build dependencies"
            } else {
                "dependencies"
            };
            let names = list(quoted(&a.operands));
            let (phrase, short) = if sub == "add" {
                (
                    format!("add {names} to the {kind}{}", of()),
                    "add dependency",
                )
            } else {
                (
                    format!("remove {names} from the {kind}{}", of()),
                    "remove dependency",
                )
            };
            op(Category::Edit, &phrase, short)
        }
        "update" => {
            let phrase = if crates.is_empty() {
                "update the dependencies in Cargo.lock".to_string()
            } else {
                format!("update {} in Cargo.lock", list(quoted(&crates)))
            };
            op(Category::Edit, &phrase, "update dependencies")
        }
        "install" => {
            let what = if !a.operands.is_empty() {
                list(quoted(&a.operands))
            } else {
                format!("the crate in {}", cx.show(a.value(&["--path"])?))
            };
            op(Category::Fetch, &format!("install {what}"), "install")
        }
        "clean" => op(Category::Delete, "delete the build output", "clean"),
        "tree" => op(
            Category::Print,
            "show the dependency tree",
            "dependency tree",
        )
        .outputs(vec![Target::Stdout]),
        "publish" => op(Category::Fetch, &format!("publish {}", what()), "publish"),
        _ => return None,
    })
}

// ------------------------------------------------------------------ package managers

fn package_manager(cx: &Cx) -> Option<Operation> {
    let global = match cx.name {
        "bun" => BUN_VALUE,
        "pnpm" => PNPM_VALUE,
        "yarn" => YARN_VALUE,
        _ => NPM_VALUE,
    };
    let found = subcommand(cx.args, global);
    // `bun -e code`, `bun -p code`: bun runs code (`misc`).
    let own = cx
        .args
        .get(..found.unwrap_or(cx.args.len()))
        .unwrap_or_default();
    if cx.name == "bun"
        && own
            .iter()
            .any(|w| matches!(w.text.as_str(), "-e" | "--eval" | "-p" | "--print"))
    {
        return None;
    }
    let Some(i) = found else {
        // `yarn` alone installs.
        return (cx.name == "yarn" && cx.args.iter().all(|w| w.text.starts_with('-')))
            .then(|| install(&[]));
    };
    let sub = cx.args.get(i)?.text.as_str();
    let rest = cx.args.get(i + 1..).unwrap_or_default();
    let bun = cx.name == "bun";
    Some(match sub {
        "run" | "run-script" => {
            let a = Args::parse(rest, &["-w", "--workspace", "--prefix", "--filter", "-F"]);
            let Some(script) = a.operands.first() else {
                return Some(op(
                    Category::Print,
                    "list the package scripts",
                    "list scripts",
                ));
            };
            if bun && looks_like_file(&script.text) {
                // `bun run file.ts args`: bun runs the file.
                let pos = rest.iter().position(|w| std::ptr::eq(w, *script))?;
                return Some(misc::run_code(&Cx {
                    cmd: cx.cmd,
                    io: cx.io,
                    name: cx.name,
                    args: rest.get(pos..).unwrap_or_default(),
                }));
            }
            let pos = rest.iter().position(|w| std::ptr::eq(w, *script))?;
            script_op(&script.text, rest.get(pos + 1..).unwrap_or_default())
        }
        "test" if bun => bun_test(rest),
        "test" | "t" | "tst" | "start" | "stop" | "restart" => {
            let name = match sub {
                "t" | "tst" => "test",
                s => s,
            };
            script_op(name, rest)
        }
        "install" | "i" | "ci" | "add" | "a" | "isntall" | "in" => {
            let a = Args::parse(rest, INSTALL_VALUE);
            install_op(cx, &a)
        }
        "uninstall" | "remove" | "rm" | "un" | "r" | "unlink" => {
            let a = Args::parse(rest, INSTALL_VALUE);
            if a.operands.is_empty() {
                return None;
            }
            op(
                Category::Edit,
                &format!("remove {} from the dependencies", list(quoted(&a.operands))),
                "remove dependency",
            )
        }
        "update" | "up" | "upgrade" => {
            let a = Args::parse(rest, INSTALL_VALUE);
            let phrase = if a.operands.is_empty() {
                "update the dependencies".to_string()
            } else {
                format!("update {}", list(quoted(&a.operands)))
            };
            op(Category::Fetch, &phrase, "update dependencies")
        }
        "outdated" => op(
            Category::Fetch,
            "list outdated dependencies",
            "outdated dependencies",
        ),
        "audit" => op(
            Category::Fetch,
            "audit the dependencies for known vulnerabilities",
            "audit",
        ),
        "view" | "info" | "show" | "v" => {
            let a = Args::parse(rest, &["-w", "--workspace", "--registry"]);
            let (pkg, fields) = a.operands.split_first()?;
            let mut phrase = format!("look up {} in the npm registry", q(&pkg.text));
            if !fields.is_empty() {
                phrase.push_str(&format!(": {}", q(&texts(fields).join(" "))));
            }
            op(
                Category::Fetch,
                &phrase,
                &format!("look up {}", q(&pkg.text)),
            )
        }
        "publish" => op(Category::Fetch, "publish the package", "publish"),
        "pack" => op(Category::Archive, "pack the package", "pack"),
        "version" => {
            let a = Args::parse(rest, &[]);
            match a.operands.first() {
                Some(v) => op(
                    Category::Edit,
                    &format!("bump the package version ({})", v.text),
                    "bump version",
                ),
                None => op(Category::Print, "print the package versions", "versions"),
            }
        }
        "init" => {
            let a = Args::parse(rest, &[]);
            // `npm init vite` runs an initializer package.
            if !a.operands.is_empty() {
                return None;
            }
            let file = Word {
                text: "package.json".into(),
                dynamic: false,
                glob: false,
                span: cx.cmd.span,
            };
            op(
                Category::Write,
                "create package.json",
                "create package.json",
            )
            .outputs(vec![cx.target(&file)])
        }
        "build" if bun => {
            let a = Args::parse(rest, BUN_BUILD_VALUE);
            op(
                Category::Other,
                &format!("bundle {} with bun", place(cx, &a.operands)),
                "bundle",
            )
            .inputs(paths(cx, &a.operands))
        }
        // `bun x` and `npm exec` with nothing to run, other subcommands.
        "exec"
        | "x"
        | "dlx"
        | "pm"
        | "link"
        | "patch"
        | "create"
        | "c"
        | "repl"
        | "why"
        | "upgrade-interactive"
        | "help"
        | "completions"
        | "feedback"
        | "config"
        | "cache"
        | "login"
        | "logout"
        | "whoami"
        | "search"
        | "ls"
        | "list"
        | "prune"
        | "dedupe"
        | "fund"
        | "doctor"
        | "explain"
        | "query"
        | "rebuild"
        | "set"
        | "get"
        | "pkg"
        | "owner"
        | "access"
        | "team"
        | "token"
        | "profile"
        | "star"
        | "stars"
        | "unstar"
        | "unpublish"
        | "deprecate"
        | "dist-tag"
        | "hook"
        | "edit"
        | "explore"
        | "docs"
        | "bugs"
        | "repo"
        | "ping"
        | "prefix"
        | "root"
        | "bin"
        | "sbom"
        | "org"
        | "shrinkwrap"
        | "diff"
        | "install-test"
        | "it"
        | "cit"
        | "install-ci-test"
        | "workspace"
        | "workspaces"
        | "env"
        | "store"
        | "setup"
        | "import"
        | "licenses"
        | "outdated-interactive"
        | "plugin"
        | "dlx-create" => return None,
        // `bun build-docs`, `pnpm lint`, `yarn check`: a package script.
        s if cx.name != "npm" => {
            if bun && (looks_like_file(s) || cx.args.get(i).is_some_and(|w| w.dynamic)) {
                // `bun file.ts`: `misc` describes running the file.
                return None;
            }
            script_op(s, rest)
        }
        _ => return None,
    })
}

/// `bun run X`: a file (`scripts/x.ts`, `./x.js`) rather than a script name.
fn looks_like_file(s: &str) -> bool {
    s.contains('/')
        || [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts"]
            .iter()
            .any(|ext| s.ends_with(ext))
}

/// "run the package script `build` with `--watch`".
fn script_op(name: &str, rest: &[Word]) -> Operation {
    let args = match rest.first() {
        Some(w) if w.text == "--" => rest.get(1..).unwrap_or_default(),
        _ => rest,
    };
    op(
        Category::RunCode,
        &format!("run the package script {}{}", q(name), with_args(args)),
        &format!("run {}", q(name)),
    )
}

/// `install` with no packages: all dependencies.
fn install(packages: &[&Word]) -> Operation {
    if packages.is_empty() {
        return op(
            Category::Fetch,
            "install the dependencies",
            "install dependencies",
        );
    }
    op(
        Category::Fetch,
        &format!("install {}", list(quoted(packages))),
        "install",
    )
}

fn install_op(cx: &Cx, a: &Args) -> Operation {
    let mut o = install(&a.operands);
    if a.operands.is_empty() {
        return o;
    }
    let dev = a.has(&["-D", "--save-dev", "--dev"]) || (cx.name == "bun" && a.has(&["-d"]));
    if dev {
        let kind = if a.operands.len() == 1 {
            " as a dev dependency"
        } else {
            " as dev dependencies"
        };
        o.phrase.push_str(kind);
    }
    if a.has(&["-g", "--global"]) {
        o.phrase.push_str(" globally");
    }
    o
}

// ------------------------------------------------------------------ uv

fn uv(cx: &Cx) -> Option<Operation> {
    let i = subcommand(cx.args, UV_GLOBAL_VALUE)?;
    let sub = cx.args.get(i)?.text.as_str();
    let rest = cx.args.get(i + 1..).unwrap_or_default();
    let parse = |extra: &[&str]| {
        let value: Vec<&str> = UV_RUN_VALUE.iter().chain(extra).copied().collect();
        Args::parse(rest, &value)
    };
    Some(match sub {
        "sync" => op(
            Category::Fetch,
            "install the project's dependencies",
            "install dependencies",
        ),
        "add" | "remove" => {
            let a = parse(UV_ADD_VALUE);
            if a.operands.is_empty() {
                return None;
            }
            let group = if a.has(&["--dev"]) {
                "the dev dependencies".to_string()
            } else if let Some(g) = a.value(&["--group"]) {
                format!("the dependency group {}", q(&g.text))
            } else if let Some(e) = a.value(&["--optional"]) {
                format!("the optional dependencies {}", q(&e.text))
            } else {
                "the dependencies".to_string()
            };
            let names = list(quoted(&a.operands));
            if sub == "add" {
                op(
                    Category::Edit,
                    &format!("add {names} to {group}"),
                    "add dependency",
                )
            } else {
                op(
                    Category::Edit,
                    &format!("remove {names} from {group}"),
                    "remove dependency",
                )
            }
        }
        "lock" => {
            let a = parse(&[]);
            let upgraded = a.values(&["-P", "--upgrade-package"]);
            if a.has(&["--check", "--locked"]) {
                op(
                    Category::Other,
                    "check that the lock file is up to date",
                    "check lock file",
                )
            } else if a.has(&["-U", "--upgrade"]) {
                op(
                    Category::Edit,
                    "upgrade all packages in the lock file",
                    "upgrade",
                )
            } else if !upgraded.is_empty() {
                op(
                    Category::Edit,
                    &format!("upgrade {} in the lock file", list(quoted(&upgraded))),
                    "upgrade",
                )
            } else {
                op(Category::Edit, "update the lock file", "lock")
            }
        }
        "pip" => uv_pip(cx, rest)?,
        "build" => {
            let a = parse(&["-o", "--out-dir", "-b", "--build-constraints"]);
            let phrase = match a.value(&["--package"]) {
                Some(p) => format!("build the package {}", q(&p.text)),
                None => "build the package".to_string(),
            };
            op(Category::Other, &phrase, "build")
        }
        "version" => {
            let a = parse(&["--bump", "--output-format"]);
            let bumps = a.values(&["--bump"]);
            if !bumps.is_empty() {
                op(
                    Category::Edit,
                    &format!("bump the project version ({})", texts(&bumps).join(", ")),
                    "bump version",
                )
            } else if let Some(v) = a.operands.first() {
                op(
                    Category::Edit,
                    &format!("set the project version to {}", v.text),
                    "set version",
                )
            } else {
                op(Category::Print, "print the project version", "version")
                    .outputs(vec![Target::Stdout])
            }
        }
        "publish" => op(Category::Fetch, "publish the package", "publish"),
        "tree" => op(
            Category::Print,
            "show the dependency tree",
            "dependency tree",
        )
        .outputs(vec![Target::Stdout]),
        "venv" => {
            let a = parse(&["--prompt"]);
            match a.operands.first() {
                Some(dir) => op(
                    Category::Write,
                    &format!("create a virtual environment in {}", cx.show(dir)),
                    "create venv",
                )
                .outputs(vec![cx.target(dir)]),
                None => op(
                    Category::Write,
                    "create a virtual environment",
                    "create venv",
                ),
            }
        }
        "python" => {
            let sub = rest.first()?.text.as_str();
            let a = Args::parse(rest.get(1..).unwrap_or_default(), UV_RUN_VALUE);
            let versions = texts(&a.operands).join(", ");
            match sub {
                "list" => op(Category::Print, "list the Python versions", "list Pythons"),
                "install" if versions.is_empty() => {
                    op(Category::Fetch, "install Python", "install Python")
                }
                "install" => op(
                    Category::Fetch,
                    &format!("install Python {versions}"),
                    "install Python",
                ),
                "find" => op(
                    Category::Find,
                    &format!("find a Python interpreter{}", suffix_space(&versions)),
                    "find Python",
                ),
                "pin" if !versions.is_empty() => op(
                    Category::Write,
                    &format!("pin the Python version to {versions}"),
                    "pin Python",
                ),
                _ => return None,
            }
        }
        "cache" => match rest.first()?.text.as_str() {
            "clean" => op(Category::Delete, "clear the uv cache", "clear cache"),
            "prune" => op(Category::Delete, "prune the uv cache", "prune cache"),
            _ => return None,
        },
        "tool" => {
            let sub = rest.first()?.text.as_str();
            let value: Vec<&str> = UV_TOOL_RUN_VALUE.to_vec();
            let a = Args::parse(rest.get(1..).unwrap_or_default(), &value);
            let names = list(quoted(&a.operands));
            match sub {
                "install" if !a.operands.is_empty() => op(
                    Category::Fetch,
                    &format!("install the tool {names}"),
                    "install tool",
                ),
                "upgrade" if a.has(&["--all"]) => {
                    op(Category::Fetch, "upgrade all tools", "upgrade tools")
                }
                "upgrade" if !a.operands.is_empty() => op(
                    Category::Fetch,
                    &format!("upgrade the tool {names}"),
                    "upgrade tool",
                ),
                "uninstall" if !a.operands.is_empty() => op(
                    Category::Other,
                    &format!("uninstall the tool {names}"),
                    "uninstall tool",
                ),
                "list" => op(Category::Print, "list the installed tools", "list tools"),
                _ => return None,
            }
        }
        "self" if rest.first().is_some_and(|w| w.text == "update") => {
            op(Category::Fetch, "update uv", "update uv")
        }
        "init" => {
            let a = parse(&["--name", "--build-backend", "--vcs", "--author-from"]);
            match a.operands.first() {
                Some(dir) => op(
                    Category::Write,
                    &format!("create a Python project in {}", cx.show(dir)),
                    "create project",
                )
                .outputs(vec![cx.target(dir)]),
                None => op(Category::Write, "create a Python project", "create project"),
            }
        }
        _ => return None,
    })
}

fn suffix_space(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!(" {s}")
    }
}

/// `uv pip …`: `rest` are the words after `pip`.
fn uv_pip(cx: &Cx, rest: &[Word]) -> Option<Operation> {
    let sub = rest.first()?.text.as_str();
    let value: Vec<&str> = UV_RUN_VALUE.iter().chain(UV_PIP_VALUE).copied().collect();
    let a = Args::parse(rest.get(1..).unwrap_or_default(), &value);
    Some(match sub {
        "install" | "sync" => {
            let mut what = quoted(&a.operands);
            what.extend(
                a.values(&["-e", "--editable"])
                    .iter()
                    .map(|w| format!("{} (editable)", q(&w.text))),
            );
            let requirements = a.values(&["-r", "--requirements", "--requirement"]);
            if !requirements.is_empty() {
                what.push(format!(
                    "the packages in {}",
                    list(requirements.iter().map(|w| cx.show(w)).collect())
                ));
            }
            let inputs = requirements.iter().map(|w| cx.target(w)).collect();
            if what.is_empty() {
                return None;
            }
            op(
                Category::Fetch,
                &format!("install {}", list(what)),
                "install",
            )
            .inputs(inputs)
        }
        "uninstall" if !a.operands.is_empty() => op(
            Category::Other,
            &format!("uninstall {}", list(quoted(&a.operands))),
            "uninstall",
        ),
        "list" | "freeze" => op(
            Category::Print,
            "list the installed packages",
            "list packages",
        )
        .outputs(vec![Target::Stdout]),
        "show" if !a.operands.is_empty() => op(
            Category::Print,
            &format!(
                "show the installed {} {}",
                if a.operands.len() == 1 {
                    "package"
                } else {
                    "packages"
                },
                list(quoted(&a.operands))
            ),
            "show package",
        )
        .outputs(vec![Target::Stdout]),
        _ => return None,
    })
}

// ------------------------------------------------------------------ task runners

fn duty(cx: &Cx) -> Option<Operation> {
    if cx.args.iter().any(|w| w.text == "-l" || w.text == "--list") {
        return Some(
            op(Category::Print, "list the duty tasks", "list tasks").outputs(vec![Target::Stdout]),
        );
    }
    let i = subcommand(
        cx.args,
        &["-d", "--duties-file", "-c", "--capture", "-f", "--fmt"],
    )?;
    let task = cx.args.get(i)?;
    let args = cx.args.get(i + 1..).unwrap_or_default();
    Some(op(
        Category::RunCode,
        &format!("run the duty task {}{}", q(&task.text), with_args(args)),
        &format!("run {}", q(&task.text)),
    ))
}

fn prek(cx: &Cx) -> Option<Operation> {
    let sub = match cx.args.first() {
        None => "run",
        Some(w) if w.text.starts_with('-') => "run",
        Some(w) => w.text.as_str(),
    };
    let rest = match cx.args.first() {
        Some(w) if !w.text.starts_with('-') => cx.args.get(1..).unwrap_or_default(),
        _ => cx.args,
    };
    Some(match sub {
        "run" => {
            let mut hooks = Vec::new();
            let mut files = Vec::new();
            let mut in_files = false;
            let mut i = 0;
            while let Some(w) = rest.get(i) {
                let t = w.text.as_str();
                i += 1;
                if t == "--files" {
                    in_files = true;
                } else if PREK_VALUE.contains(&t) {
                    in_files = false;
                    i += 1;
                } else if t.starts_with('-') {
                    in_files = false;
                } else if in_files {
                    files.push(w);
                } else {
                    hooks.push(w);
                }
            }
            let mut phrase = match hooks.as_slice() {
                [] => "run the pre-commit hooks".to_string(),
                [one] => format!("run the pre-commit hook {}", q(&one.text)),
                many => format!("run the pre-commit hooks {}", list(quoted(many))),
            };
            if rest
                .iter()
                .any(|w| w.text == "-a" || w.text == "--all-files")
            {
                phrase.push_str(" on all files");
            } else if !files.is_empty() {
                phrase.push_str(&format!(
                    " on {}",
                    list(files.iter().map(|w| cx.show(w)).collect())
                ));
            }
            op(Category::RunCode, &phrase, "run hooks")
        }
        "install" => op(Category::Other, "install the git hooks", "install hooks"),
        "uninstall" => op(Category::Other, "remove the git hooks", "remove hooks"),
        "autoupdate" | "auto-update" => {
            op(Category::Edit, "update the hook versions", "update hooks")
        }
        "list" => op(Category::Print, "list the hooks", "list hooks").outputs(vec![Target::Stdout]),
        _ => return None,
    })
}

// ------------------------------------------------------------------ option lists

/// pytest 9 (`pytest --help`) and the common plugins (xdist, cov, timeout, rerunfailures).
const PYTEST_VALUE: &[&str] = &[
    "-k",
    "-m",
    "-c",
    "--config-file",
    "-p",
    "-o",
    "--override-ini",
    "-r",
    "--report-chars",
    "-W",
    "--pythonwarnings",
    "--maxfail",
    "--pdbcls",
    "--capture",
    "--lfnf",
    "--last-failed-no-failures",
    "--durations",
    "--durations-min",
    "--verbosity",
    "--tb",
    "--show-capture",
    "--color",
    "--code-highlight",
    "--pastebin",
    "--junitxml",
    "--junit-xml",
    "--junitprefix",
    "--junit-prefix",
    "--max-warnings",
    "--ignore",
    "--ignore-glob",
    "--deselect",
    "--confcutdir",
    "--import-mode",
    "--doctest-report",
    "--doctest-glob",
    "--rootdir",
    "--basetemp",
    "--assert",
    "--log-level",
    "--log-format",
    "--log-date-format",
    "--log-cli-level",
    "--log-cli-format",
    "--log-cli-date-format",
    "--log-file",
    "--log-file-mode",
    "--log-file-level",
    "--log-file-format",
    "--log-file-date-format",
    "--log-auto-indent",
    "--log-disable",
    "-n",
    "--numprocesses",
    "--maxprocesses",
    "--dist",
    "--cov",
    "--cov-report",
    "--cov-config",
    "--cov-fail-under",
    "--timeout",
    "--reruns",
    "--reruns-delay",
    "--asyncio-mode",
    "-P",
];

const VITEST_VALUE: &[&str] = &[
    "-c",
    "--config",
    "-r",
    "--root",
    "--dir",
    "-t",
    "--testNamePattern",
    "--project",
    "--reporter",
    "--outputFile",
    "--environment",
    "--pool",
    "--shard",
    "--exclude",
    "--maxWorkers",
    "--minWorkers",
    "--testTimeout",
    "--hookTimeout",
    "--mode",
    "--bail",
    "--retry",
    "--browser",
];

const JEST_VALUE: &[&str] = &[
    "-c",
    "--config",
    "-t",
    "--testNamePattern",
    "--testPathPattern",
    "-w",
    "--maxWorkers",
    "--reporters",
    "--rootDir",
    "--roots",
    "--selectProjects",
    "--shard",
    "--testTimeout",
    "--coverageDirectory",
    "--outputFile",
];

const BUN_TEST_VALUE: &[&str] = &[
    "-t",
    "--test-name-pattern",
    "--timeout",
    "--rerun-each",
    "--preload",
    "--coverage-dir",
    "--coverage-reporter",
    "--reporter",
    "--reporter-outfile",
    "--max-concurrency",
];

const PLAYWRIGHT_VALUE: &[&str] = &[
    "--project",
    "-g",
    "--grep",
    "--grep-invert",
    "-c",
    "--config",
    "-j",
    "--workers",
    "--reporter",
    "--retries",
    "--timeout",
    "--repeat-each",
    "--shard",
    "--output",
    "--max-failures",
    "--trace",
    "--global-timeout",
];

/// `ruff check --help`, `ruff format --help` (ruff 0.14).
const RUFF_VALUE: &[&str] = &[
    "--output-format",
    "-o",
    "--output-file",
    "--target-version",
    "--extension",
    "--select",
    "--ignore",
    "--extend-select",
    "--per-file-ignores",
    "--extend-per-file-ignores",
    "--fixable",
    "--unfixable",
    "--extend-fixable",
    "--exclude",
    "--extend-exclude",
    "--cache-dir",
    "--stdin-filename",
    "--config",
    "--color",
    "--line-length",
    "--range",
];

/// `ty check --help`.
const TY_VALUE: &[&str] = &[
    "--baseline",
    "--project",
    "--python",
    "--typeshed",
    "--extra-search-path",
    "--python-version",
    "--python-platform",
    "-c",
    "--config",
    "--config-file",
    "--output-format",
    "--error",
    "--warn",
    "--ignore",
    "--exclude",
    "--color",
];

const MYPY_VALUE: &[&str] = &[
    "--config-file",
    "--python-version",
    "--python-executable",
    "--platform",
    "-p",
    "--package",
    "-m",
    "--module",
    "-c",
    "--command",
    "--exclude",
    "--cache-dir",
    "--custom-typeshed-dir",
    "--always-true",
    "--always-false",
    "--enable-error-code",
    "--disable-error-code",
    "--follow-imports",
    "--junit-xml",
    "--html-report",
    "--txt-report",
    "--xml-report",
];

const PYRIGHT_VALUE: &[&str] = &[
    "-p",
    "--project",
    "--pythonpath",
    "--pythonplatform",
    "--pythonversion",
    "--level",
    "--venvpath",
    "-v",
    "-t",
    "--typeshedpath",
];

const TSC_VALUE: &[&str] = &[
    "-p",
    "--project",
    "-t",
    "--target",
    "-m",
    "--module",
    "--outDir",
    "--outFile",
    "--rootDir",
    "--lib",
    "--jsx",
    "--moduleResolution",
    "--tsBuildInfoFile",
    "--declarationDir",
    "--types",
    "--typeRoots",
    "--baseUrl",
    "--generateTrace",
    "--locale",
];

const OXLINT_VALUE: &[&str] = &[
    "-c",
    "--config",
    "--tsconfig",
    "-A",
    "--allow",
    "-W",
    "--warn",
    "-D",
    "--deny",
    "-f",
    "--format",
    "--ignore-path",
    "--ignore-pattern",
    "--max-warnings",
    "--threads",
];

const ESLINT_VALUE: &[&str] = &[
    "-c",
    "--config",
    "--ext",
    "-f",
    "--format",
    "-o",
    "--output-file",
    "--max-warnings",
    "--rule",
    "--parser",
    "--parser-options",
    "--plugin",
    "--env",
    "--global",
    "--ignore-pattern",
    "--ignore-path",
    "--cache-location",
    "--cache-strategy",
    "--resolve-plugins-relative-to",
    "--rulesdir",
];

const PRETTIER_VALUE: &[&str] = &[
    "--config",
    "--parser",
    "--plugin",
    "--ignore-path",
    "--log-level",
    "--stdin-filepath",
    "--print-width",
    "--tab-width",
    "--trailing-comma",
    "--end-of-line",
    "--arrow-parens",
    "--cache-location",
    "--cache-strategy",
    "--config-precedence",
    "--embedded-language-formatting",
    "--html-whitespace-sensitivity",
    "--prose-wrap",
    "--quote-props",
];

const BIOME_VALUE: &[&str] = &[
    "--config-path",
    "--max-diagnostics",
    "--diagnostic-level",
    "--reporter",
    "--log-level",
    "--log-kind",
    "--stdin-file-path",
    "--skip",
    "--only",
    "--vcs-root",
    "--files-max-size",
];

/// Global options of cargo before the subcommand.
const CARGO_GLOBAL_VALUE: &[&str] = &["-C", "--config", "-Z", "--color", "--explain"];

const CARGO_VALUE: &[&str] = &[
    "-p",
    "--package",
    "--exclude",
    "-F",
    "--features",
    "--target",
    "--target-dir",
    "--manifest-path",
    "--lockfile-path",
    "-j",
    "--jobs",
    "--profile",
    "--bin",
    "--example",
    "--test",
    "--bench",
    "--message-format",
    "--color",
    "--config",
    "-Z",
    "--registry",
    "--index",
    "--git",
    "--branch",
    "--tag",
    "--rev",
    "--path",
    "--rename",
    "--version",
    "--vers",
    "--root",
    "--precise",
];

/// Options with a value of `npm install` / `bun add` / `pnpm add` / `yarn add`.
const INSTALL_VALUE: &[&str] = &[
    "-w",
    "--workspace",
    "--prefix",
    "--registry",
    "--save-prefix",
    "--omit",
    "--include",
    "--filter",
    "-F",
    "--cwd",
    "--backend",
    "--cache-dir",
    "--network-concurrency",
    "--concurrent-scripts",
    "--linker",
];

const BUN_BUILD_VALUE: &[&str] = &[
    "--outdir",
    "--outfile",
    "--target",
    "--format",
    "--sourcemap",
    "--external",
    "-e",
    "--entry-naming",
    "--chunk-naming",
    "--asset-naming",
    "--public-path",
    "--define",
    "--loader",
    "--root",
    "--env",
];

const UV_ADD_VALUE: &[&str] = &[
    "-r",
    "--requirements",
    "-c",
    "--constraints",
    "--optional",
    "--rev",
    "--tag",
    "--branch",
    "--bounds",
    "-m",
    "--marker",
    "--script",
];

const UV_PIP_VALUE: &[&str] = &[
    "-r",
    "--requirements",
    "--requirement",
    "-e",
    "--editable",
    "-c",
    "--constraint",
    "--constraints",
    "--override",
    "--overrides",
    "--target",
    "--prefix",
    "--python-version",
    "-o",
    "--output-file",
    "--format",
];

const PREK_VALUE: &[&str] = &[
    "--hook-stage",
    "--from-ref",
    "-s",
    "--source",
    "--to-ref",
    "-o",
    "--origin",
    "-c",
    "--config",
    "--skip",
];
