//! deno: a runtime with subcommands (`deno run`, `test`, `fmt`, `task`, `compile`, …);
//! `deno main.ts` is `deno run main.ts`. Options from `deno <command> --help` (deno
//! 2.9.9, clap): options before the script or task, the words after it are its own.

use super::jsargs::{self, COMMANDER, Style};
use super::*;
use crate::ir::Details;

/// clap without options after the first operand (deno's `trailing_var_arg`).
const TRAILING: Style = Style {
    permute: false,
    ..COMMANDER
};

pub(super) fn deno(cx: &Cx) -> Option<Operation> {
    // Before the command: deno's global options (and `run`'s, for `deno -A main.ts`).
    let a = jsargs::read(cx.args, DENO_TOP, TRAILING)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    let first = *a.operands.first()?;
    let at = cx.args.iter().position(|w| std::ptr::eq(w, first))?;
    if first.dynamic {
        return None;
    }
    let after = &cx.args[at + 1..];
    let sub = first.text.as_str();
    // Before a command only deno's global options; `run`'s before a script.
    let bare = is_script(sub);
    let global = a
        .flags
        .iter()
        .all(|(f, _)| matches!(f.as_str(), "--quiet" | "--log-level" | "--unstable"));
    if !bare && !global {
        return None;
    }
    if bare {
        return run(cx, &a, &cx.args[at..], "run");
    }
    match sub {
        "run" | "serve" | "watch" => {
            let table = if sub == "serve" { DENO_SERVE } else { DENO_RUN };
            let own = jsargs::read(after, table, TRAILING)?;
            if own.has(&["--help"]) {
                return Some(super::super::system::help_op(&format!("deno {sub}")));
            }
            let start = own
                .operands
                .first()
                .and_then(|s| after.iter().position(|w| std::ptr::eq(w, *s)))?;
            run(cx, &own, &after[start..], sub)
        }
        "task" => task(cx, after),
        "eval" => eval(cx, after),
        _ => command(cx, sub, after),
    }
}

/// A word that names a script to run (`main.ts`, `./x`, a URL, `npm:pkg`), not a command
/// or a task.
fn is_script(word: &str) -> bool {
    word.contains(['/', '.', ':'])
}

/// `deno run SCRIPT ARGS…`, `deno serve`, `deno watch`, `deno SCRIPT`: `words` starts
/// at the script.
fn run(cx: &Cx, a: &Args, words: &[Word], sub: &str) -> Option<Operation> {
    let (script, args) = words.split_first()?;
    let rest = with_args(args);
    let t = script.text.as_str();
    let remote = t.starts_with("http://") || t.starts_with("https://");
    let package = ["npm:", "jsr:"].iter().any(|p| t.starts_with(p));
    let watch = a.has(&["--watch", "--hmr"]) || sub == "watch";
    let mut phrase = if remote {
        format!("fetch and run the script {}{rest}", q(t))
    } else if package {
        format!("run the package {}{rest}", q(t))
    } else if is_script(t) {
        let what = if sub == "serve" {
            "start the server of"
        } else {
            "run the JavaScript script"
        };
        format!("{what} {}{rest}", cx.show(script))
    } else {
        // `deno run dev`: a task of deno.json, or a file of that name.
        format!("run the task {} (or the script of that name){rest}", q(t))
    };
    if sub == "serve" && (remote || package) {
        phrase = phrase.replacen("run", "serve", 1);
    }
    if watch {
        phrase.push_str(" in watch mode");
    }
    phrase.push_str(&permissions(a));
    let mut o =
        op(Category::RunCode, &phrase, &format!("run {}", script.text)).details(Details::Code {
            language: "javascript".into(),
            source: None,
        });
    if is_script(t) && !remote && !package {
        o.inputs = vec![cx.target(script)];
    }
    loading(&mut o, &a.values(&["--preload", "--require"]));
    o.inputs.extend(env_files(cx, a));
    Some(o)
}

/// The files `--env-file` reads (`.env` without a value).
fn env_files(cx: &Cx, a: &Args) -> Vec<Target> {
    a.flags
        .iter()
        .filter(|(f, _)| f == "--env-file")
        .map(|(_, v)| match v {
            Some(w) => cx.target(w),
            None => implied(cx, ".env"),
        })
        .collect()
}

/// ", with all permissions", ", allowed to read and write files".
fn permissions(a: &Args) -> String {
    if a.has(&["--allow-all"]) {
        return ", with all permissions".into();
    }
    let what: Vec<String> = [
        ("--allow-read", "read files"),
        ("--allow-write", "write files"),
        ("--allow-net", "use the network"),
        ("--allow-env", "read the environment"),
        ("--allow-run", "run programs"),
        ("--allow-sys", "read system information"),
        ("--allow-ffi", "load native libraries"),
        ("--allow-import", "import remote modules"),
    ]
    .iter()
    .filter(|(name, _)| a.has(&[name]))
    .map(|(_, what)| what.to_string())
    .collect();
    if what.is_empty() {
        return String::new();
    }
    format!(", allowed to {}", list(what))
}

/// `deno task [NAME [ARGS…]]`.
fn task(cx: &Cx, after: &[Word]) -> Option<Operation> {
    let a = jsargs::read(after, DENO_TASK, TRAILING)?;
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op("deno task"));
    }
    let mut here = String::new();
    if let Some(f) = a.value(&["--filter"]) {
        here.push_str(&format!(
            " in the workspace members matching {}",
            q(&f.text)
        ));
    } else if a.has(&["--recursive"]) {
        here.push_str(" in every workspace member");
    }
    if let Some(d) = a.value(&["--cwd"]) {
        here.push_str(&format!(" in {}", cx.show(d)));
    }
    let Some((name, args)) = a.operands.split_first() else {
        return Some(
            op(
                Category::Print,
                &format!("list the deno tasks{here}"),
                "list tasks",
            )
            .outputs(vec![Target::Stdout]),
        );
    };
    if name.dynamic || a.has(&["--eval"]) {
        return None;
    }
    let args: Vec<Word> = args.iter().map(|w| (*w).clone()).collect();
    Some(op(
        Category::RunCode,
        &format!(
            "run the deno task {}{here}{}",
            q(&name.text),
            with_args(&args)
        ),
        &format!("run {}", q(&name.text)),
    ))
}

/// `deno eval CODE`.
fn eval(cx: &Cx, after: &[Word]) -> Option<Operation> {
    let a = jsargs::read(after, DENO_EVAL, TRAILING)?;
    let code = *a.operands.first()?;
    let _ = cx;
    let lang = if a
        .value(&["--ext"])
        .is_some_and(|e| e.text.starts_with("ts"))
    {
        "TypeScript"
    } else {
        "JavaScript"
    };
    let n = code.text.trim_end_matches('\n').lines().count().max(1);
    let phrase = if n == 1 && code.text.trim().chars().count() <= 60 {
        format!("run {lang}: {}", q(&code.text))
    } else {
        format!(
            "run {lang} code ({})",
            if n == 1 {
                "1 line".to_string()
            } else {
                format!("{n} lines")
            }
        )
    };
    Some(
        op(
            Category::RunCode,
            &format!("{phrase}{}", permissions(&a)),
            &format!("run {lang}"),
        )
        .details(Details::Code {
            language: lang.to_lowercase(),
            source: Some(code.text.clone()),
        }),
    )
}

/// The other commands, with their options anywhere.
fn command(cx: &Cx, sub: &str, after: &[Word]) -> Option<Operation> {
    let table = match sub {
        "test" => DENO_TEST,
        "bench" => DENO_BENCH,
        "fmt" => DENO_FMT,
        "lint" => DENO_LINT,
        "check" => DENO_CHECK,
        "compile" => DENO_COMPILE,
        "bundle" => DENO_BUNDLE,
        "cache" => DENO_CACHE,
        "install" | "i" => DENO_INSTALL,
        "add" => DENO_ADD,
        "remove" | "rm" => DENO_REMOVE,
        "uninstall" => DENO_UNINSTALL,
        "outdated" => DENO_OUTDATED,
        "update" => DENO_UPDATE,
        "publish" => DENO_PUBLISH,
        "init" => DENO_INIT,
        "create" => DENO_CREATE,
        "info" => DENO_INFO,
        "doc" => DENO_DOC,
        "coverage" => DENO_COVERAGE,
        "upgrade" => DENO_UPGRADE,
        "clean" => DENO_CLEAN,
        "repl" => DENO_REPL,
        "jupyter" => DENO_JUPYTER,
        "why" => DENO_WHY,
        "list" => DENO_LIST,
        "audit" => DENO_AUDIT,
        _ => return None,
    };
    // `compile` and `create` pass the words after the script / template on.
    let style = if matches!(sub, "compile" | "create" | "install" | "i") {
        TRAILING
    } else {
        COMMANDER
    };
    let a = jsargs::read(after, table, style)?;
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op(&format!("deno {sub}")));
    }
    let rest = &a.operands;
    // Words after `--` go to the tests (`deno test -- --flag`); for the other commands
    // they are files or packages too (`deno fmt -- -x.ts`).
    let files: Vec<&Word> = match after.iter().position(|w| w.text == "--") {
        Some(i) if matches!(sub, "test" | "bench") => rest
            .iter()
            .copied()
            .filter(|w| after[..i].iter().any(|x| std::ptr::eq(x, *w)))
            .collect(),
        _ => rest.clone(),
    };
    Some(match sub {
        "test" | "bench" => {
            if a.has(&["--doc"]) && sub == "test" && files.is_empty() {
                return None;
            }
            let mut extra = Vec::new();
            if a.has(&["--update-snapshots"]) {
                extra.push("updating the snapshots".to_string());
            }
            if a.has(&["--coverage"]) {
                extra.push("with coverage".into());
            }
            let mut phrase = Tests {
                what: if sub == "test" {
                    "the Deno tests"
                } else {
                    "the Deno benchmarks"
                },
                prep: "in",
                filters: files.iter().map(|w| cx.show(w)).collect(),
                matching: a.value(&["--filter"]).map(|w| w.text.clone()),
                watch: a.has(&["--watch"]),
                extra: (!extra.is_empty()).then(|| extra.join(", ")),
            }
            .op();
            phrase.phrase.push_str(&permissions(&a));
            phrase.inputs = cx.targets(&files);
            loading(&mut phrase, &a.values(&["--preload", "--require"]));
            phrase.inputs.extend(env_files(cx, &a));
            phrase
        }
        "fmt" => {
            if files.iter().any(|w| w.text == "-") {
                return None;
            }
            format(cx, "deno", &files, a.has(&["--check"]))
        }
        "lint" => {
            if a.has(&["--rules"]) {
                return Some(
                    op(Category::Print, "list the deno lint rules", "list rules")
                        .outputs(vec![Target::Stdout]),
                );
            }
            if files.iter().any(|w| w.text == "-") {
                return None;
            }
            lint(cx, "deno", &files, a.has(&["--fix"]))
        }
        "check" => type_check(cx, "deno", &files, None),
        "compile" => {
            let (script, _) = files.split_first()?;
            let out = a.value(&["--output"]);
            let mut o = op(
                Category::Write,
                &format!(
                    "compile {} into an executable{}",
                    cx.show(script),
                    out.map(|o| format!(" {}", cx.show(o))).unwrap_or_default()
                ),
                "compile",
            )
            .inputs(vec![cx.target(script)]);
            o.outputs = out.map(|o| cx.target(o)).into_iter().collect();
            o
        }
        "bundle" => {
            // `--external a b` takes every word up to the next option.
            if files.is_empty() || after.iter().any(|w| w.text == "--") {
                return None;
            }
            let out = a.value(&["--output"]).or_else(|| a.value(&["--outdir"]));
            let mut o = op(
                if out.is_some() {
                    Category::Write
                } else {
                    Category::Other
                },
                &format!(
                    "bundle {} with deno{}",
                    list(files.iter().map(|w| cx.show(w)).collect()),
                    out.map(|o| format!(" into {}", cx.show(o)))
                        .unwrap_or_default()
                ),
                "bundle",
            )
            .inputs(cx.targets(&files));
            o.outputs = match out {
                Some(o) => vec![cx.target(o)],
                None => vec![Target::Stdout],
            };
            o
        }
        "cache" if !files.is_empty() => op(
            Category::Fetch,
            &format!(
                "download the dependencies of {}",
                list(files.iter().map(|w| cx.show(w)).collect())
            ),
            "cache",
        ),
        "install" | "i" if a.has(&["--entrypoint"]) => {
            // deno refuses `--entrypoint` with `--global`.
            if files.is_empty() || a.has(&["--global"]) {
                return None;
            }
            op(
                Category::Fetch,
                &format!(
                    "install the dependencies of {}",
                    list(files.iter().map(|w| cx.show(w)).collect())
                ),
                "install",
            )
            .inputs(cx.targets(&files))
        }
        "install" | "i" => {
            if a.has(&["--global"]) {
                let (pkg, _) = files.split_first()?;
                op(
                    Category::Fetch,
                    &format!("install {} as a global command", q(&pkg.text)),
                    "install",
                )
            } else {
                install(&files)
            }
        }
        "add" if !files.is_empty() => {
            let mut o = install(&files);
            if a.has(&["--dev"]) {
                o.phrase.push_str(if files.len() == 1 {
                    " as a dev dependency"
                } else {
                    " as dev dependencies"
                });
            }
            o
        }
        "remove" | "rm" if !files.is_empty() => op(
            Category::Edit,
            &format!("remove {} from the dependencies", list(quoted(&files))),
            "remove dependency",
        ),
        "uninstall" if !files.is_empty() => {
            if a.has(&["--global"]) {
                op(
                    Category::Delete,
                    &format!("uninstall the global command {}", list(quoted(&files))),
                    "uninstall",
                )
            } else {
                op(
                    Category::Edit,
                    &format!("remove {} from the dependencies", list(quoted(&files))),
                    "remove dependency",
                )
            }
        }
        "outdated" if a.has(&["--update"]) => update(&files),
        "outdated" => outdated(&files),
        "update" => update(&files),
        "publish" => {
            if a.has(&["--dry-run"]) {
                op(
                    Category::Other,
                    "check what publishing the package to JSR would do",
                    "publish (dry run)",
                )
            } else {
                op(Category::Send, "publish the package to JSR", "publish")
            }
        }
        "init" => {
            if a.has(&["--npm"]) {
                let (pkg, args) = files.split_first()?;
                let name = format!("create-{}", pkg.text);
                let args: Vec<Word> = args.iter().map(|w| (*w).clone()).collect();
                op(
                    Category::RunCode,
                    &format!(
                        "run the project initializer {}{}",
                        q(&name),
                        with_args(&args)
                    ),
                    &format!("run {}", q(&name)),
                )
            } else {
                match files.as_slice() {
                    [] => op(Category::Write, "create a Deno project", "create project"),
                    [dir] => op(
                        Category::Write,
                        &format!("create a Deno project in {}", cx.show(dir)),
                        "create project",
                    )
                    .outputs(vec![cx.target(dir)]),
                    _ => return None,
                }
            }
        }
        "create" => {
            let (template, args) = files.split_first()?;
            let args: Vec<Word> = args.iter().map(|w| (*w).clone()).collect();
            op(
                Category::RunCode,
                &format!(
                    "create a project from the template {}{}",
                    q(&template.text),
                    with_args(&args)
                ),
                "create project",
            )
        }
        "info" => match files.as_slice() {
            [] => op(Category::Print, "show the Deno cache folders", "info")
                .outputs(vec![Target::Stdout]),
            [m] => op(
                Category::Print,
                &format!("show the dependencies of {}", cx.show(m)),
                "info",
            )
            .outputs(vec![Target::Stdout]),
            _ => return None,
        },
        "doc" => {
            let what = if files.is_empty() {
                "the built-in APIs".to_string()
            } else {
                list(files.iter().map(|w| cx.show(w)).collect())
            };
            match (a.has(&["--html"]), a.value(&["--output"])) {
                (true, out) => {
                    let dir = out.map(|o| cx.show(o)).unwrap_or_else(|| "docs".into());
                    let mut o = op(
                        Category::Write,
                        &format!("write the HTML documentation of {what} into {dir}"),
                        "doc",
                    );
                    o.outputs = vec![out.map_or_else(|| implied(cx, "docs"), |o| cx.target(o))];
                    o
                }
                (false, _) => op(
                    Category::Print,
                    &format!("show the documentation of {what}"),
                    "doc",
                )
                .outputs(vec![Target::Stdout]),
            }
        }
        "coverage" if a.has(&["--html"]) => {
            // The HTML report goes into the coverage folder (`coverage/html`).
            let dir = match files.as_slice() {
                [] => "coverage".to_string(),
                [d] if !d.dynamic => cx.show(d),
                _ => return None,
            };
            let mut o = op(
                Category::Write,
                &format!("write the HTML coverage report of {dir} into {dir}/html"),
                "coverage",
            );
            let base = files.first().map_or("coverage", |d| d.text.as_str());
            o.outputs = vec![implied(cx, &format!("{base}/html"))];
            o
        }
        // `--output` writes an lcov report (deno refuses it without `--lcov`).
        "coverage" if a.has(&["--output"]) && !a.has(&["--lcov"]) => return None,
        "coverage" => {
            let what = match files.as_slice() {
                [] => String::new(),
                many => format!(" of {}", list(many.iter().map(|w| cx.show(w)).collect())),
            };
            let mut o = op(
                Category::Print,
                &format!("show the coverage report{what}"),
                "coverage",
            );
            o.outputs = match a.value(&["--output"]) {
                Some(f) => vec![cx.target(f)],
                None => vec![Target::Stdout],
            };
            o
        }
        "upgrade" => op(Category::Fetch, "upgrade deno", "upgrade deno"),
        "clean" if a.has(&["--except"]) => {
            if files.is_empty() {
                return None;
            }
            let what = list(files.iter().map(|w| cx.show(w)).collect());
            if a.has(&["--dry-run"]) {
                op(
                    Category::Other,
                    &format!(
                        "check what deleting the Deno cache except what {what} needs would do"
                    ),
                    "clean (dry run)",
                )
            } else {
                op(
                    Category::Delete,
                    &format!("delete the Deno cache except what {what} needs"),
                    "clean cache",
                )
                .inputs(cx.targets(&files))
            }
        }
        "clean" if !files.is_empty() => return None,
        "clean" => {
            let o = super::python::emptied(
                cx,
                op(Category::Delete, "delete the Deno cache", "clean cache"),
                None,
                "DENO_DIR",
                "",
            );
            if a.has(&["--dry-run"]) {
                op(
                    Category::Other,
                    "check what deleting the Deno cache would do",
                    "clean (dry run)",
                )
            } else {
                o
            }
        }
        "repl" if files.is_empty() => op(Category::RunCode, "start the Deno REPL", "repl"),
        "jupyter" if a.has(&["--install"]) => op(
            Category::Write,
            "install the Deno kernel for Jupyter",
            "install kernel",
        ),
        "why" if !files.is_empty() => op(
            Category::Print,
            &format!("explain why {} is installed", list(quoted(&files))),
            "why",
        )
        .outputs(vec![Target::Stdout]),
        "list" => {
            op(Category::Print, "list the dependencies", "list").outputs(vec![Target::Stdout])
        }
        "audit" if files.is_empty() && a.has(&["--fix"]) => op(
            Category::Fetch,
            "update the dependencies with known vulnerabilities",
            "audit fix",
        ),
        "audit" if files.is_empty() => op(
            Category::Fetch,
            "audit the dependencies for known vulnerabilities",
            "audit",
        ),
        _ => return None,
    })
}

// The option tables of deno (`deno <command> --help`, deno 2.9.9, clap): `[=VALUE]` only
// attached (`=?`), `[<VALUE>]` when the next word is no option (`=*`).

/// The options of every command (`deno --help=full`).
macro_rules! deno_global {
    () => {
        "--help|-h --version|-V --log-level|-L= --quiet|-q --unstable"
    };
}

/// The options `run`, `serve`, `test`, `bench`, `eval` and `repl` share.
macro_rules! deno_runtime {
    () => {
        "--env-file=? --no-check=? --import-map= --no-remote --no-npm --node-modules-dir=? \
         --vendor=? --node-modules-linker= --config|-c= --no-config --reload|-r=? --lock=* \
         --no-lock --frozen-lockfile=? --cert= --unsafely-ignore-certificate-errors=? \
         --min-dep-age= --inspect=? --inspect-brk=? --inspect-wait=? --inspect-publish-uid= \
         --cached-only --location= --v8-flags=? --seed= --preload= --require= --conditions= \
         --allow-all|-A --permission-set|-P=? --no-prompt --allow-read|-R=? \
         --allow-write|-W=? --allow-import|-I=? --allow-net|-N=? --allow-env|-E=? \
         --allow-sys|-S=? --allow-run=? --allow-ffi=? --deny-read=? --deny-write=? \
         --deny-net=? --deny-env=? --deny-sys=? --deny-run=? --deny-ffi=? --deny-import=? \
         --ignore-env=? --ignore-read=?"
    };
}

/// `deno run --help`.
const DENO_RUN: &str = concat!(
    deno_global!(),
    " ",
    deno_runtime!(),
    " ",
    "--check=? --watch=? --hmr=? --watch-exclude=? --no-clear-screen --ext= \
         --no-code-cache --coverage=? --use-env-proxy --allow-scripts=?"
);

/// `deno serve --help`.
const DENO_SERVE: &str = concat!(
    deno_global!(),
    " ",
    deno_runtime!(),
    " ",
    "--port= --host= --open --parallel --check=? --watch=? --watch-hmr=? \
         --watch-exclude=? --no-clear-screen --ext= --no-code-cache --allow-scripts=?"
);

/// `deno eval --help`.
const DENO_EVAL: &str = concat!(
    deno_global!(),
    " ",
    deno_runtime!(),
    " ",
    "--print|-p --ext= --check=?"
);

/// `deno fmt --help`.
const DENO_FMT: &str = concat!(
    deno_global!(),
    " ",
    "--check --fail-fast --permit-no-files --watch=? --watch-exclude=? --no-clear-screen \
         --ext= --ignore=? --use-tabs=? --line-width= --indent-width= --single-quote=? \
         --prose-wrap= --no-semicolons=? --config|-c= --no-config --no-editorconfig \
         --unstable-component --unstable-sql"
);

/// `deno lint --help`.
const DENO_LINT: &str = concat!(
    deno_global!(),
    " ",
    "--rules --fix --rules-tags=? --rules-include=? --rules-exclude=? --json --compact \
         --ignore=? --watch=? --watch-exclude=? --no-clear-screen --permit-no-files \
         --config|-c= --no-config --ext= --allow-import|-I=? --deny-import=?"
);

/// `deno test --help`.
const DENO_TEST: &str = concat!(
    deno_global!(),
    " ",
    deno_runtime!(),
    " ",
    "--doc --no-run --coverage=? --clean --fail-fast=? --filter= --shuffle=? --parallel \
         --sanitize-ops --sanitize-resources --coverage-threshold= --update-snapshots|-u \
         --watch=? --watch-exclude=? --no-clear-screen --reporter= --junit-path= \
         --hide-stacktraces --retry= --repeats= --shard= --changed=? --related= \
         --coverage-raw-data-only --ignore=? --permit-no-files --ext= --check=? \
         --allow-scripts=?"
);

/// `deno upgrade --help`.
const DENO_UPGRADE: &str = concat!(
    deno_global!(),
    " ",
    "--dry-run --force|-f --canary --release-candidate --output|-o= --cert= \
         --unsafely-ignore-certificate-errors=% --pr= --checksum= --branch= --no-delta"
);

/// `deno cache --help`.
const DENO_CACHE: &str = concat!(
    deno_global!(),
    " ",
    "--check=? --ext= --env-file=? --no-check=? --import-map= --no-remote --no-npm \
         --node-modules-dir=? --vendor=? --node-modules-linker= --config|-c= --no-config \
         --reload|-r=? --lock=* --no-lock --frozen-lockfile=? --cert= \
         --unsafely-ignore-certificate-errors=? --min-dep-age= --inspect=? --inspect-brk=? \
         --inspect-wait=? --inspect-publish-uid= --allow-import|-I=? --deny-import=? \
         --allow-scripts=?"
);

/// `deno check --help`.
const DENO_CHECK: &str = concat!(
    deno_global!(),
    " ",
    "--all --doc --doc-only --desktop --no-code-cache --watch=? --watch-exclude=? \
         --no-clear-screen --no-check=? --import-map= --no-remote --no-npm \
         --node-modules-dir=? --vendor=? --node-modules-linker= --config|-c= --no-config \
         --reload|-r=? --lock=* --no-lock --frozen-lockfile=? --cert= \
         --unsafely-ignore-certificate-errors=? --min-dep-age= --cached-only --location= \
         --v8-flags=? --seed= --preload= --require= --conditions= --allow-import|-I=? \
         --deny-import=?"
);

/// `deno info --help`.
const DENO_INFO: &str = concat!(
    deno_global!(),
    " ",
    "--json --location= --no-check=? --import-map= --no-remote --no-npm \
         --node-modules-dir=? --vendor=? --node-modules-linker= --config|-c= --no-config \
         --reload|-r=? --lock=* --no-lock --frozen-lockfile=? --cert= \
         --unsafely-ignore-certificate-errors=? --min-dep-age= --allow-import|-I=? \
         --deny-import=?"
);

/// `deno doc --help`.
const DENO_DOC: &str = concat!(
    deno_global!(),
    " ",
    "--json --private --lint --html --name= --output= --category-docs= \
         --symbol-redirect-map= --default-symbol-map= --strip-trailing-html --filter= \
         --builtin --no-check=? --import-map= --no-remote --no-npm --node-modules-dir=? \
         --vendor=? --node-modules-linker= --config|-c= --no-config --reload|-r=? --lock=* \
         --no-lock --frozen-lockfile=? --cert= --unsafely-ignore-certificate-errors=? \
         --min-dep-age= --allow-import|-I=? --deny-import=?"
);

/// `deno task --help`.
const DENO_TASK: &str = concat!(
    deno_global!(),
    " ",
    "--cwd= --config|-c= --recursive|-r --members --filter|-f= --eval --if-present \
         --no-prefix --jobs|-j= --env-file=? --node-modules-dir=? --lock=* --no-lock \
         --frozen-lockfile=?"
);

/// `deno bench --help`.
const DENO_BENCH: &str = concat!(
    deno_global!(),
    " ",
    deno_runtime!(),
    " ",
    "--filter= --json --no-run --permit-no-files --watch=? --watch-exclude=? \
         --no-clear-screen --ignore=? --check=? --ext="
);

/// `deno compile --help`.
const DENO_COMPILE: &str = concat!(
    deno_global!(),
    " ",
    deno_runtime!(),
    " ",
    "--output|-o= --target= --engine= --no-terminal --icon= --include= --exclude= \
         --no-code-cache --ext= --self-extracting --bundle --minify --app-name= \
         --exclude-unused-npm --check=? --watch=? --watch-exclude=? --no-clear-screen"
);

/// `deno coverage --help`.
const DENO_COVERAGE: &str = concat!(
    deno_global!(),
    " ",
    "--ignore=? --include=? --exclude=? --lcov --html --detailed --threshold= --output="
);

/// `deno repl --help`.
const DENO_REPL: &str = concat!(
    deno_global!(),
    " ",
    deno_runtime!(),
    " ",
    "--eval= --eval-file= --json"
);

/// `deno install --help`.
const DENO_INSTALL: &str = concat!(
    deno_global!(),
    " ",
    deno_runtime!(),
    " ",
    "--global|-g --name|-n= --root= --force|-f --dev|-D --save-optional|-O --no-save \
         --prod --skip-types --entrypoint|-e --compile --lockfile-only --npm --jsr \
         --save-exact --unscoped --package-json --os= --arch= --check=? --allow-scripts=?"
);

/// `deno uninstall --help`.
const DENO_UNINSTALL: &str = concat!(
    deno_global!(),
    " ",
    "--global|-g --root= --lockfile-only --package-json --no-check=? --import-map= \
         --no-remote --no-npm --node-modules-dir=? --vendor=? --node-modules-linker= \
         --config|-c= --no-config --reload|-r=? --lock=* --no-lock --frozen-lockfile=? \
         --cert= --unsafely-ignore-certificate-errors=? --min-dep-age="
);

/// `deno init --help`.
const DENO_INIT: &str = concat!(
    deno_global!(),
    " ",
    "--lib --serve --npm --jsr --empty --yes|-y"
);

/// `deno jupyter --help`.
const DENO_JUPYTER: &str = concat!(
    deno_global!(),
    " ",
    "--install --name|-n= --display|-d= --kernel --conn= --force"
);

/// `deno publish --help`.
const DENO_PUBLISH: &str = concat!(
    deno_global!(),
    " ",
    "--token= --dry-run --allow-slow-types --allow-dirty --no-provenance --set-version= \
         --check=? --env-file=? --no-check=? --import-map= --no-remote --no-npm \
         --node-modules-dir=? --vendor=? --node-modules-linker= --config|-c= --no-config \
         --reload|-r=? --lock=* --no-lock --frozen-lockfile=? --cert= \
         --unsafely-ignore-certificate-errors=? --min-dep-age="
);

/// `deno add --help`.
const DENO_ADD: &str = concat!(
    deno_global!(),
    " ",
    "--dev|-D --save-optional|-O --no-save --save-exact --unscoped --npm --jsr \
         --lockfile-only --allow-import|-I=? --deny-import=? --package-json --env-file=? \
         --allow-scripts=? --no-check=? --import-map= --no-remote --no-npm \
         --node-modules-dir=? --vendor=? --node-modules-linker= --config|-c= --no-config \
         --reload|-r=? --lock=* --no-lock --frozen-lockfile=? --cert= \
         --unsafely-ignore-certificate-errors=? --min-dep-age="
);

/// `deno remove --help`.
const DENO_REMOVE: &str = concat!(
    deno_global!(),
    " ",
    "--global|-g --root= --lockfile-only --package-json --no-check=? --import-map= \
         --no-remote --no-npm --node-modules-dir=? --vendor=? --node-modules-linker= \
         --config|-c= --no-config --reload|-r=? --lock=* --no-lock --frozen-lockfile=? \
         --cert= --unsafely-ignore-certificate-errors=? --min-dep-age="
);

/// `deno outdated --help`.
const DENO_OUTDATED: &str = concat!(
    deno_global!(),
    " ",
    "--recursive|-r --compatible --update|-u --latest --interactive|-i --lockfile-only \
         --env-file=? --no-check=? --import-map= --no-remote --no-npm --node-modules-dir=? \
         --vendor=? --node-modules-linker= --config|-c= --no-config --reload|-r=? --lock=* \
         --no-lock --frozen-lockfile=? --cert= --unsafely-ignore-certificate-errors=? \
         --min-dep-age="
);

/// `deno update --help`.
const DENO_UPDATE: &str = concat!(
    deno_global!(),
    " ",
    "--recursive|-r --latest --compatible --lockfile-only --interactive|-i --env-file=? \
         --no-check=? --import-map= --no-remote --no-npm --node-modules-dir=? --vendor=? \
         --node-modules-linker= --config|-c= --no-config --reload|-r=? --lock=* --no-lock \
         --frozen-lockfile=? --cert= --unsafely-ignore-certificate-errors=? --min-dep-age="
);

/// `deno clean --help`.
const DENO_CLEAN: &str = concat!(
    deno_global!(),
    " ",
    "--except|-e --dry-run --node-modules-dir=? --vendor=? --node-modules-linker="
);

/// `deno bundle --help`.
const DENO_BUNDLE: &str = concat!(
    deno_global!(),
    " ",
    "--output|-o= --outdir= --format= --packages= --platform= --sourcemap=? --external=% \
         --watch --minify --keep-names --code-splitting --inline-imports=? --declaration \
         --check=? --no-check=? --import-map= --no-remote --no-npm --node-modules-dir=? \
         --vendor=? --node-modules-linker= --config|-c= --no-config --reload|-r=? --lock=* \
         --no-lock --frozen-lockfile=? --cert= --unsafely-ignore-certificate-errors=? \
         --min-dep-age= --allow-import|-I=? --deny-import=? --allow-scripts=?"
);

/// `deno create --help`.
const DENO_CREATE: &str = concat!(deno_global!(), " ", "--npm --jsr --yes|-y");

/// `deno why --help`.
const DENO_WHY: &str = concat!(
    deno_global!(),
    " ",
    "--env-file=? --lock=* --no-lock --frozen-lockfile=?"
);

/// `deno list --help`.
const DENO_LIST: &str = concat!(deno_global!(), " ", "--depth= --prod --dev --recursive|-r");

/// `deno audit --help`.
const DENO_AUDIT: &str = concat!(
    deno_global!(),
    " ",
    "--level= --ignore-unfixable --ignore-registry-errors --socket --fix --ignore=? \
         --lock=* --no-lock --frozen-lockfile=?"
);

/// `deno` before a command: `run`'s options too (`deno -A main.ts`).
const DENO_TOP: &str = DENO_RUN;
