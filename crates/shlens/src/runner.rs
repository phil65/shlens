//! Runners: commands that run another command in a prepared environment (`uv run`, `uvx`,
//! `npx`, `bunx`, `pnpm exec`, `poetry run`, …). They are unwrapped like `timeout` or
//! `env`: the command they run is described as if it stood alone, with a note ("via uv").
//!
//! Each runner's own options are skipped with their values (the lists follow the tools'
//! `--help`). A runner with nothing to run, or a form that runs a shell string
//! (`npx -c '…'`), is not unwrapped.

use crate::ir::Word;
use crate::ops::{list, q};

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
            let global = scan(args, 0, NPM_VALUE);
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
            let global = scan(args, 0, BUN_VALUE);
            if global.has(&["-e", "--eval", "-p", "--print"]) || global.dashdash {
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
        "yarn" => {
            let global = scan(args, 0, YARN_VALUE);
            match word(args, global.end)? {
                "exec" | "dlx" if !global.dashdash => {
                    let own = scan(args, global.end + 1, YARN_VALUE);
                    let opts = global.merge(own);
                    Some(finish(args, &opts, &[])?.note(
                        "yarn",
                        opts.values(&["-p", "--package"]),
                        Vec::new(),
                        opts.value(&["--cwd"]),
                    ))
                }
                _ => None,
            }
        }
        "pipx" => {
            if word(args, 0)? != "run" {
                return None;
            }
            let own = scan(args, 1, PIPX_RUN_VALUE);
            let with = with_parts(&own, &["--python"], &["--with"]);
            Some(finish(args, &own, &[])?.note("pipx", own.values(&["--spec"]), with, None))
        }
        "poetry" => {
            let global = scan(args, 0, POETRY_VALUE);
            if global.dashdash || word(args, global.end)? != "run" {
                return None;
            }
            let own = scan(args, global.end + 1, POETRY_VALUE);
            let opts = global.merge(own);
            let dir = opts.value(&["-C", "--directory"]);
            Some(finish(args, &opts, &[])?.note("poetry", Vec::new(), Vec::new(), dir))
        }
        "hatch" => hatch(args),
        "mise" => mise(args),
        "bundle" | "bundler" => {
            let global = scan(args, 0, &[]);
            if global.dashdash || word(args, global.end)? != "exec" {
                return None;
            }
            let own = scan(args, global.end + 1, &["--gemfile"]);
            let opts = global.merge(own);
            Some(finish(args, &opts, &[])?.note("bundler", Vec::new(), Vec::new(), None))
        }
        _ => None,
    }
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
        span: crate::ir::Span { start: 0, end: 0 },
    });
    runner(name, &words, false)?.dir.filter(|d| !d.is_empty())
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
            | "pipx"
            | "poetry"
            | "hatch"
            | "mise"
            | "bundle"
            | "bundler"
    )
}

/// `uv [global options] run …` and `uv [global options] tool run …`.
fn uv(args: &[Word], stdin_text: bool) -> Option<Runner> {
    let global = scan(args, 0, UV_GLOBAL_VALUE);
    if global.dashdash {
        return None;
    }
    match word(args, global.end)? {
        "run" => {
            let own = scan(args, global.end + 1, UV_RUN_VALUE);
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
                return Some(python.note("uv", Vec::new(), with, dir));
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
            Some(finish(args, &opts, prefix)?.note("uv", Vec::new(), with, dir))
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
    let opts = global.merge(scan(args, start, UV_TOOL_RUN_VALUE));
    let with = with_parts(&opts, &["-p", "--python"], &["-w", "--with"]);
    let dir = opts.value(&["--directory"]);
    Some(finish(args, &opts, &[])?.note("uvx", opts.values(&["--from"]), with, dir))
}

/// `npx …`, `npm exec …`: options from `start`.
fn npm_exec(args: &[Word], global: Scan, start: usize, via: &str) -> Option<Runner> {
    let opts = global.merge(scan(args, start, NPM_VALUE));
    // `-c '<cmd>'` runs a shell string.
    if opts.has(&["-c", "--call"]) {
        return None;
    }
    Some(finish(args, &opts, &[])?.note(via, opts.values(&["-p", "--package"]), Vec::new(), None))
}

/// `bunx …`, `bun x …`: options from `start`.
fn bunx(args: &[Word], global: Scan, start: usize) -> Option<Runner> {
    let opts = global.merge(scan(args, start, BUNX_VALUE));
    let dir = opts.value(&["--cwd"]);
    Some(finish(args, &opts, &[])?.note("bunx", opts.values(&["-p", "--package"]), Vec::new(), dir))
}

/// `pnpm [options] exec …`, `pnpm [options] dlx …`.
fn pnpm(args: &[Word]) -> Option<Runner> {
    let global = scan(args, 0, PNPM_VALUE);
    if global.dashdash || !matches!(word(args, global.end)?, "exec" | "dlx") {
        return None;
    }
    let own = scan(args, global.end + 1, PNPM_VALUE);
    let opts = global.merge(own);
    // `-c`: the command is a shell string.
    if opts.has(&["-c", "--shell-mode"]) {
        return None;
    }
    let dir = opts.value(&["-C", "--dir"]);
    Some(finish(args, &opts, &[])?.note("pnpm", opts.values(&["--package"]), Vec::new(), dir))
}

/// `hatch [options] run [+/-selectors] CMD`; `env:script` names a script, not a command.
fn hatch(args: &[Word]) -> Option<Runner> {
    let global = scan(args, 0, HATCH_VALUE);
    if global.dashdash || word(args, global.end)? != "run" {
        return None;
    }
    // Matrix selectors (`+py=3.14`, `-version=9000`) come before the command.
    let mut end = global.end + 1;
    while let Some(t) = word(args, end) {
        if t == "--" {
            end += 1;
            break;
        }
        if !(t.starts_with('+') || t.starts_with('-')) {
            break;
        }
        end += 1;
    }
    if word(args, end)?.contains(':') {
        return None;
    }
    let opts = Scan { end, ..global };
    Some(finish(args, &opts, &[])?.note("hatch", Vec::new(), Vec::new(), None))
}

/// `mise [options] exec|x [options] [TOOL@VERSION]… -- CMD`: the command follows `--`.
fn mise(args: &[Word]) -> Option<Runner> {
    let global = scan(args, 0, MISE_VALUE);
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
            i = option(own, i, MISE_VALUE, &mut opts.opts);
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
    Some(finish(args, &opts, &[])?.note("mise", Vec::new(), tools, dir))
}

/// The runner's part ends at `opts.end`; `None` when nothing is left to run.
fn finish(args: &[Word], opts: &Scan, prefix: &'static [&'static str]) -> Option<Partial> {
    args.get(opts.end)?;
    // The prefix replaces at least as many words as it adds (the runner's name and its
    // subcommand or option), so unwrapping always shortens the command.
    if prefix.len() > opts.end {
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
        }
    }
}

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

/// Reads options from `args[start..]` up to the first operand (or past `--`). `value`
/// lists the options that take a value (`-p`, `--python`): the next word, attached to a
/// short option (`-p3.14`) or after `=` (`--python=3.14`).
fn scan(args: &[Word], start: usize, value: &[&str]) -> Scan {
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
        i = option(args, i, value, &mut out.opts);
    }
    out.end = i.min(args.len());
    out
}

/// Reads the option `args[i]` (a word starting with `-`) with its value into `opts`;
/// returns the index after it.
fn option(
    args: &[Word],
    i: usize,
    value: &[&str],
    opts: &mut Vec<(String, Option<String>)>,
) -> usize {
    let Some(t) = word(args, i) else {
        return i + 1;
    };
    let mut next = i + 1;
    if t.starts_with("--") {
        if let Some((k, v)) = t.split_once('=') {
            opts.push((k.to_string(), Some(v.to_string())));
        } else if value.contains(&t) {
            opts.push((t.to_string(), word(args, next).map(str::to_string)));
            next += 1;
        } else {
            opts.push((t.to_string(), None));
        }
        return next;
    }
    let cluster = t.get(1..).unwrap_or("");
    for (pos, c) in cluster.char_indices() {
        let flag = format!("-{c}");
        if !value.contains(&flag.as_str()) {
            opts.push((flag, None));
            continue;
        }
        let rest = cluster.get(pos + c.len_utf8()..).unwrap_or("");
        let v = if rest.is_empty() {
            next += 1;
            word(args, next - 1).map(str::to_string)
        } else {
            Some(rest.strip_prefix('=').unwrap_or(rest).to_string())
        };
        opts.push((flag, v));
        break;
    }
    next
}

/// Global options of `uv` (also accepted after the subcommand).
pub(crate) const UV_GLOBAL_VALUE: &[&str] = &[
    "--cache-dir",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

/// Options with a value of `uv run` (`uv run --help`, uv 0.13).
pub(crate) const UV_RUN_VALUE: &[&str] = &[
    "--extra",
    "--no-extra",
    "--group",
    "--no-group",
    "--only-group",
    "--no-editable-package",
    "--env-file",
    "-w",
    "--with",
    "--with-editable",
    "--with-requirements",
    "--package",
    "--python-platform",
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
    "--reinstall-package",
    "--link-mode",
    "-C",
    "--config-setting",
    "--config-settings-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-binary-package",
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

/// Options with a value of `uvx` / `uv tool run` (`uvx --help`, uv 0.13).
pub(crate) const UV_TOOL_RUN_VALUE: &[&str] = &[
    "--from",
    "-w",
    "--with",
    "--with-editable",
    "--with-requirements",
    "-c",
    "--constraints",
    "-b",
    "--build-constraints",
    "--overrides",
    "--env-file",
    "--python-platform",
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
    "--reinstall-package",
    "--link-mode",
    "-C",
    "--config-setting",
    "--config-settings-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-binary-package",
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

/// `npx` / `npm exec` (`npm exec --help`) and npm's common config options with a value.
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

/// `bunx --help` (bun 1.4).
const BUNX_VALUE: &[&str] = &[
    "-p",
    "--package",
    "--cwd",
    "--env-file",
    "--minimum-release-age",
    "--registry",
    "--ca",
    "--cafile",
];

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

pub(crate) const YARN_VALUE: &[&str] = &["--cwd", "-p", "--package"];

/// `pipx run --help`.
const PIPX_RUN_VALUE: &[&str] = &[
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
];

const POETRY_VALUE: &[&str] = &["-C", "--directory", "-P", "--project"];

/// `hatch --help`.
const HATCH_VALUE: &[&str] = &[
    "-e",
    "--env",
    "-p",
    "--project",
    "--data-dir",
    "--cache-dir",
    "--config",
];

const MISE_VALUE: &[&str] = &[
    "-C",
    "--cd",
    "-E",
    "--env",
    "-j",
    "--jobs",
    "-c",
    "--command",
];
