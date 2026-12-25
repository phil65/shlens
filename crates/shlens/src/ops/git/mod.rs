//! `git` and its subcommands.
//!
//! Each subcommand parses its arguments strictly against the option tables of git 2.53.0
//! ([`tables`]) using [`opts::parse`]: an option not in the table, an ambiguous
//! abbreviation, a missing or unexpected value, or a splittable option value leaves the
//! command unknown. Operands that git itself tells apart by looking into the repository
//! (a branch or a file?) are guessed from their shape ([`kind`]); only paths that are
//! certain become targets.

mod opts;
mod tables;

use opts::{EXACT_GIT, PARSE_OPT, PARSE_OPT_NUM, REV_DIFF, STOP_AT_OPERAND, all_operands};

use super::{Args, Cx, OpExt, Stdin, list, may_expand_braces, may_split, op, q, shell_changes};
use crate::ir::{Category, Command, Details, Matching, Operation, Target, Word};
use crate::path;

/// Parse `$words` strictly with `$tables` and `$syntax`, returning the help operation for
/// `$sub` when `--help` / `-h` was requested.
macro_rules! git_args {
    ($words:expr, $sub:expr, $tables:expr, $syntax:expr) => {
        match opts::parse($words, $tables, $syntax)? {
            opts::Parsed::Help => return Some(help_for($sub)),
            opts::Parsed::Args { args, after } => (args, after),
        }
    };
}

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    if cx.name != "git" {
        return None;
    }
    let args = cx.args;
    // Global options before the subcommand (`git -h`); exact names, stop at subcommand.
    let mut i = 0;
    let mut dir: Option<String> = None;
    let mut repo = Repo::from_env(cx.cmd);
    let mut without_hooks = false;
    if !safe_config_variables(cx.cmd) {
        return None;
    }
    while let Some(w) = args.get(i) {
        let t = w.text.as_str();
        if !t.starts_with('-') || t == "-" {
            break;
        }
        let opt_name = t.split_once('=').map_or(t, |(n, _)| n);
        if shell_changes(w, opt_name) {
            return None;
        }
        match t {
            "-C" => {
                let d = args.get(i + 1)?;
                if may_split(d) {
                    return None;
                }
                if !d.text.is_empty() {
                    dir = Some(path::join(dir.as_deref(), &d.text));
                }
                i += 2;
            }
            "-c" => {
                let kv = args.get(i + 1)?;
                if may_split(kv) || !safe_config_override(&kv.text) {
                    return None;
                }
                // Only a value that turns the hooks off gets here.
                without_hooks |= kv.text.to_ascii_lowercase().contains("core.hookspath");
                i += 2;
            }
            "--config-env" => {
                let kv = args.get(i + 1)?;
                if may_split(kv) || !safe_config_override(&kv.text) {
                    return None;
                }
                i += 2;
            }
            "--git-dir" | "--work-tree" | "--namespace" | "--attr-source" => {
                let v = args.get(i + 1)?;
                if may_split(v) {
                    return None;
                }
                repo.set(t, &v.text);
                i += 2;
            }
            "-v" | "--version" => {
                let (a, after) =
                    git_args!(&args[i + 1..], "version", &[tables::VERSION], PARSE_OPT);
                if !all_operands(&a, after).is_empty() {
                    return None;
                }
                return Some(version());
            }
            "-h" | "--help" => {
                return help_with(&args[i + 1..]);
            }
            "--exec-path" | "--html-path" | "--man-path" | "--info-path" => {
                if i + 1 != args.len() {
                    return None;
                }
                let what = match t {
                    "--exec-path" => "the git executables path",
                    "--html-path" => "the git HTML documentation path",
                    "--man-path" => "the git man page path",
                    _ => "the git info documentation path",
                };
                return Some(printed(Category::Print, format!("print {what}"), "git"));
            }
            "-p"
            | "--paginate"
            | "-P"
            | "--no-pager"
            | "--bare"
            | "--no-replace-objects"
            | "--no-lazy-fetch"
            | "--no-optional-locks"
            | "--no-advice"
            | "--literal-pathspecs"
            | "--glob-pathspecs"
            | "--noglob-pathspecs"
            | "--icase-pathspecs" => i += 1,
            _ => {
                if let Some((k, v)) = t.split_once('=') {
                    if may_expand_braces(w) {
                        return None;
                    }
                    match k {
                        "--git-dir" | "--work-tree" | "--namespace" | "--attr-source" => {
                            repo.set(k, v);
                            i += 1;
                        }
                        "--config-env" if safe_config_override(v) => i += 1,
                        "--list-cmds" if i + 1 == args.len() => {
                            return Some(printed(
                                Category::Print,
                                "list git commands".into(),
                                "git",
                            ));
                        }
                        _ => return None,
                    }
                } else {
                    return None;
                }
            }
        }
    }
    let sub_word = args.get(i)?;
    if may_split(sub_word) || sub_word.dynamic {
        return None;
    }
    let sub = sub_word.text.as_str();
    let dir = dir.filter(|d| d != ".");
    if repo.is_set() && matches!(sub, "init" | "clone") || repo.is_empty() {
        return None;
    }
    let start = path::join(cx.cwd(), dir.as_deref().unwrap_or("."));
    let work_tree = repo
        .work_tree
        .as_ref()
        .map(|t| path::join(dir.as_deref(), t));
    let inside = work_tree
        .as_ref()
        .map_or(Some(true), |t| is_inside(&start, &path::join(cx.cwd(), t)));
    let work_tree = work_tree.filter(|_| inside == Some(false));
    let elsewhere = repo.note(work_tree.is_some());
    // git runs at the top of the work tree unless it was started inside of it.
    let dir = work_tree.or(dir);
    let moved;
    let cmd = match &dir {
        _ if inside.is_none() => {
            moved = in_dir(cx.cmd, "$PWD".into());
            &moved
        }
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
    let mut o = subcommand(&g, sub)?;
    if let Some(d) = dir
        && !(matches!(sub, "init" | "clean") && o.phrase.contains(&g.here()))
    {
        o.phrase = format!("{}, in {d}", o.phrase);
    }
    if let Some(note) = elsewhere {
        o.phrase.push_str(&note);
    }
    if without_hooks && RUNS_HOOKS.contains(&sub) && !o.phrase.contains("skipping hooks") {
        o.phrase.push_str(", skipping hooks");
    }
    Some(o)
}

/// The repository and work tree named by `--git-dir` / `--work-tree`, or by the variables
/// `GIT_DIR` / `GIT_WORK_TREE` set for the command (the options win).
#[derive(Default)]
struct Repo {
    git_dir: Option<String>,
    work_tree: Option<String>,
}

impl Repo {
    fn from_env(cmd: &Command) -> Self {
        let mut repo = Self::default();
        for a in &cmd.env {
            let value = a.value.as_ref().map_or("", |w| w.text.as_str());
            match a.name.as_str() {
                "GIT_DIR" => repo.set("--git-dir", value),
                "GIT_WORK_TREE" => repo.set("--work-tree", value),
                _ => {}
            }
        }
        repo
    }

    fn set(&mut self, option: &str, value: &str) {
        match option {
            "--git-dir" => self.git_dir = Some(value.to_string()),
            "--work-tree" => self.work_tree = Some(value.to_string()),
            _ => {}
        }
    }

    fn is_set(&self) -> bool {
        self.git_dir.is_some() || self.work_tree.is_some()
    }

    /// An empty value: git fails.
    fn is_empty(&self) -> bool {
        self.git_dir.as_deref() == Some("") || self.work_tree.as_deref() == Some("")
    }

    /// What to add to the phrase; `moved`: it already names the work tree.
    fn note(&self, moved: bool) -> Option<String> {
        let tree = self.work_tree.as_deref().map(path::normalize);
        let git_dir = self.git_dir.as_deref().map(path::normalize);
        let tree = tree.unwrap_or_else(|| ".".into());
        let tree = match tree.trim_end_matches('/') {
            "" => "/",
            t => t,
        };
        let git_dir = git_dir.filter(|d| {
            let d = d.trim_end_matches('/');
            d != path::join(Some(tree), ".git")
        });
        let mut note = String::new();
        if !moved && tree != "." {
            note.push_str(&format!(", in the work tree {tree}"));
        }
        if let Some(d) = git_dir {
            let with = if moved || tree != "." { "with" } else { "in" };
            note.push_str(&format!(", {with} the repository {d}"));
        }
        (!note.is_empty()).then_some(note)
    }
}

/// Whether the folder `dir` is `tree` or below it, as far as the paths tell: a path that
/// starts elsewhere (`/srv` for a relative folder) counts as another place. `None` when it
/// depends on the value of a variable or on where the home folder is.
fn is_inside(dir: &str, tree: &str) -> Option<bool> {
    let home = |p: &str| match p.strip_prefix("$HOME") {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
        _ => p.to_string(),
    };
    let (tree, dir) = (home(tree), home(dir));
    let tree = tree.trim_end_matches('/');
    let dir = dir.trim_end_matches('/');
    if tree.is_empty() {
        // `/`
        return Some(true);
    }
    if tree == "." {
        return Some(!dir.starts_with(['/', '~', '$', '.']) || dir == ".");
    }
    // `..`, `../..`: the folders above.
    if tree.split('/').all(|p| p == "..") {
        return Some(dir == "." || dir == tree);
    }
    let first = |p: &str| p.split('/').next().unwrap_or_default().to_string();
    let (from, to) = (first(dir), first(tree));
    if from != to && (to.starts_with(['~', '$']) || from.starts_with('$')) {
        return None;
    }
    let inside = dir
        .strip_prefix(tree)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    Some(inside)
}

/// Subcommands that may run hooks of the repository.
const RUNS_HOOKS: &[&str] = &[
    "commit",
    "push",
    "pull",
    "merge",
    "rebase",
    "checkout",
    "switch",
    "cherry-pick",
    "revert",
    "worktree",
];

/// Whether the settings given by `GIT_CONFIG_KEY_0=… GIT_CONFIG_VALUE_0=…` are ones `git
/// -c` may be given.
fn safe_config_variables(cmd: &Command) -> bool {
    let value = |name: &str| {
        cmd.env
            .iter()
            .rev()
            .find(|a| a.name == name)
            .and_then(|a| a.value.as_ref())
    };
    cmd.env.iter().all(|a| {
        let Some(n) = a.name.strip_prefix("GIT_CONFIG_KEY_") else {
            return true;
        };
        let Some(key) = &a.value else { return true };
        let set = value(&format!("GIT_CONFIG_VALUE_{n}")).map_or("", |v| v.text.as_str());
        !key.dynamic && safe_config_override(&format!("{}={set}", key.text))
    })
}

/// Settings whose value is a command, or a file with more settings: by the end of the key.
const RUNS_VALUE: &[&str] = &[
    ".clean",
    ".smudge",
    ".process",
    ".cmd",
    ".command",
    ".textconv",
    ".driver",
    ".helper",
    ".program",
    ".gitproxy",
    ".packobjectshook",
    ".uploadpack",
    ".receivepack",
    ".vcs",
    ".difffilter",
    ".templatedir",
    ".tocmd",
    ".cccmd",
    ".smtpserver",
    ".path",
];

/// Config overrides passed to `git -c` / `--config-env` that run an arbitrary command
/// leave the command unknown.
fn safe_config_override(kv: &str) -> bool {
    let (raw_key, val) = match kv.split_once('=') {
        Some((k, v)) => (k, Some(v)),
        None => (kv, None),
    };
    let key = raw_key.trim().to_ascii_lowercase();
    if key.is_empty() {
        return false;
    }
    if matches!(
        key.as_str(),
        "core.fsmonitor"
            | "core.sshcommand"
            | "diff.external"
            | "core.askpass"
            | "credential.helper"
            | "core.alternateeditor"
    ) {
        return false;
    }
    // The hooks of another folder; without a folder none run.
    if key == "core.hookspath" {
        return matches!(val, Some("" | "/dev/null"));
    }
    // Empty turns it off.
    if RUNS_VALUE.iter().any(|end| key.ends_with(end)) {
        return matches!(val, Some("" | "/dev/null")) && !key.ends_with(".helper");
    }
    // `submodule.NAME.update=!cmd`, `alias.NAME=!cmd`; an address of the `ext` transport
    // is a command too.
    if val.is_some_and(|v| v.trim_start().starts_with('!') || v.contains("ext::"))
        || key.contains("ext::")
        || key == "protocol.ext.allow"
        || key == "protocol.allow"
    {
        return false;
    }
    if key == "core.pager" || key.starts_with("pager.") {
        return match val {
            None => true,
            Some(v) => {
                let v = v.trim();
                v.is_empty()
                    || matches!(v, "cat" | "false" | "true" | "less" | "more" | "delta")
                    || v.starts_with("less ")
            }
        };
    }
    if key == "core.editor" || key == "sequence.editor" {
        return matches!(val.map(str::trim), Some("true" | ":" | ""));
    }
    true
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
        function_call: None,
        cwd: Some(cwd),
        op: None,
        span: cmd.span,
    }
}

fn subcommand(cx: &Cx, sub: &str) -> Option<Operation> {
    match sub {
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
        "stash" => stash(cx),
        "tag" => tag(cx),
        "remote" => remote(cx),
        "rm" => rm(cx),
        "mv" => mv(cx),
        "rev-parse" => rev_parse(cx),
        "ls-files" => ls_files(cx),
        "ls-tree" => ls_tree(cx),
        "grep" => grep(cx),
        "blame" | "annotate" => blame(cx, sub),
        "worktree" => worktree(cx),
        "cherry-pick" | "revert" => pick(cx, sub),
        "clean" => clean(cx),
        "config" => config(cx),
        "init" => init(cx),
        "apply" => apply(cx),
        "bisect" => bisect(cx),
        "merge-base" => merge_base(cx),
        "rev-list" => rev_list(cx),
        "describe" => describe_rev(cx),
        "reflog" => reflog(cx),
        "ls-remote" => ls_remote(cx),
        "check-ignore" => check_ignore(cx),
        "cat-file" => cat_file(cx),
        "symbolic-ref" => symbolic_ref(cx),
        "for-each-ref" => for_each_ref(cx),
        "shortlog" => shortlog(cx),
        "cherry" => cherry(cx),
        "format-patch" => format_patch(cx),
        "archive" => archive(cx),
        "bundle" => bundle(cx),
        "merge-tree" => merge_tree(cx),
        "hash-object" => hash_object(cx),
        "write-tree" => write_tree(cx),
        "commit-tree" => commit_tree(cx),
        "update-index" => update_index(cx),
        "update-ref" => update_ref(cx),
        "read-tree" => read_tree(cx),
        "sparse-checkout" => sparse_checkout(cx),
        "show-ref" => show_ref(cx),
        "fsck" => fsck(cx),
        "submodule" => submodule(cx),
        "gc" => gc(cx),
        "version" => version_cmd(cx),
        "help" => help_with(cx.args),
        _ => None,
    }
}

// ------------------------------------------------------------------ helpers

fn short(sub: &str) -> String {
    format!("git {sub}")
}

fn help_for(sub: &str) -> Operation {
    printed(
        Category::Print,
        format!("show help for git {sub}"),
        "git help",
    )
}

fn help_with(args: &[Word]) -> Option<Operation> {
    let (a, after) = git_args!(args, "help", &[tables::HELP], PARSE_OPT);
    let ops = all_operands(&a, after);
    let phrase = match ops.first() {
        Some(t) => format!("show help for git {}", t.text),
        None => "show git help".into(),
    };
    Some(printed(Category::Print, phrase, "git help"))
}

fn version() -> Operation {
    printed(
        Category::Print,
        "print the git version".into(),
        "git version",
    )
}

fn version_cmd(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "version", &[tables::VERSION], PARSE_OPT);
    if !all_operands(&a, after).is_empty() {
        return None;
    }
    Some(version())
}

fn gc(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "gc", &[tables::GC], PARSE_OPT);
    if !all_operands(&a, after).is_empty() {
        return None;
    }
    let now = a
        .value(&["--prune", "--no-prune"])
        .is_some_and(|w| is_now(&w.text));
    let notes: &[&str] = if now {
        &["deleting unreachable objects of any age"]
    } else {
        &[]
    };
    let phrase = noted("clean up the repository".into(), notes);
    Some(op(Category::Other, &phrase, "git gc"))
}

/// An expiry date that leaves nothing out.
fn is_now(date: &str) -> bool {
    matches!(date, "now" | "all")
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

/// Push a non-`-` file value from `a` onto `targets`.
fn push_file(cx: &Cx, targets: &mut Vec<Target>, w: Option<&Word>) {
    if let Some(f) = w.filter(|f| f.text != "-") {
        targets.push(cx.target(f));
    }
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
        || w.may_split()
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
        braces: false,
        quoted: false,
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

fn status(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "status", &[tables::STATUS], PARSE_OPT);
    let paths = all_operands(&a, after);
    let mut notes = Vec::new();
    if a.on(&["--porcelain"], "--no-porcelain") {
        notes.push("machine-readable");
    } else if a.on(&["--short"], "--no-short") {
        notes.push("short");
    }
    if a.on(&["--branch"], "--no-branch") {
        notes.push("with the branch");
    }
    if a.on(&["--ignored"], "--no-ignored")
        && a.value(&["--ignored", "--no-ignored"])
            .is_none_or(|v| v.text != "no")
    {
        notes.push("including ignored files");
    }
    let of = if paths.is_empty() {
        String::new()
    } else {
        format!(" of {}", shown(cx, &paths))
    };
    Some(
        printed(
            Category::Read,
            noted(format!("show the working tree status{of}"), &notes),
            &short("status"),
        )
        .inputs(path_targets(cx, &paths)),
    )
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

fn log(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(
        cx.args,
        "log",
        &[tables::LOG_CMD, tables::REV, tables::DIFF],
        REV_DIFF
    );
    let o = sort(&a.operands, after);
    let count = a.value(&["--max-count", "-#"]).map(|w| w.text.clone());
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
    } else if a.has(&["--format", "--tformat", "--pretty"]) {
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
    if a.on(&["--patch"], "--no-patch") {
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
    let mut inputs = path_targets(cx, &o.paths);
    push_file(cx, &mut inputs, a.value(&["-O"]));
    let o = printed(Category::Read, noted(phrase, &notes), &short("log")).inputs(inputs);
    Some(with_output(cx, &a, o))
}

fn diff(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "diff", &[tables::DIFF_CMD, tables::DIFF], REV_DIFF);
    if a.has(&["--no-index"]) {
        let files = all_operands(&a, after);
        let mut inputs = cx.targets(&files);
        push_file(cx, &mut inputs, a.value(&["-O"]));
        let o = printed(
            Category::Compare,
            format!("compare {}", shown(cx, &files)),
            &short("diff"),
        )
        .inputs(inputs);
        return Some(with_output(cx, &a, o));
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
    let quiet = a.on(&["--quiet"], "--no-quiet") || a.on(&["--exit-code"], "--no-exit-code");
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
    let mut inputs = path_targets(cx, &o.paths);
    push_file(cx, &mut inputs, a.value(&["-O"]));
    let o2 = op(Category::Compare, &phrase, &short("diff")).inputs(inputs);
    if a.value(&["--output"]).is_some() {
        Some(with_output(cx, &a, o2))
    } else if quiet {
        Some(o2)
    } else {
        Some(o2.outputs(vec![Target::Stdout]))
    }
}

fn show(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(
        cx.args,
        "show",
        &[tables::LOG_CMD, tables::REV, tables::DIFF],
        REV_DIFF
    );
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
    if a.on(&["--no-patch"], "--patch") {
        notes.push("without the diff");
    } else if a.has(&["--stat", "--name-only", "--name-status", "--numstat"]) {
        notes.push("with changed files");
    }
    let mut inputs = Vec::new();
    push_file(cx, &mut inputs, a.value(&["-O"]));
    let o = printed(Category::Read, noted(phrase, &notes), &short("show")).inputs(inputs);
    Some(with_output(cx, &a, o))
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

fn blame(cx: &Cx, sub: &str) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, sub, &[tables::BLAME], PARSE_OPT);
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
    let mut inputs: Vec<Target> = file.map(|f| vec![cx.target(f)]).unwrap_or_default();
    push_file(cx, &mut inputs, a.value(&["--contents", "--no-contents"]));
    push_file(
        cx,
        &mut inputs,
        a.value(&["--ignore-revs-file", "--no-ignore-revs-file"]),
    );
    push_file(cx, &mut inputs, a.value(&["-S"]));
    Some(printed(Category::Read, phrase, &short(sub)).inputs(inputs))
}

fn grep(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "grep", &[tables::GREP], PARSE_OPT_NUM);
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
    let cached = a.on(&["--cached"], "--no-cached");
    let untracked = a.on(&["--untracked"], "--no-untracked");
    let no_index = a.on(&["--no-index"], "--index");
    let mut where_ = if !places.is_empty() && places.iter().all(|w| !is_file_path(w)) {
        let patterns = list(places.iter().map(|w| q(&w.text)).collect());
        format!("tracked {patterns} files")
    } else if !places.is_empty() {
        shown(cx, &places)
    } else if cached {
        "staged files".into()
    } else if untracked {
        "tracked and untracked files".into()
    } else if no_index {
        format!("files in {}", cx.here())
    } else {
        "tracked files".into()
    };
    if !o.revs.is_empty() {
        where_.push_str(&format!(" at {}", texts(&o.revs)));
    }
    let fixed = a.on(&["--fixed-strings"], "--no-fixed-strings");
    let ignore_case = a.on(&["--ignore-case"], "--no-ignore-case");
    let invert = a.on(&["--invert-match"], "--no-invert-match");
    let quiet = a.on(&["--quiet"], "--no-quiet");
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
    if a.on(&["--word-regexp"], "--no-word-regexp") {
        notes.push("whole words");
    }
    phrase = noted(phrase, &notes);
    if !quiet {
        if a.on(&["--files-with-matches"], "--no-files-with-matches")
            || a.on(&["--name-only"], "--no-name-only")
        {
            phrase.push_str(", list matching files");
        } else if a.on(&["--files-without-match"], "--no-files-without-match") {
            phrase.push_str(", list files without a match");
        } else if a.on(&["--count"], "--no-count") {
            phrase.push_str(", count matches");
        } else if a.on(&["--only-matching"], "--no-only-matching") {
            phrase.push_str(", print only the matches");
        }
    }
    let short = if quiet {
        format!("check for {}", q(&pattern))
    } else {
        format!("search for {}", q(&pattern))
    };
    let mut inputs = if !o.paths.is_empty() {
        path_targets(cx, &o.paths)
    } else if places.is_empty() && o.revs.is_empty() && !cached {
        vec![cx.target(&word(cx, "."))]
    } else {
        Vec::new()
    };
    for f in a.values(&["-f"]) {
        push_file(cx, &mut inputs, Some(f));
    }
    let o = op(Category::Search, &phrase, &short)
        .inputs(inputs)
        .details(Details::Search {
            pattern,
            fixed,
            ignore_case,
            invert,
        });
    Some(if quiet {
        o
    } else {
        o.outputs(vec![Target::Stdout])
    })
}

fn rev_parse(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "rev-parse", &[tables::REV_PARSE], EXACT_GIT);
    let revs = all_operands(&a, after);
    let s = short("rev-parse");
    let info = |phrase: &str| Some(printed(Category::Print, phrase.to_string(), &s));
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
    if a.has(&["--verify"]) && a.has(&["--quiet"]) {
        return Some(op(
            Category::Other,
            &format!("check that {names} exists"),
            &s,
        ));
    }
    let noun = match (a.has(&["--short"]), revs.len()) {
        (true, 1) => "short hash",
        (true, _) => "short hashes",
        (false, 1) => "hash",
        (false, _) => "hashes",
    };
    info(&format!("print the {noun} of {names}"))
}

fn ls_files(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "ls-files", &[tables::LS_FILES], PARSE_OPT);
    let paths = all_operands(&a, after);
    let s = short("ls-files");
    if a.on(&["--error-unmatch"], "--no-error-unmatch") {
        let verb = if paths.len() == 1 { "is" } else { "are" };
        return Some(printed(
            Category::Find,
            format!("check that {} {verb} tracked", shown(cx, &paths)),
            &s,
        ));
    }
    let mut kinds = Vec::new();
    let others = a.on(&["--others"], "--no-others");
    if others && a.on(&["--ignored"], "--no-ignored") {
        kinds.push("ignored");
    } else if others {
        kinds.push("untracked");
    }
    if a.on(&["--modified"], "--no-modified") {
        kinds.insert(0, "modified");
    }
    if a.on(&["--deleted"], "--no-deleted") {
        kinds.push("deleted");
    }
    if a.on(&["--unmerged"], "--no-unmerged") {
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
    let mut inputs = path_targets(cx, &paths);
    for f in a.values(&["--exclude-from"]) {
        push_file(cx, &mut inputs, Some(f));
    }
    Some(printed(Category::Find, noted(phrase, notes), &s).inputs(inputs))
}

fn ls_tree(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "ls-tree", &[tables::LS_TREE], PARSE_OPT);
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
    Some(printed(Category::Find, phrase, &short("ls-tree")))
}

fn merge_base(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "merge-base", &[tables::MERGE_BASE], PARSE_OPT);
    let ops = all_operands(&a, after);
    let revs = texts(&ops);
    let s = short("merge-base");
    if a.has(&["--is-ancestor"])
        && let [x, y] = ops.as_slice()
    {
        return Some(op(
            Category::Other,
            &format!("check whether {} is an ancestor of {}", x.text, y.text),
            &s,
        ));
    }
    if a.has(&["--independent"]) {
        return Some(printed(
            Category::Print,
            format!("print which of {revs} are not reachable from the others"),
            &s,
        ));
    }
    if a.has(&["--fork-point"]) {
        return Some(printed(
            Category::Print,
            format!("print where the current branch forked from {revs}"),
            &s,
        ));
    }
    Some(printed(
        Category::Print,
        format!("print the common ancestor of {revs}"),
        &s,
    ))
}

fn rev_list(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(
        cx.args,
        "rev-list",
        &[tables::REV_LIST_CMD, tables::REV, tables::DIFF],
        REV_DIFF
    );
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
    Some(if a.has(&["--count"]) {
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
    })
}

fn describe_rev(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "describe", &[tables::DESCRIBE], PARSE_OPT);
    let ops = all_operands(&a, after);
    let what = match ops.as_slice() {
        [] => "the current commit".to_string(),
        revs => list(revs.iter().map(|w| rev_name(&w.text)).collect()),
    };
    let phrase = if a.on(&["--contains"], "--no-contains") {
        format!("print the first tag containing {what}")
    } else if a.on(&["--exact-match"], "--no-exact-match") {
        format!("print the tag at {what}")
    } else if a
        .value(&["--abbrev", "--no-abbrev"])
        .is_some_and(|w| w.text == "0")
    {
        format!("print the nearest tag of {what}")
    } else {
        format!("print a name for {what} based on the nearest tag")
    };
    Some(printed(Category::Print, phrase, &short("describe")))
}

fn reflog(cx: &Cx) -> Option<Operation> {
    let first = cx.args.first().map(|w| w.text.as_str());
    let action = first.filter(|t| {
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
            let (a, after) = git_args!(
                args,
                "reflog",
                &[tables::LOG_CMD, tables::REV, tables::DIFF],
                REV_DIFF
            );
            let ops = all_operands(&a, after);
            let mut phrase = match a.value(&["--max-count", "-#"]).map(|w| w.text.as_str()) {
                Some("1") => "show the last reflog entry".to_string(),
                Some(n) => format!("show the last {n} reflog entries"),
                None => "show the reflog".into(),
            };
            if let Some(r) = ops.first().filter(|w| w.text != "HEAD") {
                phrase.push_str(&format!(" of {}", r.text));
            }
            Some(printed(Category::Read, phrase, &short("reflog")))
        }
        Some("list") => {
            let (a, after) = git_args!(args, "reflog", &[], PARSE_OPT);
            if !all_operands(&a, after).is_empty() {
                return None;
            }
            Some(printed(
                Category::Read,
                "list the refs with a reflog".into(),
                "git reflog list",
            ))
        }
        Some(action @ ("expire" | "delete")) => {
            let table = if action == "expire" {
                tables::REFLOG_EXPIRE
            } else {
                tables::REFLOG_DELETE
            };
            let (a, _) = git_args!(args, "reflog", &[table], PARSE_OPT);
            let now = |o: &str| a.value(&[o]).is_some_and(|w| is_now(&w.text));
            let what = match action {
                "expire" if now("--expire") => "all reflog entries",
                "expire" if now("--expire-unreachable") => "old and unreachable reflog entries",
                "expire" => "old reflog entries",
                _ => "reflog entries",
            };
            let s = format!("git reflog {action}");
            Some(if a.on(&["--dry-run"], "--no-dry-run") {
                printed(
                    Category::Read,
                    format!("list the {what} that would be deleted"),
                    &s,
                )
            } else {
                op(Category::Delete, &format!("delete {what}"), &s)
            })
        }
        Some("drop") => {
            let _ = git_args!(args, "reflog", &[tables::REFLOG_DROP], PARSE_OPT);
            Some(op(Category::Delete, "delete the reflog", "git reflog drop"))
        }
        _ => None,
    }
}

fn check_ignore(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "check-ignore", &[tables::CHECK_IGNORE], PARSE_OPT);
    let paths = all_operands(&a, after);
    let phrase = match paths.as_slice() {
        [] => "check whether the listed paths are ignored".to_string(),
        [p] => format!("check whether {} is ignored", cx.show(p)),
        many => format!("check whether {} are ignored", shown(cx, many)),
    };
    Some(printed(Category::Find, phrase, &short("check-ignore")))
}

fn cat_file(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "cat-file", &[tables::CAT_FILE], PARSE_OPT);
    let ops = all_operands(&a, after);
    let obj = ops.last()?.text.clone();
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

fn symbolic_ref(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "symbolic-ref", &[tables::SYMBOLIC_REF], PARSE_OPT);
    let ops = all_operands(&a, after);
    let s = short("symbolic-ref");
    Some(match ops.as_slice() {
        [name, target] => op(
            Category::Edit,
            &format!("point {} at {}", name.text, target.text),
            &s,
        ),
        [name] if a.on(&["--delete"], "--no-delete") => op(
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
    })
}

fn for_each_ref(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "for-each-ref", &[tables::FOR_EACH_REF], PARSE_OPT);
    let ops = all_operands(&a, after);
    let phrase = if ops.is_empty() {
        "list refs".to_string()
    } else {
        format!("list refs under {}", texts(&ops))
    };
    Some(printed(Category::Read, phrase, &short("for-each-ref")))
}

fn shortlog(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(
        cx.args,
        "shortlog",
        &[tables::SHORTLOG_CMD, tables::REV],
        REV_DIFF
    );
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
    Some(printed(
        Category::Read,
        format!("summarize the commits{of} by author"),
        &short("shortlog"),
    ))
}

/// `git cherry [UPSTREAM [HEAD]]`: the commits of HEAD not yet in the upstream.
fn cherry(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "cherry", &[tables::CHERRY], PARSE_OPT);
    let ops = all_operands(&a, after);
    let upstream = ops
        .first()
        .map_or("the upstream".to_string(), |w| w.text.clone());
    let head = ops
        .get(1)
        .map_or("the current branch".to_string(), |w| w.text.clone());
    Some(printed(
        Category::Read,
        format!("list the commits of {head} not yet in {upstream}"),
        &short("cherry"),
    ))
}

// ------------------------------------------------------------------ changing the repository

fn add(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "add", &[tables::ADD], PARSE_OPT);
    let paths = all_operands(&a, after);
    let s = short("add");
    if a.on(&["--refresh"], "--no-refresh") {
        return Some(op(Category::Other, "refresh the staging information", &s));
    }
    let tracked = a.on(&["--update"], "--no-update");
    let files = cx.files_phrase(&paths).unwrap_or_default();
    let mut inputs = path_targets(cx, &paths);
    push_file(
        cx,
        &mut inputs,
        a.value(&["--pathspec-from-file", "--no-pathspec-from-file"]),
    );
    if a.on(&["--dry-run"], "--no-dry-run") {
        let from = if paths.is_empty() {
            String::new()
        } else {
            format!(" from {files}")
        };
        return Some(
            printed(
                Category::Find,
                format!("list what would be staged{from}"),
                &s,
            )
            .inputs(inputs),
        );
    }
    let phrase = if a.on(&["--intent-to-add"], "--no-intent-to-add") {
        format!("record that {files} will be added")
    } else if a.on(&["--patch"], "--no-patch") || a.on(&["--interactive"], "--no-interactive") {
        let what = if paths.is_empty() {
            "changes".to_string()
        } else {
            files
        };
        format!("stage parts of {what} interactively")
    } else if a.on(&["--edit"], "--no-edit") {
        "stage changes by editing the diff".to_string()
    } else if tracked {
        match paths.as_slice() {
            [] => "stage changes to tracked files".to_string(),
            _ => format!("stage changes to tracked files in {files}"),
        }
    } else {
        match paths.as_slice() {
            // `git add` with the paths xargs adds.
            _ if cx.io.args_from_stdin => format!("stage {files}"),
            [] if a.on(&["--all"], "--no-all")
                || a.on(&["--no-ignore-removal"], "--ignore-removal") =>
            {
                "stage all changes".into()
            }
            [] => "stage changes".into(),
            [w] if w.text == "." || w.text == "./" => {
                format!("stage all changes in {}", cx.show(w))
            }
            _ => format!("stage {files}"),
        }
    };
    let notes: &[&str] = if a.on(&["--force"], "--no-force") {
        &["even if ignored"]
    } else {
        &[]
    };
    Some(op(Category::Edit, &noted(phrase, notes), &s).inputs(inputs))
}

fn commit(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "commit", &[tables::COMMIT], PARSE_OPT);
    let paths = all_operands(&a, after);
    let s = short("commit");
    // The status formats imply `--dry-run` (`git commit --help`).
    if a.on(&["--dry-run"], "--no-dry-run")
        || a.on(&["--short"], "--no-short")
        || a.on(&["--porcelain"], "--no-porcelain")
        || a.on(&["--long"], "--no-long")
        || a.on(&["--null"], "--no-null")
    {
        return Some(printed(
            Category::Read,
            "show what would be committed".into(),
            &s,
        ));
    }
    let amend = a.on(&["--amend"], "--no-amend");
    let mut phrase = if amend {
        "amend the last commit".to_string()
    } else if a.on(&["--allow-empty"], "--no-allow-empty") {
        "create an empty commit".to_string()
    } else if a.on(&["--patch"], "--no-patch") || a.on(&["--interactive"], "--no-interactive") {
        "commit parts of changes chosen interactively".to_string()
    } else if !paths.is_empty() {
        format!("commit changes to {}", shown(cx, &paths))
    } else if a.on(&["--all"], "--no-all") {
        "commit all changes to tracked files".to_string()
    } else {
        "commit staged changes".to_string()
    };
    if let Some(f) = a.value(&["--fixup", "--no-fixup"]) {
        phrase.push_str(&format!(" as a fixup for {}", f.text));
    } else if let Some(f) = a.value(&["--squash", "--no-squash"]) {
        phrase.push_str(&format!(" to be squashed into {}", f.text));
    }
    let mut inputs = path_targets(cx, &paths);
    push_file(cx, &mut inputs, a.value(&["--template", "--no-template"]));
    push_file(
        cx,
        &mut inputs,
        a.value(&["--pathspec-from-file", "--no-pathspec-from-file"]),
    );
    let messages = a.values(&["--message"]);
    let mut kept = false;
    if let Some(m) = messages.first()
        && a.on(&["--message"], "--no-message")
    {
        phrase.push_str(&format!(": {}", message(&m.text)));
    } else if a.on(&["--file"], "--no-file") {
        match a.value(&["--file", "--no-file"]).filter(|f| f.text != "-") {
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
    } else if let Some(c) = a.value(&[
        "--reuse-message",
        "--no-reuse-message",
        "--reedit-message",
        "--no-reedit-message",
    ]) {
        phrase.push_str(&format!(" with the message of {}", c.text));
    } else if amend && a.on(&["--no-edit"], "--edit") {
        kept = true;
    }
    let mut notes = Vec::new();
    if kept {
        notes.push("keeping its message");
    }
    if a.on(&["--no-verify"], "--verify") {
        notes.push("skipping hooks");
    }
    Some(op(Category::Edit, &noted(phrase, &notes), &s).inputs(inputs))
}

/// Note of the options that take over a branch of the name (`-B`, `-C`, `branch -f`).
const RESETS: &str = "resetting it if it exists";

/// `-b new [start]`: "create the branch new from start and switch to it".
fn create_and_switch(sub: &str, new: &Word, start: Option<&Word>, reset: bool) -> Operation {
    let from = start
        .map(|w| format!(" from {}", w.text))
        .unwrap_or_default();
    let notes: &[&str] = if reset { &[RESETS] } else { &[] };
    op(
        Category::Edit,
        &noted(
            format!("create the branch {}{from} and switch to it", new.text),
            notes,
        ),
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

fn checkout(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "checkout", &[tables::CHECKOUT], PARSE_OPT);
    let ops = &a.operands;
    if let Some(new) = a.value(&["-b", "-B", "--orphan", "--no-orphan"]) {
        return Some(create_and_switch(
            "checkout",
            new,
            ops.first().copied(),
            a.has(&["-B"]),
        ));
    }
    let patch = a.on(&["--patch"], "--no-patch");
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
        return Some(
            op(
                Category::Edit,
                &patch_phrase(cx, "discard", rev, &paths),
                &short("checkout"),
            )
            .outputs(path_targets(cx, &paths)),
        );
    }
    if paths.is_empty() {
        return Some(switch_to(
            "checkout",
            rev,
            a.on(&["--detach"], "--no-detach"),
            a.on(&["--force"], "--no-force"),
        ));
    }
    Some(restore_files(cx, "checkout", &a, rev, &paths))
}

/// `--ours` / `--theirs` (`-2` / `-3`): a side of a conflict.
fn takes_side(a: &Args) -> bool {
    a.has(&["--ours", "--theirs"])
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
    let phrase = if a.has(&["--ours"]) {
        format!("take our version of {files}")
    } else if a.has(&["--theirs"]) {
        format!("take their version of {files}")
    } else if let Some(r) = rev {
        format!("restore {files} from {}", r.text)
    } else {
        format!("discard {}", changes_to(cx, paths))
    };
    op(Category::Edit, &phrase, &short(sub)).outputs(path_targets(cx, paths))
}

fn switch(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "switch", &[tables::SWITCH], PARSE_OPT);
    let ops = all_operands(&a, after);
    if let Some(new) = a.value(&[
        "--create",
        "--no-create",
        "--force-create",
        "--no-force-create",
        "--orphan",
        "--no-orphan",
    ]) {
        return Some(create_and_switch(
            "switch",
            new,
            ops.first().copied(),
            a.has(&["--force-create"]),
        ));
    }
    Some(switch_to(
        "switch",
        ops.first().copied(),
        a.on(&["--detach"], "--no-detach"),
        a.on(&["--force"], "--no-force") || a.on(&["--discard-changes"], "--no-discard-changes"),
    ))
}

fn restore(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "restore", &[tables::RESTORE], PARSE_OPT);
    let paths = all_operands(&a, after);
    let staged = a.on(&["--staged"], "--no-staged");
    let worktree = a.on(&["--worktree"], "--no-worktree") || !staged;
    let source = a.value(&["--source", "--no-source"]);
    let files = shown(cx, &paths);
    let s = short("restore");
    if a.on(&["--patch"], "--no-patch") {
        let verb = if worktree { "discard" } else { "unstage" };
        let o = op(Category::Edit, &patch_phrase(cx, verb, source, &paths), &s);
        return Some(if worktree {
            o.outputs(path_targets(cx, &paths))
        } else {
            o
        });
    }
    if !worktree {
        // Only the staged version changes; the file on disk stays.
        let phrase = match source {
            Some(src) => format!("stage the version of {files} from {}", src.text),
            None => format!("unstage {files}"),
        };
        return Some(op(Category::Edit, &phrase, &s));
    }
    if staged {
        let phrase = match source {
            Some(src) => format!(
                "restore {files} from {}, staged and in the working tree",
                src.text
            ),
            None => format!("unstage and discard {}", changes_to(cx, &paths)),
        };
        return Some(op(Category::Edit, &phrase, &s).outputs(path_targets(cx, &paths)));
    }
    Some(restore_files(cx, "restore", &a, source, &paths))
}

fn branch(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "branch", &[tables::BRANCH], PARSE_OPT);
    let ops = all_operands(&a, after);
    let s = short("branch");
    if a.on(&["--show-current"], "--no-show-current") {
        return Some(printed(
            Category::Print,
            "print the current branch".into(),
            &s,
        ));
    }
    if a.on(&["--delete"], "--no-delete") || a.has(&["-D"]) {
        let noun = if ops.len() == 1 { "branch" } else { "branches" };
        let remote = if a.has(&["--remotes"]) {
            "remote-tracking "
        } else {
            ""
        };
        let force = a.has(&["-D"]) || a.on(&["--force"], "--no-force");
        let notes: &[&str] = if force { &["even if not merged"] } else { &[] };
        return Some(op(
            Category::Delete,
            &noted(format!("delete the {remote}{noun} {}", texts(&ops)), notes),
            &s,
        ));
    }
    if a.on(&["--move"], "--no-move")
        || a.has(&["-M"])
        || a.on(&["--copy"], "--no-copy")
        || a.has(&["-C"])
    {
        let verb = if a.on(&["--copy"], "--no-copy") || a.has(&["-C"]) {
            "copy"
        } else {
            "rename"
        };
        let phrase = match ops.as_slice() {
            [new] => format!("{verb} the current branch to {}", new.text),
            [old, new, ..] => format!("{verb} the branch {} to {}", old.text, new.text),
            [] => format!("{verb} the current branch"),
        };
        let force = a.has(&["-M", "-C"]) || a.on(&["--force"], "--no-force");
        let notes: &[&str] = if force {
            &["replacing an existing one"]
        } else {
            &[]
        };
        return Some(op(Category::Edit, &noted(phrase, notes), &s));
    }
    if let Some(up) = a.value(&["--set-upstream-to", "--no-set-upstream-to"]) {
        let of = ops
            .first()
            .map_or("the current branch".to_string(), |w| w.text.clone());
        return Some(op(
            Category::Edit,
            &format!("set the upstream of {of} to {}", up.text),
            &s,
        ));
    }
    if a.on(&["--edit-description"], "--no-edit-description") {
        let of = ops
            .first()
            .map_or("the current branch".to_string(), |w| w.text.clone());
        return Some(op(
            Category::Edit,
            &format!("edit the description of {of}"),
            &s,
        ));
    }
    if a.on(&["--unset-upstream"], "--no-unset-upstream") {
        let of = ops
            .first()
            .map_or("the current branch".to_string(), |w| w.text.clone());
        return Some(op(
            Category::Edit,
            &format!("remove the upstream of {of}"),
            &s,
        ));
    }
    let listing = ops.is_empty()
        || a.on(&["--list"], "--no-list")
        || a.has(&[
            "--all",
            "--remotes",
            "--contains",
            "--no-contains",
            "--with",
            "--without",
            "--merged",
            "--no-merged",
            "--points-at",
        ]);
    if !listing {
        let phrase = match ops.as_slice() {
            [name, start, ..] if a.on(&["--force"], "--no-force") => {
                format!("move the branch {} to {}", name.text, start.text)
            }
            [name, start, ..] => format!("create the branch {} at {}", name.text, start.text),
            [name] if a.on(&["--force"], "--no-force") => {
                noted(format!("create the branch {}", name.text), &[RESETS])
            }
            [name] => format!("create the branch {}", name.text),
            [] => String::new(),
        };
        return Some(op(Category::Edit, &phrase, &s));
    }
    let scope = if a.has(&["--all"]) {
        "local and remote branches"
    } else if a.has(&["--remotes"]) {
        "remote branches"
    } else {
        "branches"
    };
    let mut phrase = format!("list {scope}");
    let current =
        |v: Option<&Word>, default: &str| v.map_or(default.to_string(), |w| w.text.clone());
    if a.has(&["--contains", "--with"]) {
        phrase.push_str(&format!(
            " containing {}",
            current(a.value(&["--contains", "--with"]), "the current commit")
        ));
    }
    if a.has(&["--no-contains", "--without"]) {
        phrase.push_str(&format!(
            " not containing {}",
            current(
                a.value(&["--no-contains", "--without"]),
                "the current commit"
            )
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
    if let Some(p) = a.value(&["--points-at", "--no-points-at"]) {
        phrase.push_str(&format!(" pointing at {}", p.text));
    }
    if !ops.is_empty() {
        phrase.push_str(&format!(
            " matching {}",
            list(ops.iter().map(|w| q(&w.text)).collect())
        ));
    }
    let notes: &[&str] = if a.on(&["--verbose"], "--no-verbose") {
        &["with their last commit"]
    } else {
        &[]
    };
    Some(printed(Category::Read, noted(phrase, notes), &s))
}

/// `--abort`, `--continue`, … of a merge, rebase, cherry-pick or revert in progress.
fn in_progress(a: &Args, noun: &str, sub: &str) -> Option<Operation> {
    let phrase = if a.on(&["--abort"], "--no-abort") {
        format!("abort the {noun}")
    } else if a.on(&["--continue"], "--no-continue") {
        format!("continue the {noun}")
    } else if a.on(&["--skip"], "--no-skip") {
        format!("skip the current commit of the {noun}")
    } else if a.on(&["--quit"], "--no-quit") {
        format!("stop the {noun}, keeping its changes")
    } else {
        return None;
    };
    Some(op(Category::Edit, &phrase, &short(sub)))
}

fn merge(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "merge", &[tables::MERGE], PARSE_OPT);
    if let Some(o) = in_progress(&a, "merge", "merge") {
        return Some(o);
    }
    let ops = all_operands(&a, after);
    let what = match ops.as_slice() {
        [] => "the upstream".to_string(),
        ops => texts(ops),
    };
    let mut notes = Vec::new();
    if a.has(&["--ff-only"]) {
        notes.push("fast-forward only");
    }
    if a.on(&["--no-ff"], "--ff") {
        notes.push("with a merge commit");
    }
    if a.on(&["--squash"], "--no-squash") {
        notes.push("squashed, not committed");
    } else if a.on(&["--no-commit"], "--commit") {
        notes.push("without committing");
    }
    let mut inputs = Vec::new();
    push_file(cx, &mut inputs, a.value(&["--file"]));
    Some(
        op(
            Category::Edit,
            &noted(format!("merge {what} into the current branch"), &notes),
            &short("merge"),
        )
        .inputs(inputs),
    )
}

fn rebase(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "rebase", &[tables::REBASE], PARSE_OPT);
    if let Some(o) = in_progress(&a, "rebase", "rebase") {
        return Some(o);
    }
    if a.has(&["--edit-todo"]) {
        return Some(op(Category::Edit, "edit the rebase plan", &short("rebase")));
    }
    if a.has(&["--show-current-patch"]) {
        return Some(printed(
            Category::Read,
            "show the patch the rebase stopped at".into(),
            &short("rebase"),
        ));
    }
    let ops = all_operands(&a, after);
    let root = a.on(&["--root"], "--no-root");
    let mut phrase = match (a.value(&["--onto", "--no-onto"]), ops.as_slice()) {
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
    if a.has(&["--interactive"]) {
        notes.push("interactively");
    }
    if a.on(&["--keep-base"], "--no-keep-base") {
        notes.push("keeping its base");
    }
    phrase = noted(phrase, &notes);
    let execs = a.values(&["--exec"]);
    let category = if !execs.is_empty() && a.on(&["--exec"], "--no-exec") {
        let cmds = list(execs.iter().map(|w| q(&w.text)).collect());
        phrase.push_str(&format!(", running {cmds} after each commit"));
        Category::RunCode
    } else {
        Category::Edit
    };
    Some(op(category, &phrase, &short("rebase")))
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

fn reset(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "reset", &[tables::RESET], PARSE_OPT);
    let s = short("reset");
    let mut inputs = Vec::new();
    push_file(
        cx,
        &mut inputs,
        a.value(&["--pathspec-from-file", "--no-pathspec-from-file"]),
    );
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
    if a.on(&["--patch"], "--no-patch") {
        let what = if paths.is_empty() {
            "changes".to_string()
        } else {
            shown(cx, &paths)
        };
        let mut phrase = format!("unstage parts of {what} interactively");
        if let Some(r) = rev.filter(|_| !from_head) {
            phrase.push_str(&format!(", taking them from {}", r.text));
        }
        return Some(op(Category::Edit, &phrase, &s).inputs(inputs));
    }
    if !paths.is_empty() {
        let files = shown(cx, &paths);
        let phrase = match rev.map(|r| r.text.as_str()) {
            None | Some("HEAD" | "@") => format!("unstage {files}"),
            Some(r) => format!("reset the staged {files} to {r}"),
        };
        return Some(op(Category::Edit, &phrase, &s).inputs(inputs));
    }
    let target = rev
        .map(|r| r.text.as_str())
        .filter(|t| !matches!(*t, "HEAD" | "@"));
    let back = target.and_then(commits_back);
    let last = |n: usize, its: &str, their: &str| match n {
        1 => format!("the last commit{its}"),
        n => format!("the last {n} commits{their}"),
    };
    let mode = a
        .flags
        .iter()
        .rev()
        .find_map(|(f, _)| {
            matches!(
                f.as_str(),
                "--hard" | "--soft" | "--mixed" | "--keep" | "--merge"
            )
            .then_some(f.as_str())
        })
        .unwrap_or("--mixed");
    let phrase = match mode {
        "--hard" => match (target, back) {
            (None, _) => "discard all uncommitted changes".to_string(),
            (_, Some(n)) => format!("drop {} and all uncommitted changes", last(n, "", "")),
            (Some(t), None) => {
                format!("reset the current branch to {t}, discarding all uncommitted changes")
            }
        },
        "--soft" => match (target, back) {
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
        },
        "--keep" | "--merge" => match (target, back) {
            (None, _) => "reset the merge state, keeping local changes".to_string(),
            (_, Some(n)) => format!("undo {}, keeping local changes", last(n, "", "")),
            (Some(t), None) => format!("reset the current branch to {t}, keeping local changes"),
        },
        _ => match (target, back) {
            (None, _) => "unstage all changes".to_string(),
            (_, Some(n)) => format!(
                "undo {}",
                last(n, ", keeping its changes", ", keeping their changes")
            ),
            (Some(t), None) => format!("reset the current branch to {t}, keeping the changes"),
        },
    };
    Some(op(Category::Edit, &phrase, &s).inputs(inputs))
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
    let which = |ops: &[&Word]| {
        ops.first()
            .map_or("the latest stash".to_string(), |w| w.text.clone())
    };
    Some(match action {
        "push" | "save" => {
            let table = if action == "save" {
                tables::STASH_SAVE
            } else {
                tables::STASH_PUSH
            };
            let (a, after) = git_args!(rest, "stash", &[table], PARSE_OPT);
            let mut inputs = Vec::new();
            push_file(
                cx,
                &mut inputs,
                a.value(&["--pathspec-from-file", "--no-pathspec-from-file"]),
            );
            let (paths, msg): (Vec<&Word>, Option<String>) = if action == "save" {
                let words: Vec<&str> = all_operands(&a, after)
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect();
                (Vec::new(), (!words.is_empty()).then(|| words.join(" ")))
            } else {
                (
                    all_operands(&a, after),
                    a.value(&["--message", "--no-message"])
                        .map(|w| w.text.clone()),
                )
            };
            let mut phrase = if a.on(&["--patch"], "--no-patch") {
                "stash parts of changes interactively".to_string()
            } else if !paths.is_empty() {
                format!("stash {}", changes_to(cx, &paths))
            } else if a.on(&["--staged"], "--no-staged") {
                "stash staged changes".to_string()
            } else {
                "stash uncommitted changes".to_string()
            };
            if a.on(&["--all"], "--no-all") {
                phrase.push_str(", including untracked and ignored files");
            } else if a.on(&["--include-untracked"], "--no-include-untracked") {
                phrase.push_str(", including untracked files");
            }
            let notes: &[&str] = if a.on(&["--keep-index"], "--no-keep-index") {
                &["keeping them staged"]
            } else {
                &[]
            };
            phrase = noted(phrase, notes);
            if let Some(m) = msg {
                phrase.push_str(&format!(": {}", message(&m)));
            }
            op(Category::Edit, &phrase, &s).inputs(inputs)
        }
        "pop" | "apply" => {
            let (a, after) = git_args!(rest, "stash", &[tables::STASH_APPLY], PARSE_OPT);
            let ops = all_operands(&a, after);
            let drop = if action == "pop" { " and drop it" } else { "" };
            let notes: &[&str] = if a.on(&["--index"], "--no-index") {
                &["restoring what was staged"]
            } else {
                &[]
            };
            op(
                Category::Edit,
                &noted(format!("apply {}{drop}", which(&ops)), notes),
                &s,
            )
        }
        "list" => {
            let _ = git_args!(
                rest,
                "stash",
                &[tables::LOG_CMD, tables::REV, tables::DIFF],
                REV_DIFF
            );
            printed(Category::Read, "list stashes".into(), &s)
        }
        "show" => {
            let (a, after) =
                git_args!(rest, "stash", &[tables::STASH_SHOW, tables::DIFF], REV_DIFF);
            let ops = all_operands(&a, after);
            let phrase = if a.has(&["--name-only", "--name-status"]) {
                format!("list the files changed in {}", which(&ops))
            } else {
                format!("show the changes in {}", which(&ops))
            };
            printed(Category::Read, phrase, &s)
        }
        "drop" => {
            let (a, after) = git_args!(rest, "stash", &[tables::STASH_DROP], PARSE_OPT);
            let ops = all_operands(&a, after);
            op(Category::Delete, &format!("delete {}", which(&ops)), &s)
        }
        "clear" => {
            let (a, after) = git_args!(rest, "stash", &[], PARSE_OPT);
            if !all_operands(&a, after).is_empty() {
                return None;
            }
            op(Category::Delete, "delete all stashes", &s)
        }
        "create" => {
            let _ = git_args!(rest, "stash", &[], PARSE_OPT);
            printed(
                Category::Print,
                "create a stash commit of the uncommitted changes and print its hash".into(),
                &s,
            )
        }
        "branch" => {
            let (a, after) = git_args!(rest, "stash", &[], PARSE_OPT);
            let ops = all_operands(&a, after);
            let name = ops.first()?.text.clone();
            let from = ops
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

fn tag(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "tag", &[tables::TAG], PARSE_OPT);
    let ops = all_operands(&a, after);
    let s = short("tag");
    if a.has(&["--delete"]) {
        let noun = if ops.len() == 1 { "tag" } else { "tags" };
        return Some(op(
            Category::Delete,
            &format!("delete the {noun} {}", texts(&ops)),
            &s,
        ));
    }
    if a.has(&["--verify"]) {
        return Some(printed(
            Category::Other,
            format!("verify the tag {}", texts(&ops)),
            &s,
        ));
    }
    let listing = ops.is_empty()
        || a.has(&[
            "--list",
            "--points-at",
            "--contains",
            "--no-contains",
            "--with",
            "--without",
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
        if let Some(p) = a.value(&["--points-at", "--no-points-at"]) {
            phrase.push_str(&format!(" pointing at {}", p.text));
        }
        if a.has(&["--contains", "--with"]) {
            let c = a
                .value(&["--contains", "--with"])
                .map_or("the current commit".to_string(), |w| w.text.clone());
            phrase.push_str(&format!(" containing {c}"));
        }
        if let Some(m) = a.value(&["--merged"]) {
            phrase.push_str(&format!(" merged into {}", m.text));
        }
        return Some(printed(Category::Read, phrase, &s));
    }
    let annotated = a.on(&["--annotate"], "--no-annotate")
        || a.on(&["--sign"], "--no-sign")
        || a.value(&["--local-user", "--no-local-user"]).is_some()
        || a.has(&["--message"])
        || a.on(&["--file"], "--no-file");
    let kind = if annotated { "annotated tag" } else { "tag" };
    let mut phrase = format!("create the {kind} {}", ops[0].text);
    if let Some(at) = ops.get(1) {
        phrase.push_str(&format!(" at {}", at.text));
    }
    if a.on(&["--force"], "--no-force") {
        phrase.push_str(" (replacing an existing one)");
    }
    let mut inputs = Vec::new();
    if let Some(m) = a.value(&["--message"]) {
        phrase.push_str(&format!(": {}", message(&m.text)));
    } else if let Some(f) = a.value(&["--file", "--no-file"]) {
        phrase.push_str(&format!(" with the message in {}", cx.show(f)));
        push_file(cx, &mut inputs, Some(f));
    }
    Some(op(Category::Edit, &phrase, &s).inputs(inputs))
}

fn remote(cx: &Cx) -> Option<Operation> {
    let (pre, pre_after) = git_args!(cx.args, "remote", &[tables::REMOTE_LIST], STOP_AT_OPERAND);
    let rest_words = all_operands(&pre, pre_after);
    let Some((action_word, rest_slice)) = rest_words.split_first() else {
        let notes: &[&str] = if pre.on(&["--verbose"], "--no-verbose") {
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
    // Slice the original `cx.args` after `action_word` so `&[Word]` borrows directly.
    let offset = cx.args.len() - rest_slice.len();
    let rest = &cx.args[offset..];
    let action = action_word.text.as_str();
    let s = format!("git remote {action}");
    let (table, need_exact): (&[opts::Table], _) = match action {
        "add" => (&[tables::REMOTE_ADD], true),
        "remove" | "rm" => (&[], true),
        "rename" => (&[tables::REMOTE_RENAME], true),
        "set-url" => (&[tables::REMOTE_SET_URL], true),
        "set-branches" => (&[tables::REMOTE_SET_BRANCHES], true),
        "get-url" => (&[tables::REMOTE_GET_URL], true),
        "show" => (&[tables::REMOTE_SHOW], true),
        "prune" => (&[tables::REMOTE_PRUNE], true),
        "set-head" => (&[tables::REMOTE_SET_HEAD], true),
        "update" => (&[tables::REMOTE_UPDATE], false),
        _ => return None,
    };
    let _ = need_exact;
    let (a, after) = git_args!(rest, "remote", table, PARSE_OPT);
    let ops = all_operands(&a, after);
    let name = |i: usize| ops.get(i).map_or(String::new(), |w| w.text.clone());
    Some(match action {
        "add" => {
            if ops.len() < 2 {
                return None;
            }
            let fetch = if a.on(&["--fetch"], "--no-fetch") {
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
        "remove" | "rm" => {
            if ops.is_empty() {
                return None;
            }
            op(
                Category::Delete,
                &format!("remove the remote {}", name(0)),
                &s,
            )
        }
        "rename" => {
            if ops.len() < 2 {
                return None;
            }
            op(
                Category::Edit,
                &format!("rename the remote {} to {}", name(0), name(1)),
                &s,
            )
        }
        "set-url" => {
            if ops.len() < 2 {
                return None;
            }
            let push = if a.on(&["--push"], "--no-push") {
                "push "
            } else {
                ""
            };
            let phrase = if a.on(&["--delete"], "--no-delete") {
                format!("remove the {push}URL {} from {}", name(1), name(0))
            } else if a.on(&["--add"], "--no-add") {
                format!("add the {push}URL {} to {}", name(1), name(0))
            } else {
                format!("set the {push}URL of {} to {}", name(0), name(1))
            };
            op(Category::Edit, &phrase, &s)
        }
        "set-branches" => {
            if ops.is_empty() {
                return None;
            }
            op(
                Category::Edit,
                &format!("set the branches tracked from {}", name(0)),
                &s,
            )
        }
        "get-url" => {
            if ops.is_empty() {
                return None;
            }
            printed(Category::Print, format!("print the URL of {}", name(0)), &s)
        }
        "show" => {
            if ops.is_empty() {
                return None;
            }
            printed(
                Category::Read,
                format!("show details of the remote {}", name(0)),
                &s,
            )
        }
        "prune" if a.on(&["--dry-run"], "--no-dry-run") => {
            if ops.is_empty() {
                return None;
            }
            printed(
                Category::Read,
                format!("list the branches of {} that would be pruned", texts(&ops)),
                &s,
            )
        }
        "prune" => {
            if ops.is_empty() {
                return None;
            }
            op(
                Category::Edit,
                &format!("forget deleted branches of {}", texts(&ops)),
                &s,
            )
        }
        "set-head" => {
            if ops.is_empty() {
                return None;
            }
            let phrase = if a.on(&["--delete"], "--no-delete") {
                format!("remove the default branch of {}", name(0))
            } else if a.on(&["--auto"], "--no-auto") {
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
                texts(&ops)
            };
            let notes: &[&str] = if a.on(&["--prune"], "--no-prune") {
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

fn rm(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "rm", &[tables::RM], PARSE_OPT);
    let paths = all_operands(&a, after);
    let files = cx.files_phrase(&paths).unwrap_or_default();
    let s = short("rm");
    let one = paths.len() == 1 && !cx.io.args_from_stdin;
    if a.on(&["--cached"], "--no-cached") {
        let keeping = if one {
            "keeping the file"
        } else {
            "keeping the files"
        };
        return Some(op(
            Category::Edit,
            &format!("stop tracking {files} ({keeping})"),
            &s,
        ));
    }
    if a.on(&["--dry-run"], "--no-dry-run") {
        return Some(printed(
            Category::Find,
            format!("list which of {files} would be deleted"),
            &s,
        ));
    }
    let rec = if a.has(&["-r"]) {
        " (with everything inside)"
    } else {
        ""
    };
    let it = if one { "it" } else { "them" };
    let kept: Vec<&Word> = paths.iter().filter(|w| is_file_path(w)).copied().collect();
    Some(
        op(
            Category::Delete,
            &format!("delete {files}{rec} and stop tracking {it}"),
            &s,
        )
        .outputs(cx.deleted_targets(&kept)),
    )
}

fn mv(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "mv", &[tables::MV], PARSE_OPT);
    let words = all_operands(&a, after);
    let s = short("mv");
    let Some((dest, sources)) = words.split_last() else {
        return Some(op(Category::Move, "move files", &s));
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
    if a.on(&["--dry-run"], "--no-dry-run") {
        let gerund = if rename { "renaming" } else { "moving" };
        return Some(printed(
            Category::Read,
            format!(
                "check what {gerund} {} to {} would do",
                shown(cx, sources),
                cx.show(dest)
            ),
            &s,
        ));
    }
    let inputs = cx.targets(sources);
    let mut outputs = vec![cx.target(dest)];
    outputs.extend(inputs.iter().cloned());
    Some(
        op(
            Category::Move,
            &format!("{verb} {} to {}", shown(cx, sources), cx.show(dest)),
            &s,
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

fn worktree(cx: &Cx) -> Option<Operation> {
    if matches!(cx.args, [w] if matches!(w.text.as_str(), "-h" | "--help")) {
        return Some(help_for("worktree"));
    }
    let action = cx.args.first()?.text.as_str();
    let rest = &cx.args[1..];
    let s = format!("git worktree {action}");
    Some(match action {
        "add" => {
            let (a, after) = git_args!(rest, "worktree", &[tables::WORKTREE_ADD], PARSE_OPT);
            let ops = all_operands(&a, after);
            let dir = ops.first()?;
            let commit = ops.get(1);
            let mut phrase = format!("create a worktree at {}", cx.show(dir));
            if let Some(new) = a.value(&["-b", "-B"]) {
                phrase.push_str(&format!(" on the new branch {}", new.text));
                if let Some(c) = commit {
                    phrase.push_str(&format!(" from {}", c.text));
                }
                if a.has(&["-B"]) {
                    phrase = noted(phrase, &[RESETS]);
                }
            } else if a.on(&["--detach"], "--no-detach") {
                let at = commit.map_or("the current commit".to_string(), |c| c.text.clone());
                phrase.push_str(&format!(" on {at} (detached)"));
            } else if let Some(c) = commit {
                phrase.push_str(&format!(" on {}", c.text));
            }
            op(Category::Write, &phrase, &s).outputs(vec![cx.target(dir)])
        }
        "remove" => {
            let (a, after) = git_args!(rest, "worktree", &[tables::WORKTREE_REMOVE], PARSE_OPT);
            let ops = all_operands(&a, after);
            let dir = ops.first()?;
            let notes: &[&str] = if a.on(&["--force"], "--no-force") {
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
        "list" => {
            let (a, after) = git_args!(rest, "worktree", &[tables::WORKTREE_LIST], PARSE_OPT);
            if !all_operands(&a, after).is_empty() {
                return None;
            }
            printed(Category::Read, "list worktrees".into(), &s)
        }
        "prune" => {
            let (a, after) = git_args!(rest, "worktree", &[tables::WORKTREE_PRUNE], PARSE_OPT);
            if !all_operands(&a, after).is_empty() {
                return None;
            }
            if a.on(&["--dry-run"], "--no-dry-run") {
                printed(
                    Category::Read,
                    "list records of deleted worktrees that would be cleaned up".into(),
                    &s,
                )
            } else {
                op(Category::Other, "clean up records of deleted worktrees", &s)
            }
        }
        "move" => {
            let (a, after) = git_args!(rest, "worktree", &[tables::WORKTREE_MOVE], PARSE_OPT);
            let ops = all_operands(&a, after);
            let [from, to, ..] = ops.as_slice() else {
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
            let table: &[opts::Table] = if action == "lock" {
                &[tables::WORKTREE_LOCK]
            } else {
                &[]
            };
            let (a, after) = git_args!(rest, "worktree", table, PARSE_OPT);
            let ops = all_operands(&a, after);
            let dir = ops.first()?;
            op(
                Category::Other,
                &format!("{action} the worktree {}", cx.show(dir)),
                &s,
            )
        }
        "repair" => {
            let _ = git_args!(rest, "worktree", &[tables::WORKTREE_REPAIR], PARSE_OPT);
            op(Category::Other, "repair the worktree records", &s)
        }
        _ => return None,
    })
}

/// `cherry-pick` and `revert`.
fn pick(cx: &Cx, sub: &str) -> Option<Operation> {
    let table = if sub == "revert" {
        tables::REVERT
    } else {
        tables::CHERRY_PICK
    };
    let (a, after) = git_args!(cx.args, sub, &[table], PARSE_OPT);
    if let Some(o) = in_progress(&a, sub, sub) {
        return Some(o);
    }
    let ops = all_operands(&a, after);
    let commits = match ops.as_slice() {
        [] => "commits".to_string(),
        [r] => match range(&r.text) {
            Some((x, y, sym)) => format!("the commits {}", range_phrase(x, y, sym)),
            None => format!("commit {}", r.text),
        },
        many => format!("commits {}", texts(many)),
    };
    let no_commit = a.on(&["--no-commit"], "--commit");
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
    Some(op(Category::Edit, &phrase, &short(sub)))
}

fn clean(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "clean", &[tables::CLEAN], PARSE_OPT);
    let mut paths = all_operands(&a, after);
    // `:!keep`, `:^keep`: what stays. Other pathspecs with a `:` are no paths.
    let mut kept = Vec::new();
    paths.retain(|w| {
        let name = w.text.strip_prefix(":!").or(w.text.strip_prefix(":^"));
        kept.extend(name.map(q));
        name.is_none()
    });
    if paths.iter().any(|w| w.text.starts_with(':')) {
        return None;
    }
    let dot = word(cx, ".");
    let places: Vec<&Word> = if paths.is_empty() { vec![&dot] } else { paths };
    let kept = (!kept.is_empty()).then(|| format!("skipping {}", list(kept)));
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
    if a.on(&["--dry-run"], "--no-dry-run") {
        return Some(printed(
            Category::Find,
            noted(
                format!("list {what} that would be deleted in {where_}"),
                kept.as_deref().as_slice(),
            ),
            &s,
        ));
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
                conditions: std::iter::once(condition.to_string())
                    .chain(kept.clone())
                    .collect(),
            })
        })
        .collect();
    let mut notes: Vec<&str> = kept.as_deref().into_iter().collect();
    if a.on(&["--interactive"], "--no-interactive") {
        notes.push("interactively");
    }
    Some(
        op(
            Category::Delete,
            &noted(format!("delete {what} in {where_}"), &notes),
            &s,
        )
        .outputs(outputs),
    )
}

fn config(cx: &Cx) -> Option<Operation> {
    // `git config get|set|…` (git 2.46+): subcommand must come first.
    let sub_action = cx.args.first().map(|w| w.text.as_str()).filter(|t| {
        matches!(
            *t,
            "get" | "set" | "unset" | "list" | "edit" | "rename-section" | "remove-section"
        )
    });
    let (a, after) = match sub_action {
        Some("get") => git_args!(
            &cx.args[1..],
            "config",
            &[
                tables::CONFIG_LOC,
                tables::CONFIG_TYPE,
                tables::CONFIG_DISPLAY,
                tables::CONFIG_GET
            ],
            PARSE_OPT
        ),
        Some("set") => git_args!(
            &cx.args[1..],
            "config",
            &[tables::CONFIG_LOC, tables::CONFIG_TYPE, tables::CONFIG_SET],
            PARSE_OPT
        ),
        Some("unset") => git_args!(
            &cx.args[1..],
            "config",
            &[tables::CONFIG_LOC, tables::CONFIG_UNSET],
            PARSE_OPT
        ),
        Some("list") => git_args!(
            &cx.args[1..],
            "config",
            &[
                tables::CONFIG_LOC,
                tables::CONFIG_TYPE,
                tables::CONFIG_DISPLAY
            ],
            PARSE_OPT
        ),
        Some("edit" | "rename-section" | "remove-section") => {
            git_args!(&cx.args[1..], "config", &[tables::CONFIG_LOC], PARSE_OPT)
        }
        _ => git_args!(
            cx.args,
            "config",
            &[
                tables::CONFIG_LOC,
                tables::CONFIG_TYPE,
                tables::CONFIG_DISPLAY,
                tables::CONFIG_LEGACY
            ],
            PARSE_OPT
        ),
    };
    let ops = all_operands(&a, after);
    let mut scope = String::new();
    let file = a.value(&["--file", "--no-file"]);
    if let Some(f) = file {
        scope.push_str(&format!(" in {}", cx.show(f)));
    }
    if a.on(&["--global"], "--no-global") {
        scope.push_str(" (global)");
    } else if a.on(&["--system"], "--no-system") {
        scope.push_str(" (system)");
    }
    let s = short("config");
    let key = ops.first().map(|w| w.text.clone());
    let value = ops.get(1).map(|w| w.text.clone());
    let action = match sub_action {
        Some("get") if a.value(&["--url", "--no-url"]).is_some() => "get-urlmatch",
        Some("get") if a.on(&["--regexp"], "--no-regexp") => "get-regexp",
        Some(t) => t,
        None if a.on(&["--list"], "--no-list") => "list",
        None if a.on(&["--unset"], "--no-unset") || a.on(&["--unset-all"], "--no-unset-all") => {
            "unset"
        }
        None if a.on(&["--remove-section"], "--no-remove-section") => "remove-section",
        None if a.on(&["--rename-section"], "--no-rename-section") => "rename-section",
        None if a.on(&["--get-regexp"], "--no-get-regexp") => "get-regexp",
        None if a.on(&["--get-urlmatch"], "--no-get-urlmatch") => "get-urlmatch",
        None if a.on(&["--get-color"], "--no-get-color")
            || a.on(&["--get-colorbool"], "--no-get-colorbool") =>
        {
            "get"
        }
        None if a.on(&["--add"], "--no-add") => "add",
        None if a.on(&["--edit"], "--no-edit") => "edit",
        None if a.on(&["--get"], "--no-get")
            || a.on(&["--get-all"], "--no-get-all")
            || ops.len() == 1 =>
        {
            "get"
        }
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
            let url = a
                .value(&["--url", "--no-url"])
                .map(|w| w.text.clone())
                .or(value);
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

fn init(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "init", &[tables::INIT], PARSE_OPT);
    let ops = all_operands(&a, after);
    let dir = ops.first().copied();
    let place = dir.map_or_else(|| cx.here(), |w| cx.show(w));
    let bare = if a.on(&["--bare"], "--no-bare") {
        "bare "
    } else {
        ""
    };
    let mut phrase = format!("create a {bare}git repository in {place}");
    if let Some(b) = a.value(&["--initial-branch", "--no-initial-branch"]) {
        phrase.push_str(&format!(" (first branch {})", b.text));
    }
    let mut inputs = Vec::new();
    push_file(cx, &mut inputs, a.value(&["--template", "--no-template"]));
    let mut outputs: Vec<Target> = dir.map(|w| vec![cx.target(w)]).unwrap_or_default();
    push_file(
        cx,
        &mut outputs,
        a.value(&["--separate-git-dir", "--no-separate-git-dir"]),
    );
    Some(
        op(Category::Write, &phrase, &short("init"))
            .inputs(inputs)
            .outputs(outputs),
    )
}

fn apply(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "apply", &[tables::APPLY], PARSE_OPT);
    let patches = all_operands(&a, after);
    let s = short("apply");
    let name = if patches.is_empty() {
        match &cx.io.stdin {
            Stdin::File(f) => f.text.clone(),
            Stdin::Text(_) => "the given patch".into(),
            _ => "the patch from the input".into(),
        }
    } else {
        shown(cx, &patches)
    };
    let what = if patches.is_empty() && !matches!(cx.io.stdin, Stdin::File(_)) {
        name.clone()
    } else if patches.len() > 1 {
        format!("the patches {name}")
    } else {
        format!("the patch {name}")
    };
    let inputs = cx.inputs(&patches);
    let reverse = a.on(&["--reverse"], "--no-reverse");
    if a.on(&["--check"], "--no-check") {
        let verb = if reverse {
            "can be reversed"
        } else {
            "applies"
        };
        return Some(
            op(Category::Other, &format!("check whether {name} {verb}"), &s).inputs(inputs),
        );
    }
    if (a.on(&["--stat"], "--no-stat")
        || a.on(&["--numstat"], "--no-numstat")
        || a.on(&["--summary"], "--no-summary"))
        && !a.on(&["--apply"], "--no-apply")
    {
        return Some(printed(Category::Read, format!("summarize {what}"), &s).inputs(inputs));
    }
    let mut phrase = if reverse {
        format!("reverse {what}")
    } else {
        format!("apply {what}")
    };
    if a.on(&["--cached"], "--no-cached") {
        phrase.push_str(" to the staged changes only");
    } else if a.on(&["--index"], "--no-index") {
        phrase.push_str(" to the files and the staged changes");
    }
    let notes: &[&str] = if a.on(&["--3way"], "--no-3way") {
        &["with a three-way merge"]
    } else {
        &[]
    };
    Some(op(Category::Edit, &noted(phrase, notes), &s).inputs(inputs))
}

fn bisect(cx: &Cx) -> Option<Operation> {
    if matches!(cx.args, [w] if matches!(w.text.as_str(), "-h" | "--help")) {
        return Some(help_for("bisect"));
    }
    let action = cx.args.first()?.text.as_str();
    let rest = &cx.args[1..];
    let s = format!("git bisect {action}");
    let format_revs = |ops: &[&Word]| {
        if ops.is_empty() {
            "the current commit".to_string()
        } else {
            list(ops.iter().map(|w| w.text.clone()).collect())
        }
    };
    Some(match action {
        "start" => {
            let _ = git_args!(rest, "bisect", &[tables::BISECT_START], PARSE_OPT);
            op(Category::Other, "start a bisect", &s)
        }
        "good" | "bad" | "new" | "old" => {
            let (a, after) = git_args!(rest, "bisect", &[], PARSE_OPT);
            let ops = all_operands(&a, after);
            op(
                Category::Other,
                &format!("mark {} as {action}", format_revs(&ops)),
                &s,
            )
        }
        "skip" => {
            let (a, after) = git_args!(rest, "bisect", &[], PARSE_OPT);
            let ops = all_operands(&a, after);
            op(
                Category::Other,
                &format!("skip {} in the bisect", format_revs(&ops)),
                &s,
            )
        }
        "reset" => {
            let (a, after) = git_args!(rest, "bisect", &[], PARSE_OPT);
            if all_operands(&a, after).len() > 1 {
                return None;
            }
            op(Category::Other, "end the bisect", &s)
        }
        "run" => {
            if rest.is_empty() {
                return None;
            }
            let cmd: Vec<&str> = rest.iter().map(|w| w.text.as_str()).collect();
            op(
                Category::Other,
                &format!("find the first bad commit by running {}", q(&cmd.join(" "))),
                &s,
            )
        }
        "log" => {
            let (a, after) = git_args!(rest, "bisect", &[], PARSE_OPT);
            if !all_operands(&a, after).is_empty() {
                return None;
            }
            printed(Category::Read, "show the bisect log".into(), &s)
        }
        "visualize" | "view" => {
            let _ = git_args!(
                rest,
                "bisect",
                &[tables::LOG_CMD, tables::REV, tables::DIFF],
                REV_DIFF
            );
            printed(Category::Read, "show the commits left to test".into(), &s)
        }
        "replay" => {
            let (a, after) = git_args!(rest, "bisect", &[], PARSE_OPT);
            let ops = all_operands(&a, after);
            let [file] = ops.as_slice() else {
                return None;
            };
            op(
                Category::Other,
                &format!("replay the bisect log {}", file.text),
                &s,
            )
            .inputs(vec![cx.target(file)])
        }
        _ => return None,
    })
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

fn push(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "push", &[tables::PUSH], PARSE_OPT);
    let ops = all_operands(&a, after);
    let remote = ops
        .first()
        .copied()
        .or_else(|| a.value(&["--repo", "--no-repo"]));
    let refs = ops.get(1..).unwrap_or_default();
    let to = remote.map_or(String::new(), |r| format!(" to {}", r.text));
    let on = remote.map_or(" on the remote".to_string(), |r| format!(" on {}", r.text));
    let lease = a.on(&["--force-with-lease"], "--no-force-with-lease");
    let force =
        lease || a.on(&["--force"], "--no-force") || refs.iter().any(|w| w.text.starts_with('+'));
    let verb = if force { "force-push" } else { "push" };
    let deleted: Vec<&str> = refs
        .iter()
        .filter_map(|w| w.text.strip_prefix(':'))
        .filter(|d| !d.is_empty())
        .collect();
    let phrase = if a.on(&["--delete"], "--no-delete") {
        format!("delete {}{on}", list(refspecs(refs)))
    } else if !refs.is_empty() && deleted.len() == refs.len() {
        format!(
            "delete {}{on}",
            list(deleted.iter().map(|d| d.to_string()).collect())
        )
    } else {
        let specs = refspecs(refs);
        let specs: Vec<&str> = specs.iter().map(|s| s.trim_start_matches('+')).collect();
        match specs.as_slice() {
            [] if a.on(&["--tags"], "--no-tags") => format!("{verb} all tags{to}"),
            [] if a.on(&["--all"], "--no-all") || a.on(&["--branches"], "--no-branches") => {
                format!("{verb} all branches{to}")
            }
            [] if a.on(&["--mirror"], "--no-mirror") => format!("mirror all refs{to}"),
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
    if a.on(&["--dry-run"], "--no-dry-run") {
        return Some(dry_run(&phrase, "push"));
    }
    let mut notes = Vec::new();
    if !refs.is_empty() && a.on(&["--tags"], "--no-tags") {
        notes.push("with all tags");
    }
    if a.on(&["--mirror"], "--no-mirror") {
        notes.push("overwriting refs there and deleting those gone here");
    }
    if lease {
        notes.push("only if unchanged there");
    }
    if a.on(&["--set-upstream"], "--no-set-upstream") {
        notes.push("and track it");
    }
    if a.on(&["--follow-tags"], "--no-follow-tags") {
        notes.push("with their tags");
    }
    if a.on(&["--prune"], "--no-prune") {
        notes.push("deleting remote branches gone here");
    }
    if a.on(&["--no-verify"], "--verify") {
        notes.push("skipping hooks");
    }
    Some(op(Category::Send, &noted(phrase, &notes), &short("push")).outputs(url_targets(remote)))
}

/// The refspecs of `git push`; `tag NAME` is one: "the tag NAME".
fn refspecs(refs: &[&Word]) -> Vec<String> {
    let mut out = Vec::new();
    let mut words = refs.iter();
    while let Some(w) = words.next() {
        match words.as_slice().first() {
            Some(name) if w.text == "tag" => {
                out.push(format!("the tag {}", name.text));
                words.next();
            }
            _ => out.push(w.text.clone()),
        }
    }
    out
}

fn pull(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "pull", &[tables::PULL], PARSE_OPT);
    // `git pull` forwards detached `-j` / `--jobs` as `--jobs=` (empty), which fails in git.
    if a.detached(&["--jobs"]) {
        return None;
    }
    let ops = all_operands(&a, after);
    let remote = ops.first().copied();
    let phrase = match ops.as_slice() {
        [] => "pull changes into the current branch".to_string(),
        [r] => format!("pull changes from {}", r.text),
        [r, refs @ ..] => format!("pull {} from {}", texts(refs), r.text),
    };
    let mut notes = Vec::new();
    let rebase = a.on(&["--rebase"], "--no-rebase")
        && a.value(&["--rebase", "--no-rebase"])
            .is_none_or(|v| v.text != "false" && v.text != "no");
    if rebase {
        notes.push("rebasing local commits");
    }
    if a.on(&["--dry-run"], "--no-dry-run") {
        return Some(dry_run(&phrase, "pull"));
    }
    if a.has(&["--ff-only"]) {
        notes.push("fast-forward only");
    }
    if a.on(&["--squash"], "--no-squash") {
        notes.push("squashed, not committed");
    } else if a.on(&["--no-commit"], "--commit") {
        notes.push("without committing");
    }
    if a.on(&["--prune"], "--no-prune") {
        notes.push("pruning deleted branches");
    }
    Some(op(Category::Fetch, &noted(phrase, &notes), &short("pull")).inputs(url_targets(remote)))
}

fn fetch(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "fetch", &[tables::FETCH], PARSE_OPT);
    let ops = all_operands(&a, after);
    let remote = ops.first().copied();
    let phrase = if a.on(&["--all"], "--no-all") {
        "fetch changes from all remotes".to_string()
    } else if a.on(&["--multiple"], "--no-multiple") {
        format!("fetch changes from {}", texts(&ops))
    } else {
        match ops.as_slice() {
            [] => "fetch changes from the remote".to_string(),
            [r] => format!("fetch changes from {}", r.text),
            [r, refs @ ..] => format!("fetch {} from {}", texts(refs), r.text),
        }
    };
    if a.on(&["--dry-run"], "--no-dry-run") {
        return Some(dry_run(&phrase, "fetch"));
    }
    let mut notes = Vec::new();
    if a.on(&["--tags"], "--no-tags") {
        notes.push("with tags");
    }
    if a.on(&["--prune"], "--no-prune") {
        notes.push("pruning deleted branches");
    }
    if a.on(&["--prune-tags"], "--no-prune-tags") {
        notes.push("pruning deleted tags");
    }
    if a.has(&["--unshallow"]) {
        notes.push("with the full history");
    }
    Some(op(Category::Fetch, &noted(phrase, &notes), &short("fetch")).inputs(url_targets(remote)))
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

fn clone(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "clone", &[tables::CLONE], PARSE_OPT);
    let ops = all_operands(&a, after);
    let s = short("clone");
    let Some(url) = ops.first().copied() else {
        return Some(op(Category::Fetch, "clone a repository", &s));
    };
    let bare = a.on(&["--bare"], "--no-bare") || a.on(&["--mirror"], "--no-mirror");
    let derived = clone_dir(url).map(|d| word(cx, &if bare { format!("{d}.git") } else { d }));
    let dir = ops.get(1).copied().or(derived.as_ref());
    let mut phrase = format!("clone {}", url.text);
    if let Some(d) = dir {
        phrase.push_str(&format!(" into {}", cx.show(d)));
    }
    let mut notes = Vec::new();
    let branch = a
        .value(&["--branch", "--no-branch"])
        .map(|b| format!("branch {}", b.text));
    if let Some(b) = &branch {
        notes.push(b.as_str());
    }
    let depth = a
        .value(&["--depth", "--no-depth"])
        .map(|d| match d.text.as_str() {
            "1" => "only the last commit".to_string(),
            n => format!("only the last {n} commits"),
        });
    if let Some(d) = &depth {
        notes.push(d.as_str());
    }
    if a.on(&["--mirror"], "--no-mirror") {
        notes.push("mirror");
    } else if a.on(&["--bare"], "--no-bare") {
        notes.push("bare");
    } else if a.on(&["--no-checkout"], "--checkout") {
        notes.push("without checking out files");
    }
    if a.on(&["--recursive"], "--no-recursive")
        || a.on(&["--recurse-submodules"], "--no-recurse-submodules")
    {
        notes.push("with submodules");
    }
    let mut inputs = if is_url(&url.text) {
        url_targets(Some(url))
    } else {
        vec![cx.target(url)]
    };
    push_file(cx, &mut inputs, a.value(&["--template", "--no-template"]));
    for f in a.values(&["--reference", "--reference-if-able"]) {
        push_file(cx, &mut inputs, Some(f));
    }
    let mut outputs: Vec<Target> = dir.map(|d| vec![cx.target(d)]).unwrap_or_default();
    push_file(
        cx,
        &mut outputs,
        a.value(&["--separate-git-dir", "--no-separate-git-dir"]),
    );
    Some(
        op(Category::Fetch, &noted(phrase, &notes), &s)
            .inputs(inputs)
            .outputs(outputs),
    )
}

fn ls_remote(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "ls-remote", &[tables::LS_REMOTE], PARSE_OPT);
    let ops = all_operands(&a, after);
    let remote = ops.first().copied();
    let name = remote.map_or("the remote".to_string(), |r| r.text.clone());
    let s = short("ls-remote");
    if a.on(&["--get-url"], "--no-get-url") {
        return Some(printed(
            Category::Print,
            format!("print the URL of {name}"),
            &s,
        ));
    }
    let noun = if a.on(&["--tags"], "--no-tags") {
        "tags"
    } else if a.on(&["--heads"], "--no-heads") || a.on(&["--branches"], "--no-branches") {
        "branches"
    } else {
        "refs"
    };
    let mut phrase = format!("list the {noun} of {name}");
    let patterns = ops.get(1..).unwrap_or_default();
    if !patterns.is_empty() {
        phrase.push_str(&format!(
            " matching {}",
            list(patterns.iter().map(|w| q(&w.text)).collect())
        ));
    }
    Some(printed(Category::Fetch, phrase, &s).inputs(url_targets(remote)))
}

fn submodule(cx: &Cx) -> Option<Operation> {
    let (pre, pre_after) = git_args!(
        cx.args,
        "submodule",
        &[tables::SUBMODULE_PRE],
        STOP_AT_OPERAND
    );
    let rest_words = all_operands(&pre, pre_after);
    let (action, rest) = match rest_words.split_first() {
        None => ("status", &cx.args[cx.args.len()..]),
        Some((w, tail)) => {
            let offset = cx.args.len() - tail.len();
            (w.text.as_str(), &cx.args[offset..])
        }
    };
    let s = format!("git submodule {action}");
    Some(match action {
        "status" => {
            let _ = git_args!(rest, "submodule", &[tables::SUBMODULE_STATUS], PARSE_OPT);
            printed(Category::Read, "show the submodule status".into(), &s)
        }
        "update" => {
            let (a, _) = git_args!(rest, "submodule", &[tables::SUBMODULE_UPDATE], PARSE_OPT);
            let notes: &[&str] = if a.on(&["--init"], "--no-init") {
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
        "init" => {
            let _ = git_args!(rest, "submodule", &[tables::SUBMODULE_INIT], PARSE_OPT);
            op(Category::Edit, "initialize the submodules", &s)
        }
        "sync" => {
            let _ = git_args!(rest, "submodule", &[tables::SUBMODULE_SYNC], PARSE_OPT);
            op(Category::Edit, "update the submodule URLs", &s)
        }
        "add" => {
            let (a, after) = git_args!(rest, "submodule", &[tables::SUBMODULE_ADD], PARSE_OPT);
            let ops = all_operands(&a, after);
            let url = ops.first()?;
            let at = ops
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

fn format_patch(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(
        cx.args,
        "format-patch",
        &[tables::FORMAT_PATCH_CMD, tables::REV, tables::DIFF],
        REV_DIFF
    );
    let ops = all_operands(&a, after);
    let commits = match (a.value(&["-#"]), ops.as_slice()) {
        (Some(n), _) if n.text == "1" => "the last commit".to_string(),
        (Some(n), _) => format!("the last {} commits", n.text),
        (None, [r]) => match range(&r.text) {
            Some((x, y, sym)) => format!("the commits {}", range_phrase(x, y, sym)),
            None => format!("the commits since {}", r.text),
        },
        (None, many) => format!("the commits of {}", texts(many)),
    };
    let s = short("format-patch");
    let mut inputs = Vec::new();
    push_file(
        cx,
        &mut inputs,
        a.value(&["--description-file", "--no-description-file"]),
    );
    push_file(
        cx,
        &mut inputs,
        a.value(&["--signature-file", "--no-signature-file"]),
    );
    if a.on(&["--stdout"], "--no-stdout") {
        return Some(
            printed(Category::Print, format!("print {commits} as patches"), &s).inputs(inputs),
        );
    }
    let dir = a.value(&["--output-directory"]);
    let into = dir
        .map(|d| format!(" in {}", cx.show(d)))
        .unwrap_or_default();
    Some(
        op(
            Category::Write,
            &format!("save {commits} as patch files{into}"),
            &s,
        )
        .inputs(inputs)
        .outputs(dir.map(|d| vec![cx.target(d)]).unwrap_or_default()),
    )
}

fn archive(cx: &Cx) -> Option<Operation> {
    let (a, after) = git_args!(cx.args, "archive", &[tables::ARCHIVE], PARSE_OPT);
    let ops = all_operands(&a, after);
    if a.on(&["--list"], "--no-list") {
        return Some(printed(
            Category::Print,
            "list the archive formats".into(),
            &short("archive"),
        ));
    }
    let tree = ops.first().map_or("HEAD".to_string(), |w| w.text.clone());
    let s = short("archive");
    let mut inputs = Vec::new();
    for f in a.values(&["--add-file"]) {
        push_file(cx, &mut inputs, Some(f));
    }
    Some(match a.value(&["--output", "--no-output"]) {
        Some(out) => op(
            Category::Archive,
            &format!("pack {tree} into {}", cx.show(out)),
            &s,
        )
        .inputs(inputs)
        .outputs(vec![cx.target(out)]),
        None => printed(
            Category::Archive,
            format!("pack {tree} into an archive"),
            &s,
        )
        .inputs(inputs),
    })
}

// ------------------------------------------------------------------ plumbing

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
    if matches!(cx.args, [w] if matches!(w.text.as_str(), "-h" | "--help")) {
        return Some(help_for("bundle"));
    }
    let action = cx.args.first()?.text.as_str();
    let rest = &cx.args[1..];
    let s = format!("git bundle {action}");
    match action {
        "create" => {
            let (a, after) = git_args!(rest, "bundle", &[tables::BUNDLE_CREATE], EXACT_GIT);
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
            let table: &[opts::Table] = match action {
                "verify" => &[tables::BUNDLE_VERIFY],
                "unbundle" => &[tables::BUNDLE_UNBUNDLE],
                _ => &[],
            };
            let (a, after) = git_args!(rest, "bundle", table, PARSE_OPT);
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
    let (a, after) = git_args!(cx.args, "merge-tree", &[tables::MERGE_TREE], PARSE_OPT);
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
    let (a, after) = git_args!(cx.args, "hash-object", &[tables::HASH_OBJECT], PARSE_OPT);
    let files = all_operands(&a, after);
    let (what, inputs) = if a.on(&["--stdin-paths"], "--no-stdin-paths") {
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
        if a.on(&["--stdin"], "--no-stdin") {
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
    let (a, after) = git_args!(cx.args, "write-tree", &[tables::WRITE_TREE], PARSE_OPT);
    if !all_operands(&a, after).is_empty() {
        return None;
    }
    let what = match a.value(&["--prefix", "--no-prefix"]) {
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
    let (a, after) = git_args!(cx.args, "commit-tree", &[tables::COMMIT_TREE], PARSE_OPT);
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
    let (a, after) = git_args!(cx.args, "update-index", &[tables::UPDATE_INDEX], PARSE_OPT);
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
            .has(&["--refresh", "--really-refresh", "--again"])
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
    if a.on(&["--force-remove"], "--no-force-remove") {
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
    let (a, after) = git_args!(cx.args, "update-ref", &[tables::UPDATE_REF], PARSE_OPT);
    let ops = all_operands(&a, after);
    let s = short("update-ref");
    Some(if a.on(&["--stdin"], "--no-stdin") {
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
    let (a, after) = git_args!(cx.args, "read-tree", &[tables::READ_TREE], PARSE_OPT);
    let trees = all_operands(&a, after);
    let s = short("read-tree");
    if a.on(&["--empty"], "--no-empty") {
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
    if a.on(&["--dry-run"], "--no-dry-run") {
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
    if matches!(cx.args, [w] if matches!(w.text.as_str(), "-h" | "--help")) {
        return Some(help_for("sparse-checkout"));
    }
    let action = cx.args.first()?.text.as_str();
    let s = format!("git sparse-checkout {action}");
    let table: &[opts::Table] = match action {
        "set" => &[tables::SPARSE_SET],
        "add" => &[tables::SPARSE_ADD],
        "init" | "reapply" => &[tables::SPARSE_INIT],
        "list" | "disable" => &[],
        _ => return None,
    };
    let (a, after) = git_args!(&cx.args[1..], "sparse-checkout", table, PARSE_OPT);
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
    let (a, after) = git_args!(cx.args, "show-ref", &[tables::SHOW_REF], PARSE_OPT);
    // `--hash` and `--abbrev` take a digit count only as `=N`.
    for (f, v) in &a.flags {
        if matches!(f.as_str(), "--hash" | "--abbrev")
            && let Some(v) = v
            && v.text.parse::<u8>().is_err()
        {
            return None;
        }
    }
    let refs = all_operands(&a, after);
    let s = short("show-ref");
    let names = || texts(&refs);
    let exists = a.on(&["--exists"], "--no-exists");
    let verify = a.on(&["--verify"], "--no-verify");
    if exists || verify && a.on(&["--quiet"], "--no-quiet") {
        if refs.is_empty() || exists && refs.len() != 1 {
            return None;
        }
        let verb = if refs.len() == 1 { "exists" } else { "exist" };
        return Some(op(
            Category::Other,
            &format!("check that {} {verb}", names()),
            &s,
        ));
    }
    if verify {
        return (!refs.is_empty())
            .then(|| printed(Category::Read, format!("show {}", names()), &s));
    }
    let branches = a.on(&["--branches"], "--no-branches") || a.on(&["--heads"], "--no-heads");
    let tags = a.on(&["--tags"], "--no-tags");
    let what = match (branches, tags) {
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
    let (a, after) = git_args!(cx.args, "fsck", &[tables::FSCK], PARSE_OPT);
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
