//! Dev tools: test runners (pytest, vitest, cargo test), linters and formatters (ruff,
//! oxlint, eslint, prettier, biome, rustfmt), type checkers (ty, mypy, pyright, tsc), build
//! tools (cargo) and package managers (uv, npm, pnpm, yarn, bun), and task runners (duty,
//! prek). Usually behind a runner (`uv run pytest`, `bunx oxlint`), which the parser
//! unwraps. The Python tools (`python.rs`, `uv.rs`, `pytools.rs`) read their options
//! with their own tables (`pyopts.rs`) and answer help and version themselves.

mod cargo_plugins;
mod cargo_plugins_src;
mod deno;
mod js;
mod jsargs;
mod jstools;
mod make;
mod mbx;
mod node;
mod pm;
mod pyapps;
mod pycheck;
mod pyenv;
mod pyopts;
mod pytasks;
mod python;
mod pytools;
mod rust;
mod rust_extra;
mod rust_tools;
mod rustup;
mod uv;

use super::{Args, Cx, OpExt, list, misc, op, q};
use crate::ir::{Category, Operation, Target, Word};

use deno::*;
use js::*;
use jstools::*;
use node::*;
use pm::*;

pub(super) use python::python_module;

/// Whether `bun ARGS` runs one of bun's commands rather than a file.
pub(super) fn bun_runs_command(args: &[Word]) -> bool {
    bun_command(args)
}

/// Whether node's or bun's options before the script are known and agree with where
/// `misc` takes the script to be.
pub(super) fn js_runtime_ok(name: &str, args: &[Word]) -> bool {
    runtime_args_ok(name, args)
}

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    // The Rust tools and the task runners read their help and version flags with their
    // options.
    if let Some(o) = rust::describe(cx).or_else(|| make::describe(cx)) {
        return o;
    }
    if python::is_tool(cx.name) {
        return python::describe(cx);
    }
    if !is_tool(cx.name) {
        return None;
    }
    // The JavaScript tools read a help flag with their own tables (`-h false`, `--help
    // --no-help`); here only one alone.
    let help = if cx.name == "cargo" {
        help(cx)
    } else {
        lone_help(cx)
    };
    if let Some(help) = help {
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
        "vitest" => vitest(cx),
        "jest" => jest(cx),
        "playwright" => playwright(cx),
        "oxlint" => oxlint(cx),
        "eslint" => eslint(cx),
        "oxfmt" => oxfmt(cx),
        "prettier" => prettier(cx),
        "biome" => biome(cx),
        "tsc" | "tsgo" | "vue-tsc" => tsc(cx),
        "npm" => npm(cx),
        "pnpm" => pnpm(cx),
        "yarn" => yarn(cx),
        "bun" => bun(cx),
        "corepack" => corepack(cx),
        "deno" => deno(cx),
        "node" => node(cx),
        "vite" => vite(cx),
        "tsup" | "tsdown" => bundler(cx),
        "turbo" => turbo(cx),
        "drizzle-kit" => drizzle(cx),
        "changeset" => changeset(cx),
        "wrangler" => wrangler(cx),
        "next" => next(cx),
        _ => None,
    }
}

/// The tools described here (for `--version`).
fn is_tool(name: &str) -> bool {
    matches!(
        name,
        "vitest"
            | "jest"
            | "playwright"
            | "oxlint"
            | "eslint"
            | "oxfmt"
            | "prettier"
            | "biome"
            | "tsc"
            | "tsgo"
            | "vue-tsc"
            | "npm"
            | "pnpm"
            | "yarn"
            | "bun"
            | "corepack"
            | "deno"
            | "node"
            | "vite"
            | "tsup"
            | "tsdown"
            | "turbo"
            | "drizzle-kit"
            | "changeset"
            | "wrangler"
            | "next"
    )
}

/// `cargo --help`, `cargo clean -h`: a help request before `--` (after it, the words are
/// the program's).
fn help(cx: &Cx) -> Option<Operation> {
    let (words, _) = after_dashdash(cx.args);
    if !words
        .iter()
        .any(|w| matches!(w.text.as_str(), "--help" | "-h" | "-?"))
    {
        return None;
    }
    // The subcommand it is about: `cargo clean`.
    let depth = 1;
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

/// Target representing the current folder (`.`).
pub(super) fn here_target(cx: &Cx) -> Target {
    cx.target(&Word {
        text: ".".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    })
}

/// The paths a tool works on as targets (`xargs`: each input; no paths: the current
/// folder).
fn paths(cx: &Cx, operands: &[&Word]) -> Vec<Target> {
    if operands.is_empty() {
        if cx.io.args_from_stdin {
            return vec![Target::Stdin];
        }
        return vec![here_target(cx)];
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
    let inputs = if operands.is_empty() && project.is_some() {
        Vec::new()
    } else {
        paths(cx, operands)
    };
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
    .inputs(inputs)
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
