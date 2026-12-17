//! Tools that run other commands: `hyperfine` 1.19.0, `watchexec` 2.9.1, `just` 1.59.0.
//!
//! The parser can't make the commands they run steps of their own yet: they are
//! `run_code`, with the command text in the phrase (as `xargs` and `time` name what they
//! run).

use super::super::may_split;
use super::super::search::here_word;
use super::super::{Cx, OpExt, list, op, q};
use super::{Parsed, clap, clap_with, env_set, files_or_here, has_placeholder, joined};
use crate::ir::{Assignment, Category, Operation, Target, Word};

// ------------------------------------------------------------------ hyperfine

/// The options of hyperfine 1.19.0 (`hyperfine --help`, and the hidden `--debug-mode`).
const HYPERFINE: &str = "-w|--warmup= -m|--min-runs= -M|--max-runs= -r|--runs= -s|--setup= \
    --reference= -p|--prepare= -C|--conclude= -c|--cleanup= -P|--parameter-scan=3 \
    -D|--parameter-step-size= -L|--parameter-list=2 -S|--shell= -N -i|--ignore-failure \
    --style= --sort= -u|--time-unit= --export-asciidoc= --export-csv= --export-json= \
    --export-markdown= --export-orgmode= --show-output --output= --input= -n|--command-name= \
    --min-benchmarking-time= --debug-mode -h|--help -V|--version";

pub(super) fn hyperfine(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = clap(cx.args, HYPERFINE)?;
    if let Some(o) = a.special("hyperfine") {
        return Some(o);
    }
    if a.operands.iter().any(|w| has_placeholder(cx, w)) || !hyperfine_ok(&a) {
        return None;
    }
    let commands = list(a.operands.iter().map(|w| q(&w.text)).collect());
    let mut phrase = format!("benchmark {commands}");
    if let Some(r) = a.value("--reference") {
        phrase.push_str(&format!(" against {}", q(&r.text)));
    }
    let scan = a.values("--parameter-scan");
    for p in scan.chunks(3) {
        if let [v, from, to] = p {
            phrase.push_str(&format!(
                " for {} from {} to {}",
                q(&v.text),
                from.text,
                to.text
            ));
        }
    }
    let lists = a.values("--parameter-list");
    for p in lists.chunks(2) {
        if let [v, values] = p {
            phrase.push_str(&format!(" for {} in {}", q(&v.text), q(&values.text)));
        }
    }
    let mut notes = Vec::new();
    if let Some(r) = a.value("--runs") {
        notes.push(format!("{} runs", r.text));
    }
    if let Some(w) = a.value("--warmup") {
        notes.push(format!("{} warmup runs", w.text));
    }
    if !notes.is_empty() {
        phrase.push_str(&format!(" ({})", notes.join(", ")));
    }
    // The other commands it runs; `--prepare` and `--conclude` may be given once per
    // command (checked: each runs), `--setup` and `--cleanup` once.
    let around = |before: Vec<&Word>, after: Vec<&Word>, each: &str| -> String {
        let shown = |ws: &[&Word]| list(ws.iter().map(|w| q(&w.text)).collect());
        match (before.is_empty(), after.is_empty()) {
            (false, false) => format!(
                ", running {} before each {each} and {} after it",
                shown(&before),
                shown(&after)
            ),
            (false, true) => format!(", running {} before each {each}", shown(&before)),
            (true, false) => format!(", running {} after each {each}", shown(&after)),
            (true, true) => String::new(),
        }
    };
    phrase.push_str(&around(
        a.values("--setup"),
        a.values("--cleanup"),
        "benchmark",
    ));
    phrase.push_str(&around(
        a.values("--prepare"),
        a.values("--conclude"),
        "run",
    ));
    let mut outputs = vec![Target::Stdout];
    let exports: Vec<&Word> = a
        .flags
        .iter()
        .filter(|(f, _)| f.starts_with("--export-"))
        .filter_map(|(_, v)| v.as_ref())
        .collect();
    if !exports.is_empty() {
        phrase.push_str(&format!(
            ", write the results to {}",
            list(exports.iter().map(|w| cx.show(w)).collect())
        ));
        outputs.extend(exports.iter().map(|w| cx.target(w)));
    }
    // Where the commands' output goes: `null`, `pipe`, `inherit`, or a path with a `/`.
    // `--output` too, once per command.
    for o in a.values("--output") {
        if o.text.contains('/') {
            outputs.push(cx.target(o));
        }
    }
    let inputs: Vec<Target> = a
        .value("--input")
        .filter(|w| w.dynamic || w.text != "null")
        .map(|w| vec![cx.target(w)])
        .unwrap_or_default();
    Some(
        op(Category::RunCode, &phrase, "benchmark")
            .inputs(inputs)
            .outputs(outputs),
    )
}

// ------------------------------------------------------------------ watchexec

/// The options of watchexec 2.9.1 (`watchexec --help`, and the hidden `-1` (run once),
/// `-n` (`--shell=none`) and `--force-poll`).
const WATCHEXEC: &str = "--bell -c|--clear=* --color= --completions= -d|--debounce= \
    --delay-run= --emit-events-to= -E|--env= --exit-on-error -e|--exts= -f|--filter= \
    --filter-file= -j|--filter-prog= --poll|--force-poll=* --fs-events= -i|--ignore= \
    --ignore-file= --ignore-nothing --initial-events= -I|--interactive --log-file=* --manual \
    --map-signal= --no-default-ignore --no-discover-ignore --no-environment \
    --no-follow-symlinks --no-global-ignore --no-meta --no-process-group --no-project-ignore \
    --no-vcs-ignore -N|--notify=* -o|--on-busy-update= --only-emit-events -p|--postpone \
    --print-events --project-origin= -q|--quiet -Q|--quote -r|--restart --shell= -s|--signal= \
    --socket= --stdin-quit --stop-signal= --stop-timeout= --timeout= --timings -v|--verbose \
    -w|--watch= -F|--watch-file= -W|--watch-non-recursive= --workdir= --wrap-process= -1 -n \
    -h|--help -V|--version";

pub(super) fn watchexec(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = watchexec_read(cx.args, &cx.cmd.env)?;
    if let Some(o) = a.special("watchexec") {
        return Some(o);
    }
    if let Some(sh) = a.value("--completions") {
        return Some(
            op(
                Category::Print,
                &format!("print the {} completion script of `watchexec`", sh.text),
                "print",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    // What is watched.
    let watched: Vec<&Word> = a
        .flags
        .iter()
        .filter(|(f, _)| matches!(*f, "--watch" | "--watch-non-recursive"))
        .filter_map(|(_, v)| v.as_ref())
        .collect();
    let mut inputs: Vec<Target> = Vec::new();
    for (f, v) in &a.flags {
        if let ("--watch-file" | "--ignore-file" | "--filter-file", Some(w)) = (*f, v) {
            inputs.push(cx.target(w));
        }
    }
    inputs.extend(files_or_here(cx, &watched));
    let place = cx.files_phrase(&watched).unwrap_or_else(|| cx.here());
    let exts: Vec<String> = a
        .values("--exts")
        .iter()
        .flat_map(|e| e.text.split(','))
        .filter(|e| !e.is_empty())
        .map(|e| q(&format!(".{}", e.trim_start_matches('.'))))
        .collect();
    let kind = match exts.len() {
        0 => "a file".to_string(),
        _ => {
            let joined = match exts.split_last() {
                Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
                _ => exts.join(""),
            };
            format!("a {joined} file")
        }
    };
    let filters = a.values("--filter");
    let matching = if filters.is_empty() {
        String::new()
    } else {
        format!(
            " matching {}",
            list(filters.iter().map(|w| q(&w.text)).collect())
        )
    };
    // Log files: the path given (a folder gets a file in it), else one in the current
    // folder (checked).
    let mut outputs: Vec<Target> = Vec::new();
    for (f, v) in &a.flags {
        if *f == "--log-file" {
            outputs.push(match v {
                Some(path) => cx.target(path),
                None => cx.target(&here_word(cx)),
            });
        }
    }
    if a.has(&["--only-emit-events"]) {
        if !a.operands.is_empty() {
            return None;
        }
        return Some(
            op(
                Category::Other,
                &format!("print the file events under {place}"),
                "watch",
            )
            .inputs(inputs)
            .outputs([vec![Target::Stdout], outputs].concat()),
        );
    }
    let command = joined(&a.operands.iter().map(|w| (*w).clone()).collect::<Vec<_>>())?;
    let workdir = a
        .value("--workdir")
        .map(|d| format!(" in {}", cx.show(d)))
        .unwrap_or_default();
    let phrase = if a.has(&["-1"]) {
        format!("run {}{workdir} once, then stop", q(&command.text))
    } else {
        let restart = if a.has(&["--restart"]) {
            " (restarting it)"
        } else {
            ""
        };
        format!(
            "run {}{workdir} each time {kind}{matching} under {place} changes{restart}",
            q(&command.text)
        )
    };
    Some(
        op(
            Category::RunCode,
            &phrase,
            &format!("run {}", q(&command.text)),
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

// ------------------------------------------------------------------ just

/// The options of just 1.59.0 (`just --help`, complete by the probe). The first argument
/// ends them: the rest are recipes and their arguments.
const JUST: &str = "--alias-style= --allow-missing --ceiling= --changelog --check --choose \
    --chooser= --clean=% --clear-shell-args --color= -c|--command=! --command-color= \
    --complete-aliases --completions= --cygpath= --default-list --dotenv-command= \
    -F|--dotenv-filename= -E|--dotenv-path= -n|--dry-run --dump --dump-format= -e|--edit \
    --evaluate|--eval --evaluate-format= --explain --fmt|--format -g|--global-justfile \
    --group= --groups --highlight --indentation= --init|--initialize --jobs= --json \
    -f|--justfile= --justfile-name= -l|--list=% --list-heading= --list-prefix= \
    --list-submodules --man --no-aliases --no-cache --no-deps|--no-dependencies --no-dotenv \
    --no-highlight --one -q|--quiet --request= --set=2 --shell= --shell-arg= --shell-command \
    -s|--show=+ --summary --tempdir= --time --timestamp --timestamp-format= -u|--unsorted \
    --unstable --usage=% --variables -v|--verbose -d|--working-directory= --yes -h|--help \
    -V|--version";

/// The options of just that do something other than run recipes.
const JUST_MODES: &[&str] = &[
    "--changelog",
    "--choose",
    "--clean",
    "--command",
    "--completions",
    "--dump",
    "--edit",
    "--evaluate",
    "--fmt",
    "--groups",
    "--init",
    "--json",
    "--list",
    "--man",
    "--request",
    "--show",
    "--summary",
    "--usage",
    "--variables",
];

pub(super) fn just(cx: &Cx) -> Option<Operation> {
    // Every option can come from the environment (`JUST_JUSTFILE`, `JUST_CHOOSER`, …).
    if cx.cmd.env.iter().any(|a| a.name.starts_with("JUST_")) || cx.io.args_from_stdin {
        return None;
    }
    let a = clap_with(cx.args, JUST, true)?;
    if let Some(o) = a.special("just") {
        return Some(o);
    }
    let file = a.value("--justfile");
    let justfile = match file {
        Some(f) => cx.show(f),
        None if a.has(&["--global-justfile"]) => "the global justfile".to_string(),
        None => "the justfile".to_string(),
    };
    let mut inputs: Vec<Target> = file.iter().map(|f| cx.target(f)).collect();
    let mut modes: Vec<&str> = Vec::new();
    for (f, _) in &a.flags {
        if JUST_MODES.contains(f) && !modes.contains(f) {
            modes.push(f);
        }
    }
    let print =
        |phrase: String| op(Category::Print, &phrase, "print").outputs(vec![Target::Stdout]);
    let in_dir = a
        .value("--working-directory")
        .map(|d| format!(", in {}", cx.show(d)))
        .unwrap_or_default();
    let dotenv = a.value("--dotenv-command");
    let mut o = match modes.as_slice() {
        [] => {
            // Overrides (`NAME=VALUE`) come first, then recipes and their arguments.
            let mut args: Vec<&Word> = a.operands.clone();
            if args
                .iter()
                .any(|w| may_split(w) || w.dynamic || has_placeholder(cx, w))
            {
                return None;
            }
            let mut overrides: Vec<String> = Vec::new();
            for p in a.values("--set").chunks(2) {
                if let [k, v] = p {
                    overrides.push(format!("{}={}", k.text, v.text));
                }
            }
            while let Some(w) = args.first() {
                match w.text.split_once('=') {
                    Some((k, _))
                        if !k.is_empty()
                            && k.chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') =>
                    {
                        overrides.push(w.text.clone());
                        args.remove(0);
                    }
                    _ => break,
                }
            }
            let with = if overrides.is_empty() {
                String::new()
            } else {
                format!(" with {}", list(overrides.iter().map(|o| q(o)).collect()))
            };
            let what = match args.as_slice() {
                [] => format!("the default recipe of {justfile}"),
                [one] => format!("the recipe {} of {justfile}", q(&one.text)),
                many => {
                    let words: Vec<&str> = many.iter().map(|w| w.text.as_str()).collect();
                    format!("{} from {justfile}", q(&words.join(" ")))
                }
            };
            if a.has(&["--dry-run"]) {
                op(
                    Category::Other,
                    &format!("show what {what} would run{with}{in_dir}"),
                    "dry run",
                )
            } else {
                op(
                    Category::RunCode,
                    &format!("run {what}{with}{in_dir}"),
                    "run recipe",
                )
            }
        }
        [mode] => {
            // `--evaluate` takes the name of a variable.
            let variable = match (*mode, a.operands.as_slice()) {
                (_, []) => None,
                ("--evaluate", [v]) if !v.dynamic => Some(*v),
                _ => return None,
            };
            match *mode {
                "--list" => match a.values("--list").as_slice() {
                    [] => print(format!("list the recipes of {justfile}")),
                    [m] => print(format!(
                        "list the recipes of the module {} of {justfile}",
                        q(&m.text)
                    )),
                    _ => return None,
                },
                "--summary" => print(format!("list the recipe names of {justfile}")),
                "--show" => {
                    let path: Vec<&str> =
                        a.values("--show").iter().map(|w| w.text.as_str()).collect();
                    op(
                        Category::Read,
                        &format!("show the recipe {} of {justfile}", q(&path.join(" "))),
                        "show recipe",
                    )
                    .outputs(vec![Target::Stdout])
                }
                "--dump" | "--json" => print(format!("print {justfile}")),
                "--variables" => print(format!("list the variables of {justfile}")),
                "--groups" => print(format!("list the recipe groups of {justfile}")),
                "--usage" => print(format!("show the usage of the recipes of {justfile}")),
                "--changelog" => print("print the changelog of `just`".into()),
                "--man" => print("print the man page of `just`".into()),
                "--completions" => print(format!(
                    "print the {} completion script of `just`",
                    a.value("--completions")?.text
                )),
                "--evaluate" => op(
                    Category::RunCode,
                    &match variable {
                        Some(v) => format!(
                            "evaluate the variable {} of {justfile} (running its backticks)",
                            q(&v.text)
                        ),
                        None => {
                            format!("evaluate the variables of {justfile} (running its backticks)")
                        }
                    },
                    "evaluate",
                )
                .outputs(vec![Target::Stdout]),
                "--command" => {
                    let c = a.value("--command")?;
                    op(
                        Category::RunCode,
                        &format!(
                            "run {} with the environment of {justfile}{in_dir}",
                            q(&c.text)
                        ),
                        "run command",
                    )
                }
                "--choose" => op(
                    Category::RunCode,
                    &format!("choose recipes of {justfile} to run"),
                    "choose recipes",
                ),
                "--fmt" if a.has(&["--check"]) => op(
                    Category::Other,
                    &format!("check the formatting of {justfile}"),
                    "check format",
                )
                .outputs(vec![Target::Stdout]),
                "--fmt" => op(Category::Edit, &format!("format {justfile}"), "format")
                    .outputs(file.iter().map(|f| cx.target(f)).collect()),
                "--init" => op(Category::Write, "create a justfile", "create justfile")
                    .outputs(file.iter().map(|f| cx.target(f)).collect()),
                // The editor from the environment runs.
                "--edit" if env_set(cx, &["VISUAL", "EDITOR"]) => return None,
                "--edit" => op(
                    Category::Edit,
                    &format!("open {justfile} in an editor"),
                    "edit",
                )
                .outputs(file.iter().map(|f| cx.target(f)).collect()),
                // `--clean` (the recipe cache) and `--request`.
                _ => return None,
            }
        }
        _ => return None,
    };
    if let Some(d) = dotenv {
        o.phrase
            .push_str(&format!(", running {} for the environment", q(&d.text)));
        o.category = Category::RunCode;
    }
    if let Some(p) = a.value("--dotenv-path") {
        inputs.push(cx.target(p));
    }
    inputs.append(&mut o.inputs);
    o.inputs = inputs;
    Some(o)
}

// ------------------------------------------------------------------ what they run

/// hyperfine's reading checked beyond the table: commands, none that the shell may
/// split, `--output` values it takes (`null`, `pipe`, `inherit`, a path with a `/`).
fn hyperfine_ok(a: &Parsed) -> bool {
    !a.operands.is_empty()
        && !a.operands.iter().any(|w| may_split(w))
        && a.values("--output").iter().all(|o| {
            !o.dynamic
                && (matches!(o.text.as_str(), "null" | "pipe" | "inherit") || o.text.contains('/'))
        })
}

/// watchexec's arguments: `None` with `WATCHEXEC_*` set (filter and ignore files from
/// the environment), an option it doesn't have, an optional value clap refuses.
fn watchexec_read<'a>(args: &'a [Word], env: &[Assignment]) -> Option<Parsed<'a>> {
    if env.iter().any(|a| a.name.starts_with("WATCHEXEC_")) {
        return None;
    }
    let a = clap_with(args, WATCHEXEC, true)?;
    // The values clap checks for the options with an optional value.
    for (f, v) in &a.flags {
        let Some(v) = v else { continue };
        let ok = match *f {
            "--clear" => matches!(v.text.as_str(), "clear" | "reset"),
            "--notify" => matches!(v.text.as_str(), "both" | "start" | "end"),
            "--poll" => v.text.chars().next().is_some_and(|c| c.is_ascii_digit()),
            _ => true,
        };
        if v.dynamic && matches!(*f, "--clear" | "--notify" | "--poll") || !ok {
            return None;
        }
    }
    Some(a)
}

/// How a tool runs a command it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunShell {
    /// As code for a shell that reads it as bash does (`sh -c`, `bash -c`).
    Shell,
    /// Split into words and run directly (no expansion, no shell syntax).
    Direct,
}

/// The shell a `--shell` / `-S` value names: one that reads code as bash does (`sh`,
/// `bash`, `dash`, `zsh`, also as a path), `none` (no shell); `None` for any other.
fn shell_named(w: &Word) -> Option<RunShell> {
    // A command line (`ssh host /bin/sh`, `sudo bash`, `bash -e`) is no plain shell.
    if w.dynamic
        || w.text
            .contains(|c: char| c.is_whitespace() || "'\"\\".contains(c))
    {
        return None;
    }
    match w.text.rsplit('/').next()? {
        "none" if !w.text.contains('/') => Some(RunShell::Direct),
        "sh" | "bash" | "dash" | "zsh" => Some(RunShell::Shell),
        _ => None,
    }
}

/// What hyperfine runs, in order: `--setup`, `--reference`, the `--prepare` hooks, the
/// commands, `--conclude`, `--cleanup`. Each is code for its own `sh -c` (checked:
/// `echo $0` prints `sh`; a `cd` in `--prepare` doesn't reach the command), or with `-N` /
/// `--shell=none` split into words and run directly. Parameters (`-L`, `-P`) are
/// named so their `{name}` can be told.
pub(crate) struct HyperfineRuns {
    pub shell: RunShell,
    pub codes: Vec<Word>,
    pub parameters: Vec<String>,
}

pub(crate) fn hyperfine_runs(args: &[Word]) -> Option<HyperfineRuns> {
    let a = clap(args, HYPERFINE)?;
    if a.special("hyperfine").is_some() || !hyperfine_ok(&a) {
        return None;
    }
    let shell = match (a.has(&["-N"]), a.value("--shell")) {
        // hyperfine refuses both.
        (true, Some(_)) => return None,
        (true, None) => RunShell::Direct,
        (false, Some(sh)) => shell_named(sh)?,
        (false, None) => RunShell::Shell,
    };
    let mut codes: Vec<Word> = Vec::new();
    for name in ["--setup", "--reference", "--prepare"] {
        codes.extend(a.values(name).into_iter().cloned());
    }
    codes.extend(a.operands.iter().map(|w| (*w).clone()));
    for name in ["--conclude", "--cleanup"] {
        codes.extend(a.values(name).into_iter().cloned());
    }
    let mut names: Vec<&Word> = Vec::new();
    for p in a.values("--parameter-scan").chunks(3) {
        names.extend(p.first());
    }
    for p in a.values("--parameter-list").chunks(2) {
        names.extend(p.first());
    }
    // A name only known at runtime: any `{…}` may be it.
    if names.iter().any(|w| w.dynamic) && codes.iter().any(|c| c.text.contains('{')) {
        return None;
    }
    let parameters = names.into_iter().map(|w| w.text.clone()).collect();
    Some(HyperfineRuns {
        shell,
        codes,
        parameters,
    })
}

/// What watchexec runs: its operands, joined with blanks for the shell (`$SHELL`, else
/// `sh`, or `--shell`), or as they are without one (`-n`, `--shell=none`), in
/// `--workdir`. Checked with watchexec 2.9.1: `-- printf '%s|' 'a b'` runs `printf %s|
/// a b` (the quotes are gone), `-n` keeps the words.
pub(crate) struct WatchexecRuns<'a> {
    pub shell: RunShell,
    pub words: Vec<&'a Word>,
    pub workdir: Option<Word>,
}

pub(crate) fn watchexec_runs<'a>(
    args: &'a [Word],
    env: &[Assignment],
) -> Option<WatchexecRuns<'a>> {
    let a = watchexec_read(args, env)?;
    if a.special("watchexec").is_some()
        || a.operands.is_empty()
        || a.has(&["--only-emit-events", "--completions"])
    {
        return None;
    }
    let shell = if a.has(&["-n"]) {
        RunShell::Direct
    } else {
        match a.value("--shell") {
            Some(sh) => shell_named(sh)?,
            None => RunShell::Shell,
        }
    };
    let workdir = a.value("--workdir").cloned();
    Some(WatchexecRuns {
        shell,
        words: a.operands,
        workdir,
    })
}

/// Where `just -c` runs its command: the justfile's folder (checked with just 1.59; a
/// `set working-directory` of the justfile is for its recipes, not for `-c`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JustDir {
    /// `-f -`: the justfile comes from stdin, the command runs where just runs.
    Here,
    /// `-d DIR`, or the folder of `-f FILE`.
    Known(String),
    /// The folder just finds the justfile in: this one or one above.
    Unknown,
}

/// The words `just -c` / `--command` runs directly (no shell: checked, `just -c 'echo
/// $0'` fails to find a program of that name) and where; `None` for any other mode,
/// `--shell-command` (the justfile names that shell), `JUST_*` set, a program only known
/// at runtime or with a blank in it, a word the shell may split.
pub(crate) fn just_runs(args: &[Word], env: &[Assignment]) -> Option<(Vec<Word>, JustDir)> {
    if env.iter().any(|a| a.name.starts_with("JUST_")) {
        return None;
    }
    let a = clap_with(args, JUST, true)?;
    if a.special("just").is_some() || !a.operands.is_empty() || a.has(&["--shell-command"]) {
        return None;
    }
    let modes: Vec<&str> = a
        .flags
        .iter()
        .map(|(f, _)| *f)
        .filter(|f| JUST_MODES.contains(f))
        .collect();
    if modes.iter().any(|m| *m != "--command") {
        return None;
    }
    let (_, range) = a.runs.iter().find(|(f, _)| *f == "--command")?;
    let words = args.get(range.clone())?.to_vec();
    let program = words.first()?;
    // `-c` takes every word after it, options too: `just -c -- rm x` runs a program
    // named `--` (checked).
    if program.dynamic
        || program.text.contains(char::is_whitespace)
        || program.text.starts_with('-')
        || words.iter().any(may_split)
    {
        return None;
    }
    let dir = match (a.value("--working-directory"), a.value("--justfile")) {
        (Some(d), _) | (None, Some(d)) if d.dynamic => JustDir::Unknown,
        (Some(d), _) => JustDir::Known(d.text.clone()),
        (None, Some(f)) if f.text == "-" => JustDir::Here,
        (None, Some(f)) => JustDir::Known(match f.text.rsplit_once('/') {
            Some(("", _)) => "/".to_string(),
            Some((dir, _)) => dir.to_string(),
            None => ".".to_string(),
        }),
        (None, None) => JustDir::Unknown,
    };
    Some((words, dir))
}

/// The words of a command run without a shell (`hyperfine -N`: split as shell words,
/// quotes taken away, nothing expanded), when a shell would read the same words:
/// no expansion, operator, glob, comment, escape, reserved word or assignment. `None`
/// otherwise (`rm $X` deletes a file named `$X` there). Each word gets the span of
/// `code`.
pub(crate) fn direct_words(code: &Word) -> Option<Vec<Word>> {
    if code.dynamic {
        return None;
    }
    let mut words: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    let mut quote: Option<char> = None;
    for c in code.text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), '$' | '`' | '\\' | '!') => return None,
            (Some(_), c) => current.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                current.get_or_insert_default();
            }
            (None, ' ' | '\t') => words.extend(current.take()),
            (None, c) if "$`\\;&|<>()*?[]{}~#!\n\r=".contains(c) => {
                // `=` is only an assignment in the first word.
                if c != '=' || words.is_empty() {
                    return None;
                }
                current.get_or_insert_default().push(c);
            }
            (None, c) => current.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    words.extend(current.take());
    const RESERVED: &[&str] = &[
        "if", "then", "else", "elif", "fi", "case", "esac", "for", "select", "while", "until",
        "do", "done", "in", "function", "time", "coproc",
    ];
    let first = words.first()?;
    if first.is_empty() || RESERVED.contains(&first.as_str()) {
        return None;
    }
    Some(
        words
            .into_iter()
            .map(|text| Word {
                text,
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: code.span,
            })
            .collect(),
    )
}
