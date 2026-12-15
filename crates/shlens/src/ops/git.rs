//! `git` and its subcommands.
//!
//! Each subcommand is a flat function over its arguments. Operands that git itself tells
//! apart by looking into the repository (a branch or a file?) are guessed from their
//! shape ([`kind`]); only paths that are certain become targets.

use super::{Args, Cx, OpExt, Stdin, list, op, q};
use crate::ir::{Category, Command, Details, Matching, Operation, Target, Word};
use crate::path;

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    if cx.name != "git" {
        return None;
    }
    let args = cx.args;
    // Global options before the subcommand; `-C` changes the folder it runs in.
    let mut i = 0;
    let mut dir: Option<String> = None;
    while let Some(w) = args.get(i) {
        match w.text.as_str() {
            "-C" => {
                let d = args.get(i + 1)?;
                if !d.text.is_empty() {
                    dir = Some(path::join(dir.as_deref(), &d.text));
                }
                i += 2;
            }
            "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--config-env"
            | "--super-prefix" | "--attr-source" | "--list-cmds" => i += 2,
            "--version" | "-v" => return Some(version()),
            "--help" | "-h" => {
                return Some(printed(Category::Print, "show git help".into(), "git help"));
            }
            t if t.starts_with('-') => i += 1,
            _ => break,
        }
    }
    let sub = args.get(i)?.text.as_str();
    let dir = dir.filter(|d| d != ".");
    let moved;
    let cmd = match &dir {
        Some(d) => {
            moved = in_dir(cx.cmd, path::join(cx.cmd.cwd.as_deref(), d));
            &moved
        }
        None => cx.cmd,
    };
    let g = Cx {
        cmd,
        io: cx.io,
        name: cx.name,
        args: &args[i + 1..],
    };
    let mut o = if asks_for_help(g.args)? {
        printed(
            Category::Print,
            format!("show help for git {sub}"),
            "git help",
        )
    } else {
        subcommand(&g, sub)?
    };
    if let Some(d) = dir
        && !(matches!(sub, "init" | "clean") && o.phrase.contains(&g.here()))
    {
        o.phrase = format!("{}, in {d}", o.phrase);
    }
    Some(o)
}

/// The command as it runs after `git -C DIR`: paths resolve against DIR. Only what the
/// operation needs is copied (no nested flows).
fn in_dir(cmd: &Command, cwd: String) -> Command {
    Command {
        id: cmd.id,
        group: cmd.group,
        argv: cmd.argv.clone(),
        wrappers: cmd.wrappers.clone(),
        env: cmd.env.clone(),
        redirects: cmd.redirects.clone(),
        substitutions: Vec::new(),
        embedded: None,
        inner: None,
        cwd: Some(cwd),
        op: None,
        span: cmd.span,
    }
}

fn subcommand(cx: &Cx, sub: &str) -> Option<Operation> {
    Some(match sub {
        "status" => status(cx),
        "log" => log(cx),
        "diff" => diff(cx),
        "show" => show(cx),
        "add" => add(cx),
        "commit" => commit(cx),
        "push" => push(cx),
        "pull" => pull(cx),
        "fetch" => fetch(cx),
        "clone" => clone(cx),
        "checkout" => checkout(cx),
        "switch" => switch(cx),
        "restore" => restore(cx),
        "branch" => branch(cx),
        "merge" => merge(cx),
        "rebase" => rebase(cx),
        "reset" => reset(cx),
        "stash" => stash(cx)?,
        "tag" => tag(cx),
        "remote" => remote(cx)?,
        "rm" => rm(cx),
        "mv" => mv(cx),
        "rev-parse" => rev_parse(cx),
        "ls-files" => ls_files(cx),
        "ls-tree" => ls_tree(cx),
        "grep" => grep(cx),
        "blame" | "annotate" => blame(cx, sub),
        "worktree" => worktree(cx)?,
        "cherry-pick" | "revert" => pick(cx, sub),
        "clean" => clean(cx),
        "config" => config(cx)?,
        "init" => init(cx),
        "apply" => apply(cx),
        "bisect" => bisect(cx)?,
        "merge-base" => merge_base(cx),
        "rev-list" => rev_list(cx),
        "describe" => describe_rev(cx),
        "reflog" => reflog(cx)?,
        "ls-remote" => ls_remote(cx),
        "check-ignore" => check_ignore(cx),
        "cat-file" => cat_file(cx)?,
        "symbolic-ref" => symbolic_ref(cx),
        "for-each-ref" => for_each_ref(cx),
        "shortlog" => shortlog(cx),
        "cherry" => cherry(cx),
        "format-patch" => format_patch(cx),
        "archive" => archive(cx),
        "bundle" => bundle(cx)?,
        "merge-tree" => merge_tree(cx)?,
        "hash-object" => hash_object(cx)?,
        "write-tree" => write_tree(cx)?,
        "commit-tree" => commit_tree(cx)?,
        "update-index" => update_index(cx)?,
        "update-ref" => update_ref(cx)?,
        "read-tree" => read_tree(cx)?,
        "sparse-checkout" => sparse_checkout(cx)?,
        "show-ref" => show_ref(cx)?,
        "fsck" => fsck(cx)?,
        "submodule" => submodule(cx)?,
        "gc" => op(Category::Other, "clean up the repository", "git gc"),
        "version" => version(),
        "help" => {
            let topic = cx.parse(&[]).operands.first().map(|w| w.text.clone());
            let phrase = match topic {
                Some(t) => format!("show help for git {t}"),
                None => "show git help".into(),
            };
            printed(Category::Print, phrase, "git help")
        }
        _ => return None,
    })
}

// ------------------------------------------------------------------ helpers

/// `git SUB --help`, or `git SUB -h` alone (elsewhere `-h` can be an option: `grep -h`).
/// `--help` right after an option that may take a value is that value (`git commit -m
/// --help` commits with that message): `None`, unsure.
fn asks_for_help(args: &[Word]) -> Option<bool> {
    if matches!(args, [w] if w.text == "-h") {
        return Some(true);
    }
    let words: Vec<&Word> = args.iter().take_while(|w| w.text != "--").collect();
    let Some(i) = words.iter().position(|w| w.text == "--help") else {
        return Some(false);
    };
    let after_option = i > 0 && {
        let before = words[i - 1].text.as_str();
        before.starts_with('-') && before != "-" && !before.contains('=')
    };
    if after_option { None } else { Some(true) }
}

fn short(sub: &str) -> String {
    format!("git {sub}")
}

fn version() -> Operation {
    printed(
        Category::Print,
        "print the git version".into(),
        "git version",
    )
}

/// An operation whose result is printed.
pub(super) fn printed(category: Category, phrase: String, short: &str) -> Operation {
    op(category, &phrase, short).outputs(vec![Target::Stdout])
}

/// "phrase (a, b)"; the phrase alone without notes.
pub(super) fn noted(phrase: String, notes: &[&str]) -> String {
    if notes.is_empty() {
        phrase
    } else {
        format!("{phrase} ({})", notes.join(", "))
    }
}

/// Words as shown in a phrase.
fn shown(cx: &Cx, ws: &[&Word]) -> String {
    list(ws.iter().map(|w| cx.show(w)).collect())
}

/// Words as written.
fn texts(ws: &[&Word]) -> String {
    list(ws.iter().map(|w| w.text.clone()).collect())
}

/// The options and operands before `--`, and the words after it (`None` without `--`).
pub(super) fn split<'a>(args: &'a [Word], value_flags: &[&str]) -> (Args<'a>, Option<&'a [Word]>) {
    let mut i = 0;
    while i < args.len() {
        let t = args[i].text.as_str();
        if t == "--" {
            return (Args::parse(&args[..i], value_flags), Some(&args[i + 1..]));
        }
        i += if takes_next(t, value_flags) { 2 } else { 1 };
    }
    (Args::parse(args, value_flags), None)
}

/// True when the option takes the next word as its value (`-m msg`, `-qm msg`).
fn takes_next(t: &str, value_flags: &[&str]) -> bool {
    if t.starts_with("--") {
        return value_flags.contains(&t);
    }
    let Some(cluster) = t.strip_prefix('-') else {
        return false;
    };
    if cluster.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let chars: Vec<char> = cluster.chars().collect();
    for (j, c) in chars.iter().enumerate() {
        if value_flags.contains(&format!("-{c}").as_str()) {
            return j + 1 == chars.len();
        }
    }
    false
}

/// What an operand looks like: git decides by looking into the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Rev,
    Path,
    Unsure,
}

fn kind(w: &Word) -> Kind {
    let t = w.text.as_str();
    let is_path = matches!(t, "." | ".." | "~")
        || ["./", "../", "/", "~/", ":("]
            .iter()
            .any(|p| t.starts_with(p))
        || t.ends_with('/')
        || w.glob
        || t.contains(['*', '?', '[']);
    if is_path {
        return Kind::Path;
    }
    let name = t.rsplit('/').next().unwrap_or(t);
    let has_extension = name.rsplit_once('.').is_some_and(|(_, ext)| {
        (1..=8).contains(&ext.len())
            && ext.starts_with(|c: char| c.is_ascii_alphabetic())
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
    });
    let is_rev = t.contains("..")
        || t.contains(['~', '^', ':'])
        || t.contains("@{")
        || matches!(
            t,
            "HEAD"
                | "@"
                | "FETCH_HEAD"
                | "ORIG_HEAD"
                | "MERGE_HEAD"
                | "CHERRY_PICK_HEAD"
                | "REBASE_HEAD"
        )
        || ["refs/", "origin/", "upstream/"]
            .iter()
            .any(|p| t.starts_with(p))
        || is_hash(t)
        || (is_version(t) && !has_extension);
    if is_rev {
        return Kind::Rev;
    }
    if has_extension {
        Kind::Path
    } else {
        Kind::Unsure
    }
}

/// An abbreviated or full commit hash.
fn is_hash(t: &str) -> bool {
    (7..=40).contains(&t.len())
        && t.chars().all(|c| c.is_ascii_hexdigit())
        && t.chars().any(|c| c.is_ascii_digit())
}

/// A version tag: `v1.2.3`, `v2`, `1.0`, `v2.0.0-rc1`; not `0001-init` or `2026-01-01`.
fn is_version(t: &str) -> bool {
    let (v, core) = match t.strip_prefix('v') {
        Some(rest) => (true, rest),
        None => (false, t),
    };
    let core = core.split('-').next().unwrap_or(core);
    core.starts_with(|c: char| c.is_ascii_digit())
        && core.chars().all(|c| c.is_ascii_digit() || c == '.')
        && (v || core.contains('.'))
}

/// Operands sorted into revisions, paths and words that could be either. Before `--`
/// git wants revisions first: what comes before the last revision is one too, and what
/// follows the first path is a path. With `--`, everything before it is a revision.
struct Operands<'a> {
    revs: Vec<&'a Word>,
    unsure: Vec<&'a Word>,
    paths: Vec<&'a Word>,
}

fn sort<'a>(operands: &[&'a Word], after: Option<&'a [Word]>) -> Operands<'a> {
    if let Some(after) = after {
        return Operands {
            revs: operands.to_vec(),
            unsure: Vec::new(),
            paths: after.iter().collect(),
        };
    }
    let kinds: Vec<Kind> = operands.iter().map(|w| kind(w)).collect();
    let first_path = kinds
        .iter()
        .position(|k| *k == Kind::Path)
        .unwrap_or(kinds.len());
    let last_rev = kinds[..first_path].iter().rposition(|k| *k == Kind::Rev);
    let mut o = Operands {
        revs: Vec::new(),
        unsure: Vec::new(),
        paths: Vec::new(),
    };
    for (i, w) in operands.iter().enumerate() {
        if i >= first_path {
            o.paths.push(w);
        } else if last_rev.is_some_and(|r| i <= r) {
            o.revs.push(w);
        } else {
            o.unsure.push(w);
        }
    }
    o
}

/// `A..B` / `A...B`: both ends (an empty one is HEAD) and whether it is symmetric.
fn range(t: &str) -> Option<(&str, &str, bool)> {
    let (a, b, symmetric) = match t.split_once("...") {
        Some((a, b)) => (a, b, true),
        None => {
            let (a, b) = t.split_once("..")?;
            (a, b, false)
        }
    };
    let a = if a.is_empty() { "HEAD" } else { a };
    let b = if b.is_empty() { "HEAD" } else { b };
    Some((a, b, symmetric))
}

/// The commits of a range, as a phrase: "on b not on a".
fn range_phrase(a: &str, b: &str, symmetric: bool) -> String {
    if symmetric {
        format!("on {a} or {b} but not both")
    } else {
        format!("on {b} not on {a}")
    }
}

/// "HEAD" as the phrases say it.
fn rev_name(t: &str) -> String {
    match t {
        "HEAD" | "@" => "the current commit".into(),
        "@{u}" | "@{upstream}" | "HEAD@{u}" | "HEAD@{upstream}" => "the upstream branch".into(),
        t => t.to_string(),
    }
}

/// Paths that are files on disk: not pathspec patterns (`'*.py'`, `:(glob)…`); a shell
/// glob stays (it names files).
fn path_targets(cx: &Cx, ws: &[&Word]) -> Vec<Target> {
    ws.iter()
        .filter(|w| is_file_path(w))
        .map(|w| cx.target(w))
        .collect()
}

fn is_file_path(w: &Word) -> bool {
    (w.glob || !w.text.contains(['*', '?', '['])) && !w.text.starts_with(':')
}

/// "changes to a.txt", "all changes in the current folder".
fn changes_to(cx: &Cx, paths: &[&Word]) -> String {
    match paths {
        [] => "all changes".into(),
        [w] if w.text == "." || w.text == "./" => format!("all changes in {}", cx.show(w)),
        _ => format!("changes to {}", shown(cx, paths)),
    }
}

/// A word named from the command itself (a derived folder name).
fn word(cx: &Cx, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: false,
        glob: false,
        span: cx.cmd.span,
    }
}

/// A remote given as a URL (not a name like `origin`).
pub(super) fn is_url(t: &str) -> bool {
    t.contains("://") || (t.contains('@') && t.contains(':') && !t.starts_with('-'))
}

fn url_targets(remote: Option<&Word>) -> Vec<Target> {
    remote
        .filter(|w| is_url(&w.text))
        .map(|w| {
            vec![Target::Url {
                url: w.text.clone(),
            }]
        })
        .unwrap_or_default()
}

/// A commit message as shown: for `-m "$(cat <<'EOF' … EOF)"`, the text of the heredoc.
pub(super) fn message(text: &str) -> String {
    let Some(rest) = text.strip_prefix("$(cat <<") else {
        return q(text);
    };
    let mut lines = rest.lines();
    let delim = lines
        .next()
        .and_then(|l| l.split_whitespace().next())
        .unwrap_or("")
        .trim_start_matches('-')
        .trim_matches(['\'', '"'])
        .to_string();
    let body: Vec<&str> = lines.take_while(|l| l.trim() != delim).collect();
    if body.iter().all(|l| l.trim().is_empty()) {
        return q(text);
    }
    q(&body.join("\n"))
}

// ------------------------------------------------------------------ reading

fn status(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, &[]);
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let mut notes = Vec::new();
    if a.has(&["--porcelain"]) {
        notes.push("machine-readable");
    } else if a.has(&["-s", "--short"]) {
        notes.push("short");
    }
    if a.has(&["-b", "--branch"]) {
        notes.push("with the branch");
    }
    if a.has(&["--ignored"]) {
        notes.push("including ignored files");
    }
    let of = if paths.is_empty() {
        String::new()
    } else {
        format!(" of {}", shown(cx, &paths))
    };
    printed(
        Category::Read,
        noted(format!("show the working tree status{of}"), &notes),
        &short("status"),
    )
    .inputs(path_targets(cx, &paths))
}

/// Revision options (log, show, rev-list, shortlog) that take the next word as value.
const REV_VALUES: &[&str] = &[
    "-n",
    "--max-count",
    "--grep",
    "--author",
    "--committer",
    "--since",
    "--until",
    "--after",
    "--before",
    "--skip",
    "-L",
    "--decorate-refs",
    "--decorate-refs-exclude",
];

/// Diff options (diff, log, show) that take the next word as value (`git diff -h`).
const DIFF_VALUES: &[&str] = &[
    "-S",
    "-G",
    "-O",
    "-I",
    "--ignore-matching-lines",
    "-l",
    "--diff-filter",
    "--stat-width",
    "--stat-name-width",
    "--stat-graph-width",
    "--stat-count",
    "--ws-error-highlight",
    "--src-prefix",
    "--dst-prefix",
    "--line-prefix",
    "--inter-hunk-context",
    "--output-indicator-new",
    "--output-indicator-old",
    "--output-indicator-context",
    "--diff-algorithm",
    "--anchored",
    "--word-diff-regex",
    "--color-moved-ws",
    "--rotate-to",
    "--skip-to",
    "--find-object",
    "--max-depth",
    "--output",
];

/// Both tables, for `log` and `show`.
fn log_values() -> Vec<&'static str> {
    REV_VALUES.iter().chain(DIFF_VALUES).copied().collect()
}

/// `--output FILE` (diff options): the result goes to the file, not to stdout.
fn with_output(cx: &Cx, a: &Args, o: Operation) -> Operation {
    let Some(f) = a.value(&["--output"]) else {
        return o;
    };
    let phrase = format!("{}, save to {}", o.phrase, cx.show(f));
    let mut o = o.outputs(vec![cx.target(f)]);
    o.phrase = phrase;
    o
}

fn log(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, &log_values());
    let o = sort(&a.operands, after);
    let count = a
        .value(&["-n", "--max-count", "-#"])
        .map(|w| w.text.clone());
    let ranges: Vec<(&str, &str, bool)> = o.revs.iter().filter_map(|w| range(&w.text)).collect();
    let others: Vec<&Word> = o
        .revs
        .iter()
        .filter(|w| range(&w.text).is_none())
        .chain(&o.unsure)
        .copied()
        .collect();
    let mut filters = String::new();
    if let Some(who) = a.value(&["--author", "--committer"]) {
        filters.push_str(&format!(" by {}", who.text));
    }
    if let Some(g) = a.value(&["--grep"]) {
        filters.push_str(&format!(" with messages matching {}", q(&g.text)));
    }
    if let Some(s) = a.value(&["-S", "-G"]) {
        filters.push_str(&format!(" adding or removing {}", q(&s.text)));
    }
    if let Some(s) = a.value(&["--since", "--after"]) {
        filters.push_str(&format!(" since {}", s.text));
    }
    if let Some(s) = a.value(&["--until", "--before"]) {
        filters.push_str(&format!(" until {}", s.text));
    }
    let noun = match count.as_deref() {
        Some("1") => "the last commit".to_string(),
        Some(n) => format!("the last {n} commits"),
        None if !ranges.is_empty() || !filters.is_empty() => "commits".into(),
        None => "the commit log".into(),
    };
    let mut phrase = format!("show {noun}");
    if let Some((x, y, sym)) = ranges.first() {
        phrase.push_str(&format!(" {}", range_phrase(x, y, *sym)));
        if !others.is_empty() || !o.paths.is_empty() {
            let rest: Vec<&Word> = others.iter().chain(&o.paths).copied().collect();
            phrase.push_str(&format!(" in {}", shown(cx, &rest)));
        }
    } else if !others.is_empty() || !o.paths.is_empty() {
        let rest: Vec<&Word> = others.iter().chain(&o.paths).copied().collect();
        phrase.push_str(&format!(" of {}", shown(cx, &rest)));
    }
    phrase.push_str(&filters);
    let mut notes = Vec::new();
    if a.has(&["--oneline"]) {
        notes.push(if count.as_deref() == Some("1") {
            "one line"
        } else {
            "one line each"
        });
    } else if a.has(&["--format", "--pretty"]) {
        notes.push("custom format");
    }
    if a.has(&[
        "--stat",
        "--shortstat",
        "--name-only",
        "--name-status",
        "--numstat",
    ]) {
        notes.push("with changed files");
    }
    if a.has(&["-p", "-u", "--patch"]) {
        notes.push("with changes");
    }
    if a.has(&["--graph"]) {
        notes.push("as a graph");
    }
    if a.has(&["--all"]) {
        notes.push("all branches");
    }
    if a.has(&["--reverse"]) {
        notes.push("oldest first");
    }
    let o = printed(Category::Read, noted(phrase, &notes), &short("log"))
        .inputs(path_targets(cx, &o.paths));
    with_output(cx, &a, o)
}

fn diff(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, DIFF_VALUES);
    if a.has(&["--no-index"]) {
        let files: Vec<&Word> = a
            .operands
            .iter()
            .copied()
            .chain(after.unwrap_or_default())
            .collect();
        return printed(
            Category::Compare,
            format!("compare {}", shown(cx, &files)),
            &short("diff"),
        )
        .inputs(cx.targets(&files));
    }
    let o = sort(&a.operands, after);
    let cached = a.has(&["--cached", "--staged"]);
    let mut place = o.paths.clone();
    let what = match (o.revs.as_slice(), o.unsure.as_slice()) {
        ([], []) if cached => "staged changes".to_string(),
        ([], []) => "unstaged changes".to_string(),
        ([], u) => format!("changes for {}", texts(u)),
        (revs, u) => {
            place.splice(0..0, u.iter().copied());
            match revs {
                [r] => match range(&r.text) {
                    Some((x, y, true)) => format!("changes on {y} since it branched from {x}"),
                    Some((x, y, false)) => format!("changes between {x} and {y}"),
                    None if r.text == "HEAD" && !cached => "uncommitted changes".into(),
                    None if cached => format!("staged changes since {}", r.text),
                    None => format!("changes since {}", r.text),
                },
                [x, y] => format!("changes between {} and {}", x.text, y.text),
                _ => format!("changes between {}", texts(revs)),
            }
        }
    };
    let quiet = a.has(&["--quiet", "--exit-code"]);
    let mut phrase = if quiet {
        format!("check for {what}")
    } else if a.has(&["--check"]) {
        format!("check {what} for whitespace errors")
    } else if a.has(&[
        "--stat",
        "--shortstat",
        "--numstat",
        "--dirstat",
        "--summary",
    ]) {
        format!("summarize {what}")
    } else if a.has(&["--name-only", "--name-status"]) {
        format!("list the files with {what}")
    } else {
        format!("show {what}")
    };
    if !place.is_empty() {
        phrase.push_str(&format!(" in {}", shown(cx, &place)));
    }
    let o2 = op(Category::Compare, &phrase, &short("diff")).inputs(path_targets(cx, &o.paths));
    if quiet {
        o2
    } else {
        with_output(cx, &a, o2.outputs(vec![Target::Stdout]))
    }
}

fn show(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, &log_values());
    let objects = &a.operands;
    let plain = objects
        .iter()
        .all(|w| range(&w.text).is_none() && !w.text.contains(':'));
    let what = match objects.as_slice() {
        [] => "the last commit".to_string(),
        many if many.len() > 1 && plain => format!("commits {}", texts(many)),
        _ => list(objects.iter().map(|w| object(&w.text)).collect()),
    };
    let mut phrase = format!("show {what}");
    let paths: Vec<&Word> = after.unwrap_or_default().iter().collect();
    if !paths.is_empty() {
        phrase.push_str(&format!(" in {}", shown(cx, &paths)));
    }
    let mut notes = Vec::new();
    if a.has(&["-s", "--no-patch"]) {
        notes.push("without the diff");
    } else if a.has(&["--stat", "--name-only", "--name-status", "--numstat"]) {
        notes.push("with changed files");
    }
    let o = printed(Category::Read, noted(phrase, &notes), &short("show"));
    with_output(cx, &a, o)
}

/// One object of `git show`: a commit, a file in a commit, a range.
fn object(t: &str) -> String {
    if let Some(p) = t.strip_prefix(':') {
        // `:path` or `:0:path`: the staged version.
        let p = match p.split_once(':') {
            Some((stage, rest)) if stage.chars().all(|c| c.is_ascii_digit()) => rest,
            _ => p,
        };
        return format!("the staged {p}");
    }
    if let Some((rev, p)) = t.split_once(':') {
        if p.is_empty() {
            return format!("the files of {rev}");
        }
        return format!("{p} at {rev}");
    }
    if let Some((x, y, sym)) = range(t) {
        return format!("commits {}", range_phrase(x, y, sym));
    }
    match t {
        "HEAD" | "@" => "the last commit".into(),
        t => format!("commit {t}"),
    }
}

fn blame(cx: &Cx, sub: &str) -> Operation {
    let (a, after) = split(
        cx.args,
        &[
            "-L",
            "-S",
            "--contents",
            "--since",
            "--ignore-rev",
            "--ignore-revs-file",
            "--diff-algorithm",
        ],
    );
    let (rev, file): (Option<&Word>, Option<&Word>) = match after {
        Some(after) => (a.operands.first().copied(), after.first()),
        None => match a.operands.as_slice() {
            [r, f, ..] => (Some(*r), Some(*f)),
            [f] => (None, Some(*f)),
            [] => (None, None),
        },
    };
    let lines = match a.value(&["-L"]).map(|w| w.text.as_str()) {
        Some(l) => match l.split_once(',') {
            Some((x, y)) if !x.is_empty() && !y.is_empty() && !l.contains(':') => {
                format!("lines {x} to {y}")
            }
            _ => format!("lines {}", q(l)),
        },
        None => "each line".to_string(),
    };
    let of = file
        .map(|f| format!(" of {}", cx.show(f)))
        .unwrap_or_default();
    let mut phrase = format!("show who last changed {lines}{of}");
    if let Some(r) = rev {
        phrase.push_str(&format!(" (as of {})", r.text));
    }
    printed(Category::Read, phrase, &short(sub))
        .inputs(file.map(|f| vec![cx.target(f)]).unwrap_or_default())
}

fn grep(cx: &Cx) -> Operation {
    let (a, after) = split(
        cx.args,
        &[
            "-e",
            "-f",
            "-A",
            "-B",
            "-C",
            "--context",
            "--after-context",
            "--before-context",
            "-m",
            "--max-count",
            "--max-depth",
            "--threads",
        ],
    );
    let mut operands = a.operands.clone();
    let explicit = a.values(&["-e"]);
    let pattern_file = a.value(&["-f"]);
    let pattern = if !explicit.is_empty() {
        explicit
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join("` or `")
    } else if let Some(f) = pattern_file {
        format!("patterns from {}", f.text)
    } else if !operands.is_empty() {
        operands.remove(0).text.clone()
    } else {
        String::new()
    };
    let shown_pattern = if pattern_file.is_some() && explicit.is_empty() {
        pattern.clone()
    } else {
        q(&pattern)
    };
    let o = sort(&operands, after);
    // A word that could be either is more often a folder than a branch here.
    let places: Vec<&Word> = o.unsure.iter().chain(&o.paths).copied().collect();
    let mut where_ = if !places.is_empty() && places.iter().all(|w| !is_file_path(w)) {
        let patterns = list(places.iter().map(|w| q(&w.text)).collect());
        format!("tracked {patterns} files")
    } else if !places.is_empty() {
        shown(cx, &places)
    } else if a.has(&["--cached"]) {
        "staged files".into()
    } else if a.has(&["--untracked"]) {
        "tracked and untracked files".into()
    } else if a.has(&["--no-index"]) {
        format!("files in {}", cx.here())
    } else {
        "tracked files".into()
    };
    if !o.revs.is_empty() {
        where_.push_str(&format!(" at {}", texts(&o.revs)));
    }
    let fixed = a.has(&["-F", "--fixed-strings"]);
    let ignore_case = a.has(&["-i", "--ignore-case", "-y"]);
    let invert = a.has(&["-v", "--invert-match"]);
    let quiet = a.has(&["-q", "--quiet"]);
    let mut phrase = if quiet {
        format!("check whether {where_} contain {shown_pattern}")
    } else if invert {
        format!("show {where_} without the lines matching {shown_pattern}")
    } else {
        format!("search {where_} for {shown_pattern}")
    };
    let mut notes = Vec::new();
    if ignore_case {
        notes.push("ignoring case");
    }
    if fixed {
        notes.push("plain text");
    }
    if a.has(&["-w", "--word-regexp"]) {
        notes.push("whole words");
    }
    phrase = noted(phrase, &notes);
    if !quiet {
        if a.has(&["-l", "--files-with-matches", "--name-only"]) {
            phrase.push_str(", list matching files");
        } else if a.has(&["-L", "--files-without-match"]) {
            phrase.push_str(", list files without a match");
        } else if a.has(&["-c", "--count"]) {
            phrase.push_str(", count matches");
        } else if a.has(&["-o", "--only-matching"]) {
            phrase.push_str(", print only the matches");
        }
    }
    let short = if quiet {
        format!("check for {}", q(&pattern))
    } else {
        format!("search for {}", q(&pattern))
    };
    let inputs = if !o.paths.is_empty() {
        path_targets(cx, &o.paths)
    } else if places.is_empty() && o.revs.is_empty() && !a.has(&["--cached"]) {
        vec![cx.target(&word(cx, "."))]
    } else {
        Vec::new()
    };
    let o = op(Category::Search, &phrase, &short)
        .inputs(inputs)
        .details(Details::Search {
            pattern,
            fixed,
            ignore_case,
            invert,
        });
    if quiet {
        o
    } else {
        o.outputs(vec![Target::Stdout])
    }
}

fn rev_parse(cx: &Cx) -> Operation {
    let a = cx.parse(&["--git-path", "--prefix", "--default", "--resolve-git-dir"]);
    let s = short("rev-parse");
    let info = |phrase: &str| printed(Category::Print, phrase.to_string(), &s);
    if a.has(&["--show-toplevel"]) {
        return info("print the top folder of the repository");
    }
    if a.has(&["--git-common-dir"]) {
        return info("print the shared git folder");
    }
    if a.has(&["--git-dir", "--absolute-git-dir"]) {
        return info("print the git folder");
    }
    if a.has(&["--is-inside-work-tree"]) {
        return info("print whether the current folder is in a work tree");
    }
    if a.has(&["--show-prefix"]) {
        return info("print the path of the current folder in the repository");
    }
    if a.has(&["--show-cdup"]) {
        return info("print the path to the top folder of the repository");
    }
    if let Some(p) = a.value(&["--git-path"]) {
        return info(&format!("print the path of {} in the git folder", p.text));
    }
    let revs = &a.operands;
    if revs.is_empty() {
        return info("print repository information");
    }
    let names = list(revs.iter().map(|w| rev_name(&w.text)).collect());
    if a.has(&["--symbolic-full-name"]) {
        return info(&format!("print the full name of {names}"));
    }
    if a.has(&["--symbolic"]) {
        return info(&format!("print {names} as written"));
    }
    if a.has(&["--abbrev-ref"]) {
        return match revs.as_slice() {
            [r] if matches!(r.text.as_str(), "HEAD" | "@") => info("print the current branch"),
            [r] if r.text.contains("@{") => info("print the upstream branch"),
            _ => info(&format!("print the branch name of {names}")),
        };
    }
    if a.has(&["--verify"]) && a.has(&["-q", "--quiet"]) {
        return op(Category::Other, &format!("check that {names} exists"), &s);
    }
    let noun = match (a.has(&["--short"]), revs.len()) {
        (true, 1) => "short hash",
        (true, _) => "short hashes",
        (false, 1) => "hash",
        (false, _) => "hashes",
    };
    info(&format!("print the {noun} of {names}"))
}

fn ls_files(cx: &Cx) -> Operation {
    let (a, after) = split(
        cx.args,
        &[
            "-x",
            "--exclude",
            "-X",
            "--exclude-from",
            "--exclude-per-directory",
            "--with-tree",
            "--format",
        ],
    );
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let s = short("ls-files");
    if a.has(&["--error-unmatch"]) {
        let verb = if paths.len() == 1 { "is" } else { "are" };
        return printed(
            Category::Find,
            format!("check that {} {verb} tracked", shown(cx, &paths)),
            &s,
        );
    }
    let mut kinds = Vec::new();
    let others = a.has(&["-o", "--others"]);
    if others && a.has(&["-i", "--ignored"]) {
        kinds.push("ignored");
    } else if others {
        kinds.push("untracked");
    }
    if a.has(&["-m", "--modified"]) {
        kinds.insert(0, "modified");
    }
    if a.has(&["-d", "--deleted"]) {
        kinds.push("deleted");
    }
    if a.has(&["-u", "--unmerged"]) {
        kinds.push("unmerged");
    }
    if kinds.is_empty() {
        kinds.push("tracked");
    }
    let mut phrase = format!(
        "list {} files",
        list(kinds.iter().map(|k| k.to_string()).collect())
    );
    if !paths.is_empty() {
        if paths.iter().all(|w| !is_file_path(w)) {
            phrase.push_str(&format!(
                " matching {}",
                list(paths.iter().map(|w| q(&w.text)).collect())
            ));
        } else {
            phrase.push_str(&format!(" in {}", shown(cx, &paths)));
        }
    }
    let notes: &[&str] = if others && a.has(&["--exclude-standard"]) {
        &["not ignored"]
    } else {
        &[]
    };
    printed(Category::Find, noted(phrase, notes), &s).inputs(path_targets(cx, &paths))
}

fn ls_tree(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, &["--format"]);
    let tree = a
        .operands
        .first()
        .map_or("HEAD".to_string(), |w| w.text.clone());
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .skip(1)
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let noun = if a.has(&["-d"]) { "folders" } else { "files" };
    let mut phrase = if a.has(&["-r"]) {
        format!("list the {noun} in {tree}")
    } else {
        format!("list the top-level {noun} in {tree}")
    };
    if !paths.is_empty() {
        phrase.push_str(&format!(" under {}", texts(&paths)));
    }
    printed(Category::Find, phrase, &short("ls-tree"))
}

fn merge_base(cx: &Cx) -> Operation {
    let a = cx.parse(&[]);
    let revs = texts(&a.operands);
    let s = short("merge-base");
    if a.has(&["--is-ancestor"])
        && let [x, y] = a.operands.as_slice()
    {
        return op(
            Category::Other,
            &format!("check whether {} is an ancestor of {}", x.text, y.text),
            &s,
        );
    }
    if a.has(&["--independent"]) {
        return printed(
            Category::Print,
            format!("print which of {revs} are not reachable from the others"),
            &s,
        );
    }
    if a.has(&["--fork-point"]) {
        return printed(
            Category::Print,
            format!("print where the current branch forked from {revs}"),
            &s,
        );
    }
    printed(
        Category::Print,
        format!("print the common ancestor of {revs}"),
        &s,
    )
}

fn rev_list(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, REV_VALUES);
    let o = sort(&a.operands, after);
    let revs: Vec<&Word> = o.revs.iter().chain(&o.unsure).copied().collect();
    let commits = match revs.as_slice() {
        [r] => match range(&r.text) {
            Some((x, y, true)) if a.has(&["--left-right"]) && a.has(&["--count"]) => {
                format!("commits on each side of {x}...{y}")
            }
            Some((x, y, sym)) => format!("commits {}", range_phrase(x, y, sym)),
            None => format!("commits of {}", r.text),
        },
        [] if a.has(&["--all"]) => "commits of all branches".into(),
        [] => "commits".into(),
        many => format!("commits of {}", texts(many)),
    };
    if a.has(&["--count"]) {
        printed(
            Category::Print,
            format!("count the {commits}"),
            &short("rev-list"),
        )
    } else {
        printed(
            Category::Read,
            format!("list the {commits}"),
            &short("rev-list"),
        )
    }
}

fn describe_rev(cx: &Cx) -> Operation {
    let a = cx.parse(&["--match", "--exclude", "--candidates"]);
    let what = match a.operands.as_slice() {
        [] => "the current commit".to_string(),
        revs => list(revs.iter().map(|w| rev_name(&w.text)).collect()),
    };
    let phrase = if a.has(&["--contains"]) {
        format!("print the first tag containing {what}")
    } else if a.has(&["--exact-match"]) {
        format!("print the tag at {what}")
    } else if a.value(&["--abbrev"]).is_some_and(|w| w.text == "0") {
        format!("print the nearest tag of {what}")
    } else {
        format!("print a name for {what} based on the nearest tag")
    };
    printed(Category::Print, phrase, &short("describe"))
}

fn reflog(cx: &Cx) -> Option<Operation> {
    let first = cx.args.iter().find(|w| !w.text.starts_with('-'));
    let action = first.map(|w| w.text.as_str()).filter(|t| {
        matches!(
            *t,
            "show" | "expire" | "delete" | "exists" | "list" | "drop" | "write"
        )
    });
    let args = match action {
        Some(_) => &cx.args[1..],
        None => cx.args,
    };
    match action {
        None | Some("show") => {
            let a = Args::parse(args, &["-n", "--max-count", "--format", "--date"]);
            let mut phrase = match a
                .value(&["-n", "--max-count", "-#"])
                .map(|w| w.text.as_str())
            {
                Some("1") => "show the last reflog entry".to_string(),
                Some(n) => format!("show the last {n} reflog entries"),
                None => "show the reflog".into(),
            };
            if let Some(r) = a.operands.first().filter(|w| w.text != "HEAD") {
                phrase.push_str(&format!(" of {}", r.text));
            }
            Some(printed(Category::Read, phrase, &short("reflog")))
        }
        Some("list") => Some(printed(
            Category::Read,
            "list the refs with a reflog".into(),
            "git reflog list",
        )),
        Some(action @ ("expire" | "delete")) => {
            let a = Args::parse(args, &[]);
            let what = if action == "expire" {
                "old reflog entries"
            } else {
                "reflog entries"
            };
            let s = format!("git reflog {action}");
            Some(if a.on(&["-n", "--dry-run"], "--no-dry-run") {
                printed(
                    Category::Read,
                    format!("list the {what} that would be deleted"),
                    &s,
                )
            } else {
                op(Category::Delete, &format!("delete {what}"), &s)
            })
        }
        Some("drop") => Some(op(Category::Delete, "delete the reflog", "git reflog drop")),
        _ => None,
    }
}

fn check_ignore(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, &[]);
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let phrase = match paths.as_slice() {
        [] => "check whether the listed paths are ignored".to_string(),
        [p] => format!("check whether {} is ignored", cx.show(p)),
        many => format!("check whether {} are ignored", shown(cx, many)),
    };
    printed(Category::Find, phrase, &short("check-ignore"))
}

fn cat_file(cx: &Cx) -> Option<Operation> {
    let a = cx.parse(&[]);
    let obj = a.operands.last()?.text.clone();
    let s = short("cat-file");
    Some(if a.has(&["-t"]) {
        printed(Category::Print, format!("print the type of {obj}"), &s)
    } else if a.has(&["-s"]) {
        printed(Category::Print, format!("print the size of {obj}"), &s)
    } else if a.has(&["-e"]) {
        op(Category::Other, &format!("check that {obj} exists"), &s)
    } else {
        printed(Category::Read, format!("show the object {obj}"), &s)
    })
}

fn symbolic_ref(cx: &Cx) -> Operation {
    let a = cx.parse(&["-m"]);
    let s = short("symbolic-ref");
    match a.operands.as_slice() {
        [name, target] => op(
            Category::Edit,
            &format!("point {} at {}", name.text, target.text),
            &s,
        ),
        [name] if a.has(&["-d", "--delete"]) => op(
            Category::Delete,
            &format!("delete the symbolic ref {}", name.text),
            &s,
        ),
        [name] if name.text != "HEAD" => printed(
            Category::Print,
            format!("print what {} points at", name.text),
            &s,
        ),
        _ => printed(Category::Print, "print the current branch".into(), &s),
    }
}

fn for_each_ref(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "--format",
        "--sort",
        "--count",
        "--points-at",
        "--merged",
        "--no-merged",
        "--contains",
        "--no-contains",
        "--start-after",
        "--exclude",
    ]);
    let phrase = if a.operands.is_empty() {
        "list refs".to_string()
    } else {
        format!("list refs under {}", texts(&a.operands))
    };
    printed(Category::Read, phrase, &short("for-each-ref"))
}

fn shortlog(cx: &Cx) -> Operation {
    // `-n` is `--numbered` here, not a count.
    let values: Vec<&str> = REV_VALUES
        .iter()
        .copied()
        .filter(|f| *f != "-n")
        .chain(["--group"])
        .collect();
    let (a, after) = split(cx.args, &values);
    let o = sort(&a.operands, after);
    let revs: Vec<&Word> = o.revs.iter().chain(&o.unsure).copied().collect();
    let of = match revs.as_slice() {
        [] => String::new(),
        [r] => match range(&r.text) {
            Some((x, y, sym)) => format!(" {}", range_phrase(x, y, sym)),
            None => format!(" of {}", r.text),
        },
        many => format!(" of {}", texts(many)),
    };
    printed(
        Category::Read,
        format!("summarize the commits{of} by author"),
        &short("shortlog"),
    )
}

/// `git cherry [UPSTREAM [HEAD]]`: the commits of HEAD not yet in the upstream.
fn cherry(cx: &Cx) -> Operation {
    let a = cx.parse(&[]);
    let upstream = a
        .operands
        .first()
        .map_or("the upstream".to_string(), |w| w.text.clone());
    let head = a
        .operands
        .get(1)
        .map_or("the current branch".to_string(), |w| w.text.clone());
    printed(
        Category::Read,
        format!("list the commits of {head} not yet in {upstream}"),
        &short("cherry"),
    )
}

// ------------------------------------------------------------------ changing the repository

fn add(cx: &Cx) -> Operation {
    let (a, after) = split(
        cx.args,
        &[
            "--chmod",
            "--pathspec-from-file",
            "-U",
            "--unified",
            "--inter-hunk-context",
        ],
    );
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let s = short("add");
    if a.has(&["--refresh"]) {
        return op(Category::Other, "refresh the staging information", &s);
    }
    let tracked = a.has(&["-u", "--update"]);
    let files = shown(cx, &paths);
    if a.on(&["-n", "--dry-run"], "--no-dry-run") {
        let from = if paths.is_empty() {
            String::new()
        } else {
            format!(" from {files}")
        };
        return printed(
            Category::Find,
            format!("list what would be staged{from}"),
            &s,
        );
    }
    let phrase = if a.has(&["-N", "--intent-to-add"]) {
        format!("record that {files} will be added")
    } else if a.has(&["-p", "--patch", "-i", "--interactive"]) {
        let what = if paths.is_empty() {
            "changes".to_string()
        } else {
            files
        };
        format!("stage parts of {what} interactively")
    } else if a.has(&["-e", "--edit"]) {
        "stage changes by editing the diff".to_string()
    } else if tracked {
        match paths.as_slice() {
            [] => "stage changes to tracked files".to_string(),
            _ => format!("stage changes to tracked files in {files}"),
        }
    } else {
        match paths.as_slice() {
            [] if a.has(&["-A", "--all", "--no-ignore-removal"]) => "stage all changes".into(),
            [] => "stage changes".into(),
            [w] if w.text == "." || w.text == "./" => {
                format!("stage all changes in {}", cx.show(w))
            }
            _ => format!("stage {files}"),
        }
    };
    let notes: &[&str] = if a.has(&["-f", "--force"]) {
        &["even if ignored"]
    } else {
        &[]
    };
    op(Category::Edit, &noted(phrase, notes), &s).inputs(path_targets(cx, &paths))
}

fn commit(cx: &Cx) -> Operation {
    let (a, after) = split(
        cx.args,
        &[
            "-m",
            "--message",
            "-F",
            "--file",
            "-C",
            "--reuse-message",
            "-c",
            "--reedit-message",
            "--author",
            "--date",
            "--fixup",
            "--squash",
            "-t",
            "--template",
            "--cleanup",
            "--trailer",
            "--pathspec-from-file",
            "-U",
            "--unified",
            "--inter-hunk-context",
        ],
    );
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let s = short("commit");
    // The status formats imply `--dry-run` (`git commit --help`).
    if a.has(&[
        "--dry-run",
        "--short",
        "--porcelain",
        "--long",
        "-z",
        "--null",
    ]) {
        return printed(Category::Read, "show what would be committed".into(), &s);
    }
    let amend = a.has(&["--amend"]);
    let mut phrase = if amend {
        "amend the last commit".to_string()
    } else if a.has(&["--allow-empty"]) {
        "create an empty commit".to_string()
    } else if a.has(&["-p", "--patch", "--interactive"]) {
        "commit parts of changes chosen interactively".to_string()
    } else if !paths.is_empty() {
        format!("commit changes to {}", shown(cx, &paths))
    } else if a.has(&["-a", "--all"]) {
        "commit all changes to tracked files".to_string()
    } else {
        "commit staged changes".to_string()
    };
    if let Some(f) = a.value(&["--fixup"]) {
        phrase.push_str(&format!(" as a fixup for {}", f.text));
    } else if let Some(f) = a.value(&["--squash"]) {
        phrase.push_str(&format!(" to be squashed into {}", f.text));
    }
    let mut inputs = path_targets(cx, &paths);
    let messages = a.values(&["-m", "--message"]);
    let mut kept = false;
    if let Some(m) = messages.first() {
        phrase.push_str(&format!(": {}", message(&m.text)));
    } else if a.has(&["-F", "--file"]) {
        // `-F -` reads stdin (tree-sitter-bash drops a `-` right before `<<EOF`).
        match a.value(&["-F", "--file"]).filter(|f| f.text != "-") {
            Some(f) => {
                phrase.push_str(&format!(" with the message in {}", cx.show(f)));
                inputs.push(cx.target(f));
            }
            None => match &cx.io.stdin {
                Stdin::Text(t) => phrase.push_str(&format!(": {}", message(&t.text))),
                Stdin::File(file) => {
                    phrase.push_str(&format!(" with the message in {}", file.text));
                }
                Stdin::Pipe => phrase.push_str(" with the message from the input"),
                Stdin::Terminal => phrase.push_str(" with the message from stdin"),
            },
        }
    } else if let Some(c) = a.value(&["-C", "--reuse-message", "-c", "--reedit-message"]) {
        phrase.push_str(&format!(" with the message of {}", c.text));
    } else if amend && a.has(&["--no-edit"]) {
        kept = true;
    }
    let mut notes = Vec::new();
    if kept {
        notes.push("keeping its message");
    }
    if a.has(&["-n", "--no-verify"]) {
        notes.push("skipping hooks");
    }
    op(Category::Edit, &noted(phrase, &notes), &s).inputs(inputs)
}

/// `-b new [start]`: "create the branch new from start and switch to it".
fn create_and_switch(sub: &str, new: &Word, start: Option<&Word>) -> Operation {
    let from = start
        .map(|w| format!(" from {}", w.text))
        .unwrap_or_default();
    op(
        Category::Edit,
        &format!("create the branch {}{from} and switch to it", new.text),
        &short(sub),
    )
}

/// Switching to a branch or commit.
fn switch_to(sub: &str, target: Option<&Word>, detach: bool, force: bool) -> Operation {
    let mut phrase = match target.map(|w| w.text.as_str()) {
        Some("-") => "switch to the previous branch".to_string(),
        Some(t) => format!("switch to {t}"),
        None if detach => "detach from the current branch".to_string(),
        None => "check out the current branch".to_string(),
    };
    let mut notes = Vec::new();
    if detach && target.is_some() {
        notes.push("detached");
    }
    if force {
        notes.push("discarding local changes");
    }
    phrase = noted(phrase, &notes);
    op(Category::Navigate, &phrase, &short(sub))
}

fn checkout(cx: &Cx) -> Operation {
    let (a, after) = split(
        cx.args,
        &[
            "-b",
            "-B",
            "--orphan",
            "--conflict",
            "--pathspec-from-file",
            "-U",
            "--unified",
            "--inter-hunk-context",
        ],
    );
    let ops = &a.operands;
    if let Some(new) = a.value(&["-b", "-B", "--orphan"]) {
        return create_and_switch("checkout", new, ops.first().copied());
    }
    let patch = a.has(&["-p", "--patch"]);
    let (rev, paths): (Option<&Word>, Vec<&Word>) = match after {
        Some(after) => (ops.first().copied(), after.iter().collect()),
        // Versions of a conflict: every operand is a path.
        None if takes_side(&a) => (None, ops.clone()),
        None => match ops.as_slice() {
            [] => (None, Vec::new()),
            [one] if kind(one) == Kind::Path => (None, vec![*one]),
            [one] => (Some(*one), Vec::new()),
            [first, ..] if kind(first) == Kind::Path => (None, ops.clone()),
            [first, rest @ ..] => (Some(*first), rest.to_vec()),
        },
    };
    if patch {
        return op(
            Category::Edit,
            &patch_phrase(cx, "discard", rev, &paths),
            &short("checkout"),
        )
        .outputs(path_targets(cx, &paths));
    }
    if paths.is_empty() {
        return switch_to(
            "checkout",
            rev,
            a.has(&["-d", "--detach"]),
            a.has(&["-f", "--force"]),
        );
    }
    restore_files(cx, "checkout", &a, rev, &paths)
}

/// `--ours` / `--theirs` (`-2` / `-3`): a side of a conflict.
fn takes_side(a: &Args) -> bool {
    a.has(&["--ours", "--theirs", "-2", "-3"])
}

/// `-p`: hunks chosen interactively, from a revision or (`verb`) against the index.
fn patch_phrase(cx: &Cx, verb: &str, rev: Option<&Word>, paths: &[&Word]) -> String {
    match (rev, paths) {
        (Some(r), []) => format!("take parts of {} interactively", r.text),
        (Some(r), _) => format!(
            "take parts of {} from {} interactively",
            shown(cx, paths),
            r.text
        ),
        (None, []) => format!("{verb} parts of changes interactively"),
        (None, _) => format!(
            "{verb} parts of the changes to {} interactively",
            shown(cx, paths)
        ),
    }
}

/// Files taken from the index or a commit (`checkout -- f`, `checkout REV f`, `restore`).
fn restore_files(cx: &Cx, sub: &str, a: &Args, rev: Option<&Word>, paths: &[&Word]) -> Operation {
    let files = shown(cx, paths);
    let phrase = if a.has(&["--ours", "-2"]) {
        format!("take our version of {files}")
    } else if a.has(&["--theirs", "-3"]) {
        format!("take their version of {files}")
    } else if let Some(r) = rev {
        format!("restore {files} from {}", r.text)
    } else {
        format!("discard {}", changes_to(cx, paths))
    };
    op(Category::Edit, &phrase, &short(sub)).outputs(path_targets(cx, paths))
}

fn switch(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-c",
        "--create",
        "-C",
        "--force-create",
        "--orphan",
        "--conflict",
    ]);
    let ops = &a.operands;
    if let Some(new) = a.value(&["-c", "--create", "-C", "--force-create", "--orphan"]) {
        return create_and_switch("switch", new, ops.first().copied());
    }
    switch_to(
        "switch",
        ops.first().copied(),
        a.has(&["-d", "--detach"]),
        a.has(&["-f", "--force", "--discard-changes"]),
    )
}

fn restore(cx: &Cx) -> Operation {
    let (a, after) = split(
        cx.args,
        &[
            "-s",
            "--source",
            "--pathspec-from-file",
            "--conflict",
            "-U",
            "--unified",
            "--inter-hunk-context",
        ],
    );
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let staged = a.has(&["-S", "--staged"]);
    let worktree = a.has(&["-W", "--worktree"]) || !staged;
    let source = a.value(&["-s", "--source"]);
    let files = shown(cx, &paths);
    let s = short("restore");
    if a.has(&["-p", "--patch"]) {
        let verb = if worktree { "discard" } else { "unstage" };
        let o = op(Category::Edit, &patch_phrase(cx, verb, source, &paths), &s);
        return if worktree {
            o.outputs(path_targets(cx, &paths))
        } else {
            o
        };
    }
    if !worktree {
        // Only the staged version changes; the file on disk stays.
        let phrase = match source {
            Some(src) => format!("stage the version of {files} from {}", src.text),
            None => format!("unstage {files}"),
        };
        return op(Category::Edit, &phrase, &s);
    }
    if staged {
        let phrase = match source {
            Some(src) => format!(
                "restore {files} from {}, staged and in the working tree",
                src.text
            ),
            None => format!("unstage and discard {}", changes_to(cx, &paths)),
        };
        return op(Category::Edit, &phrase, &s).outputs(path_targets(cx, &paths));
    }
    restore_files(cx, "restore", &a, source, &paths)
}

fn branch(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "--contains",
        "--no-contains",
        "--merged",
        "--no-merged",
        "--points-at",
        "--format",
        "--sort",
        "-u",
        "--set-upstream-to",
    ]);
    let ops = &a.operands;
    let s = short("branch");
    if a.has(&["--show-current"]) {
        return printed(Category::Print, "print the current branch".into(), &s);
    }
    if a.has(&["-d", "-D", "--delete"]) {
        let noun = if ops.len() == 1 { "branch" } else { "branches" };
        let remote = if a.has(&["-r", "--remotes"]) {
            "remote-tracking "
        } else {
            ""
        };
        let force = a.has(&["-D"]) || a.has(&["-f", "--force"]);
        let notes: &[&str] = if force { &["even if not merged"] } else { &[] };
        return op(
            Category::Delete,
            &noted(format!("delete the {remote}{noun} {}", texts(ops)), notes),
            &s,
        );
    }
    if a.has(&["-m", "-M", "--move", "-c", "-C", "--copy"]) {
        let verb = if a.has(&["-c", "-C", "--copy"]) {
            "copy"
        } else {
            "rename"
        };
        let phrase = match ops.as_slice() {
            [new] => format!("{verb} the current branch to {}", new.text),
            [old, new, ..] => format!("{verb} the branch {} to {}", old.text, new.text),
            [] => format!("{verb} the current branch"),
        };
        return op(Category::Edit, &phrase, &s);
    }
    if let Some(up) = a.value(&["-u", "--set-upstream-to"]) {
        let of = ops
            .first()
            .map_or("the current branch".to_string(), |w| w.text.clone());
        return op(
            Category::Edit,
            &format!("set the upstream of {of} to {}", up.text),
            &s,
        );
    }
    if a.has(&["--edit-description"]) {
        let of = ops
            .first()
            .map_or("the current branch".to_string(), |w| w.text.clone());
        return op(Category::Edit, &format!("edit the description of {of}"), &s);
    }
    if a.has(&["--unset-upstream"]) {
        let of = ops
            .first()
            .map_or("the current branch".to_string(), |w| w.text.clone());
        return op(Category::Edit, &format!("remove the upstream of {of}"), &s);
    }
    let listing = ops.is_empty()
        || a.has(&[
            "-l",
            "--list",
            "-a",
            "--all",
            "-r",
            "--remotes",
            "--contains",
            "--no-contains",
            "--merged",
            "--no-merged",
            "--points-at",
        ]);
    if !listing {
        let phrase = match ops.as_slice() {
            [name, start, ..] if a.has(&["-f", "--force"]) => {
                format!("move the branch {} to {}", name.text, start.text)
            }
            [name, start, ..] => format!("create the branch {} at {}", name.text, start.text),
            [name] => format!("create the branch {}", name.text),
            [] => String::new(),
        };
        return op(Category::Edit, &phrase, &s);
    }
    let scope = if a.has(&["-a", "--all"]) {
        "local and remote branches"
    } else if a.has(&["-r", "--remotes"]) {
        "remote branches"
    } else {
        "branches"
    };
    let mut phrase = format!("list {scope}");
    let current =
        |v: Option<&Word>, default: &str| v.map_or(default.to_string(), |w| w.text.clone());
    if a.has(&["--contains"]) {
        phrase.push_str(&format!(
            " containing {}",
            current(a.value(&["--contains"]), "the current commit")
        ));
    }
    if a.has(&["--no-contains"]) {
        phrase.push_str(&format!(
            " not containing {}",
            current(a.value(&["--no-contains"]), "the current commit")
        ));
    }
    if a.has(&["--merged"]) {
        phrase.push_str(&format!(
            " merged into {}",
            current(a.value(&["--merged"]), "the current branch")
        ));
    }
    if a.has(&["--no-merged"]) {
        phrase.push_str(&format!(
            " not merged into {}",
            current(a.value(&["--no-merged"]), "the current branch")
        ));
    }
    if let Some(p) = a.value(&["--points-at"]) {
        phrase.push_str(&format!(" pointing at {}", p.text));
    }
    if !ops.is_empty() {
        phrase.push_str(&format!(
            " matching {}",
            list(ops.iter().map(|w| q(&w.text)).collect())
        ));
    }
    let notes: &[&str] = if a.has(&["-v", "--verbose"]) {
        &["with their last commit"]
    } else {
        &[]
    };
    printed(Category::Read, noted(phrase, notes), &s)
}

/// `--abort`, `--continue`, … of a merge, rebase, cherry-pick or revert in progress.
fn in_progress(a: &Args, noun: &str, sub: &str) -> Option<Operation> {
    let phrase = if a.has(&["--abort"]) {
        format!("abort the {noun}")
    } else if a.has(&["--continue"]) {
        format!("continue the {noun}")
    } else if a.has(&["--skip"]) {
        format!("skip the current commit of the {noun}")
    } else if a.has(&["--quit"]) {
        format!("stop the {noun}, keeping its changes")
    } else {
        return None;
    };
    Some(op(Category::Edit, &phrase, &short(sub)))
}

fn merge(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-m",
        "-F",
        "--file",
        "-s",
        "--strategy",
        "-X",
        "--strategy-option",
        "--into-name",
        "--cleanup",
    ]);
    if let Some(o) = in_progress(&a, "merge", "merge") {
        return o;
    }
    let what = match a.operands.as_slice() {
        [] => "the upstream".to_string(),
        ops => texts(ops),
    };
    let mut notes = Vec::new();
    if a.has(&["--ff-only"]) {
        notes.push("fast-forward only");
    }
    if a.has(&["--no-ff"]) {
        notes.push("with a merge commit");
    }
    if a.has(&["--squash"]) {
        notes.push("squashed, not committed");
    } else if a.has(&["--no-commit"]) {
        notes.push("without committing");
    }
    op(
        Category::Edit,
        &noted(format!("merge {what} into the current branch"), &notes),
        &short("merge"),
    )
}

fn rebase(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "--onto",
        "-s",
        "--strategy",
        "-X",
        "--strategy-option",
        "-x",
        "--exec",
        "-C",
        "--whitespace",
        "--empty",
    ]);
    if let Some(o) = in_progress(&a, "rebase", "rebase") {
        return o;
    }
    if a.has(&["--edit-todo"]) {
        return op(Category::Edit, "edit the rebase plan", &short("rebase"));
    }
    if a.has(&["--show-current-patch"]) {
        return printed(
            Category::Read,
            "show the patch the rebase stopped at".into(),
            &short("rebase"),
        );
    }
    let ops = &a.operands;
    let root = a.has(&["--root"]);
    let phrase = match (a.value(&["--onto"]), ops.as_slice()) {
        // `--root [BRANCH]`: no upstream, every commit of the branch.
        (onto, ops) if root => {
            let of = ops
                .first()
                .map_or("the current branch".to_string(), |w| w.text.clone());
            let onto = onto
                .map(|w| format!(" onto {}", w.text))
                .unwrap_or_default();
            format!("rebase all commits of {of}{onto}")
        }
        (Some(onto), [upstream, branch, ..]) => format!(
            "rebase the commits of {} after {} onto {}",
            branch.text, upstream.text, onto.text
        ),
        (Some(onto), [upstream]) => {
            format!(
                "rebase the commits after {} onto {}",
                upstream.text, onto.text
            )
        }
        (Some(onto), []) => format!("rebase the current branch onto {}", onto.text),
        (None, []) => "rebase the current branch onto its upstream".into(),
        (None, [upstream]) => format!("rebase the current branch onto {}", upstream.text),
        (None, [upstream, branch, ..]) => {
            format!("rebase {} onto {}", branch.text, upstream.text)
        }
    };
    let mut notes = Vec::new();
    if a.has(&["-i", "--interactive"]) {
        notes.push("interactively");
    }
    if a.has(&["--keep-base"]) {
        notes.push("keeping its base");
    }
    op(Category::Edit, &noted(phrase, &notes), &short("rebase"))
}

/// `HEAD~3`, `HEAD^`, `@~`: how many commits back from HEAD.
fn commits_back(t: &str) -> Option<usize> {
    let rest = t.strip_prefix("HEAD").or_else(|| t.strip_prefix('@'))?;
    if !rest.is_empty() && rest.chars().all(|c| c == '^') {
        return Some(rest.len());
    }
    let n = rest.strip_prefix('~')?;
    if n.is_empty() {
        return Some(1);
    }
    n.parse().ok()
}

fn reset(cx: &Cx) -> Operation {
    let (a, after) = split(
        cx.args,
        &[
            "--pathspec-from-file",
            "-U",
            "--unified",
            "--inter-hunk-context",
        ],
    );
    let s = short("reset");
    let (rev, paths): (Option<&Word>, Vec<&Word>) = match after {
        Some(after) => (a.operands.first().copied(), after.iter().collect()),
        None => {
            let o = sort(&a.operands, None);
            let mut revs: Vec<&Word> = o.revs.iter().chain(&o.unsure).copied().collect();
            let rev = (!revs.is_empty()).then(|| revs.remove(0));
            (rev, revs.into_iter().chain(o.paths).collect())
        }
    };
    let from_head = rev.is_none_or(|r| matches!(r.text.as_str(), "HEAD" | "@"));
    // `-p`: hunks of the staged changes, chosen interactively; HEAD never moves.
    if a.has(&["-p", "--patch"]) {
        let what = if paths.is_empty() {
            "changes".to_string()
        } else {
            shown(cx, &paths)
        };
        let mut phrase = format!("unstage parts of {what} interactively");
        if let Some(r) = rev.filter(|_| !from_head) {
            phrase.push_str(&format!(", taking them from {}", r.text));
        }
        return op(Category::Edit, &phrase, &s);
    }
    if !paths.is_empty() {
        let files = shown(cx, &paths);
        let phrase = match rev.map(|r| r.text.as_str()) {
            None | Some("HEAD" | "@") => format!("unstage {files}"),
            Some(r) => format!("reset the staged {files} to {r}"),
        };
        return op(Category::Edit, &phrase, &s);
    }
    let target = rev
        .map(|r| r.text.as_str())
        .filter(|t| !matches!(*t, "HEAD" | "@"));
    let back = target.and_then(commits_back);
    let last = |n: usize, its: &str, their: &str| match n {
        1 => format!("the last commit{its}"),
        n => format!("the last {n} commits{their}"),
    };
    let phrase = if a.has(&["--hard"]) {
        match (target, back) {
            (None, _) => "discard all uncommitted changes".to_string(),
            (_, Some(n)) => format!("drop {} and all uncommitted changes", last(n, "", "")),
            (Some(t), None) => {
                format!("reset the current branch to {t}, discarding all uncommitted changes")
            }
        }
    } else if a.has(&["--soft"]) {
        match (target, back) {
            (None, _) => "keep the current commit (nothing to reset)".to_string(),
            (_, Some(n)) => format!(
                "undo {}",
                last(
                    n,
                    ", keeping its changes staged",
                    ", keeping their changes staged"
                )
            ),
            (Some(t), None) => {
                format!("reset the current branch to {t}, keeping the changes staged")
            }
        }
    } else if a.has(&["--keep", "--merge"]) {
        match (target, back) {
            (None, _) => "reset the merge state, keeping local changes".to_string(),
            (_, Some(n)) => format!("undo {}, keeping local changes", last(n, "", "")),
            (Some(t), None) => format!("reset the current branch to {t}, keeping local changes"),
        }
    } else {
        match (target, back) {
            (None, _) => "unstage all changes".to_string(),
            (_, Some(n)) => format!(
                "undo {}",
                last(n, ", keeping its changes", ", keeping their changes")
            ),
            (Some(t), None) => format!("reset the current branch to {t}, keeping the changes"),
        }
    };
    op(Category::Edit, &phrase, &s)
}

fn stash(cx: &Cx) -> Option<Operation> {
    let first = cx.args.first();
    let action = match first.map(|w| w.text.as_str()) {
        None => "push",
        Some(t) if t.starts_with('-') => "push",
        Some(t) => t,
    };
    let explicit = first.is_some_and(|w| w.text == action);
    let rest = if explicit { &cx.args[1..] } else { cx.args };
    let s = if explicit {
        format!("git stash {action}")
    } else {
        short("stash")
    };
    let which = |a: &Args| {
        a.operands
            .first()
            .map_or("the latest stash".to_string(), |w| w.text.clone())
    };
    Some(match action {
        "push" | "save" => {
            let (a, after) = split(rest, &["-m", "--message", "--pathspec-from-file"]);
            let (paths, msg): (Vec<&Word>, Option<String>) = if action == "save" {
                let words: Vec<&str> = a.operands.iter().map(|w| w.text.as_str()).collect();
                (Vec::new(), (!words.is_empty()).then(|| words.join(" ")))
            } else {
                (
                    a.operands
                        .iter()
                        .copied()
                        .chain(after.unwrap_or_default())
                        .collect(),
                    a.value(&["-m", "--message"]).map(|w| w.text.clone()),
                )
            };
            let mut phrase = if a.has(&["-p", "--patch"]) {
                "stash parts of changes interactively".to_string()
            } else if !paths.is_empty() {
                format!("stash {}", changes_to(cx, &paths))
            } else if a.has(&["-S", "--staged"]) {
                "stash staged changes".to_string()
            } else {
                "stash uncommitted changes".to_string()
            };
            if a.has(&["-a", "--all"]) {
                phrase.push_str(", including untracked and ignored files");
            } else if a.has(&["-u", "--include-untracked"]) {
                phrase.push_str(", including untracked files");
            }
            let notes: &[&str] = if a.has(&["-k", "--keep-index"]) {
                &["keeping them staged"]
            } else {
                &[]
            };
            phrase = noted(phrase, notes);
            if let Some(m) = msg {
                phrase.push_str(&format!(": {}", message(&m)));
            }
            op(Category::Edit, &phrase, &s)
        }
        "pop" | "apply" => {
            let a = Args::parse(rest, &[]);
            let drop = if action == "pop" { " and drop it" } else { "" };
            let notes: &[&str] = if a.has(&["--index"]) {
                &["restoring what was staged"]
            } else {
                &[]
            };
            op(
                Category::Edit,
                &noted(format!("apply {}{drop}", which(&a)), notes),
                &s,
            )
        }
        "list" => printed(Category::Read, "list stashes".into(), &s),
        "show" => {
            let a = Args::parse(rest, &[]);
            let phrase = if a.has(&["--name-only", "--name-status"]) {
                format!("list the files changed in {}", which(&a))
            } else {
                format!("show the changes in {}", which(&a))
            };
            printed(Category::Read, phrase, &s)
        }
        "drop" => {
            let a = Args::parse(rest, &[]);
            op(Category::Delete, &format!("delete {}", which(&a)), &s)
        }
        "clear" => op(Category::Delete, "delete all stashes", &s),
        "create" => printed(
            Category::Print,
            "create a stash commit of the uncommitted changes and print its hash".into(),
            &s,
        ),
        "branch" => {
            let a = Args::parse(rest, &[]);
            let name = a.operands.first()?.text.clone();
            let from = a
                .operands
                .get(1)
                .map_or("the latest stash".to_string(), |w| w.text.clone());
            op(
                Category::Edit,
                &format!("create the branch {name} from {from}"),
                &s,
            )
        }
        _ => return None,
    })
}

fn tag(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-m",
        "--message",
        "-F",
        "--file",
        "-u",
        "--local-user",
        "--sort",
        "--points-at",
        "--contains",
        "--no-contains",
        "--merged",
        "--no-merged",
        "--format",
        "--cleanup",
    ]);
    let ops = &a.operands;
    let s = short("tag");
    if a.has(&["-d", "--delete"]) {
        let noun = if ops.len() == 1 { "tag" } else { "tags" };
        return op(
            Category::Delete,
            &format!("delete the {noun} {}", texts(ops)),
            &s,
        );
    }
    if a.has(&["-v", "--verify"]) {
        return printed(
            Category::Other,
            format!("verify the tag {}", texts(ops)),
            &s,
        );
    }
    let listing = ops.is_empty()
        || a.has(&[
            "-l",
            "--list",
            "--points-at",
            "--contains",
            "--no-contains",
            "--merged",
            "--no-merged",
        ]);
    if listing {
        let mut phrase = "list tags".to_string();
        if !ops.is_empty() {
            phrase.push_str(&format!(
                " matching {}",
                list(ops.iter().map(|w| q(&w.text)).collect())
            ));
        }
        if let Some(p) = a.value(&["--points-at"]) {
            phrase.push_str(&format!(" pointing at {}", p.text));
        }
        if a.has(&["--contains"]) {
            let c = a
                .value(&["--contains"])
                .map_or("the current commit".to_string(), |w| w.text.clone());
            phrase.push_str(&format!(" containing {c}"));
        }
        if let Some(m) = a.value(&["--merged"]) {
            phrase.push_str(&format!(" merged into {}", m.text));
        }
        return printed(Category::Read, phrase, &s);
    }
    let annotated = a.has(&[
        "-a",
        "--annotate",
        "-s",
        "--sign",
        "-u",
        "--local-user",
        "-m",
        "--message",
        "-F",
        "--file",
    ]);
    let kind = if annotated { "annotated tag" } else { "tag" };
    let mut phrase = format!("create the {kind} {}", ops[0].text);
    if let Some(at) = ops.get(1) {
        phrase.push_str(&format!(" at {}", at.text));
    }
    if a.has(&["-f", "--force"]) {
        phrase.push_str(" (replacing an existing one)");
    }
    if let Some(m) = a.value(&["-m", "--message"]) {
        phrase.push_str(&format!(": {}", message(&m.text)));
    } else if let Some(f) = a.value(&["-F", "--file"]) {
        phrase.push_str(&format!(" with the message in {}", cx.show(f)));
    }
    op(Category::Edit, &phrase, &s)
}

fn remote(cx: &Cx) -> Option<Operation> {
    let Some(pos) = cx.args.iter().position(|w| !w.text.starts_with('-')) else {
        let a = cx.parse(&[]);
        let notes: &[&str] = if a.has(&["-v", "--verbose"]) {
            &["with their URLs"]
        } else {
            &[]
        };
        return Some(printed(
            Category::Read,
            noted("list remotes".into(), notes),
            &short("remote"),
        ));
    };
    let action = cx.args[pos].text.as_str();
    let a = Args::parse(&cx.args[pos + 1..], &["-t", "-m"]);
    let ops = &a.operands;
    let s = format!("git remote {action}");
    let name = |i: usize| ops.get(i).map_or(String::new(), |w| w.text.clone());
    Some(match action {
        "add" => {
            let fetch = if a.has(&["-f", "--fetch"]) {
                " and fetch from it"
            } else {
                ""
            };
            op(
                Category::Edit,
                &format!("add the remote {} ({}){fetch}", name(0), name(1)),
                &s,
            )
        }
        "remove" | "rm" => op(
            Category::Delete,
            &format!("remove the remote {}", name(0)),
            &s,
        ),
        "rename" => op(
            Category::Edit,
            &format!("rename the remote {} to {}", name(0), name(1)),
            &s,
        ),
        "set-url" => {
            let push = if a.has(&["--push"]) { "push " } else { "" };
            let phrase = if a.has(&["--delete"]) {
                format!("remove the {push}URL {} from {}", name(1), name(0))
            } else if a.has(&["--add"]) {
                format!("add the {push}URL {} to {}", name(1), name(0))
            } else {
                format!("set the {push}URL of {} to {}", name(0), name(1))
            };
            op(Category::Edit, &phrase, &s)
        }
        "set-branches" => op(
            Category::Edit,
            &format!("set the branches tracked from {}", name(0)),
            &s,
        ),
        "get-url" => printed(Category::Print, format!("print the URL of {}", name(0)), &s),
        "show" => printed(
            Category::Read,
            format!("show details of the remote {}", name(0)),
            &s,
        ),
        "prune" if a.on(&["-n", "--dry-run"], "--no-dry-run") => printed(
            Category::Read,
            format!("list the branches of {} that would be pruned", texts(ops)),
            &s,
        ),
        "prune" => op(
            Category::Edit,
            &format!("forget deleted branches of {}", texts(ops)),
            &s,
        ),
        "set-head" => {
            let phrase = if a.has(&["-d", "--delete"]) {
                format!("remove the default branch of {}", name(0))
            } else if a.has(&["-a", "--auto"]) {
                format!("look up the default branch of {}", name(0))
            } else {
                format!("set the default branch of {} to {}", name(0), name(1))
            };
            op(Category::Edit, &phrase, &s)
        }
        "update" => {
            let from = if ops.is_empty() {
                "all remotes".to_string()
            } else {
                texts(ops)
            };
            let notes: &[&str] = if a.has(&["-p", "--prune"]) {
                &["pruning deleted branches"]
            } else {
                &[]
            };
            op(
                Category::Fetch,
                &noted(format!("fetch changes from {from}"), notes),
                &s,
            )
        }
        _ => return None,
    })
}

fn rm(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, &["--pathspec-from-file"]);
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let files = shown(cx, &paths);
    let s = short("rm");
    let one = paths.len() == 1;
    if a.has(&["--cached"]) {
        let keeping = if one {
            "keeping the file"
        } else {
            "keeping the files"
        };
        return op(
            Category::Edit,
            &format!("stop tracking {files} ({keeping})"),
            &s,
        );
    }
    if a.on(&["-n", "--dry-run"], "--no-dry-run") {
        return printed(
            Category::Find,
            format!("list which of {files} would be deleted"),
            &s,
        );
    }
    let rec = if a.has(&["-r"]) {
        " (with everything inside)"
    } else {
        ""
    };
    let it = if one { "it" } else { "them" };
    let kept: Vec<&Word> = paths.iter().filter(|w| is_file_path(w)).copied().collect();
    op(
        Category::Delete,
        &format!("delete {files}{rec} and stop tracking {it}"),
        &s,
    )
    .outputs(cx.deleted_targets(&kept))
}

fn mv(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, &[]);
    let words: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let s = short("mv");
    let Some((dest, sources)) = words.split_last() else {
        return op(Category::Move, "move files", &s);
    };
    let parent = |p: &str| {
        p.trim_end_matches('/')
            .rsplit_once('/')
            .map_or(String::new(), |(d, _)| d.to_string())
    };
    let rename = sources.len() == 1
        && !dest.text.ends_with('/')
        && parent(&dest.text) == parent(&sources[0].text);
    let verb = if rename { "rename" } else { "move" };
    if a.on(&["-n", "--dry-run"], "--no-dry-run") {
        let gerund = if rename { "renaming" } else { "moving" };
        return printed(
            Category::Read,
            format!(
                "check what {gerund} {} to {} would do",
                shown(cx, sources),
                cx.show(dest)
            ),
            &s,
        );
    }
    let inputs = cx.targets(sources);
    let mut outputs = vec![cx.target(dest)];
    outputs.extend(inputs.iter().cloned());
    op(
        Category::Move,
        &format!("{verb} {} to {}", shown(cx, sources), cx.show(dest)),
        &s,
    )
    .inputs(inputs)
    .outputs(outputs)
}

fn worktree(cx: &Cx) -> Option<Operation> {
    let action = cx.args.first()?.text.as_str();
    let rest = &cx.args[1..];
    let s = format!("git worktree {action}");
    Some(match action {
        "add" => {
            let a = Args::parse(rest, &["-b", "-B", "--reason"]);
            let dir = a.operands.first()?;
            let commit = a.operands.get(1);
            let mut phrase = format!("create a worktree at {}", cx.show(dir));
            if let Some(new) = a.value(&["-b", "-B"]) {
                phrase.push_str(&format!(" on the new branch {}", new.text));
                if let Some(c) = commit {
                    phrase.push_str(&format!(" from {}", c.text));
                }
            } else if a.has(&["-d", "--detach"]) {
                let at = commit.map_or("the current commit".to_string(), |c| c.text.clone());
                phrase.push_str(&format!(" on {at} (detached)"));
            } else if let Some(c) = commit {
                phrase.push_str(&format!(" on {}", c.text));
            }
            op(Category::Write, &phrase, &s).outputs(vec![cx.target(dir)])
        }
        "remove" => {
            let a = Args::parse(rest, &[]);
            let dir = a.operands.first()?;
            let notes: &[&str] = if a.has(&["-f", "--force"]) {
                &["even with changes"]
            } else {
                &[]
            };
            op(
                Category::Delete,
                &noted(format!("remove the worktree {}", cx.show(dir)), notes),
                &s,
            )
            .outputs(vec![cx.target(dir)])
        }
        "list" => printed(Category::Read, "list worktrees".into(), &s),
        "prune" if Args::parse(rest, &["--expire"]).on(&["-n", "--dry-run"], "--no-dry-run") => {
            printed(
                Category::Read,
                "list records of deleted worktrees that would be cleaned up".into(),
                &s,
            )
        }
        "prune" => op(Category::Other, "clean up records of deleted worktrees", &s),
        "move" => {
            let a = Args::parse(rest, &[]);
            let [from, to, ..] = a.operands.as_slice() else {
                return None;
            };
            op(
                Category::Move,
                &format!("move the worktree {} to {}", cx.show(from), cx.show(to)),
                &s,
            )
            .inputs(vec![cx.target(from)])
            .outputs(vec![cx.target(to), cx.target(from)])
        }
        "lock" | "unlock" => {
            let a = Args::parse(rest, &["--reason"]);
            let dir = a.operands.first()?;
            op(
                Category::Other,
                &format!("{action} the worktree {}", cx.show(dir)),
                &s,
            )
        }
        "repair" => op(Category::Other, "repair the worktree records", &s),
        _ => return None,
    })
}

/// `cherry-pick` and `revert`.
fn pick(cx: &Cx, sub: &str) -> Operation {
    let a = cx.parse(&[
        "-m",
        "--mainline",
        "--strategy",
        "-X",
        "--strategy-option",
        "--cleanup",
        "--empty",
    ]);
    if let Some(o) = in_progress(&a, sub, sub) {
        return o;
    }
    let ops = &a.operands;
    let commits = match ops.as_slice() {
        [] => "commits".to_string(),
        [r] => match range(&r.text) {
            Some((x, y, sym)) => format!("the commits {}", range_phrase(x, y, sym)),
            None => format!("commit {}", r.text),
        },
        many => format!("commits {}", texts(many)),
    };
    let no_commit = a.has(&["-n", "--no-commit"]);
    let phrase = if sub == "revert" {
        if no_commit {
            format!("undo the changes of {commits} (without committing)")
        } else if ops.len() == 1 && range(&ops[0].text).is_none() {
            format!("undo {commits} with a new commit")
        } else {
            format!("undo {commits} with new commits")
        }
    } else {
        let notes: &[&str] = if no_commit {
            &["without committing"]
        } else {
            &[]
        };
        noted(format!("apply {commits} to the current branch"), notes)
    };
    op(Category::Edit, &phrase, &short(sub))
}

fn clean(cx: &Cx) -> Operation {
    let (a, after) = split(cx.args, &["-e", "--exclude"]);
    let paths: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect();
    let dot = word(cx, ".");
    let places: Vec<&Word> = if paths.is_empty() { vec![&dot] } else { paths };
    let (what, condition) = if a.has(&["-X"]) {
        ("ignored files", "ignored")
    } else if a.has(&["-x"]) {
        ("untracked and ignored files", "untracked or ignored")
    } else {
        ("untracked files", "untracked")
    };
    let folders = a.has(&["-d"]);
    let what = if folders {
        format!("{what} and folders")
    } else {
        what.to_string()
    };
    let where_ = shown(cx, &places);
    let s = short("clean");
    if a.on(&["-n", "--dry-run"], "--no-dry-run") {
        return printed(
            Category::Find,
            format!("list {what} that would be deleted in {where_}"),
            &s,
        );
    }
    let outputs = places
        .iter()
        .map(|w| {
            Target::Matching(Matching {
                path: w.text.clone(),
                resolved: path::join(cx.cwd(), &w.text),
                dynamic: w.dynamic,
                patterns: Vec::new(),
                file_type: (!folders).then(|| "file".to_string()),
                recursive: true,
                conditions: vec![condition.to_string()],
            })
        })
        .collect();
    let notes: &[&str] = if a.has(&["-i", "--interactive"]) {
        &["interactively"]
    } else {
        &[]
    };
    op(
        Category::Delete,
        &noted(format!("delete {what} in {where_}"), notes),
        &s,
    )
    .outputs(outputs)
}

fn config(cx: &Cx) -> Option<Operation> {
    let a = cx.parse(&[
        "-f",
        "--file",
        "--blob",
        "--type",
        "--default",
        "--comment",
        "--value",
        "--url",
    ]);
    let mut ops: Vec<&Word> = a.operands.clone();
    // `git config get|set|… NAME …` (git 2.46); a key has a dot, these words have none.
    let action = match ops.first().map(|w| w.text.as_str()) {
        Some(
            t @ ("get" | "set" | "unset" | "list" | "edit" | "rename-section" | "remove-section"),
        ) => {
            ops.remove(0);
            Some(t)
        }
        _ => None,
    };
    let mut scope = String::new();
    let file = a.value(&["-f", "--file"]);
    if let Some(f) = file {
        scope.push_str(&format!(" in {}", cx.show(f)));
    }
    if a.has(&["--global"]) {
        scope.push_str(" (global)");
    } else if a.has(&["--system"]) {
        scope.push_str(" (system)");
    }
    let s = short("config");
    let key = ops.first().map(|w| w.text.clone());
    let value = ops.get(1).map(|w| w.text.clone());
    let action = match action {
        Some("get") if a.has(&["--url"]) => "get-urlmatch",
        Some("get") if a.has(&["--regexp"]) => "get-regexp",
        Some(t) => t,
        None if a.has(&["-l", "--list"]) => "list",
        None if a.has(&["--unset", "--unset-all"]) => "unset",
        None if a.has(&["--remove-section"]) => "remove-section",
        None if a.has(&["--rename-section"]) => "rename-section",
        None if a.has(&["--get-regexp"]) => "get-regexp",
        None if a.has(&["--get-urlmatch"]) => "get-urlmatch",
        None if a.has(&["--get-color", "--get-colorbool"]) => "get",
        None if a.has(&["--add"]) => "add",
        None if a.has(&["-e", "--edit"]) => "edit",
        None if a.has(&["--get", "--get-all"]) || ops.len() == 1 => "get",
        None if ops.len() >= 2 => "set",
        None => return None,
    };
    let reads = |category: Category, phrase: String| {
        printed(category, phrase, &s).inputs(file.map(|f| vec![cx.target(f)]).unwrap_or_default())
    };
    let writes = |category: Category, phrase: String| {
        op(category, &phrase, &s).outputs(file.map(|f| vec![cx.target(f)]).unwrap_or_default())
    };
    Some(match action {
        "list" => reads(Category::Read, format!("list the config{scope}")),
        "get" => reads(
            Category::Print,
            format!("print the config value {}{scope}", key?),
        ),
        "get-regexp" => reads(
            Category::Print,
            format!("print the config values matching {}{scope}", q(&key?)),
        ),
        "get-urlmatch" => {
            let url = a.value(&["--url"]).map(|w| w.text.clone()).or(value);
            reads(
                Category::Print,
                format!("print the config value {} for {}{scope}", key?, url?),
            )
        }
        "edit" => writes(Category::Edit, format!("edit the config{scope}")),
        "unset" => writes(
            Category::Edit,
            format!("remove the config value {}{scope}", key?),
        ),
        "remove-section" => writes(
            Category::Delete,
            format!("remove the config section {}{scope}", key?),
        ),
        "rename-section" => writes(
            Category::Edit,
            format!("rename the config section {} to {}{scope}", key?, value?),
        ),
        "add" => writes(
            Category::Edit,
            format!("add {} to the config value {}{scope}", q(&value?), key?),
        ),
        _ => writes(
            Category::Edit,
            format!("set the config value {} to {}{scope}", key?, q(&value?)),
        ),
    })
}

fn init(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-b",
        "--initial-branch",
        "--template",
        "--separate-git-dir",
        "--object-format",
        "--ref-format",
    ]);
    let dir = a.operands.first().copied();
    let place = dir.map_or_else(|| cx.here(), |w| cx.show(w));
    let bare = if a.has(&["--bare"]) { "bare " } else { "" };
    let mut phrase = format!("create a {bare}git repository in {place}");
    if let Some(b) = a.value(&["-b", "--initial-branch"]) {
        phrase.push_str(&format!(" (first branch {})", b.text));
    }
    op(Category::Write, &phrase, &short("init"))
        .outputs(dir.map(|w| vec![cx.target(w)]).unwrap_or_default())
}

fn apply(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-p",
        "-C",
        "--exclude",
        "--include",
        "--directory",
        "--whitespace",
        "--build-fake-ancestor",
    ]);
    let patches = &a.operands;
    let s = short("apply");
    let name = if patches.is_empty() {
        match &cx.io.stdin {
            Stdin::File(f) => f.text.clone(),
            Stdin::Text(_) => "the given patch".into(),
            _ => "the patch from the input".into(),
        }
    } else {
        shown(cx, patches)
    };
    let what = if patches.is_empty() && !matches!(cx.io.stdin, Stdin::File(_)) {
        name.clone()
    } else if patches.len() > 1 {
        format!("the patches {name}")
    } else {
        format!("the patch {name}")
    };
    let inputs = cx.inputs(patches);
    let reverse = a.has(&["-R", "--reverse"]);
    if a.has(&["--check"]) {
        let verb = if reverse {
            "can be reversed"
        } else {
            "applies"
        };
        return op(Category::Other, &format!("check whether {name} {verb}"), &s).inputs(inputs);
    }
    if a.has(&["--stat", "--numstat", "--summary"]) && !a.has(&["--apply"]) {
        return printed(Category::Read, format!("summarize {what}"), &s).inputs(inputs);
    }
    let mut phrase = if reverse {
        format!("reverse {what}")
    } else {
        format!("apply {what}")
    };
    if a.has(&["--cached"]) {
        phrase.push_str(" to the staged changes only");
    } else if a.has(&["--index"]) {
        phrase.push_str(" to the files and the staged changes");
    }
    let notes: &[&str] = if a.has(&["-3", "--3way"]) {
        &["with a three-way merge"]
    } else {
        &[]
    };
    op(Category::Edit, &noted(phrase, notes), &s).inputs(inputs)
}

fn bisect(cx: &Cx) -> Option<Operation> {
    let action = cx.args.first()?.text.as_str();
    let rest = &cx.args[1..];
    let s = format!("git bisect {action}");
    let revs = || {
        if rest.is_empty() {
            "the current commit".to_string()
        } else {
            list(rest.iter().map(|w| w.text.clone()).collect())
        }
    };
    let phrase = match action {
        "start" => "start a bisect".to_string(),
        "good" | "bad" | "new" | "old" => format!("mark {} as {action}", revs()),
        "skip" => format!("skip {} in the bisect", revs()),
        "reset" => "end the bisect".into(),
        "run" => {
            let cmd: Vec<&str> = rest.iter().map(|w| w.text.as_str()).collect();
            format!("find the first bad commit by running {}", q(&cmd.join(" ")))
        }
        "log" => return Some(printed(Category::Read, "show the bisect log".into(), &s)),
        "visualize" | "view" => {
            return Some(printed(
                Category::Read,
                "show the commits left to test".into(),
                &s,
            ));
        }
        "replay" => format!("replay the bisect log {}", revs()),
        _ => return None,
    };
    Some(op(Category::Other, &phrase, &s))
}

// ------------------------------------------------------------------ network

/// A dry run of a network operation: "check what pushing main to origin would do".
fn dry_run(phrase: &str, sub: &str) -> Operation {
    let (verb, rest) = phrase.split_once(' ').unwrap_or((phrase, ""));
    let gerund = match verb {
        "push" => "pushing",
        "force-push" => "force-pushing",
        "delete" => "deleting",
        "mirror" => "mirroring",
        "fetch" => "fetching",
        "pull" => "pulling",
        v => v,
    };
    op(
        Category::Other,
        &format!("check what {gerund} {rest} would do"),
        &short(sub),
    )
}

fn push(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "--repo",
        "-o",
        "--push-option",
        "--receive-pack",
        "--exec",
        "--recurse-submodules",
    ]);
    let ops = &a.operands;
    let remote = ops.first().copied();
    let refs = ops.get(1..).unwrap_or_default();
    let to = remote.map_or(String::new(), |r| format!(" to {}", r.text));
    let on = remote.map_or(" on the remote".to_string(), |r| format!(" on {}", r.text));
    let lease = a.has(&["--force-with-lease"]);
    let force = lease || a.has(&["-f", "--force"]) || refs.iter().any(|w| w.text.starts_with('+'));
    let verb = if force { "force-push" } else { "push" };
    let deleted: Vec<&str> = refs
        .iter()
        .filter_map(|w| w.text.strip_prefix(':'))
        .filter(|d| !d.is_empty())
        .collect();
    let phrase = if a.has(&["-d", "--delete"]) {
        format!("delete {}{on}", texts(refs))
    } else if !refs.is_empty() && deleted.len() == refs.len() {
        format!(
            "delete {}{on}",
            list(deleted.iter().map(|d| d.to_string()).collect())
        )
    } else {
        let specs: Vec<&str> = refs
            .iter()
            .map(|w| w.text.trim_start_matches('+'))
            .collect();
        match specs.as_slice() {
            [] if a.has(&["--tags"]) => format!("{verb} all tags{to}"),
            [] if a.has(&["--all", "--branches"]) => format!("{verb} all branches{to}"),
            [] if a.has(&["--mirror"]) => format!("mirror all refs{to}"),
            [] => format!("{verb} the current branch{to}"),
            [":"] => format!("{verb} matching branches{to}"),
            [one] => match one.split_once(':') {
                Some((src, dst)) if src != dst => format!("{verb} {src} to {dst}{on}"),
                Some((src, _)) => format!("{verb} {src}{to}"),
                None => format!("{verb} {one}{to}"),
            },
            many => format!(
                "{verb} {}{to}",
                list(many.iter().map(|s| s.to_string()).collect())
            ),
        }
    };
    if a.on(&["-n", "--dry-run"], "--no-dry-run") {
        return dry_run(&phrase, "push");
    }
    let mut notes = Vec::new();
    if lease {
        notes.push("only if unchanged there");
    }
    if a.has(&["-u", "--set-upstream"]) {
        notes.push("and track it");
    }
    if a.has(&["--follow-tags"]) {
        notes.push("with their tags");
    }
    if a.has(&["--prune"]) {
        notes.push("deleting remote branches gone here");
    }
    if a.has(&["--no-verify"]) {
        notes.push("skipping hooks");
    }
    op(Category::Send, &noted(phrase, &notes), &short("push")).outputs(url_targets(remote))
}

fn pull(cx: &Cx) -> Operation {
    // `-j` is listed as `-j[=<n>]`, but pull hands it to fetch, which takes the next word.
    let a = cx.parse(&[
        "-s",
        "--strategy",
        "-X",
        "--strategy-option",
        "--cleanup",
        "--depth",
        "--deepen",
        "--shallow-since",
        "--shallow-exclude",
        "--upload-pack",
        "-j",
        "--jobs",
        "--negotiation-tip",
        "--refmap",
        "-o",
        "--server-option",
    ]);
    let ops = &a.operands;
    let remote = ops.first().copied();
    let phrase = match ops.as_slice() {
        [] => "pull changes into the current branch".to_string(),
        [r] => format!("pull changes from {}", r.text),
        [r, refs @ ..] => format!("pull {} from {}", texts(refs), r.text),
    };
    let mut notes = Vec::new();
    let rebase = a.has(&["-r", "--rebase"])
        && a.value(&["--rebase"])
            .is_none_or(|v| v.text != "false" && v.text != "no");
    if rebase {
        notes.push("rebasing local commits");
    }
    if a.on(&["--dry-run"], "--no-dry-run") {
        return dry_run(&phrase, "pull");
    }
    if a.has(&["--ff-only"]) {
        notes.push("fast-forward only");
    }
    if a.has(&["--squash"]) {
        notes.push("squashed, not committed");
    } else if a.has(&["--no-commit"]) {
        notes.push("without committing");
    }
    if a.has(&["-p", "--prune"]) {
        notes.push("pruning deleted branches");
    }
    op(Category::Fetch, &noted(phrase, &notes), &short("pull")).inputs(url_targets(remote))
}

fn fetch(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "--depth",
        "--deepen",
        "--shallow-since",
        "--shallow-exclude",
        "-j",
        "--jobs",
        "--upload-pack",
        "--negotiation-tip",
        "--refmap",
        "-o",
        "--server-option",
        "--filter",
    ]);
    let ops = &a.operands;
    let remote = ops.first().copied();
    let phrase = if a.has(&["--all"]) {
        "fetch changes from all remotes".to_string()
    } else if a.has(&["-m", "--multiple"]) {
        format!("fetch changes from {}", texts(ops))
    } else {
        match ops.as_slice() {
            [] => "fetch changes from the remote".to_string(),
            [r] => format!("fetch changes from {}", r.text),
            [r, refs @ ..] => format!("fetch {} from {}", texts(refs), r.text),
        }
    };
    if a.on(&["--dry-run"], "--no-dry-run") {
        return dry_run(&phrase, "fetch");
    }
    let mut notes = Vec::new();
    if a.has(&["-t", "--tags"]) {
        notes.push("with tags");
    }
    if a.has(&["-p", "--prune"]) {
        notes.push("pruning deleted branches");
    }
    if a.has(&["-P", "--prune-tags"]) {
        notes.push("pruning deleted tags");
    }
    if a.has(&["--unshallow"]) {
        notes.push("with the full history");
    }
    op(Category::Fetch, &noted(phrase, &notes), &short("fetch")).inputs(url_targets(remote))
}

/// The folder `git clone URL` creates: the last part of the URL without `.git`.
pub(super) fn clone_dir(url: &Word) -> Option<String> {
    if url.dynamic {
        return None;
    }
    let t = url.text.trim_end_matches('/');
    let t = t.strip_suffix("/.git").unwrap_or(t);
    let name = t.rsplit(['/', ':']).next()?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    let name = name.strip_suffix(".bundle").unwrap_or(name);
    (!name.is_empty() && name != "." && name != "..").then(|| name.to_string())
}

fn clone(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-b",
        "--branch",
        "--depth",
        "-o",
        "--origin",
        "-c",
        "--config",
        "--reference",
        "--reference-if-able",
        "-j",
        "--jobs",
        "-u",
        "--upload-pack",
        "--template",
        "--separate-git-dir",
        "--shallow-since",
        "--shallow-exclude",
        "--filter",
        "--bundle-uri",
        "--revision",
        "--server-option",
        "--ref-format",
    ]);
    let s = short("clone");
    let Some(url) = a.operands.first().copied() else {
        return op(Category::Fetch, "clone a repository", &s);
    };
    let derived = clone_dir(url).map(|d| word(cx, &d));
    let dir = a.operands.get(1).copied().or(derived.as_ref());
    let mut phrase = format!("clone {}", url.text);
    if let Some(d) = dir {
        phrase.push_str(&format!(" into {}", cx.show(d)));
    }
    let mut notes = Vec::new();
    let branch = a
        .value(&["-b", "--branch"])
        .map(|b| format!("branch {}", b.text));
    if let Some(b) = &branch {
        notes.push(b.as_str());
    }
    let depth = a.value(&["--depth"]).map(|d| match d.text.as_str() {
        "1" => "only the last commit".to_string(),
        n => format!("only the last {n} commits"),
    });
    if let Some(d) = &depth {
        notes.push(d.as_str());
    }
    if a.has(&["--mirror"]) {
        notes.push("mirror");
    } else if a.has(&["--bare"]) {
        notes.push("bare");
    } else if a.has(&["-n", "--no-checkout"]) {
        notes.push("without checking out files");
    }
    if a.has(&["--recursive", "--recurse-submodules"]) {
        notes.push("with submodules");
    }
    let inputs = if is_url(&url.text) {
        url_targets(Some(url))
    } else {
        vec![cx.target(url)]
    };
    op(Category::Fetch, &noted(phrase, &notes), &s)
        .inputs(inputs)
        .outputs(dir.map(|d| vec![cx.target(d)]).unwrap_or_default())
}

fn ls_remote(cx: &Cx) -> Operation {
    let a = cx.parse(&["--upload-pack", "--sort", "-o", "--server-option"]);
    let remote = a.operands.first().copied();
    let name = remote.map_or("the remote".to_string(), |r| r.text.clone());
    let s = short("ls-remote");
    if a.has(&["--get-url"]) {
        return printed(Category::Print, format!("print the URL of {name}"), &s);
    }
    let noun = if a.has(&["-t", "--tags"]) {
        "tags"
    } else if a.has(&["-h", "--heads", "-b", "--branches"]) {
        "branches"
    } else {
        "refs"
    };
    let mut phrase = format!("list the {noun} of {name}");
    let patterns = a.operands.get(1..).unwrap_or_default();
    if !patterns.is_empty() {
        phrase.push_str(&format!(
            " matching {}",
            list(patterns.iter().map(|w| q(&w.text)).collect())
        ));
    }
    printed(Category::Fetch, phrase, &s).inputs(url_targets(remote))
}

fn submodule(cx: &Cx) -> Option<Operation> {
    let pos = cx.args.iter().position(|w| !w.text.starts_with('-'));
    let action = pos.map_or("status", |p| cx.args[p].text.as_str());
    let rest = pos.map_or(cx.args, |p| &cx.args[p + 1..]);
    let a = Args::parse(
        rest,
        &[
            "--reference",
            "--depth",
            "-b",
            "--branch",
            "--name",
            "-j",
            "--jobs",
        ],
    );
    let s = format!("git submodule {action}");
    Some(match action {
        "status" => printed(Category::Read, "show the submodule status".into(), &s),
        "update" => {
            let notes: &[&str] = if a.has(&["--init"]) {
                &["initializing them"]
            } else {
                &[]
            };
            op(
                Category::Fetch,
                &noted("update the submodules".into(), notes),
                &s,
            )
        }
        "init" => op(Category::Edit, "initialize the submodules", &s),
        "sync" => op(Category::Edit, "update the submodule URLs", &s),
        "add" => {
            let url = a.operands.first()?;
            let at = a
                .operands
                .get(1)
                .map(|p| format!(" at {}", cx.show(p)))
                .unwrap_or_default();
            op(
                Category::Fetch,
                &format!("add the submodule {}{at}", url.text),
                &s,
            )
        }
        _ => return None,
    })
}

fn format_patch(cx: &Cx) -> Operation {
    // `--from[=<ident>]`, `--rfc`, `--attach`, `--thread` take a value only after `=`.
    let a = cx.parse(&[
        "-o",
        "--output-directory",
        "-v",
        "--reroll-count",
        "--subject-prefix",
        "--to",
        "--cc",
        "--base",
        "--in-reply-to",
        "--suffix",
        "--start-number",
        "--filename-max-length",
        "--cover-from-description",
        "--description-file",
        "--add-header",
        "--signature",
        "--signature-file",
        "--interdiff",
        "--range-diff",
        "--creation-factor",
    ]);
    let commits = match (a.value(&["-#"]), a.operands.as_slice()) {
        (Some(n), _) if n.text == "1" => "the last commit".to_string(),
        (Some(n), _) => format!("the last {} commits", n.text),
        (None, [r]) => match range(&r.text) {
            Some((x, y, sym)) => format!("the commits {}", range_phrase(x, y, sym)),
            None => format!("the commits since {}", r.text),
        },
        (None, many) => format!("the commits of {}", texts(many)),
    };
    let s = short("format-patch");
    if a.has(&["--stdout"]) {
        return printed(Category::Print, format!("print {commits} as patches"), &s);
    }
    let dir = a.value(&["-o", "--output-directory"]);
    let into = dir
        .map(|d| format!(" in {}", cx.show(d)))
        .unwrap_or_default();
    op(
        Category::Write,
        &format!("save {commits} as patch files{into}"),
        &s,
    )
    .outputs(dir.map(|d| vec![cx.target(d)]).unwrap_or_default())
}

fn archive(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-o",
        "--output",
        "--format",
        "--prefix",
        "--remote",
        "--exec",
        "--add-file",
        "--add-virtual-file",
        "--mtime",
    ]);
    if a.has(&["-l", "--list"]) {
        return printed(
            Category::Print,
            "list the archive formats".into(),
            &short("archive"),
        );
    }
    let tree = a
        .operands
        .first()
        .map_or("HEAD".to_string(), |w| w.text.clone());
    let s = short("archive");
    match a.value(&["-o", "--output"]) {
        Some(out) => op(
            Category::Archive,
            &format!("pack {tree} into {}", cx.show(out)),
            &s,
        )
        .outputs(vec![cx.target(out)]),
        None => printed(
            Category::Archive,
            format!("pack {tree} into an archive"),
            &s,
        ),
    }
}

// ------------------------------------------------------------------ plumbing

/// The options and operands, when every option is in the tables (`git SUB -h`).
fn known<'a>(
    args: &'a [Word],
    values: &[&str],
    switches: &[&str],
) -> Option<(Args<'a>, Option<&'a [Word]>)> {
    let (a, after) = split(args, values);
    a.flags
        .iter()
        .all(|(f, v)| {
            values.contains(&f.as_str()) && v.is_some()
                || switches.contains(&f.as_str()) && v.is_none()
        })
        .then_some((a, after))
}

/// The operands before and after `--`.
fn all_operands<'a>(a: &Args<'a>, after: Option<&'a [Word]>) -> Vec<&'a Word> {
    a.operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect()
}

/// A file git reads or writes, `-` for the standard stream.
fn file_target(cx: &Cx, w: &Word, output: bool) -> Target {
    match (w.text.as_str(), output) {
        ("-", true) => Target::Stdout,
        ("-", false) => Target::Stdin,
        _ => cx.target(w),
    }
}

/// `git bundle create|verify|list-heads|unbundle FILE …`.
fn bundle(cx: &Cx) -> Option<Operation> {
    let action = cx.args.first()?.text.as_str();
    let rest = &cx.args[1..];
    let s = format!("git bundle {action}");
    match action {
        "create" => {
            let (a, after) = known(
                rest,
                &["--version"],
                &[
                    "-q",
                    "--quiet",
                    "--progress",
                    "--all",
                    "--branches",
                    "--tags",
                    "--remotes",
                ],
            )?;
            let ops = all_operands(&a, after);
            let (file, revs) = ops.split_first()?;
            let mut what: Vec<String> = Vec::new();
            if a.has(&["--all"]) {
                what.push("all refs".into());
            }
            for (flag, name) in [
                ("--branches", "all branches"),
                ("--tags", "all tags"),
                ("--remotes", "all remote-tracking branches"),
            ] {
                if a.has(&[flag]) {
                    what.push(name.into());
                }
            }
            what.extend(revs.iter().map(|w| w.text.clone()));
            if what.is_empty() {
                return None;
            }
            let into = if file.text == "-" {
                "a bundle on stdout".to_string()
            } else {
                format!("the bundle {}", cx.show(file))
            };
            Some(
                op(
                    Category::Archive,
                    &format!("pack {} into {into}", list(what)),
                    &s,
                )
                .outputs(vec![file_target(cx, file, true)]),
            )
        }
        "verify" | "list-heads" | "unbundle" => {
            let switches: &[&str] = match action {
                "verify" => &["-q", "--quiet"],
                "unbundle" => &["--progress"],
                _ => &[],
            };
            let (a, after) = known(rest, &[], switches)?;
            let ops = all_operands(&a, after);
            let (file, refs) = ops.split_first()?;
            if action == "verify" && !refs.is_empty() {
                return None;
            }
            let name = format!("the bundle {}", cx.show(file));
            let inputs = vec![file_target(cx, file, false)];
            Some(match action {
                "verify" => op(Category::Other, &format!("verify {name}"), &s).inputs(inputs),
                "list-heads" => {
                    printed(Category::Read, format!("list the refs in {name}"), &s).inputs(inputs)
                }
                _ => {
                    op(Category::Edit, &format!("unpack the objects of {name}"), &s).inputs(inputs)
                }
            })
        }
        _ => None,
    }
}

/// `git merge-tree [--write-tree] A B`: a merge done in memory (the deprecated
/// three-tree form stays unknown).
fn merge_tree(cx: &Cx) -> Option<Operation> {
    let (a, after) = known(
        cx.args,
        &["--merge-base", "-X", "--strategy-option"],
        &[
            "--write-tree",
            "--messages",
            "--no-messages",
            "--quiet",
            "-z",
            "--name-only",
            "--allow-unrelated-histories",
        ],
    )?;
    let [x, y] = all_operands(&a, after)[..] else {
        return None;
    };
    let s = short("merge-tree");
    if a.has(&["--quiet"]) {
        return Some(op(
            Category::Other,
            &format!(
                "check whether {} and {} merge without conflicts",
                x.text, y.text
            ),
            &s,
        ));
    }
    let notes: &[&str] = if a.has(&["--name-only"]) {
        &["conflicting files by name"]
    } else {
        &[]
    };
    Some(printed(
        Category::Print,
        noted(
            format!(
                "merge {} and {} in memory and print the resulting tree",
                x.text, y.text
            ),
            notes,
        ),
        &s,
    ))
}

/// `git hash-object [-w] FILE…`: the hash of a file, stored with `-w`.
fn hash_object(cx: &Cx) -> Option<Operation> {
    let (a, after) = known(
        cx.args,
        &["-t", "--path"],
        &[
            "-w",
            "--stdin",
            "--stdin-paths",
            "--no-filters",
            "--filters",
            "--literally",
        ],
    )?;
    let files = all_operands(&a, after);
    let (what, inputs) = if a.has(&["--stdin-paths"]) {
        if !files.is_empty() {
            return None;
        }
        (
            "each file listed in the input".to_string(),
            vec![Target::Stdin],
        )
    } else {
        let mut inputs = cx.targets(&files);
        let mut names: Vec<String> = files.iter().map(|w| cx.show(w)).collect();
        if a.has(&["--stdin"]) {
            names.insert(0, "the input".into());
            inputs.insert(0, Target::Stdin);
        }
        if names.is_empty() {
            return None;
        }
        (list(names), inputs)
    };
    let phrase = if a.has(&["-w"]) {
        format!("store {what} in the object database and print its hash")
    } else {
        format!("print the object hash of {what}")
    };
    Some(printed(Category::Print, phrase, &short("hash-object")).inputs(inputs))
}

/// `git write-tree`: the index as a tree object.
fn write_tree(cx: &Cx) -> Option<Operation> {
    let (a, after) = known(cx.args, &["--prefix"], &["--missing-ok", "--no-missing-ok"])?;
    if !all_operands(&a, after).is_empty() {
        return None;
    }
    let what = match a.value(&["--prefix"]) {
        Some(p) => format!("the part of the index under {}", p.text),
        None => "the index".to_string(),
    };
    Some(printed(
        Category::Print,
        format!("write {what} as a tree object and print its hash"),
        &short("write-tree"),
    ))
}

/// `git commit-tree TREE -p PARENT -m MSG`: a commit object, printed, no branch moves.
fn commit_tree(cx: &Cx) -> Option<Operation> {
    let (a, after) = known(cx.args, &["-p", "-m", "-F"], &[])?;
    let [tree] = all_operands(&a, after)[..] else {
        return None;
    };
    let parents: Vec<String> = a.values(&["-p"]).iter().map(|w| w.text.clone()).collect();
    let parents = match parents.len() {
        0 => "no parent".to_string(),
        1 => format!("parent {}", parents[0]),
        _ => format!("parents {}", list(parents)),
    };
    let mut phrase = format!(
        "create a commit of the tree {} ({parents}) and print its hash",
        tree.text
    );
    if let Some(m) = a.values(&["-m"]).first() {
        phrase.push_str(&format!(": {}", message(&m.text)));
    }
    let inputs = a
        .values(&["-F"])
        .iter()
        .map(|w| file_target(cx, w, false))
        .collect();
    Some(printed(Category::Print, phrase, &short("commit-tree")).inputs(inputs))
}

/// `git update-index`: index entries and their marks.
fn update_index(cx: &Cx) -> Option<Operation> {
    let (a, after) = known(
        cx.args,
        &["--cacheinfo", "--chmod"],
        &[
            "-q",
            "--ignore-submodules",
            "--add",
            "--replace",
            "--remove",
            "--unmerged",
            "--refresh",
            "--really-refresh",
            "--assume-unchanged",
            "--no-assume-unchanged",
            "--skip-worktree",
            "--no-skip-worktree",
            "--info-only",
            "--force-remove",
            "-z",
            "--stdin",
            "--index-info",
            "--unresolve",
            "-g",
            "--again",
            "--ignore-missing",
            "--verbose",
        ],
    )?;
    let files = all_operands(&a, after);
    let names = || list(files.iter().map(|w| cx.show(w)).collect());
    let s = short("update-index");
    let edit = |phrase: String| Some(op(Category::Edit, &phrase, &s));
    let marks: [(&str, &str); 4] = [
        ("--assume-unchanged", "mark {} as assumed unchanged"),
        (
            "--no-assume-unchanged",
            "clear the assume-unchanged mark of {}",
        ),
        ("--skip-worktree", "mark {} as skip-worktree"),
        ("--no-skip-worktree", "clear the skip-worktree mark of {}"),
    ];
    if a.has(&["--stdin", "--index-info"]) {
        return if files.is_empty() {
            edit("update the index as listed in the input".into())
        } else {
            None
        };
    }
    let cacheinfo = a.values(&["--cacheinfo"]);
    if !cacheinfo.is_empty() {
        if !files.is_empty() {
            return None;
        }
        let mut entries = Vec::new();
        for w in &cacheinfo {
            // `MODE,OBJECT,PATH`; the old three-word form would take the next words.
            let mut parts = w.text.splitn(3, ',');
            let (_, object, path) = (parts.next()?, parts.next()?, parts.next()?);
            entries.push((path.to_string(), object.to_string()));
        }
        return match entries.as_slice() {
            [(path, object)] => edit(format!("add {path} to the index as the object {object}")),
            many => edit(format!(
                "add {} to the index",
                list(many.iter().map(|(p, _)| p.clone()).collect())
            )),
        };
    }
    if files.is_empty() {
        return a
            .has(&["--refresh", "--really-refresh", "-g", "--again"])
            .then(|| op(Category::Edit, "refresh the index", &s));
    }
    for (flag, phrase) in marks {
        if a.has(&[flag]) {
            return edit(phrase.replace("{}", &names()));
        }
    }
    if let Some(mode) = a.value(&["--chmod"]) {
        let what = match mode.text.as_str() {
            "+x" => "executable",
            "-x" => "not executable",
            _ => return None,
        };
        return edit(format!("mark {} as {what} in the index", names()));
    }
    if a.has(&["--force-remove"]) {
        return edit(format!("remove {} from the index", names()));
    }
    if a.has(&["--unresolve"]) {
        return edit(format!("restore the merge conflict of {}", names()));
    }
    let noun = if files.len() == 1 { "entry" } else { "entries" };
    Some(
        op(
            Category::Edit,
            &format!("update the index {noun} of {}", names()),
            &s,
        )
        .inputs(path_targets(cx, &files)),
    )
}

/// `git update-ref REF NEW [OLD]`, `-d REF`, `--stdin`.
fn update_ref(cx: &Cx) -> Option<Operation> {
    let (a, after) = known(
        cx.args,
        &["-m"],
        &[
            "-d",
            "--no-deref",
            "--deref",
            "-z",
            "--stdin",
            "--create-reflog",
            "--no-create-reflog",
        ],
    )?;
    let ops = all_operands(&a, after);
    let s = short("update-ref");
    Some(if a.has(&["--stdin"]) {
        if !ops.is_empty() {
            return None;
        }
        op(Category::Edit, "update refs as listed in the input", &s)
    } else if a.has(&["-d"]) {
        let [name, ..] = ops[..] else { return None };
        if ops.len() > 2 {
            return None;
        }
        op(
            Category::Delete,
            &format!("delete the ref {}", name.text),
            &s,
        )
    } else {
        let [name, new, ..] = ops[..] else {
            return None;
        };
        if ops.len() > 3 {
            return None;
        }
        op(
            Category::Edit,
            &format!("point {} at {}", name.text, new.text),
            &s,
        )
    })
}

/// `git read-tree [-m] [-u] TREE…`: trees into the index.
fn read_tree(cx: &Cx) -> Option<Operation> {
    let (a, after) = known(
        cx.args,
        &["--prefix", "--exclude-per-directory"],
        &[
            "--empty",
            "-v",
            "--verbose",
            "-m",
            "--trivial",
            "--aggressive",
            "--reset",
            "-u",
            "-i",
            "-n",
            "--dry-run",
            "--no-sparse-checkout",
            "--sparse-checkout",
            "-q",
            "--quiet",
        ],
    )?;
    let trees = all_operands(&a, after);
    let s = short("read-tree");
    if a.has(&["--empty"]) {
        return trees
            .is_empty()
            .then(|| op(Category::Edit, "empty the index", &s));
    }
    if trees.is_empty() || trees.len() > 3 {
        return None;
    }
    let names = texts(&trees);
    let mut phrase = if trees.len() > 1 {
        format!("merge {names} into the index")
    } else {
        format!("read {names} into the index")
    };
    if let Some(p) = a.value(&["--prefix"]) {
        phrase.push_str(&format!(" under {}", p.text));
    }
    if a.has(&["-n", "--dry-run"]) {
        let check = match phrase.strip_prefix("merge ") {
            Some(rest) => format!("check merging {rest}"),
            None => format!("check reading {}", phrase.trim_start_matches("read ")),
        };
        return Some(op(Category::Other, &check, &s));
    }
    if a.has(&["-u"]) {
        phrase.push_str(", updating the working tree");
    }
    Some(op(Category::Edit, &phrase, &s))
}

/// `git sparse-checkout set|add|list|init|disable|reapply`.
fn sparse_checkout(cx: &Cx) -> Option<Operation> {
    let action = cx.args.first()?.text.as_str();
    let s = format!("git sparse-checkout {action}");
    let cone: &[&str] = &["--cone", "--no-cone", "--sparse-index", "--no-sparse-index"];
    let switches: Vec<&str> = match action {
        "set" => cone
            .iter()
            .copied()
            .chain(["--skip-checks", "--stdin"])
            .collect(),
        "add" => vec!["--skip-checks", "--stdin"],
        "init" | "reapply" => cone.to_vec(),
        "list" | "disable" => Vec::new(),
        _ => return None,
    };
    let (a, after) = known(&cx.args[1..], &[], &switches)?;
    let patterns = all_operands(&a, after);
    let what = if a.has(&["--stdin"]) {
        if !patterns.is_empty() {
            return None;
        }
        "the patterns in the input".to_string()
    } else {
        texts(&patterns)
    };
    if matches!(action, "set" | "add") == what.is_empty() {
        return None;
    }
    if !matches!(action, "set" | "add") && !patterns.is_empty() {
        return None;
    }
    Some(match action {
        "set" => op(
            Category::Edit,
            &format!("limit the working tree to {what}"),
            &s,
        ),
        "add" => op(
            Category::Edit,
            &format!("add {what} to the sparse checkout"),
            &s,
        ),
        "list" => printed(
            Category::Read,
            "list the sparse-checkout patterns".into(),
            &s,
        ),
        "init" => op(Category::Edit, "turn on the sparse checkout", &s),
        "disable" => op(
            Category::Edit,
            "turn off the sparse checkout (restoring all files)",
            &s,
        ),
        _ => op(Category::Edit, "reapply the sparse-checkout patterns", &s),
    })
}

/// `git show-ref`: list refs, or check that one exists.
fn show_ref(cx: &Cx) -> Option<Operation> {
    let (a, after) = split(cx.args, &[]);
    const SWITCHES: &[&str] = &[
        "--tags",
        "--branches",
        "--heads",
        "--exists",
        "--verify",
        "--head",
        "-d",
        "--dereference",
        "-s",
        "--hash",
        "--abbrev",
        "-q",
        "--quiet",
    ];
    // `--hash` and `--abbrev` take a digit count only as `=N`.
    let ok = a.flags.iter().all(|(f, v)| {
        SWITCHES.contains(&f.as_str())
            && (v.is_none()
                || matches!(f.as_str(), "--hash" | "--abbrev")
                    && v.as_ref().is_some_and(|v| v.text.parse::<u8>().is_ok()))
    });
    if !ok {
        return None;
    }
    let refs = all_operands(&a, after);
    let s = short("show-ref");
    let names = || texts(&refs);
    if a.has(&["--exists"]) || a.has(&["--verify"]) && a.has(&["-q", "--quiet"]) {
        if refs.is_empty() || a.has(&["--exists"]) && refs.len() != 1 {
            return None;
        }
        let verb = if refs.len() == 1 { "exists" } else { "exist" };
        return Some(op(
            Category::Other,
            &format!("check that {} {verb}", names()),
            &s,
        ));
    }
    if a.has(&["--verify"]) {
        return (!refs.is_empty())
            .then(|| printed(Category::Read, format!("show {}", names()), &s));
    }
    let what = match (a.has(&["--branches", "--heads"]), a.has(&["--tags"])) {
        (true, true) => "the branches and tags",
        (true, false) => "the branches",
        (false, true) => "the tags",
        (false, false) => "the refs",
    };
    let matching = if refs.is_empty() {
        String::new()
    } else {
        format!(" matching {}", names())
    };
    Some(printed(
        Category::Read,
        format!("list {what}{matching}"),
        &s,
    ))
}

/// `git fsck`: checks the repository; `--lost-found` writes the dangling objects out.
fn fsck(cx: &Cx) -> Option<Operation> {
    const CHECKS: &[&str] = &[
        "unreachable",
        "dangling",
        "tags",
        "root",
        "cache",
        "reflogs",
        "full",
        "connectivity-only",
        "strict",
        "lost-found",
        "progress",
        "name-objects",
        "references",
        "verbose",
    ];
    let switches: Vec<String> = CHECKS
        .iter()
        .flat_map(|c| [format!("--{c}"), format!("--no-{c}")])
        .chain(["-v".to_string()])
        .collect();
    let switches: Vec<&str> = switches.iter().map(String::as_str).collect();
    let (a, after) = known(cx.args, &[], &switches)?;
    let objects = all_operands(&a, after);
    let of = if objects.is_empty() {
        "the repository".to_string()
    } else {
        texts(&objects)
    };
    let s = short("fsck");
    let phrase = format!("check the integrity of {of}");
    Some(if a.on(&["--lost-found"], "--no-lost-found") {
        op(
            Category::Write,
            &format!("{phrase}, saving dangling objects to .git/lost-found"),
            &s,
        )
    } else {
        op(Category::Other, &phrase, &s)
    })
}
