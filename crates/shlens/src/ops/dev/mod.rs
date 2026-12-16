//! Dev tools: test runners (pytest, vitest, cargo test), linters and formatters (ruff,
//! oxlint, eslint, prettier, biome, rustfmt), type checkers (ty, mypy, pyright, tsc), build
//! tools (cargo) and package managers (uv, npm, pnpm, yarn, bun), and task runners (duty,
//! prek). Usually behind a runner (`uv run pytest`, `bunx oxlint`), which the parser
//! unwraps.

mod js;
mod python;
mod rust;

use super::{Args, Cx, OpExt, list, misc, op, q};
use crate::ir::{Category, Operation, Target, Word};
use crate::runner::{BUN_VALUE, UV_GLOBAL_VALUE};

use js::*;
use python::*;
use rust::*;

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
