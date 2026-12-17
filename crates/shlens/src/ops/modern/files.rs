//! Finding and listing files: `fd` (Debian: `fdfind`), described like `find`.
//!
//! The table follows fd 10.5.2 (`fd --help`, and the hidden aliases found in the binary),
//! checked against it with a probe that runs every option as `fd OPT=v --zzprobe` (clap
//! fails while reading the arguments, before fd does anything).

use super::super::may_split;
use super::super::{Cx, OpExt, Stdin, list, op, q};
use super::{Parsed, clap, has_placeholder};
use crate::ir::{Category, Details, Operation, Target, Word};
use crate::path;

// ------------------------------------------------------------------ fd

/// The options of fd 10.5.2. Left out: `--gen-completions` (hidden).
const FD: &str = "-H|--hidden --no-hidden -I|--no-ignore --ignore --no-ignore-vcs --ignore-vcs \
    --no-require-git --require-git --no-ignore-parent --ignore-parent -u|--unrestricted \
    -s|--case-sensitive -i|--ignore-case -g|--glob --regex -F|--fixed-strings|--literal --exact \
    --and= -a|--absolute-path --relative-path -l|--list-details -L|--follow --no-follow \
    -p|--full-path -0|--print0 -d|--max-depth= --min-depth= --exact-depth= -E|--exclude= --prune \
    -t|--type= -e|--extension= -S|--size= \
    --changed-within|--change-newer-than|--newer|--changed-after= \
    --changed-before|--change-older-than|--older= -o|--owner= --format= -x|--exec=; \
    -X|--exec-batch=; --batch-size= --ignore-file= -c|--color= --hyperlink|--hyper=? \
    --ignore-contain= -j|--threads= --max-results= -1 -q|--quiet|--has-results --show-errors \
    -C|--base-directory= --path-separator= --search-path= --strip-cwd-prefix=? \
    --one-file-system|--mount|--xdev --max-buffer-time= -h|--help -V|--version";

pub(super) fn fd(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, FD)?;
    if let Some(o) = a.special("fd") {
        return Some(o);
    }
    let mut operands = a.operands.clone();
    let search_paths = a.values("--search-path");
    // Words appended by xargs would be the pattern, paths next to `--search-path`, or
    // arguments of a command `-x` / `-X` runs up to the end.
    if cx.io.args_from_stdin
        && (operands.is_empty() || !search_paths.is_empty() || a.has(&["--exec", "--exec-batch"]))
    {
        return None;
    }
    let pattern = if operands.is_empty() {
        None
    } else {
        let p = operands.remove(0);
        if may_split(p) || has_placeholder(cx, p) {
            return None;
        }
        Some(p)
    };
    if !search_paths.is_empty() && !operands.is_empty() {
        return None;
    }
    let paths: Vec<&Word> = if search_paths.is_empty() {
        operands
    } else {
        search_paths
    };
    let base = a.value("--base-directory");
    let named = fd_named(&a, pattern)?;
    let under = if paths.is_empty() && cx.io.args_from_stdin {
        if base.is_some() {
            return None;
        }
        cx.files_phrase(&[])?
    } else if paths.is_empty() {
        base.map_or_else(|| cx.here(), |b| b.text.clone())
    } else {
        list(
            paths
                .iter()
                .map(|w| match base {
                    Some(b) => path::join(Some(&b.text), &w.text),
                    None => cx.show(w),
                })
                .collect(),
        )
    };
    let notes = fd_notes(&a);
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let mut inputs: Vec<Target> = a
        .values("--ignore-file")
        .iter()
        .map(|w| cx.target(w))
        .collect();
    let here = super::super::search::here_word(cx);
    if paths.is_empty() && cx.io.args_from_stdin {
        inputs.push(Target::Stdin);
    }
    let roots: Vec<&Word> = if !paths.is_empty() {
        paths
    } else if cx.io.args_from_stdin {
        Vec::new()
    } else {
        vec![&here]
    };
    for w in roots {
        inputs.push(match base {
            Some(b) => Target::Path {
                path: w.text.clone(),
                resolved: path::join(Some(&path::join(cx.cmd.cwd.as_deref(), &b.text)), &w.text),
                glob: w.may_split(),
                dynamic: w.dynamic || b.dynamic,
            },
            None => cx.target(w),
        });
    }
    let details = Details::Find {
        names: named.names.clone(),
        file_type: named.file_type.clone(),
    };
    let execs: Vec<(&'static str, &Word)> = a
        .flags
        .iter()
        .filter_map(|(f, v)| match (*f, v) {
            ("--exec" | "--exec-batch", Some(v)) => Some((*f, v)),
            _ => None,
        })
        .collect();
    // With the commands as steps of their own (see [`fd_runs`]) it reads as `find -exec`.
    if !execs.is_empty() && cx.cmd.inner.is_none() {
        // fd refuses `-x` together with `-X`.
        let batch = execs[0].0 == "--exec-batch";
        if execs.iter().any(|(f, _)| (*f == "--exec-batch") != batch) {
            return None;
        }
        let commands = execs
            .iter()
            .map(|(_, v)| q(&v.text))
            .collect::<Vec<_>>()
            .join(", then ");
        let each = if batch { "all of them" } else { "each" };
        return Some(
            op(
                Category::RunCode,
                &format!(
                    "find {} under {under}{notes} and run {commands} on {each}",
                    named.phrase
                ),
                &format!("run {} on found files", q(&execs[0].1.text)),
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout])
            .details(details),
        );
    }
    let (phrase, short) = if a.has(&["--quiet"]) {
        (
            format!(
                "check whether there are {} under {under}{notes}",
                named.phrase
            ),
            format!("check for {}", named.phrase),
        )
    } else {
        (
            format!("find {} under {under}{notes}", named.phrase),
            format!("find {}", named.phrase),
        )
    };
    Some(
        op(Category::Find, &phrase, &short)
            .inputs(inputs)
            .outputs(vec![Target::Stdout])
            .details(details),
    )
}

/// The commands `fd -x` / `-X` run, word by word, as the handler reads the command:
/// `None` when it doesn't, or when a command is not known as written (a program only
/// known at runtime, a word the shell may split, the placeholders that name parts of a
/// path: `{/}`, `{//}`, `{.}`, `{/.}`, `{{`, `}}`). A command without `{}` gets the path
/// at its end, as fd adds it.
pub(crate) struct FdRuns {
    pub commands: Vec<Vec<Word>>,
    /// `-C`: fd searches and runs there.
    pub base: Option<Word>,
}

pub(crate) fn fd_runs(args: &[Word]) -> Option<FdRuns> {
    let a = clap(args, FD)?;
    if a.special("fd").is_some() || a.runs.is_empty() {
        return None;
    }
    let mut operands = a.operands.clone();
    let search_paths = a.values("--search-path");
    let pattern = if operands.is_empty() {
        None
    } else {
        Some(operands.remove(0))
    };
    if pattern.is_some_and(may_split) || !search_paths.is_empty() && !operands.is_empty() {
        return None;
    }
    fd_named(&a, pattern)?;
    // fd refuses `-x` with `-X`.
    let batch = a.runs[0].0 == "--exec-batch";
    if a.runs.iter().any(|(f, _)| (*f == "--exec-batch") != batch) {
        return None;
    }
    let mut commands = Vec::new();
    for (_, range) in &a.runs {
        let mut words = args.get(range.clone())?.to_vec();
        let program = words.first()?;
        // A value only known at runtime may hold a placeholder (fd then adds no path) or
        // the `;` that ends the command; `{}` as the program runs the found file.
        if words.iter().any(|w| w.dynamic || may_split(w)) || program.text.contains('{') {
            return None;
        }
        const PARTS: &[&str] = &["{/}", "{//}", "{.}", "{/.}", "{{", "}}"];
        if words
            .iter()
            .any(|w| PARTS.iter().any(|p| w.text.contains(p)))
        {
            return None;
        }
        if !words.iter().any(|w| w.text.contains("{}")) {
            let last = words.last()?.span;
            words.push(Word {
                text: "{}".into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: crate::ir::Span {
                    start: last.end,
                    end: last.end,
                },
            });
        }
        commands.push(words);
    }
    Some(FdRuns {
        commands,
        base: a.value("--base-directory").cloned(),
    })
}

/// What the `{}` of `fd -x` stands for: the entries fd finds under each folder it
/// searches (with `-C`, relative to that folder), as [`Matching`] targets.
pub(crate) fn fd_each(cx: &Cx) -> Vec<Target> {
    let Some(a) = clap(cx.args, FD) else {
        return vec![Target::Stdin];
    };
    let mut operands = a.operands.clone();
    let search_paths = a.values("--search-path");
    let pattern = if operands.is_empty() {
        None
    } else {
        Some(operands.remove(0))
    };
    let Some(named) = fd_named(&a, pattern) else {
        return vec![Target::Stdin];
    };
    let base = a.value("--base-directory");
    let here = super::super::search::here_word(cx);
    let roots: Vec<&Word> = match (search_paths.is_empty(), operands.is_empty()) {
        (false, _) => search_paths,
        (true, false) => operands,
        (true, true) => vec![&here],
    };
    let depth_one = a.value("--max-depth").is_some_and(|d| d.text == "1")
        || a.value("--exact-depth").is_some_and(|d| d.text == "1");
    roots
        .into_iter()
        .map(|w| {
            let dir = match base {
                Some(b) => path::join(Some(&path::join(cx.cmd.cwd.as_deref(), &b.text)), &w.text),
                None => path::join(cx.cmd.cwd.as_deref(), &w.text),
            };
            Target::Matching(crate::ir::Matching {
                path: w.text.clone(),
                resolved: dir,
                dynamic: w.dynamic || base.is_some_and(|b| b.dynamic),
                patterns: named.names.clone(),
                file_type: named.file_type.clone(),
                recursive: !depth_one,
                conditions: fd_notes(&a),
            })
        })
        .collect()
}

/// What fd looks for: "`.rs` files matching `test`", with the names and the type for
/// [`Details::Find`].
struct Named {
    phrase: String,
    names: Vec<String>,
    file_type: Option<String>,
}

fn fd_named(a: &Parsed, pattern: Option<&Word>) -> Option<Named> {
    let glob = a.last_on(&["--glob"], &["--regex"]);
    let fixed = a.has(&["--fixed-strings"]);
    let exact = a.has(&["--exact"]);
    // fd refuses these together.
    if (glob && (fixed || exact)) || (fixed && exact) {
        return None;
    }
    let mut types: Vec<&str> = Vec::new();
    for t in a.values("--type") {
        if t.dynamic {
            return None;
        }
        let kind = match t.text.as_str() {
            "f" | "file" => "file",
            "d" | "dir" | "directory" => "dir",
            "l" | "symlink" => "link",
            "x" | "executable" => "executable",
            "e" | "empty" => "empty",
            "s" | "socket" => "socket",
            "p" | "pipe" => "pipe",
            "b" | "block-device" => "block",
            "c" | "char-device" => "char",
            _ => return None,
        };
        if !types.contains(&kind) {
            types.push(kind);
        }
    }
    let empty = types.contains(&"empty");
    let kinds: Vec<&str> = types.iter().copied().filter(|t| *t != "empty").collect();
    let mut nouns: Vec<String> = kinds
        .iter()
        .map(|k| {
            match *k {
                "file" => "files",
                "dir" => "folders",
                "link" => "links",
                "executable" => "executable files",
                "socket" => "sockets",
                "pipe" => "named pipes",
                "block" => "block devices",
                _ => "character devices",
            }
            .to_string()
        })
        .collect();
    if empty {
        if nouns.is_empty() {
            nouns.push("empty files and folders".into());
        } else {
            nouns = nouns.into_iter().map(|n| format!("empty {n}")).collect();
        }
    }
    let file_type = match kinds.as_slice() {
        ["file"] => Some("file".to_string()),
        ["dir"] => Some("dir".to_string()),
        ["link"] => Some("link".to_string()),
        _ => None,
    };
    let noun = if nouns.is_empty() {
        "files".to_string()
    } else {
        list(nouns)
    };
    let exts: Vec<String> = a
        .values("--extension")
        .iter()
        .map(|e| format!(".{}", e.text.strip_prefix('.').unwrap_or(&e.text)))
        .collect();
    let mut names: Vec<String> = Vec::new();
    let mut patterns: Vec<&Word> = pattern.into_iter().collect();
    patterns.extend(a.values("--and"));
    // An empty pattern, and `.` as a regex, match every name.
    patterns.retain(|p| p.dynamic || !(p.text.is_empty() || (p.text == "." && !fixed && !exact)));
    let full = a.has(&["--full-path"]);
    let shown = list(patterns.iter().map(|p| q(&p.text)).collect());
    let mut prefix: Vec<String> = Vec::new();
    let mut clause = String::new();
    if !exts.is_empty() {
        prefix.push(list(exts.iter().map(|e| q(e)).collect()));
        names.extend(exts.iter().map(|e| format!("*{e}")));
    }
    if !patterns.is_empty() {
        names.extend(patterns.iter().map(|p| p.text.clone()));
        let what = if full { "full path" } else { "name" };
        clause = if glob && !full && exts.is_empty() && patterns.len() == 1 {
            prefix.push(shown);
            String::new()
        } else if glob || (!fixed && !exact) {
            if full {
                format!(" whose {what} matches {shown}")
            } else {
                format!(" matching {shown}")
            }
        } else if fixed {
            format!(" whose {what} contains {shown}")
        } else if full {
            format!(" whose {what} is {shown}")
        } else {
            format!(" named {shown}")
        };
    }
    let mut phrase = prefix;
    phrase.push(noun);
    Some(Named {
        phrase: format!("{}{clause}", phrase.join(" ")),
        names,
        file_type,
    })
}

/// The conditions of an fd search besides names and types, as phrases.
fn fd_notes(a: &Parsed) -> Vec<String> {
    let mut notes = Vec::new();
    // `-u`: `--no-ignore --hidden`.
    let (mut hidden, mut ignored) = (false, false);
    for (f, _) in &a.flags {
        match *f {
            "--hidden" => hidden = true,
            "--no-hidden" => hidden = false,
            "--no-ignore" => ignored = true,
            "--ignore" => ignored = false,
            "--unrestricted" => (hidden, ignored) = (true, true),
            _ => {}
        }
    }
    match (hidden, ignored) {
        (true, true) => notes.push("including hidden and ignored files".into()),
        (true, false) => notes.push("including hidden files".into()),
        (false, true) => notes.push("including ignored files".into()),
        (false, false) => {}
    }
    if !ignored && a.last_on(&["--no-ignore-vcs"], &["--ignore-vcs"]) {
        notes.push("including git-ignored files".into());
    }
    if a.last_on(&["--ignore-case"], &["--case-sensitive"]) {
        notes.push("ignoring case".into());
    }
    if a.last_on(&["--follow"], &["--no-follow"]) {
        notes.push("following symlinks".into());
    }
    if let Some(d) = a.value("--exact-depth") {
        notes.push(format!("exactly {} levels deep", d.text));
    } else {
        if let Some(d) = a.value("--min-depth") {
            notes.push(format!("at least {} levels deep", d.text));
        }
        if let Some(d) = a.value("--max-depth") {
            notes.push(format!("at most {} levels deep", d.text));
        }
    }
    let skipped = a.values("--exclude");
    if !skipped.is_empty() {
        notes.push(format!(
            "skipping {}",
            list(skipped.iter().map(|w| q(&w.text)).collect())
        ));
    }
    for w in a.values("--ignore-contain") {
        notes.push(format!("skipping folders containing {}", q(&w.text)));
    }
    for (f, v) in &a.flags {
        let Some(v) = v else { continue };
        match *f {
            "--size" => notes.push(format!("size {}", v.text)),
            "--changed-within" => notes.push(format!("changed within {}", q(&v.text))),
            "--changed-before" => notes.push(format!("changed before {}", q(&v.text))),
            "--owner" => notes.push(format!("owned by {}", q(&v.text))),
            _ => {}
        }
    }
    if a.has(&["-1"]) {
        notes.push("only the first one".into());
    } else if let Some(n) = a.value("--max-results") {
        notes.push(format!("only the first {}", n.text));
    }
    if a.has(&["--list-details"]) {
        notes.push("with details".into());
    }
    notes
}

// ------------------------------------------------------------------ eza, exa, lsd

/// The options of eza 0.23.5 (all of `eza --help`, which is complete: the probe of the
/// binary's strings found no hidden ones). `-h` is the header row; the help is `-?`, the
/// version `-v`. Left out: `--color-scale` (any number of values).
const EZA: &str = "--stdin -?|--help -v|--version -1|--oneline -l|--long -G|--grid -x|--across \
    -R|--recurse -T|--tree -L|--level= --code=? --follow-symlinks -w|--width= -F|--classify=* \
    -X|--dereference --absolute=* --color|--colour=* --color-scale-mode= --icons=* \
    --hyperlink=* --no-quotes --short-nix -a|--all -A|--almost-all -d|--treat-dirs-as-files \
    -D|--only-dirs -f|--only-files --show-symlinks --no-symlinks -I|--ignore-glob= --git-ignore \
    --group-directories-first --group-directories-last -s|--sort= -r|--reverse -h|--header \
    -i|--inode --loc=? -o|--octal-permissions -H|--links -b|--binary -B|--bytes --total-size \
    -S|--blocksize -g|--group --smart-group -n|--numeric -t|--time= -m|--modified -u|--accessed \
    --changed -U|--created --time-style= -O|--flags -Z|--context --git --git-repos \
    --git-repos-no-status -M|--mounts -@|--extended --no-permissions --no-filesize --no-user \
    --no-time --no-git";

/// The options of exa 0.10.1 (`exa --help`, checked against the binary): its own parser,
/// read like clap's (clusters, `-L2`, `-L=2`, options after operands, `--`).
const EXA: &str = "-?|--help -v|--version -1|--oneline -l|--long -G|--grid -x|--across \
    -R|--recurse -T|--tree -F|--classify --color|--colour= --color-scale|--colour-scale --icons \
    --no-icons -a|--all -d|--list-dirs -L|--level= -r|--reverse -s|--sort= \
    --group-directories-first -D|--only-dirs -I|--ignore-glob= --git-ignore -b|--binary \
    -B|--bytes -g|--group -h|--header -H|--links -i|--inode -m|--modified -n|--numeric \
    -S|--blocks -t|--time= -u|--accessed -U|--created --changed --time-style= --no-permissions \
    --octal-permissions --no-filesize --no-user --no-time --git -@|--extended";

/// The options of lsd 1.2.0 (`lsd --help`, and the hidden `--system-protected`). `-h` is
/// human-readable sizes; the help is `--help` only.
const LSD: &str = "-a|--all -A|--almost-all --color= --icon= --icon-theme= -F|--classify \
    -l|--long --ignore-config --config-file= -1|--oneline -R|--recursive -h|--human-readable \
    --tree --depth= -d|--directory-only --permission= --size= --total-size --date= \
    -t|--timesort -S|--sizesort -X|--extensionsort -G|--gitsort -v|--versionsort --sort= \
    -U|--no-sort -r|--reverse --group-dirs= --group-directories-first --blocks= --classic \
    --no-symlink -I|--ignore-glob= -i|--inode -g|--git -L|--dereference -Z|--context \
    --hyperlink= --header --truncate-owner-after= --truncate-owner-marker= -N|--literal \
    --system-protected --help -V|--version";

/// What an `ls`-like listing shows.
#[derive(Default)]
struct Listing {
    details: bool,
    hidden: bool,
    recursive: bool,
    tree: bool,
    depth: Option<String>,
    /// `-d`: the entries themselves, not what is inside.
    entries: bool,
    notes: Vec<String>,
}

/// The values clap accepts for eza's options with an optional value: the next word is
/// one of them or the command fails.
fn eza_values_ok(a: &Parsed) -> bool {
    a.flags.iter().all(|(f, v)| {
        let Some(v) = v else { return true };
        let allowed: &[&str] = match *f {
            "--classify" | "--color" | "--icons" | "--hyperlink" => &["always", "auto", "never"],
            "--absolute" => &["on", "off", "follow"],
            "--code" | "--loc" => &["lines", "percent", "both"],
            _ => return true,
        };
        !v.dynamic && allowed.contains(&v.text.as_str())
    })
}

pub(super) fn eza(cx: &Cx) -> Option<Operation> {
    let exa = cx.name == "exa";
    let a = clap(cx.args, if exa { EXA } else { EZA })?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    if !exa && !eza_values_ok(&a) {
        return None;
    }
    let mut l = Listing {
        details: a.has(&["--long"]),
        hidden: a.has(&["--all", "--almost-all"]),
        recursive: a.has(&["--recurse"]),
        tree: a.has(&["--tree"]),
        depth: a.value("--level").map(|w| w.text.clone()),
        entries: a.has(&["--treat-dirs-as-files", "--list-dirs"]),
        ..Listing::default()
    };
    if a.has(&["--only-dirs"]) {
        l.notes.push("only folders".into());
    }
    if a.has(&["--only-files"]) {
        l.notes.push("only files".into());
    }
    if let Some(s) = a.value("--sort") {
        l.notes.push(format!("sorted by {}", q(&s.text)));
    }
    if a.has(&["--reverse"]) {
        l.notes.push("reversed".into());
    }
    let skipped = a.values("--ignore-glob");
    if !skipped.is_empty() {
        l.notes.push(format!(
            "skipping {}",
            list(skipped.iter().map(|w| q(&w.text)).collect())
        ));
    }
    if a.has(&["--git-ignore"]) {
        l.notes.push("skipping git-ignored files".into());
    }
    let stdin = a.has(&["--stdin"]);
    if stdin && (!a.operands.is_empty() || cx.io.args_from_stdin) {
        return None;
    }
    if a.has(&["--code"]) {
        if stdin {
            return None;
        }
        let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
        return Some(
            op(
                Category::Transform,
                &format!("count the lines of code in {what}"),
                "count lines of code",
            )
            .inputs(super::files_or_here(cx, &a.operands))
            .outputs(vec![Target::Stdout]),
        );
    }
    if stdin {
        let mut o = listing(&l, "the files named in the input".into());
        o.inputs = vec![cx.stdin_target()];
        return Some(o);
    }
    let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
    Some(listing(&l, what).inputs(listed(cx, &a.operands)))
}

pub(super) fn lsd(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, LSD)?;
    if let Some(o) = a.special("lsd") {
        return Some(o);
    }
    let mut l = Listing {
        details: a.has(&["--long"]),
        hidden: a.has(&["--all", "--almost-all"]),
        recursive: a.has(&["--recursive"]),
        tree: a.has(&["--tree"]),
        depth: a.value("--depth").map(|w| w.text.clone()),
        entries: a.has(&["--directory-only"]),
        ..Listing::default()
    };
    // The last sort option counts.
    if let Some(note) = a.flags.iter().rev().find_map(|(f, v)| match (*f, v) {
        ("--timesort", _) => Some("newest first".to_string()),
        ("--sizesort", _) => Some("largest first".to_string()),
        ("--sort", Some(s)) => Some(format!("sorted by {}", q(&s.text))),
        _ => None,
    }) {
        l.notes.push(note);
    }
    if a.has(&["--reverse"]) {
        l.notes.push("reversed".into());
    }
    let skipped = a.values("--ignore-glob");
    if !skipped.is_empty() {
        l.notes.push(format!(
            "skipping {}",
            list(skipped.iter().map(|w| q(&w.text)).collect())
        ));
    }
    let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
    let mut inputs: Vec<Target> = a
        .values("--config-file")
        .iter()
        .map(|w| cx.target(w))
        .collect();
    inputs.extend(listed(cx, &a.operands));
    Some(listing(&l, what).inputs(inputs))
}

/// What a listing reads: the operands (none: no input, as for `ls`), or the paths `xargs`
/// appends.
fn listed(cx: &Cx, operands: &[&Word]) -> Vec<Target> {
    if operands.is_empty() && cx.io.args_from_stdin {
        vec![Target::Stdin]
    } else {
        cx.targets(operands)
    }
}

/// "list src (with details, including hidden files)", "show the folder tree of src (2
/// levels deep)", "show the entry for src".
fn listing(l: &Listing, what: String) -> Operation {
    if l.tree {
        let depth = l
            .depth
            .as_ref()
            .map(|d| format!(" ({d} levels deep)"))
            .unwrap_or_default();
        return op(
            Category::Find,
            &format!("show the folder tree of {what}{depth}"),
            "show tree",
        )
        .outputs(vec![Target::Stdout]);
    }
    if l.entries {
        return op(
            Category::Find,
            &format!("show the entry for {what}"),
            "list",
        )
        .outputs(vec![Target::Stdout]);
    }
    let mut notes: Vec<String> = Vec::new();
    if l.details {
        notes.push("with details".into());
    }
    if l.hidden {
        notes.push("including hidden files".into());
    }
    if l.recursive {
        notes.push(match &l.depth {
            Some(d) => format!("recursively, at most {d} levels deep"),
            None => "recursively".into(),
        });
    }
    notes.extend(l.notes.iter().cloned());
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    op(
        Category::Find,
        &format!("list {what}{notes}"),
        &format!("list {what}"),
    )
    .outputs(vec![Target::Stdout])
}

// ------------------------------------------------------------------ bat

/// The options of bat 0.27 (`bat --help`, and the hidden ones the probe found:
/// `--no-paging` (`-P`), `--no-config`, `--no-custom-assets`, `--config-file`,
/// `--config-dir`, `--cache-dir`, `--generate-config-file`, `--diagnostics`,
/// `--show-nonprintable`).
const BAT: &str = "-A|--show-all|--show-nonprintable --nonprintable-notation= --binary= \
    -p|--plain -l|--language= --fallback-syntax|--fallback-language= -H|--highlight-line= \
    --file-name= -d|--diff --diff-context= --tabs= --wrap= -S|--chop-long-lines \
    --terminal-width= -n|--number -b|--number-nonblank --color= --italic-text= --decorations= \
    -f|--force-colorization --paging= -P|--no-paging --pager= -m|--map-syntax= \
    --ignored-suffix= --theme= --theme-light= --theme-dark= --list-themes -s|--squeeze-blank \
    --squeeze-limit= --strip-ansi= --sanitize= --style= -r|--line-range= -L|--list-languages \
    -u|--unbuffered --completion= --diagnostic|--diagnostics -E|--quiet-empty \
    --acknowledgements --set-terminal-title --cache-dir --config-dir --config-file \
    --generate-config-file --no-config --no-custom-assets -h|--help -V|--version";

/// The options of `bat cache`.
const BAT_CACHE: &str =
    "-b|--build -c|--clear --source= --target= --blank --acknowledgements -h|--help";

/// The environment that points bat to a configuration (which can add any option, the
/// pager too) or names the pager.
const BAT_ENV: &[&str] = &[
    "BAT_CONFIG_PATH",
    "BAT_CONFIG_DIR",
    "BAT_OPTS",
    "BAT_PAGER",
    "PAGER",
    "HOME",
    "XDG_CONFIG_HOME",
];

pub(super) fn bat(cx: &Cx) -> Option<Operation> {
    if super::env_set(cx, BAT_ENV) {
        return None;
    }
    // `bat cache …` is the subcommand when no file `cache` is in the current folder;
    // with options of its own it can only be that (bat has none of them).
    if cx
        .args
        .first()
        .is_some_and(|w| w.text == "cache" && !w.dynamic)
    {
        return bat_cache(cx);
    }
    let a = clap(cx.args, BAT)?;
    if let Some(o) = a.special("bat") {
        return Some(o);
    }
    // A first word only known at runtime may be `cache`: `cache --acknowledgements`
    // builds a file.
    if cx
        .args
        .first()
        .is_some_and(|w| w.dynamic || may_split(w) || has_placeholder(cx, w))
        && a.has(&["--acknowledgements"])
    {
        return None;
    }
    let modes: Vec<Operation> = a
        .flags
        .iter()
        .filter_map(|(f, v)| {
            let phrase = match *f {
                "--list-languages" => "list the languages of `bat`".to_string(),
                "--list-themes" => "list the themes of `bat`".to_string(),
                "--diagnostic" => "show diagnostic information of `bat`".to_string(),
                "--acknowledgements" => "show the acknowledgements of `bat`".to_string(),
                "--config-file" => "print the path of the config file of `bat`".to_string(),
                "--config-dir" => "print the config folder of `bat`".to_string(),
                "--cache-dir" => "print the cache folder of `bat`".to_string(),
                "--completion" => format!(
                    "print the {} completion script of `bat`",
                    v.as_ref().filter(|v| !v.dynamic)?.text
                ),
                "--generate-config-file" => {
                    return Some(op(
                        Category::Write,
                        "write a default config file for `bat`",
                        "write config",
                    ));
                }
                _ => return None,
            };
            Some(op(Category::Print, &phrase, "print").outputs(vec![Target::Stdout]))
        })
        .collect();
    let mode_flags = a
        .flags
        .iter()
        .filter(|(f, _)| {
            matches!(
                *f,
                "--list-languages"
                    | "--list-themes"
                    | "--diagnostic"
                    | "--acknowledgements"
                    | "--config-file"
                    | "--config-dir"
                    | "--cache-dir"
                    | "--completion"
                    | "--generate-config-file"
            )
        })
        .count();
    if mode_flags > 1 || mode_flags != modes.len() {
        return None;
    }
    if let Some(mut o) = modes.into_iter().next() {
        // These page their output like a file (checked with a marker pager); the others
        // print it.
        if a.has(&["--list-languages", "--list-themes", "--diagnostic"]) {
            bat_pager(cx, &a, &mut o);
        }
        return Some(o);
    }
    let mut operands = a.operands.clone();
    super::super::dash_files(&mut operands, 0);
    let ranges = a.values("--line-range");
    let diff = a.has(&["--diff"]);
    if diff && !ranges.is_empty() {
        return None;
    }
    let numbers = a.has(&["--number", "--number-nonblank"]);
    let what = match cx.files_phrase(&operands) {
        Some(f) => f,
        None => match &cx.io.stdin {
            Stdin::File(f) => f.text.clone(),
            Stdin::Text(_) => "the given text".into(),
            Stdin::Pipe | Stdin::Terminal => "the input".into(),
        },
    };
    let (mut phrase, short) = if diff {
        (
            format!("show the changed lines of {what}"),
            "show changes".to_string(),
        )
    } else if !ranges.is_empty() {
        let shown: Vec<LineRange> = ranges.iter().map(|r| line_range(r)).collect();
        match shown.as_slice() {
            [LineRange::From(n)] => (
                format!("show {what} from line {n} on"),
                format!("from line {n}"),
            ),
            _ => {
                let lines: Vec<String> = shown.iter().map(LineRange::text).collect();
                (
                    format!("show {} of {what}", list(lines)),
                    "show lines".into(),
                )
            }
        }
    } else if operands.is_empty() && !cx.io.args_from_stdin {
        match &cx.io.stdin {
            Stdin::Text(t) => (
                format!(
                    "print {} of text",
                    super::super::plural(super::super::line_count(&t.text), "line", "lines")
                ),
                "print text".to_string(),
            ),
            Stdin::File(f) => (format!("show {}", f.text), format!("read {}", f.text)),
            _ => ("pass the input through".to_string(), "pass through".into()),
        }
    } else if operands.len() > 1 && cx.io.stdout_to.is_some() {
        (format!("concatenate {what}"), "concatenate".to_string())
    } else if cx.io.piped_out {
        (format!("read {what}"), format!("read {what}"))
    } else {
        (format!("show {what}"), format!("read {what}"))
    };
    if numbers && !diff && ranges.is_empty() && !phrase.starts_with("pass") {
        phrase.push_str(" with line numbers");
    }
    let mut o = op(Category::Read, &phrase, &short);
    bat_pager(cx, &a, &mut o);
    let inputs = if operands.is_empty() && !cx.io.args_from_stdin {
        vec![cx.stdin_target()]
    } else {
        cx.inputs(&operands)
    };
    Some(o.inputs(inputs).outputs(vec![Target::Stdout]))
}

/// A `--pager` that runs: named in the phrase, and the command runs code.
fn bat_pager(cx: &Cx, a: &Parsed, o: &mut Operation) {
    if let Some(p) = a
        .value("--pager")
        .filter(|p| p.dynamic || p.text != "builtin")
        && bat_pages(cx, a)
    {
        o.phrase.push_str(&format!(", paged with {}", q(&p.text)));
        o.category = Category::RunCode;
    }
}

/// Whether bat may start its pager: `--paging=always`, or `auto` (the default) with the
/// output on the terminal. `-P`, `--paging=never` and the second `-p` turn it off; the
/// last of them and `--paging` counts (checked with bat 0.27).
fn bat_pages(cx: &Cx, a: &Parsed) -> bool {
    let mut plain = 0;
    let mut mode = "auto";
    for (f, v) in &a.flags {
        match (*f, v) {
            ("--no-paging", _) => mode = "never",
            ("--plain", _) => {
                plain += 1;
                if plain >= 2 {
                    mode = "never";
                }
            }
            ("--paging", Some(v)) if v.dynamic => mode = "always",
            ("--paging", Some(v)) => {
                mode = match v.text.as_str() {
                    "never" => "never",
                    "always" => "always",
                    _ => "auto",
                }
            }
            _ => {}
        }
    }
    if mode == "never" {
        return false;
    }
    mode == "always" || (!cx.io.piped_out && cx.io.stdout_to.is_none())
}

/// A `-r` range of bat.
enum LineRange {
    /// "lines 30–40", "line 7"; other forms as written.
    Lines(String),
    /// `40:`
    From(String),
}

impl LineRange {
    fn text(&self) -> String {
        match self {
            LineRange::Lines(t) => t.clone(),
            LineRange::From(n) => format!("the lines from {n} on"),
        }
    }
}

fn line_range(w: &Word) -> LineRange {
    let t = w.text.as_str();
    let number = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if !w.dynamic {
        if number(t) {
            return LineRange::Lines(format!("line {t}"));
        }
        if let Some((a, b)) = t.split_once(':') {
            match (a, b) {
                (a, "") if number(a) => return LineRange::From(a.to_string()),
                ("", b) if number(b) => return LineRange::Lines(format!("lines 1–{b}")),
                (a, b) if number(a) && number(b) => {
                    return LineRange::Lines(format!("lines {a}–{b}"));
                }
                _ => {}
            }
        }
    }
    LineRange::Lines(format!("lines {}", q(t)))
}

fn bat_cache(cx: &Cx) -> Option<Operation> {
    let a = clap(&cx.args[1..], BAT_CACHE)?;
    if !a.operands.is_empty() {
        return None;
    }
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op("bat cache"));
    }
    let source = a.value("--source");
    let target = a.value("--target");
    let outputs: Vec<Target> = target.iter().map(|w| cx.target(w)).collect();
    match (a.has(&["--build"]), a.has(&["--clear"])) {
        (true, false) => {
            let from = source
                .map(|w| format!(" from {}", cx.show(w)))
                .unwrap_or_default();
            let into = target
                .map(|w| format!(" into {}", cx.show(w)))
                .unwrap_or_default();
            Some(
                op(
                    Category::Write,
                    &format!("rebuild the syntax and theme cache of `bat`{from}{into}"),
                    "rebuild cache",
                )
                .inputs(source.iter().map(|w| cx.target(w)).collect())
                .outputs(outputs),
            )
        }
        (false, true) => {
            let in_ = target
                .map(|w| format!(" in {}", cx.show(w)))
                .unwrap_or_default();
            Some(
                op(
                    Category::Delete,
                    &format!("clear the syntax and theme cache of `bat`{in_}"),
                    "clear cache",
                )
                .outputs(outputs),
            )
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ dust, dua, duf

/// The options of dust 1.2.8 (`dust --help`, complete by the probe).
const DUST: &str = "-d|--depth= -T|--threads= --config= -n|--number-of-lines= -p|--full-paths \
    -X|--ignore-directory= -I|--ignore-all-in-file= -L|--dereference-links \
    -x|--limit-filesystem -s|--apparent-size -r|--reverse -c|--no-colors -C|--force-colors \
    --dim -b|--no-percent-bars -B|--bars-on-right -z|--min-size= -R|--screen-reader \
    --skip-total -f|--filecount -i|--ignore-hidden -v|--invert-filter= -e|--filter= \
    -t|--file-types -w|--terminal-width= -P|--no-progress --print-errors -D|--only-dir \
    -F|--only-file -o|--output-format= -S|--stack-size= -j|--output-json -M|--mtime= \
    -A|--atime= -y|--ctime= --files0-from= --files-from= --collapse= -m|--filetime= \
    -h|--help -V|--version";

pub(super) fn dust(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, DUST)?;
    if let Some(o) = a.special("dust") {
        return Some(o);
    }
    let mut notes = Vec::new();
    if let Some(d) = a.value("--depth") {
        notes.push(format!("{} levels deep", d.text));
    }
    if let Some(n) = a.value("--number-of-lines") {
        notes.push(format!("the {} largest entries", n.text));
    }
    if a.has(&["--only-file"]) {
        notes.push("only files".into());
    }
    if a.has(&["--only-dir"]) {
        notes.push("only folders".into());
    }
    if a.has(&["--filecount"]) {
        notes.push("counting files".into());
    }
    let skipped: Vec<String> = a
        .values("--ignore-directory")
        .iter()
        .map(|w| cx.show(w))
        .collect();
    if !skipped.is_empty() {
        notes.push(format!("skipping {}", list(skipped)));
    }
    if a.has(&["--ignore-hidden"]) {
        notes.push("skipping hidden files".into());
    }
    for w in a.values("--filter") {
        notes.push(format!("only paths matching {}", q(&w.text)));
    }
    for w in a.values("--invert-filter") {
        notes.push(format!("skipping paths matching {}", q(&w.text)));
    }
    let mut inputs: Vec<Target> = Vec::new();
    for (f, v) in &a.flags {
        if let ("--config" | "--ignore-all-in-file", Some(w)) = (*f, v) {
            inputs.push(cx.target(w));
        }
    }
    let lists: Vec<&Word> = a
        .flags
        .iter()
        .filter(|(f, _)| matches!(*f, "--files-from" | "--files0-from"))
        .filter_map(|(_, v)| v.as_ref())
        .collect();
    let what = if lists.is_empty() {
        inputs.extend(super::files_or_here(cx, &a.operands));
        cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here())
    } else {
        if !a.operands.is_empty() || lists.len() > 1 || cx.io.args_from_stdin {
            return None;
        }
        let l = lists[0];
        if l.text == "-" && !l.dynamic {
            inputs.push(cx.stdin_target());
            "the paths listed in the input".to_string()
        } else {
            inputs.push(cx.target(l));
            format!("the paths listed in {}", cx.show(l))
        }
    };
    Some(disk_usage(&what, &notes, inputs, Vec::new()))
}

/// "show the disk usage of target (2 levels deep)".
fn disk_usage(what: &str, notes: &[String], inputs: Vec<Target>, writes: Vec<Target>) -> Operation {
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let mut outputs = vec![Target::Stdout];
    outputs.extend(writes);
    op(
        Category::Find,
        &format!("show the disk usage of {what}{notes}"),
        "disk usage",
    )
    .inputs(inputs)
    .outputs(outputs)
}

/// The options of dua 3.2.0 for every subcommand (they may stand before it).
const DUA: &str = "--log-file= -t|--threads= -A|--apparent-size -l|--count-hard-links \
    -x|--stay-on-filesystem -i|--ignore-dirs= --ignore-from= -f|--format= -h|--help \
    -V|--version";

/// `dua aggregate` (also without a subcommand: then without `-d`), `interactive`, `clean`.
const DUA_AGGREGATE: &str = "--log-file= -t|--threads= -A|--apparent-size -l|--count-hard-links \
    -x|--stay-on-filesystem -i|--ignore-dirs= --ignore-from= -f|--format= -h|--help \
    --import= --stats --no-sort --no-total -d|--depth=";
const DUA_INTERACTIVE: &str = "--log-file= -t|--threads= -A|--apparent-size \
    -l|--count-hard-links -x|--stay-on-filesystem -i|--ignore-dirs= --ignore-from= \
    -f|--format= -h|--help --export= --compression= --import= -e|--no-entry-check --once=?";
const DUA_CLEAN: &str = "--log-file= -t|--threads= -A|--apparent-size -l|--count-hard-links \
    -x|--stay-on-filesystem -i|--ignore-dirs= --ignore-from= -f|--format= -h|--help \
    -d|--depth= -e|--no-entry-check --once=?";

pub(super) fn dua(cx: &Cx) -> Option<Operation> {
    // Every option can come from the environment (`DUA_LOG_FILE`, …).
    if cx.cmd.env.iter().any(|a| a.name.starts_with("DUA_")) || cx.io.args_from_stdin {
        return None;
    }
    // The subcommand is the first operand; the options before it are dua's own.
    let at = super::first_operand(cx.args, DUA)?;
    // A word only known at runtime, or one the shell may split, may be a subcommand.
    if cx
        .args
        .get(at)
        .is_some_and(|w| w.dynamic || may_split(w) || has_placeholder(cx, w))
    {
        return None;
    }
    let first = cx.args.get(at);
    let sub = first.and_then(|w| match w.text.as_str() {
        "aggregate" | "a" => Some("aggregate"),
        "interactive" | "i" => Some("interactive"),
        "clean" => Some("clean"),
        "diff" | "stacks" | "flamegraph" | "completions" | "config" | "help" => Some("other"),
        _ => None,
    });
    let (table, words): (&'static str, Vec<Word>) = match sub {
        Some("other") => return None,
        Some(s) => {
            let mut words = cx.args[..at].to_vec();
            words.extend_from_slice(&cx.args[at + 1..]);
            let table = match s {
                "aggregate" => DUA_AGGREGATE,
                "interactive" => DUA_INTERACTIVE,
                _ => DUA_CLEAN,
            };
            (table, words)
        }
        None => (DUA, cx.args.to_vec()),
    };
    let a = clap(&words, table)?;
    if let Some(o) = a.special("dua") {
        return Some(o);
    }
    let mut inputs: Vec<Target> = a
        .values("--ignore-from")
        .iter()
        .map(|w| cx.target(w))
        .collect();
    let mut writes: Vec<Target> = Vec::new();
    for (f, v) in &a.flags {
        if let ("--log-file" | "--export", Some(w)) = (*f, v) {
            writes.push(cx.target(w));
        }
    }
    let import = a.value("--import");
    if import.is_some() && !a.operands.is_empty() {
        return None;
    }
    let operands: Vec<&Word> = a.operands.clone();
    let place = cx.files_phrase(&operands).unwrap_or_else(|| cx.here());
    let what = match import {
        Some(i) => {
            inputs.push(cx.target(i));
            format!("recorded in {}", cx.show(i))
        }
        None => {
            inputs.extend(super::files_or_here(cx, &operands));
            format!("of {place}")
        }
    };
    let depth = a
        .value("--depth")
        .map(|d| format!(" ({} levels deep)", d.text))
        .unwrap_or_default();
    match sub {
        None | Some("aggregate") => {
            let mut o = disk_usage("", &[], inputs, writes);
            o.phrase = format!("show the disk usage {what}{depth}");
            Some(o)
        }
        _ => {
            // What it shows can be deleted from the view: the entries of the folders.
            let deletable: Vec<Target> = if import.is_some() {
                Vec::new()
            } else if operands.is_empty() {
                vec![everything_in(cx, &super::super::search::here_word(cx))]
            } else {
                operands.iter().map(|w| everything_in(cx, w)).collect()
            };
            let (phrase, short) = if sub == Some("clean") {
                (
                    format!("find disposable folders under {place}{depth} to delete interactively"),
                    "clean up",
                )
            } else {
                (
                    format!("browse the disk usage {what} interactively (it can delete entries)"),
                    "browse disk usage",
                )
            };
            let mut outputs = deletable;
            outputs.extend(writes);
            Some(
                op(Category::Delete, &phrase, short)
                    .inputs(inputs)
                    .outputs(outputs),
            )
        }
    }
}

/// Everything inside the folder `w` (or `w` itself when it is no folder), as deleted
/// entries: any of them may be deleted.
fn everything_in(cx: &Cx, w: &Word) -> Target {
    match cx.target(w) {
        Target::Path {
            path,
            resolved,
            dynamic,
            ..
        } => Target::Matching(crate::ir::Matching {
            path,
            resolved,
            dynamic,
            patterns: Vec::new(),
            file_type: None,
            recursive: true,
            conditions: Vec::new(),
        }),
        t => t,
    }
}

/// The options of duf 0.9.1 (`duf --help`; Go's flag package).
const DUF: &str = "-all -avail-threshold= -hide= -hide-fs= -hide-mp= -inodes -json -only= \
    -only-fs= -only-mp= -output= -sort= -style= -theme= -usage-threshold= -version -warnings \
    -width=";

pub(super) fn duf(cx: &Cx) -> Option<Operation> {
    let a = super::goflag(cx.args, DUF)?;
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op("duf"));
    }
    if a.has(&["-version"]) {
        return Some(super::super::system::version_op("duf"));
    }
    let what = if a.has(&["-inodes"]) {
        "the free inodes"
    } else {
        "the free disk space"
    };
    let place = cx
        .files_phrase(&a.operands)
        .unwrap_or_else(|| "all file systems".into());
    Some(
        op(Category::Read, &format!("show {what} of {place}"), "duf").outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ procs, tokei

/// The options of procs 0.14.12 (`procs --help`, and the hidden `--debug`).
const PROCS: &str = "--text --regex --smart -a|--and -o|--or -d|--nand -r|--nor -l|--list \
    --thread -t|--tree -w|--watch -W|--watch-interval= -i|--insert= --only= --sorta= --sortd= \
    -c|--color= --theme= -p|--pager= --json --interval= --use-config= --load-config= \
    --gen-config --gen-completion= --gen-completion-out= --gen-man-page --no-header \
    --procfs= --debug -h|--help -V|--version";

pub(super) fn procs(cx: &Cx) -> Option<Operation> {
    // The pager comes from `PAGER`; a config file can name another one.
    if super::env_set(cx, &["PAGER", "HOME", "XDG_CONFIG_HOME"]) || cx.io.args_from_stdin {
        return None;
    }
    let a = clap(cx.args, PROCS)?;
    if let Some(o) = a.special("procs") {
        return Some(o);
    }
    // A config file can name the pager (`[pager] command`).
    if a.has(&["--load-config"]) {
        return None;
    }
    let shell = |v: Option<&Word>| -> Option<String> {
        let v = v.filter(|v| !v.dynamic)?;
        matches!(
            v.text.as_str(),
            "bash" | "elvish" | "fish" | "powershell" | "zsh"
        )
        .then(|| v.text.clone())
    };
    // The modes that print something else, in the order procs 0.14.12 checks them.
    if a.has(&["--gen-config"]) {
        return Some(print("print a sample config of `procs`"));
    }
    if a.has(&["--list"]) {
        return Some(print("list the column kinds of `procs`"));
    }
    if a.has(&["--gen-completion"]) {
        let sh = shell(a.value("--gen-completion"))?;
        let file = match sh.as_str() {
            "bash" => "procs.bash",
            "elvish" => "procs.elv",
            "fish" => "procs.fish",
            "powershell" => "_procs.ps1",
            _ => "_procs",
        };
        let w = sub_word_of(cx, file);
        return Some(
            op(
                Category::Write,
                &format!("write the {sh} completion script of `procs` to {file}"),
                "write completion",
            )
            .outputs(vec![cx.target(&w)]),
        );
    }
    if a.has(&["--gen-completion-out"]) {
        let sh = shell(a.value("--gen-completion-out"))?;
        return Some(print(&format!(
            "print the {sh} completion script of `procs`"
        )));
    }
    if a.has(&["--gen-man-page"]) {
        return Some(print("print the man page of `procs`"));
    }
    let keywords: Vec<String> = a.operands.iter().map(|w| q(&w.text)).collect();
    let logic = a.flags.iter().rev().find_map(|(f, _)| match *f {
        "--and" | "--or" | "--nand" | "--nor" => Some(*f),
        _ => None,
    });
    let what = if keywords.is_empty() {
        "all processes".to_string()
    } else {
        let joined = |sep: &str| -> String {
            match keywords.split_last() {
                Some((last, rest)) if !rest.is_empty() => {
                    format!("{} {sep} {last}", rest.join(", "))
                }
                _ => keywords.join(""),
            }
        };
        match logic {
            Some("--or") => format!("the processes matching {}", joined("or")),
            Some("--nand") => format!("the processes not matching all of {}", joined("and")),
            Some("--nor") => format!("the processes matching none of {}", joined("or")),
            _ => format!("the processes matching {}", joined("and")),
        }
    };
    let mut notes = Vec::new();
    if a.has(&["--tree"]) {
        notes.push("as a tree".to_string());
    }
    if a.has(&["--thread"]) {
        notes.push("with threads".to_string());
    }
    if let Some((f, Some(k))) = a
        .flags
        .iter()
        .rev()
        .find(|(f, _)| matches!(*f, "--sorta" | "--sortd"))
    {
        let dir = if *f == "--sorta" {
            "ascending"
        } else {
            "descending"
        };
        notes.push(format!("sorted by {}, {dir}", q(&k.text)));
    }
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let verb = if a.has(&["--watch", "--watch-interval"]) {
        "watch"
    } else {
        "list"
    };
    let mut inputs: Vec<Target> = Vec::new();
    for (f, v) in &a.flags {
        if let ("--procfs", Some(w)) = (*f, v) {
            inputs.push(cx.target(w));
        }
    }
    Some(
        op(Category::Find, &format!("{verb} {what}{notes}"), "procs")
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
    )
}

fn print(phrase: &str) -> Operation {
    op(Category::Print, phrase, "print").outputs(vec![Target::Stdout])
}

/// A word for a file a command writes on its own (not named on the command line).
fn sub_word_of(cx: &Cx, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    }
}

/// The options of tokei 15.0.0 (`tokei --help`, complete by the probe). Left out: `-i`
/// (what it does with an earlier run's stats could not be made out).
const TOKEI: &str = "-c|--columns= -e|--exclude= -f|--files --hidden -l|--languages \
    --no-ignore --no-ignore-parent --no-ignore-dot --no-ignore-vcs -o|--output= --streaming= \
    -s|--sort= -r|--rsort= -t|--types= -C|--compact -n|--num-format= -v|--verbose -h|--help \
    -V|--version";

pub(super) fn tokei(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, TOKEI)?;
    if let Some(o) = a.special("tokei") {
        return Some(o);
    }
    if a.has(&["--languages"]) {
        return Some(print("list the languages of `tokei`"));
    }
    let mut notes = Vec::new();
    if a.has(&["--files"]) {
        notes.push("per file".to_string());
    }
    let skipped = a.values("--exclude");
    if !skipped.is_empty() {
        notes.push(format!(
            "skipping {}",
            list(skipped.iter().map(|w| q(&w.text)).collect())
        ));
    }
    for t in a.values("--types") {
        notes.push(format!("only {}", t.text));
    }
    let hidden = a.has(&["--hidden"]);
    let ignored = a.has(&["--no-ignore", "--no-ignore-vcs"]);
    match (hidden, ignored) {
        (true, true) => notes.push("including hidden and ignored files".into()),
        (true, false) => notes.push("including hidden files".into()),
        (false, true) => notes.push("including ignored files".into()),
        (false, false) => {}
    }
    if let Some(f) = a.value("--output") {
        let format = match f.text.as_str() {
            "json" => "JSON".to_string(),
            "yaml" => "YAML".to_string(),
            "cbor" => "CBOR".to_string(),
            other => q(other),
        };
        notes.push(format!("as {format}"));
    }
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
    Some(
        op(
            Category::Transform,
            &format!("count the lines of code in {what}{notes}"),
            "count lines of code",
        )
        .inputs(super::files_or_here(cx, &a.operands))
        .outputs(vec![Target::Stdout]),
    )
}
