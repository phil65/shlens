//! Task runners and build tools used across the stack: GNU make (4.4.1), Task (go-task
//! 3.55), mise (its tasks and tools; from its documentation), `cmake --build` (CMake
//! 4.2.3) and ninja (1.12, from its documentation). They
//! run the recipes of a makefile / Taskfile, which shlens can't see: a target or a task
//! is described by its name. Reading the file already runs code (`$(shell …)`, Task's
//! `sh:` variables), so dry runs and status checks are `run_code` too.

use super::*;
use crate::ops::modern::clap;
use crate::ops::system::{help_op, version_op};
use crate::ops::{GNU, may_split};

/// The task runners: `None` for another name, else what their handler says.
pub(super) fn describe(cx: &Cx) -> Option<Option<Operation>> {
    Some(match cx.name {
        "make" | "gmake" => make(cx),
        "task" | "go-task" => task(cx),
        "mise" => mise(cx),
        "cmake" => cmake(cx),
        "ninja" => ninja(cx),
        _ => return None,
    })
}

/// GNU make 4.4.1 (`make --help`, getopt_long: abbreviated long names, options after
/// operands; `--jobserver-auth` / `--jobserver-fds` are hidden). `-j` and `-l` take the
/// next word when it is a number ([`numbers_attached`]).
const MAKE: &str = "-b -m -B|--always-make -C|--directory= -d --debug=? \
    -e|--environment-overrides -E|--eval= -f|--file|--makefile= -h|--help \
    -i|--ignore-errors -I|--include-dir= -j|--jobs=? --jobserver-style= \
    --jobserver-auth= --jobserver-fds= -k|--keep-going -l|--load-average|--max-load=? \
    -L|--check-symlink-times -n|--just-print|--dry-run|--recon -o|--old-file|--assume-old= \
    -O|--output-sync=? -p|--print-data-base -q|--question -r|--no-builtin-rules \
    -R|--no-builtin-variables --shuffle=? -s|--silent|--quiet --no-silent \
    -S|--no-keep-going|--stop -t|--touch --trace -v|--version -w|--print-directory \
    --no-print-directory -W|--what-if|--new-file|--assume-new= --warn-undefined-variables";

/// Where make finds options besides its arguments.
const MAKE_ENV: &[&str] = &["MAKEFLAGS", "GNUMAKEFLAGS", "MFLAGS", "MAKEFILES"];

fn make(cx: &Cx) -> Option<Operation> {
    if cx
        .cmd
        .env
        .iter()
        .any(|a| MAKE_ENV.contains(&a.name.as_str()))
    {
        return None;
    }
    let words = numbers_attached(cx.args);
    let a = cx.strict_words(&words, MAKE, GNU)?;
    // make answers the first of them it reads.
    for (f, _) in &a.flags {
        match f.as_str() {
            "--help" => return Some(help_op("make")),
            "--version" => return Some(version_op("make")),
            _ => {}
        }
    }
    let mut targets = Vec::new();
    let mut vars = Vec::new();
    for w in &a.operands {
        if may_split(w) {
            return None;
        }
        // An argument with `=` defines a variable.
        if w.text.contains('=') {
            vars.push(w.text.as_str());
        } else {
            targets.push(*w);
        }
    }
    let what = match targets.as_slice() {
        [] => "the default make target".to_string(),
        [one] => format!("the make target {}", q(&one.text)),
        many => format!("the make targets {}", list(quoted(many))),
    };
    // The folder: each `-C` relative to the one before.
    let mut dir: Option<String> = None;
    for d in a.values(&["--directory"]) {
        if d.dynamic || d.text.is_empty() {
            return None;
        }
        dir = Some(crate::path::join(dir.as_deref(), &d.text));
    }
    let base = cx.cmd.cwd.as_deref();
    let in_dir = |w: &Word| -> Target {
        let resolved = match &dir {
            Some(d) => crate::path::join(Some(&crate::path::join(base, d)), &w.text),
            None => crate::path::join(base, &w.text),
        };
        Target::Path {
            path: w.text.clone(),
            resolved,
            glob: w.glob,
            dynamic: w.dynamic,
        }
    };
    let makefiles = a.values(&["--file"]);
    let of = if makefiles.is_empty() {
        String::new()
    } else {
        format!(
            " of {}",
            list(makefiles.iter().map(|f| cx.show(f)).collect())
        )
    };
    let mut with: Vec<String> = vars.iter().map(|v| q(v)).collect();
    with.extend(
        a.values(&["--eval"])
            .iter()
            .map(|e| format!("the make code {}", q(&e.text))),
    );
    let with = if with.is_empty() {
        String::new()
    } else {
        format!(" with {}", list(with))
    };
    let mut o = if a.has(&["--touch"]) {
        op(
            Category::Write,
            &format!("mark {what}{of} as up to date without running it{with}"),
            "touch targets",
        )
    } else if a.has(&["--question"]) {
        op(
            Category::RunCode,
            &format!("check whether {what}{of} is up to date{with}"),
            "check targets",
        )
    } else if a.has(&["--just-print"]) {
        op(
            Category::RunCode,
            &format!("show what {what}{of} would run{with}"),
            "dry run",
        )
    } else {
        let again = if a.has(&["--always-make"]) {
            ", rebuilding everything"
        } else {
            ""
        };
        let short = match targets.as_slice() {
            [one] => format!("make {}", one.text),
            _ => "make".to_string(),
        };
        op(
            Category::RunCode,
            &format!("run {what}{of}{with}{again}"),
            &short,
        )
    };
    if let Some(d) = &dir {
        o.phrase = format!("{}, in {d}", o.phrase);
    }
    Some(o.inputs(makefiles.iter().map(|f| in_dir(f)).collect()))
}

/// make's `-j` / `-l` (alone, or ending a cluster of switches) take the next word when
/// it is a number: here it is attached (`-j 4` → `-j4`), so the table can say that they
/// take a value only when attached.
fn numbers_attached(words: &[Word]) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::with_capacity(words.len());
    let mut i = 0;
    while let Some(w) = words.get(i) {
        i += 1;
        let t = w.text.as_str();
        let takes = if let Some(long) = t.strip_prefix("--") {
            ["jobs", "load-average", "max-load"].contains(&long)
        } else {
            t.starts_with('-')
                && t.len() > 1
                && t.ends_with(['j', 'l'])
                && t[1..t.len() - 1].chars().all(|c| MAKE_SWITCHES.contains(c))
        };
        let number = words.get(i).filter(|n| {
            !n.dynamic
                && !n.text.is_empty()
                && n.text.chars().all(|c| c.is_ascii_digit() || c == '.')
        });
        match number {
            Some(n) if takes && !w.dynamic => {
                let sep = if t.starts_with("--") { "=" } else { "" };
                let mut joined = w.clone();
                joined.text = format!("{t}{sep}{}", n.text);
                out.push(joined);
                i += 1;
            }
            _ => out.push(w.clone()),
        }
    }
    out
}

/// make's short switches (they may come before `j` / `l` in a cluster).
const MAKE_SWITCHES: &str = "bmBdehikLnpqrRsStvw";

/// Task 3.55 (`task --help`; Go's pflag: exact names, a switch takes a value only after
/// `=` (`--dry=false`), options after task names; the words after `--` are the tasks'
/// `CLI_ARGS`).
const TASK: &str = "--cacert= --cert= --cert-key= --clear-cache=? -c|--color=? --completion= \
    -C|--concurrency= -d|--dir= --disable-fuzzy=? --download=? -n|--dry=? \
    -x|--exit-code=? --experiments=? --expiry= -F|--failfast=? -f|--force=? \
    -g|--global=? -h|--help=? -i|--init=? --insecure=? --interactive=? -I|--interval= \
    -j|--json=? -l|--list=? -a|--list-all=? --nested=? --no-status=? --offline=? \
    -o|--output= --output-group-begin= --output-group-end= --output-group-error-only=? \
    -p|--parallel=? --remote-cache-dir= -s|--silent=? --sort= --status=? --summary=? \
    -t|--taskfile= --temp-dir= --timeout= --trusted-hosts= -v|--verbose=? --version=? \
    -w|--watch=? -y|--yes=?";

fn task(cx: &Cx) -> Option<Operation> {
    let (own, rest) = after_dashdash(cx.args);
    let a = clap(own, TASK)?;
    // A switch is on without a value or with `=true`; `=false` turns it off.
    let mut on: Vec<&str> = Vec::new();
    for (f, v) in &a.flags {
        match v.as_ref().map(|v| (v.dynamic, v.text.as_str())) {
            None | Some((false, "true")) => on.push(f),
            Some((false, "false")) => on.retain(|o| o != f),
            // A value option.
            Some(_) if !TASK_SWITCHES.contains(f) => {}
            Some(_) => return None,
        }
    }
    let has = |names: &[&str]| names.iter().any(|n| on.contains(n));
    for f in &on {
        match *f {
            "--help" => return Some(help_op("task")),
            "--version" => return Some(version_op("task")),
            _ => {}
        }
    }
    let printed = |phrase: &str| op(Category::Print, phrase, "print").outputs(vec![Target::Stdout]);
    if let Some(shell) = a.value("--completion") {
        return Some(printed(&format!(
            "print the task completion script for {}",
            q(&shell.text)
        )));
    }
    if has(&["--experiments"]) {
        return Some(printed("list the task experiments"));
    }
    if has(&["--init"]) {
        let file = Word {
            text: "Taskfile.yml".into(),
            dynamic: false,
            glob: false,
            span: cx.cmd.span,
        };
        return Some(
            op(
                Category::Write,
                &format!("create a Taskfile in {}", cx.here()),
                "init",
            )
            .outputs(vec![cx.target(&file)]),
        );
    }
    if has(&["--clear-cache"]) {
        return Some(op(
            Category::Delete,
            "clear the cache of remote Taskfiles",
            "clear cache",
        ));
    }
    let mut tasks = Vec::new();
    let mut vars = Vec::new();
    for w in &a.operands {
        if may_split(w) {
            return None;
        }
        if w.text.contains('=') {
            vars.push(q(&w.text));
        } else {
            tasks.push(*w);
        }
    }
    let file = a.value("--taskfile");
    let of = match file {
        Some(f) => format!(" of {}", cx.show(f)),
        None if has(&["--global"]) => " of the global Taskfile".to_string(),
        None => String::new(),
    };
    let inputs: Vec<Target> = file.iter().map(|f| cx.target(f)).collect();
    if has(&["--list", "--list-all"]) {
        return Some(printed(&format!("list the tasks{of}")).inputs(inputs));
    }
    let what = match tasks.as_slice() {
        [] => "the default task".to_string(),
        [one] => format!("the task {}", q(&one.text)),
        many => format!("the tasks {}", list(quoted(many))),
    };
    let mut with = vars;
    if !rest.is_empty() {
        let words: Vec<&str> = rest.iter().map(|w| w.text.as_str()).collect();
        with.push(q(&words.join(" ")));
    }
    let with = if with.is_empty() {
        String::new()
    } else {
        format!(" with {}", list(with))
    };
    let mut o = if has(&["--summary"]) {
        printed(&format!("show the summary of {what}{of}"))
    } else if has(&["--dry"]) {
        op(
            Category::RunCode,
            &format!("show what {what}{of} would run{with}"),
            "dry run",
        )
    } else if has(&["--status"]) {
        op(
            Category::RunCode,
            &format!("check whether {what}{of} is up to date"),
            "status",
        )
    } else {
        let watch = if has(&["--watch"]) {
            " each time a file changes"
        } else {
            ""
        };
        op(
            Category::RunCode,
            &format!("run {what}{of}{with}{watch}"),
            "task",
        )
    };
    if let Some(d) = a.value("--dir") {
        o.phrase = format!("{}, in {}", o.phrase, cx.show(d));
    }
    Some(o.inputs(inputs))
}

/// The switches of [`TASK`] (`=?`: a value only after `=`).
const TASK_SWITCHES: &[&str] = &[
    "--clear-cache",
    "--color",
    "--disable-fuzzy",
    "--download",
    "--dry",
    "--exit-code",
    "--experiments",
    "--failfast",
    "--force",
    "--global",
    "--help",
    "--init",
    "--insecure",
    "--interactive",
    "--json",
    "--list",
    "--list-all",
    "--nested",
    "--no-status",
    "--offline",
    "--output-group-error-only",
    "--parallel",
    "--silent",
    "--status",
    "--summary",
    "--verbose",
    "--version",
    "--watch",
    "--yes",
];

/// `cmake --build DIR [OPTIONS] [-- NATIVE OPTIONS]` (`cmake --build` without a folder
/// prints its options). Other forms of cmake (configure, `-E`, `--install`) are unknown.
fn cmake(cx: &Cx) -> Option<Operation> {
    match cx.args {
        [w] if w.text == "--version" => return Some(version_op("cmake")),
        [w] if matches!(w.text.as_str(), "--help" | "-h") => return Some(help_op("cmake")),
        _ => {}
    }
    let (own, _) = after_dashdash(cx.args);
    if own.first()?.text != "--build" {
        return None;
    }
    let dir = own.get(1)?;
    if dir.text.starts_with('-') || may_split(dir) {
        return None;
    }
    let mut targets: Vec<&Word> = Vec::new();
    let mut i = 2;
    while let Some(w) = own.get(i) {
        i += 1;
        let t = w.text.as_str();
        if w.dynamic || may_split(w) {
            return None;
        }
        match t {
            "-j" | "--parallel" => {
                // The number of jobs is optional.
                if own
                    .get(i)
                    .is_some_and(|n| n.text.chars().all(|c| c.is_ascii_digit()))
                {
                    i += 1;
                }
            }
            "-t" | "--target" => {
                let start = targets.len();
                while let Some(n) = own.get(i).filter(|n| !n.text.starts_with('-')) {
                    targets.push(n);
                    i += 1;
                }
                if targets.len() == start {
                    return None;
                }
            }
            "--config" => {
                own.get(i)?;
                i += 1;
            }
            "--clean-first" | "-v" | "--verbose" => {}
            _ if t.starts_with("--config=")
                || t.starts_with("--parallel=")
                || t.starts_with("--resolve-package-references=") => {}
            _ => return None,
        }
    }
    let what = match targets.as_slice() {
        [] => "the CMake project".to_string(),
        [one] => format!("the target {} of the CMake project", q(&one.text)),
        many => format!("the targets {} of the CMake project", list(quoted(many))),
    };
    let clean = if own.iter().any(|w| w.text == "--clean-first") {
        ", cleaning it first"
    } else {
        ""
    };
    Some(
        op(
            Category::RunCode,
            &format!("build {what} in {}{clean}", cx.show(dir)),
            "build",
        )
        .inputs(vec![cx.target(dir)]),
    )
}

/// ninja 1.12 (`ninja -h`, from its documentation: getopt `d:f:j:k:l:nt:vw:C:h` and
/// `--version`, `--verbose`, `--quiet`). Left out: `-t TOOL` (its tools).
const NINJA: &str = "-d= -f= -j= -k= -l= -n -v|--verbose --quiet -w= -C= -h|--help --version";

fn ninja(cx: &Cx) -> Option<Operation> {
    let a = cx.strict_words(cx.args, NINJA, crate::ops::EXACT)?;
    for (f, _) in &a.flags {
        match f.as_str() {
            "--help" => return Some(help_op("ninja")),
            "--version" => return Some(version_op("ninja")),
            _ => {}
        }
    }
    if a.operands.iter().any(|w| may_split(w)) {
        return None;
    }
    let what = match a.operands.as_slice() {
        [] => "the default ninja targets".to_string(),
        [one] => format!("the ninja target {}", q(&one.text)),
        many => format!("the ninja targets {}", list(quoted(many))),
    };
    let mut dir: Option<String> = None;
    for d in a.values(&["-C"]) {
        if d.dynamic || d.text.is_empty() {
            return None;
        }
        dir = Some(crate::path::join(dir.as_deref(), &d.text));
    }
    let mut o = if a.has(&["-n"]) {
        op(
            Category::Other,
            &format!("show what building {what} would run"),
            "dry run",
        )
    } else {
        op(Category::RunCode, &format!("build {what}"), "build")
    };
    if let Some(d) = &dir {
        o.phrase = format!("{}, in {d}", o.phrase);
    }
    let base = cx.cmd.cwd.as_deref();
    let inputs = a
        .values(&["-f"])
        .iter()
        .map(|f| Target::Path {
            path: f.text.clone(),
            resolved: crate::path::join(
                Some(&crate::path::join(base, dir.as_deref().unwrap_or("."))),
                &f.text,
            ),
            glob: f.glob,
            dynamic: f.dynamic,
        })
        .collect();
    Some(o.inputs(inputs))
}

/// mise's global options (<https://mise.jdx.dev/cli/>, read from the documentation only:
/// mise is not installed here). They are global: also after the subcommand.
macro_rules! mise_global {
    () => {
        "-C|--cd= -E|--env= -j|--jobs= -q|--quiet -v|--verbose -y|--yes --raw --locked \
        --silent --no-config --no-env --no-hooks -h|--help"
    };
}

const MISE_GLOBAL: &str = mise_global!();

/// `mise run`: its options before the task name (everything after it is the task's).
/// Left out: `--at` / `--at-setup` (another checkout, a shell command), `--on` (runs
/// over SSH), the sandbox options and the `--affected*` / `--matrix*` / `--task-cache*`
/// selections.
const MISE_RUN: &str = concat!(
    mise_global!(),
    " --all --global --no-global -c|--continue-on-error -f|--force -n|--dry-run \
    -o|--output= -r|--raw --report-file= -s|--shell= -S|--silent -t|--tool= --no-cache \
    --no-deps --no-timings --skip-deps --skip-tools --tag= --timeout= --retry="
);
const MISE_INSTALL: &str = concat!(
    mise_global!(),
    " -f|--force -n|--dry-run --include-task-tools --include-lazy --system"
);
const MISE_USE: &str = concat!(
    mise_global!(),
    " -e|--env= -f|--force -g|--global -n|--dry-run -p|--path= --fuzzy --pin --remove="
);
const MISE_LS: &str = concat!(
    mise_global!(),
    " -b|--backend= -c|--current -g|--global -i|--installed -J|--json -l|--local \
    -m|--missing --no-header --outdated --prefix="
);
const MISE_TASKS: &str = concat!(
    mise_global!(),
    " -g|--global -J|--json -l|--local --no-global -x|--extended -a|--all --hidden \
    --name-only --no-header"
);
const MISE_TRUST: &str = concat!(mise_global!(), " -a|--all --ignore --show --untrust");
/// `mise upgrade`; left out: the `--pr*` options (open a pull request).
const MISE_UPGRADE: &str = concat!(
    mise_global!(),
    " -b|--bump -i|--interactive -n|--dry-run -x|--exclude= --inactive"
);
const MISE_PRUNE: &str = concat!(mise_global!(), " -n|--dry-run --configs --tools");

fn mise(cx: &Cx) -> Option<Operation> {
    let i = crate::ops::modern::first_operand(cx.args, MISE_GLOBAL)?;
    let global = clap(cx.args.get(..i)?, MISE_GLOBAL)?;
    if global.has(&["--help"]) {
        return Some(help_op("mise"));
    }
    if let [w] = cx.args
        && matches!(w.text.as_str(), "--version" | "-V" | "version")
    {
        return Some(version_op("mise"));
    }
    let sub = cx.args.get(i)?;
    if sub.dynamic || may_split(sub) {
        return None;
    }
    let words = cx.args.get(i + 1..).unwrap_or_default();
    let (name, table) = match sub.text.as_str() {
        "run" | "r" => ("run", MISE_RUN),
        "install" | "i" => ("install", MISE_INSTALL),
        "use" | "u" => ("use", MISE_USE),
        "ls" | "list" => ("ls", MISE_LS),
        "tasks" | "t" | "task" => ("tasks", MISE_TASKS),
        "trust" => ("trust", MISE_TRUST),
        "upgrade" | "up" => ("upgrade", MISE_UPGRADE),
        "prune" => ("prune", MISE_PRUNE),
        _ => return None,
    };
    let a = if name == "run" {
        crate::ops::modern::clap_with(words, table, true)?
    } else {
        clap(words, table)?
    };
    if a.has(&["--help"]) {
        return Some(help_op(&format!("mise {name}")));
    }
    let ops = &a.operands;
    if ops.iter().any(|w| may_split(w)) {
        return None;
    }
    let dir = a.value("--cd").or(global.value("--cd"));
    let dry = a.has(&["--dry-run"]);
    let printed = |phrase: &str| op(Category::Print, phrase, "print").outputs(vec![Target::Stdout]);
    let mut o = match name {
        "run" => {
            let what = match ops.first() {
                None => "the default mise task".to_string(),
                Some(t) => format!("the mise task {}", q(&t.text)),
            };
            let args: Vec<Word> = ops.iter().skip(1).map(|w| (*w).clone()).collect();
            if args.iter().any(|w| w.text == ":::") {
                return None;
            }
            let outputs: Vec<Target> = a
                .values("--report-file")
                .iter()
                .map(|f| cx.target(f))
                .collect();
            if dry {
                op(
                    Category::RunCode,
                    &format!("show what {what} would run"),
                    "dry run",
                )
            } else {
                op(
                    Category::RunCode,
                    &format!("run {what}{}", with_args(&args)),
                    "run task",
                )
                .outputs(outputs)
            }
        }
        "install" => {
            let what = match ops.as_slice() {
                [] => "the tools of the mise config".to_string(),
                many => list(quoted(many)),
            };
            let o = op(Category::Fetch, &format!("install {what}"), "install");
            if dry { super::rust::dry(o) } else { o }
        }
        "use" => {
            if ops.is_empty() {
                return None;
            }
            let config = match a.value("--path") {
                Some(p) => cx.show(p),
                None if a.has(&["--global"]) => "the global mise config".to_string(),
                None => "the mise config".to_string(),
            };
            let o = op(
                Category::Edit,
                &format!("use {} in {config}", list(quoted(ops))),
                "use tool",
            )
            .outputs(a.values("--path").iter().map(|p| cx.target(p)).collect());
            if dry { super::rust::dry(o) } else { o }
        }
        "ls" => printed("list the installed tools"),
        "tasks" if ops.is_empty() => printed("list the mise tasks"),
        "trust" if ops.len() <= 1 => {
            let what = match ops.first() {
                Some(f) => format!("the mise config {}", cx.show(f)),
                None => format!("the mise config in {}", cx.here()),
            };
            if a.has(&["--show"]) {
                printed("show which mise configs are trusted")
            } else if a.has(&["--untrust"]) {
                op(Category::Edit, &format!("stop trusting {what}"), "untrust")
            } else if a.has(&["--ignore"]) {
                op(Category::Edit, &format!("ignore {what}"), "ignore config")
            } else {
                op(Category::Edit, &format!("trust {what}"), "trust")
            }
        }
        "upgrade" => {
            let what = match ops.as_slice() {
                [] => "the installed tools".to_string(),
                many => list(quoted(many)),
            };
            let o = if a.has(&["--bump"]) {
                op(
                    Category::Edit,
                    &format!("upgrade {what} and bump their versions in the mise config"),
                    "upgrade",
                )
            } else {
                op(Category::Fetch, &format!("upgrade {what}"), "upgrade")
            };
            if dry { super::rust::dry(o) } else { o }
        }
        "prune" => {
            let o = op(
                Category::Delete,
                "delete the tool versions no config uses",
                "prune",
            );
            if dry { super::rust::dry(o) } else { o }
        }
        _ => return None,
    };
    if let Some(d) = dir {
        o.phrase = format!("{}, in {}", o.phrase, cx.show(d));
    }
    Some(o)
}
