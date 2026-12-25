//! The Python package managers besides uv: poetry, pdm and pixi. `poetry run` and
//! `pixi exec` are runners (`runner.rs`); `pdm run NAME` and `pixi run NAME` run a script
//! or task of the project when it has one of that name, so they are described here.

use super::pyopts::{self, ARGPARSE, CLAP, CLEO};
use super::python::{asked, asked_help, file_targets, in_dir, opts};
use super::*;

pub(super) fn is_tool(name: &str) -> bool {
    matches!(name, "poetry" | "pdm" | "pixi")
}

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "poetry" => poetry(cx),
        "pdm" => pdm(cx),
        "pixi" => pixi(cx),
        _ => None,
    }
}

/// "check what installing … would do".
fn dry(phrase: &str, short: &str) -> Operation {
    let (verb, rest) = phrase.split_once(' ').unwrap_or((phrase, ""));
    let gerund = format!("{}ing", verb.strip_suffix('e').unwrap_or(verb));
    op(
        Category::Other,
        &format!("check what {gerund} {rest} would do"),
        &format!("{short} (dry run)"),
    )
}

fn shown(phrase: &str, short: &str) -> Operation {
    op(Category::Print, phrase, short).outputs(vec![Target::Stdout])
}

/// "the dependency group `dev`", "the dev dependencies", "the dependencies".
fn group_of(group: Option<&Word>, dev: bool) -> String {
    match group {
        Some(g) => format!("the dependency group {}", q(&g.text)),
        None if dev => "the dev dependencies".to_string(),
        None => "the dependencies".to_string(),
    }
}

// ------------------------------------------------------------------ poetry

/// `poetry list` (poetry 2.5; cleo): the options every command takes, before or after
/// its name.
macro_rules! poetry_global {
    () => {
        "--help|-h --quiet|-q --version|-V --ansi --no-ansi --no-interaction|-n \
         --no-plugins --no-cache --project|-P= --directory|-C= --verbose|-v"
    };
}

const POETRY: &str = poetry_global!();

/// The commands of two words.
const POETRY_GROUPS: &[&str] = &["env", "cache", "self", "python", "source", "debug"];

/// The version bump rules of `poetry version`.
const POETRY_BUMPS: &[&str] = &[
    "major",
    "minor",
    "patch",
    "premajor",
    "preminor",
    "prepatch",
    "prerelease",
];

fn poetry(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, POETRY, CLEO)?;
    if let Some(o) = asked(&global, "poetry", "poetry") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let mut rest = cx.args.get(at + 1..).unwrap_or_default();
    let mut path = sub.to_string();
    if POETRY_GROUPS.contains(&sub) {
        let (a, at) = pyopts::before_operand(rest, POETRY, CLEO)?;
        if !a.flags.is_empty() {
            return None;
        }
        path = format!("{sub} {}", rest.get(at)?.text);
        rest = rest.get(at + 1..).unwrap_or_default();
    }
    let a = opts!(
        rest,
        poetry_table(&path)?,
        CLEO,
        "poetry",
        &format!("poetry {path}")
    );
    let dir = a
        .value(&["--directory"])
        .or_else(|| global.value(&["--directory"]));
    let mut o = in_dir(cx, dir, |cx| poetry_command(cx, &path, &a))?;
    // `-P DIR`: the project there (the paths stay relative to the current folder).
    if let Some(p) = a
        .value(&["--project"])
        .or_else(|| global.value(&["--project"]))
    {
        o.phrase
            .push_str(&format!(", for the project in {}", p.text));
    }
    Some(o)
}

fn poetry_command(cx: &Cx, path: &str, a: &Args) -> Option<Operation> {
    let none = a.operands.is_empty();
    let dry_run = a.has(&["--dry-run"]);
    let names = list(quoted(&a.operands));
    let group = group_of(a.value(&["--group"]), a.has(&["--dev"]));
    Some(match path {
        "install" | "sync" if none => {
            let phrase = if path == "sync" || a.has(&["--sync"]) {
                "install exactly the locked dependencies with poetry, removing others"
            } else {
                "install the project's dependencies with poetry"
            };
            if dry_run {
                dry(phrase, "install")
            } else {
                op(Category::Fetch, phrase, "install dependencies")
            }
        }
        "add" | "remove" if !none => {
            let phrase = if path == "add" {
                format!("add {names} to {group} with poetry")
            } else {
                format!("remove {names} from {group} with poetry")
            };
            if dry_run {
                dry(&phrase, path)
            } else {
                op(Category::Edit, &phrase, &format!("{path} dependency"))
            }
        }
        "lock" if none => op(Category::Edit, "update the lock file with poetry", "lock"),
        "update" => {
            let phrase = if none {
                "upgrade the dependencies with poetry".to_string()
            } else {
                format!("upgrade {names} with poetry")
            };
            if dry_run {
                dry(&phrase, "upgrade")
            } else if a.has(&["--lock"]) {
                op(
                    Category::Edit,
                    &phrase.replacen(" with poetry", " in the lock file with poetry", 1),
                    "upgrade",
                )
            } else {
                op(Category::Fetch, &phrase, "upgrade")
            }
        }
        "build" if none => {
            let clean = a.has(&["--clean"]);
            let emptied = if clean { " (emptied first)" } else { "" };
            match a.value(&["--output"]) {
                Some(out) => {
                    let mut outputs = vec![cx.target(out)];
                    if clean {
                        outputs.push(cx.emptied(out));
                    }
                    op(
                        Category::Write,
                        &format!(
                            "build the package with poetry into {}{emptied}",
                            cx.show(out)
                        ),
                        "build",
                    )
                    .outputs(outputs)
                }
                None => op(
                    Category::Other,
                    &format!("build the package with poetry{emptied}"),
                    "build",
                ),
            }
        }
        "publish" if none => {
            let to = a.value(&["--repository"]).map_or(String::new(), |r| {
                format!(" to the repository {}", q(&r.text))
            });
            let what = if a.has(&["--build"]) {
                "build and publish the package"
            } else {
                "publish the package"
            };
            let phrase = format!("{what}{to} with poetry");
            let inputs = file_targets(cx, &a.values(&["--dist-dir"]));
            if dry_run {
                dry(&phrase, "publish").inputs(inputs)
            } else {
                op(Category::Send, &phrase, "publish").inputs(inputs)
            }
        }
        "show" => match a.operands.as_slice() {
            [] if a.has(&["--tree"]) => shown("show the dependency tree", "dependency tree"),
            [] if a.has(&["--outdated"]) => {
                shown("list the outdated installed packages", "list packages")
            }
            [] => shown("list the installed packages", "list packages"),
            [p] => shown(&format!("show the package {}", q(&p.text)), "show package"),
            _ => return None,
        },
        "version" => match a.operands.as_slice() {
            [] => shown("print the project version", "version"),
            [v] => {
                let phrase = if POETRY_BUMPS.contains(&v.text.as_str()) {
                    format!("bump the project version ({})", v.text)
                } else if !v.dynamic {
                    format!("set the project version to {}", v.text)
                } else {
                    return None;
                };
                if dry_run {
                    shown(
                        &format!(
                            "show what {} would give",
                            phrase
                                .replacen("bump", "bumping", 1)
                                .replacen("set", "setting", 1)
                        ),
                        "version (dry run)",
                    )
                } else {
                    op(Category::Edit, &phrase, "set version")
                }
            }
            _ => return None,
        },
        "check" if none => op(
            Category::Other,
            "check the project configuration with poetry",
            "check",
        ),
        "new" => match a.operands.as_slice() {
            [dir] => op(
                Category::Write,
                &format!("create a Python project in {}", cx.show(dir)),
                "new project",
            )
            .outputs(vec![cx.target(dir)]),
            _ => return None,
        },
        "init" if none => op(
            Category::Write,
            "create a pyproject.toml with poetry",
            "init",
        ),
        "env info" if none => shown("show the poetry environment", "env info"),
        "env list" if none => shown("list the poetry environments", "env list"),
        "env remove" if a.has(&["--all"]) && none => op(
            Category::Delete,
            "remove the poetry environments",
            "remove env",
        ),
        "env remove" if !none => op(
            Category::Delete,
            &format!(
                "remove the poetry environments of {}",
                texts(&a.operands).join(", ")
            ),
            "remove env",
        ),
        "env use" => match a.operands.as_slice() {
            [py] => op(
                Category::Write,
                &format!("use a poetry environment with Python {}", q(&py.text)),
                "env use",
            ),
            _ => return None,
        },
        "cache clear" => match a.operands.as_slice() {
            [c] => op(
                Category::Delete,
                &format!("clear the poetry cache {}", q(&c.text)),
                "clear cache",
            ),
            _ => return None,
        },
        "self update" => {
            let to = match a.operands.as_slice() {
                [] => String::new(),
                [v] => format!(" to {}", v.text),
                _ => return None,
            };
            if dry_run {
                dry(&format!("update poetry{to}"), "update")
            } else {
                op(
                    Category::Fetch,
                    &format!("update poetry{to}"),
                    "update poetry",
                )
            }
        }
        _ => return None,
    })
}

// ------------------------------------------------------------------ pdm

/// `pdm --help` (pdm 2.29; argparse): the options before the command.
const PDM: &str = "--help|-h --version|-V --config|-c= --verbose|-v --quiet|-q --no-cache \
    --ignore-python|-I --pep582=* --non-interactive|-n";

const PDM_GROUPS: &[&str] = &["venv", "python", "py", "cache", "self", "plugin"];

fn pdm(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, PDM, ARGPARSE)?;
    if let Some(o) = asked(&global, "pdm", "pdm") {
        return Some(o);
    }
    let sub = match cx.args.get(at)?.text.as_str() {
        "py" => "python",
        "plugin" => "self",
        s => s,
    };
    let mut rest = cx.args.get(at + 1..).unwrap_or_default();
    let mut path = sub.to_string();
    if PDM_GROUPS.contains(&sub) {
        let (a, at) = pyopts::before_operand(rest, "--help|-h --verbose|-v --quiet|-q", ARGPARSE)?;
        if !a.flags.is_empty() {
            return None;
        }
        path = format!("{sub} {}", rest.get(at)?.text);
        rest = rest.get(at + 1..).unwrap_or_default();
    }
    let table = pdm_table(&path)?;
    let what = format!("pdm {path}");
    if path == "run" {
        // The options stand before the script; the words after it are its own.
        let (a, at) = pyopts::before_operand(rest, table, ARGPARSE)?;
        if let Some(o) = asked(&a, "pdm", &what) {
            return Some(o);
        }
        if a.has(&["--list"]) {
            return (at == rest.len()).then(|| shown("list the pdm scripts", "list scripts"));
        }
        let words: Vec<&str> = rest.get(at..)?.iter().map(|w| w.text.as_str()).collect();
        if words.is_empty() || rest[at].dynamic {
            return None;
        }
        let mut o = op(
            Category::RunCode,
            &format!("run {} with pdm", q(&words.join(" "))),
            "pdm run",
        );
        if let Some(d) = a.value(&["--working-dir"]) {
            o.phrase.push_str(&format!(", in {}", d.text));
        }
        return project_notes(cx, &a, o);
    }
    let a = pyopts::read(rest, table, ARGPARSE)?;
    // `pdm show --version` shows the package's version.
    let special = if path == "show" {
        asked_help(&a, &what)
    } else {
        asked(&a, "pdm", &what)
    };
    if let Some(o) = special {
        return Some(o);
    }
    let none = a.operands.is_empty();
    let dry_run = a.has(&["--dry-run"]);
    let names = list(quoted(&a.operands));
    let group = group_of(a.value(&["--group"]), a.has(&["--dev"]));
    let o = match path.as_str() {
        "install" | "sync" if none => {
            if path == "install" && a.has(&["--check"]) {
                return Some(op(
                    Category::Other,
                    "check that the lock file is up to date",
                    "check lock file",
                ));
            }
            let phrase = match (path.as_str(), a.has(&["--clean", "--only-keep"])) {
                ("install", _) => "install the project's dependencies with pdm",
                (_, true) => "install the locked dependencies with pdm, removing others",
                (_, false) => "install the locked dependencies with pdm",
            };
            if dry_run {
                dry(phrase, "install")
            } else {
                op(Category::Fetch, phrase, "install dependencies")
            }
        }
        "add" | "remove" if !none || !a.values(&["--editable"]).is_empty() => {
            let mut names = quoted(&a.operands);
            names.extend(
                a.values(&["--editable"])
                    .iter()
                    .map(|w| format!("{} (editable)", q(&w.text))),
            );
            let names = list(names);
            let phrase = if path == "add" {
                format!("add {names} to {group} with pdm")
            } else {
                format!("remove {names} from {group} with pdm")
            };
            if dry_run {
                dry(&phrase, &path)
            } else {
                op(Category::Edit, &phrase, &format!("{path} dependency"))
            }
        }
        "lock" if none && a.has(&["--check"]) => op(
            Category::Other,
            "check that the lock file is up to date",
            "check lock file",
        ),
        "lock" if none => op(Category::Edit, "update the lock file with pdm", "lock"),
        "update" => {
            let phrase = if none {
                "upgrade the dependencies with pdm".to_string()
            } else {
                format!("upgrade {names} with pdm")
            };
            if dry_run {
                dry(&phrase, "upgrade")
            } else {
                op(Category::Fetch, &phrase, "upgrade")
            }
        }
        // pdm removes the folder first (`do_build`: `shutil.rmtree(dest)`).
        "build" if none => {
            let clean = !a.has(&["--no-clean"]);
            let emptied = if clean { " (emptied first)" } else { "" };
            match a.value(&["--dest"]) {
                Some(out) => {
                    let mut outputs = vec![cx.target(out)];
                    if clean {
                        outputs.push(cx.emptied(out));
                    }
                    op(
                        Category::Write,
                        &format!("build the package with pdm into {}{emptied}", cx.show(out)),
                        "build",
                    )
                    .outputs(outputs)
                }
                None => op(
                    Category::Other,
                    &format!("build the package with pdm{emptied}"),
                    "build",
                ),
            }
        }
        "publish" if none => {
            let what = if a.has(&["--no-build"]) {
                "publish the package"
            } else {
                "build and publish the package"
            };
            let to = a
                .value(&["--repository"])
                .map_or(String::new(), |r| format!(" to {}", q(&r.text)));
            op(Category::Send, &format!("{what}{to} with pdm"), "publish")
        }
        "export" if none => match a.value(&["--output"]) {
            Some(out) => op(
                Category::Write,
                &format!("export the locked dependencies to {}", cx.show(out)),
                "export",
            )
            .outputs(vec![cx.target(out)]),
            None => shown("print the locked dependencies as requirements", "export"),
        },
        "list" if none => shown("list the installed packages", "list packages"),
        "outdated" => shown("list the outdated installed packages", "list packages"),
        "show" => match a.operands.as_slice() {
            [] => shown("show the project's package information", "show"),
            [p] => shown(&format!("show the package {}", q(&p.text)), "show package"),
            _ => return None,
        },
        "info" if none => shown("show the pdm project information", "info"),
        // A template (`pdm init minimal`, `--copier`, `--cookiecutter`) is fetched and runs.
        "init" if none && !a.has(&["--copier", "--cookiecutter"]) => {
            op(Category::Write, "create a pyproject.toml with pdm", "init")
        }
        "new" => match a.operands.as_slice() {
            [dir] => op(
                Category::Write,
                &format!("create a Python project in {}", cx.show(dir)),
                "new project",
            )
            .outputs(vec![cx.target(dir)]),
            _ => return None,
        },
        "use" => match a.operands.as_slice() {
            [py] => op(
                Category::Write,
                &format!("use Python {} for the project", q(&py.text)),
                "use Python",
            ),
            _ => return None,
        },
        "venv create" => op(
            Category::Write,
            "create a pdm virtual environment",
            "create venv",
        ),
        "venv list" if none => shown("list the pdm virtual environments", "list venvs"),
        "venv remove" => match a.operands.as_slice() {
            [env] => op(
                Category::Delete,
                &format!("remove the pdm virtual environment {}", q(&env.text)),
                "remove venv",
            ),
            _ => return None,
        },
        "python install" if !none => op(
            Category::Fetch,
            &format!("install Python {}", texts(&a.operands).join(", ")),
            "install Python",
        ),
        "python list" if none => shown("list the Python versions pdm manages", "list Pythons"),
        "python remove" if !none => op(
            Category::Delete,
            &format!("uninstall Python {}", texts(&a.operands).join(", ")),
            "uninstall Python",
        ),
        "cache clear" => op(Category::Delete, "clear the pdm cache", "clear cache"),
        "self update" if none => op(Category::Fetch, "update pdm", "update pdm"),
        _ => return None,
    };
    project_notes(cx, &a, o)
}

/// pdm's `-p DIR` (another project; a file named relative to the current folder may be
/// meant relative to it: unknown then), `-g` (the global project), `-L FILE` (another
/// lock file, read, and written by the commands that lock).
fn project_notes(cx: &Cx, a: &Args, mut o: Operation) -> Option<Operation> {
    if let Some(p) = a.value(&["--project"]) {
        if !o.outputs.iter().all(|t| matches!(t, Target::Stdout)) {
            return None;
        }
        o.phrase
            .push_str(&format!(", for the project in {}", p.text));
    } else if a.has(&["--global"]) {
        o.phrase.push_str(", for the global project");
    }
    let locks = file_targets(cx, &a.values(&["--lockfile"]));
    if matches!(o.category, Category::Edit | Category::Fetch) {
        o.outputs.extend(locks.iter().cloned());
    }
    o.inputs.extend(locks);
    Some(o)
}

// ------------------------------------------------------------------ pixi

/// pixi's global options (pixi CLI reference, 2026-12; not installed here).
const PIXI: &str = "--help|-h --verbose|-v --quiet|-q --color= --no-progress --version|-V";

/// The config options most pixi commands take.
macro_rules! pixi_config {
    () => {
        "--no-config --config-file= --auth-file= --concurrent-downloads= \
         --concurrent-solves= --pinning-strategy= --pypi-keyring-provider= \
         --run-post-link-scripts --no-symbolic-links --no-hard-links --no-ref-links \
         --offline=? --tls-no-verify --tls-root-certs= --use-environment-activation-cache \
         --help|-h --verbose|-v --quiet|-q --color= --no-progress"
    };
}

const PIXI_RUN: &str = concat!(
    "--executable|-x --experimental --environment|-e= --platform|-p= --clean-env \
     --skip-deps --templated --dry-run|-n --force-activate --no-completions --no-install \
     --frozen --locked --as-is --manifest-path|-m= --workspace|-w= --script|-s= ",
    pixi_config!()
);

const PIXI_ADD: &str = concat!(
    "--pypi --platform|-p= --feature|-f= --environment|-e= --path= --editable --index= \
     --git|-g= --branch= --tag= --rev= --subdirectory= --no-install --frozen --locked \
     --manifest-path|-m= --workspace|-w= --script|-s= ",
    pixi_config!()
);

const PIXI_REMOVE: &str = concat!(
    "--pypi --platform|-p= --feature|-f= --environment|-e= --git|-g= --branch= --tag= \
     --rev= --subdirectory= --no-install --frozen --locked --manifest-path|-m= \
     --workspace|-w= --script|-s= ",
    pixi_config!()
);

const PIXI_INSTALL: &str = concat!(
    "--environment|-e= --all|-a --platform|-p= --skip= --skip-with-deps= --only= --frozen \
     --locked --manifest-path|-m= --workspace|-w= --script|-s= ",
    pixi_config!()
);

const PIXI_SHELL: &str = concat!(
    "--environment|-e= --change-ps1= --force-activate --no-completions --no-install \
     --frozen --locked --as-is --manifest-path|-m= --workspace|-w= ",
    pixi_config!()
);

const PIXI_GLOBAL_INSTALL: &str = concat!(
    "--path= --build-backend= --package= --channel|-c= --platform|-p= --environment|-e= \
     --expose= --with= --force-reinstall --no-shortcuts --git= --branch= --tag= --rev= \
     --subdirectory= ",
    pixi_config!()
);

fn pixi(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, PIXI, CLAP)?;
    if let Some(o) = asked(&global, "pixi", "pixi") {
        return Some(o);
    }
    let sub = match cx.args.get(at)?.text.as_str() {
        "a" => "add",
        "rm" => "remove",
        "i" => "install",
        "r" => "run",
        "g" => "global",
        s => s,
    };
    let rest = cx.args.get(at + 1..).unwrap_or_default();
    let env = |a: &Args| {
        a.value(&["--environment"])
            .map_or(String::new(), |e| format!(" {}", q(&e.text)))
    };
    let what = format!("pixi {sub}");
    Some(match sub {
        "run" => {
            // The options stand before the task; the words after it are the task's.
            let (a, at) = pyopts::before_operand(rest, PIXI_RUN, CLAP)?;
            if let Some(o) = asked(&a, "pixi", &what) {
                return Some(o);
            }
            let words: Vec<&str> = rest.get(at..)?.iter().map(|w| w.text.as_str()).collect();
            if words.is_empty() || rest[at].dynamic {
                return None;
            }
            let phrase = format!(
                "run {} in the pixi environment{}",
                q(&words.join(" ")),
                env(&a)
            );
            if a.has(&["--dry-run"]) {
                shown(
                    &format!(
                        "show what {} would do",
                        phrase.replacen("run", "running", 1)
                    ),
                    "run (dry run)",
                )
            } else {
                pixi_where(cx, &a, op(Category::RunCode, &phrase, "pixi run"))
            }
        }
        "add" | "remove" => {
            let table = if sub == "add" { PIXI_ADD } else { PIXI_REMOVE };
            let a = opts!(rest, table, CLAP, "pixi", &what);
            if a.operands.is_empty() {
                return None;
            }
            let names = list(quoted(&a.operands));
            let pypi = if a.has(&["--pypi"]) { " (PyPI)" } else { "" };
            let phrase = if sub == "add" {
                format!("add {names} to the pixi dependencies{pypi}")
            } else {
                format!("remove {names} from the pixi dependencies{pypi}")
            };
            pixi_where(
                cx,
                &a,
                op(Category::Edit, &phrase, &format!("{sub} dependency")),
            )
        }
        "install" => {
            let a = opts!(rest, PIXI_INSTALL, CLAP, "pixi", &what);
            if !a.operands.is_empty() {
                return None;
            }
            let what = if a.has(&["--all"]) {
                "all pixi environments".to_string()
            } else {
                format!("the pixi environment{}", env(&a))
            };
            pixi_where(
                cx,
                &a,
                op(Category::Fetch, &format!("install {what}"), "install"),
            )
        }
        "shell" => {
            let a = opts!(rest, PIXI_SHELL, CLAP, "pixi", &what);
            if !a.operands.is_empty() {
                return None;
            }
            pixi_where(
                cx,
                &a,
                op(
                    Category::RunCode,
                    &format!("start a shell in the pixi environment{}", env(&a)),
                    "shell",
                ),
            )
        }
        "global" => {
            if rest.first()?.text != "install" {
                return None;
            }
            let a = opts!(
                rest.get(1..).unwrap_or_default(),
                PIXI_GLOBAL_INSTALL,
                CLAP,
                "pixi",
                "pixi global install"
            );
            if a.operands.is_empty() {
                return None;
            }
            op(
                Category::Fetch,
                &format!("install {} globally with pixi", list(quoted(&a.operands))),
                "global install",
            )
        }
        _ => return None,
    })
}

/// pixi's `-m FILE` (the manifest, read), `-w NAME` (a registered workspace), `-s FILE`
/// (a script's inline manifest, read): where the command works.
fn pixi_where(cx: &Cx, a: &Args, mut o: Operation) -> Operation {
    if let Some(m) = a.value(&["--manifest-path"]) {
        o.phrase
            .push_str(&format!(", for the workspace of {}", cx.show(m)));
        o.inputs.push(cx.target(m));
    } else if let Some(w) = a.value(&["--workspace"]) {
        o.phrase
            .push_str(&format!(", for the workspace {}", q(&w.text)));
    }
    if let Some(sc) = a.value(&["--script"]) {
        o.phrase
            .push_str(&format!(", for the script {}", cx.show(sc)));
        o.inputs.push(cx.target(sc));
    }
    o
}

// ------------------------------------------------------------------ option tables

/// `poetry COMMAND --help` (poetry 2.5) with [`poetry_global`]'s options.
fn poetry_table(sub: &str) -> Option<&'static str> {
    Some(match sub {
        "add" => concat!(
            "--group|-G= --dev|-D --editable|-e --extras|-E= --optional= --python= \
            --platform= --markers= --source= --allow-prereleases --dry-run --lock",
            " ",
            poetry_global!()
        ),
        "build" => concat!(
            "--format|-f= --clean --local-version|-l= --output|-o= --config-settings|-c=",
            " ",
            poetry_global!()
        ),
        "check" => concat!("--lock --strict", " ", poetry_global!()),
        "install" => concat!(
            "--without= --with= --only= --sync --no-root --no-directory --dry-run \
            --extras|-E= --all-extras --all-groups --only-root --compile",
            " ",
            poetry_global!()
        ),
        "sync" => concat!(
            "--without= --with= --only= --no-root --no-directory --dry-run --extras|-E= \
            --all-extras --all-groups --only-root --compile",
            " ",
            poetry_global!()
        ),
        "lock" => concat!("--regenerate", " ", poetry_global!()),
        "remove" => concat!(
            "--group|-G= --dev|-D --dry-run --lock",
            " ",
            poetry_global!()
        ),
        "update" => concat!(
            "--without= --with= --only= --sync --dry-run --lock",
            " ",
            poetry_global!()
        ),
        "show" => concat!(
            "--without= --with= --only= --tree|-t --why --latest|-l --outdated|-o --all|-a \
            --top-level|-T --no-truncate --format|-f=",
            " ",
            poetry_global!()
        ),
        "version" => concat!("--short|-s --dry-run --next-phase", " ", poetry_global!()),
        "publish" => concat!(
            "--repository|-r= --username|-u= --password|-p= --cert= --client-cert= \
            --dist-dir= --build --dry-run --skip-existing",
            " ",
            poetry_global!()
        ),
        "new" => concat!(
            "--interactive|-i --name= --src --flat --readme= --description= --author= \
            --python= --dependency= --dev-dependency= --license|-l=",
            " ",
            poetry_global!()
        ),
        "init" => concat!(
            "--name= --description= --author= --python= --dependency= --dev-dependency= \
            --license|-l=",
            " ",
            poetry_global!()
        ),
        "env info" => concat!("--path|-p --executable|-e", " ", poetry_global!()),
        "env list" => concat!("--full-path", " ", poetry_global!()),
        "env remove" => concat!("--all", " ", poetry_global!()),
        "env use" => concat!("", " ", poetry_global!()),
        "cache clear" => concat!("--all", " ", poetry_global!()),
        "self update" => concat!("--preview --dry-run", " ", poetry_global!()),
        _ => return None,
    })
}

/// `pdm COMMAND --help` (pdm 2.29).
fn pdm_table(sub: &str) -> Option<&'static str> {
    Some(match sub {
        "add" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --lockfile|-L= \
            --frozen-lockfile|--no-lock --override= --pre|--prerelease --stable \
            --unconstrained|-u --dry-run --venv=* --skip|-k= --dev|-d --group|-G= --no-sync \
            --save-compatible --save-safe-compatible --save-wildcard --save-exact \
            --save-minimum --update-reuse --update-eager --update-all \
            --update-reuse-installed --editable|-e= --no-editable --no-self --fail-fast|-x \
            --no-isolation --config-setting|-C="
        }
        "install" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --override= \
            --dry-run --lockfile|-L= --frozen-lockfile|--no-lock --skip|-k= --venv=* --check \
            --plugins --group|--with|-G= --without= --no-default --dev|-d --prod|--production \
            --no-editable --no-self --fail-fast|-x --no-isolation --config-setting|-C="
        }
        "lock" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --lockfile|-L= \
            --no-isolation --config-setting|-C= --override= --skip|-k= --refresh --check \
            --update-reuse --update-reuse-installed --exclude-newer= \
            --exclude-newer-override=+ --group|--with|-G= --without= --no-default --dev|-d \
            --prod|--production --strategy|-S= --no-cross-platform --static-urls \
            --no-static-urls --python= --platform= --implementation= --append"
        }
        "remove" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --dry-run \
            --lockfile|-L= --override= --frozen-lockfile|--no-lock --skip|-k= --venv=* \
            --dev|-d --group|-G= --no-sync --no-editable --no-self --fail-fast|-x \
            --no-isolation --config-setting|-C="
        }
        "sync" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --dry-run \
            --lockfile|-L= --skip|-k= --clean --only-keep|--clean-unselected --venv=* \
            --reinstall|-r --group|--with|-G= --without= --no-default --dev|-d \
            --prod|--production --no-editable --no-self --fail-fast|-x --no-isolation \
            --config-setting|-C="
        }
        "update" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --lockfile|-L= \
            --frozen-lockfile|--no-lock --override= --pre|--prerelease --stable \
            --unconstrained|-u --skip|-k= --venv=* --top|-t --dry-run|--outdated --no-sync \
            --group|--with|-G= --without= --no-default --dev|-d --prod|--production \
            --no-editable --no-self --fail-fast|-x --no-isolation --config-setting|-C= \
            --save-compatible --save-safe-compatible --save-wildcard --save-exact \
            --save-minimum --update-reuse --update-eager --update-all \
            --update-reuse-installed"
        }
        "build" => {
            "--help|-h --verbose|-v --quiet|-q --project|-p= --no-isolation --skip|-k= \
            --config-setting|-C= --no-sdist --no-wheel --dest|-d= --no-clean"
        }
        "publish" => {
            "--help|-h --verbose|-v --quiet|-q --project|-p= --skip|-k= --repository|-r= \
            --username|-u= --password|-P= --sign|-S --identity|-i= --comment|-c= --no-build \
            --dest|-d= --skip-existing --no-verify-ssl|--no-very-ssl --ca-certs="
        }
        "export" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --lockfile|-L= \
            --format|-f= --no-hashes|--without-hashes --no-markers --no-extras --output|-o= \
            --pyproject --expandvars --self --editable-self --group|--with|-G= --without= \
            --no-default --dev|-d --prod|--production"
        }
        "list" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --venv=* --freeze \
            --tree|--graph --reverse|-r --resolve --fields= --sort= --csv --json --markdown \
            --include= --exclude="
        }
        "outdated" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --venv=* --json \
            --include-sub"
        }
        "show" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --venv=* --name \
            --version --summary --license --platform --keywords"
        }
        "info" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --venv=* --python \
            --where --packages --env --json"
        }
        "init" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --skip|-k= --copier \
            --cookiecutter --overwrite|-r --non-interactive|-n --python= --dist|--lib \
            --backend= --license= --name= --project-version= --no-git"
        }
        "new" => {
            "--help|-h --verbose|-v --quiet|-q --skip|-k= --overwrite|-r --non-interactive|-n \
            --python= --dist|--lib --backend= --license= --name= --project-version= --no-git"
        }
        "run" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --skip|-k= --venv=* \
            --list|-l --json|-j --site-packages|-s --recreate --env= --env-file= \
            --working-dir="
        }
        "use" => {
            "--help|-h --verbose|-v --quiet|-q --global|-g --project|-p= --skip|-k= \
            --first|-f --auto-install-min --auto-install-max --ignore-remembered|-i \
            --no-version-file --venv="
        }
        "venv create" => {
            "--help|-h --verbose|-v --quiet|-q --with|-w= --force|-f --name|-n= --with-pip"
        }
        "venv list" => "--help|-h --verbose|-v --quiet|-q",
        "venv remove" => "--help|-h --verbose|-v --quiet|-q --yes|-y",
        "python install" => "--help|-h --verbose|-v --quiet|-q --list|-l --min",
        "python list" => "--help|-h --verbose|-v --quiet|-q",
        "python remove" => "--help|-h --verbose|-v --quiet|-q",
        "cache clear" => "--help|-h --verbose|-v --quiet|-q",
        "self update" => {
            "--help|-h --verbose|-v --quiet|-q --head --pre --no-frozen-deps --pip-args="
        }
        _ => return None,
    })
}
