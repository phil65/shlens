//! Runners: commands that run another command in a prepared environment (`uv run`, `uvx`,
//! `npx`, `bunx`, `pnpm exec`, `poetry run`, …). They are unwrapped like `timeout` or
//! `env`: the command they run is described as if it stood alone, with a note ("via uv").
//!
//! Each runner's own options are read with their values from tables that follow the
//! tools' `--help` (uv's, hidden options included, each tried with uv 0.13.15). An option
//! not in a table, a missing value or a value the shell may split leaves the runner in
//! place (the command is unknown). A runner with nothing to run, or a form that runs a
//! shell string (`npx -c '…'`), is not unwrapped.

use crate::ir::Word;
use crate::ops::{list, q};
use crate::program::Registry;

mod rust;

/// What [`runner`] found in front of the command a runner runs.
pub(crate) struct Runner {
    /// How many words after the runner's name are its own (subcommand, options, values).
    pub skip: usize,
    /// Words to put in front of the command: `python` for `uv run script.py`, `python -m`
    /// for `uv run -m module`.
    pub prefix: &'static [&'static str],
    /// The directory the command runs in (`uv run --directory DIR`), as written.
    pub dir: Option<String>,
    /// "via uv with Python 3.14", "via npx from `pkg`, in web".
    pub note: String,
    pub source: Source,
}

/// Where the program a runner starts comes from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Source {
    /// It downloads the package the command names, or those in `from`.
    pub registry: Option<Registry>,
    pub from: Vec<String>,
    /// Another registry, a configuration or a folder of its own takes the place of the
    /// registry: any package may have that name.
    pub elsewhere: bool,
    /// Packages installed besides (`--with`): their code is there too.
    pub extra: bool,
    /// An option names a program to run (`--python ./x`).
    pub runs: bool,
}

/// The runner `name` with its arguments `args` (the words after the name); `None` when
/// `name` is no runner, the form is not one that runs a command, or nothing is left to run.
/// `stdin_text`: a heredoc or herestring is the command's input (`uv run - <<EOF`).
pub(crate) fn runner(name: &str, args: &[Word], stdin_text: bool) -> Option<Runner> {
    match name {
        "uv" => uv(args, stdin_text),
        "uvx" => uv_tool_run(args, Scan::default(), 0),
        "npx" => npm_exec(args, Scan::default(), 0, "npx"),
        "npm" => {
            let global = scan(args, 0, &NPM)?;
            match word(args, global.end)? {
                "exec" | "x" if !global.dashdash => {
                    let start = global.end + 1;
                    npm_exec(args, global, start, "npm")
                }
                _ => None,
            }
        }
        "bunx" => bunx(args, Scan::default(), 0),
        "bun" => {
            let global = scan(args, 0, &BUN)?;
            if global.has(&["-e", "--eval", "-p", "--print"]) || global.dashdash {
                return None;
            }
            // In the workspace packages it selects, not here.
            if global.has(&["-F", "--filter", "--workspaces"]) {
                return None;
            }
            match word(args, global.end)? {
                "x" => {
                    let start = global.end + 1;
                    bunx(args, global, start)
                }
                _ => None,
            }
        }
        "pnpm" => pnpm(args),
        // `corepack pnpm@9 install`: the package manager it names (corepack 0.34).
        "corepack" => {
            let first = args.first()?;
            let name = first.text.split('@').next().unwrap_or_default();
            if first.dynamic
                || first.may_split()
                || !matches!(name, "npm" | "npx" | "pnpm" | "pnpx" | "yarn" | "yarnpkg")
            {
                return None;
            }
            Some(finish(args, &Scan::default(), &[])?.note(
                "corepack",
                Vec::new(),
                Vec::new(),
                None,
            ))
        }
        // `cross-env A=1 B=2 cmd …` (cross-env 10, no options of its own).
        "cross-env" => {
            let n = args
                .iter()
                .take_while(|w| {
                    !w.may_split()
                        && w.text.split_once('=').is_some_and(|(k, _)| {
                            !k.is_empty()
                                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                                && !k.starts_with(|c: char| c.is_ascii_digit())
                        })
                })
                .count();
            if n == 0 || args.get(n).is_none_or(|w| w.text.starts_with('-')) {
                return None;
            }
            let set: Vec<String> = args[..n].iter().map(|w| q(&w.text)).collect();
            let partial = Partial {
                skip: n,
                prefix: &[],
            };
            Some(partial.note("cross-env", Vec::new(), set, None))
        }
        // `dotenv -e .env.local -- cmd …` (dotenv-cli 11); `-p` prints a variable and
        // `--debug` runs nothing, `-c [env]` may take the command's name.
        "dotenv" => {
            let opts = scan(args, 0, &DOTENV)?;
            // python-dotenv's `dotenv run|list|get|set|unset` has the same name.
            if !opts.dashdash
                && matches!(
                    word(args, opts.end)?,
                    "run" | "list" | "get" | "set" | "unset"
                )
            {
                return None;
            }
            let files = opts.values(&["-e"]);
            let mut with = if files.is_empty() {
                vec![".env".to_string()]
            } else {
                files
            };
            // `-v NAME=value`: variables set besides.
            with.extend(opts.values(&["-v"]).iter().map(|v| q(v)));
            Some(finish(args, &opts, &[])?.note("dotenv", Vec::new(), with, None))
        }
        // `deno x PKG …`, `dx PKG …` (deno 2.9): a package's binary, like `npx`.
        "deno" | "dx" => {
            let start = if name == "deno" {
                (word(args, 0)? == "x").then_some(1)?
            } else {
                0
            };
            let opts = scan(args, start, &DENO_X)?;
            // `npm:pkg`, `jsr:@scope/pkg`: no command of that name.
            if args.get(opts.end)?.text.contains(':') {
                return None;
            }
            // All permissions, or those named.
            let with = if opts.has(&["-A", "--allow-all"]) {
                vec!["all permissions".to_string()]
            } else {
                let mut granted: Vec<String> = Vec::new();
                for (f, v) in &opts.opts {
                    let named = f.starts_with("--allow-")
                        || matches!(f.as_str(), "-P" | "-R" | "-W" | "-I" | "-N" | "-E" | "-S");
                    if named {
                        let w = v.as_ref().map_or(f.clone(), |v| format!("{f}={v}"));
                        granted.push(q(&w));
                    }
                }
                granted
            };
            let from = ["-p", "--package"];
            Some(
                finish(args, &opts, &[])?
                    .note(
                        if name == "deno" { "deno x" } else { "dx" },
                        opts.values(&from),
                        with,
                        None,
                    )
                    .downloads(Registry::Npm, &opts, &from, &[]),
            )
        }
        "yarn" => {
            let global = scan(args, 0, &YARN)?;
            match word(args, global.end)? {
                sub @ ("exec" | "dlx") if !global.dashdash => {
                    let own = scan(args, global.end + 1, &YARN)?;
                    let opts = global.merge(own);
                    let from = ["-p", "--package"];
                    let runner = finish(args, &opts, &[])?.note(
                        "yarn",
                        opts.values(&from),
                        Vec::new(),
                        opts.value(&["--cwd"]),
                    );
                    Some(if sub == "dlx" {
                        let other = ["--registry", "--use-yarnrc"];
                        runner.downloads(Registry::Npm, &opts, &from, &other)
                    } else {
                        runner
                    })
                }
                _ => None,
            }
        }
        "pipx" => {
            if word(args, 0)? != "run" {
                return None;
            }
            let own = scan(args, 1, &PIPX_RUN)?;
            let with = with_parts(&own, &["--python"], &["--with"]);
            let other = ["-i", "--index-url", "--pip-args", "--path", "--pypackages"];
            Some(
                finish(args, &own, &[])?
                    .note("pipx", own.values(&["--spec"]), with, None)
                    .downloads(Registry::Python, &own, &["--spec"], &other)
                    .with(&own, &["--with"], &["--python"]),
            )
        }
        "poetry" => {
            let global = scan(args, 0, &POETRY)?;
            if global.dashdash || word(args, global.end)? != "run" {
                return None;
            }
            let own = scan(args, global.end + 1, &POETRY)?;
            let opts = global.merge(own);
            let dir = opts.value(&["-C", "--directory"]);
            Some(finish(args, &opts, &[])?.note("poetry", Vec::new(), Vec::new(), dir))
        }
        "mise" => mise(args),
        "fnm" => fnm(args),
        // `py-spy record [options] [--] PROGRAM`: without `--pid` it starts the program.
        "py-spy" => {
            if word(args, 0)? != "record" {
                return None;
            }
            let opts = scan(args, 1, &PY_SPY_RECORD)?;
            // Without `-o` the profile goes to a file named at runtime.
            if opts.has(&["-p", "--pid"]) || !opts.has(&["-o", "--output"]) {
                return None;
            }
            Some(finish(args, &opts, &[])?.note("py-spy", Vec::new(), Vec::new(), None))
        }
        // `memray run [options] FILE|-m MODULE ARGS` (`-c CODE` is code of its own).
        "memray" => {
            if word(args, 0)? != "run" {
                return None;
            }
            let opts = scan(args, 1, &MEMRAY_RUN)?;
            // Without `-o` the capture goes to a file named at runtime.
            if opts.dashdash || !opts.has(&["-o", "--output"]) {
                return None;
            }
            let prefix: &'static [&'static str] = if opts.has(&["-m"]) {
                &["python", "-m"]
            } else {
                &["python"]
            };
            Some(finish(args, &opts, prefix)?.note("memray", Vec::new(), Vec::new(), None))
        }
        // `coverage run [options] PROGRAM ARGS`: optparse stops at the program.
        "coverage" => {
            if word(args, 0)? != "run" {
                return None;
            }
            let opts = scan(args, 1, &COVERAGE_RUN)?;
            let prefix: &'static [&'static str] = if opts.has(&["-m", "--module"]) {
                &["python", "-m"]
            } else {
                &["python"]
            };
            Some(finish(args, &opts, prefix)?.note("coverage", Vec::new(), Vec::new(), None))
        }
        "pixi" => {
            let global = scan(args, 0, &PIXI)?;
            if global.dashdash || word(args, global.end)? != "exec" {
                return None;
            }
            let own = scan(args, global.end + 1, &PIXI_EXEC)?;
            let opts = global.merge(own);
            // `--list` lists the environment's packages.
            if opts.has(&["--list"]) {
                return None;
            }
            let with = with_parts(&opts, &[], &["-w", "--with"]);
            let from = ["-s", "--spec"];
            Some(
                finish(args, &opts, &[])?
                    .note("pixi", opts.values(&from), with, None)
                    .downloads(Registry::Python, &opts, &from, &["-c", "--channel"])
                    .with(&opts, &["-w", "--with"], &[]),
            )
        }
        "mbx" => rust::mbx(args),
        "rustup" => rust::rustup(args),
        "bundle" | "bundler" => {
            let global = scan(args, 0, &NONE)?;
            if global.dashdash || word(args, global.end)? != "exec" {
                return None;
            }
            let own = scan(args, global.end + 1, &BUNDLE_EXEC)?;
            let opts = global.merge(own);
            // A Gemfile is Ruby code.
            let mut files = opts.values(&["--gemfile"]);
            files.retain(|f| f != "Gemfile");
            let with = files.iter().map(|f| format!("the Gemfile {f}")).collect();
            let mut runner = finish(args, &opts, &[])?.note("bundler", Vec::new(), with, None);
            runner.source.runs = !files.is_empty();
            Some(runner)
        }
        _ => None,
    }
}

/// The files a runner (recorded as a wrapper: its name and its own words) writes itself:
/// `py-spy record -o FILE`, `memray run -o FILE`, `coverage run --data-file FILE`.
pub(crate) fn written(name: &str, args: &[Word]) -> Vec<Word> {
    let (known, names): (&Options, &[&str]) = match (name, word(args, 0)) {
        ("py-spy", Some("record")) => (&PY_SPY_RECORD, &["-o", "--output"]),
        ("memray", Some("run")) => (&MEMRAY_RUN, &["-o", "--output"]),
        ("coverage", Some("run")) => (&COVERAGE_RUN, &["--data-file"]),
        _ => return Vec::new(),
    };
    option_words(args, 1, known, names)
}

/// The files a runner reads itself: `dotenv -e FILE` (`.env` without one).
pub(crate) fn read(name: &str, args: &[Word]) -> Vec<Word> {
    if name != "dotenv" {
        return Vec::new();
    }
    let files = option_words(args, 0, &DOTENV, &["-e"]);
    if !files.is_empty() {
        return files;
    }
    vec![Word {
        text: ".env".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: args
            .first()
            .map_or(crate::ir::Span { start: 0, end: 0 }, |w| w.span),
    }]
}

/// The values of the options `names` among a runner's options from `args[start..]`, as
/// words.
fn option_words(args: &[Word], start: usize, known: &Options, names: &[&str]) -> Vec<Word> {
    let mut out = Vec::new();
    let mut i = start;
    while let Some(w) = args.get(i) {
        let t = w.text.as_str();
        if t == "--" || t == "-" || !t.starts_with('-') {
            break;
        }
        let mut opts = Vec::new();
        let Some(next) = option(args, i, known, &mut opts) else {
            break;
        };
        if let Some((flag, Some(value))) = opts.last()
            && names.contains(&flag.as_str())
        {
            out.push(match args.get(i + 1) {
                Some(v) if next == i + 2 => v.clone(),
                _ => Word {
                    text: value.clone(),
                    ..w.clone()
                },
            });
        }
        i = next;
    }
    out
}

/// The directory a runner (recorded as a wrapper: its name and its own words) runs its
/// command in; `None` for no runner or no directory.
pub(crate) fn dir(name: &str, args: &[Word]) -> Option<String> {
    if !is_runner(name) {
        return None;
    }
    // The command itself is not among the wrapper's words: any word stands for it.
    let mut words = args.to_vec();
    words.push(Word {
        text: "cmd".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: crate::ir::Span { start: 0, end: 0 },
    });
    runner(name, &words, false)?.dir.filter(|d| !d.is_empty())
}

/// The [`Source`] of a runner (recorded as a wrapper: its name and its own words); `None`
/// for no runner.
pub(crate) fn source(name: &str, args: &[Word]) -> Option<Source> {
    if !is_runner(name) {
        return None;
    }
    let mut words = args.to_vec();
    words.push(Word {
        text: "cmd".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: crate::ir::Span { start: 0, end: 0 },
    });
    Some(runner(name, &words, false)?.source)
}

/// Whether a wrapper of this name is a runner (`uv` of `uv run`, `bun` of `bun x`, …).
pub(crate) fn is_runner(name: &str) -> bool {
    matches!(
        name,
        "uv" | "uvx"
            | "npx"
            | "npm"
            | "bunx"
            | "bun"
            | "pnpm"
            | "yarn"
            | "corepack"
            | "deno"
            | "dx"
            | "cross-env"
            | "dotenv"
            | "pipx"
            | "poetry"
            | "pixi"
            | "coverage"
            | "py-spy"
            | "memray"
            | "mise"
            | "fnm"
            | "bundle"
            | "bundler"
            | "mbx"
            | "rustup"
    )
}

/// `uv [global options] run …` and `uv [global options] tool run …`.
fn uv(args: &[Word], stdin_text: bool) -> Option<Runner> {
    let global = scan(args, 0, &UV_GLOBAL)?;
    if global.dashdash {
        return None;
    }
    match word(args, global.end)? {
        "run" => {
            let own = scan(args, global.end + 1, &UV_RUN)?;
            let opts = global.merge(own);
            let with = with_parts(&opts, &["-p", "--python"], &["-w", "--with"]);
            let dir = opts.value(&["--directory"]);
            let Some(first) = args.get(opts.end) else {
                // `uv run - <<EOF`: tree-sitter-bash drops the `-` before a heredoc.
                if !stdin_text || opts.has(&["-m", "--module"]) {
                    return None;
                }
                let python = Partial {
                    skip: opts.end,
                    prefix: &["python"],
                };
                return Some(python.note("uv", Vec::new(), with, dir).with(
                    &opts,
                    UV_EXTRA,
                    &["-p", "--python"],
                ));
            };
            // `uv run -m mod`, `uv run --script file`, `uv run script.py`, `uv run -`.
            let prefix: &'static [&'static str] = if opts.has(&["-m", "--module"]) {
                &["python", "-m"]
            } else if opts.has(&["-s", "--script", "--gui-script"])
                || first.text == "-"
                || first.text.ends_with(".py")
                || first.text.ends_with(".pyw")
            {
                &["python"]
            } else {
                &[]
            };
            Some(
                finish(args, &opts, prefix)?
                    .note("uv", Vec::new(), with, dir)
                    .with(&opts, UV_EXTRA, &["-p", "--python"]),
            )
        }
        "tool" if word(args, global.end + 1) == Some("run") => {
            let start = global.end + 2;
            uv_tool_run(args, global, start)
        }
        _ => None,
    }
}

/// `uvx …` and `uv tool run …`, whose options start at `start`.
fn uv_tool_run(args: &[Word], global: Scan, start: usize) -> Option<Runner> {
    let opts = global.merge(scan(args, start, &UV_TOOL_RUN)?);
    let with = with_parts(&opts, &["-p", "--python"], &["-w", "--with"]);
    let dir = opts.value(&["--directory"]);
    Some(
        finish(args, &opts, &[])?
            .note("uvx", opts.values(&["--from"]), with, dir)
            .downloads(Registry::Python, &opts, &["--from"], UV_ELSEWHERE)
            .with(&opts, UV_EXTRA, &["-p", "--python"]),
    )
}

/// `npx …`, `npm exec …`: options from `start`.
fn npm_exec(args: &[Word], global: Scan, start: usize, via: &str) -> Option<Runner> {
    let opts = global.merge(scan(args, start, &NPM)?);
    // `-c '<cmd>'` runs a shell string; in workspaces (`-w`, `--workspaces`) the command
    // runs in their folders, with `--prefix` npm takes another folder for the project.
    let elsewhere = [
        "-w",
        "--workspace",
        "--workspaces",
        "--include-workspace-root",
        "--prefix",
    ];
    if opts.has(&["-c", "--call"]) || opts.has(&elsewhere) {
        return None;
    }
    let from = ["-p", "--package"];
    Some(
        finish(args, &opts, &[])?
            .note(via, opts.values(&from), Vec::new(), None)
            .downloads(Registry::Npm, &opts, &from, NPM_ELSEWHERE),
    )
}

/// `bunx …`, `bun x …`: options from `start`.
fn bunx(args: &[Word], global: Scan, start: usize) -> Option<Runner> {
    let opts = global.merge(scan(args, start, &BUNX)?);
    let dir = opts.value(&["--cwd"]);
    let from = ["-p", "--package"];
    Some(
        finish(args, &opts, &[])?
            .note("bunx", opts.values(&from), Vec::new(), dir)
            .downloads(Registry::Npm, &opts, &from, NPM_ELSEWHERE),
    )
}

/// `pnpm [options] exec …`, `pnpm [options] dlx …`.
fn pnpm(args: &[Word]) -> Option<Runner> {
    let global = scan(args, 0, &PNPM)?;
    let sub = word(args, global.end)?;
    if global.dashdash || !matches!(sub, "exec" | "dlx") {
        return None;
    }
    let own = scan(args, global.end + 1, &PNPM)?;
    let opts = global.merge(own);
    // `-c`: the command is a shell string. `-w` runs it in the workspace root, `-r` and
    // `--filter` in each package they select (tried with pnpm 10).
    let elsewhere = [
        "-w",
        "--workspace-root",
        "-r",
        "--recursive",
        "-F",
        "--filter",
    ];
    if opts.has(&["-c", "--shell-mode"]) || opts.has(&elsewhere) {
        return None;
    }
    let dir = opts.value(&["-C", "--dir"]);
    let runner =
        finish(args, &opts, &[])?.note("pnpm", opts.values(&["--package"]), Vec::new(), dir);
    Some(if sub == "dlx" {
        runner.downloads(Registry::Npm, &opts, &["--package"], &[])
    } else {
        runner
    })
}

/// `mise [options] exec|x [options] [TOOL@VERSION]… -- CMD`: the command follows `--`.
fn mise(args: &[Word]) -> Option<Runner> {
    let global = scan(args, 0, &MISE)?;
    if global.dashdash || !matches!(word(args, global.end)?, "exec" | "x") {
        return None;
    }
    let dashdash = global.end
        + 1
        + args
            .get(global.end + 1..)?
            .iter()
            .position(|w| w.text == "--")?;
    let own = args.get(global.end + 1..dashdash)?;
    let mut tools = Vec::new();
    let mut opts = global;
    let mut i = 0;
    while let Some(w) = own.get(i) {
        if w.text.starts_with('-') {
            i = option(own, i, &MISE, &mut opts.opts)?;
        } else {
            tools.push(q(&w.text));
            i += 1;
        }
    }
    // `-c '<cmd>'` runs a shell string.
    if opts.has(&["-c", "--command"]) {
        return None;
    }
    opts.end = dashdash + 1;
    let dir = opts.value(&["-C", "--cd"]);
    // `ubi:owner/repo`, `npm:pkg`: a program of any name may be in there.
    let elsewhere = tools.iter().any(|t| t.contains([':', '/', '$']));
    let mut runner = finish(args, &opts, &[])?.note("mise", Vec::new(), tools, dir);
    runner.source.elsewhere = elsewhere;
    Some(runner)
}

/// `fnm [global options] exec [options] [--] CMD…` (fnm 1.39.0).
fn fnm(args: &[Word]) -> Option<Runner> {
    let global = scan(args, 0, &FNM_GLOBAL)?;
    if global.dashdash || word(args, global.end)? != "exec" {
        return None;
    }
    let own = scan(args, global.end + 1, &FNM_EXEC)?;
    let opts = global.merge(own);
    if let Some(v) = opts.value(&["--resolve-engines"])
        && !matches!(v.as_str(), "true" | "false")
    {
        return None;
    }
    let with = opts
        .value(&["--using"])
        .map(|v| vec![format!("Node {}", q(&v))])
        .unwrap_or_default();
    Some(finish(args, &opts, &[])?.note("fnm", Vec::new(), with, None))
}

/// The runner's part ends at `opts.end`; `None` when nothing is left to run.
fn finish(args: &[Word], opts: &Scan, prefix: &'static [&'static str]) -> Option<Partial> {
    args.get(opts.end)?;
    // The prefix replaces at least as many words as it adds (the runner's name and its
    // subcommand or option), so unwrapping always shortens the command.
    if prefix.len() > opts.end {
        return None;
    }
    // `coverage run -- --version` runs a file of that name: in front of it `python` would
    // read it as its own option.
    if !prefix.is_empty()
        && args
            .get(opts.end)
            .is_some_and(|w| w.text.len() > 1 && w.text.starts_with('-'))
    {
        return None;
    }
    Some(Partial {
        skip: opts.end,
        prefix,
    })
}

struct Partial {
    skip: usize,
    prefix: &'static [&'static str],
}

impl Partial {
    /// "via uv", "via uvx from `pkg` with Python 3.14", "…, in sub".
    fn note(self, via: &str, from: Vec<String>, with: Vec<String>, dir: Option<String>) -> Runner {
        // `--directory=` names no directory.
        let dir = dir.filter(|d| !d.is_empty());
        let mut note = format!("via {via}");
        if !from.is_empty() {
            note.push_str(&format!(
                " from {}",
                list(from.iter().map(|f| q(f)).collect())
            ));
        }
        if !with.is_empty() {
            note.push_str(&format!(" with {}", list(with)));
        }
        if let Some(d) = &dir {
            note.push_str(&format!(", in {d}"));
        }
        Runner {
            skip: self.skip,
            prefix: self.prefix,
            dir,
            note,
            source: Source::default(),
        }
    }
}

impl Runner {
    /// A runner that downloads: from `registry` the packages `from`, unless one of the
    /// options `other` names another place (its official address changes nothing).
    fn downloads(mut self, registry: Registry, opts: &Scan, from: &[&str], other: &[&str]) -> Self {
        self.source.registry = Some(registry);
        self.source.from = opts.values(from);
        self.source.elsewhere = opts.opts.iter().any(|(f, v)| {
            other.contains(&f.as_str())
                && !v.as_deref().is_some_and(crate::environ::official_registry)
        });
        self
    }

    /// With the packages of the options `names`, and Python from `python`.
    fn with(mut self, opts: &Scan, names: &[&str], python: &[&str]) -> Self {
        self.source.extra = opts.has(names);
        self.source.runs = opts
            .value(python)
            .is_some_and(|p| p.contains(['/', '$']) && !crate::program::usual_place(&p));
        self
    }
}

const NPM_ELSEWHERE: &[&str] = &["--registry", "--userconfig"];

/// The options of uv that name packages to install besides.
const UV_EXTRA: &[&str] = &["-w", "--with", "--with-editable", "--with-requirements"];

/// … and other places to take them from.
const UV_ELSEWHERE: &[&str] = &[
    "--config-file",
    "--default-index",
    "--extra-index-url",
    "--find-links",
    "--index",
    "--index-url",
    "--override",
    "--overrides",
    "-f",
    "-i",
];

/// "Python 3.14" and the extra packages (`--with`) as shown in a note.
fn with_parts(opts: &Scan, python: &[&str], packages: &[&str]) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(v) = opts.value(python) {
        let version = v.chars().next().is_some_and(|c| c.is_ascii_digit())
            && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
        parts.push(if version {
            format!("Python {v}")
        } else {
            format!("Python {}", q(&v))
        });
    }
    parts.extend(opts.values(packages).iter().map(|p| q(p)));
    let editable = opts.values(&["--with-editable"]);
    parts.extend(editable.iter().map(|p| format!("the package in {p}")));
    let files = opts.values(&["--with-requirements"]);
    parts.extend(files.iter().map(|p| format!("the packages of {p}")));
    parts
}

fn word(args: &[Word], i: usize) -> Option<&str> {
    args.get(i).map(|w| w.text.as_str())
}

/// The options of a runner (or of its subcommand) and where they end.
#[derive(Default)]
struct Scan {
    /// The index of the first word after the options (after `--` if there is one).
    end: usize,
    /// Whether the options ended with `--`.
    dashdash: bool,
    /// Each option as written (`--with`, `-p`; a short cluster split up) with its value.
    opts: Vec<(String, Option<String>)>,
}

impl Scan {
    fn has(&self, names: &[&str]) -> bool {
        self.opts.iter().any(|(f, _)| names.contains(&f.as_str()))
    }

    /// The last value given for one of `names`.
    fn value(&self, names: &[&str]) -> Option<String> {
        self.opts
            .iter()
            .rev()
            .find(|(f, _)| names.contains(&f.as_str()))
            .and_then(|(_, v)| v.clone())
    }

    fn values(&self, names: &[&str]) -> Vec<String> {
        self.opts
            .iter()
            .filter(|(f, _)| names.contains(&f.as_str()))
            .filter_map(|(_, v)| v.clone())
            .collect()
    }

    /// The options of a subcommand after those of its command.
    fn merge(mut self, later: Scan) -> Scan {
        self.opts.extend(later.opts);
        Scan {
            end: later.end,
            dashdash: later.dashdash,
            opts: self.opts,
        }
    }
}

/// The options of a runner: those that take a value (the next word, attached to a short
/// option (`-p3.14`) or after `=` (`--python=3.14`)), switches, and options whose value
/// is only attached (`bun --config=x`).
pub(crate) struct Options {
    pub value: &'static [&'static str],
    pub switch: &'static [&'static str],
    pub attached: &'static [&'static str],
}

/// Reads options from `args[start..]` up to the first operand (or past `--`); `None` for
/// an option not in `known`, a value given to a switch, a missing value, an option word
/// only known at runtime or a value the shell may split (the runner is not unwrapped).
fn scan(args: &[Word], start: usize, known: &Options) -> Option<Scan> {
    let mut out = Scan {
        end: start,
        ..Scan::default()
    };
    let mut i = start;
    while let Some(w) = args.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            i += 1;
            out.dashdash = true;
            break;
        }
        if t == "-" || !t.starts_with('-') {
            break;
        }
        i = option(args, i, known, &mut out.opts)?;
    }
    out.end = i.min(args.len());
    Some(out)
}

/// Reads the option `args[i]` (a word starting with `-`) with its value into `opts`;
/// returns the index after it (`None` as for [`scan`]).
fn option(
    args: &[Word],
    i: usize,
    known: &Options,
    opts: &mut Vec<(String, Option<String>)>,
) -> Option<usize> {
    let w = args.get(i)?;
    if w.dynamic || w.may_split() {
        return None;
    }
    let t = w.text.as_str();
    let mut next = i + 1;
    let value_word = |at: usize| {
        args.get(at)
            .filter(|v| !v.may_split())
            .map(|v| v.text.clone())
    };
    if t.starts_with("--") {
        let (k, v) = match t.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (t, None),
        };
        if known.value.contains(&k) {
            let v = match v {
                Some(v) => v.to_string(),
                None => {
                    next += 1;
                    value_word(i + 1)?
                }
            };
            opts.push((k.to_string(), Some(v)));
        } else if known.attached.contains(&k) || (v.is_none() && known.switch.contains(&k)) {
            opts.push((k.to_string(), v.map(str::to_string)));
        } else {
            return None;
        }
        return Some(next);
    }
    let cluster = t.get(1..).unwrap_or("");
    for (pos, c) in cluster.char_indices() {
        let flag = format!("-{c}");
        if !known.value.contains(&flag.as_str()) {
            if !known.switch.contains(&flag.as_str()) {
                return None;
            }
            opts.push((flag, None));
            continue;
        }
        let rest = cluster.get(pos + c.len_utf8()..).unwrap_or("");
        let v = if rest.is_empty() {
            next += 1;
            value_word(i + 1)?
        } else {
            rest.strip_prefix('=').unwrap_or(rest).to_string()
        };
        opts.push((flag, Some(v)));
        break;
    }
    Some(next)
}

/// Global options of `uv` with a value (also accepted after the subcommand; uv 0.13.15,
/// hidden ones included: each tried with `uv OPT run --help`).
pub(crate) const UV_GLOBAL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--preview-feature",
    "--preview-features",
    "--project",
    "--python-fetch",
    "--python-preference",
    "--trusted-host",
];

/// Global switches of `uv`.
pub(crate) const UV_GLOBAL_SWITCH: &[&str] = &[
    "--allow-python-downloads",
    "--isolated",
    "--managed-python",
    "--native-tls",
    "--no-cache",
    "--no-color",
    "--no-config",
    "--no-installer-metadata",
    "--no-managed-python",
    "--no-offline",
    "--no-preview",
    "--no-progress",
    "--no-python-downloads",
    "--offline",
    "--preview",
    "--quiet",
    "--system-certs",
    "--verbose",
    "-n",
    "-q",
    "-v",
];

/// Options of `uv run` with a value (each tried with `uv run OPT --help`).
pub(crate) const UV_RUN_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--env-file",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra",
    "--extra-index-url",
    "--find-links",
    "--fork-strategy",
    "--group",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--max-recursion-depth",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-editable-package",
    "--no-extra",
    "--no-group",
    "--no-sources-package",
    "--only-group",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--preview-feature",
    "--preview-features",
    "--project",
    "--python",
    "--python-fetch",
    "--python-platform",
    "--python-preference",
    "--refresh-package",
    "--reinstall-package",
    "--resolution",
    "--trusted-host",
    "--upgrade-group",
    "--upgrade-package",
    "--with",
    "--with-editable",
    "--with-requirements",
    "-C",
    "-P",
    "-f",
    "-i",
    "-p",
    "-w",
];

/// Switches of `uv run`.
pub(crate) const UV_RUN_SWITCH: &[&str] = &[
    "--active",
    "--all-extras",
    "--all-groups",
    "--all-packages",
    "--allow-python-downloads",
    "--build",
    "--compile-bytecode",
    "--dev",
    "--editable",
    "--exact",
    "--frozen",
    "--gui-script",
    "--inexact",
    "--isolated",
    "--locked",
    "--managed-python",
    "--module",
    "--native-tls",
    "--no-active",
    "--no-all-extras",
    "--no-binary",
    "--no-build",
    "--no-build-isolation",
    "--no-cache",
    "--no-color",
    "--no-config",
    "--no-default-groups",
    "--no-dev",
    "--no-editable",
    "--no-env-file",
    "--no-exact",
    "--no-frozen",
    "--no-index",
    "--no-installer-metadata",
    "--no-locked",
    "--no-managed-python",
    "--no-offline",
    "--no-preview",
    "--no-progress",
    "--no-project",
    "--no-python-downloads",
    "--no-require-build-hashes",
    "--no-sources",
    "--no-sync",
    "--no_workspace",
    "--offline",
    "--only-dev",
    "--preview",
    "--quiet",
    "--refresh",
    "--reinstall",
    "--require-build-hashes",
    "--script",
    "--show-resolution",
    "--system-certs",
    "--upgrade",
    "--verbose",
    "-U",
    "-m",
    "-n",
    "-q",
    "-s",
    "-v",
];

/// Options of `uvx` / `uv tool run` with a value (each tried with `uvx OPT --help`).
pub(crate) const UV_TOOL_RUN_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--build-constraint",
    "--build-constraints",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraint",
    "--constraints",
    "--default-index",
    "--directory",
    "--env-file",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "--find-links",
    "--fork-strategy",
    "--from",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "--override",
    "--overrides",
    "--prerelease",
    "--prerelease-package",
    "--preview-feature",
    "--preview-features",
    "--project",
    "--python",
    "--python-fetch",
    "--python-platform",
    "--python-preference",
    "--refresh-package",
    "--reinstall-package",
    "--resolution",
    "--torch-backend",
    "--trusted-host",
    "--upgrade-group",
    "--upgrade-package",
    "--with",
    "--with-editable",
    "--with-requirements",
    "-C",
    "-P",
    "-b",
    "-c",
    "-f",
    "-i",
    "-p",
    "-w",
];

/// Switches of `uvx` / `uv tool run`.
pub(crate) const UV_TOOL_RUN_SWITCH: &[&str] = &[
    "--allow-python-downloads",
    "--build",
    "--compile-bytecode",
    "--isolated",
    "--lfs",
    "--managed-python",
    "--native-tls",
    "--no-binary",
    "--no-build",
    "--no-build-isolation",
    "--no-cache",
    "--no-color",
    "--no-config",
    "--no-env-file",
    "--no-index",
    "--no-installer-metadata",
    "--no-managed-python",
    "--no-offline",
    "--no-preview",
    "--no-progress",
    "--no-python-downloads",
    "--no-require-build-hashes",
    "--no-sources",
    "--offline",
    "--preview",
    "--quiet",
    "--refresh",
    "--reinstall",
    "--require-build-hashes",
    "--show-resolution",
    "--system-certs",
    "--upgrade",
    "--verbose",
    "-U",
    "-n",
    "-q",
    "-v",
];

/// `uv` before its subcommand.
const UV_GLOBAL: Options = Options {
    value: UV_GLOBAL_VALUE,
    switch: UV_GLOBAL_SWITCH,
    attached: &[],
};

const UV_RUN: Options = Options {
    value: UV_RUN_VALUE,
    switch: UV_RUN_SWITCH,
    attached: &[],
};

const UV_TOOL_RUN: Options = Options {
    value: UV_TOOL_RUN_VALUE,
    switch: UV_TOOL_RUN_SWITCH,
    attached: &[],
};

/// `npx` / `npm exec` (`npm exec --help`, npm 11) and npm's common config options with a
/// value; npm reads any other `--key` as a config option of a type shlens doesn't know.
pub(crate) const NPM_VALUE: &[&str] = &[
    "-p",
    "--package",
    "-c",
    "--call",
    "-w",
    "--workspace",
    "--registry",
    "--cache",
    "--prefix",
    "--userconfig",
    "--loglevel",
];

/// Switches of `npm exec` and npm's common boolean config options.
const NPM: Options = Options {
    value: NPM_VALUE,
    switch: &[
        "-y",
        "--yes",
        "--no",
        // npm 7+ reads it as `--no`.
        "--no-install",
        "--workspaces",
        "--include-workspace-root",
        "-q",
        "--quiet",
        "-s",
        "--silent",
        "--prefer-offline",
        "--prefer-online",
        "--offline",
        "--ignore-scripts",
        "--legacy-peer-deps",
    ],
    attached: &[],
};

/// `bunx --help` (bun 1.4).
const BUNX: Options = Options {
    value: &[
        "-p",
        "--package",
        "--cwd",
        "--env-file",
        "--minimum-release-age",
        "--registry",
        "--ca",
        "--cafile",
    ],
    switch: &[
        "--bun",
        "--no-install",
        "--trust",
        "--ignore-scripts",
        "--verbose",
        "--silent",
    ],
    attached: &[],
};

/// Options of `bun` itself with a value (`bun --help`, bun 1.4), before `x`. `-c` /
/// `--config`, `--shell`, `--inspect` and `--sourcemap` take their value only attached
/// (`--config=x`; tried with bun 1.4).
pub(crate) const BUN_VALUE: &[&str] = &[
    "-F",
    "--filter",
    "--watch-kill-signal",
    "-r",
    "--preload",
    "--require",
    "--import",
    "--install",
    "--port",
    "--conditions",
    "--title",
    "--main-fields",
    "--extension-order",
    "--tsconfig-override",
    "-d",
    "--define",
    "--drop",
    "--feature",
    "-l",
    "--loader",
    "--env-file",
    "--cwd",
    "-e",
    "--eval",
    "-p",
    "--print",
];

/// `bun` before `x`: the value options above, the switches of `bun --help`, the options
/// whose value is only attached.
const BUN: Options = Options {
    value: BUN_VALUE,
    switch: &[
        "--silent",
        "-b",
        "--bun",
        "--no-orphans",
        "--workspaces",
        "--parallel",
        "--sequential",
        "--no-exit-on-error",
        "--watch",
        "--hot",
        "--no-clear-screen",
        "--check",
        "--smol",
        "--interactive",
        "--if-present",
        "--no-install",
        "-i",
        "--prefer-offline",
        "--prefer-latest",
        "--expose-gc",
        "--no-deprecation",
        "--throw-deprecation",
        "--no-warnings",
        "--trace-warnings",
        "--trace-deprecation",
        "--pending-deprecation",
        "--zero-fill-buffers",
        "--use-system-ca",
        "--use-openssl-ca",
        "--use-bundled-ca",
        "--no-addons",
        "--preserve-symlinks",
        "--preserve-symlinks-main",
        "--no-macros",
        "--no-env-file",
    ],
    attached: &[
        "-c",
        "--config",
        "--shell",
        "--inspect",
        "--inspect-wait",
        "--inspect-brk",
        "--sourcemap",
    ],
};

/// `pnpm help exec`, `pnpm help dlx` (pnpm 10).
pub(crate) const PNPM_VALUE: &[&str] = &[
    "-C",
    "--dir",
    "-F",
    "--filter",
    "--loglevel",
    "--reporter",
    "--resume-from",
    "--workspace-concurrency",
    "--changed-files-ignore-pattern",
    "--package",
    "--allow-build",
];

const PNPM: Options = Options {
    value: PNPM_VALUE,
    switch: &[
        "-r",
        "--recursive",
        "--parallel",
        "--no-bail",
        "--bail",
        "--stream",
        "--report-summary",
        "--reporter-hide-prefix",
        "--no-reporter-hide-prefix",
        "-w",
        "--workspace-root",
        "-s",
        "--silent",
        "-c",
        "--shell-mode",
    ],
    attached: &[],
};

/// yarn 1 (`yarn exec --help`) and `-q` of yarn 2 (`yarn dlx -q`).
pub(crate) const YARN_VALUE: &[&str] = &[
    "--cwd",
    "-p",
    "--package",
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
];

const YARN: Options = Options {
    value: YARN_VALUE,
    switch: &[
        "-q",
        "--quiet",
        "--no-default-rc",
        "--verbose",
        "--offline",
        "--prefer-offline",
        "--ignore-scripts",
        "--ignore-platform",
        "--ignore-engines",
        "--ignore-optional",
        "--json",
        "-s",
        "--silent",
        "--no-progress",
        "--non-interactive",
        "--no-node-version-check",
    ],
    attached: &[],
};

/// `dotenv --help` (dotenv-cli 11.1), the options that run the command.
const DOTENV: Options = Options {
    value: &["-e", "-v"],
    switch: &["--no-expand", "-o", "--override", "-q", "--quiet"],
    attached: &[],
};

/// `deno x --help` (deno 2.9.9); `--lock [<VALUE>]` is left out (it may take the next
/// word or not), as are values only attached to a short option (`-R=/tmp`), and what
/// changes the program or the project unseen: modules loaded first (`--preload`,
/// `--require`), env files, a configuration or import map, lifecycle scripts
/// (`--allow-scripts`) and a local `node_modules` or vendor folder.
const DENO_X: Options = Options {
    value: &[
        "--package",
        "-p",
        "--node-modules-linker",
        "--cert",
        "--min-dep-age",
        "--location",
        "--seed",
        "--conditions",
        "--inspect-publish-uid",
        "--log-level",
        "-L",
    ],
    switch: &[
        "--yes",
        "-y",
        "--no-remote",
        "--no-npm",
        "--no-lock",
        "--cached-only",
        "--allow-all",
        "-A",
        "--no-prompt",
        "--quiet",
        "-q",
        "--unstable",
        "-r",
        "-P",
        "-R",
        "-W",
        "-I",
        "-N",
        "-E",
        "-S",
    ],
    attached: &[
        "--ignore-scripts",
        "--check",
        "--no-check",
        "--reload",
        "--frozen-lockfile",
        "--unsafely-ignore-certificate-errors",
        "--v8-flags",
        "--inspect",
        "--inspect-brk",
        "--inspect-wait",
        "--permission-set",
        "--allow-read",
        "--allow-write",
        "--allow-import",
        "--allow-net",
        "--allow-env",
        "--allow-sys",
        "--allow-run",
        "--allow-ffi",
        "--deny-read",
        "--deny-write",
        "--deny-net",
        "--deny-env",
        "--deny-sys",
        "--deny-run",
        "--deny-ffi",
        "--deny-import",
        "--ignore-env",
        "--ignore-read",
    ],
};

/// `pipx run --help` (pipx 1.21).
const PIPX_RUN: Options = Options {
    value: &[
        "--python-args",
        "--with",
        "--spec",
        "--python",
        "--fetch-python",
        "-i",
        "--index-url",
        "--pip-args",
        "--cooldown",
        "--backend",
    ],
    switch: &[
        "-q",
        "--quiet",
        "-v",
        "--verbose",
        "--skip-maintenance",
        "--global",
        "--no-cache",
        "--refresh",
        "--no-path-check",
        "--path",
        "--pypackages",
        "--fetch-missing-python",
        "--system-site-packages",
        "-e",
        "--editable",
    ],
    attached: &[],
};

/// poetry (not installed here: its documented global options).
const POETRY: Options = Options {
    value: &["-C", "--directory", "-P", "--project"],
    switch: &[
        "-q",
        "--quiet",
        "-v",
        "--verbose",
        "-n",
        "--no-interaction",
        "--ansi",
        "--no-ansi",
        "--no-plugins",
        "--no-cache",
    ],
    attached: &[],
};

/// pixi's global options (pixi CLI reference; not installed here).
const PIXI: Options = Options {
    value: &["--color"],
    switch: &["-v", "--verbose", "-q", "--quiet", "--no-progress"],
    attached: &[],
};

/// `pixi exec` (pixi CLI reference): the options before the command.
const PIXI_EXEC: Options = Options {
    value: &[
        "-s",
        "--spec",
        "-w",
        "--with",
        "-c",
        "--channel",
        "-p",
        "--platform",
        "--auth-file",
        "--concurrent-downloads",
        "--concurrent-solves",
        "--pinning-strategy",
        "--pypi-keyring-provider",
        "--tls-root-certs",
        "--color",
    ],
    switch: &[
        "--force-reinstall",
        "--no-modify-ps1",
        "--run-post-link-scripts",
        "--no-symbolic-links",
        "--no-hard-links",
        "--no-ref-links",
        "--tls-no-verify",
        "--use-environment-activation-cache",
        "-v",
        "--verbose",
        "-q",
        "--quiet",
        "--no-progress",
    ],
    attached: &["--list", "--offline"],
};

/// `coverage run --help` (coverage 7.18).
const COVERAGE_RUN: Options = Options {
    value: &[
        "--concurrency",
        "--context",
        "--data-file",
        "--include",
        "--omit",
        "--save-signal",
        "--source",
        "--debug",
        "--rcfile",
    ],
    switch: &[
        "-a",
        "--append",
        "--branch",
        "-m",
        "--module",
        "-L",
        "--pylib",
        "-p",
        "--parallel-mode",
        "--timid",
    ],
    attached: &[],
};

/// `py-spy record --help` (py-spy 0.4.4).
const PY_SPY_RECORD: Options = Options {
    value: &[
        "-p",
        "--pid",
        "-o",
        "--output",
        "-f",
        "--format",
        "-d",
        "--duration",
        "-r",
        "--rate",
    ],
    switch: &[
        "--full-filenames",
        "-s",
        "--subprocesses",
        "-F",
        "--function",
        "--nolineno",
        "-t",
        "--threads",
        "-g",
        "--gil",
        "-i",
        "--idle",
        "--type-check",
        "-n",
        "--native",
        "--nonblocking",
    ],
    attached: &[],
};

/// `memray run --help` (memray 1.21); `-c` is left out (it runs code of its own).
const MEMRAY_RUN: Options = Options {
    value: &["-o", "--output", "-p", "--live-port"],
    switch: &[
        "--live",
        "--live-remote",
        "--aggregate",
        "--native",
        "--follow-fork",
        "--trace-python-allocators",
        "-q",
        "--quiet",
        "-f",
        "--force",
        "--buffered-file-io",
        "--compress-on-exit",
        "--no-compress",
        "-m",
    ],
    attached: &[],
};

/// mise (not installed here): only the options with a value it documents.
const MISE: Options = Options {
    value: &[
        "-C",
        "--cd",
        "-E",
        "--env",
        "-j",
        "--jobs",
        "-c",
        "--command",
    ],
    switch: &[],
    attached: &[],
};

/// `bundle exec --gemfile FILE` (bundler is not installed here: nothing else is read).
const BUNDLE_EXEC: Options = Options {
    value: &["--gemfile"],
    switch: &[],
    attached: &[],
};

/// `fnm` global options (`Schniz/fnm` 1.39.0 `src/config.rs`).
const FNM_GLOBAL: Options = Options {
    value: &[
        "--node-dist-mirror",
        "--fnm-dir",
        "--multishell-path",
        "--log-level",
        "--arch",
        "--version-file-strategy",
    ],
    switch: &["--corepack-enabled"],
    attached: &["--resolve-engines"],
};

/// `fnm exec` options (`Schniz/fnm` 1.39.0 `src/commands/exec.rs`) plus global options.
const FNM_EXEC: Options = Options {
    value: &[
        "--using",
        "--node-dist-mirror",
        "--fnm-dir",
        "--multishell-path",
        "--log-level",
        "--arch",
        "--version-file-strategy",
    ],
    switch: &["--using-file", "--corepack-enabled"],
    attached: &["--resolve-engines"],
};

const NONE: Options = Options {
    value: &[],
    switch: &[],
    attached: &[],
};
