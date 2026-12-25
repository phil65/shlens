//! More of the JavaScript stack: vite, tsup and tsdown (build), turbo (tasks across a
//! workspace), drizzle-kit (database migrations), changeset (versions and changelogs) and
//! wrangler (Cloudflare Workers). Options from each tool's `--help` (version at each
//! table); an option or command not in them leaves the command unknown.

use super::jsargs::{self, CAC, COMMANDER, YARGS};
use super::*;

// ------------------------------------------------------------------ vite

/// vite 8 (cac): `vite [root]` / `dev` / `serve` start the dev server, `build`,
/// `preview`, `optimize`.
pub(super) fn vite(cx: &Cx) -> Option<Operation> {
    let sub = cx
        .args
        .first()
        .map(|w| w.text.as_str())
        .filter(|s| matches!(*s, "build" | "preview" | "optimize" | "dev" | "serve"));
    let (table, rest) = match sub {
        Some("build") => (VITE_BUILD, &cx.args[1..]),
        Some("preview") => (VITE_PREVIEW, &cx.args[1..]),
        Some("optimize") => (VITE_OPTIMIZE, &cx.args[1..]),
        Some(_) => (VITE, &cx.args[1..]),
        None => (VITE, cx.args),
    };
    let a = jsargs::read(rest, table, CAC)?;
    if a.has(&["--help"]) {
        let what = sub
            .map(|s| format!("vite {s}"))
            .unwrap_or_else(|| "vite".into());
        return Some(super::super::system::help_op(&what));
    }
    if a.has(&["--version"]) {
        return Some(super::super::system::version_op(cx.name));
    }
    // `--profile` writes a CPU profile besides.
    if a.has(&["--profile"]) {
        return None;
    }
    let root = match a.operands.as_slice() {
        [] => None,
        [r] => Some(*r),
        _ => return None,
    };
    let of = root
        .map(|r| format!(" in {}", cx.show(r)))
        .unwrap_or_default();
    let mut o = match sub {
        Some("build") => {
            let out = a.value(&["--outDir"]);
            let empties = vite_empties(cx, &a, root, out);
            let emptied = match empties {
                Some(true) => " (emptied first)",
                None => " (emptied first when it is inside the project)",
                Some(false) => "",
            };
            let mut o = op(
                Category::Other,
                &format!(
                    "build the Vite app{of}{}{emptied}",
                    out.map(|d| format!(" into {}", cx.show(d)))
                        .unwrap_or_default()
                ),
                "build",
            );
            if let Some(d) = out {
                o.category = Category::Write;
                // Relative to the project's folder.
                let d = match root {
                    Some(r) => Word {
                        text: crate::path::join(Some(&r.text), &d.text),
                        dynamic: r.dynamic || d.dynamic,
                        ..d.clone()
                    },
                    None => d.clone(),
                };
                o.outputs = vec![cx.target(&d)];
                if empties == Some(true) {
                    o.outputs.push(cx.emptied(&d));
                }
            }
            if a.has(&["--watch"]) {
                o.phrase.push_str(" in watch mode");
            }
            o
        }
        Some("preview") => op(
            Category::RunCode,
            &format!("start a server to preview the Vite build{of}"),
            "preview",
        ),
        Some("optimize") => op(
            Category::Other,
            &format!("pre-bundle the dependencies of the Vite app{of}"),
            "optimize",
        ),
        _ => op(
            Category::RunCode,
            &format!("start the Vite development server{of}"),
            "start dev server",
        ),
    };
    o.inputs = a
        .values(&["--config"])
        .iter()
        .map(|w| cx.target(w))
        .collect();
    o.inputs.extend(root.map(|r| cx.target(r)));
    Some(o)
}

/// Whether `vite build` empties the output folder: as the last `--emptyOutDir` /
/// `--no-emptyOutDir` says, else when the folder is below the project's (vite's
/// `resolveEmptyOutDir`). `None`: where it is isn't known.
fn vite_empties(cx: &Cx, a: &Args, root: Option<&Word>, out: Option<&Word>) -> Option<bool> {
    use crate::path::{join, normalize};
    if a.has(&["--emptyOutDir", "--no-emptyOutDir"]) {
        return Some(a.on(&["--emptyOutDir"], "--no-emptyOutDir"));
    }
    let Some(out) = out else { return Some(true) };
    if out.dynamic || out.text.starts_with('~') {
        return None;
    }
    if !out.text.starts_with('/') {
        let out = normalize(&out.text);
        return Some(!matches!(out.as_str(), "." | "./" | "..") && !out.starts_with("../"));
    }
    let root = match root {
        Some(r) if r.dynamic => return None,
        Some(r) => join(cx.cwd(), &r.text),
        None => cx.cwd()?.to_string(),
    };
    let below = normalize(&out.text)
        .strip_prefix(root.trim_end_matches('/'))
        .is_some_and(|rest| rest.len() > 1 && rest.starts_with('/'));
    root.starts_with('/').then_some(below)
}

// ------------------------------------------------------------------ tsup, tsdown

/// `tsup [entries…]` (tsup 9), `tsdown [entries…]` (tsdown 0.23): bundle into `dist`
/// or `--out-dir`; `--onSuccess` / `--on-success` run a shell command after it.
pub(super) fn bundler(cx: &Cx) -> Option<Operation> {
    let (table, name) = match cx.name {
        "tsup" => (TSUP, "tsup"),
        _ => (TSDOWN, "tsdown"),
    };
    if name == "tsdown"
        && cx
            .args
            .first()
            .is_some_and(|w| matches!(w.text.as_str(), "create" | "migrate"))
    {
        return None;
    }
    let a = jsargs::read(cx.args, table, CAC)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    let what = match a.operands.as_slice() {
        [] => "the entries of the configuration".to_string(),
        many => list(many.iter().map(|w| cx.show(w)).collect()),
    };
    let out = a.value(&["--out-dir"]);
    let into = out
        .map(|d| cx.show(d))
        .unwrap_or_else(|| "dist".to_string());
    let writes = !a.has(&["--no-write"]);
    // tsdown cleans by default (unless `--no-clean`); tsup cleans with `--clean`.
    let cleans = if name == "tsdown" {
        !a.has(&["--no-clean"]) || a.on(&["--clean"], "--no-clean")
    } else {
        a.on(&["--clean"], "--no-clean")
    };
    let emptied = match (cleans, writes) {
        (true, true) => " (emptied first)".to_string(),
        // `--no-write` cleans all the same.
        (true, false) => format!(", emptying {into} first"),
        (false, _) => String::new(),
    };
    let mut inputs = cx.targets(&a.operands);
    inputs.extend(a.values(&["--config"]).iter().map(|w| cx.target(w)));
    let mut o = op(
        if writes {
            Category::Write
        } else {
            Category::Other
        },
        &if writes {
            format!("bundle {what} with {name} into {into}{emptied}")
        } else {
            format!("bundle {what} with {name} without writing files{emptied}")
        },
        "bundle",
    )
    .inputs(inputs);
    let dir = out.cloned().unwrap_or(Word {
        text: "dist".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    });
    if writes {
        o.outputs = vec![cx.target(&dir)];
    }
    if cleans && (out.is_some() || name == "tsup") {
        o.outputs.push(cx.emptied(&dir));
    }
    if a.has(&["--watch"]) {
        o.phrase.push_str(" in watch mode");
    }
    if let Some(cmd) = a.value(&["--onSuccess", "--on-success"]) {
        o.category = Category::RunCode;
        o.phrase.push_str(&format!(", then run {}", q(&cmd.text)));
    }
    Some(o)
}

// ------------------------------------------------------------------ turbo

/// turbo 2 (clap): `turbo run TASK…` / `turbo TASK…` run package scripts across the
/// workspace packages (`--filter` picks them).
pub(super) fn turbo(cx: &Cx) -> Option<Operation> {
    let words = match cx.args.first().map(|w| w.text.as_str()) {
        Some("run") => &cx.args[1..],
        // Another command of turbo's (`turbo prune`, `turbo login`, …): not described.
        Some(s) if TURBO_COMMANDS.contains(&s) => return None,
        _ => cx.args,
    };
    // After `--` the words go to the tasks.
    let (own, pass) = after_dashdash(words);
    let a = jsargs::read(own, TURBO_RUN, COMMANDER)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    if a.operands.is_empty() || a.operands.iter().any(|w| w.dynamic) {
        return None;
    }
    let tasks = list(quoted(&a.operands));
    let word = if a.operands.len() == 1 {
        "task"
    } else {
        "tasks"
    };
    let filters = a.values(&["--filter"]);
    let place = if !filters.is_empty() {
        format!(
            " in the workspace packages matching {}",
            list(quoted(&filters))
        )
    } else if a.has(&["--affected"]) {
        " in the changed workspace packages".to_string()
    } else {
        " in the workspace packages".to_string()
    };
    let cwd = a
        .value(&["--cwd"])
        .map(|d| format!(" of {}", cx.show(d)))
        .unwrap_or_default();
    let args = with_args(pass);
    // A graph instead of the tasks; profiles, summaries, logs and traces written besides.
    if a.has(&[
        "--graph",
        "--profile",
        "--anon-profile",
        "--summarize",
        "--log-file",
        "--heap",
        "--trace",
    ]) {
        return None;
    }
    if a.has(&["--dry-run"]) {
        return Some(
            op(
                Category::Print,
                &format!("show what running the {word} {tasks}{place}{cwd} would do"),
                "dry run",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    Some(op(
        Category::RunCode,
        &format!("run the {word} {tasks}{place}{cwd}{args}"),
        "run tasks",
    ))
}

/// turbo's commands besides `run` (`turbo --help`, turbo 2.11): a word not among them
/// is a task.
const TURBO_COMMANDS: &[&str] = &[
    "bin",
    "completion",
    "daemon",
    "devtools",
    "docs",
    "exec",
    "generate",
    "g",
    "gen",
    "get-mfe-port",
    "hook",
    "info",
    "link",
    "login",
    "logout",
    "ls",
    "prune",
    "query",
    "setup",
    "telemetry",
    "unlink",
    "watch",
    "scan",
    "boundaries",
];

// ------------------------------------------------------------------ drizzle-kit

/// drizzle-kit (brocli): `generate` writes migrations, `migrate` / `push` / `drop`
/// change a database or the migrations folder, `studio` serves the data, `check`.
pub(super) fn drizzle(cx: &Cx) -> Option<Operation> {
    let (sub, rest) = cx.args.split_first()?;
    let table = match sub.text.as_str() {
        "generate" => DRIZZLE_GENERATE,
        "migrate" => DRIZZLE_MIGRATE,
        "push" => DRIZZLE_PUSH,
        "studio" => DRIZZLE_STUDIO,
        "check" => DRIZZLE_CHECK,
        "pull" | "introspect" => DRIZZLE_PULL,
        "drop" => DRIZZLE_DROP,
        "up" => DRIZZLE_UP,
        "export" => DRIZZLE_EXPORT,
        _ => return None,
    };
    let a = jsargs::read(rest, table, COMMANDER)?;
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op(&format!(
            "drizzle-kit {}",
            sub.text
        )));
    }
    if a.has(&["--version"]) || !a.operands.is_empty() {
        return None;
    }
    let out = a.value(&["--out"]);
    let folder = out
        .map(|d| cx.show(d))
        .unwrap_or_else(|| "the migrations folder".into());
    let mut o = match sub.text.as_str() {
        "generate" => op(
            Category::Write,
            &format!("generate SQL migrations from the schema into {folder}"),
            "generate migrations",
        ),
        "migrate" => op(
            Category::Send,
            "apply the migrations to the database",
            "migrate",
        ),
        "push" => op(
            Category::Send,
            "change the database to match the schema",
            "push schema",
        ),
        "studio" => op(
            Category::RunCode,
            "start Drizzle Studio to browse and edit the database",
            "studio",
        ),
        "check" => op(
            Category::Other,
            &format!("check the migrations in {folder}"),
            "check",
        ),
        "pull" | "introspect" => op(
            Category::Write,
            &format!("write the schema of the database into {folder}"),
            "pull schema",
        ),
        "drop" => op(
            Category::Delete,
            &format!("delete a migration from {folder}"),
            "drop migration",
        ),
        "up" => op(
            Category::Edit,
            &format!("upgrade the migration snapshots in {folder}"),
            "upgrade snapshots",
        ),
        _ => op(Category::Print, "print the SQL of the schema", "export")
            .outputs(vec![Target::Stdout]),
    };
    if let Some(d) = out
        && matches!(
            sub.text.as_str(),
            "generate" | "pull" | "introspect" | "drop" | "up"
        )
    {
        o.outputs = vec![cx.target(d)];
    }
    o.inputs = a
        .values(&["--config"])
        .iter()
        .map(|w| cx.target(w))
        .collect();
    Some(o)
}

// ------------------------------------------------------------------ changeset

/// `changeset` (@changesets/cli 3, cac): `add` (the default) writes a changeset,
/// `version` edits package.json and the changelogs, `publish` sends.
pub(super) fn changeset(cx: &Cx) -> Option<Operation> {
    let sub = cx
        .args
        .first()
        .map(|w| w.text.as_str())
        .filter(|s| !s.starts_with('-'));
    let (table, rest) = match sub {
        None => (CHANGESET_ADD, cx.args),
        Some("add") => (CHANGESET_ADD, &cx.args[1..]),
        Some("version") => (CHANGESET_VERSION, &cx.args[1..]),
        Some("publish") => (CHANGESET_PUBLISH, &cx.args[1..]),
        Some("status") => (CHANGESET_STATUS, &cx.args[1..]),
        Some("init") => ("--help|-h", &cx.args[1..]),
        Some("pre") => ("--help|-h", &cx.args[1..]),
        _ => return None,
    };
    let a = jsargs::read(rest, table, CAC)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    let folder = || Word {
        text: ".changeset".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    };
    Some(match (sub.unwrap_or("add"), a.operands.as_slice()) {
        ("add", []) => {
            let what = if a.has(&["--empty"]) {
                "an empty changeset"
            } else {
                "a changeset"
            };
            op(Category::Write, &format!("write {what}"), "add changeset")
                .outputs(vec![cx.target(&folder())])
        }
        ("version", []) => op(
            Category::Edit,
            "bump the package versions and write the changelogs from the changesets",
            "version",
        ),
        ("publish", []) => op(
            Category::Send,
            "publish the packages and create their git tags",
            "publish",
        ),
        ("status", []) => {
            let mut o = op(Category::Print, "show the pending changesets", "status")
                .outputs(vec![Target::Stdout]);
            if let Some(f) = a.value(&["--output"]) {
                o.outputs = vec![cx.target(f)];
            }
            o
        }
        ("init", []) => {
            op(Category::Write, "set up changesets", "init").outputs(vec![cx.target(&folder())])
        }
        ("pre", [mode, tag @ ..]) => match (mode.text.as_str(), tag) {
            ("enter", [t]) => op(
                Category::Edit,
                &format!("enter prerelease mode with the tag {}", q(&t.text)),
                "pre enter",
            ),
            ("exit", []) => op(Category::Edit, "exit prerelease mode", "pre exit"),
            _ => return None,
        },
        _ => return None,
    })
}

// ------------------------------------------------------------------ wrangler

/// wrangler 4 (yargs): the commands that deploy, serve, run SQL, store values and
/// secrets, tail logs and generate types. Others are unknown.
pub(super) fn wrangler(cx: &Cx) -> Option<Operation> {
    let words: Vec<&str> = cx.args.iter().map(|w| w.text.as_str()).collect();
    let (cmd, table, skip): (&str, &str, usize) = match words.as_slice() {
        ["deploy", ..] => ("deploy", WRANGLER_DEPLOY, 1),
        ["dev", ..] => ("dev", WRANGLER_DEV, 1),
        ["pages", "deploy", ..] => ("pages deploy", WRANGLER_PAGES_DEPLOY, 2),
        ["d1", "execute", ..] => ("d1 execute", WRANGLER_D1_EXECUTE, 2),
        ["d1", "migrations", "apply", ..] => {
            ("d1 migrations apply", WRANGLER_D1_MIGRATIONS_APPLY, 3)
        }
        ["kv", "key", "put", ..] => ("kv key put", WRANGLER_KV_KEY_PUT, 3),
        ["secret", "put", ..] => ("secret put", WRANGLER_SECRET_PUT, 2),
        ["tail", ..] => ("tail", WRANGLER_TAIL, 1),
        ["types", ..] => ("types", WRANGLER_TYPES, 1),
        ["login", ..] => ("login", WRANGLER_LOGIN, 1),
        ["logout", ..] => ("logout", WRANGLER_LOGIN, 1),
        ["whoami", ..] => ("whoami", WRANGLER_WHOAMI, 1),
        _ => return None,
    };
    let a = jsargs::read(&cx.args[skip..], table, YARGS)?;
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op(&format!("wrangler {cmd}")));
    }
    // `--install-skills` installs agent skills into the project besides.
    if a.has(&["--version", "--install-skills"]) {
        return None;
    }
    let env = a
        .value(&["--env"])
        .map(|e| format!(" ({} environment)", q(&e.text)))
        .unwrap_or_default();
    let remote = a.has(&["--remote"]);
    let rest = &a.operands;
    let mut o = match (cmd, rest.as_slice()) {
        ("deploy", [] | [_]) => {
            let what = rest
                .first()
                .map(|p| format!(" {}", cx.show(p)))
                .unwrap_or_default();
            let o = op(
                Category::Send,
                &format!("deploy the Worker{what} to Cloudflare{env}"),
                "deploy",
            );
            if a.has(&["--dry-run"]) {
                op(
                    Category::Other,
                    &format!("check what deploying the Worker{what} would do{env}"),
                    "deploy (dry run)",
                )
            } else {
                o
            }
        }
        ("dev", [] | [_]) => {
            let what = rest
                .first()
                .map(|p| format!(" of {}", cx.show(p)))
                .unwrap_or_default();
            op(
                Category::RunCode,
                &format!("start the Worker development server{what}{env}"),
                "start dev server",
            )
        }
        ("pages deploy", [] | [_]) => {
            let what = rest
                .first()
                .map(|p| cx.show(p))
                .unwrap_or_else(|| "the site".into());
            op(
                Category::Send,
                &format!("deploy {what} to Cloudflare Pages"),
                "deploy",
            )
            .inputs(rest.first().map(|p| vec![cx.target(p)]).unwrap_or_default())
        }
        ("d1 execute", [db]) => {
            let what = match (a.value(&["--command"]), a.value(&["--file"])) {
                (Some(sql), None) => format!("run the SQL {}", q(&sql.text)),
                (None, Some(f)) => format!("run the SQL of {}", cx.show(f)),
                _ => return None,
            };
            let mut o = op(
                if remote {
                    Category::Send
                } else {
                    Category::RunCode
                },
                &format!(
                    "{what} on the {} D1 database {}{env}",
                    if remote { "remote" } else { "local" },
                    q(&db.text)
                ),
                "d1 execute",
            );
            o.inputs = a.values(&["--file"]).iter().map(|w| cx.target(w)).collect();
            o
        }
        ("d1 migrations apply", [db]) => op(
            if remote {
                Category::Send
            } else {
                Category::RunCode
            },
            &format!(
                "apply the migrations to the {} D1 database {}{env}",
                if remote { "remote" } else { "local" },
                q(&db.text)
            ),
            "apply migrations",
        ),
        ("kv key put", [key, ..]) if rest.len() <= 2 => {
            let mut o = op(
                if remote {
                    Category::Send
                } else {
                    Category::Edit
                },
                &format!(
                    "store {} in the {} KV namespace{env}",
                    q(&key.text),
                    if remote { "remote" } else { "local" }
                ),
                "kv put",
            );
            o.inputs = a.values(&["--path"]).iter().map(|w| cx.target(w)).collect();
            o
        }
        ("secret put", [name]) => op(
            Category::Send,
            &format!("set the Worker secret {}{env}", q(&name.text)),
            "set secret",
        ),
        ("tail", [] | [_]) => op(
            Category::Fetch,
            &format!(
                "stream the logs of the Worker{}{env}",
                rest.first()
                    .map(|w| format!(" {}", q(&w.text)))
                    .unwrap_or_default()
            ),
            "tail",
        ),
        ("types", [] | [_]) => {
            let file = rest.first().map(|w| (*w).clone()).unwrap_or(Word {
                text: "worker-configuration.d.ts".into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: cx.cmd.span,
            });
            if a.has(&["--check"]) {
                op(
                    Category::Other,
                    &format!("check that {} is up to date", cx.show(&file)),
                    "check types",
                )
                .inputs(vec![cx.target(&file)])
            } else {
                op(
                    Category::Write,
                    &format!("generate the Worker types into {}", cx.show(&file)),
                    "generate types",
                )
                .outputs(vec![cx.target(&file)])
            }
        }
        ("login", []) => op(Category::Send, "log in to Cloudflare", "login"),
        ("logout", []) => op(Category::Send, "log out of Cloudflare", "logout"),
        ("whoami", []) => op(Category::Fetch, "print the Cloudflare account", "whoami")
            .outputs(vec![Target::Stdout]),
        _ => return None,
    };
    if let Some(d) = a.value(&["--cwd"]) {
        o.phrase.push_str(&format!(", in {}", cx.show(d)));
    }
    o.inputs.extend(
        a.values(&["--config", "--env-file", "--secrets-file", "--tsconfig"])
            .iter()
            .map(|w| cx.target(w)),
    );
    // The bundle and its metadata (`deploy`), the local state (`--persist-to`).
    o.outputs.extend(
        a.values(&["--outdir", "--outfile", "--metafile", "--persist-to"])
            .iter()
            .map(|w| cx.target(w)),
    );
    if cmd == "dev" && a.has(&["--types"]) {
        o.outputs.push(implied(cx, "worker-configuration.d.ts"));
    }
    Some(o)
}

// ------------------------------------------------------------------ option tables

/// `vite --help` (vite 8.4, cac): the dev server (`[root]`, `dev`, `serve`).
const VITE: &str = "\
     --host=* --port= --open=* --cors --strictPort --force --experimentalBundle --config|-c= \
     --base= --logLevel|-l= --clearScreen --configLoader= --profile=* --debug|-d=* \
     --filter|-f= --mode|-m= --bypass-lock --help|-h --version|-v";

/// `vite build --help` (vite 8.4).
const VITE_BUILD: &str = "\
     --target= --outDir= --assetsDir= --assetsInlineLimit= --ssr=* --sourcemap=* --minify=* \
     --manifest=* --ssrManifest=* --emptyOutDir --watch|-w --app --config|-c= --base= \
     --logLevel|-l= --clearScreen --configLoader= --profile=* --debug|-d=* --filter|-f= \
     --mode|-m= --bypass-lock --help|-h";

/// `vite preview --help` (vite 8.4).
const VITE_PREVIEW: &str = "\
     --host=* --port= --strictPort --open=* --outDir= --config|-c= --base= --logLevel|-l= \
     --clearScreen --configLoader= --profile=* --debug|-d=* --filter|-f= --mode|-m= \
     --bypass-lock --help|-h";

/// `vite optimize --help` (vite 8.4).
const VITE_OPTIMIZE: &str = "\
     --force --config|-c= --base= --logLevel|-l= --clearScreen --configLoader= --profile=* \
     --debug|-d=* --filter|-f= --mode|-m= --bypass-lock --help|-h";

/// `tsup --help` (tsup 9.0, cac); `--entry.*`, `--env.*`, `--define.*` take any name after the dot.
const TSUP: &str = "\
     --entry.*= --out-dir|-d= --format= --minify=* --minify-whitespace --minify-identifiers \
     --minify-syntax --keep-names --target= --legacy-output --dts=* --dts-resolve --dts-only \
     --experimental-dts=* --sourcemap=* --watch=* --ignore-watch= --onSuccess= --env.*= \
     --inject= --define.*= --external= --global-name= --jsxFactory= --jsxFragment= \
     --replaceNodeEnv --no-splitting --clean --silent --pure= --metafile --platform= \
     --loader= --tsconfig= --config= --no-config --shims --inject-style --treeshake=* \
     --publicDir=* --killSignal= --cjsInterop --help|-h --version|-v";

/// `tsdown --help` (tsdown 0.23, cac).
const TSDOWN: &str = "\
     --config|-c= --config-loader= --no-config --format|-f= --clean --deps.never-bundle= \
     --minify --devtools --debug=* --target= --logLevel|-l= --fail-on-warn --no-write \
     --out-dir|-d= --treeshake --sourcemap --shims --platform= --dts --publint --attw \
     --unused --watch|-w=* --ignore-watch= --from-vite=* --report --env.*= --env-file= \
     --env-prefix= --on-success= --copy= --tsconfig= --unbundle --root= --exe \
     --workspace|-W=* --concurrency= --filter|-F= --exports --help|-h --version|-v";

/// `turbo run --help` (turbo 2.11, clap) with turbo's global flags; `[VALUE]` when the next word is no option, `[=VALUE]` only attached.
const TURBO_RUN: &str = "\
     --cache= --force=* --remote-only=* --remote-cache-read-only=* --no-cache \
     --cache-workers= --dry-run=* --graph=* --daemon --no-daemon --profile=* --anon-profile=* \
     --summarize=* --parallel --cache-dir= --concurrency= --continue=? --single-package \
     --framework-inference=* --global-deps= --env-mode=* --filter|-F= --affected \
     --output-logs= --log-order= --json --log-file=* --only --log-prefix= --help|-h --version \
     --skip-infer --no-update-notifier --api= --color --cwd= --heap= --ui= --login= \
     --no-color --preflight --remote-cache-timeout= --team= --token= --trace= --verbosity= \
     --experimental-otel-enabled=* --experimental-otel-protocol= \
     --experimental-otel-endpoint= --experimental-otel-timeout-ms= \
     --experimental-otel-interval-ms= --experimental-otel-header= \
     --experimental-otel-resource= --experimental-otel-metrics-run-summary=* \
     --experimental-otel-metrics-task-details=* --experimental-otel-use-remote-cache-token=* \
     --dangerously-disable-package-manager-check --root-turbo-json=";

/// `drizzle-kit generate --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_GENERATE: &str = "\
     --config= --dialect= --driver= --casing= --schema= --out= --name= --breakpoints --custom \
     --prefix= --help|-h --version|-v";

/// `drizzle-kit migrate --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_MIGRATE: &str = "\
     --config= --help|-h --version|-v";

/// `drizzle-kit push --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_PUSH: &str = "\
     --config= --dialect= --casing= --schema= --tablesFilter= --schemaFilters= \
     --extensionsFilters= --url= --host= --port= --user= --password= --database= --ssl= \
     --auth-token= --tlsSecurity= --driver= --verbose --strict --force --help|-h --version|-v";

/// `drizzle-kit studio --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_STUDIO: &str = "\
     --config= --port= --host= --verbose --help|-h --version|-v";

/// `drizzle-kit check --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_CHECK: &str = "\
     --config= --dialect= --out= --help|-h --version|-v";

/// `drizzle-kit pull --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_PULL: &str = "\
     --config= --dialect= --out= --breakpoints --introspect-casing= --tablesFilter= \
     --schemaFilters= --extensionsFilters= --url= --host= --port= --user= --password= \
     --database= --ssl= --auth-token= --tlsSecurity= --driver= --help|-h --version|-v";

/// `drizzle-kit drop --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_DROP: &str = "\
     --config= --out= --driver= --help|-h --version|-v";

/// `drizzle-kit up --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_UP: &str = "\
     --config= --dialect= --out= --help|-h --version|-v";

/// `drizzle-kit export --help` (drizzle-kit 0.31, brocli).
const DRIZZLE_EXPORT: &str = "\
     --sql --config= --dialect= --schema= --help|-h --version|-v";

/// `changeset add --help` (@changesets/cli 3.2, cac).
const CHANGESET_ADD: &str = "\
     --empty --open --since= --message|-m= --major= --minor= --patch= --version|-v --help|-h";

/// `changeset version --help` (@changesets/cli 3.2, cac).
const CHANGESET_VERSION: &str = "\
     --ignore= --snapshot=* --snapshot-prerelease-template= --allow-no-changes --help|-h";

/// `changeset publish --help` (@changesets/cli 3.2, cac).
const CHANGESET_PUBLISH: &str = "\
     --otp= --tag= --from-pack-dir= --git-tag --stage --help|-h";

/// `changeset status --help` (@changesets/cli 3.2, cac).
const CHANGESET_STATUS: &str = "\
     --since= --verbose|-v --output|-o= --allow-no-changes --help|-h";

/// `wrangler deploy --help` (wrangler 4.175).
const WRANGLER_DEPLOY: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --profile= \
     --version|-v --name= --tag= --message= --no-bundle --outdir= --outfile= \
     --compatibility-date= --compatibility-flags|--compatibility-flag=+ --latest --assets= \
     --var=+ --define=+ --alias=+ --jsx-factory= --jsx-fragment= --tsconfig= --minify \
     --upload-source-maps --dry-run --secrets-file= --keep-vars --strict \
     --durable-objects-code-update-mode= --triggers|--schedule|--schedules=+ \
     --routes|--route=+ --experimental-route-zones|--x-route-zones --zone|--zones=+ \
     --zone-id|--zone-ids=+ --domains|--domain=+ --metafile= --logpush --old-asset-ttl= \
     --dispatch-namespace= --containers-rollout= --autoconfig";

/// `wrangler dev --help` (wrangler 4.175).
const WRANGLER_DEV: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --profile= \
     --version|-v --name= --compatibility-date= --compatibility-flags|--compatibility-flag=+ \
     --latest --assets= --no-bundle --ip= --port= --inspector-port= --inspector-ip= \
     --routes|--route=+ --host= --local-protocol= --https-key-path= --https-cert-path= \
     --local-upstream= --infer-origin-from-routes --upstream-protocol= --var=+ --define=+ \
     --alias=+ --jsx-factory= --jsx-fragment= --tsconfig= --remote|-r --local|-l --minify \
     --persist-to= --live-reload --test-scheduled --log-level= --show-interactive-dev-session \
     --types --tunnel --tunnel-name= --tunnel-allowed-mail=+";

/// `wrangler pages deploy --help` (wrangler 4.175).
const WRANGLER_PAGES_DEPLOY: &str = "\
     --cwd= --env-file=+ --help|-h --install-skills --profile= --version|-v --project-name= \
     --branch= --commit-hash= --commit-message= --commit-dirty --skip-caching --no-bundle \
     --upload-source-maps";

/// `wrangler d1 execute --help` (wrangler 4.175).
const WRANGLER_D1_EXECUTE: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --profile= \
     --version|-v --command= --file= --yes|-y --local --remote --persist-to= --json --preview";

/// `wrangler d1 migrations apply --help` (wrangler 4.175).
const WRANGLER_D1_MIGRATIONS_APPLY: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --profile= \
     --version|-v --local --remote --preview --persist-to= --force|-y";

/// `wrangler kv key put --help` (wrangler 4.175).
const WRANGLER_KV_KEY_PUT: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --profile= \
     --version|-v --path= --binding= --namespace-id= --preview --ttl= --expiration= \
     --metadata= --local --remote --persist-to=";

/// `wrangler secret put --help` (wrangler 4.175).
const WRANGLER_SECRET_PUT: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --profile= \
     --version|-v --name=";

/// `wrangler tail --help` (wrangler 4.175).
const WRANGLER_TAIL: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --profile= \
     --version|-v --format= --status= --header= --method=+ --sampling-rate= --search= --ip=+ \
     --version-id=";

/// `wrangler types --help` (wrangler 4.175).
const WRANGLER_TYPES: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --profile= \
     --version|-v --env-interface= --include-runtime --include-env --strict-vars \
     --include-main-module --check";

/// `wrangler login --help` (wrangler 4.175).
const WRANGLER_LOGIN: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --version|-v \
     --browser --scopes=+ --callback-host= --callback-port= --scopes-list --use-keyring \
     --device";

/// `wrangler whoami --help` (wrangler 4.175).
const WRANGLER_WHOAMI: &str = "\
     --config|-c= --cwd= --env|-e= --env-file=+ --help|-h --install-skills --version|-v \
     --account= --json";
