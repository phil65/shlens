//! Folders, deleting and packing: `zoxide` 0.9.7 with its shell functions `z` / `zi`,
//! `trash` / `trash-put` (trash-cli 0.26, trashy 2.0) and `rip` (rm-improved 0.13.1,
//! rip2 0.9.7), `ouch` 0.8.3.
//!
//! `z` changes the directory to a folder only zoxide's database knows: `navigate`, and
//! the flow can't know where later commands run. `trash` is several tools (trash-cli,
//! trashy, macOS, the npm package): only the forms they read alike are described.

use super::super::may_split;
use super::super::search::here_word;
use super::super::{Cx, OpExt, list, op, q};
use super::{Parsed, clap, env_set, first_operand, has_placeholder};
use crate::ir::{Category, Operation, Target, Word};

// ------------------------------------------------------------------ zoxide, z

const ZOXIDE_QUERY: &str =
    "-a|--all --exclude= -i|--interactive -l|--list -s|--score -h|--help -V|--version";
const ZOXIDE_PLAIN: &str = "-h|--help -V|--version";
const ZOXIDE_IMPORT: &str = "--from= --merge -h|--help -V|--version";
const ZOXIDE_INIT: &str = "--cmd= --hook= --no-cmd -h|--help -V|--version";

/// The environment that gives fzf options (`--bind …:execute(…)` runs commands).
const FZF_ENV: &[&str] = &["_ZO_FZF_OPTS", "FZF_DEFAULT_OPTS", "FZF_DEFAULT_OPTS_FILE"];

pub(super) fn zoxide(cx: &Cx) -> Option<Operation> {
    // Appended words would be keywords or paths of a subcommand.
    if cx.io.args_from_stdin {
        return None;
    }
    let first = cx.args.first()?;
    if first.dynamic {
        return None;
    }
    let rest = &cx.args[1..];
    match first.text.as_str() {
        "-h" | "--help" if rest.is_empty() => {
            return Some(super::super::system::help_op("zoxide"));
        }
        "-V" | "--version" if rest.is_empty() => {
            return Some(super::super::system::version_op("zoxide"));
        }
        _ => {}
    }
    let sub = first.text.as_str();
    let table = match sub {
        "query" => ZOXIDE_QUERY,
        "import" => ZOXIDE_IMPORT,
        "init" => ZOXIDE_INIT,
        "add" | "edit" | "remove" => ZOXIDE_PLAIN,
        _ => return None,
    };
    let a = clap(rest, table)?;
    if let Some(o) = a.special(&format!("zoxide {sub}")) {
        return Some(o);
    }
    let paths = || list(a.operands.iter().map(|w| cx.show(w)).collect());
    Some(match sub {
        "query" => {
            if a.has(&["--interactive"]) && env_set(cx, FZF_ENV) {
                return None;
            }
            let keywords: Vec<&str> = a.operands.iter().map(|w| w.text.as_str()).collect();
            let scores = if a.has(&["--score"]) {
                " (with scores)"
            } else {
                ""
            };
            let phrase = if a.has(&["--list"]) {
                if keywords.is_empty() {
                    format!("list the folders in the zoxide database{scores}")
                } else {
                    format!(
                        "list the folders zoxide finds for {}{scores}",
                        q(&keywords.join(" "))
                    )
                }
            } else if a.has(&["--interactive"]) {
                match keywords.as_slice() {
                    [] => "choose a folder from the zoxide database".to_string(),
                    _ => format!(
                        "choose a folder zoxide finds for {}",
                        q(&keywords.join(" "))
                    ),
                }
            } else {
                match keywords.as_slice() {
                    [] => format!("look up the top folder in the zoxide database{scores}"),
                    _ => format!(
                        "look up the folder zoxide finds for {}{scores}",
                        q(&keywords.join(" "))
                    ),
                }
            };
            op(Category::Find, &phrase, "zoxide query").outputs(vec![Target::Stdout])
        }
        "add" if !a.operands.is_empty() => op(
            Category::Write,
            &format!("add {} to the zoxide database", paths()),
            "zoxide add",
        ),
        "remove" if !a.operands.is_empty() => op(
            Category::Write,
            &format!("remove {} from the zoxide database", paths()),
            "zoxide remove",
        ),
        "edit" if a.operands.is_empty() => {
            if env_set(cx, FZF_ENV) {
                return None;
            }
            op(
                Category::Write,
                "edit the zoxide database interactively",
                "zoxide edit",
            )
        }
        "init" => match a.operands.as_slice() {
            [shell] if !shell.dynamic => op(
                Category::Print,
                &format!("print the {} setup of zoxide", shell.text),
                "zoxide init",
            )
            .outputs(vec![Target::Stdout]),
            _ => return None,
        },
        "import" => match (a.operands.as_slice(), a.value("--from")) {
            ([file], Some(_)) => op(
                Category::Write,
                &format!("import {} into the zoxide database", cx.show(file)),
                "zoxide import",
            )
            .inputs(vec![cx.target(file)]),
            _ => return None,
        },
        _ => return None,
    })
}

/// `z` and `zi`, the functions `zoxide init` defines: `z` goes to the folder it is
/// given or the one zoxide ranks highest for the words, `z` alone home, `z -` back;
/// `zi` lets the user choose with fzf.
pub(super) fn z(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin || cx.args.iter().any(|w| w.dynamic) {
        return None;
    }
    let words: Vec<&str> = cx.args.iter().map(|w| w.text.as_str()).collect();
    let phrase = if cx.name == "zi" {
        if env_set(cx, FZF_ENV) {
            return None;
        }
        match words.as_slice() {
            [] => "choose a folder from the zoxide database and go there".to_string(),
            _ => format!(
                "choose a folder zoxide finds for {} and go there",
                q(&words.join(" "))
            ),
        }
    } else {
        match z_jump(cx.args) {
            Jump::Home => "go to the home folder".to_string(),
            Jump::Back => "go back to the previous folder".to_string(),
            Jump::To(d) => format!("go to {}", d.text),
            Jump::Ranked => format!("go to the folder zoxide finds for {}", q(&words.join(" "))),
        }
    };
    Some(op(Category::Navigate, &phrase, &phrase))
}

/// Where `z` goes, as the function of `zoxide init` (0.9.7) decides: no words, home;
/// `-`, back (`$OLDPWD`); one word naming a folder (`-d`), or `-- DIR`, there; else the
/// folder `zoxide query` ranks highest for the words. A folder is only certain for paths
/// that exist wherever the shell is (`..`, `/`, `~`): others may be keywords.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Jump<'a> {
    Home,
    Back,
    To(&'a Word),
    Ranked,
}

pub(crate) fn z_jump(args: &[Word]) -> Jump<'_> {
    match args {
        [] => Jump::Home,
        [w] if !w.dynamic && w.text == "-" => Jump::Back,
        [w] if !w.dynamic && always_a_folder(&w.text) => Jump::To(w),
        // `cd -- -` goes back too: not as a path.
        [dd, w]
            if !dd.dynamic
                && dd.text == "--"
                && !w.dynamic
                && !matches!(w.text.as_str(), "" | "-") =>
        {
            Jump::To(w)
        }
        _ => Jump::Ranked,
    }
}

/// `..`, `.`, `/`, `../..`, `~`, `~/..`: folders wherever the shell is.
fn always_a_folder(path: &str) -> bool {
    let rest = match path.strip_prefix('~') {
        Some(r) if r.is_empty() || r.starts_with('/') => r,
        Some(_) => return false,
        None => path,
    };
    !path.is_empty() && rest.split('/').all(|s| matches!(s, "" | "." | ".."))
}

/// The names `zoxide init` defines for `z` and `zi` with `--cmd NAME` (`NAME`,
/// `NAMEi`); `None` for any other command, `--no-cmd` or a name not known as written.
pub(crate) fn zoxide_cmd(args: &[Word]) -> Option<String> {
    let (first, rest) = args.split_first()?;
    if first.dynamic || first.text != "init" {
        return None;
    }
    let a = clap(rest, ZOXIDE_INIT)?;
    if a.special("zoxide init").is_some() || a.has(&["--no-cmd"]) {
        return None;
    }
    a.value("--cmd")
        .filter(|w| !w.dynamic && !w.text.is_empty())
        .map(|w| w.text.clone())
}

// ------------------------------------------------------------------ trash

/// Options of `trash-put` (trash-cli 0.26.9, argparse; abbreviations are left out).
const TRASH_PUT: &str = "-d|--directory -f|--force -i|--interactive -r|-R|--recursive \
    --trash-dir= -v|--verbose -h|--help --version --print-completion=";

/// The switches every `trash` reads alike (trash-cli, trashy, macOS, npm): `rm`-style
/// switches that change nothing about what is moved.
const TRASH: &str = "-d|--directory -f|--force -i|--interactive -r|-R|--recursive \
    -v|--verbose";

/// trashy's subcommands: for the other `trash` tools they are files.
const TRASHY: &[&str] = &[
    "list",
    "put",
    "empty",
    "restore",
    "completions",
    "manpage",
    "help",
];

pub(super) fn trash(cx: &Cx) -> Option<Operation> {
    let put = cx.name == "trash-put";
    let a = clap(cx.args, if put { TRASH_PUT } else { TRASH })?;
    if put {
        if let Some(o) = a.special("trash-put") {
            return Some(o);
        }
        if let Some(sh) = a.value("--print-completion") {
            return Some(
                op(
                    Category::Print,
                    &format!("print the {} completion script of `trash-put`", sh.text),
                    "print",
                )
                .outputs(vec![Target::Stdout]),
            );
        }
    } else if a
        .operands
        .first()
        .is_some_and(|w| w.dynamic || has_placeholder(cx, w) || TRASHY.contains(&w.text.as_str()))
    {
        return None;
    }
    if a.operands.is_empty() && !cx.io.args_from_stdin {
        return None;
    }
    let dir = a.value("--trash-dir");
    Some(to_trash(cx, &a, dir))
}

/// "move x to the trash": the operands (or what `xargs` appends) as deleted.
fn to_trash(cx: &Cx, a: &Parsed, dir: Option<&Word>) -> Operation {
    let files = cx.files_phrase(&a.operands).unwrap_or_default();
    let into = dir
        .map(|d| format!(" in {}", cx.show(d)))
        .unwrap_or_default();
    op(
        Category::Delete,
        &format!("move {files} to the trash{into}"),
        &format!("trash {files}"),
    )
    .outputs(cx.deleted_targets(&a.operands))
}

// ------------------------------------------------------------------ rip

/// The options of rip (rm-improved 0.13.1) and rip2 0.9.7 that both read alike. `-u`
/// takes any number of files (rip 0.13 one, and leaves the rest alone: only restored).
const RIP: &str = "-d|--decompose -i|--inspect -s|--seance -u|--unbury=% --graveyard= \
    -h|--help -V|--version";

pub(super) fn rip(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, RIP)?;
    if let Some(o) = a.special("rip") {
        return Some(o);
    }
    // rip2's subcommands are files for rip.
    if a.operands.first().is_some_and(|w| {
        w.dynamic
            || has_placeholder(cx, w)
            || matches!(w.text.as_str(), "completions" | "graveyard" | "help")
    }) {
        return None;
    }
    // Appended words would be files to restore, or no files at all.
    if cx.io.args_from_stdin && a.has(&["--decompose", "--unbury", "--seance"]) {
        return None;
    }
    let graveyard = a.value("--graveyard");
    let trash = match graveyard {
        Some(g) => format!("the trash of `rip` in {}", cx.show(g)),
        None => "the trash of `rip`".to_string(),
    };
    if a.has(&["--decompose"]) {
        if !a.operands.is_empty() || a.has(&["--unbury", "--seance"]) {
            return None;
        }
        return Some(
            op(
                Category::Delete,
                &format!("permanently delete everything in {trash}"),
                "empty trash",
            )
            .outputs(graveyard.iter().map(|g| cx.target(g)).collect()),
        );
    }
    let here = cx.here();
    if a.has(&["--unbury"]) {
        let files: Vec<&Word> = a.values("--unbury");
        let phrase = if a.has(&["--seance"]) {
            format!("restore the files moved to {trash} from {here}")
        } else if files.is_empty() {
            format!("restore the last file moved to {trash}")
        } else {
            format!(
                "restore {} from {trash}",
                list(files.iter().map(|w| cx.show(w)).collect())
            )
        };
        return Some(op(Category::Write, &phrase, "restore"));
    }
    if a.has(&["--seance"]) {
        if !a.operands.is_empty() {
            return None;
        }
        return Some(
            op(
                Category::Find,
                &format!("list the files moved to {trash} from {here}"),
                "list trash",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.operands.is_empty() && !cx.io.args_from_stdin {
        return None;
    }
    Some(to_trash(cx, &a, graveyard))
}

// ------------------------------------------------------------------ ouch

/// ouch's options for every subcommand (they may stand before it).
const OUCH: &str = "-y|--yes -n|--no -A|--accessible -H|--hidden -q|--quiet -g|--gitignore \
    -f|--format= -p|--password= -c|--threads= -h|--help -V|--version";
const OUCH_COMPRESS: &str = "-y|--yes -n|--no -A|--accessible -H|--hidden -q|--quiet \
    -g|--gitignore -f|--format= -p|--password= -c|--threads= -h|--help -l|--level= --fast \
    --slow -S|--follow-symlinks";
const OUCH_DECOMPRESS: &str = "-y|--yes -n|--no -A|--accessible -H|--hidden -q|--quiet \
    -g|--gitignore -f|--format= -p|--password= -c|--threads= -h|--help -d|--dir= --here \
    -r|--remove";
const OUCH_LIST: &str = "-y|--yes -n|--no -A|--accessible -H|--hidden -q|--quiet \
    -g|--gitignore -f|--format= -p|--password= -c|--threads= -h|--help -t|--tree";

pub(super) fn ouch(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let at = first_operand(cx.args, OUCH)?;
    let Some(sub) = cx.args.get(at) else {
        // Options only: the help or the version.
        return clap(cx.args, OUCH)?.special("ouch");
    };
    if sub.dynamic {
        return None;
    }
    let (name, table) = match sub.text.as_str() {
        "compress" | "c" => ("compress", OUCH_COMPRESS),
        "decompress" | "d" => ("decompress", OUCH_DECOMPRESS),
        "list" | "l" | "ls" => ("list", OUCH_LIST),
        _ => return None,
    };
    let mut words = cx.args[..at].to_vec();
    words.extend_from_slice(&cx.args[at + 1..]);
    let a = clap(&words, table)?;
    if let Some(o) = a.special(&format!("ouch {name}")) {
        return Some(o);
    }
    let shown = |w: &Word| {
        if w.text == "-" && !w.dynamic {
            "the input".to_string()
        } else {
            cx.show(w)
        }
    };
    let input = |w: &Word| {
        if w.text == "-" && !w.dynamic {
            cx.stdin_target()
        } else {
            cx.target(w)
        }
    };
    match name {
        "compress" => {
            let (output, files) = a.operands.split_last()?;
            // The output is the last word: one the shell may split would move it.
            if files.is_empty() || may_split(output) {
                return None;
            }
            Some(
                op(
                    Category::Archive,
                    &format!(
                        "pack {} into {}",
                        list(files.iter().map(|w| cx.show(w)).collect()),
                        cx.show(output)
                    ),
                    &format!("pack {}", cx.show(output)),
                )
                .inputs(cx.targets(files))
                .outputs(vec![cx.target(output)]),
            )
        }
        "decompress" => {
            if a.operands.is_empty() {
                return None;
            }
            let archives = list(a.operands.iter().map(|w| shown(w)).collect());
            let dir = a.value("--dir");
            let into = match dir {
                Some(d) => cx.show(d),
                None => cx.here(),
            };
            let folder = match dir {
                Some(d) => cx.target(d),
                None => cx.target(&here_word(cx)),
            };
            let inputs: Vec<Target> = a.operands.iter().map(|w| input(w)).collect();
            if a.has(&["--remove"]) {
                let deleted: Vec<&Word> = a
                    .operands
                    .iter()
                    .copied()
                    .filter(|w| !(w.text == "-" && !w.dynamic))
                    .collect();
                return Some(
                    op(
                        Category::Delete,
                        &format!(
                            "unpack {archives} into {into}, then delete {}",
                            list(deleted.iter().map(|w| cx.show(w)).collect())
                        ),
                        &format!("unpack {archives}"),
                    )
                    .inputs(inputs)
                    .outputs(cx.targets(&deleted)),
                );
            }
            Some(
                op(
                    Category::Archive,
                    &format!("unpack {archives} into {into}"),
                    &format!("unpack {archives}"),
                )
                .inputs(inputs)
                .outputs(vec![folder]),
            )
        }
        _ => {
            if a.operands.is_empty() {
                return None;
            }
            let archives = list(a.operands.iter().map(|w| shown(w)).collect());
            Some(
                op(
                    Category::Archive,
                    &format!("list the contents of {archives}"),
                    &format!("list {archives}"),
                )
                .inputs(a.operands.iter().map(|w| input(w)).collect())
                .outputs(vec![Target::Stdout]),
            )
        }
    }
}
