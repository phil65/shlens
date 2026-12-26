//! uv: the project commands (`sync`, `add`, `lock`, …), `uv pip`, `uv tool`, `uv python`,
//! `uv cache`, `uv self`, `uv auth`, `uv workspace`. `uv run` and `uv tool run` / `uvx`
//! are runners (`runner.rs`); a form the runner doesn't unwrap stays unknown here.
//!
//! The option tables follow `uv SUB --help` of uv 0.13.15, with the hidden options each
//! subcommand takes (aliases, `--no-*` negations, deprecated switches), each tried with
//! `uv SUB OPT --help` and `uv SUB OPT=x --help`. uv's global options (`--directory`,
//! `--project`, `-q`, …) stand before or after the subcommand.

use super::pyopts::{self, CLAP};
use super::python::{asked, emptied, file_targets, opts, variable};
use super::*;
use crate::ops::system::{help_op, version_op};

/// The subcommands with subcommands of their own.
const GROUPS: &[&str] = &[
    "pip",
    "tool",
    "python",
    "cache",
    "self",
    "auth",
    "workspace",
];

pub(super) fn uv(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, UV_TOP, CLAP)?;
    if let Some(o) = asked(&global, "uv", "uv") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let mut rest = cx.args.get(at + 1..).unwrap_or_default();
    let mut path = sub.to_string();
    if sub == "help" {
        let topic: Vec<&str> = rest
            .iter()
            .map(|w| w.text.as_str())
            .take_while(|t| !t.starts_with('-'))
            .collect();
        if topic.len() > 2 || rest.len() > topic.len() {
            return None;
        }
        let what = std::iter::once("uv")
            .chain(topic)
            .collect::<Vec<_>>()
            .join(" ");
        return Some(help_op(&what));
    }
    if GROUPS.contains(&sub) {
        let (a, at) = pyopts::before_operand(rest, UV_GROUP, CLAP)?;
        if let Some(o) = asked(&a, "uv", &format!("uv {sub}")) {
            return Some(o);
        }
        let inner = rest.get(at)?.text.as_str();
        // The options before the inner subcommand are global ones: read with them.
        if !a.flags.is_empty() {
            return None;
        }
        path = format!("{sub} {inner}");
        rest = rest.get(at + 1..).unwrap_or_default();
    }
    let table = table(&path)?;
    let a = opts!(rest, table, CLAP, "uv", &format!("uv {path}"));
    // `--directory`: uv works in that folder, so paths are relative to it.
    let directory = a
        .value(&["--directory"])
        .or_else(|| global.value(&["--directory"]))
        .filter(|d| !d.text.is_empty());
    let moved;
    let cx = match directory {
        Some(d) if d.dynamic || d.may_split() => return None,
        Some(d) => {
            let mut c = cx.cmd.clone();
            c.cwd = Some(crate::path::join(cx.cmd.cwd.as_deref(), &d.text));
            moved = c;
            &Cx {
                cmd: &moved,
                io: cx.io,
                name: cx.name,
                args: cx.args,
            }
        }
        None => cx,
    };
    let mut o = subcommand(cx, &path, &a)?;
    let cache = a
        .value(&["--cache-dir"])
        .or_else(|| global.value(&["--cache-dir"]));
    match path.as_str() {
        "cache clean" if a.operands.is_empty() => {
            o = emptied(cx, o, cache, "UV_CACHE_DIR", "");
        }
        // Not the whole folder: a package's entries, or the ones uv doesn't use (any it
        // doesn't know).
        "cache clean" | "cache prune" => {
            if let Some(dir) = cache.or_else(|| variable(cx, "UV_CACHE_DIR")) {
                o.phrase.push_str(&format!(" in {}", cx.show(dir)));
                let all = crate::ops::sub_word(dir, &format!("{}/*", dir.text));
                o.outputs.push(cx.target(&all));
            }
        }
        _ => {}
    }
    if let Some(p) = a
        .value(&["--project"])
        .or_else(|| global.value(&["--project"]))
        .filter(|_| !a.has(&["--script"]))
    {
        // Where uv finds the project, its settings, `.python-version` and environment.
        o.phrase
            .push_str(&format!(", for the project in {}", p.text));
    }
    o.inputs.extend(file_targets(
        cx,
        &a.values(&["--config-file"])
            .into_iter()
            .chain(global.values(&["--config-file"]))
            .collect::<Vec<_>>(),
    ));
    if let Some(d) = directory {
        o.phrase.push_str(&format!(", in {}", d.text));
    }
    Some(o)
}

/// Whether `from` names `tool` itself, at most with a version: `ruff>=0.16` for `ruff`.
fn is_version_of(from: &Word, tool: &Word) -> bool {
    let name = tool.text.split('@').next().unwrap_or_default();
    from.text.strip_prefix(name).is_some_and(|rest| {
        rest.is_empty()
            || rest.starts_with(['=', '<', '>', '~', '!', '['])
            || rest.starts_with('@') && !rest.contains(['/', ':'])
    })
}

/// What `uv PATH` (`sync`, `pip install`) does with the options read.
fn subcommand(cx: &Cx, path: &str, a: &Args) -> Option<Operation> {
    let dry = a.has(&["--dry-run"]);
    let script = a.value(&["--script"]);
    let script_in = || -> Vec<Target> { script.map(|s| vec![cx.target(s)]).unwrap_or_default() };
    // "the dependency tree of the package `core`": what the project commands work on.
    let of = |base: &str| match (script, a.values(&["--package"]).as_slice()) {
        (Some(s), _) => format!("{base} of the script {}", cx.show(s)),
        (None, []) if a.has(&["--all-packages"]) => {
            format!("{base} of all workspace packages")
        }
        (None, []) => base.to_string(),
        (None, [one]) => format!("{base} of the package {}", q(&one.text)),
        (None, many) => format!("{base} of the packages {}", list(quoted(many))),
    };
    let none = a.operands.is_empty();
    let shown = |phrase: &str, short: &str| {
        op(Category::Print, phrase, short).outputs(vec![Target::Stdout])
    };
    Some(match path {
        "sync" if !none => return None,
        "sync" if a.on(&["--check"], "--no-check") => op(
            Category::Other,
            &format!(
                "check that the environment has {}",
                of("the locked dependencies")
            ),
            "check sync",
        )
        .inputs(script_in()),
        "sync" => {
            let phrase = if script.is_some() || a.has(&["--package", "--all-packages"]) {
                format!("install {}", of("the dependencies"))
            } else {
                "install the project's dependencies".to_string()
            };
            if dry {
                dry_run_op(&phrase, "install dependencies")
            } else {
                op(Category::Fetch, &phrase, "install dependencies").inputs(script_in())
            }
        }
        "add" | "remove" => {
            let requirements = a.values(&["--requirements"]);
            if a.operands.is_empty() && (path == "remove" || requirements.is_empty()) {
                return None;
            }
            let mut names = quoted(&a.operands);
            if !requirements.is_empty() {
                names.push(format!(
                    "the packages in {}",
                    list(requirements.iter().map(|w| cx.show(w)).collect())
                ));
            }
            let group = if a.on(&["--dev"], "--no-dev") {
                "the dev dependencies".to_string()
            } else if let Some(g) = a.value(&["--group"]) {
                format!("the dependency group {}", q(&g.text))
            } else if let Some(e) = a.value(&["--optional"]) {
                format!("the optional dependencies {}", q(&e.text))
            } else {
                "the dependencies".to_string()
            };
            let group = of(&group);
            let names = list(names);
            let (phrase, short) = if path == "add" {
                (format!("add {names} to {group}"), "add dependency")
            } else {
                (format!("remove {names} from {group}"), "remove dependency")
            };
            let mut inputs = file_targets(cx, &requirements);
            inputs.extend(file_targets(cx, &a.values(&["--constraints"])));
            op(Category::Edit, &phrase, short)
                .inputs(inputs)
                .outputs(script_in())
        }
        "lock" if !none => return None,
        "lock" => {
            let upgraded = a.values(&["--upgrade-package"]);
            let lock = |phrase: String| phrase.replacen("the lock file", &of("the lock file"), 1);
            // The last of `--locked` / `--no-locked` (and the like) counts.
            if a.has(&["--check"]) || a.on(&["--locked"], "--no-locked") {
                op(
                    Category::Other,
                    &lock("check that the lock file is up to date".into()),
                    "check lock file",
                )
            } else if a.has(&["--check-exists"]) || a.on(&["--frozen"], "--no-frozen") {
                op(
                    Category::Other,
                    &lock("check that the lock file exists".into()),
                    "check lock file",
                )
            } else if dry {
                op(
                    Category::Other,
                    &lock("check what updating the lock file would do".into()),
                    "lock (dry run)",
                )
            } else {
                let o = if a.on(&["--upgrade"], "--no-upgrade") {
                    op(
                        Category::Edit,
                        &lock("upgrade all packages in the lock file".into()),
                        "upgrade",
                    )
                } else if !upgraded.is_empty() {
                    op(
                        Category::Edit,
                        &lock(format!(
                            "upgrade {} in the lock file",
                            list(quoted(&upgraded))
                        )),
                        "upgrade",
                    )
                } else {
                    op(Category::Edit, &lock("update the lock file".into()), "lock")
                };
                // `uv lock --script s.py` writes `s.py.lock`.
                let outputs = script
                    .map(|s| {
                        vec![cx.target(&Word {
                            text: format!("{}.lock", s.text),
                            ..s.clone()
                        })]
                    })
                    .unwrap_or_default();
                o.outputs(outputs)
            }
            .inputs(script_in())
        }
        "version" => {
            let bumps = a.values(&["--bump"]);
            let set = match a.operands.as_slice() {
                [] => None,
                [v] => Some(v),
                _ => return None,
            };
            let what = of("the project version");
            if !bumps.is_empty() || set.is_some() {
                let phrase = match set {
                    Some(v) => format!("set {what} to {}", v.text),
                    None => format!("bump {what} ({})", texts(&bumps).join(", ")),
                };
                if dry {
                    let phrase = phrase
                        .replacen("set", "setting", 1)
                        .replacen("bump", "bumping", 1);
                    op(
                        Category::Print,
                        &format!("show what {phrase} would give"),
                        "version (dry run)",
                    )
                    .outputs(vec![Target::Stdout])
                } else {
                    let short = if set.is_some() {
                        "set version"
                    } else {
                        "bump version"
                    };
                    op(Category::Edit, &phrase, short)
                }
            } else {
                shown(&format!("print {what}"), "version")
            }
        }
        "export" if !none => return None,
        "export" => {
            let what = of("the locked dependencies");
            match a.value(&["--output-file"]) {
                Some(out) => op(
                    Category::Write,
                    &format!("export {what} to {}", cx.show(out)),
                    "export",
                )
                .inputs(script_in())
                .outputs(vec![cx.target(out)]),
                None => op(
                    Category::Print,
                    &format!("print {what} as requirements"),
                    "export",
                )
                .inputs(script_in())
                .outputs(vec![Target::Stdout]),
            }
        }
        "tree" if none => {
            let what = of("the dependency tree");
            let notes = if a.has(&["--invert"]) {
                " (inverted)"
            } else {
                ""
            };
            shown(&format!("show {what}{notes}"), "dependency tree").inputs(script_in())
        }
        "build" => {
            let src = match a.operands.as_slice() {
                [] => None,
                [s] => Some(*s),
                _ => return None,
            };
            let what = match (a.value(&["--package"]), a.has(&["--all-packages"])) {
                (Some(p), _) => format!("the package {}", q(&p.text)),
                (None, true) => "all workspace packages".to_string(),
                (None, false) => "the package".to_string(),
            };
            let what = match src {
                Some(s) => format!("{what} in {}", cx.show(s)),
                None => what,
            };
            let inputs: Vec<Target> = src.map(|s| vec![cx.target(s)]).unwrap_or_default();
            let clear = a.has(&["--clear"]);
            let emptied = if clear { " (emptied first)" } else { "" };
            match a.value(&["--out-dir"]) {
                Some(out) => {
                    let mut outputs = vec![cx.target(out)];
                    if clear {
                        outputs.push(cx.emptied(out));
                    }
                    op(
                        Category::Write,
                        &format!("build {what} into {}{emptied}", cx.show(out)),
                        "build",
                    )
                    .inputs(inputs)
                    .outputs(outputs)
                }
                None => {
                    op(Category::Other, &format!("build {what}{emptied}"), "build").inputs(inputs)
                }
            }
        }
        "publish" => {
            let what = match a.operands.as_slice() {
                [] => "the package".to_string(),
                files => list(files.iter().map(|w| cx.show(w)).collect()),
            };
            let to = if let Some(i) = a.value(&["--index"]) {
                format!(" to the index {}", q(&i.text))
            } else if let Some(u) = a.value(&["--publish-url"]) {
                format!(" to {}", u.text)
            } else {
                String::new()
            };
            let inputs = cx.targets(&a.operands);
            if dry {
                op(
                    Category::Other,
                    &format!("check what publishing {what}{to} would do"),
                    "publish (dry run)",
                )
                .inputs(inputs)
            } else {
                op(Category::Send, &format!("publish {what}{to}"), "publish").inputs(inputs)
            }
        }
        "venv" => {
            let replace = if a.on(&["--clear"], "--no-clear") {
                ", replacing an existing one"
            } else {
                ""
            };
            match a.operands.as_slice() {
                [dir] => op(
                    Category::Write,
                    &format!("create a virtual environment in {}{replace}", cx.show(dir)),
                    "create venv",
                )
                .outputs(vec![cx.target(dir)]),
                [] => op(
                    Category::Write,
                    &format!("create a virtual environment{replace}"),
                    "create venv",
                ),
                _ => return None,
            }
        }
        "init" => {
            let kind = if a.has(&["--script"]) {
                "a Python script"
            } else {
                "a Python project"
            };
            match a.operands.as_slice() {
                [file] if a.has(&["--script"]) => op(
                    Category::Write,
                    &format!("create the Python script {}", cx.show(file)),
                    "create script",
                )
                .outputs(vec![cx.target(file)]),
                [dir] => op(
                    Category::Write,
                    &format!("create {kind} in {}", cx.show(dir)),
                    "create project",
                )
                .outputs(vec![cx.target(dir)]),
                [] if !a.has(&["--script"]) => {
                    op(Category::Write, &format!("create {kind}"), "create project")
                }
                _ => return None,
            }
        }
        "format" => {
            // The words after `--` are ruff's own: not read here.
            if !none || a.flags.iter().any(|(f, _)| f == "--") {
                return None;
            }
            let check = a.has(&["--check", "--diff"]);
            if check {
                op(
                    Category::Other,
                    "check the formatting of the project with ruff",
                    "check formatting",
                )
            } else {
                op(Category::Edit, "format the project with ruff", "format")
            }
        }
        "check" if none => {
            let what = match of("") {
                w if w.is_empty() => "the project".to_string(),
                w => w.trim_start_matches(" of ").to_string(),
            };
            if a.has(&["--fix"]) {
                op(
                    Category::Edit,
                    &format!("type-check and fix {what} with ty"),
                    "type-check and fix",
                )
            } else {
                op(
                    Category::Other,
                    &format!("type-check {what} with ty"),
                    "type-check",
                )
            }
            .inputs(script_in())
        }
        "audit" if none => op(
            Category::Fetch,
            &format!(
                "check {} for known vulnerabilities",
                match of("") {
                    w if w.is_empty() => "the project's dependencies".to_string(),
                    w => format!("the dependencies{w}"),
                }
            ),
            "audit",
        )
        .inputs(script_in()),
        "pip compile" | "pip sync" | "pip install" | "pip uninstall" | "pip freeze"
        | "pip list" | "pip show" | "pip tree" | "pip check" => {
            uv_pip(cx, path.get(4..).unwrap_or_default(), a)?
        }
        "python list" if none => shown("list the Python versions", "list Pythons"),
        "python install" | "python upgrade" => {
            let versions = texts(&a.operands).join(", ");
            let verb = if path == "python install" {
                "install"
            } else {
                "upgrade"
            };
            let what = match (versions.is_empty(), verb) {
                (true, "install") => "Python".to_string(),
                (true, _) => "the installed Python versions".to_string(),
                (false, _) => format!("Python {versions}"),
            };
            op(
                Category::Fetch,
                &format!("{verb} {what}"),
                &format!("{verb} Python"),
            )
            .outputs(file_targets(cx, &a.values(&["--install-dir"])))
        }
        "python find" => {
            let versions = texts(&a.operands).join(", ");
            op(
                Category::Find,
                &format!("find a Python interpreter{}", suffix_space(&versions)),
                "find Python",
            )
            .inputs(script_in())
        }
        "python pin" => {
            let file = if a.has(&["--global"]) {
                "the global Python version pin"
            } else {
                "the Python version pin"
            };
            match a.operands.as_slice() {
                [] if a.has(&["--rm"]) => {
                    op(Category::Delete, &format!("remove {file}"), "unpin Python")
                }
                [] => shown(&format!("print {file}"), "Python pin"),
                [v] if !a.has(&["--rm"]) => op(
                    Category::Write,
                    &format!("pin the Python version to {}", v.text),
                    "pin Python",
                ),
                _ => return None,
            }
        }
        "python dir" | "tool dir" if none => {
            let what = match (path, a.has(&["--bin"])) {
                ("python dir", false) => "the uv Python installation folder",
                ("python dir", true) => "the uv Python executable folder",
                (_, false) => "the uv tools folder",
                (_, true) => "the uv tool executable folder",
            };
            shown(&format!("print {what}"), "dir")
        }
        "python uninstall" => {
            if a.has(&["--all"]) {
                op(
                    Category::Delete,
                    "uninstall all uv-managed Python versions",
                    "uninstall Python",
                )
            } else if none {
                return None;
            } else {
                op(
                    Category::Delete,
                    &format!("uninstall Python {}", texts(&a.operands).join(", ")),
                    "uninstall Python",
                )
            }
        }
        "python update-shell" | "tool update-shell" if none => op(
            Category::Edit,
            &format!(
                "add the uv {} folder to the PATH in the shell configuration",
                if path.starts_with("python") {
                    "Python"
                } else {
                    "tool"
                }
            ),
            "update shell",
        ),
        "cache dir" if none => shown("print the uv cache folder", "cache dir"),
        "cache size" if none => shown("show the size of the uv cache", "cache size"),
        "cache clean" if none => op(Category::Delete, "clear the uv cache", "clear cache"),
        "cache clean" => op(
            Category::Delete,
            &format!("remove {} from the uv cache", list(quoted(&a.operands))),
            "clear cache",
        ),
        "cache prune" if none => op(Category::Delete, "prune the uv cache", "prune cache"),
        "tool install" => {
            let [package] = a.operands.as_slice() else {
                return None;
            };
            let mut phrase = format!("install the tool {}", q(&package.text));
            if a.has(&["--editable"]) {
                phrase.push_str(" (editable)");
            }
            // The package the tool comes from, unless it only adds a version.
            if let Some(from) = a.value(&["--from"]).filter(|f| !is_version_of(f, package)) {
                phrase.push_str(&format!(" from {}", q(&from.text)));
            }
            let mut with = quoted(&a.values(&["--with", "--with-executables-from"]));
            let editable = a.values(&["--with-editable"]);
            with.extend(
                editable
                    .iter()
                    .map(|p| format!("the package in {}", cx.show(p))),
            );
            let files = a.values(&["--with-requirements"]);
            with.extend(
                files
                    .iter()
                    .map(|f| format!("the packages of {}", cx.show(f))),
            );
            if !with.is_empty() {
                phrase.push_str(&format!(", with {}", list(with)));
            }
            op(Category::Fetch, &phrase, "install tool").inputs(cx.targets(&files))
        }
        "tool upgrade" if a.has(&["--all"]) && none => {
            op(Category::Fetch, "upgrade all tools", "upgrade tools")
        }
        "tool upgrade" if !none => op(
            Category::Fetch,
            &format!("upgrade the tool {}", list(quoted(&a.operands))),
            "upgrade tool",
        ),
        "tool uninstall" if a.has(&["--all"]) && none => {
            op(Category::Delete, "uninstall all tools", "uninstall tools")
        }
        "tool uninstall" if !none => op(
            Category::Delete,
            &format!("uninstall the tool {}", list(quoted(&a.operands))),
            "uninstall tool",
        ),
        "tool list" if none => shown("list the installed tools", "list tools"),
        "tool audit" => {
            let what = if none {
                "the installed tools".to_string()
            } else {
                format!("the tool {}", list(quoted(&a.operands)))
            };
            op(
                Category::Fetch,
                &format!("check {what} for known vulnerabilities"),
                "audit",
            )
        }
        "self update" => {
            let to = match a.operands.as_slice() {
                [] => String::new(),
                [v] => format!(" to {}", v.text),
                _ => return None,
            };
            if dry {
                op(
                    Category::Other,
                    &format!("check what updating uv{to} would do"),
                    "update uv (dry run)",
                )
            } else {
                op(Category::Fetch, &format!("update uv{to}"), "update uv")
            }
        }
        "self version" if none => version_op("uv"),
        "auth login" | "auth logout" | "auth token" => {
            let [service] = a.operands.as_slice() else {
                return None;
            };
            let s = q(&service.text);
            match path {
                "auth login" => op(Category::Other, &format!("log in to {s} with uv"), "login"),
                "auth logout" => op(
                    Category::Other,
                    &format!("log out of {s} with uv"),
                    "logout",
                ),
                _ => shown(&format!("print the uv token for {s}"), "token"),
            }
        }
        "auth dir" if a.operands.len() <= 1 => {
            shown("print the uv credentials folder", "credentials dir")
        }
        "workspace list" if none => {
            let what = if a.has(&["--paths"]) {
                "the paths of the workspace members"
            } else {
                "the workspace members"
            };
            shown(&format!("list {what}"), "list members")
        }
        "workspace dir" if none => {
            let what = match a.value(&["--package"]) {
                Some(p) => format!("the folder of the workspace member {}", q(&p.text)),
                None => "the workspace folder".to_string(),
            };
            shown(&format!("print {what}"), "workspace dir")
        }
        // `--sync` installs the dependencies first.
        "workspace metadata" if none && a.has(&["--sync"]) => op(
            Category::Fetch,
            "install the dependencies and print the workspace metadata",
            "workspace metadata",
        )
        .inputs(script_in())
        .outputs(vec![Target::Stdout]),
        "workspace metadata" if none => {
            shown("print the workspace metadata", "workspace metadata").inputs(script_in())
        }
        _ => return None,
    })
}

/// A dry run of something that installs: nothing changes.
fn dry_run_op(phrase: &str, short: &str) -> Operation {
    let (verb, rest) = phrase.split_once(' ').unwrap_or((phrase, ""));
    let gerund = format!("{}ing", verb.strip_suffix('e').unwrap_or(verb));
    op(
        Category::Other,
        &format!("check what {gerund} {rest} would do"),
        &format!("{short} (dry run)"),
    )
}

fn suffix_space(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!(" {s}")
    }
}

/// `uv pip SUB`: `sub` without the `pip `.
fn uv_pip(cx: &Cx, sub: &str, a: &Args) -> Option<Operation> {
    let into = match (a.value(&["--target"]), a.value(&["--prefix"])) {
        (Some(d), _) | (None, Some(d)) => Some(d),
        (None, None) => None,
    };
    let into_phrase = into.map_or(String::new(), |d| format!(" into {}", cx.show(d)));
    let mut inputs: Vec<Target> = Vec::new();
    for name in [
        "--constraints",
        "--overrides",
        "--excludes",
        "--build-constraints",
    ] {
        inputs.extend(file_targets(cx, &a.values(&[name])));
    }
    let shown = |phrase: &str, short: &str| {
        op(Category::Print, phrase, short).outputs(vec![Target::Stdout])
    };
    Some(match sub {
        "install" => {
            let mut what = quoted(&a.operands);
            let editable = a.values(&["--editable"]);
            what.extend(
                editable
                    .iter()
                    .map(|w| format!("{} (editable)", q(&w.text))),
            );
            let requirements = a.values(&["--requirements"]);
            if !requirements.is_empty() {
                what.push(format!(
                    "the packages in {}",
                    list(requirements.iter().map(|w| cx.show(w)).collect())
                ));
            }
            if what.is_empty() {
                return None;
            }
            inputs.extend(file_targets(cx, &requirements));
            let from = a
                .value(&["--index-url", "--default-index"])
                .map_or_else(String::new, |u| format!(" from {}", u.text));
            let phrase = format!("install {}{from}{into_phrase}", list(what));
            if a.has(&["--dry-run"]) {
                return Some(dry_run_op(&phrase, "install").inputs(inputs));
            }
            op(Category::Fetch, &phrase, "install")
                .inputs(inputs)
                .outputs(into.map(|d| vec![cx.target(d)]).unwrap_or_default())
        }
        "sync" => {
            if a.operands.is_empty() {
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
            inputs.extend(a.operands.iter().map(|w| {
                if w.text == "-" {
                    cx.stdin_target()
                } else {
                    cx.target(w)
                }
            }));
            let phrase =
                format!("install exactly the packages in {sources}{into_phrase}, removing others");
            if a.has(&["--dry-run"]) {
                return Some(dry_run_op(&phrase, "sync packages").inputs(inputs));
            }
            op(Category::Fetch, &phrase, "sync packages")
                .inputs(inputs)
                .outputs(into.map(|d| vec![cx.target(d)]).unwrap_or_default())
        }
        "compile" => {
            if a.operands.is_empty() {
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
            inputs.extend(a.operands.iter().map(|w| {
                if w.text == "-" {
                    cx.stdin_target()
                } else {
                    cx.target(w)
                }
            }));
            let (to, outputs) = match a.value(&["--output-file"]) {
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
        "uninstall" => {
            let mut what = quoted(&a.operands);
            let requirements = a.values(&["--requirements"]);
            if !requirements.is_empty() {
                what.push(format!(
                    "the packages in {}",
                    list(requirements.iter().map(|w| cx.show(w)).collect())
                ));
            }
            if what.is_empty() {
                return None;
            }
            inputs.extend(file_targets(cx, &requirements));
            let from = into.map_or(String::new(), |d| format!(" from {}", cx.show(d)));
            let phrase = format!("uninstall {}{from}", list(what));
            if a.has(&["--dry-run"]) {
                return Some(dry_run_op(&phrase, "uninstall").inputs(inputs));
            }
            op(Category::Delete, &phrase, "uninstall").inputs(inputs)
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
            let notes = if a.has(&["--invert"]) {
                " (inverted)"
            } else {
                ""
            };
            shown(
                &format!("show the dependency tree of {of}{notes}"),
                "dependency tree",
            )
        }
        "list" | "freeze" if a.operands.is_empty() => {
            let what = if a.on(&["--outdated"], "--no-outdated") {
                "the outdated installed packages"
            } else {
                "the installed packages"
            };
            shown(
                &format!("list {what}{}", into_phrase.replacen(" into ", " in ", 1)),
                "list packages",
            )
        }
        "show" if !a.operands.is_empty() => shown(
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
        ),
        _ => return None,
    })
}

/// The table of `uv PATH`.
fn table(path: &str) -> Option<&'static str> {
    Some(match path {
        "add" => UV_ADD,
        "audit" => UV_AUDIT,
        "auth dir" => UV_AUTH_DIR,
        "auth login" => UV_AUTH_LOGIN,
        "auth logout" => UV_AUTH_LOGOUT,
        "auth token" => UV_AUTH_TOKEN,
        "build" => UV_BUILD,
        "cache clean" => UV_CACHE_CLEAN,
        "cache dir" => UV_CACHE_DIR,
        "cache prune" => UV_CACHE_PRUNE,
        "cache size" => UV_CACHE_SIZE,
        "check" => UV_CHECK,
        "export" => UV_EXPORT,
        "format" => UV_FORMAT,
        "init" => UV_INIT,
        "lock" => UV_LOCK,
        "pip check" => UV_PIP_CHECK,
        "pip compile" => UV_PIP_COMPILE,
        "pip freeze" => UV_PIP_FREEZE,
        "pip install" => UV_PIP_INSTALL,
        "pip list" => UV_PIP_LIST,
        "pip show" => UV_PIP_SHOW,
        "pip sync" => UV_PIP_SYNC,
        "pip tree" => UV_PIP_TREE,
        "pip uninstall" => UV_PIP_UNINSTALL,
        "publish" => UV_PUBLISH,
        "python dir" => UV_PYTHON_DIR,
        "python find" => UV_PYTHON_FIND,
        "python install" => UV_PYTHON_INSTALL,
        "python list" => UV_PYTHON_LIST,
        "python pin" => UV_PYTHON_PIN,
        "python uninstall" => UV_PYTHON_UNINSTALL,
        "python update-shell" => UV_PYTHON_UPDATE_SHELL,
        "python upgrade" => UV_PYTHON_UPGRADE,
        "remove" => UV_REMOVE,
        "self update" => UV_SELF_UPDATE,
        "self version" => UV_SELF_VERSION,
        "sync" => UV_SYNC,
        "tool audit" => UV_TOOL_AUDIT,
        "tool dir" => UV_TOOL_DIR,
        "tool install" => UV_TOOL_INSTALL,
        "tool list" => UV_TOOL_LIST,
        "tool uninstall" => UV_TOOL_UNINSTALL,
        "tool update-shell" => UV_TOOL_UPDATE_SHELL,
        "tool upgrade" => UV_TOOL_UPGRADE,
        "tree" => UV_TREE,
        "venv" => UV_VENV,
        "version" => UV_VERSION,
        "workspace dir" => UV_WORKSPACE_DIR,
        "workspace list" => UV_WORKSPACE_LIST,
        "workspace metadata" => UV_WORKSPACE_METADATA,
        _ => return None,
    })
}

// ------------------------------------------------------------------ option tables

/// uv's global options (`uv sync --help`).
macro_rules! uv_global {
    () => {
        "--quiet|-q --verbose|-v --color= --system-certs --offline --allow-insecure-host= \
        --no-progress --directory= --project= --config-file= --no-config --help|-h \
        --allow-python-downloads --isolated --native-tls --no-cache-dir --no-color \
        --no-installer-metadata --no-native-tls --no-offline --no-preview --no-system-certs \
        --preview --preview-feature= --preview-features= --python-fetch= --python-preference= \
        --trusted-host="
    };
}

/// uv's index options (`uv sync --help`).
macro_rules! uv_index {
    () => {
        "--index= --default-index= --index-url|-i= --extra-index-url= --find-links|-f= --no-index \
        --index-strategy= --keyring-provider="
    };
}

/// uv's resolver options (`uv sync --help`).
macro_rules! uv_resolver {
    () => {
        "--upgrade|-U --upgrade-package|-P= --upgrade-group= --resolution= --prerelease= \
        --prerelease-package= --fork-strategy= --exclude-newer= --exclude-newer-package= \
        --no-sources --no-sources-package="
    };
}

/// uv's installer options (`uv sync --help`).
macro_rules! uv_installer {
    () => {
        "--reinstall --reinstall-package= --link-mode= --compile-bytecode"
    };
}

/// uv's build options (`uv sync --help`).
macro_rules! uv_build {
    () => {
        "--config-setting|-C= --config-settings-package= --no-build-isolation \
        --no-build-isolation-package= --no-build --no-build-package= --no-binary \
        --no-binary-package= --require-build-hashes --no-require-build-hashes"
    };
}

/// uv's cache options (`uv sync --help`).
macro_rules! uv_cache {
    () => {
        "--no-cache|-n --cache-dir="
    };
}

/// uv's python options (`uv sync --help`).
macro_rules! uv_python {
    () => {
        "--managed-python --no-managed-python --no-python-downloads"
    };
}

/// `uv add --help` (uv 0.13.15), hidden options tried.
const UV_ADD: &str = concat!(
    "--requirements|-r= --constraints|-c= --marker|-m= --dev --optional= --group= --editable \
    --raw --bounds= --rev= --tag= --branch= --lfs --extra= --no-sync --locked --frozen --active \
    --package= --script= --workspace --no-workspace --no-install-project --no-install-workspace \
    --no-install-local --no-install-package= --no-cache|-n --cache-dir= --refresh \
    --refresh-package= --python|-p= --managed-python --no-managed-python --no-python-downloads \
    --binary --build --build-isolation --compile --constraint= --no-active --no-compile \
    --no-compile-bytecode --no-editable --no-editable-package= --no-frozen --no-locked \
    --no-refresh --no-reinstall --no-upgrade --raw-sources --requirement=",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_installer!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// `uv audit --help` (uv 0.13.15), hidden options tried.
const UV_AUDIT: &str = concat!(
    "--no-extra= --no-dev --no-group= --no-default-groups --only-group= --only-dev --locked \
    --frozen --output-format= --ignore= --ignore-until-fixed= --service-format= --service-url= \
    --script= --python-version= --python-platform= --no-build --no-build-package= --no-binary \
    --no-binary-package= --require-build-hashes --no-require-build-hashes --config-setting|-C= \
    --config-settings-package= --no-build-isolation --no-build-isolation-package= --link-mode= \
    --binary --build --build-isolation --no-frozen --no-locked --no-upgrade",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv auth dir --help` (uv 0.13.15), hidden options tried.
const UV_AUTH_DIR: &str = concat!(uv_cache!(), " ", uv_python!(), " ", uv_global!());

/// `uv auth login --help` (uv 0.13.15), hidden options tried.
const UV_AUTH_LOGIN: &str = concat!(
    "--username|-u= --password= --token|-t=",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv auth logout --help` (uv 0.13.15), hidden options tried.
const UV_AUTH_LOGOUT: &str = concat!(
    "--username|-u=",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv auth token --help` (uv 0.13.15), hidden options tried.
const UV_AUTH_TOKEN: &str = concat!(
    "--username|-u=",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv build --help` (uv 0.13.15), hidden options tried.
const UV_BUILD: &str = concat!(
    "--package= --all-packages --out-dir|-o= --sdist --wheel --no-build-logs --force-pep517 \
    --clear --no-create-gitignore --build-constraints|-b= --require-hashes --no-verify-hashes \
    --python|-p= --managed-python --no-managed-python --no-python-downloads --link-mode= \
    --no-cache|-n --cache-dir= --refresh --refresh-package= --all --binary --build \
    --build-constraint= --build-isolation --build-logs --create-gitignore --no-refresh \
    --no-require-hashes --no-upgrade --verify-hashes",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// `uv cache clean --help` (uv 0.13.15), hidden options tried.
const UV_CACHE_CLEAN: &str = concat!(
    "--force",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv cache dir --help` (uv 0.13.15), hidden options tried.
const UV_CACHE_DIR: &str = concat!(uv_cache!(), " ", uv_python!(), " ", uv_global!());

/// `uv cache prune --help` (uv 0.13.15), hidden options tried.
const UV_CACHE_PRUNE: &str = concat!(
    "--ci --force",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv cache size --help` (uv 0.13.15), hidden options tried.
const UV_CACHE_SIZE: &str = concat!(
    "--output-format= --human|-H",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv check --help` (uv 0.13.15), hidden options tried.
const UV_CHECK: &str = concat!(
    "--fix --all-packages --package= --script= --extra= --all-extras --no-extra= --no-dev \
    --only-dev --group= --no-group= --no-default-groups --only-group= --all-groups --locked \
    --frozen --no-sync --no-install-project --isolated --python|-p= --ty-version= --no-project \
    --no-cache|-n --cache-dir= --refresh --refresh-package= --binary --build --build-isolation \
    --compile --dev --no-all-extras --no-compile --no-compile-bytecode --no-frozen --no-locked \
    --no-refresh --no-reinstall --no-upgrade --show-version",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_installer!(),
    " ",
    uv_build!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv export --help` (uv 0.13.15), hidden options tried.
const UV_EXPORT: &str = concat!(
    "--format= --all-packages --package= --prune= --extra= --all-extras --no-extra= --no-dev \
    --only-dev --group= --no-group= --no-default-groups --only-group= --all-groups --no-annotate \
    --no-header --emit-index-url --emit-find-links --no-editable --no-editable-package= \
    --no-hashes --output-file|-o= --no-emit-project --no-emit-workspace --no-emit-local \
    --no-emit-package= --locked --frozen --script= --link-mode= --no-cache|-n --cache-dir= \
    --refresh --refresh-package= --python|-p= --managed-python --no-managed-python \
    --no-python-downloads --annotate --binary --build --build-isolation --dev --editable \
    --hashes --header --no-all-extras --no-emit-find-links --no-emit-index-url --no-frozen \
    --no-install-local --no-install-package= --no-install-project --no-install-workspace \
    --no-locked --no-refresh --no-upgrade",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// `uv format --help` (uv 0.13.15), hidden options tried.
const UV_FORMAT: &str = concat!(
    "--check --diff --version= --exclude-newer= --no-project --show-version",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv init --help` (uv 0.13.15), hidden options tried.
const UV_INIT: &str = concat!(
    "--name= --bare --package --no-package --app --lib --script --description= --no-description \
    --vcs= --build-backend= --no-readme --author-from= --no-pin-python --no-workspace \
    --python|-p= --managed-python --no-managed-python --no-python-downloads --no-project \
    --pin-python",
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv lock --help` (uv 0.13.15), hidden options tried.
const UV_LOCK: &str = concat!(
    "--check --check-exists --dry-run --script= --link-mode= --no-cache|-n --cache-dir= --refresh \
    --refresh-package= --python|-p= --managed-python --no-managed-python --no-python-downloads \
    --binary --build --build-isolation --frozen --locked --no-frozen --no-locked --no-refresh \
    --no-upgrade",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// `uv pip check --help` (uv 0.13.15), hidden options tried.
const UV_PIP_CHECK: &str = concat!(
    "--system --python-version= --python-platform= --cert= --python|-p= --managed-python \
    --no-managed-python --no-python-downloads --no-system",
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv pip compile --help` (uv 0.13.15), hidden options tried.
const UV_PIP_COMPILE: &str = concat!(
    "--constraints|-c= --overrides= --excludes= --build-constraints|-b= --require-build-hashes \
    --extra= --all-extras --group= --cert= --no-deps --output-file|-o= --format= \
    --no-strip-extras --no-strip-markers --no-annotate --no-header --annotation-style= \
    --custom-compile-command= --system --generate-hashes --no-build --no-binary= --only-binary= \
    --python-platform= --universal --no-emit-package= --emit-index-url --emit-find-links \
    --emit-build-options --emit-index-annotation --torch-backend= --config-setting|-C= \
    --config-settings-package= --no-build-isolation --no-build-isolation-package= --link-mode= \
    --no-cache|-n --cache-dir= --refresh --refresh-package= --python|-p= --python-version= \
    --managed-python --no-managed-python --no-python-downloads --annotate --build \
    --build-constraint= --build-isolation --config= --constraint= --deps \
    --emit-marker-expression --exclude= --header --no-all-extras --no-emit-build-options \
    --no-emit-find-links --no-emit-index-annotation --no-emit-index-url \
    --no-emit-marker-expression --no-generate-hashes --no-refresh --no-require-build-hashes \
    --no-system --no-universal --no-upgrade --override= --strip-extras --strip-markers",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_global!()
);

/// `uv pip freeze --help` (uv 0.13.15), hidden options tried.
const UV_PIP_FREEZE: &str = concat!(
    "--exclude-editable --exclude= --strict --path= --system --target|-t= --prefix= --cert= \
    --python|-p= --managed-python --no-managed-python --no-python-downloads --no-strict \
    --no-system",
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv pip install --help` (uv 0.13.15), hidden options tried.
const UV_PIP_INSTALL: &str = concat!(
    "--requirements|-r= --editable|-e= --no-editable --no-editable-package= --constraints|-c= \
    --overrides= --excludes= --build-constraints|-b= --extra= --all-extras --cert= --group= \
    --no-deps --require-hashes --no-verify-hashes --require-build-hashes --system \
    --break-system-packages --no-break-system-packages --target|-t= --prefix= --no-build \
    --no-binary= --only-binary= --python-version= --python-platform= --exact --strict --dry-run \
    --check --output-format= --torch-backend= --user --config-setting|-C= \
    --config-settings-package= --no-build-isolation --no-build-isolation-package= --no-cache|-n \
    --cache-dir= --refresh --refresh-package= --python|-p= --managed-python --no-managed-python \
    --no-python-downloads --build --build-constraint= --build-isolation --compile --constraint= \
    --deps --exclude= --inexact --no-all-extras --no-compile --no-compile-bytecode --no-exact \
    --no-refresh --no-reinstall --no-require-build-hashes --no-require-hashes --no-strict \
    --no-system --no-upgrade --override= --requirement= --verify-hashes",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_installer!(),
    " ",
    uv_global!()
);

/// `uv pip list --help` (uv 0.13.15), hidden options tried.
const UV_PIP_LIST: &str = concat!(
    "--editable|-e --exclude-editable --exclude= --format= --outdated --strict --cert= --system \
    --target|-t= --prefix= --exclude-newer= --exclude-newer-package= --python|-p= \
    --managed-python --no-managed-python --no-python-downloads --no-outdated --no-strict \
    --no-system",
    " ",
    uv_index!(),
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv pip show --help` (uv 0.13.15), hidden options tried.
const UV_PIP_SHOW: &str = concat!(
    "--strict --files|-f --system --target|-t= --prefix= --cert= --python|-p= --managed-python \
    --no-managed-python --no-python-downloads --no-strict --no-system",
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv pip sync --help` (uv 0.13.15), hidden options tried.
const UV_PIP_SYNC: &str = concat!(
    "--constraints|-c= --build-constraints|-b= --extra= --all-extras --group= --cert= \
    --require-hashes --no-verify-hashes --require-build-hashes --system --break-system-packages \
    --no-break-system-packages --target|-t= --prefix= --no-build --no-binary= --only-binary= \
    --allow-empty-requirements --no-allow-empty-requirements --python-version= \
    --python-platform= --strict --dry-run --check --output-format= --torch-backend= \
    --config-setting|-C= --config-settings-package= --no-build-isolation --exclude-newer= \
    --exclude-newer-package= --no-sources --no-sources-package= --no-cache|-n --cache-dir= \
    --refresh --refresh-package= --python|-p= --managed-python --no-managed-python \
    --no-python-downloads --build --build-constraint= --build-isolation --compile --config= \
    --constraint= --no-all-extras --no-compile --no-compile-bytecode --no-refresh --no-reinstall \
    --no-require-build-hashes --no-require-hashes --no-strict --no-system --user --verify-hashes",
    " ",
    uv_index!(),
    " ",
    uv_installer!(),
    " ",
    uv_global!()
);

/// `uv pip tree --help` (uv 0.13.15), hidden options tried.
const UV_PIP_TREE: &str = concat!(
    "--show-version-specifiers --depth|-d= --prune= --package= --no-dedupe --invert --outdated \
    --show-sizes --strict --cert= --system --exclude-newer= --exclude-newer-package= \
    --python|-p= --managed-python --no-managed-python --no-python-downloads --no-strict \
    --no-system",
    " ",
    uv_index!(),
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv pip uninstall --help` (uv 0.13.15), hidden options tried.
const UV_PIP_UNINSTALL: &str = concat!(
    "--requirements|-r= --keyring-provider= --system --break-system-packages \
    --no-break-system-packages --target|-t= --prefix= --dry-run --cert= --python|-p= \
    --managed-python --no-managed-python --no-python-downloads --no-system --requirement=",
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv publish --help` (uv 0.13.15), hidden options tried.
const UV_PUBLISH: &str = concat!(
    "--index= --username|-u= --password|-p= --token|-t= --trusted-publishing= --keyring-provider= \
    --publish-url= --check-url= --dry-run --no-attestations",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv python dir --help` (uv 0.13.15), hidden options tried.
const UV_PYTHON_DIR: &str = concat!(
    "--bin",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv python find --help` (uv 0.13.15), hidden options tried.
const UV_PYTHON_FIND: &str = concat!(
    "--no-project --system --script= --show-version --resolve-links --python-downloads-json-url= \
    --no-system",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv python install --help` (uv 0.13.15), hidden options tried.
const UV_PYTHON_INSTALL: &str = concat!(
    "--install-dir|-i= --no-bin --no-registry --mirror= --pypy-mirror= --graalpy-mirror= \
    --pyodide-mirror= --python-downloads-json-url= --reinstall|-r --force|-f --upgrade|-U \
    --default --compile-bytecode --bin --compile --no-compile --no-compile-bytecode --registry",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv python list --help` (uv 0.13.15), hidden options tried.
const UV_PYTHON_LIST: &str = concat!(
    "--all-versions --all-platforms --all-arches --only-installed --only-downloads --show-urls \
    --output-format= --python-downloads-json-url=",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv python pin --help` (uv 0.13.15), hidden options tried.
const UV_PYTHON_PIN: &str = concat!(
    "--resolved --no-project --global --rm --python-downloads-json-url= --no-resolved \
    --no-workspace",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv python uninstall --help` (uv 0.13.15), hidden options tried.
const UV_PYTHON_UNINSTALL: &str = concat!(
    "--install-dir|-i= --all",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv python update-shell --help` (uv 0.13.15), hidden options tried.
const UV_PYTHON_UPDATE_SHELL: &str = concat!(uv_cache!(), " ", uv_python!(), " ", uv_global!());

/// `uv python upgrade --help` (uv 0.13.15), hidden options tried.
const UV_PYTHON_UPGRADE: &str = concat!(
    "--install-dir|-i= --mirror= --pypy-mirror= --graalpy-mirror= --pyodide-mirror= \
    --reinstall|-r --python-downloads-json-url= --compile-bytecode --compile --no-compile \
    --no-compile-bytecode",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv remove --help` (uv 0.13.15), hidden options tried.
const UV_REMOVE: &str = concat!(
    "--dev --optional= --group= --no-sync --active --locked --frozen --package= --script= \
    --no-cache|-n --cache-dir= --refresh --refresh-package= --python|-p= --managed-python \
    --no-managed-python --no-python-downloads --binary --build --build-isolation --compile \
    --no-active --no-compile --no-compile-bytecode --no-frozen --no-locked --no-refresh \
    --no-reinstall --no-upgrade",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_installer!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// `uv self update --help` (uv 0.13.15), hidden options tried.
const UV_SELF_UPDATE: &str = concat!(
    "--token= --dry-run",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv self version --help` (uv 0.13.15), hidden options tried.
const UV_SELF_VERSION: &str = concat!(
    "--short --output-format=",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv sync --help` (uv 0.13.15), hidden options tried.
const UV_SYNC: &str = concat!(
    "--extra= --output-format= --all-extras --no-extra= --no-dev --only-dev --group= --no-group= \
    --no-default-groups --only-group= --all-groups --no-editable --no-editable-package= \
    --inexact --active --no-install-project --no-install-workspace --no-install-local \
    --no-install-package= --locked --frozen --dry-run --all-packages --package= --script= \
    --python-platform= --check --no-cache|-n --cache-dir= --refresh --refresh-package= \
    --python|-p= --managed-python --no-managed-python --no-python-downloads --binary --build \
    --build-isolation --compile --dev --editable --exact --no-active --no-all-extras --no-check \
    --no-compile --no-compile-bytecode --no-exact --no-frozen --no-locked --no-refresh \
    --no-reinstall --no-upgrade",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_installer!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// `uv tool audit --help` (uv 0.13.15), hidden options tried.
const UV_TOOL_AUDIT: &str = concat!(
    "--all --output-format= --ignore= --ignore-until-fixed= --service-format= --service-url=",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv tool dir --help` (uv 0.13.15), hidden options tried.
const UV_TOOL_DIR: &str = concat!(
    "--bin",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv tool install --help` (uv 0.13.15), hidden options tried.
const UV_TOOL_INSTALL: &str = concat!(
    "--with|-w= --with-requirements= --editable|-e --with-editable= --with-executables-from= \
    --constraints|-c= --overrides= --excludes= --build-constraints|-b= --force --lfs \
    --python-platform= --torch-backend= --no-cache|-n --cache-dir= --refresh --refresh-package= \
    --python|-p= --managed-python --no-managed-python --no-python-downloads --binary --build \
    --build-constraint= --build-isolation --compile --constraint= --exclude= --from= \
    --no-compile --no-compile-bytecode --no-refresh --no-reinstall --no-upgrade --override=",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_installer!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// `uv tool list --help` (uv 0.13.15), hidden options tried.
const UV_TOOL_LIST: &str = concat!(
    "--show-paths --show-version-specifiers --show-with --show-extras --show-python --outdated \
    --exclude-newer= --exclude-newer-package= --managed-python --no-managed-python --no-outdated \
    --no-python-downloads",
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv tool uninstall --help` (uv 0.13.15), hidden options tried.
const UV_TOOL_UNINSTALL: &str = concat!(
    "--all",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv tool update-shell --help` (uv 0.13.15), hidden options tried.
const UV_TOOL_UPDATE_SHELL: &str = concat!(uv_cache!(), " ", uv_python!(), " ", uv_global!());

/// `uv tool upgrade --help` (uv 0.13.15), hidden options tried.
const UV_TOOL_UPGRADE: &str = concat!(
    "--all --python-platform= --python|-p= --managed-python --no-managed-python \
    --no-python-downloads --resolution= --prerelease= --prerelease-package= --fork-strategy= \
    --exclude-newer= --exclude-newer-package= --no-sources --no-sources-package= \
    --config-setting|-C= --config-setting-package= --no-build-isolation \
    --no-build-isolation-package= --no-build --no-build-package= --no-binary \
    --no-binary-package= --require-build-hashes --no-require-build-hashes --binary --build \
    --build-isolation --compile --no-compile --no-compile-bytecode --no-reinstall --upgrade \
    --upgrade-group= --upgrade-package=",
    " ",
    uv_index!(),
    " ",
    uv_installer!(),
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv tree --help` (uv 0.13.15), hidden options tried.
const UV_TREE: &str = concat!(
    "--universal --format= --depth|-d= --prune= --package= --no-dedupe --invert --outdated \
    --show-sizes --no-dev --only-dev --group= --no-group= --no-default-groups --only-group= \
    --all-groups --locked --frozen --script= --python-version= --python-platform= --no-build \
    --no-build-package= --no-binary --no-binary-package= --require-build-hashes \
    --no-require-build-hashes --config-setting|-C= --config-settings-package= \
    --no-build-isolation --no-build-isolation-package= --link-mode= --python|-p= \
    --managed-python --no-managed-python --no-python-downloads --binary --build \
    --build-isolation --dev --no-frozen --no-locked --no-upgrade",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_cache!(),
    " ",
    uv_global!()
);

/// `uv venv --help` (uv 0.13.15), hidden options tried.
const UV_VENV: &str = concat!(
    "--no-project --seed --clear|-c --force --allow-existing --prompt= --system-site-packages \
    --relocatable --link-mode= --python|-p= --managed-python --no-managed-python \
    --no-python-downloads --exclude-newer= --exclude-newer-package= --refresh --refresh-package= \
    --no-cache|-n --cache-dir= --no-clear --no-refresh --no-relocatable --no-seed --no-system \
    --no-workspace --system",
    " ",
    uv_index!(),
    " ",
    uv_global!()
);

/// `uv version --help` (uv 0.13.15), hidden options tried.
const UV_VERSION: &str = concat!(
    "--bump= --dry-run --short --output-format= --no-sync --active --locked --frozen --package= \
    --no-cache|-n --cache-dir= --refresh --refresh-package= --python|-p= --managed-python \
    --no-managed-python --no-python-downloads --binary --build --build-isolation --compile \
    --no-active --no-compile --no-compile-bytecode --no-frozen --no-locked --no-refresh \
    --no-reinstall --no-upgrade",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_installer!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// `uv workspace dir --help` (uv 0.13.15), hidden options tried.
const UV_WORKSPACE_DIR: &str = concat!(
    "--package=",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv workspace list --help` (uv 0.13.15), hidden options tried.
const UV_WORKSPACE_LIST: &str = concat!(
    "--paths --scripts",
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " ",
    uv_global!()
);

/// `uv workspace metadata --help` (uv 0.13.15), hidden options tried.
const UV_WORKSPACE_METADATA: &str = concat!(
    "--output-version= --script= --locked --frozen --sync --exact --active --link-mode= \
    --no-cache|-n --cache-dir= --refresh --refresh-package= --python|-p= --managed-python \
    --no-managed-python --no-python-downloads --binary --build --build-isolation --no-frozen \
    --no-locked --no-refresh --no-upgrade",
    " ",
    uv_index!(),
    " ",
    uv_resolver!(),
    " ",
    uv_build!(),
    " ",
    uv_global!()
);

/// uv before its subcommand: the global options and `--version`.
const UV_TOP: &str = concat!(
    uv_global!(),
    " ",
    uv_cache!(),
    " ",
    uv_python!(),
    " --version|-V"
);

/// Between `uv pip` (`tool`, `python`, …) and its subcommand: the global options.
const UV_GROUP: &str = concat!(uv_global!(), " ", uv_cache!(), " ", uv_python!());
