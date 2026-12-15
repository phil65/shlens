//! Dev tools: test runners (pytest, vitest, cargo test), linters and formatters (ruff,
//! oxlint, eslint, prettier, biome, rustfmt), type checkers (ty, mypy, pyright, tsc), build
//! tools (cargo) and package managers (uv, npm, pnpm, yarn, bun), and task runners (duty,
//! prek). Usually behind a runner (`uv run pytest`, `bunx oxlint`), which the parser
//! unwraps.

use super::{Args, Cx, OpExt, list, misc, op, q};
use crate::ir::{Category, Operation, Target, Word};
use crate::runner::{BUN_VALUE, UV_GLOBAL_VALUE};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    if !is_tool(cx.name) {
        return None;
    }
    if let Some(help) = help(cx) {
        return Some(help);
    }
    if is_version(cx) {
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
            let a = cx.parse(OXFMT_VALUE);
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
            let a = Args::parse_optional(cx.args, PYRIGHT_VALUE, &["--threads"]);
            Some(type_check(cx, cx.name, &a.operands, None))
        }
        "tsc" | "tsgo" | "vue-tsc" => Some(tsc(cx)),
        "cargo" => {
            let subs = ["add", "update", "install", "remove"];
            cargo(cx).map(|o| dry_run(cx, CARGO_GLOBAL_VALUE, CARGO_VALUE, &subs, o))
        }
        "npm" | "bun" => {
            let subs: &[&str] = if cx.name == "npm" {
                &["install", "i", "add", "ci", "update", "upgrade"]
            } else {
                &["install", "i", "add", "remove", "rm", "update"]
            };
            let global = package_manager_value(cx.name);
            let own = if cx.name == "bun" {
                BUN_INSTALL_OPTIONS
            } else {
                global
            };
            package_manager(cx).map(|o| dry_run(cx, global, own, subs, o))
        }
        "pnpm" | "yarn" => package_manager(cx),
        "uv" => uv(cx).map(|o| dry_run(cx, UV_GLOBAL_VALUE, &[], &["sync", "lock", "pip"], o)),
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

/// `tool --help`, `tool sub -h`: a help request before `--` (after it, the words are
/// the program's). For the package managers only before the script name (`bun run dev
/// --help` passes it to the script), for duty before the first task.
fn help(cx: &Cx) -> Option<Operation> {
    let (words, _) = after_dashdash(cx.args);
    let limit = match cx.name {
        "npm" | "pnpm" | "yarn" | "bun" => 2,
        "duty" => 1,
        _ => usize::MAX,
    };
    let mut operands = 0;
    let mut asked = false;
    for w in words {
        let t = w.text.as_str();
        if matches!(t, "--help" | "-h" | "-?") {
            asked = true;
            break;
        }
        if !t.starts_with('-') {
            operands += 1;
            if operands >= limit {
                break;
            }
        }
    }
    if !asked {
        return None;
    }
    // The subcommands it is about: `cargo clean`, `uv pip install`.
    let depth = match cx.name {
        "uv" => 2,
        "ruff" | "ty" | "cargo" | "npm" | "pnpm" | "yarn" | "bun" | "prek" | "pre-commit"
        | "playwright" | "biome" | "next" | "vitest" => 1,
        _ => 0,
    };
    let mut what = vec![cx.name.to_string()];
    what.extend(
        cx.args
            .iter()
            .map(|w| w.text.as_str())
            .skip_while(|t| t.starts_with('+'))
            .take_while(|t| {
                t.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                    && t.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            })
            .take(depth)
            .map(str::to_string),
    );
    Some(
        op(
            Category::Print,
            &format!("show the help of {}", q(&what.join(" "))),
            "help",
        )
        .outputs(vec![Target::Stdout]),
    )
}

/// `tool --version` (also `-V`, and `-v` for the JavaScript package managers).
fn is_version(cx: &Cx) -> bool {
    match cx.args {
        [w] => match w.text.as_str() {
            "--version" | "-V" => true,
            "-v" => matches!(
                cx.name,
                "npm" | "pnpm" | "yarn" | "bun" | "tsc" | "tsgo" | "vue-tsc"
            ),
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
pub(super) fn lint(cx: &Cx, tool: &str, operands: &[&Word], fix: bool) -> Operation {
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
pub(super) fn format(cx: &Cx, tool: &str, operands: &[&Word], check: bool) -> Operation {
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
    let a = Args::parse_optional(cx.args, PYTEST_VALUE, PYTEST_OPTIONAL);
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
    let a = Args::parse_optional(cx.args, VITEST_VALUE, VITEST_OPTIONAL);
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
            let a = Args::parse_optional(rest, PLAYWRIGHT_VALUE, PLAYWRIGHT_OPTIONAL);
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
    let value = if sub == "format" {
        RUFF_FORMAT_VALUE
    } else {
        RUFF_CHECK_VALUE
    };
    let a = Args::parse(rest, value);
    match sub {
        "check" => {
            let fix = a.has(&["--fix", "--fix-only"]) && !a.has(&["--no-fix", "--diff"]);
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
    let rest = cx.args.get(1..).unwrap_or_default();
    // Every long option but the few flags takes a value (`--indent-style space`).
    let value: Vec<&str> = rest
        .iter()
        .map(|w| w.text.as_str())
        .filter(|t| t.starts_with("--") && !t.contains('=') && !BIOME_FLAGS.contains(t))
        .collect();
    let a = Args::parse(rest, &value);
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

/// A dry-run flag is on: not `--dry-run=false`, a value known only at runtime, a later
/// `--no-dry-run` or npm's `--dry-run false`.
fn is_dry_run(a: &Args, names: &[&str]) -> bool {
    a.flags
        .iter()
        .rev()
        .find(|(f, _)| f == "--no-dry-run" || names.contains(&f.as_str()))
        .is_some_and(|(f, v)| {
            f != "--no-dry-run"
                && v.as_ref()
                    .is_none_or(|v| !v.dynamic && matches!(v.text.as_str(), "true" | "1"))
        })
        && !a.operands.iter().any(|w| w.dynamic || w.text == "false")
}

/// `--dry-run` on one of the subcommands `subs` (they install or change dependencies):
/// nothing happens, "check what installing `zod` would do".
/// Switches of the JavaScript package managers that stand alone.
const STANDS_ALONE: &[&str] = &[
    "-D",
    "--save-dev",
    "--dev",
    "-d",
    "-g",
    "--global",
    "-E",
    "--save-exact",
    "--exact",
    "-f",
    "--force",
    "-S",
    "--save",
    "--no-save",
    "-O",
    "--save-optional",
    "--optional",
    "--peer",
    "--production",
    "--ignore-scripts",
    "--frozen-lockfile",
    "--legacy-peer-deps",
    "--no-audit",
    "--no-fund",
    "--no-package-lock",
    "--package-lock-only",
    "--prefer-offline",
    "--offline",
    "--no-cache",
    "--verbose",
    "--silent",
    "--quiet",
    "-q",
    "--json",
    "--latest",
    "--trust",
];

/// Whether a dry-run flag in `words` may be the value of the option before it: npm and
/// bun let an option take the next word whatever it looks like
/// (`npm install --prefix --dry-run x` installs, into a folder of that name). Only
/// after a switch known to stand alone is it surely the flag.
fn dry_run_taken(words: &[Word], names: &[&str]) -> bool {
    words.windows(2).any(|w| {
        let flag = w[1].text.split('=').next().unwrap_or_default();
        let before = w[0].text.as_str();
        names.contains(&flag)
            && (w[0].dynamic
                || (before.starts_with('-')
                    && !before.contains('=')
                    && !STANDS_ALONE.contains(&before)
                    && !names.contains(&before)
                    && before != "--no-dry-run"))
    })
}

fn dry_run(cx: &Cx, global: &[&str], value: &[&str], subs: &[&str], o: Operation) -> Operation {
    let Some(i) = subcommand(cx.args, global) else {
        return o;
    };
    if !cx
        .args
        .get(i)
        .is_some_and(|w| subs.contains(&w.text.as_str()))
    {
        return o;
    }
    let (own, _) = after_dashdash(cx.args.get(i + 1..).unwrap_or_default());
    if !is_dry_run(&Args::parse(own, value), &["--dry-run"])
        || (matches!(cx.name, "npm" | "bun") && dry_run_taken(own, &["--dry-run"]))
    {
        return o;
    }
    let (verb, rest) = o.phrase.split_once(' ').unwrap_or((&o.phrase, ""));
    let gerund = format!("{}ing", verb.strip_suffix('e').unwrap_or(verb));
    op(
        Category::Other,
        &format!("check what {gerund} {rest} would do"),
        &format!("{} (dry run)", o.short),
    )
}

/// Publishing, or with a dry-run flag only checking what it would do: nothing is sent
/// then.
fn publish(a: &Args, dry_run: &[&str], what: &str) -> Operation {
    let dry = is_dry_run(a, dry_run);
    if dry {
        op(
            Category::Other,
            &format!("check what publishing {what} would do"),
            "publish (dry run)",
        )
    } else {
        op(Category::Send, &format!("publish {what}"), "publish")
    }
}

// ------------------------------------------------------------------ cargo

fn cargo(cx: &Cx) -> Option<Operation> {
    let i = subcommand(cx.args, CARGO_GLOBAL_VALUE)?;
    let sub = cx.args.get(i)?.text.as_str();
    let (own, program) = after_dashdash(cx.args.get(i + 1..).unwrap_or_default());
    let a = Args::parse_optional(own, CARGO_VALUE, CARGO_OPTIONAL);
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
            // `cargo fmt -- --check`: an option of rustfmt.
            if a.has(&["--check"]) || program.iter().any(|w| w.text == "--check") {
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
        "publish" => publish(&a, &["--dry-run", "-n"], &what()),
        "fetch" | "generate-lockfile" | "metadata" | "search" | "info" | "init" | "new" | "fix"
        | "package" => return cargo_more(cx, sub, own),
        _ => return None,
    })
}

/// Options every cargo subcommand takes (`cargo SUB --help`).
const CARGO_COMMON_VALUE: &[&str] = &["--color", "--config", "-Z", "-m", "--manifest-path"];
const CARGO_COMMON_SWITCHES: &[&str] = &[
    "-v",
    "--verbose",
    "-q",
    "--quiet",
    "--locked",
    "--offline",
    "--frozen",
];

/// Options when all of them are known: the common ones and `values` / `switches` /
/// `optional` (a value only when attached or followed by no option).
fn strict<'a>(
    words: &'a [Word],
    values: &[&str],
    switches: &[&str],
    optional: &[&str],
) -> Option<Args<'a>> {
    let all: Vec<&str> = CARGO_COMMON_VALUE.iter().chain(values).copied().collect();
    let a = Args::parse_optional(words, &all, optional);
    a.flags
        .iter()
        .all(|(f, v)| {
            let f = f.as_str();
            all.contains(&f) && v.is_some()
                || optional.contains(&f)
                || (CARGO_COMMON_SWITCHES.contains(&f) || switches.contains(&f)) && v.is_none()
        })
        .then_some(a)
}

/// The cargo subcommands described with their own option tables.
fn cargo_more(cx: &Cx, sub: &str, own: &[Word]) -> Option<Operation> {
    const BUILD_VALUE: &[&str] = &[
        "--exclude",
        "-F",
        "--features",
        "-j",
        "--jobs",
        "--target-dir",
        "--message-format",
    ];
    const PACKAGES: &[&str] = &["-p", "--package", "--target"];
    let none: &[&str] = &[];
    let (values, switches, optional): (Vec<&str>, Vec<&str>, &[&str]) = match sub {
        "fetch" => (vec![], vec![], &["--target"]),
        "generate-lockfile" => (vec!["--publish-time"], vec!["--ignore-rust-version"], none),
        "metadata" => (
            vec!["--filter-platform", "--format-version", "-F", "--features"],
            vec!["--no-deps", "--all-features", "--no-default-features"],
            none,
        ),
        "search" => (vec!["--limit", "--index", "--registry"], vec![], none),
        "info" => (vec!["--index", "--registry"], vec![], none),
        "init" | "new" => (
            vec!["--vcs", "--edition", "--name", "--registry"],
            vec!["--bin", "--lib"],
            none,
        ),
        "fix" => (
            BUILD_VALUE.iter().copied().chain(["--profile"]).collect(),
            vec![
                "--edition",
                "--edition-idioms",
                "--broken-code",
                "--allow-no-vcs",
                "--allow-dirty",
                "--allow-staged",
                "--workspace",
                "--all",
                "--lib",
                "--bins",
                "--examples",
                "--tests",
                "--benches",
                "--all-targets",
                "--all-features",
                "--no-default-features",
                "--keep-going",
                "-r",
                "--release",
                "--timings",
                "--ignore-rust-version",
            ],
            &[
                "-p",
                "--package",
                "--bin",
                "--example",
                "--test",
                "--bench",
                "--target",
            ],
        ),
        _ => (
            BUILD_VALUE
                .iter()
                .copied()
                .chain(["--index", "--registry"])
                .collect(),
            vec![
                "-l",
                "--list",
                "--no-verify",
                "--no-metadata",
                "--allow-dirty",
                "--exclude-lockfile",
                "--workspace",
                "--all-features",
                "--no-default-features",
                "--keep-going",
            ],
            PACKAGES,
        ),
    };
    let a = strict(own, &values, &switches, optional)?;
    let ops = &a.operands;
    let crates = a.values(&["-p", "--package"]);
    let what = match crates.as_slice() {
        [] if a.has(&["--workspace", "--all"]) => "the workspace".to_string(),
        [] => "the project".to_string(),
        [one] => format!("the crate {}", q(&one.text)),
        many => format!("the crates {}", list(quoted(many))),
    };
    let no_operands = ops.is_empty();
    Some(match sub {
        "fetch" if no_operands => op(Category::Fetch, "download the dependencies", "fetch"),
        "generate-lockfile" if no_operands => {
            op(Category::Edit, "generate Cargo.lock", "generate lock file")
        }
        "metadata" if no_operands => {
            let notes = if a.has(&["--no-deps"]) {
                " (without dependencies)"
            } else {
                ""
            };
            op(
                Category::Print,
                &format!("print the package metadata as JSON{notes}"),
                "metadata",
            )
            .outputs(vec![Target::Stdout])
        }
        "search" if !no_operands => {
            let place = match a.value(&["--registry", "--index"]) {
                Some(r) => format!("the registry {}", r.text),
                None => "crates.io".to_string(),
            };
            op(
                Category::Fetch,
                &format!("search {place} for {}", q(&texts(ops).join(" "))),
                "search crates",
            )
            .outputs(vec![Target::Stdout])
        }
        "info" if ops.len() == 1 => op(
            Category::Fetch,
            &format!("show information about the crate {}", q(&ops[0].text)),
            "crate info",
        )
        .outputs(vec![Target::Stdout]),
        "init" | "new" if ops.len() <= 1 && (sub == "init" || ops.len() == 1) => {
            let kind = if a.has(&["--lib"]) { " (library)" } else { "" };
            match ops.first() {
                Some(dir) if sub == "new" => op(
                    Category::Write,
                    &format!("create the Cargo package {}{kind}", cx.show(dir)),
                    "create package",
                )
                .outputs(vec![cx.target(dir)]),
                Some(dir) => op(
                    Category::Write,
                    &format!("create a Cargo package in {}{kind}", cx.show(dir)),
                    "create package",
                )
                .outputs(vec![cx.target(dir)]),
                None => op(
                    Category::Write,
                    &format!("create a Cargo package in {}{kind}", cx.here()),
                    "create package",
                ),
            }
        }
        "fix" if no_operands => {
            let phrase = if a.has(&["--edition"]) {
                format!("migrate {what} to the next edition")
            } else if a.has(&["--edition-idioms"]) {
                format!("apply the edition idioms to {what}")
            } else {
                format!("apply the compiler's fix suggestions to {what}")
            };
            op(Category::Edit, &phrase, "fix")
        }
        "package" if no_operands => {
            if a.has(&["-l", "--list"]) {
                op(
                    Category::Find,
                    "list the files that would be packaged",
                    "list package files",
                )
                .outputs(vec![Target::Stdout])
            } else {
                op(
                    Category::Archive,
                    &format!("package {what} into a .crate file"),
                    "package",
                )
            }
        }
        _ => return None,
    })
}

// ------------------------------------------------------------------ package managers

fn package_manager(cx: &Cx) -> Option<Operation> {
    let value = package_manager_value(cx.name);
    let found = subcommand(cx.args, value);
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
    // The options of `bun add` / `install` / … differ from bun's own (`-d` is `--dev`).
    let deps_value = if bun { BUN_INSTALL_OPTIONS } else { value };
    Some(match sub {
        "run" | "run-script" => {
            let a = Args::parse(rest, value);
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
            let a = Args::parse(rest, deps_value);
            install_op(cx, &a)
        }
        "uninstall" | "remove" | "rm" | "un" | "r" | "unlink" => {
            let a = Args::parse(rest, deps_value);
            if a.operands.is_empty() {
                return None;
            }
            op(
                Category::Edit,
                &format!("remove {} from the dependencies", list(quoted(&a.operands))),
                "remove dependency",
            )
        }
        // `bun upgrade` upgrades bun itself.
        "upgrade" if bun => op(Category::Fetch, "upgrade bun", "upgrade bun"),
        "update" | "up" | "upgrade" => {
            let a = Args::parse(rest, deps_value);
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
            let a = Args::parse(rest, deps_value);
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
        "publish" if dry_run_taken(rest, &["--dry-run"]) => {
            op(Category::Send, "publish the package", "publish")
        }
        "publish" => publish(&Args::parse(rest, value), &["--dry-run"], "the package"),
        "pack" => op(Category::Archive, "pack the package", "pack"),
        "version" => {
            // yarn 1: `--new-version 1.2.3`, `--major`; npm: `version patch`.
            let a = Args::parse_optional(rest, deps_value, YARN_VERSION_OPTIONAL);
            let bump = a
                .value(&["--new-version"])
                .map(|w| w.text.clone())
                .or_else(|| {
                    [
                        "major",
                        "minor",
                        "patch",
                        "premajor",
                        "preminor",
                        "prepatch",
                        "prerelease",
                    ]
                    .into_iter()
                    .find(|b| a.has(&[&format!("--{b}")]))
                    .map(str::to_string)
                })
                .or_else(|| a.operands.first().map(|w| w.text.clone()));
            match bump {
                Some(v) => op(
                    Category::Edit,
                    &format!("bump the package version ({v})"),
                    "bump version",
                ),
                None => op(Category::Print, "print the package versions", "versions"),
            }
        }
        "init" => {
            let a = Args::parse(rest, deps_value);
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

/// The options with a value of a package manager, for every subcommand described here
/// (`npm help install`, `pnpm help add`, `yarn add --help`, `bun add --help`, …).
fn package_manager_value(name: &str) -> &'static [&'static str] {
    match name {
        "pnpm" => PNPM_OPTIONS,
        "yarn" => YARN_OPTIONS,
        // Before the subcommand and for `bun run`: the options of bun itself.
        "bun" => BUN_VALUE,
        _ => NPM_OPTIONS,
    }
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
    let parse = |value: &[&str]| Args::parse(rest, value);
    Some(match sub {
        "sync" => op(
            Category::Fetch,
            "install the project's dependencies",
            "install dependencies",
        ),
        "add" | "remove" => {
            let a = parse(if sub == "add" {
                UV_ADD_VALUE
            } else {
                UV_REMOVE_VALUE
            });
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
            let a = parse(UV_LOCK_VALUE);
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
        "help" => {
            let topic: Vec<&str> = rest
                .iter()
                .map(|w| w.text.as_str())
                .take_while(|t| !t.starts_with('-'))
                .take(2)
                .collect();
            let what = std::iter::once("uv")
                .chain(topic)
                .collect::<Vec<_>>()
                .join(" ");
            op(
                Category::Print,
                &format!("show the help of {}", q(&what)),
                "help",
            )
            .outputs(vec![Target::Stdout])
        }
        "export" => {
            // Paths are relative to the folder `--directory` moves to.
            if has_directory(cx.args) {
                return None;
            }
            let a = parse(UV_EXPORT_VALUE);
            if !a.operands.is_empty() {
                return None;
            }
            match a.value(&["-o", "--output-file"]) {
                Some(out) => op(
                    Category::Write,
                    &format!("export the locked dependencies to {}", cx.show(out)),
                    "export",
                )
                .outputs(vec![cx.target(out)]),
                None => op(
                    Category::Print,
                    "print the locked dependencies as requirements",
                    "export",
                )
                .outputs(vec![Target::Stdout]),
            }
        }
        "build" => {
            let a = parse(UV_BUILD_VALUE);
            let phrase = match a.value(&["--package"]) {
                Some(p) => format!("build the package {}", q(&p.text)),
                None => "build the package".to_string(),
            };
            op(Category::Other, &phrase, "build")
        }
        "version" => {
            let a = parse(UV_VERSION_VALUE);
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
        "publish" => publish(&parse(UV_PUBLISH_VALUE), &["--dry-run"], "the package"),
        "tree" => op(
            Category::Print,
            "show the dependency tree",
            "dependency tree",
        )
        .outputs(vec![Target::Stdout]),
        "venv" => {
            let a = parse(UV_VENV_VALUE);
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
            let value = match sub {
                "install" => UV_PYTHON_INSTALL_VALUE,
                "find" => UV_PYTHON_FIND_VALUE,
                _ => UV_PYTHON_PIN_VALUE,
            };
            let a = Args::parse(rest.get(1..).unwrap_or_default(), value);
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
            "dir" => op(Category::Print, "print the uv cache folder", "cache dir")
                .outputs(vec![Target::Stdout]),
            "clean" => op(Category::Delete, "clear the uv cache", "clear cache"),
            "prune" => op(Category::Delete, "prune the uv cache", "prune cache"),
            _ => return None,
        },
        "tool" => {
            let sub = rest.first()?.text.as_str();
            let value = match sub {
                "install" => UV_TOOL_INSTALL_VALUE,
                "upgrade" => UV_TOOL_UPGRADE_VALUE,
                _ => UV_TOOL_UNINSTALL_VALUE,
            };
            let a = Args::parse(rest.get(1..).unwrap_or_default(), value);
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
            let a = parse(UV_INIT_VALUE);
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

/// `--directory` anywhere: uv runs in that folder, so paths are relative to it.
fn has_directory(args: &[Word]) -> bool {
    args.iter()
        .any(|w| w.text == "--directory" || w.text.starts_with("--directory="))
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
    let value = match sub {
        "install" => UV_PIP_INSTALL_VALUE,
        "sync" => UV_PIP_SYNC_VALUE,
        "uninstall" => UV_PIP_UNINSTALL_VALUE,
        "compile" => UV_PIP_COMPILE_VALUE,
        "tree" => UV_PIP_TREE_VALUE,
        "check" => UV_PIP_CHECK_VALUE,
        _ => UV_PIP_SHOW_VALUE,
    };
    let a = Args::parse(rest.get(1..).unwrap_or_default(), value);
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
        "check" if a.operands.is_empty() => op(
            Category::Other,
            "check that the installed packages have compatible dependencies",
            "check packages",
        ),
        "tree" if a.operands.is_empty() => {
            let of = match a.values(&["--package"]).as_slice() {
                [] => "the installed packages".to_string(),
                many => list(quoted(many)),
            };
            let notes = if a.has(&["--invert", "--reverse"]) {
                " (inverted)"
            } else {
                ""
            };
            op(
                Category::Print,
                &format!("show the dependency tree of {of}{notes}"),
                "dependency tree",
            )
            .outputs(vec![Target::Stdout])
        }
        "compile" => {
            // Only the options of `uv pip compile --help`: a hidden or unknown one may
            // take a value that would read as a requirements file.
            let known = a.flags.iter().all(|(f, v)| {
                let f = f.as_str();
                UV_PIP_COMPILE_VALUE.contains(&f) && v.is_some()
                    || UV_PIP_COMPILE_SWITCHES.contains(&f) && v.is_none()
            });
            if !known || has_directory(cx.args) || a.operands.is_empty() {
                return None;
            }
            let sources = list(
                a.operands
                    .iter()
                    .map(|w| {
                        if w.text == "-" {
                            "the input".to_string()
                        } else {
                            cx.show(w)
                        }
                    })
                    .collect(),
            );
            let inputs = a
                .operands
                .iter()
                .map(|w| {
                    if w.text == "-" {
                        cx.stdin_target()
                    } else {
                        cx.target(w)
                    }
                })
                .collect();
            let (to, outputs) = match a.value(&["-o", "--output-file"]) {
                Some(out) => (format!(" to {}", cx.show(out)), vec![cx.target(out)]),
                None => (String::new(), vec![Target::Stdout]),
            };
            op(
                Category::Fetch,
                &format!("pin the requirements in {sources}{to}"),
                "compile requirements",
            )
            .inputs(inputs)
            .outputs(outputs)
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
    let i = subcommand(cx.args, DUTY_VALUE);
    // Global options stand before the first task; after it they are the task's.
    let global = cx
        .args
        .get(..i.unwrap_or(cx.args.len()))
        .unwrap_or_default();
    if global.iter().any(|w| w.text == "-l" || w.text == "--list") {
        return Some(
            op(Category::Print, "list the duty tasks", "list tasks").outputs(vec![Target::Stdout]),
        );
    }
    let i = i?;
    let task = cx.args.get(i)?;
    let args = cx.args.get(i + 1..).unwrap_or_default();
    Some(op(
        Category::RunCode,
        &format!("run the duty task {}{}", q(&task.text), with_args(args)),
        &format!("run {}", q(&task.text)),
    ))
}

fn prek(cx: &Cx) -> Option<Operation> {
    // Options before the subcommand (prek: `-c`, `--cd`, `--color`); without a known
    // subcommand prek runs the hooks named (`prek ruff`), pre-commit runs them all.
    let i = subcommand(cx.args, PREK_VALUE);
    let sub = i
        .and_then(|i| cx.args.get(i))
        .map(|w| w.text.as_str())
        .filter(|s| PREK_COMMANDS.contains(s));
    let (sub, rest) = match (sub, i) {
        (Some(s), Some(i)) => (s, cx.args.get(i + 1..).unwrap_or_default()),
        _ => ("run", cx.args),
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
        "autoupdate" | "auto-update" | "update" => {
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
    "--cov-report",
    "--cov-config",
    "--cov-fail-under",
    "--timeout",
    "--reruns",
    "--reruns-delay",
    "--asyncio-mode",
];

/// argparse `nargs='?'`: a value only when the next word is no option (`--cov`, `--cov src`).
const PYTEST_OPTIONAL: &[&str] = &["--cov", "--debug", "--cache-show"];

/// `vitest --help` (vitest 4): `<value>`.
const VITEST_VALUE: &[&str] = &[
    "-r",
    "--root",
    "-c",
    "--config",
    "-t",
    "--testNamePattern",
    "--dir",
    "--reporter",
    "--outputFile",
    "--mode",
    "--browser",
    "--pool",
    "--execArgv",
    "--vmMemoryLimit",
    "--maxWorkers",
    "--environment",
    "--shard",
    "--sequence",
    "--testTimeout",
    "--hookTimeout",
    "--retry",
    "--repeats",
    "--diff",
    "--exclude",
    "-p",
    "--project",
    "--slowTestThreshold",
    "--teardownTimeout",
    "--maxConcurrency",
    "--fsModuleCachePath",
    "--attachmentsDir",
    "--configLoader",
    "--tagsFilter",
    "--experimental",
];

/// `vitest --help`: `[value]`.
const VITEST_OPTIONAL: &[&str] = &[
    "-u",
    "--update",
    "--api",
    "--silent",
    "--changed",
    "--inspect",
    "--inspectBrk",
    "--bail",
    "--mergeReports",
    "--listTags",
];

/// `jest --help` (jest 30): the options that are no `[boolean]`.
const JEST_VALUE: &[&str] = &[
    "--cacheDirectory",
    "--changedSince",
    "--collectCoverageFrom",
    "-c",
    "--config",
    "--coverageDirectory",
    "--coveragePathIgnorePatterns",
    "--coverageProvider",
    "--coverageReporters",
    "--coverageThreshold",
    "--filter",
    "--globalSetup",
    "--globalTeardown",
    "--globals",
    "--haste",
    "--ignoreProjects",
    "--maxConcurrency",
    "-w",
    "--maxWorkers",
    "--moduleDirectories",
    "--moduleFileExtensions",
    "--moduleNameMapper",
    "--modulePathIgnorePatterns",
    "--modulePaths",
    "--notifyMode",
    "--openHandlesTimeout",
    "--outputFile",
    "--preset",
    "--prettierPath",
    "--projects",
    "--reporters",
    "--resolver",
    "--rootDir",
    "--roots",
    "--runner",
    "--seed",
    "--selectProjects",
    "--setupFiles",
    "--setupFilesAfterEnv",
    "--shard",
    "--snapshotSerializers",
    "--testEnvironment",
    "--testEnvironmentOptions",
    "--testFailureExitCode",
    "--testMatch",
    "-t",
    "--testNamePattern",
    "--testPathIgnorePatterns",
    "--testPathPatterns",
    "--testRegex",
    "--testResultsProcessor",
    "--testRunner",
    "--testSequencer",
    "--testTimeout",
    "--transform",
    "--transformIgnorePatterns",
    "--unmockedModulePathPatterns",
    "--watchPathIgnorePatterns",
    "--workerGracefulExitTimeout",
];

/// `bun test --help` (bun 1.4); `--bail`, `--changed` and `--parallel` take their value only
/// attached.
const BUN_TEST_VALUE: &[&str] = &[
    "-t",
    "--test-name-pattern",
    "--timeout",
    "--rerun-each",
    "--retry",
    "--seed",
    "--coverage-reporter",
    "--coverage-dir",
    "--reporter",
    "--reporter-outfile",
    "--max-concurrency",
    "--path-ignore-patterns",
    "--parallel-delay",
    "--shard",
    "--timings",
    "-r",
    "--preload",
    "--env-file",
    "--cwd",
];

/// `playwright test --help`: `<value>`.
const PLAYWRIGHT_VALUE: &[&str] = &[
    "--add-reporter",
    "--browser",
    "-c",
    "--config",
    "-g",
    "--grep",
    "-G",
    "--grep-invert",
    "--global-timeout",
    "-j",
    "--workers",
    "--last-failed-file",
    "--max-failures",
    "--output",
    "--project",
    "--repeat-each",
    "--reporter",
    "--retries",
    "--run-agents",
    "--shard",
    "--test-list",
    "--test-list-invert",
    "--timeout",
    "--trace",
    "--tsconfig",
    "--ui-host",
    "--ui-port",
    "--update-source-method",
];

/// `playwright test --help`: `[value]`.
const PLAYWRIGHT_OPTIONAL: &[&str] = &[
    "--debug",
    "--only-changed",
    "--shuffle",
    "-u",
    "--update-snapshots",
];

/// `ruff check --help` (ruff 0.14).
const RUFF_CHECK_VALUE: &[&str] = &[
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
];

/// `ruff format --help`.
const RUFF_FORMAT_VALUE: &[&str] = &[
    "--extension",
    "--target-version",
    "--output-format",
    "--cache-dir",
    "--stdin-filename",
    "--exclude",
    "--extend-exclude",
    "--line-length",
    "--range",
    "--config",
    "--color",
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

/// `mypy --help` (mypy 1.19).
const MYPY_VALUE: &[&str] = &[
    "--enable-incomplete-feature",
    "-O",
    "--output",
    "--config-file",
    "--python-version",
    "--follow-imports",
    "--python-executable",
    "--platform",
    "--always-true",
    "--always-false",
    "--untyped-calls-exclude",
    "--deprecated-calls-exclude",
    "--disable-error-code",
    "--enable-error-code",
    "--cache-dir",
    "--custom-typing-module",
    "--custom-typeshed-dir",
    "--shadow-file",
    "-n",
    "--num-workers",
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
    "--junit-format",
    "--find-occurrences",
    "--exclude",
    "-m",
    "--module",
    "-p",
    "--package",
    "-c",
    "--command",
];

/// `pyright --help`, `basedpyright --help` (`--threads` takes an optional value).
const PYRIGHT_VALUE: &[&str] = &[
    "-p",
    "--project",
    "-t",
    "--typeshedpath",
    "-v",
    "--venvpath",
    "--createstub",
    "--level",
    "--pythonplatform",
    "--pythonpath",
    "--pythonversion",
    "--verifytypes",
    "--gitlabcodequality",
    "--baselinefile",
];

/// `tsc --help --all` (TypeScript 7): the options that are no boolean.
const TSC_VALUE: &[&str] = &[
    "--checkers",
    "--locale",
    "--pprofDir",
    "-p",
    "--project",
    "--baseUrl",
    "--customConditions",
    "-m",
    "--module",
    "--moduleResolution",
    "--moduleSuffixes",
    "--rootDir",
    "--rootDirs",
    "--typeRoots",
    "--types",
    "--maxNodeModuleJsDepth",
    "--tsBuildInfoFile",
    "--declarationDir",
    "--mapRoot",
    "--newLine",
    "--outDir",
    "--outFile",
    "--sourceRoot",
    "--generateCpuProfile",
    "--generateTrace",
    "--jsx",
    "--jsxFactory",
    "--jsxFragmentFactory",
    "--jsxImportSource",
    "--lib",
    "--moduleDetection",
    "--reactNamespace",
    "-t",
    "--target",
    "--watchInterval",
    "--watchFile",
    "--watchDirectory",
    "--fallbackPolling",
    "--excludeDirectories",
    "--excludeFiles",
    "--builders",
];

/// `oxlint --help`.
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
    "--debug",
    "--report-unused-disable-directives-severity",
];

/// `oxfmt --help`.
const OXFMT_VALUE: &[&str] = &[
    "--migrate",
    "--stdin-filepath",
    "-c",
    "--config",
    "--ignore-path",
    "--threads",
];

/// `eslint --help` (eslint 9).
const ESLINT_VALUE: &[&str] = &[
    "-c",
    "--config",
    "--parser",
    "--parser-options",
    "--rule",
    "--fix-type",
    "--stdin-filename",
    "--max-warnings",
    "-o",
    "--output-file",
    "-f",
    "--format",
    "--report-unused-disable-directives-severity",
    "--report-unused-inline-configs",
    "--cache-file",
    "--cache-location",
    "--cache-strategy",
    "--suppressions-location",
    "--print-config",
    "--concurrency",
    "--ext",
    "--global",
    "--plugin",
    "--ignore-pattern",
    "--flag",
];

/// `prettier --help` (prettier 3).
const PRETTIER_VALUE: &[&str] = &[
    "--arrow-parens",
    "--embedded-language-formatting",
    "--end-of-line",
    "--experimental-operator-position",
    "--html-whitespace-sensitivity",
    "--object-wrap",
    "--parser",
    "--print-width",
    "--prose-wrap",
    "--quote-props",
    "--tab-width",
    "--trailing-comma",
    "--config",
    "--config-precedence",
    "--find-config-path",
    "--ignore-path",
    "--plugin",
    "--cursor-offset",
    "--range-end",
    "--range-start",
    "--cache-location",
    "--cache-strategy",
    "--file-info",
    "--log-level",
    "--stdin-filepath",
];

/// The long options of `biome check` / `lint` / `format` without a value (`biome check
/// --help`, biome 2); every other long option takes one (`--indent-style space`).
const BIOME_FLAGS: &[&str] = &[
    "--use-server",
    "--verbose",
    "--skip-parse-errors",
    "--no-errors-on-unmatched",
    "--error-on-warnings",
    "--write",
    "--unsafe",
    "--fix",
    "--apply",
    "--apply-unsafe",
    "--profile-rules",
    "--profile-type-inference",
    "--staged",
    "--changed",
    "--watch",
    "--help",
    "--version",
    "--suppress",
];

/// Global options of cargo before the subcommand.
const CARGO_GLOBAL_VALUE: &[&str] = &["-C", "--config", "-Z", "--color", "--explain"];

/// `cargo build|test|run|add|install --help`: `<value>`.
/// `uv export --help`: `<value>` (uv 0.13).
const UV_EXPORT_VALUE: &[&str] = &[
    "--format",
    "--package",
    "--prune",
    "--extra",
    "--no-extra",
    "--group",
    "--no-group",
    "--only-group",
    "--no-editable-package",
    "-o",
    "--output-file",
    "--no-emit-package",
    "--script",
    "--index",
    "--default-index",
    "-i",
    "--index-url",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--index-strategy",
    "--keyring-provider",
    "-P",
    "--upgrade-package",
    "--upgrade-group",
    "--resolution",
    "--prerelease",
    "--prerelease-package",
    "--fork-strategy",
    "--exclude-newer",
    "--exclude-newer-package",
    "--no-sources-package",
    "-C",
    "--config-setting",
    "--config-settings-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-binary-package",
    "--link-mode",
    "--cache-dir",
    "--refresh-package",
    "-p",
    "--python",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

/// `uv pip compile --help`: `<value>` (uv 0.13).
const UV_PIP_COMPILE_VALUE: &[&str] = &[
    "-c",
    "--constraints",
    "--overrides",
    "--excludes",
    "-b",
    "--build-constraints",
    "--extra",
    "--group",
    "--cert",
    "-o",
    "--output-file",
    "--format",
    "--annotation-style",
    "--custom-compile-command",
    "--no-binary",
    "--only-binary",
    "--python-platform",
    "--no-emit-package",
    "--torch-backend",
    "--index",
    "--default-index",
    "-i",
    "--index-url",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--index-strategy",
    "--keyring-provider",
    "-P",
    "--upgrade-package",
    "--upgrade-group",
    "--resolution",
    "--prerelease",
    "--prerelease-package",
    "--fork-strategy",
    "--exclude-newer",
    "--exclude-newer-package",
    "--no-sources-package",
    "-C",
    "--config-setting",
    "--config-settings-package",
    "--no-build-isolation-package",
    "--link-mode",
    "--cache-dir",
    "--refresh-package",
    "-p",
    "--python",
    "--python-version",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

/// `uv pip compile --help`: the switches (uv 0.13).
const UV_PIP_COMPILE_SWITCHES: &[&str] = &[
    "--require-build-hashes",
    "--all-extras",
    "--no-deps",
    "--no-strip-extras",
    "--no-strip-markers",
    "--no-annotate",
    "--no-header",
    "--system",
    "--generate-hashes",
    "--no-build",
    "--universal",
    "--emit-index-url",
    "--emit-find-links",
    "--emit-build-options",
    "--emit-index-annotation",
    "--no-index",
    "-U",
    "--upgrade",
    "--no-sources",
    "--no-build-isolation",
    "-n",
    "--no-cache",
    "--refresh",
    "--managed-python",
    "--no-managed-python",
    "--no-python-downloads",
    "-q",
    "--quiet",
    "-v",
    "--verbose",
    "--system-certs",
    "--offline",
    "--no-progress",
    "--no-config",
];

/// `uv pip tree --help`: `<value>` (uv 0.13).
const UV_PIP_TREE_VALUE: &[&str] = &[
    "-d",
    "--depth",
    "--prune",
    "--package",
    "--cert",
    "--index",
    "--default-index",
    "-i",
    "--index-url",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--index-strategy",
    "--keyring-provider",
    "--exclude-newer",
    "--exclude-newer-package",
    "-p",
    "--python",
    "--cache-dir",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

/// `uv pip check --help`: `<value>` (uv 0.13).
const UV_PIP_CHECK_VALUE: &[&str] = &[
    "--python-version",
    "--python-platform",
    "--cert",
    "-p",
    "--python",
    "--cache-dir",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

const CARGO_VALUE: &[&str] = &[
    "-F",
    "--features",
    "--exclude",
    "--target-dir",
    "--artifact-dir",
    "--manifest-path",
    "--lockfile-path",
    "-j",
    "--jobs",
    "--profile",
    "--message-format",
    "--color",
    "--config",
    "-Z",
    "--registry",
    "--token",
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
    "--base",
];

/// `cargo build|test|run --help`: `[<value>]` (`cargo run --bin` lists the binaries).
const CARGO_OPTIONAL: &[&str] = &[
    "-p",
    "--package",
    "--bin",
    "--example",
    "--test",
    "--bench",
    "--target",
];

/// npm (`npm help install`, `run`, `version`, `view`) and its config options with a value.
const NPM_OPTIONS: &[&str] = &[
    "-w",
    "--workspace",
    "--prefix",
    "-C",
    "--registry",
    "--cache",
    "--userconfig",
    "--loglevel",
    "--omit",
    "--include",
    "--install-strategy",
    "--before",
    "--cpu",
    "--os",
    "--libc",
    "--script-shell",
    "--preid",
    "-m",
    "--message",
    "--tag",
    "--access",
    "--otp",
    "--save-prefix",
];

/// pnpm 10 (`pnpm help add`, `install`, `remove`, `update`, `run`); `-w` is
/// `--workspace-root`, no value.
const PNPM_OPTIONS: &[&str] = &[
    "-C",
    "--dir",
    "-F",
    "--filter",
    "--filter-prod",
    "--loglevel",
    "--reporter",
    "--workspace-concurrency",
    "--changed-files-ignore-pattern",
    "--test-pattern",
    "--store-dir",
    "--virtual-store-dir",
    "--lockfile-dir",
    "--modules-dir",
    "--child-concurrency",
    "--network-concurrency",
    "--hoist-pattern",
    "--public-hoist-pattern",
    "--depth",
    "--save-catalog-name",
    "--resume-from",
    "--registry",
    "--allow-build",
    "--package",
];

/// yarn 1 (`yarn add --help`, `yarn run --help`) and yarn 2+ `dlx -p`.
const YARN_OPTIONS: &[&str] = &[
    "--cwd",
    "--use-yarnrc",
    "--link-folder",
    "--global-folder",
    "--modules-folder",
    "--preferred-cache-folder",
    "--cache-folder",
    "--mutex",
    "--proxy",
    "--https-proxy",
    "--registry",
    "--network-concurrency",
    "--network-timeout",
    "--otp",
    "-p",
    "--package",
];

/// `yarn version --help`: `[value]`.
const YARN_VERSION_OPTIONAL: &[&str] = &["--new-version", "--preid", "--message"];

/// `bun add|install|remove|update --help` (bun 1.4); `-c` / `--config` takes its value
/// only attached.
const BUN_INSTALL_OPTIONS: &[&str] = &[
    "--ca",
    "--cafile",
    "--cache-dir",
    "--cwd",
    "--env-file",
    "--backend",
    "--registry",
    "--concurrent-scripts",
    "--network-concurrency",
    "--omit",
    "--linker",
    "--minimum-release-age",
    "--minimum-release-age-excludes",
    "--cpu",
    "--os",
    "--libc",
    "-F",
    "--filter",
    "--catalog",
    "--depth",
];

/// `bun build --help` (bun 1.4); `--sourcemap` and `--metafile` take their value only
/// attached.
const BUN_BUILD_VALUE: &[&str] = &[
    "--compile-exec-argv",
    "--bytecode-order",
    "--compile-jit-policy",
    "--compile-executable-path",
    "--asset",
    "--bytecode-depth",
    "--target",
    "--outdir",
    "--outfile",
    "--banner",
    "--footer",
    "--format",
    "--root",
    "--min-chunk-size",
    "--public-path",
    "-e",
    "--external",
    "--allow-unresolved",
    "--packages",
    "--entry-naming",
    "--chunk-naming",
    "--asset-naming",
    "--conditions",
    "--env",
    "--windows-icon",
    "--windows-title",
    "--windows-publisher",
    "--windows-version",
    "--windows-description",
    "--windows-copyright",
];

/// duty's global options with a value (`duty --help`).
const DUTY_VALUE: &[&str] = &[
    "-d",
    "--duties-file",
    "-c",
    "--capture",
    "-f",
    "--fmt",
    "--format",
];

/// `prek --help`, `prek run --help`, `pre-commit run --help` (`--files` takes several).
const PREK_VALUE: &[&str] = &[
    "--skip",
    "--stage",
    "--group",
    "--require-group",
    "--no-group",
    "--files0-from",
    "--glob",
    "-d",
    "--directory",
    "-s",
    "--from-ref",
    "--source",
    "-o",
    "--to-ref",
    "--origin",
    "--hide-status",
    "-c",
    "--config",
    "-C",
    "--cd",
    "--color",
    "--log-file",
    "--hook-stage",
    "--remote-branch",
    "--local-branch",
    "--pre-rebase-upstream",
    "--pre-rebase-branch",
    "--commit-msg-filename",
    "--prepare-commit-message-source",
    "--commit-object-name",
    "--remote-name",
    "--remote-url",
    "--checkout-type",
    "--is-squash-merge",
    "--rewrite-command",
];

/// The subcommands of prek and pre-commit.
const PREK_COMMANDS: &[&str] = &[
    "run",
    "install",
    "uninstall",
    "autoupdate",
    "auto-update",
    "update",
    "list",
    "init",
    "prepare-hooks",
    "install-hooks",
    "exec",
    "validate-config",
    "validate-manifest",
    "cache",
    "clean",
    "gc",
    "try-repo",
    "util",
    "self",
    "migrate-config",
    "sample-config",
    "hook-impl",
    "init-templatedir",
    "help",
];

/// `uv add --help` (uv 0.13).
const UV_ADD_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--bounds",
    "--branch",
    "-c",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraints",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "--group",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "-m",
    "--marker",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-install-package",
    "--no-sources-package",
    "--optional",
    "-p",
    "-P",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "-r",
    "--refresh-package",
    "--reinstall-package",
    "--requirements",
    "--resolution",
    "--rev",
    "--script",
    "--tag",
    "--upgrade-group",
    "--upgrade-package",
];
/// `uv remove --help` (uv 0.13).
/// `uv publish --help`: the options that take a value.
const UV_PUBLISH_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--check-url",
    "--color",
    "--config-file",
    "--directory",
    "--index",
    "--keyring-provider",
    "-p",
    "--password",
    "--project",
    "--publish-url",
    "-t",
    "--token",
    "--trusted-publishing",
    "-u",
    "--username",
];

const UV_REMOVE_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "--group",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "--optional",
    "-p",
    "-P",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--refresh-package",
    "--reinstall-package",
    "--resolution",
    "--script",
    "--upgrade-group",
    "--upgrade-package",
];
/// `uv lock --help` (uv 0.13).
const UV_LOCK_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "-p",
    "-P",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--refresh-package",
    "--resolution",
    "--script",
    "--upgrade-group",
    "--upgrade-package",
];
/// `uv pip install --help` (uv 0.13).
const UV_PIP_INSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-b",
    "--build-constraints",
    "-c",
    "-C",
    "--cache-dir",
    "--cert",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraints",
    "--default-index",
    "--directory",
    "-e",
    "--editable",
    "--exclude-newer",
    "--exclude-newer-package",
    "--excludes",
    "--extra",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "--group",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary",
    "--no-build-isolation-package",
    "--no-editable-package",
    "--no-sources-package",
    "--only-binary",
    "--output-format",
    "--overrides",
    "-p",
    "-P",
    "--prefix",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--python-platform",
    "--python-version",
    "-r",
    "--refresh-package",
    "--reinstall-package",
    "--requirements",
    "--resolution",
    "-t",
    "--target",
    "--torch-backend",
    "--upgrade-group",
    "--upgrade-package",
];
/// `uv pip sync --help` (uv 0.13).
const UV_PIP_SYNC_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-b",
    "--build-constraints",
    "-c",
    "-C",
    "--cache-dir",
    "--cert",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraints",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--group",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary",
    "--no-sources-package",
    "--only-binary",
    "--output-format",
    "-p",
    "--prefix",
    "--project",
    "--python",
    "--python-platform",
    "--python-version",
    "--refresh-package",
    "--reinstall-package",
    "-t",
    "--target",
    "--torch-backend",
];
/// `uv pip uninstall --help` (uv 0.13).
const UV_PIP_UNINSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--cert",
    "--color",
    "--config-file",
    "--directory",
    "--keyring-provider",
    "-p",
    "--prefix",
    "--project",
    "--python",
    "-r",
    "--requirements",
    "-t",
    "--target",
];
/// `uv pip show --help` (uv 0.13).
const UV_PIP_SHOW_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--cert",
    "--color",
    "--config-file",
    "--directory",
    "-p",
    "--prefix",
    "--project",
    "--python",
    "-t",
    "--target",
];
/// `uv build --help` (uv 0.13).
const UV_BUILD_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-b",
    "--build-constraints",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "-o",
    "--out-dir",
    "-p",
    "-P",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--refresh-package",
    "--resolution",
    "--upgrade-group",
    "--upgrade-package",
];
/// `uv version --help` (uv 0.13).
const UV_VERSION_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--bump",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "--output-format",
    "-p",
    "-P",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--refresh-package",
    "--reinstall-package",
    "--resolution",
    "--upgrade-group",
    "--upgrade-package",
];
/// `uv venv --help` (uv 0.13).
const UV_VENV_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "-p",
    "--project",
    "--prompt",
    "--python",
    "--refresh-package",
];
/// `uv python install --help` (uv 0.13).
const UV_PYTHON_INSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--graalpy-mirror",
    "-i",
    "--install-dir",
    "--mirror",
    "--project",
    "--pyodide-mirror",
    "--pypy-mirror",
    "--python-downloads-json-url",
];
/// `uv python find --help` (uv 0.13).
const UV_PYTHON_FIND_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--project",
    "--python-downloads-json-url",
    "--script",
];
/// `uv python pin --help` (uv 0.13).
const UV_PYTHON_PIN_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--project",
    "--python-downloads-json-url",
];
/// `uv tool install --help` (uv 0.13).
const UV_TOOL_INSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-b",
    "--build-constraints",
    "-c",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraints",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--excludes",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "--overrides",
    "-p",
    "-P",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--python-platform",
    "--refresh-package",
    "--reinstall-package",
    "--resolution",
    "--torch-backend",
    "--upgrade-group",
    "--upgrade-package",
    "-w",
    "--with",
    "--with-editable",
    "--with-executables-from",
    "--with-requirements",
];
/// `uv tool upgrade --help` (uv 0.13).
const UV_TOOL_UPGRADE_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-setting-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "-p",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--python-platform",
    "--reinstall-package",
    "--resolution",
];
/// `uv tool uninstall --help` (uv 0.13).
const UV_TOOL_UNINSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--project",
];
/// `uv init --help` (uv 0.13).
const UV_INIT_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--author-from",
    "--build-backend",
    "--cache-dir",
    "--color",
    "--config-file",
    "--description",
    "--directory",
    "--name",
    "-p",
    "--project",
    "--python",
    "--vcs",
];
