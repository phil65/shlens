//! Python apps: the servers that run an app from code (uvicorn, gunicorn, granian,
//! hypercorn, `fastapi dev|run`, `streamlit run`), notebooks (marimo, `jupyter
//! nbconvert` / `lab` / `notebook`, IPython) and alembic's migrations.

use super::pyopts::{self, ARGPARSE, ARGPARSE_EXACT, CLICK};
use super::python::{asked, file_targets, opts};
use super::*;

pub(super) fn is_tool(name: &str) -> bool {
    matches!(
        name,
        "uvicorn"
            | "gunicorn"
            | "granian"
            | "hypercorn"
            | "fastapi"
            | "streamlit"
            | "marimo"
            | "jupyter"
            | "jupyter-nbconvert"
            | "ipython"
            | "alembic"
    )
}

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "uvicorn" | "gunicorn" | "granian" | "hypercorn" => server(cx),
        "fastapi" => fastapi(cx),
        "streamlit" => streamlit(cx),
        "marimo" => marimo(cx),
        "jupyter" => jupyter(cx, cx.args),
        "jupyter-nbconvert" => nbconvert(cx, cx.args),
        "ipython" => ipython(cx),
        "alembic" => alembic(cx),
        _ => None,
    }
}

// ------------------------------------------------------------------ servers

/// The files the servers read: certificates, keys, static folders, PasteDeploy configs.
const SERVER_READ: &[&str] = &[
    "--ssl-keyfile",
    "--ssl-certfile",
    "--ssl-ca-certs",
    "--keyfile",
    "--certfile",
    "--ca-certs",
    "--ssl-certificate",
    "--ssl-ca",
    "--ssl-crl",
    "--static-path-mount",
    "--paste",
];

/// The files the servers write: PID files, logs, Unix sockets, the worker heartbeat
/// folder.
const SERVER_WRITTEN: &[&str] = &[
    "--pid",
    "--pid-file",
    "--access-logfile",
    "--error-logfile",
    "--uds",
    "--control-socket",
    "--worker-tmp-dir",
];

/// `uvicorn APP`, `gunicorn APP`, `granian APP`, `hypercorn APP`: the app's code runs.
fn server(cx: &Cx) -> Option<Operation> {
    let (table, style, configs): (&'static str, _, &[&str]) = match cx.name {
        "uvicorn" => (UVICORN, CLICK, &["--env-file", "--log-config"]),
        "gunicorn" => (
            GUNICORN,
            ARGPARSE,
            &["--config", "--log-config", "--log-config-json"],
        ),
        "granian" => (GRANIAN, CLICK, &["--env-files", "--log-config"]),
        _ => (HYPERCORN, ARGPARSE, &["--config", "--log-config"]),
    };
    let a = opts!(cx.args, table, style, cx.name, cx.name);
    let [app] = a.operands.as_slice() else {
        return None;
    };
    let mut phrase = format!("serve the app {} with {}", q(&app.text), cx.name);
    if a.has(&["--reload"]) && cx.name != "granian"
        || a.value(&["--reload"]).is_some_and(|v| v.text == "true")
    {
        phrase.push_str(", reloading on changes");
    }
    if let Some(d) = a.value(&["--app-dir", "--chdir", "--working-dir"]) {
        phrase.push_str(&format!(", from {}", cx.show(d)));
    }
    // gunicorn's checks load the app without serving it.
    if a.has(&["--check-config", "--print-config"]) {
        return None;
    }
    if a.has(&["--daemon"]) {
        phrase.push_str(", in the background");
    }
    let mut inputs = Vec::new();
    for name in configs.iter().chain(SERVER_READ) {
        // gunicorn and hypercorn also take `python:module` configs.
        let files: Vec<&Word> = a
            .values(&[name])
            .into_iter()
            .filter(|w| !w.text.contains(':'))
            .collect();
        inputs.extend(file_targets(cx, &files));
    }
    let mut outputs = Vec::new();
    for name in SERVER_WRITTEN {
        // `-` is the standard output or error.
        let files: Vec<&Word> = a
            .values(&[name])
            .into_iter()
            .filter(|w| w.text != "-")
            .collect();
        outputs.extend(file_targets(cx, &files));
    }
    Some(
        op(
            Category::RunCode,
            &phrase,
            &format!("serve with {}", cx.name),
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

/// `fastapi dev|run [--help|-h …] (fastapi-cli of fastapi 0.12x, `fastapi dev --help`).
const FASTAPI: &str = "--host= --port= --reload --no-reload --reload-dir= --workers= \
    --root-path= --app= --entrypoint|-e= --proxy-headers --no-proxy-headers \
    --forwarded-allow-ips= --verbose|-v --help|-h";

fn fastapi(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    if sub == "--version" && cx.args.len() == 1 {
        return Some(crate::ops::system::version_op("fastapi"));
    }
    if !matches!(sub, "dev" | "run") {
        return None;
    }
    let a = opts!(
        cx.args.get(1..).unwrap_or_default(),
        FASTAPI,
        CLICK,
        "fastapi",
        &format!("fastapi {sub}")
    );
    if sub == "run" && a.has(&["--reload-dir"]) || sub == "dev" && a.has(&["--workers"]) {
        return None;
    }
    // `dev` reloads unless `--no-reload` comes last, `run` only with `--reload`.
    let reload = a
        .flags
        .iter()
        .rev()
        .find(|(f, _)| f == "--reload" || f == "--no-reload")
        .map_or(sub == "dev", |(f, _)| f == "--reload");
    let (what, inputs) = match a.operands.as_slice() {
        [] => ("the FastAPI app".to_string(), Vec::new()),
        [p] => (
            format!("the FastAPI app in {}", cx.show(p)),
            vec![cx.target(p)],
        ),
        _ => return None,
    };
    let reloading = if reload { ", reloading on changes" } else { "" };
    Some(
        op(
            Category::RunCode,
            &format!("serve {what} with fastapi{reloading}"),
            "serve with fastapi",
        )
        .inputs(inputs),
    )
}

fn streamlit(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    if sub == "--version" && cx.args.len() == 1 {
        return Some(crate::ops::system::version_op("streamlit"));
    }
    if sub != "run" {
        return None;
    }
    // The words after the app are its own.
    let rest = cx.args.get(1..).unwrap_or_default();
    let (a, at) = pyopts::before_operand(rest, STREAMLIT_RUN, CLICK)?;
    if let Some(o) = asked(&a, "streamlit", "streamlit run") {
        return Some(o);
    }
    let app = rest.get(at)?;
    let args = rest.get(at + 1..).unwrap_or_default();
    // The options may also follow the app (click reads them up to `--`).
    let (own, script_args) = after_dashdash(args);
    let after = pyopts::read(own, STREAMLIT_RUN, CLICK)?;
    // `--help` after the app may be the app's own.
    if after.has(&["--help"]) {
        return None;
    }
    let mut script: Vec<Word> = after.operands.iter().map(|w| (*w).clone()).collect();
    script.extend(script_args.iter().cloned());
    let remote = app.text.contains("://");
    Some(
        op(
            Category::RunCode,
            &format!(
                "run the Streamlit app {}{}",
                cx.show(app),
                with_args(&script)
            ),
            "run Streamlit app",
        )
        .inputs(if remote {
            Vec::new()
        } else {
            vec![cx.target(app)]
        }),
    )
}

// ------------------------------------------------------------------ notebooks

fn marimo(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(
        cx.args,
        "--version --log-level= --quiet|-q --yes|-y --development-mode --help|-h",
        CLICK,
    )?;
    if let Some(o) = asked(&global, "marimo", "marimo") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let mut rest = cx.args.get(at + 1..).unwrap_or_default();
    let mut what = format!("marimo {sub}");
    let mut kind = "";
    let table = match sub {
        "edit" => MARIMO_EDIT,
        "run" => MARIMO_RUN,
        "new" => MARIMO_NEW,
        "convert" => MARIMO_CONVERT,
        "check" => MARIMO_CHECK,
        "export" => {
            let (a, at) = pyopts::before_operand(rest, "--help|-h", CLICK)?;
            if let Some(o) = asked(&a, "marimo", "marimo export") {
                return Some(o);
            }
            if at != 0 {
                return None;
            }
            let fmt = rest.first()?.text.as_str();
            rest = rest.get(1..).unwrap_or_default();
            what = format!("marimo export {fmt}");
            match fmt {
                "html" => {
                    kind = "HTML";
                    MARIMO_EXPORT_HTML
                }
                "html-wasm" => {
                    kind = "WebAssembly HTML";
                    MARIMO_EXPORT_HTML_WASM
                }
                "ipynb" => {
                    kind = "a Jupyter notebook";
                    MARIMO_EXPORT_IPYNB
                }
                "md" => {
                    kind = "Markdown";
                    MARIMO_EXPORT_MD
                }
                "script" => {
                    kind = "a Python script";
                    MARIMO_EXPORT_SCRIPT
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    // Options may follow the notebook; the words after `--` are the notebook's own.
    let a = opts!(rest, table, CLICK, "marimo", &what);
    let nb = a
        .operands
        .first()
        .copied()
        .filter(|_| !matches!(sub, "check" | "convert"));
    let show = |w: &Word| cx.show(w);
    Some(match sub {
        "edit" => match nb {
            Some(n) => op(
                Category::RunCode,
                &format!("edit the marimo notebook {}", show(n)),
                "marimo edit",
            )
            .inputs(vec![cx.target(n)])
            .outputs(vec![cx.target(n)]),
            None => op(Category::RunCode, "start the marimo editor", "marimo edit"),
        },
        "run" => {
            let n = nb?;
            op(
                Category::RunCode,
                &format!("run the marimo notebook {} as an app", show(n)),
                "marimo run",
            )
            .inputs(vec![cx.target(n)])
        }
        "new" if nb.is_none() => op(
            Category::RunCode,
            "start the marimo editor on a new notebook",
            "marimo new",
        ),
        "convert" => {
            let [src] = a.operands.as_slice() else {
                return None;
            };
            match a.value(&["--output"]) {
                Some(out) => op(
                    Category::Write,
                    &format!(
                        "convert {} to a marimo notebook in {}",
                        show(src),
                        show(out)
                    ),
                    "convert",
                )
                .inputs(vec![cx.target(src)])
                .outputs(vec![cx.target(out)]),
                None => op(
                    Category::Transform,
                    &format!("convert {} to a marimo notebook", show(src)),
                    "convert",
                )
                .inputs(vec![cx.target(src)])
                .outputs(vec![Target::Stdout]),
            }
        }
        "check" => {
            let what = match a.operands.as_slice() {
                [] => "the marimo notebooks".to_string(),
                [one] => format!("the marimo notebook {}", show(one)),
                many => format!(
                    "the marimo notebooks {}",
                    list(many.iter().map(|w| show(w)).collect())
                ),
            };
            let targets = cx.targets(&a.operands);
            if a.has(&["--fix"]) {
                op(Category::Edit, &format!("check and fix {what}"), "check")
                    .inputs(targets.clone())
                    .outputs(targets)
            } else {
                op(Category::Other, &format!("check {what}"), "check").inputs(targets)
            }
        }
        "export" => {
            let n = nb?;
            // The notebook runs for the formats with outputs.
            let category = if matches!(kind, "HTML" | "a Jupyter notebook") || a.has(&["--execute"])
            {
                Category::RunCode
            } else {
                Category::Write
            };
            match a.value(&["--output"]) {
                Some(out) => op(
                    category,
                    &format!(
                        "export the marimo notebook {} as {kind} to {}",
                        show(n),
                        show(out)
                    ),
                    "export",
                )
                .inputs(vec![cx.target(n)])
                .outputs(vec![cx.target(out)]),
                None => op(
                    category,
                    &format!("export the marimo notebook {} as {kind}", show(n)),
                    "export",
                )
                .inputs(vec![cx.target(n)])
                .outputs(vec![Target::Stdout]),
            }
        }
        _ => return None,
    })
}

/// `jupyter-nbconvert --help` (nbconvert 7.18; traitlets): its flags and aliases. A
/// `--Class.trait=value` setting leaves the command unknown.
const NBCONVERT: &str = "--debug --show-config --show-config-json --generate-config -y \
    --execute --allow-errors --stdin --stdout --inplace --clear-output --coalesce-streams \
    --no-prompt --no-input --allow-chromium-download --disable-chromium-sandbox --show-input \
    --embed-images --sanitize-html --log-level= --config= --to= --template= --template-file= \
    --theme= --sanitize_html= --writer= --post= --output= --output-dir= --reveal-prefix= \
    --nbformat= --help|-h --version";

const JUPYTER_LAB_CLEAN: &str = "--all --extensions --settings --static --app-dir= --debug \
    --show-config --show-config-json --generate-config -y --log-level= --config= --help|-h --version";

const JUPYTER_LAB_BUILD: &str = "--name= --version= --dev-build= --minimize= --app-dir= --debug \
    --show-config --show-config-json --generate-config -y --log-level= --config= --help|-h";

const JUPYTER_LAB_SUBCOMMANDS: &[&str] = &[
    "build",
    "clean",
    "path",
    "paths",
    "workspace",
    "workspaces",
    "licenses",
    "extension",
    "check",
];

fn jupyter(cx: &Cx, args: &[Word]) -> Option<Operation> {
    let sub = args.first()?.text.as_str();
    let rest = args.get(1..).unwrap_or_default();
    match sub {
        "nbconvert" => nbconvert(cx, rest),
        "lab" => match rest.first().map(|w| w.text.as_str()) {
            Some("clean") => {
                let a = opts!(
                    &rest[1..],
                    JUPYTER_LAB_CLEAN,
                    ARGPARSE_EXACT,
                    "jupyter",
                    "jupyter lab clean"
                );
                if !a.operands.is_empty()
                    || a.has(&[
                        "--config",
                        "--generate-config",
                        "--show-config",
                        "--show-config-json",
                    ])
                {
                    return None;
                }
                // `staging` always, the others when named (jupyterlab's `clean`).
                let folders: Vec<&str> = ["staging", "extensions", "settings", "static"]
                    .into_iter()
                    .filter(|f| *f == "staging" || a.has(&[&format!("--{f}")]))
                    .collect();
                let all = a.has(&["--all"]);
                let what = if all {
                    "the JupyterLab application folder".to_string()
                } else {
                    let noun = if folders.len() == 1 {
                        "folder"
                    } else {
                        "folders"
                    };
                    let names = list(folders.iter().map(|f| f.to_string()).collect());
                    format!("the JupyterLab {names} {noun}")
                };
                let mut o = op(
                    Category::Delete,
                    &format!("delete {what}"),
                    "jupyter lab clean",
                );
                if let Some(dir) = a.value(&["--app-dir"]) {
                    o.phrase.push_str(&format!(" in {}", cx.show(dir)));
                    let base = dir.text.trim_end_matches('/');
                    o.outputs = if all {
                        vec![cx.target(dir)]
                    } else {
                        folders
                            .iter()
                            .map(|f| cx.target(&crate::ops::sub_word(dir, &format!("{base}/{f}"))))
                            .collect()
                    };
                }
                Some(o)
            }
            Some("build") => {
                let a = opts!(
                    &rest[1..],
                    JUPYTER_LAB_BUILD,
                    ARGPARSE_EXACT,
                    "jupyter",
                    "jupyter lab build"
                );
                if !a.operands.is_empty()
                    || a.has(&[
                        "--config",
                        "--generate-config",
                        "--show-config",
                        "--show-config-json",
                    ])
                {
                    return None;
                }
                let mut o = op(
                    Category::Write,
                    "build the JupyterLab application",
                    "jupyter lab build",
                );
                if let Some(dir) = a.value(&["--app-dir"]) {
                    o.phrase.push_str(&format!(" in {}", cx.show(dir)));
                    o.outputs = vec![cx.target(dir)];
                }
                Some(o)
            }
            Some(s) if JUPYTER_LAB_SUBCOMMANDS.contains(&s) => None,
            _ if rest.iter().all(|w| !w.text.starts_with('-')) && rest.len() <= 1 => Some(
                op(Category::RunCode, "start JupyterLab", "jupyter lab")
                    .inputs(cx.targets(&rest.iter().collect::<Vec<_>>())),
            ),
            _ => None,
        },
        // Commands, no notebooks.
        "notebook"
            if rest
                .first()
                .is_some_and(|w| matches!(w.text.as_str(), "list" | "stop" | "password")) =>
        {
            None
        }
        "notebook" if rest.iter().all(|w| !w.text.starts_with('-')) && rest.len() <= 1 => Some(
            op(
                Category::RunCode,
                "start Jupyter Notebook",
                "jupyter notebook",
            )
            .inputs(cx.targets(&rest.iter().collect::<Vec<_>>())),
        ),
        _ => None,
    }
}

fn nbconvert(cx: &Cx, args: &[Word]) -> Option<Operation> {
    let a = opts!(
        args,
        NBCONVERT,
        ARGPARSE_EXACT,
        "jupyter",
        "jupyter nbconvert"
    );
    if a.operands.is_empty()
        || a.has(&[
            "--stdin",
            "--generate-config",
            "--show-config",
            "--show-config-json",
            "--post",
            "--writer",
        ])
    {
        return None;
    }
    let files = list(a.operands.iter().map(|w| cx.show(w)).collect());
    let targets = cx.targets(&a.operands);
    let execute = a.has(&["--execute"]);
    // `--config FILE` loads Python code; `--output NAME` names a file whose extension
    // the exporter adds.
    if a.has(&["--config", "--output"]) {
        return None;
    }
    // `--clear-output` saves the notebook in place (tried with nbconvert 7.18: also with
    // `--to html`, which is not read here).
    if a.has(&["--clear-output"]) {
        if a.has(&["--to", "--output-dir", "--stdout"]) {
            return None;
        }
        let (category, phrase) = if execute {
            (
                Category::RunCode,
                format!("run {files}, clearing its outputs in place"),
            )
        } else {
            (Category::Edit, format!("clear the outputs of {files}"))
        };
        return Some(
            op(category, &phrase, "clear outputs")
                .inputs(targets.clone())
                .outputs(targets),
        );
    }
    if a.has(&["--inplace"]) {
        let phrase = if execute {
            format!("run {files} and save the results in place")
        } else {
            format!("rewrite {files} in place")
        };
        let category = if execute {
            Category::RunCode
        } else {
            Category::Edit
        };
        return Some(
            op(category, &phrase, "convert")
                .inputs(targets.clone())
                .outputs(targets),
        );
    }
    let to = a
        .value(&["--to"])
        .map_or("HTML".to_string(), |t| q(&t.text));
    let run = if execute { "run and " } else { "" };
    let mut o = op(
        if execute {
            Category::RunCode
        } else {
            Category::Write
        },
        &format!("{run}convert {files} to {to}"),
        "convert",
    )
    .inputs(targets);
    if a.has(&["--stdout"]) {
        o.outputs = vec![Target::Stdout];
    } else if let Some(dir) = a.value(&["--output-dir"]) {
        o.phrase.push_str(&format!(" in {}", cx.show(dir)));
        o.outputs = vec![cx.target(dir)];
    } else {
        let ext = match a.value(&["--to"]) {
            // nbconvert asks for a format and writes nothing.
            None => None,
            Some(t) if t.dynamic => None,
            Some(t) => match t.text.to_ascii_lowercase().as_str() {
                "html" => Some("html"),
                "slides" => Some("slides.html"),
                "pdf" | "webpdf" | "qtpdf" => Some("pdf"),
                "latex" => Some("tex"),
                "markdown" => Some("md"),
                "rst" => Some("rst"),
                "asciidoc" => Some("asciidoc"),
                "python" => Some("py"),
                "qtpng" => Some("png"),
                // `--nbformat 3` names it `a.v3.ipynb`.
                "notebook" if !a.has(&["--nbformat"]) => Some("nbconvert.ipynb"),
                _ => None,
            },
        };
        if let Some(ext) = ext {
            o.outputs = a
                .operands
                .iter()
                // The name of `"$F"` is not known.
                .filter(|w| !w.dynamic || w.text.ends_with(".ipynb"))
                .map(|w| {
                    let base = w.text.strip_suffix(".ipynb").unwrap_or(&w.text);
                    let out = super::super::sub_word(w, &format!("{base}.{ext}"));
                    cx.target(&out)
                })
                .collect();
        }
    }
    Some(o)
}

/// `ipython --help` (IPython 9.19; traitlets).
const IPYTHON: &str = "--debug --show-config --show-config-json --quiet --init --autoindent \
    --no-autoindent --automagic --no-automagic --pdb --no-pdb --pprint --no-pprint --color-info \
    --no-color-info --ignore-cwd --no-ignore-cwd --nosep --pylab=* --matplotlib=* \
    --autoedit-syntax --no-autoedit-syntax --simple-prompt --no-simple-prompt --banner \
    --no-banner --confirm-exit --no-confirm-exit --tip --no-tip --term-title --no-term-title \
    --classic --quick -i --log-level= --profile-dir= --profile= --ipython-dir= --config= \
    --autocall= --colors= --theme= --logfile= --logappend= -c= -m= --ext= --gui= \
    --cache-size= --help|-h --version|-V";

fn ipython(cx: &Cx) -> Option<Operation> {
    // The words after the script are its own.
    let (a, at) = pyopts::before_operand(cx.args, IPYTHON, ARGPARSE_EXACT)?;
    if let Some(o) = asked(&a, "ipython", "ipython") {
        return Some(o);
    }
    let mut o = ipython_run(cx, &a, at)?;
    o.inputs.extend(file_targets(cx, &a.values(&["--config"])));
    o.outputs
        .extend(file_targets(cx, &a.values(&["--logfile", "--logappend"])));
    Some(o)
}

/// What IPython runs: code, a module, a script or the shell.
fn ipython_run(cx: &Cx, a: &Args, at: usize) -> Option<Operation> {
    let after = " with IPython";
    if let Some(code) = a.value(&["-c"]) {
        return (at == cx.args.len()).then(|| {
            op(
                Category::RunCode,
                &format!("run Python: {}{after}", q(&code.text)),
                "run IPython",
            )
        });
    }
    if let Some(m) = a.value(&["-m"]) {
        return Some(op(
            Category::RunCode,
            &format!("run the Python module {}{after}", q(&m.text)),
            "run IPython",
        ));
    }
    match cx.args.get(at) {
        None => Some(op(Category::RunCode, "start IPython", "start IPython")),
        Some(script) => Some(
            op(
                Category::RunCode,
                &format!(
                    "run the Python script {}{},{after}",
                    cx.show(script),
                    with_args(cx.args.get(at + 1..).unwrap_or_default())
                ),
                "run IPython",
            )
            .inputs(vec![cx.target(script)]),
        ),
    }
}

// ------------------------------------------------------------------ alembic

/// `alembic --help` (alembic 1.20): the options before the command.
const ALEMBIC: &str = "--help|-h --version --config|-c= --name|-n= -x= --raiseerr --quiet|-q";

fn alembic(cx: &Cx) -> Option<Operation> {
    let (global, at) = pyopts::before_operand(cx.args, ALEMBIC, ARGPARSE)?;
    if let Some(o) = asked(&global, "alembic", "alembic") {
        return Some(o);
    }
    let sub = cx.args.get(at)?.text.as_str();
    let rest = cx.args.get(at + 1..).unwrap_or_default();
    let table = match sub {
        "upgrade" => ALEMBIC_UPGRADE,
        "downgrade" => ALEMBIC_DOWNGRADE,
        "revision" => ALEMBIC_REVISION,
        "current" => ALEMBIC_CURRENT,
        "history" => ALEMBIC_HISTORY,
        "heads" => ALEMBIC_HEADS,
        "stamp" => ALEMBIC_STAMP,
        "check" => ALEMBIC_CHECK,
        _ => return None,
    };
    let a = opts!(rest, table, ARGPARSE, "alembic", &format!("alembic {sub}"));
    let inputs = file_targets(cx, &global.values(&["--config"]));
    // `revision --version-path DIR`: the migration is written there.
    let version_dirs = file_targets(cx, &a.values(&["--version-path"]));
    let sql = a.has(&["--sql"]);
    let o = match (sub, a.operands.as_slice()) {
        ("upgrade" | "downgrade", [rev]) => {
            let back = if sub == "downgrade" { " back" } else { "" };
            let phrase = format!(
                "migrate the database{back} to {} with alembic",
                q(&rev.text)
            );
            if sql {
                op(
                    Category::Print,
                    &format!("print the SQL to {phrase}"),
                    "print SQL",
                )
                .outputs(vec![Target::Stdout])
            } else {
                op(Category::RunCode, &phrase, "migrate")
            }
        }
        ("stamp", revs) if !revs.is_empty() => op(
            Category::RunCode,
            &format!(
                "mark the database as at {} with alembic",
                list(quoted(revs))
            ),
            "stamp",
        ),
        ("revision", []) => {
            let what = match a.value(&["--message"]) {
                Some(m) => format!("the migration {}", q(&m.text)),
                None => "a migration".to_string(),
            };
            // `--autogenerate` compares with the database: the project's env.py runs.
            let category = if a.has(&["--autogenerate"]) {
                Category::RunCode
            } else {
                Category::Write
            };
            op(category, &format!("create {what} with alembic"), "revision")
        }
        ("current", []) => op(
            Category::RunCode,
            "show the current database revision with alembic",
            "current",
        ),
        ("check", []) => op(
            Category::RunCode,
            "check the database against the models with alembic",
            "check",
        ),
        ("history", []) => op(
            Category::Print,
            "show the migration history with alembic",
            "history",
        )
        .outputs(vec![Target::Stdout]),
        ("heads", []) => op(
            Category::Print,
            "show the migration heads with alembic",
            "heads",
        )
        .outputs(vec![Target::Stdout]),
        _ => return None,
    };
    let mut o = o.inputs(inputs);
    o.outputs.extend(version_dirs);
    Some(o)
}

// ------------------------------------------------------------------ option tables

/// `uvicorn --help` (uvicorn 0.58; click).
const UVICORN: &str = "--host= --port= --uds= --fd= --reload --reload-dir= --reload-include= --reload-exclude= \
    --reload-delay= --workers= --loop= --http= --http2 --ws= --ws-max-size= --ws-max-queue= \
    --ws-ping-interval= --ws-ping-timeout= --ws-per-message-deflate= --lifespan= \
    --interface= --env-file= --log-config= --log-level= --access-log --no-access-log \
    --use-colors --no-use-colors --proxy-headers --no-proxy-headers --server-header \
    --no-server-header --date-header --no-date-header --forwarded-allow-ips= --root-path= \
    --limit-concurrency= --backlog= --limit-max-requests= --limit-max-requests-jitter= \
    --limit-connection-max-age= --timeout-keep-alive= --timeout-graceful-shutdown= \
    --timeout-lame-duck= --timeout-worker-healthcheck= --ssl-keyfile= --ssl-certfile= \
    --ssl-keyfile-password= --ssl-version= --ssl-cert-reqs= --ssl-ca-certs= --ssl-ciphers= \
    --header= --version --app-dir= --h11-max-incomplete-event-size= --reset-contextvars \
    --factory --help";

/// `gunicorn --help` (gunicorn 27.0; argparse).
const GUNICORN: &str = "--help|-h --version|-v --config|-c= --bind|-b= --backlog= --workers|-w= \
    --worker-class|-k= --threads= --worker-connections= --max-requests= \
    --max-requests-jitter= --timeout|-t= --graceful-timeout= --keep-alive= \
    --limit-request-line= --limit-request-fields= --limit-request-field_size= --reload \
    --reload-engine= --reload-extra-file= --spew --check-config --print-config --preload \
    --no-sendfile --reuse-port --chdir= --daemon|-D --env|-e= --pid|-p= --worker-tmp-dir= \
    --user|-u= --group|-g= --umask|-m= --initgroups --forwarded-allow-ips= --access-logfile= \
    --disable-redirect-access-to-syslog --access-logformat= --error-logfile|--log-file= \
    --log-level= --capture-output --logger-class= --log-config= --log-config-json= \
    --log-syslog-to= --log-syslog --log-syslog-prefix= --log-syslog-facility= \
    --enable-stdio-inheritance|-R --statsd-host= --dogstatsd-tags= --statsd-prefix= \
    --enable-backlog-metric --name|-n= --pythonpath= --paste|--paster= --proxy-protocol=* \
    --proxy-allow-from= --protocol= --uwsgi-allow-from= --keyfile= --certfile= \
    --ssl-version= --cert-reqs= --ca-certs= --suppress-ragged-eofs --do-handshake-on-connect \
    --ciphers= --http-protocols= --http2-cleartext= --http2-max-concurrent-streams= \
    --http2-initial-window-size= --http2-max-frame-size= --http2-max-header-list-size= \
    --paste-global= --permit-obsolete-folding --strip-header-spaces \
    --permit-unconventional-http-method --permit-unconventional-http-version \
    --casefold-http-method --forwarder-headers= --header-map= --asgi-loop= --asgi-lifespan= \
    --asgi-disconnect-grace-period= --websocket-max-message-size= --http-parser= \
    --root-path= --dirty-app= --dirty-workers= --dirty-timeout= --dirty-threads= \
    --dirty-graceful-timeout= --control-socket= --control-socket-mode= --no-control-socket";

/// `granian --help` (granian 2.8; click).
const GRANIAN: &str = "--host= --port= --uds= --uds-permissions= --interface= --http= --ws --no-ws --workers= \
    --blocking-threads= --blocking-threads-idle-timeout= --runtime-threads= \
    --runtime-blocking-threads= --runtime-mode= --loop= --task-impl= --backlog= \
    --backpressure= --http1-buffer-size= --http1-header-read-timeout= --http1-keep-alive \
    --no-http1-keep-alive --http1-pipeline-flush --no-http1-pipeline-flush \
    --http2-adaptive-window --no-http2-adaptive-window \
    --http2-initial-connection-window-size= --http2-initial-stream-window-size= \
    --http2-keep-alive-interval= --http2-keep-alive-timeout= --http2-max-concurrent-streams= \
    --http2-max-frame-size= --http2-max-headers-size= --http2-max-send-buffer-size= --log \
    --no-log --log-level= --log-config= --access-log --no-access-log --access-log-fmt= \
    --ssl-certificate= --ssl-keyfile= --ssl-keyfile-password= --ssl-protocol-min= --ssl-ca= \
    --ssl-crl= --ssl-client-verify --no-ssl-client-verify --url-path-prefix= \
    --respawn-failed-workers --no-respawn-failed-workers --respawn-interval= \
    --rss-sample-interval= --rss-samples= --workers-lifetime= --workers-max-rss= \
    --workers-kill-timeout= --factory --no-factory --working-dir= --env-files= \
    --static-path-route= --static-path-mount= --static-path-dir-to-file= \
    --static-path-expires= --metrics --no-metrics --metrics-scrape-interval= \
    --metrics-address= --metrics-port= --reload --no-reload --reload-paths= \
    --reload-ignore-dirs= --reload-ignore-patterns= --reload-ignore-paths= --reload-tick= \
    --reload-ignore-worker-failure --no-reload-ignore-worker-failure --process-name= \
    --pid-file= --version --help";

/// `hypercorn --help` (hypercorn 0.18; argparse).
const HYPERCORN: &str = "--help|-h --access-log= --access-logfile= --access-logformat= --backlog= --bind|-b= \
    --ca-certs= --certfile= --cert-reqs= --ciphers= --config|-c= --daemon|-D --debug \
    --error-log= --error-logfile|--log-file= --graceful-timeout= --read-timeout= \
    --max-requests= --max-requests-jitter= --group|-g= --worker-class|-k= --keep-alive= \
    --keyfile= --keyfile-password= --insecure-bind= --log-config= --log-level= --pid|-p= \
    --quic-bind= --reload --root-path= --server-name= --statsd-host= --statsd-prefix= \
    --umask|-m= --user|-u= --verify-mode= --websocket-ping-interval= --workers|-w=";

/// `streamlit run --help` (streamlit 1.5x; click): its own options and the configuration options (`--server.port`).
const STREAMLIT_RUN: &str = "--global.disableWidgetStateDuplicationWarning= --global.showWarningOnDirectExecution= \
    --global.developmentMode= --global.e2eTest= --global.unitTest= --global.appTest= \
    --global.suppressDeprecationWarnings= --global.minCachedMessageSize= \
    --global.maxCachedMessageAge= --logger.level= --logger.messageFormat= \
    --logger.enableRich= --logger.hideWelcomeMessage= --client.showErrorDetails= \
    --client.toolbarMode= --client.disableDataExport= --client.showSidebarNavigation= \
    --client.showErrorLinks= --client.allowedOrigins= --runner.magicEnabled= \
    --runner.postScriptGC= --runner.fastReruns= --runner.enforceSerializableSessionState= \
    --runner.enumCoercion= --runner.parallelMaxWorkers= \
    --runner.cacheBackgroundRefreshMaxWorkers= --runner.cacheBackgroundRefreshTTLMultiplier= \
    --runner.connectionDefaultTTL= --runner.cacheHashSeed= --server.folderWatchList= \
    --server.folderWatchBlacklist= --server.fileWatcherType= \
    --server.enableExpensiveMemoryStats= --server.maxCacheDataSize= --server.headless= \
    --server.showEmailPrompt= --server.runOnSave= --server.allowRunOnSave= --server.address= \
    --server.port= --server.scriptHealthCheckEnabled= --server.baseUrlPath= \
    --server.customComponentBaseUrlPath= --server.enableCORS= --server.corsAllowedOrigins= \
    --server.allowedHosts= --server.enableXsrfProtection= --server.xsrfCookieSameSite= \
    --server.xsrfCookiePartitioned= --server.maxUploadSize= --server.maxMessageSize= \
    --server.maxWidgetStateSize= --server.enableWebsocketCompression= \
    --server.websocketPingInterval= --server.enableStaticServing= \
    --server.disconnectedSessionTTL= --server.enableAgentApi= --server.agentWaitTimeout= \
    --server.agentSessionTTL= --server.agentMaxSessions= --server.agentPreviewRows= \
    --server.trustedUserHeaders= --server.unsafeMetricsUserAttributes= \
    --browser.serverAddress= --browser.gatherUsageStats= --browser.serverPort= \
    --server.sslCertFile= --server.sslKeyFile= --ui.hideTopBar= \
    --magic.displayRootDocString= --magic.displayLastExprIfNoSemicolon= --theme.base= \
    --theme.primaryColor= --theme.sidebar.primaryColor= --theme.light.primaryColor= \
    --theme.dark.primaryColor= --theme.light.sidebar.primaryColor= \
    --theme.dark.sidebar.primaryColor= --theme.backgroundColor= \
    --theme.sidebar.backgroundColor= --theme.light.backgroundColor= \
    --theme.dark.backgroundColor= --theme.light.sidebar.backgroundColor= \
    --theme.dark.sidebar.backgroundColor= --theme.secondaryBackgroundColor= \
    --theme.sidebar.secondaryBackgroundColor= --theme.light.secondaryBackgroundColor= \
    --theme.dark.secondaryBackgroundColor= --theme.light.sidebar.secondaryBackgroundColor= \
    --theme.dark.sidebar.secondaryBackgroundColor= --theme.textColor= \
    --theme.sidebar.textColor= --theme.light.textColor= --theme.dark.textColor= \
    --theme.light.sidebar.textColor= --theme.dark.sidebar.textColor= --theme.redColor= \
    --theme.sidebar.redColor= --theme.light.redColor= --theme.dark.redColor= \
    --theme.light.sidebar.redColor= --theme.dark.sidebar.redColor= --theme.orangeColor= \
    --theme.sidebar.orangeColor= --theme.light.orangeColor= --theme.dark.orangeColor= \
    --theme.light.sidebar.orangeColor= --theme.dark.sidebar.orangeColor= \
    --theme.yellowColor= --theme.sidebar.yellowColor= --theme.light.yellowColor= \
    --theme.dark.yellowColor= --theme.light.sidebar.yellowColor= \
    --theme.dark.sidebar.yellowColor= --theme.blueColor= --theme.sidebar.blueColor= \
    --theme.light.blueColor= --theme.dark.blueColor= --theme.light.sidebar.blueColor= \
    --theme.dark.sidebar.blueColor= --theme.greenColor= --theme.sidebar.greenColor= \
    --theme.light.greenColor= --theme.dark.greenColor= --theme.light.sidebar.greenColor= \
    --theme.dark.sidebar.greenColor= --theme.violetColor= --theme.sidebar.violetColor= \
    --theme.light.violetColor= --theme.dark.violetColor= --theme.light.sidebar.violetColor= \
    --theme.dark.sidebar.violetColor= --theme.grayColor= --theme.sidebar.grayColor= \
    --theme.light.grayColor= --theme.dark.grayColor= --theme.light.sidebar.grayColor= \
    --theme.dark.sidebar.grayColor= --theme.redBackgroundColor= \
    --theme.sidebar.redBackgroundColor= --theme.light.redBackgroundColor= \
    --theme.dark.redBackgroundColor= --theme.light.sidebar.redBackgroundColor= \
    --theme.dark.sidebar.redBackgroundColor= --theme.orangeBackgroundColor= \
    --theme.sidebar.orangeBackgroundColor= --theme.light.orangeBackgroundColor= \
    --theme.dark.orangeBackgroundColor= --theme.light.sidebar.orangeBackgroundColor= \
    --theme.dark.sidebar.orangeBackgroundColor= --theme.yellowBackgroundColor= \
    --theme.sidebar.yellowBackgroundColor= --theme.light.yellowBackgroundColor= \
    --theme.dark.yellowBackgroundColor= --theme.light.sidebar.yellowBackgroundColor= \
    --theme.dark.sidebar.yellowBackgroundColor= --theme.blueBackgroundColor= \
    --theme.sidebar.blueBackgroundColor= --theme.light.blueBackgroundColor= \
    --theme.dark.blueBackgroundColor= --theme.light.sidebar.blueBackgroundColor= \
    --theme.dark.sidebar.blueBackgroundColor= --theme.greenBackgroundColor= \
    --theme.sidebar.greenBackgroundColor= --theme.light.greenBackgroundColor= \
    --theme.dark.greenBackgroundColor= --theme.light.sidebar.greenBackgroundColor= \
    --theme.dark.sidebar.greenBackgroundColor= --theme.violetBackgroundColor= \
    --theme.sidebar.violetBackgroundColor= --theme.light.violetBackgroundColor= \
    --theme.dark.violetBackgroundColor= --theme.light.sidebar.violetBackgroundColor= \
    --theme.dark.sidebar.violetBackgroundColor= --theme.grayBackgroundColor= \
    --theme.sidebar.grayBackgroundColor= --theme.light.grayBackgroundColor= \
    --theme.dark.grayBackgroundColor= --theme.light.sidebar.grayBackgroundColor= \
    --theme.dark.sidebar.grayBackgroundColor= --theme.redTextColor= \
    --theme.sidebar.redTextColor= --theme.light.redTextColor= --theme.dark.redTextColor= \
    --theme.light.sidebar.redTextColor= --theme.dark.sidebar.redTextColor= \
    --theme.orangeTextColor= --theme.sidebar.orangeTextColor= --theme.light.orangeTextColor= \
    --theme.dark.orangeTextColor= --theme.light.sidebar.orangeTextColor= \
    --theme.dark.sidebar.orangeTextColor= --theme.yellowTextColor= \
    --theme.sidebar.yellowTextColor= --theme.light.yellowTextColor= \
    --theme.dark.yellowTextColor= --theme.light.sidebar.yellowTextColor= \
    --theme.dark.sidebar.yellowTextColor= --theme.blueTextColor= \
    --theme.sidebar.blueTextColor= --theme.light.blueTextColor= --theme.dark.blueTextColor= \
    --theme.light.sidebar.blueTextColor= --theme.dark.sidebar.blueTextColor= \
    --theme.greenTextColor= --theme.sidebar.greenTextColor= --theme.light.greenTextColor= \
    --theme.dark.greenTextColor= --theme.light.sidebar.greenTextColor= \
    --theme.dark.sidebar.greenTextColor= --theme.violetTextColor= \
    --theme.sidebar.violetTextColor= --theme.light.violetTextColor= \
    --theme.dark.violetTextColor= --theme.light.sidebar.violetTextColor= \
    --theme.dark.sidebar.violetTextColor= --theme.grayTextColor= \
    --theme.sidebar.grayTextColor= --theme.light.grayTextColor= --theme.dark.grayTextColor= \
    --theme.light.sidebar.grayTextColor= --theme.dark.sidebar.grayTextColor= \
    --theme.linkColor= --theme.sidebar.linkColor= --theme.light.linkColor= \
    --theme.dark.linkColor= --theme.light.sidebar.linkColor= --theme.dark.sidebar.linkColor= \
    --theme.linkUnderline= --theme.sidebar.linkUnderline= --theme.light.linkUnderline= \
    --theme.dark.linkUnderline= --theme.light.sidebar.linkUnderline= \
    --theme.dark.sidebar.linkUnderline= --theme.codeTextColor= \
    --theme.sidebar.codeTextColor= --theme.light.codeTextColor= --theme.dark.codeTextColor= \
    --theme.light.sidebar.codeTextColor= --theme.dark.sidebar.codeTextColor= \
    --theme.codeBackgroundColor= --theme.sidebar.codeBackgroundColor= \
    --theme.light.codeBackgroundColor= --theme.dark.codeBackgroundColor= \
    --theme.light.sidebar.codeBackgroundColor= --theme.dark.sidebar.codeBackgroundColor= \
    --theme.font= --theme.sidebar.font= --theme.light.font= --theme.dark.font= \
    --theme.light.sidebar.font= --theme.dark.sidebar.font= --theme.fontFaces= \
    --theme.baseFontSize= --theme.baseFontWeight= --theme.metricValueFontSize= \
    --theme.metricValueFontWeight= --theme.headingFont= --theme.sidebar.headingFont= \
    --theme.light.headingFont= --theme.dark.headingFont= --theme.light.sidebar.headingFont= \
    --theme.dark.sidebar.headingFont= --theme.headingFontSizes= \
    --theme.sidebar.headingFontSizes= --theme.light.headingFontSizes= \
    --theme.dark.headingFontSizes= --theme.light.sidebar.headingFontSizes= \
    --theme.dark.sidebar.headingFontSizes= --theme.headingFontWeights= \
    --theme.sidebar.headingFontWeights= --theme.light.headingFontWeights= \
    --theme.dark.headingFontWeights= --theme.light.sidebar.headingFontWeights= \
    --theme.dark.sidebar.headingFontWeights= --theme.codeFont= --theme.sidebar.codeFont= \
    --theme.light.codeFont= --theme.dark.codeFont= --theme.light.sidebar.codeFont= \
    --theme.dark.sidebar.codeFont= --theme.codeFontSize= --theme.sidebar.codeFontSize= \
    --theme.light.codeFontSize= --theme.dark.codeFontSize= \
    --theme.light.sidebar.codeFontSize= --theme.dark.sidebar.codeFontSize= \
    --theme.codeFontWeight= --theme.sidebar.codeFontWeight= --theme.light.codeFontWeight= \
    --theme.dark.codeFontWeight= --theme.light.sidebar.codeFontWeight= \
    --theme.dark.sidebar.codeFontWeight= --theme.baseRadius= --theme.sidebar.baseRadius= \
    --theme.light.baseRadius= --theme.dark.baseRadius= --theme.light.sidebar.baseRadius= \
    --theme.dark.sidebar.baseRadius= --theme.buttonRadius= --theme.sidebar.buttonRadius= \
    --theme.light.buttonRadius= --theme.dark.buttonRadius= \
    --theme.light.sidebar.buttonRadius= --theme.dark.sidebar.buttonRadius= \
    --theme.paddingTop= --theme.sidebar.paddingTop= --theme.light.paddingTop= \
    --theme.dark.paddingTop= --theme.light.sidebar.paddingTop= \
    --theme.dark.sidebar.paddingTop= --theme.paddingBottom= --theme.sidebar.paddingBottom= \
    --theme.light.paddingBottom= --theme.dark.paddingBottom= \
    --theme.light.sidebar.paddingBottom= --theme.dark.sidebar.paddingBottom= \
    --theme.borderColor= --theme.sidebar.borderColor= --theme.light.borderColor= \
    --theme.dark.borderColor= --theme.light.sidebar.borderColor= \
    --theme.dark.sidebar.borderColor= --theme.dataframeBorderColor= \
    --theme.sidebar.dataframeBorderColor= --theme.light.dataframeBorderColor= \
    --theme.dark.dataframeBorderColor= --theme.light.sidebar.dataframeBorderColor= \
    --theme.dark.sidebar.dataframeBorderColor= --theme.dataframeHeaderBackgroundColor= \
    --theme.sidebar.dataframeHeaderBackgroundColor= \
    --theme.light.dataframeHeaderBackgroundColor= \
    --theme.dark.dataframeHeaderBackgroundColor= \
    --theme.light.sidebar.dataframeHeaderBackgroundColor= \
    --theme.dark.sidebar.dataframeHeaderBackgroundColor= --theme.dataframeHeaderTextColor= \
    --theme.sidebar.dataframeHeaderTextColor= --theme.light.dataframeHeaderTextColor= \
    --theme.dark.dataframeHeaderTextColor= --theme.light.sidebar.dataframeHeaderTextColor= \
    --theme.dark.sidebar.dataframeHeaderTextColor= --theme.showWidgetBorder= \
    --theme.sidebar.showWidgetBorder= --theme.light.showWidgetBorder= \
    --theme.dark.showWidgetBorder= --theme.light.sidebar.showWidgetBorder= \
    --theme.dark.sidebar.showWidgetBorder= --theme.showSidebarBorder= \
    --theme.chartCategoricalColors= --theme.sidebar.chartCategoricalColors= \
    --theme.light.chartCategoricalColors= --theme.dark.chartCategoricalColors= \
    --theme.light.sidebar.chartCategoricalColors= \
    --theme.dark.sidebar.chartCategoricalColors= --theme.chartSequentialColors= \
    --theme.sidebar.chartSequentialColors= --theme.light.chartSequentialColors= \
    --theme.dark.chartSequentialColors= --theme.light.sidebar.chartSequentialColors= \
    --theme.dark.sidebar.chartSequentialColors= --theme.chartDivergingColors= \
    --theme.sidebar.chartDivergingColors= --theme.light.chartDivergingColors= \
    --theme.dark.chartDivergingColors= --theme.light.sidebar.chartDivergingColors= \
    --theme.dark.sidebar.chartDivergingColors= --secrets.files= --help";

/// `marimo edit --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_EDIT: &str = "--config= --port|-p= --host= --proxy= --headless --token --no-token --token-password= \
    --token-password-file= --base-url= --allow-origins= --skip-update-check --no-sandbox \
    --trusted --untrusted --container-engine= --watch --skew-protection --no-skew-protection \
    --timeout= --session-ttl= --help|-h";

/// `marimo run --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_RUN: &str = "--config= --port|-p= --host= --proxy= --headless --token --no-token --token-password= \
    --token-password-file= --include-code --session-ttl= --watch --skew-protection \
    --no-skew-protection --base-url= --allow-origins= --redirect-console-to-browser \
    --no-sandbox --check --no-check --trusted --untrusted --container-engine= \
    --execute-opengraph-generators --show-tracebacks --no-show-tracebacks --help|-h";

/// `marimo new --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_NEW: &str = "--config= --port|-p= --host= --proxy= --headless --token --no-token --token-password= \
    --token-password-file= --base-url= --no-sandbox --skew-protection --no-skew-protection \
    --timeout= --help|-h";

/// `marimo convert --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_CONVERT: &str = "--output|-o= --help|-h";

/// `marimo check --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_CHECK: &str = "--fix --strict --verbose|-v --quiet|-q --unsafe-fixes --ignore-scripts --format= --select= --ignore= \
    --help|-h";

/// `marimo export html --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_EXPORT_HTML: &str = "--include-code --no-include-code --watch --no-watch --output|-o= --sandbox --no-sandbox \
    --force|-f --help|-h";

/// `marimo export html-wasm --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_EXPORT_HTML_WASM: &str = "--output|-o= --single-file --mode= --watch --no-watch --show-code --no-show-code \
    --include-cloudflare --no-include-cloudflare --sandbox --no-sandbox --force|-f --execute \
    --no-execute --offline --pyodide-index-url= --pypi-index-url= --help|-h";

/// `marimo export ipynb --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_EXPORT_IPYNB: &str = "--sort= --watch --no-watch --output|-o= --include-outputs --no-include-outputs --sandbox \
    --no-sandbox --force|-f --help|-h";

/// `marimo export md --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_EXPORT_MD: &str =
    "--watch --no-watch --output|-o= --sandbox --no-sandbox --flavor= --force|-f --help|-h";

/// `marimo export script --help` (marimo 0.26; click; `--sandbox` takes a value only sometimes: left out).
const MARIMO_EXPORT_SCRIPT: &str =
    "--watch --no-watch --output|-o= --sandbox --no-sandbox --force|-f --help|-h";

/// `alembic upgrade --help` (alembic 1.20).
const ALEMBIC_UPGRADE: &str = "--help|-h --sql --tag=";

/// `alembic downgrade --help` (alembic 1.20).
const ALEMBIC_DOWNGRADE: &str = "--help|-h --sql --tag=";

/// `alembic revision --help` (alembic 1.20).
const ALEMBIC_REVISION: &str = "--help|-h --message|-m= --autogenerate --sql --head= --splice --branch-label= \
    --version-path= --rev-id= --depends-on=";

/// `alembic current --help` (alembic 1.20).
const ALEMBIC_CURRENT: &str = "--help|-h --check-heads|-c --verbose|-v";

/// `alembic history --help` (alembic 1.20).
const ALEMBIC_HISTORY: &str = "--help|-h --rev-range|-r= --verbose|-v --indicate-current|-i";

/// `alembic heads --help` (alembic 1.20).
const ALEMBIC_HEADS: &str = "--help|-h --verbose|-v --resolve-dependencies";

/// `alembic stamp --help` (alembic 1.20).
const ALEMBIC_STAMP: &str = "--help|-h --sql --tag= --purge";

/// `alembic check --help` (alembic 1.20).
const ALEMBIC_CHECK: &str = "--help|-h";
