//! cargo and its built-in subcommands (cargo 1.100.1). Every subcommand reads its options
//! from a table made from `cargo SUB --help`, with the hidden options found by trying
//! names on the binary; cargo reads them with clap ([`clap`]): exact long names, options
//! after operands, a `[<VALUE>]` option (`-p`, `--bin`, `--target`) takes the next word
//! only when it is no option. An option not in the table, a subcommand cargo doesn't
//! have built in and a plugin without a table ([`super::cargo_plugins`]) leave the
//! command unknown. `--config` can set aliases, runners and compiler wrappers: unknown
//! too.

use super::*;
use crate::ops::may_split;
use crate::ops::modern::{Parsed, clap, clap_with, first_operand};

use crate::ops::system::{help_op, version_op};
use crate::path;

/// The Rust tools: `None` for another name, else what their handler says.
pub(super) fn describe(cx: &Cx) -> Option<Option<Operation>> {
    Some(match cx.name {
        "cargo" => cargo(cx),
        "mbx" => super::mbx::mbx(cx),
        "rustup" => super::rustup::rustup(cx),
        "rustc" => super::rustup::rustc(cx),
        "wasm-bindgen" => super::rust_tools::wasm_bindgen(cx),
        "wasm-opt" => super::rust_tools::wasm_opt(cx),
        "mdbook" => super::rust_tools::mdbook(cx),
        "tspin" => super::rust_tools::tspin(cx),
        "bacon" => super::cargo_plugins_src::bacon(cx),
        "rustdoc"
        | "flamegraph"
        | "wasm-pack"
        | "cross"
        | "cargo-semver-checks"
        | "cargo-msrv"
        | "cargo-bloat"
        | "cargo-release"
        | "cargo-mutants"
        | "cargo-flamegraph" => super::rust_extra::describe(cx),
        _ => return None,
    })
}

fn cargo(cx: &Cx) -> Option<Operation> {
    // `cargo +nightly build`: the toolchain rustup's proxy runs.
    let args = match cx.args.first() {
        Some(w) if w.text.starts_with('+') => cx.args.get(1..)?,
        _ => cx.args,
    };
    let i = first_operand(args, CARGO_GLOBAL)?;
    let global = clap(args.get(..i)?, CARGO_GLOBAL)?;
    for (f, _) in &global.flags {
        match *f {
            "--help" => return Some(help_op("cargo")),
            "--version" => return Some(version_op("cargo")),
            _ => {}
        }
    }
    if !known_effects(&global) {
        return None;
    }
    if let Some(code) = global.value("--explain") {
        return Some(printed(format!(
            "explain the compiler error {}",
            q(&code.text)
        )));
    }
    if global.has(&["--list"]) {
        return Some(printed("list the installed cargo commands".into()));
    }
    let sub = args.get(i)?;
    if sub.dynamic || may_split(sub) {
        return None;
    }
    let own = args.get(i + 1..).unwrap_or_default();
    let Some(dir) = global.value("-C") else {
        return command(&Cx { args: own, ..*cx }, &sub.text);
    };
    if dir.dynamic || dir.text.is_empty() {
        return None;
    }
    // `cargo -C DIR`: paths resolve there.
    let moved = in_dir(cx.cmd, path::join(cx.cmd.cwd.as_deref(), &dir.text));
    let inner = Cx {
        cmd: &moved,
        args: own,
        ..*cx
    };
    let mut o = command(&inner, &sub.text)?;
    if o.short != "help" {
        o.phrase = format!("{}, in {}", o.phrase, dir.text);
    }
    Some(o)
}

/// A subcommand's words read with its `table`; `None` also for `--config` (it can set
/// runners, compiler wrappers and aliases).
pub(super) fn parse<'a>(words: &'a [Word], table: &'static str) -> Option<Parsed<'a>> {
    clap(words, table).filter(known_effects)
}

/// [`parse`] for a subcommand whose first operand ends the options (`cargo run`).
pub(super) fn parse_trailing<'a>(words: &'a [Word], table: &'static str) -> Option<Parsed<'a>> {
    clap_with(words, table, true).filter(known_effects)
}

/// No `--config` (it can set runners, compiler wrappers and aliases), and only the
/// unstable `-Z` flags whose effect is known.
fn known_effects(a: &Parsed) -> bool {
    !a.has(&["--config"])
        && a.values("-Z").iter().all(|z| {
            let name = z.text.split_once('=').map_or(z.text.as_str(), |(n, _)| n);
            !z.dynamic && UNSTABLE_KNOWN.contains(&name)
        })
}

/// cargo's `-Z` flags whose effect is known (`cargo -Z help`): how it builds and
/// resolves. Others (`script`, `gc`, `sbom`, …) leave the command unknown.
const UNSTABLE_KNOWN: &[&str] = &[
    "build-std",
    "build-std-features",
    "unstable-options",
    "minimal-versions",
    "direct-minimal-versions",
    "avoid-dev-deps",
    "no-index-update",
    "panic-abort-tests",
    "public-dependency",
    "msrv-policy",
    "checksum-freshness",
    "trim-paths",
];

/// A built-in subcommand (or its alias), else a plugin.
pub(super) fn cargo_subcommand(cx: &Cx, sub: &str) -> Option<Operation> {
    command(cx, sub)
}

/// A built-in subcommand (or its alias), else a plugin.
fn command(cx: &Cx, sub: &str) -> Option<Operation> {
    let sub = match sub {
        "b" => "build",
        "c" => "check",
        "d" => "doc",
        "r" => "run",
        "t" => "test",
        "rm" => "remove",
        s => s,
    };
    match sub {
        "build" | "check" | "doc" | "rustc" | "rustdoc" => compile(cx, sub),
        "test" | "bench" => test(cx, sub),
        "run" => run(cx),
        "clippy" => clippy(cx),
        "fmt" => fmt(cx),
        "add" | "remove" => dependency(cx, sub),
        "update" => update(cx),
        "install" | "uninstall" => install(cx, sub),
        "clean" => clean(cx),
        "publish" | "package" | "vendor" | "fetch" | "fix" | "generate-lockfile" => {
            project(cx, sub)
        }
        "login" | "logout" | "owner" | "yank" | "search" | "info" => registry(cx, sub),
        "new" | "init" => new(cx, sub),
        "help" | "version" | "metadata" | "tree" | "locate-project" | "pkgid"
        | "verify-project" | "read-manifest" | "config" | "report" => info(cx, sub),
        _ => super::cargo_plugins::plugin(cx, sub)
            .or_else(|| super::rust_extra::cargo_plugin(cx, sub)),
    }
}

/// `cargo SUB --help`, `-h`: the first help flag among the options.
pub(super) fn asks_help(a: &Parsed) -> bool {
    a.has(&["--help"])
}

pub(super) fn printed(phrase: String) -> Operation {
    op(Category::Print, &phrase, "print").outputs(vec![Target::Stdout])
}

/// The words before the first `--` and after it; `None` when something follows `--` for
/// a subcommand that takes nothing there.
pub(super) fn split_dashdash(words: &[Word], takes_rest: bool) -> Option<(&[Word], &[Word])> {
    let (own, rest) = after_dashdash(words);
    (takes_rest || rest.is_empty()).then_some((own, rest))
}

/// What the options select: crates (`-p`), the workspace, the project of a manifest.
pub(super) struct Scope<'a> {
    pub crates: Vec<&'a Word>,
    pub workspace: bool,
    pub manifest: Option<&'a Word>,
}

impl<'a> Scope<'a> {
    pub(super) fn of(a: &'a Parsed) -> Self {
        Scope {
            crates: a.values("--package"),
            workspace: a.has(&["--workspace", "--all"]),
            manifest: a.value("--manifest-path"),
        }
    }

    /// "the crate `core`", "the workspace", "the project at sub/Cargo.toml".
    pub(super) fn what(&self, cx: &Cx) -> String {
        match self.crates.as_slice() {
            [] if self.workspace => "the workspace".to_string(),
            [] => match self.manifest {
                Some(m) => format!("the project at {}", cx.show(m)),
                None => "the project".to_string(),
            },
            [one] => format!("the crate {}", q(&one.text)),
            many => format!("the crates {}", list(quoted(many))),
        }
    }

    /// " of `core`", " of the workspace", "".
    pub(super) fn of_what(&self, cx: &Cx) -> String {
        match self.crates.as_slice() {
            [] if self.workspace => " of the workspace".to_string(),
            [] => match self.manifest {
                Some(m) => format!(" of the project at {}", cx.show(m)),
                None => String::new(),
            },
            many => format!(" of {}", list(quoted(many))),
        }
    }

    pub(super) fn inputs(&self, cx: &Cx) -> Vec<Target> {
        self.manifest.iter().map(|m| cx.target(m)).collect()
    }
}

/// " in release mode", " with the profile `dist`", " for `wasm32-unknown-unknown`".
pub(super) fn mode(a: &Parsed) -> String {
    let mut s = String::new();
    if let Some(p) = a.value("--profile") {
        s.push_str(&format!(" with the profile {}", q(&p.text)));
    } else if a.has(&["--release"]) {
        s.push_str(" in release mode");
    }
    if let Some(t) = a.value("--target") {
        s.push_str(&format!(" for {}", q(&t.text)));
    }
    s
}

/// The folders a build writes besides the project's own target folder.
pub(super) fn build_outputs(cx: &Cx, a: &Parsed) -> Vec<Target> {
    a.values("--target-dir")
        .into_iter()
        .chain(a.values("--artifact-dir"))
        .map(|d| cx.target(d))
        .collect()
}

/// Operands (crate names, specs) the shell may make several words of, or whose text
/// is known only at runtime where it decides what happens.
pub(super) fn uncertain(words: &[&Word]) -> bool {
    words.iter().any(|w| may_split(w))
}

/// `cargo build|check|doc|rustc|rustdoc`.
fn compile(cx: &Cx, sub: &str) -> Option<Operation> {
    let table = match sub {
        "build" => CARGO_BUILD,
        "check" => CARGO_CHECK,
        "doc" => CARGO_DOC,
        "rustc" => CARGO_RUSTC,
        _ => CARGO_RUSTDOC,
    };
    let (own, rest) = split_dashdash(cx.args, matches!(sub, "rustc" | "rustdoc"))?;
    let a = parse(own, table)?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo {sub}")));
    }
    if !a.operands.is_empty() {
        return None;
    }
    let scope = Scope::of(&a);
    let what = scope.what(cx);
    let flags = || {
        let words: Vec<&str> = rest.iter().map(|w| w.text.as_str()).collect();
        if words.is_empty() {
            String::new()
        } else {
            format!(" with the {} flags {}", flag_kind(sub), q(&words.join(" ")))
        }
    };
    let o = match sub {
        "build" => op(
            Category::Other,
            &format!("build {what}{}", mode(&a)),
            "build",
        ),
        "check" => op(
            Category::Other,
            &format!("check {what} for errors"),
            "check",
        ),
        "rustc" => {
            // Flags that write elsewhere, run a program or are known only at runtime.
            if !rest.is_empty() && !super::rustup::rustc_flags_known(rest) {
                return None;
            }
            if let Some(p) = a.value("--print") {
                // `KIND=PATH` writes the file; the dependencies are built first.
                if p.dynamic || p.text.contains('=') {
                    return None;
                }
                return Some(
                    op(
                        Category::Other,
                        &format!(
                            "build the dependencies of {what} and print the compiler's {}",
                            q(&p.text)
                        ),
                        "print",
                    )
                    .inputs(scope.inputs(cx))
                    .outputs(vec![Target::Stdout]),
                );
            }
            op(
                Category::Other,
                &format!("build {what}{}{}", mode(&a), flags()),
                "build",
            )
        }
        _ => {
            let read = if rest.is_empty() {
                Vec::new()
            } else {
                super::rustup::rustdoc_flags(rest)?
            };
            let open = if a.has(&["--open"]) {
                " and open them"
            } else {
                ""
            };
            op(
                Category::Other,
                &format!("build the docs of {what}{}{open}", flags()),
                "build docs",
            )
            .inputs(read.iter().map(|w| cx.target(w)).collect())
        }
    };
    let mut o = o;
    o.inputs.extend(scope.inputs(cx));
    Some(o.outputs(build_outputs(cx, &a)))
}

fn flag_kind(sub: &str) -> &'static str {
    if sub == "rustc" {
        "compiler"
    } else {
        "rustdoc"
    }
}

/// libtest's options (the test harness of `cargo test -- …`, Rust 1.100): getopts, exact
/// names, a value is the next word whatever it is.
pub(super) const LIBTEST: &str = "--include-ignored --ignored --force-run-in-process \
    --exclude-should-panic --test --bench --list --fail-fast -h|--help --logfile= \
    --no-capture --nocapture --test-threads= --skip= -q|--quiet --exact --color= \
    --format= --show-output -Z= --report-time --ensure-time --shuffle --shuffle-seed=";

/// `cargo test|bench [TESTNAME] [-- ARGS]`.
pub(super) fn test(cx: &Cx, sub: &str) -> Option<Operation> {
    let table = if sub == "bench" {
        CARGO_BENCH
    } else {
        CARGO_TEST
    };
    let (own, rest) = split_dashdash(cx.args, true)?;
    let a = parse(own, table)?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo {sub}")));
    }
    if a.operands.len() > 1 || uncertain(&a.operands) {
        return None;
    }
    let scope = Scope::of(&a);
    let of = scope.of_what(cx);
    let kind = if sub == "bench" {
        "the benchmarks"
    } else if a.has(&["--doc"]) {
        "the doc tests"
    } else {
        "the tests"
    };
    let targets = a.values("--test").into_iter().chain(a.values("--bench"));
    let targets: Vec<&Word> = targets.collect();
    let within = if targets.is_empty() {
        String::new()
    } else {
        format!(" in {}", list(quoted(&targets)))
    };
    let inputs = scope.inputs(cx);
    let outputs = build_outputs(cx, &a);
    if a.has(&["--no-run"]) {
        return Some(
            op(
                Category::Other,
                &format!("build {kind}{of}{within} without running them"),
                "build tests",
            )
            .inputs(inputs)
            .outputs(outputs),
        );
    }
    let mut filters: Vec<&Word> = a.operands.clone();
    let mut skip: Vec<&Word> = Vec::new();
    let mut kind = kind.to_string();
    let mut extra = String::new();
    let mut outputs = outputs;
    // The harness's own arguments; a harness of the project's own (criterion) reads
    // others: then they are shown as they are.
    let harness = (!rest.is_empty())
        .then(|| crate::ops::strict(rest, LIBTEST, crate::ops::EXACT))
        .flatten()
        .filter(|h| !h.has(&["--help"]) && !uncertain(&h.operands));
    match &harness {
        Some(h) => {
            filters.extend(h.operands.iter().copied());
            skip = h.values(&["--skip"]);
            if h.has(&["--ignored"]) {
                kind = kind.replacen("the ", "the ignored ", 1);
            } else if h.has(&["--include-ignored"]) {
                kind.push_str(" including the ignored ones");
            }
            outputs.extend(h.values(&["--logfile"]).into_iter().map(|f| cx.target(f)));
            if h.has(&["--list"]) {
                return Some(
                    op(
                        Category::Other,
                        &format!("build and list {kind}{of}{within}"),
                        "list tests",
                    )
                    .inputs(inputs)
                    .outputs(outputs),
                );
            }
        }
        None if !rest.is_empty() => extra = with_args(rest),
        None => {}
    }
    let mut phrase = format!("run {kind}{of}{within}");
    if !filters.is_empty() {
        phrase.push_str(&format!(" matching {}", list(quoted(&filters))));
    }
    if !skip.is_empty() {
        phrase.push_str(&format!(", skipping {}", list(quoted(&skip))));
    }
    phrase.push_str(&extra);
    Some(
        op(Category::RunCode, &phrase, "run tests")
            .inputs(inputs)
            .outputs(outputs),
    )
}

/// `cargo run [OPTIONS] [ARGS]…`: the first operand ends cargo's options; it and every
/// word after it (a later `--` too) are the program's.
pub(super) fn run(cx: &Cx) -> Option<Operation> {
    let a = parse_trailing(cx.args, CARGO_RUN)?;
    if asks_help(&a) {
        return Some(help_op("cargo run"));
    }
    let scope = Scope::of(&a);
    let target = if let Some(bin) = a.value("--bin") {
        q(&bin.text)
    } else if let Some(example) = a.value("--example") {
        format!("the example {}", q(&example.text))
    } else {
        scope.what(cx)
    };
    let args: Vec<Word> = a.operands.iter().map(|w| (*w).clone()).collect();
    Some(
        op(
            Category::RunCode,
            &format!("build and run {target}{}{}", mode(&a), with_args(&args)),
            "run",
        )
        .inputs(scope.inputs(cx))
        .outputs(build_outputs(cx, &a)),
    )
}

/// `cargo clippy [OPTIONS] [-- CLIPPY ARGS]`: clippy's own options, the rest goes to
/// `cargo check` (`cargo fix` with `--fix`). After `--`: lint levels for clippy-driver.
fn clippy(cx: &Cx) -> Option<Operation> {
    let (own, rest) = after_dashdash(cx.args);
    // clippy-driver's flags: lint levels; other compiler flags as for `cargo rustc`.
    if !rest.is_empty() && !super::rustup::rustc_flags_known(rest) {
        return None;
    }
    let fix = own.iter().any(|w| w.text == "--fix");
    let a = parse(own, if fix { CARGO_CLIPPY_FIX } else { CARGO_CLIPPY })?;
    for (f, _) in &a.flags {
        match *f {
            "--help" => return Some(help_op("cargo clippy")),
            "--version" => return Some(version_op("clippy")),
            _ => {}
        }
    }
    if a.has(&["--explain"]) {
        let lint = a.value("--explain")?;
        return Some(printed(format!(
            "explain the clippy lint {}",
            q(&lint.text)
        )));
    }
    if !a.operands.is_empty() {
        return None;
    }
    let scope = Scope::of(&a);
    let what = scope.what(cx);
    let mut inputs = scope.inputs(cx);
    let mut outputs = build_outputs(cx, &a);
    let o = if fix {
        let project = project_dir(cx, scope.manifest);
        if inputs.is_empty() {
            inputs.push(project.clone());
        }
        outputs.insert(0, project);
        op(
            Category::Edit,
            &format!("lint and fix {what} with clippy"),
            "lint and fix",
        )
    } else {
        op(Category::Other, &format!("lint {what} with clippy"), "lint")
    };
    Some(o.inputs(inputs).outputs(outputs))
}

/// rustfmt's options after `cargo fmt --` (rustfmt 1.9.0 `--help`, getopts: exact names).
/// Left out: `--print-config` (writes a config file), `--backup` (writes `.bk` files).
const RUSTFMT_ARGS: &str = "--check --emit= --config-path= --edition= --color= \
    -l|--files-with-diff --config= --style-edition= -v|--verbose -q|--quiet";

/// `cargo fmt [OPTIONS] [-- RUSTFMT OPTIONS]` (cargo-fmt, its own option set: `-p` takes
/// several names).
fn fmt(cx: &Cx) -> Option<Operation> {
    let (own, rest) = after_dashdash(cx.args);
    let a = parse(own, CARGO_FMT)?;
    for (f, _) in &a.flags {
        match *f {
            "--help" => return Some(help_op("cargo fmt")),
            "--version" => return Some(version_op("rustfmt")),
            _ => {}
        }
    }
    let r = crate::ops::strict(rest, RUSTFMT_ARGS, crate::ops::EXACT)?;
    // Files after `--` go to every rustfmt run, with the crates' own files.
    if !a.operands.is_empty() || uncertain(&r.operands) {
        return None;
    }
    let scope = Scope {
        crates: a.values("--package"),
        workspace: a.has(&["--all"]),
        manifest: a.value("--manifest-path"),
    };
    let files = &r.operands;
    let mut what = scope.what(cx);
    if let Some(f) = cx.files_phrase(files) {
        what = format!("{what} and {f}");
    }
    let mut inputs = scope.inputs(cx);
    let project = project_dir(cx, scope.manifest);
    if inputs.is_empty() {
        inputs.push(project.clone());
    }
    inputs.extend(cx.targets(files));
    inputs.extend(
        r.values(&["--config-path"])
            .into_iter()
            .map(|c| cx.target(c)),
    );
    let o = if a.has(&["--check"]) || r.has(&["--check"]) {
        op(
            Category::Other,
            &format!("check the formatting of {what} with rustfmt"),
            "check formatting",
        )
    } else {
        match r.value(&["--emit"]).map(|e| e.text.as_str()) {
            None | Some("files") => {
                // The files after `--` are formatted besides the project's own.
                let mut outs = vec![project];
                outs.extend(cx.targets(files));
                op(
                    Category::Edit,
                    &format!("format {what} with rustfmt"),
                    "format",
                )
                .outputs(outs)
            }
            Some("stdout") => op(
                Category::Transform,
                &format!("print {what} formatted with rustfmt"),
                "format",
            )
            .outputs(vec![Target::Stdout]),
            Some(_) => return None,
        }
    };
    Some(o.inputs(inputs))
}

/// "check what adding `serde` to the dependencies would do": a dry run of `o`.
pub(super) fn dry(o: Operation) -> Operation {
    let (verb, rest) = o.phrase.split_once(' ').unwrap_or((&o.phrase, ""));
    let gerund = format!("{}ing", verb.strip_suffix('e').unwrap_or(verb));
    op(
        Category::Other,
        &format!("check what {gerund} {rest} would do"),
        &format!("{} (dry run)", o.short),
    )
}

/// `cargo add|remove`: edit Cargo.toml.
fn dependency(cx: &Cx, sub: &str) -> Option<Operation> {
    let a = parse(
        cx.args,
        if sub == "add" {
            CARGO_ADD
        } else {
            CARGO_REMOVE
        },
    )?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo {sub}")));
    }
    if uncertain(&a.operands) {
        return None;
    }
    let path = a.value("--path").filter(|_| sub == "add");
    let names = match (a.operands.as_slice(), path) {
        ([], Some(p)) => format!("the crate in {}", cx.show(p)),
        ([], None) => return None,
        (ops, _) => list(quoted(ops)),
    };
    let kind = if a.has(&["--dev"]) {
        "dev dependencies"
    } else if a.has(&["--build"]) {
        "build dependencies"
    } else {
        "dependencies"
    };
    let scope = Scope::of(&a);
    let of = scope.of_what(cx);
    // Where the crate comes from, when that is not crates.io.
    let mut from = String::new();
    if sub == "add" {
        if let Some(url) = a.value("--git") {
            from = format!(" from {}", url.text);
            for (option, what) in [
                ("--branch", "branch"),
                ("--tag", "tag"),
                ("--rev", "revision"),
            ] {
                if let Some(v) = a.value(option) {
                    from.push_str(&format!(" ({what} {})", q(&v.text)));
                }
            }
        } else if let Some(p) = path.filter(|_| !a.operands.is_empty()) {
            from = format!(" from {}", cx.show(p));
        }
        if let Some(r) = a.value("--registry") {
            from.push_str(&format!(" from the registry {}", q(&r.text)));
        }
    }
    let o = if sub == "add" {
        op(
            Category::Edit,
            &format!("add {names}{from} to the {kind}{of}"),
            "add dependency",
        )
    } else {
        op(
            Category::Edit,
            &format!("remove {names} from the {kind}{of}"),
            "remove dependency",
        )
    };
    let mut inputs = scope.inputs(cx);
    inputs.extend(path.map(|p| cx.target(p)));
    if a.has(&["--dry-run"]) {
        return Some(dry(o).inputs(inputs));
    }
    Some(o.inputs(inputs))
}

/// `cargo update [SPEC]…` (also `-p SPEC`, hidden).
fn update(cx: &Cx) -> Option<Operation> {
    let a = parse(cx.args, CARGO_UPDATE)?;
    if asks_help(&a) {
        return Some(help_op("cargo update"));
    }
    let mut crates: Vec<&Word> = a.operands.clone();
    crates.extend(a.values("--package"));
    if uncertain(&crates) {
        return None;
    }
    let precise = a.value("--precise");
    let phrase = match (crates.as_slice(), precise) {
        ([], _) if a.has(&["--workspace"]) => {
            "update the workspace packages in Cargo.lock".to_string()
        }
        ([], None) => "update the dependencies in Cargo.lock".to_string(),
        ([], Some(_)) => return None,
        ([one], Some(v)) => format!("update {} to {} in Cargo.lock", q(&one.text), q(&v.text)),
        (many, _) => format!("update {} in Cargo.lock", list(quoted(many))),
    };
    let o = op(Category::Edit, &phrase, "update dependencies").inputs(
        a.values("--manifest-path")
            .into_iter()
            .map(|m| cx.target(m))
            .collect(),
    );
    Some(if a.has(&["--dry-run"]) { dry(o) } else { o })
}

/// `cargo install|uninstall`.
fn install(cx: &Cx, sub: &str) -> Option<Operation> {
    let table = if sub == "install" {
        CARGO_INSTALL
    } else {
        CARGO_UNINSTALL
    };
    let a = parse(cx.args, table)?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo {sub}")));
    }
    if uncertain(&a.operands) {
        return None;
    }
    let root = a.value("--root");
    let into = root
        .map(|r| format!(", into {}", cx.show(r)))
        .unwrap_or_default();
    let outputs: Vec<Target> = root.iter().map(|r| cx.target(r)).collect();
    if sub == "uninstall" {
        let mut names: Vec<&Word> = a.operands.clone();
        names.extend(a.values("--package"));
        if names.is_empty() {
            return None;
        }
        return Some(
            op(
                Category::Delete,
                &format!("uninstall {}{}", list(quoted(&names)), from_root(cx, root)),
                "uninstall",
            )
            .outputs(outputs),
        );
    }
    if a.has(&["--list"]) {
        return Some(printed("list the installed cargo binaries".into()));
    }
    let version = a
        .value("--vers")
        .map(|v| format!(" version {}", q(&v.text)))
        .unwrap_or_default();
    let mut inputs = Vec::new();
    let what = match (a.operands.as_slice(), a.value("--path"), a.value("--git")) {
        ([], Some(p), None) => {
            inputs.push(cx.target(p));
            format!("build and install the crate in {}", cx.show(p))
        }
        ([], None, Some(g)) => format!("install the crate from {}", g.text),
        (ops, None, Some(g)) if !ops.is_empty() => {
            format!("install {} from {}", list(quoted(ops)), g.text)
        }
        (ops, None, None) if !ops.is_empty() => {
            let source = match a.value("--registry").or(a.value("--index")) {
                Some(r) => format!(" from the registry {}", q(&r.text)),
                None => String::new(),
            };
            format!("install {}{version}{source}", list(quoted(ops)))
        }
        _ => return None,
    };
    let mut outputs = outputs;
    outputs.extend(build_outputs(cx, &a));
    let o = op(Category::Fetch, &format!("{what}{into}"), "install")
        .inputs(inputs)
        .outputs(outputs);
    Some(if a.has(&["--dry-run"]) { dry(o) } else { o })
}

fn from_root(cx: &Cx, root: Option<&Word>) -> String {
    root.map(|r| format!(" from {}", cx.show(r)))
        .unwrap_or_default()
}

/// The folder of a Cargo project: the parent of `--manifest-path`, else `.`.
fn project_dir(cx: &Cx, manifest: Option<&Word>) -> Target {
    match manifest {
        Some(m) => cx.target(&super::super::sub_word(m, manifest_dir(m))),
        None => super::here_target(cx),
    }
}

fn manifest_dir(manifest: &Word) -> &str {
    match manifest.text.rsplit_once('/') {
        Some(("", _)) => "/",
        Some((dir, _)) => dir,
        None => ".",
    }
}

/// `cargo clean`.
fn clean(cx: &Cx) -> Option<Operation> {
    let a = parse(cx.args, CARGO_CLEAN)?;
    if asks_help(&a) {
        return Some(help_op("cargo clean"));
    }
    if !a.operands.is_empty() {
        return None;
    }
    let scope = Scope::of(&a);
    let of = match scope.crates.as_slice() {
        [] => String::new(),
        many => format!(" of {}", list(quoted(many))),
    };
    let profile = if let Some(p) = a.value("--profile") {
        format!("{} ", q(&p.text))
    } else if a.has(&["--release"]) {
        "release ".to_string()
    } else {
        String::new()
    };
    // In the order cargo reads them.
    let from_env = |name: &str| {
        let set = cx.cmd.env.iter().rev().find(|e| e.name == name)?;
        set.value.as_ref().filter(|w| !w.text.is_empty())
    };
    let target_dir = a
        .value("--target-dir")
        .or_else(|| from_env("CARGO_TARGET_DIR"))
        .or_else(|| from_env("CARGO_BUILD_TARGET_DIR"));
    let in_dir = target_dir.map_or_else(String::new, |d| format!(" in {}", cx.show(d)));
    let phrase = if a.has(&["--doc"]) {
        format!("delete the built docs{of}{in_dir}")
    } else {
        format!("delete the {profile}build output{of}{in_dir}")
    };
    let mut conditions = Vec::new();
    if a.has(&["--doc"]) {
        conditions.push("docs".into());
    }
    if let Some(p) = a.value("--profile") {
        conditions.push(format!("profile {}", q(&p.text)));
    } else if a.has(&["--release"]) {
        conditions.push("release".into());
    }
    if !scope.crates.is_empty() {
        conditions.push(format!("package {}", list(quoted(&scope.crates))));
    } else if scope.workspace {
        conditions.push("the workspace packages".into());
    }
    let dir_target = match (target_dir, scope.manifest) {
        (Some(d), _) => cx.target(d),
        (None, Some(m)) => cx.target(&super::super::sub_word(
            m,
            &path::join(Some(manifest_dir(m)), "target"),
        )),
        (None, None) => cx.target(&Word {
            text: "target".into(),
            dynamic: false,
            glob: false,
            braces: false,
            quoted: false,
            span: cx.cmd.span,
        }),
    };
    let output = if conditions.is_empty() {
        dir_target
    } else if let Target::Path {
        path,
        resolved,
        dynamic,
        ..
    } = dir_target
    {
        Target::Matching(crate::ir::Matching {
            path,
            resolved,
            dynamic,
            patterns: Vec::new(),
            file_type: None,
            recursive: true,
            conditions,
        })
    } else {
        dir_target
    };
    let o = op(Category::Delete, &phrase, "clean")
        .inputs(scope.inputs(cx))
        .outputs(vec![output]);
    Some(if a.has(&["--dry-run"]) { dry(o) } else { o })
}

/// `cargo publish|package|vendor|fetch|fix|generate-lockfile`.
fn project(cx: &Cx, sub: &str) -> Option<Operation> {
    let table = match sub {
        "publish" => CARGO_PUBLISH,
        "package" => CARGO_PACKAGE,
        "vendor" => CARGO_VENDOR,
        "fetch" => CARGO_FETCH,
        "fix" => CARGO_FIX,
        _ => CARGO_GENERATE_LOCKFILE,
    };
    let a = parse(cx.args, table)?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo {sub}")));
    }
    let scope = Scope::of(&a);
    let what = scope.what(cx);
    let mut inputs = scope.inputs(cx);
    // `cargo vendor --sync TOML`: more manifests.
    inputs.extend(a.values("--sync").iter().map(|m| cx.target(m)));
    if sub == "vendor" {
        let [dir] = a.operands.as_slice() else {
            if !a.operands.is_empty() {
                return None;
            }
            let o = op(
                Category::Write,
                "copy the sources of the dependencies into vendor",
                "vendor",
            );
            let vendor = Word {
                text: "vendor".into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: cx.cmd.span,
            };
            return Some(o.inputs(inputs).outputs(vec![cx.target(&vendor)]));
        };
        return Some(
            op(
                Category::Write,
                &format!("copy the sources of the dependencies into {}", cx.show(dir)),
                "vendor",
            )
            .inputs(inputs)
            .outputs(vec![cx.target(dir)]),
        );
    }
    if !a.operands.is_empty() {
        return None;
    }
    let o = match sub {
        "publish" => {
            let to = match a.value("--registry").or_else(|| a.value("--index")) {
                Some(r) => format!(" to the registry {}", q(&r.text)),
                None => String::new(),
            };
            if a.has(&["--dry-run"]) {
                op(
                    Category::Other,
                    &format!("check what publishing {what}{to} would do"),
                    "publish (dry run)",
                )
            } else {
                op(Category::Send, &format!("publish {what}{to}"), "publish")
            }
        }
        "package" if a.has(&["--list"]) => op(
            Category::Find,
            "list the files that would be packaged",
            "list package files",
        )
        .outputs(vec![Target::Stdout]),
        "package" => op(
            Category::Archive,
            &format!("package {what} into a .crate file"),
            "package",
        ),
        "fetch" => op(Category::Fetch, "download the dependencies", "fetch"),
        "fix" => {
            let phrase = if a.has(&["--edition"]) {
                format!("migrate {what} to the next edition")
            } else if a.has(&["--edition-idioms"]) {
                format!("apply the edition idioms to {what}")
            } else {
                format!("apply the compiler's fix suggestions to {what}")
            };
            let project = project_dir(cx, scope.manifest);
            if inputs.is_empty() {
                inputs.push(project.clone());
            }
            let mut outputs = vec![project];
            outputs.extend(build_outputs(cx, &a));
            op(Category::Edit, &phrase, "fix").outputs(outputs)
        }
        _ => op(Category::Edit, "generate Cargo.lock", "generate lock file"),
    };
    Some(o.inputs(inputs))
}

/// `cargo login|logout|owner|yank|search|info`: the registry.
fn registry(cx: &Cx, sub: &str) -> Option<Operation> {
    let table = match sub {
        "login" => CARGO_LOGIN,
        "logout" => CARGO_LOGOUT,
        "owner" => CARGO_OWNER,
        "yank" => CARGO_YANK,
        "search" => CARGO_SEARCH,
        _ => CARGO_INFO,
    };
    // `cargo login [TOKEN] [-- ARGS]`: arguments for a credential provider.
    let (own, _) = split_dashdash(cx.args, sub == "login")?;
    let a = parse(own, table)?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo {sub}")));
    }
    let ops = &a.operands;
    if uncertain(ops) {
        return None;
    }
    let place = match a.value("--registry").or_else(|| a.value("--index")) {
        Some(r) => format!("the registry {}", q(&r.text)),
        None if sub == "search" => "crates.io".to_string(),
        None => "the registry".to_string(),
    };
    Some(match sub {
        "login" if ops.len() <= 1 => op(Category::Send, &format!("log in to {place}"), "login"),
        "logout" if ops.is_empty() => op(Category::Send, &format!("log out of {place}"), "logout"),
        "owner" if ops.len() <= 1 => {
            let krate = ops
                .first()
                .map(|w| q(&w.text))
                .unwrap_or_else(|| "the project's crate".to_string());
            let added = a.values("--add");
            let removed = a.values("--remove");
            // cargo makes every change given, then lists.
            let then_list = if a.has(&["--list"]) {
                ", then list them"
            } else {
                ""
            };
            match (added.as_slice(), removed.as_slice()) {
                ([], []) if a.has(&["--list"]) => op(
                    Category::Fetch,
                    &format!("list the owners of {krate}"),
                    "list owners",
                )
                .outputs(vec![Target::Stdout]),
                ([], []) => return None,
                (add, []) => op(
                    Category::Send,
                    &format!(
                        "add {} to the owners of {krate}{then_list}",
                        list(quoted(add))
                    ),
                    "add owner",
                ),
                ([], remove) => op(
                    Category::Send,
                    &format!(
                        "remove {} from the owners of {krate}{then_list}",
                        list(quoted(remove))
                    ),
                    "remove owner",
                ),
                (add, remove) => op(
                    Category::Send,
                    &format!(
                        "add {} to and remove {} from the owners of {krate}{then_list}",
                        list(quoted(add)),
                        list(quoted(remove))
                    ),
                    "change owners",
                ),
            }
        }
        "yank" if ops.len() == 1 => {
            let krate = &ops[0].text;
            let what = match a.value("--vers") {
                Some(v) => format!("{} version {}", q(krate), q(&v.text)),
                None => q(krate),
            };
            if a.has(&["--undo"]) {
                op(
                    Category::Send,
                    &format!("undo the yank of {what}"),
                    "unyank",
                )
            } else {
                op(Category::Send, &format!("yank {what} from {place}"), "yank")
            }
        }
        "search" if !ops.is_empty() => op(
            Category::Fetch,
            &format!("search {place} for {}", q(&texts(ops).join(" "))),
            "search crates",
        )
        .outputs(vec![Target::Stdout]),
        "info" if ops.len() == 1 => op(
            Category::Fetch,
            &format!("show information about the crate {}", q(&ops[0].text)),
            "crate info",
        )
        .outputs(vec![Target::Stdout]),
        _ => return None,
    })
}

/// `cargo new PATH`, `cargo init [PATH]`.
fn new(cx: &Cx, sub: &str) -> Option<Operation> {
    let a = parse(cx.args, if sub == "new" { CARGO_NEW } else { CARGO_INIT })?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo {sub}")));
    }
    let ops = &a.operands;
    if ops.len() > 1 || (sub == "new" && ops.is_empty()) || uncertain(ops) {
        return None;
    }
    let kind = if a.has(&["--lib"]) { " (library)" } else { "" };
    Some(match ops.first() {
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
    })
}

/// Subcommands that print something: `help`, `version`, `metadata`, `tree`,
/// `locate-project`, `pkgid`, `verify-project`, `read-manifest`, `config get`, `report
/// future-incompatibilities`.
fn info(cx: &Cx, sub: &str) -> Option<Operation> {
    let (table, words) = match sub {
        "config" => {
            if cx.args.first()?.text != "get" {
                return None;
            }
            (CARGO_CONFIG_GET, cx.args.get(1..)?)
        }
        "report" => {
            if cx.args.first()?.text != "future-incompatibilities" {
                return None;
            }
            (CARGO_REPORT_FUTURE, cx.args.get(1..)?)
        }
        "metadata" => (CARGO_METADATA, cx.args),
        "tree" => (CARGO_TREE, cx.args),
        "locate-project" => (CARGO_LOCATE_PROJECT, cx.args),
        "pkgid" => (CARGO_PKGID, cx.args),
        "verify-project" | "read-manifest" => (CARGO_VERIFY_PROJECT, cx.args),
        _ => (CARGO_COMMON, cx.args),
    };
    let a = parse(words, table)?;
    if asks_help(&a) {
        let name = match sub {
            "config" => "cargo config get",
            "report" => "cargo report future-incompatibilities",
            _ => return Some(help_op(&format!("cargo {sub}"))),
        };
        return Some(help_op(name));
    }
    let ops = &a.operands;
    if uncertain(ops) {
        return None;
    }
    let scope = Scope::of(&a);
    let inputs = scope.inputs(cx);
    let o = match sub {
        "help" => match ops.as_slice() {
            [] => help_op("cargo"),
            [one] => help_op(&format!("cargo {}", one.text)),
            _ => return None,
        },
        "version" if ops.is_empty() => version_op("cargo"),
        "metadata" if ops.is_empty() => {
            let notes = if a.has(&["--no-deps"]) {
                " (without dependencies)"
            } else {
                ""
            };
            printed(format!("print the package metadata as JSON{notes}"))
        }
        "tree" if ops.is_empty() => {
            let phrase = match a.value("--invert") {
                Some(i) => format!("show what depends on {}", q(&i.text)),
                None => format!("show the dependency tree{}", scope.of_what(cx)),
            };
            op(Category::Print, &phrase, "dependency tree").outputs(vec![Target::Stdout])
        }
        "locate-project" if ops.is_empty() => {
            let whose = if a.has(&["--workspace"]) {
                "the workspace's Cargo.toml"
            } else {
                "Cargo.toml"
            };
            printed(format!("print the path of {whose}"))
        }
        "pkgid" if ops.len() <= 1 => match ops.first().copied().or(a.value("--package")) {
            Some(spec) => printed(format!("print the package ID of {}", q(&spec.text))),
            None => printed("print the package ID of the project".into()),
        },
        "verify-project" if ops.is_empty() => op(
            Category::Other,
            "check that Cargo.toml is valid",
            "verify project",
        )
        .outputs(vec![Target::Stdout]),
        "read-manifest" if ops.is_empty() => printed("print the manifest as JSON".into()),
        "config" => match ops.as_slice() {
            [] => printed("print the cargo configuration".into()),
            [key] => printed(format!("print the cargo configuration {}", q(&key.text))),
            _ => return None,
        },
        "report" if ops.is_empty() => printed("show the future incompatibility report".into()),
        _ => return None,
    };
    Some(o.inputs(inputs))
}

/// The command as it runs after `cargo -C DIR`: paths resolve against DIR. Only what the
/// operation needs is copied (no nested flows).
pub(super) fn in_dir(cmd: &crate::ir::Command, cwd: String) -> crate::ir::Command {
    crate::ir::Command {
        id: cmd.id,
        group: cmd.group,
        argv: cmd.argv.clone(),
        wrappers: cmd.wrappers.clone(),
        env: cmd.env.clone(),
        redirects: cmd.redirects.clone(),
        substitutions: Vec::new(),
        embedded: None,
        inner: None,
        function_call: None,
        cwd: Some(cwd),
        op: None,
        span: cmd.span,
    }
}

// ------------------------------------------------------------------ option tables

/// cargo's own options, before the subcommand (`cargo --help`).
pub(super) const CARGO_GLOBAL: &str = "-V|--version --list --explain= -v|--verbose -q|--quiet --color= \
    -C= --locked --offline --frozen --config= -Z= -h|--help";

/// What every built-in subcommand takes (cargo's global options).
const CARGO_COMMON: &str = "-v|--verbose -q|--quiet --color= --config= -Z= -h|--help \
    --locked --offline --frozen";

/// `cargo build --help`, and `--compile-time-deps` (hidden).
pub(super) const CARGO_BUILD: &str = "--future-incompat-report --message-format= -v|--verbose -q|--quiet \
    --color= --config= -Z= -h|--help -p|--package=* --workspace --exclude= --all --lib \
    --bins --bin=* --examples --example=* --tests --test=* --benches --bench=* \
    --all-targets -F|--features= --all-features --no-default-features -r|--release \
    --profile= -j|--jobs= --keep-going --target=* --target-dir= --artifact-dir= \
    --unit-graph --timings -m|--manifest-path= --ignore-rust-version --locked --offline \
    --frozen --compile-time-deps";

/// `cargo check --help`, and `--compile-time-deps` (hidden).
macro_rules! cargo_check {
    () => {
        "--future-incompat-report --message-format= -v|--verbose -q|--quiet --color= \
        --config= -Z= -h|--help -p|--package=* --workspace --exclude= --all --lib --bins \
        --bin=* --examples --example=* --tests --test=* --benches --bench=* --all-targets \
        -F|--features= --all-features --no-default-features -j|--jobs= --keep-going \
        -r|--release --profile= --target=* --target-dir= --unit-graph --timings \
        -m|--manifest-path= --ignore-rust-version --locked --offline --frozen \
        --compile-time-deps"
    };
}

/// `cargo fix --help`.
macro_rules! cargo_fix {
    () => {
        "--edition --edition-idioms --broken-code --allow-no-vcs --allow-dirty \
        --allow-staged --message-format= -v|--verbose -q|--quiet --color= --config= -Z= \
        -h|--help -p|--package=* --workspace --exclude= --all --lib --bins --bin=* \
        --examples --example=* --tests --test=* --benches --bench=* --all-targets \
        -F|--features= --all-features --no-default-features -j|--jobs= --keep-going \
        -r|--release --profile= --target=* --target-dir= --timings -m|--manifest-path= \
        --ignore-rust-version --locked --offline --frozen"
    };
}

const CARGO_CHECK: &str = cargo_check!();
const CARGO_FIX: &str = cargo_fix!();

/// `cargo clippy --help` (clippy 0.1.100): its own options, the others are `cargo
/// check`'s (with `--fix`, `cargo fix`'s).
const CARGO_CLIPPY: &str = concat!(cargo_check!(), " --no-deps --explain=* -V|--version");
const CARGO_CLIPPY_FIX: &str = concat!(cargo_fix!(), " --fix --no-deps --explain=* -V|--version");

pub(super) const CARGO_TEST: &str = "--no-run --no-fail-fast --future-incompat-report --message-format= \
    -q|--quiet -v|--verbose --color= --config= -Z= -h|--help -p|--package=* --workspace \
    --exclude= --all --lib --bins --bin=* --examples --example=* --tests --test=* \
    --benches --bench=* --all-targets --doc -F|--features= --all-features \
    --no-default-features -j|--jobs= -r|--release --profile= --target=* --target-dir= \
    --unit-graph --timings -m|--manifest-path= --ignore-rust-version --locked --offline \
    --frozen";
const CARGO_BENCH: &str = "--no-run --no-fail-fast --message-format= -v|--verbose -q|--quiet \
    --color= --config= -Z= -h|--help -p|--package=* --workspace --exclude= --all --lib \
    --bins --bin=* --examples --example=* --tests --test=* --benches --bench=* \
    --all-targets -F|--features= --all-features --no-default-features -j|--jobs= \
    --profile= --target=* --target-dir= --unit-graph --timings -m|--manifest-path= \
    --ignore-rust-version --locked --offline --frozen";
const CARGO_RUN: &str = "--message-format= -v|--verbose -q|--quiet --color= --config= -Z= \
    -h|--help -p|--package=* --bin=* --example=* -F|--features= --all-features \
    --no-default-features -j|--jobs= --keep-going -r|--release --profile= --target=* \
    --target-dir= --unit-graph --timings -m|--manifest-path= --ignore-rust-version \
    --locked --offline --frozen";
const CARGO_DOC: &str = "--open --no-deps --document-private-items --output-format= \
    --message-format= -v|--verbose -q|--quiet --color= --config= -Z= -h|--help \
    -p|--package=* --workspace --exclude= --all -F|--features= --all-features \
    --no-default-features --lib --bins --bin=* --examples --example=* -j|--jobs= \
    --keep-going -r|--release --profile= --target=* --target-dir= --unit-graph --timings \
    -m|--manifest-path= --ignore-rust-version --locked --offline --frozen";
const CARGO_RUSTC: &str = "--print= --crate-type= --future-incompat-report --message-format= \
    -v|--verbose -q|--quiet --color= --config= -Z= -h|--help -p|--package=* --lib --bins \
    --bin=* --examples --example=* --tests --test=* --benches --bench=* --all-targets \
    -F|--features= --all-features --no-default-features -j|--jobs= --keep-going \
    -r|--release --profile= --target=* --target-dir= --unit-graph --timings \
    -m|--manifest-path= --ignore-rust-version --locked --offline --frozen";
const CARGO_RUSTDOC: &str = "--open --message-format= --output-format= -v|--verbose -q|--quiet \
    --color= --config= -Z= -h|--help -p|--package=* --lib --bins --bin=* --examples \
    --example=* --tests --test=* --benches --bench=* --all-targets -F|--features= \
    --all-features --no-default-features -j|--jobs= --keep-going -r|--release --profile= \
    --target=* --target-dir= --unit-graph --timings -m|--manifest-path= \
    --ignore-rust-version --locked --offline --frozen";
const CARGO_CLEAN: &str = "--doc -n|--dry-run -v|--verbose -q|--quiet --color= --config= -Z= \
    -h|--help -p|--package=* --workspace -r|--release --profile= --target=* --target-dir= \
    -m|--manifest-path= --locked --offline --frozen";
const CARGO_ADD: &str = "--no-default-features --default-features -F|--features= --optional \
    --no-optional --public --no-public --rename= -n|--dry-run -v|--verbose -q|--quiet \
    --color= --config= -Z= -h|--help -m|--manifest-path= --ignore-rust-version --locked \
    --offline --frozen -p|--package=* --path= --base= --git= --branch= --tag= --rev= \
    --registry= --dev --build --target=";
const CARGO_REMOVE: &str = "-n|--dry-run -v|--verbose -q|--quiet --color= --config= -Z= \
    -h|--help --dev --build --target= -p|--package=* -m|--manifest-path= --locked \
    --offline --frozen";
/// `cargo update --help`, and `-p` / `--aggressive` (hidden).
const CARGO_UPDATE: &str = "-n|--dry-run --recursive --precise= -v|--verbose -q|--quiet \
    --color= --config= -Z= -h|--help -w|--workspace -m|--manifest-path= \
    --ignore-rust-version --locked --offline --frozen -p|--package=* --aggressive";
/// `cargo install --help`; `--version` takes a version (`--vers`, hidden, too).
const CARGO_INSTALL: &str = "--vers|--version= --index= --registry= --git= --branch= --tag= \
    --rev= --path= --root= -f|--force -n|--dry-run --no-track --list --message-format= \
    -v|--verbose -q|--quiet --color= --config= -Z= -h|--help --ignore-rust-version \
    --locked --offline --frozen --bin=* --bins --example=* --examples -F|--features= \
    --all-features --no-default-features -j|--jobs= --keep-going --debug --profile= \
    --target=* --target-dir= --timings";
const CARGO_UNINSTALL: &str = "--root= -v|--verbose -q|--quiet --color= --config= -Z= \
    -h|--help -p|--package=* --bin= --locked --offline --frozen";
/// `cargo publish --help`, and `--token` (hidden).
const CARGO_PUBLISH: &str = "-n|--dry-run --index= --registry= --no-verify --allow-dirty \
    -v|--verbose -q|--quiet --color= --config= -Z= -h|--help -p|--package=* --workspace \
    --exclude= -F|--features= --all-features --no-default-features -j|--jobs= \
    --keep-going --target=* --target-dir= -m|--manifest-path= --locked --offline \
    --frozen --token=";
const CARGO_PACKAGE: &str = "--index= --registry= -l|--list --no-verify --no-metadata \
    --allow-dirty --exclude-lockfile --message-format= -v|--verbose -q|--quiet --color= \
    --config= -Z= -h|--help -p|--package=* --workspace --exclude= -F|--features= \
    --all-features --no-default-features --target=* --target-dir= -j|--jobs= \
    --keep-going -m|--manifest-path= --locked --offline --frozen";
const CARGO_VENDOR: &str = "--no-delete -s|--sync= --respect-source-config --versioned-dirs \
    -v|--verbose -q|--quiet --color= --config= -Z= -h|--help -m|--manifest-path= \
    --locked --offline --frozen";
const CARGO_FETCH: &str = "-v|--verbose -q|--quiet --color= --config= -Z= -h|--help \
    --target=* -m|--manifest-path= --locked --offline --frozen";
const CARGO_GENERATE_LOCKFILE: &str = "-v|--verbose -q|--quiet --color= --config= -Z= \
    -h|--help -m|--manifest-path= --ignore-rust-version --publish-time= --locked \
    --offline --frozen";
const CARGO_LOGIN: &str = "--registry= -v|--verbose -q|--quiet --color= --config= -Z= \
    -h|--help --locked --offline --frozen";
const CARGO_LOGOUT: &str = CARGO_LOGIN;
const CARGO_OWNER: &str = "-a|--add= -r|--remove= -l|--list --index= --registry= --token= \
    -v|--verbose -q|--quiet --color= --config= -Z= -h|--help --locked --offline --frozen";
/// `cargo yank --help`; `--version` takes a version (`--vers`, hidden, too).
const CARGO_YANK: &str = "--vers|--version= --undo --index= --registry= --token= \
    -v|--verbose -q|--quiet --color= --config= -Z= -h|--help --locked --offline --frozen";
const CARGO_SEARCH: &str = "--limit= --index= --registry= -v|--verbose -q|--quiet --color= \
    --config= -Z= -h|--help --locked --offline --frozen";
const CARGO_INFO: &str = "--index= --registry= -v|--verbose -q|--quiet --color= --config= \
    -Z= -h|--help --locked --offline --frozen";
const CARGO_NEW: &str = "--vcs= --bin --lib --edition= --name= --registry= -v|--verbose \
    -q|--quiet --color= --config= -Z= -h|--help --locked --offline --frozen";
const CARGO_INIT: &str = CARGO_NEW;
const CARGO_METADATA: &str = "--filter-platform= --no-deps --format-version= -v|--verbose \
    -q|--quiet --color= --config= -Z= -h|--help -F|--features= --all-features \
    --no-default-features -m|--manifest-path= --locked --offline --frozen";
/// `cargo tree --help`, and `-a` / `--all`, `--all-targets`, `--no-dev-dependencies`,
/// `--no-indent`, `--prefix-depth` (hidden, deprecated).
const CARGO_TREE: &str = "-e|--edges= -i|--invert=* --prune= --depth= --prefix= --no-dedupe \
    -d|--duplicates --charset= -f|--format= -v|--verbose -q|--quiet --color= --config= \
    -Z= -h|--help -p|--package=* --workspace --exclude= -F|--features= --all-features \
    --no-default-features --target=* -m|--manifest-path= --locked --offline --frozen \
    -a|--all --all-targets --no-dev-dependencies --no-indent --prefix-depth";
const CARGO_LOCATE_PROJECT: &str = "--workspace --message-format= -v|--verbose -q|--quiet \
    --color= --config= -Z= -h|--help -m|--manifest-path= --locked --offline --frozen";
const CARGO_PKGID: &str = "-v|--verbose -q|--quiet --color= --config= -Z= -h|--help \
    -p|--package=* -m|--manifest-path= --locked --offline --frozen";
const CARGO_VERIFY_PROJECT: &str = "-v|--verbose -q|--quiet --color= --config= -Z= -h|--help \
    -m|--manifest-path= --locked --offline --frozen";
const CARGO_CONFIG_GET: &str = "--format= --show-origin --merged= -v|--verbose -q|--quiet \
    --color= --config= -Z= -h|--help --locked --offline --frozen";
const CARGO_REPORT_FUTURE: &str = "--id= -v|--verbose -q|--quiet --color= --config= -Z= \
    -h|--help -p|--package=* --locked --offline --frozen";
/// cargo-fmt's own options (`cargo fmt --help`).
const CARGO_FMT: &str = "-q|--quiet -v|--verbose --version -p|--package=+ --manifest-path= \
    --message-format= --all --check -h|--help";
