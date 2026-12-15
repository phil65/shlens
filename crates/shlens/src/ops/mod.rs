//! The operation registry: what a known command does, in plain terms.

mod browser;
mod dev;
mod docker;
mod files;
mod gh;
mod git;
mod media;
pub(crate) mod misc;
mod modern;
pub(crate) mod remote;
mod rsync;
mod search;
mod system;
mod text;
mod tools;
mod xan;

use crate::ir::{Category, Command, Details, Matching, Operation, Target, Word};
use crate::parse::base_name;
use crate::path;

/// Where a command's input comes from and where its output goes.
#[derive(Debug, Clone, Default)]
pub(crate) struct Io {
    pub stdin: Stdin,
    /// stdout feeds the next pipeline stage (or a substitution).
    pub piped_out: bool,
    /// stdout redirected to a file (`> f`: false, `>> f`: true).
    pub stdout_to: Option<(Word, bool)>,
    /// stderr redirected to a file of its own (`2> f`, `2>> f`).
    pub stderr_to: Option<Word>,
    /// Run by `xargs` without `-I`: the inputs become extra arguments.
    pub args_from_stdin: bool,
    /// A word that stands for each input (`{}` in `find -exec`, `xargs -I R`) and how to
    /// call it.
    pub placeholder: Option<(String, &'static str)>,
    /// What the input paths (or the placeholder) stand for, when a `find` produces them
    /// (`find … | xargs rm`, `find … -exec rm {} +`): the matching entries it finds.
    pub found: Option<Vec<Target>>,
    /// The directory the whole command starts in, if known.
    pub base_cwd: Option<String>,
    /// Where the shell is when it runs the command: its redirects are opened there, also
    /// when a wrapper runs the command elsewhere (`env -C DIR cmd > out`).
    pub shell_cwd: Option<String>,
    /// The commands that call a function of the flow, by id.
    pub calls: std::rc::Rc<std::collections::HashMap<usize, crate::parse::Call>>,
}

#[derive(Debug, Clone, Default)]
pub(crate) enum Stdin {
    #[default]
    Terminal,
    /// The previous pipeline stage.
    Pipe,
    /// `< file`
    File(Word),
    /// A heredoc or herestring.
    Text(Word),
}

/// What a `find` command lists on stdout (for `| xargs …`); `None` for other commands
/// and for a `find` whose output is not a list of paths.
pub(crate) fn find_listed(cmd: &Command, io: &Io) -> Option<Vec<Target>> {
    with_find(cmd, io, files::find_listed).flatten()
}

/// What `{}` stands for in `find … -exec`.
pub(crate) fn find_each(cmd: &Command, io: &Io) -> Option<Vec<Target>> {
    with_find(cmd, io, files::find_each)
}

fn with_find<T>(cmd: &Command, io: &Io, f: impl FnOnce(&Cx) -> T) -> Option<T> {
    let name = base_name(&cmd.argv.first()?.text);
    (name == "find").then(|| {
        f(&Cx {
            cmd,
            io,
            name,
            args: &cmd.argv[1..],
        })
    })
}

pub(crate) fn describe(cmd: &Command, io: &Io) -> Option<Operation> {
    let Some(first) = cmd.argv.first() else {
        if cmd.env.is_empty() {
            return Some(op(Category::Other, "redirect only", "redirect"));
        }
        let names: Vec<&str> = cmd.env.iter().map(|a| a.name.as_str()).collect();
        let phrase = format!(
            "set {}",
            list(names.iter().map(|n| n.to_string()).collect())
        );
        return Some(op(Category::Navigate, &phrase, &phrase));
    };
    let name = program_name(cmd, &first.text);
    let cx = Cx {
        cmd,
        io,
        name,
        args: &cmd.argv[1..],
    };
    if let Some(o) = dev::describe(&cx) {
        return Some(o);
    }
    text::describe(&cx)
        .or_else(|| search::describe(&cx))
        .or_else(|| files::describe(&cx))
        .or_else(|| system::describe(&cx))
        .or_else(|| docker::describe(&cx))
        .or_else(|| media::describe(&cx))
        .or_else(|| browser::describe(&cx))
        .or_else(|| tools::describe(&cx))
        .or_else(|| misc::describe(&cx))
        .or_else(|| remote::describe(&cx))
        .or_else(|| rsync::describe(&cx))
        .or_else(|| git::describe(&cx))
        .or_else(|| gh::describe(&cx))
        .or_else(|| xan::describe(&cx))
        .or_else(|| modern::describe(&cx))
}

/// A command shlens has no description for, when its redirects name files: what it reads
/// and writes is known even if what it does is not. `None` without such a redirect.
pub(crate) fn unknown(cmd: &Command, io: &Io) -> Option<Operation> {
    let first = cmd.argv.first()?;
    let file = |w: &Word| !is_device(w);
    let input = match &io.stdin {
        Stdin::File(f) if file(f) => Some(f),
        _ => None,
    };
    let writes = io.stdout_to.as_ref().is_some_and(|(w, _)| file(w))
        || io.stderr_to.as_ref().is_some_and(file);
    if input.is_none() && !writes {
        return None;
    }
    let argv: Vec<&str> = cmd.argv.iter().map(|w| w.text.as_str()).collect();
    let cx = Cx {
        cmd,
        io,
        name: base_name(&first.text),
        args: &cmd.argv[1..],
    };
    let mut phrase = unknown_phrase(&argv);
    let mut o = op(Category::Other, "", &unknown_short(&argv));
    if let Some(f) = input {
        phrase.push_str(&format!(", input from {}", file_name(f)));
        o.inputs.push(cx.redirect_target(f));
    }
    o.phrase = phrase;
    Some(o)
}

/// What a wrapper changes about its command: "as root", "for at most 30 seconds".
pub(crate) fn wrapper_note(name: &str, args: &[Word]) -> Option<String> {
    let has = |flags: &[&str]| args.iter().any(|w| flags.contains(&w.text.as_str()));
    Some(match name {
        "sudo" | "doas" => {
            let user = crate::parse::value_of(name, args, &["-u", "--user"]);
            format!("as {}", user.as_deref().unwrap_or("root"))
        }
        "timeout" => {
            // The duration is the operand; `-k 5` and `-s KILL` have values of their own.
            let mut it = args.iter();
            let mut limit = None;
            while let Some(w) = it.next() {
                match w.text.as_str() {
                    "-s" | "-k" | "--signal" | "--kill-after" => {
                        it.next();
                    }
                    t if t.starts_with('-') => {}
                    t => {
                        limit = Some(t);
                        break;
                    }
                }
            }
            format!("for at most {}", misc::duration(limit?))
        }
        "nohup" => "keeps running when the shell exits".into(),
        "time" => "timed".into(),
        "nice" => "with lower priority".into(),
        "exec" => "in place of the shell".into(),
        "env" if has(&["-i", "--ignore-environment", "-"]) => "with an empty environment".into(),
        "env" => format!(
            "in {}",
            crate::parse::value_of(name, args, &["-C", "--chdir"]).filter(|d| !d.is_empty())?
        ),
        _ => return None,
    })
}

/// A phrase with the notes of the command's wrappers: "delete x, as root".
pub(crate) fn with_notes(phrase: String, wrappers: &[crate::ir::Wrapper]) -> String {
    wrappers
        .iter()
        .filter_map(|w| w.note.as_deref())
        .fold(phrase, |p, note| format!("{p}, {note}"))
}

/// "run `git push`": the phrase of a command without a description.
pub(crate) fn unknown_phrase(argv: &[&str]) -> String {
    format!("run `{}`", trunc(&argv.join(" "), 60))
}

/// The name and, if it reads like one, the subcommand: "git push", "make".
pub(crate) fn unknown_short(argv: &[&str]) -> String {
    match argv {
        [name, sub, ..] if !sub.starts_with('-') && !sub.contains(['/', '.', '$']) => {
            format!("{name} {sub}")
        }
        [name, ..] => (*name).to_string(),
        [] => String::new(),
    }
}

/// The name a command is known by: `tsc` for `./node_modules/.bin/tsc`, and behind a
/// runner without the version (`oxlint@latest`, `pyright@1.1`).
fn program_name<'a>(cmd: &Command, text: &'a str) -> &'a str {
    let name = base_name(text);
    if !cmd
        .wrappers
        .iter()
        .any(|w| crate::runner::is_runner(&w.name))
    {
        return name;
    }
    match name.char_indices().find(|&(i, c)| c == '@' && i > 0) {
        Some((i, _)) => name.get(..i).unwrap_or(name),
        None => name,
    }
}

/// The file of a redirect as shown in a phrase (one line, also when the name is not).
pub(crate) fn file_name(w: &Word) -> String {
    trunc(&w.text, 80)
}

/// `/dev/null`, `/dev/stderr`, `/dev/tty`, …: a redirect there writes no file.
pub(crate) fn is_device(w: &Word) -> bool {
    matches!(
        w.text.as_str(),
        "/dev/null" | "/dev/stdout" | "/dev/stderr" | "/dev/stdin" | "/dev/tty"
    ) || w.text.starts_with("/dev/fd/")
}

/// Text tools whose file operands may be `-` for the standard input (checked with each
/// tool: hexdump, rev, column, more and strings open a file of that name).
const DASH_IS_STDIN: &[&str] = &[
    "cat",
    "head",
    "tail",
    "tac",
    "nl",
    "od",
    "xxd",
    "zcat",
    "less",
    "sort",
    "uniq",
    "cut",
    "fold",
    "wc",
    "base64",
    "md5sum",
    "sha1sum",
    "sha256sum",
    "sha512sum",
    "cksum",
    "expand",
    "unexpand",
    "fmt",
    "shuf",
    "bat",
    "batcat",
];

/// The same, after a first operand that is the pattern (their handler, `search.rs`, finds
/// the files).
const FILES_AFTER_SCRIPT: &[&str] = &["grep", "egrep", "fgrep", "rg"];

/// The same; they find their files themselves and call [`dash_files`].
const DASH_BY_HANDLER: &[&str] = &["sed", "gsed", "awk", "gawk", "mawk", "nawk"];

/// `-` among the files (the operands from `from` on) is the standard input. On its own
/// it goes, as if no file was named; next to other files it stays and stands for the
/// input ([`Cx::inputs`], [`Cx::files_phrase`]).
pub(crate) fn dash_files(operands: &mut Vec<&Word>, from: usize) {
    if operands.iter().skip(from).all(|w| is_dash(w)) {
        operands.truncate(from);
    }
}

fn is_dash(w: &Word) -> bool {
    w.text == "-" && !w.dynamic
}

/// What is inside a `<(…)` or `>(…)` word. A quoted name that looks like one is not
/// dynamic: it is a file.
fn process_substitution(w: &Word) -> Option<&str> {
    if !w.dynamic {
        return None;
    }
    w.text
        .strip_prefix("<(")
        .or_else(|| w.text.strip_prefix(">("))
}

/// What a handler sees.
pub(crate) struct Cx<'a> {
    pub cmd: &'a Command,
    pub io: &'a Io,
    pub name: &'a str,
    pub args: &'a [Word],
}

impl Cx<'_> {
    fn cwd(&self) -> Option<&str> {
        self.cmd.cwd.as_deref()
    }

    fn parse(&self, value_flags: &[&str]) -> Args<'_> {
        let mut a = Args::parse(self.args, value_flags);
        if DASH_IS_STDIN.contains(&self.name) {
            dash_files(&mut a.operands, 0);
        }
        a
    }

    /// Whether `w` among the files of this command stands for the standard input.
    fn dash_input(&self, w: &Word) -> bool {
        is_dash(w)
            && (DASH_IS_STDIN.contains(&self.name)
                || FILES_AFTER_SCRIPT.contains(&self.name)
                || DASH_BY_HANDLER.contains(&self.name))
    }

    /// The standard input as a target: the `< file`, else the stream.
    fn stdin_target(&self) -> Target {
        match &self.io.stdin {
            Stdin::File(w) => self.redirect_target(w),
            _ => Target::Stdin,
        }
    }

    /// A word as shown in a phrase (the placeholder becomes "each input").
    fn show(&self, w: &Word) -> String {
        if let Some((token, label)) = &self.io.placeholder
            && w.text.contains(token.as_str())
        {
            if w.text == *token {
                return (*label).to_string();
            }
            return w.text.replace(token.as_str(), &format!("<{label}>"));
        }
        if w.text == "." || w.text == "./" {
            return self.here();
        }
        if let Some(inner) = process_substitution(w) {
            return format!("the output of {}", q(inner.trim_end_matches(')')));
        }
        w.text.clone()
    }

    /// The working directory as shown in phrases: "the current folder" unless a `cd`
    /// changed it.
    fn here(&self) -> String {
        match self.cwd() {
            Some(c) if Some(c) != self.io.base_cwd.as_deref() => c.to_string(),
            _ => "the current folder".into(),
        }
    }

    /// The files a command works on, as a phrase. `None`: no operands (stdin).
    fn files_phrase(&self, operands: &[&Word]) -> Option<String> {
        if operands.is_empty() {
            if self.io.args_from_stdin {
                if let Stdin::File(f) = &self.io.stdin {
                    return Some(format!("each file listed in {}", f.text));
                }
                return Some("each listed file".into());
            }
            return None;
        }
        Some(list(
            operands
                .iter()
                .map(|w| {
                    if !self.dash_input(w) {
                        return self.show(w);
                    }
                    match &self.io.stdin {
                        Stdin::File(f) => f.text.clone(),
                        Stdin::Text(_) => "the given text".into(),
                        Stdin::Pipe | Stdin::Terminal => "the input".into(),
                    }
                })
                .collect(),
        ))
    }

    /// Files, or where stdin comes from; `None` when the input is the previous stage.
    fn source_phrase(&self, operands: &[&Word]) -> Option<String> {
        self.files_phrase(operands)
            .or_else(|| match &self.io.stdin {
                Stdin::Pipe => None,
                Stdin::File(w) => Some(w.text.clone()),
                Stdin::Text(_) => Some("the given text".into()),
                Stdin::Terminal => Some("stdin".into()),
            })
    }

    fn target(&self, w: &Word) -> Target {
        if let Some((token, _)) = &self.io.placeholder
            && w.text.contains(token.as_str())
        {
            return Target::Stdin;
        }
        if process_substitution(w).is_some() {
            return Target::Stdin;
        }
        Target::Path {
            path: w.text.clone(),
            resolved: path::join(self.cwd(), &w.text),
            glob: w.glob,
            dynamic: w.dynamic,
        }
    }

    /// The file of a redirect (`< in.txt`): opened where the shell is.
    fn redirect_target(&self, w: &Word) -> Target {
        Target::Path {
            path: w.text.clone(),
            resolved: path::join(self.io.shell_cwd.as_deref(), &w.text),
            glob: w.glob,
            dynamic: w.dynamic,
        }
    }

    fn targets(&self, operands: &[&Word]) -> Vec<Target> {
        operands.iter().map(|w| self.target(w)).collect()
    }

    /// What a delete command removes: the operands, with a glob in the last segment as
    /// the matching entries of its folder (`build/*.log`), and the paths a `find` lists
    /// (`find … | xargs rm`, `-exec rm {} +`) as what it found.
    fn deleted_targets(&self, operands: &[&Word]) -> Vec<Target> {
        if operands.is_empty() && self.io.args_from_stdin {
            return self.io.found.clone().unwrap_or_else(|| vec![Target::Stdin]);
        }
        operands
            .iter()
            .flat_map(|w| match (&self.io.placeholder, &self.io.found) {
                (Some((token, _)), Some(found)) if w.text == *token => found.clone(),
                _ => vec![self.glob_target(w)],
            })
            .collect()
    }

    /// A path whose last segment is a glob (`build/*.log`, `*.o`) as the matching entries
    /// of its folder; other words as [`Cx::target`].
    fn glob_target(&self, w: &Word) -> Target {
        let t = self.target(w);
        let Target::Path {
            glob: true,
            dynamic,
            ..
        } = &t
        else {
            return t;
        };
        let has_glob = |s: &str| s.contains(['*', '?', '[']);
        let (dir, name) = match w.text.rsplit_once('/') {
            Some(("", name)) => ("/", name),
            Some((dir, name)) => (dir, name),
            None => (".", w.text.as_str()),
        };
        if !has_glob(name) || has_glob(dir) {
            return t;
        }
        Target::Matching(Matching {
            path: dir.to_string(),
            resolved: path::join(self.cwd(), dir),
            dynamic: *dynamic,
            patterns: vec![name.to_string()],
            file_type: None,
            recursive: false,
            conditions: Vec::new(),
        })
    }

    /// Input targets: the operands, else stdin (or the `< file`).
    fn inputs(&self, operands: &[&Word]) -> Vec<Target> {
        if operands.is_empty() {
            return vec![self.stdin_target()];
        }
        operands
            .iter()
            .map(|w| {
                if self.dash_input(w) {
                    self.stdin_target()
                } else {
                    self.target(w)
                }
            })
            .collect()
    }

    fn in_pipe(&self) -> bool {
        matches!(self.io.stdin, Stdin::Pipe)
    }
}

/// Parsed options and operands of one command.
pub(crate) struct Args<'a> {
    pub flags: Vec<(String, Option<Word>)>,
    pub operands: Vec<&'a Word>,
}

impl<'a> Args<'a> {
    /// GNU-style parsing: `-abc` clusters, `-n5` / `-n 5`, `--long=v` / `--long v`, `--`.
    /// `value_flags` lists the options that take a value (short `-n` and long `--lines`).
    pub fn parse(words: &'a [Word], value_flags: &[&str]) -> Self {
        Self::parse_optional(words, value_flags, &[])
    }

    /// Like [`Args::parse`]; the options in `optional` take a value only when one is
    /// attached (`--cov=src`) or the next word is no option (`--cov src`, but `--cov -x`).
    pub fn parse_optional(words: &'a [Word], value_flags: &[&str], optional: &[&str]) -> Self {
        let takes_next = |i: usize| words.get(i).is_some_and(|w| !w.text.starts_with('-'));
        let mut flags = Vec::new();
        let mut operands = Vec::new();
        let mut i = 0;
        let mut only_operands = false;
        while i < words.len() {
            let w = &words[i];
            let t = w.text.as_str();
            i += 1;
            if only_operands || t == "-" || !t.starts_with('-') {
                operands.push(w);
                continue;
            }
            if t == "--" {
                only_operands = true;
                continue;
            }
            if let Some(long) = t.strip_prefix("--") {
                if let Some((k, v)) = long.split_once('=') {
                    flags.push((format!("--{k}"), Some(sub_word(w, v))));
                } else if value_flags.contains(&t) || (optional.contains(&t) && takes_next(i)) {
                    flags.push((t.to_string(), words.get(i).cloned()));
                    i += 1;
                } else {
                    flags.push((t.to_string(), None));
                }
                continue;
            }
            // Short cluster.
            let chars: Vec<char> = t[1..].chars().collect();
            if chars.first().is_some_and(|c| c.is_ascii_digit()) {
                // `head -20`
                flags.push(("-#".into(), Some(sub_word(w, &t[1..]))));
                continue;
            }
            let mut j = 0;
            while j < chars.len() {
                let f = format!("-{}", chars[j]);
                let optional_value = optional.contains(&f.as_str());
                if value_flags.contains(&f.as_str()) || optional_value {
                    let rest: String = chars[j + 1..].iter().collect();
                    if !rest.is_empty() {
                        flags.push((f, Some(sub_word(w, &rest))));
                    } else if !optional_value || takes_next(i) {
                        flags.push((f, words.get(i).cloned()));
                        i += 1;
                    } else {
                        flags.push((f, None));
                    }
                    break;
                }
                flags.push((f, None));
                j += 1;
            }
        }
        Self { flags, operands }
    }

    pub fn has(&self, names: &[&str]) -> bool {
        self.flags.iter().any(|(f, _)| names.contains(&f.as_str()))
    }

    /// A switch that `off` (`--no-dry-run`) turns off again: the last one given counts.
    pub fn on(&self, names: &[&str], off: &str) -> bool {
        self.flags
            .iter()
            .rev()
            .find(|(f, _)| f == off || names.contains(&f.as_str()))
            .is_some_and(|(f, _)| f != off)
    }

    /// The last value given for one of `names`.
    pub fn value(&self, names: &[&str]) -> Option<&Word> {
        self.flags
            .iter()
            .rev()
            .find(|(f, _)| names.contains(&f.as_str()))
            .and_then(|(_, v)| v.as_ref())
    }

    pub fn values(&self, names: &[&str]) -> Vec<&Word> {
        self.flags
            .iter()
            .filter(|(f, _)| names.contains(&f.as_str()))
            .filter_map(|(_, v)| v.as_ref())
            .collect()
    }
}

/// A word made from part of another (an option value attached to its flag).
fn sub_word(w: &Word, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: w.dynamic,
        glob: w.glob,
        span: w.span,
    }
}

// ------------------------------------------------------------------ phrase helpers

pub(crate) fn op(category: Category, phrase: &str, short: &str) -> Operation {
    Operation {
        category,
        phrase: phrase.to_string(),
        short: short.to_string(),
        inputs: Vec::new(),
        outputs: Vec::new(),
        details: None,
    }
}

pub(crate) trait OpExt {
    fn inputs(self, t: Vec<Target>) -> Self;
    fn outputs(self, t: Vec<Target>) -> Self;
    fn details(self, d: Details) -> Self;
}

impl OpExt for Operation {
    fn inputs(mut self, t: Vec<Target>) -> Self {
        self.inputs = t;
        self
    }
    fn outputs(mut self, t: Vec<Target>) -> Self {
        self.outputs = t;
        self
    }
    fn details(mut self, d: Details) -> Self {
        self.details = Some(d);
        self
    }
}

/// `a`, `a and b`, `a, b and c`, `a, b and 3 more`.
pub(crate) fn list(items: Vec<String>) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        3 => format!("{}, {} and {}", items[0], items[1], items[2]),
        n => format!("{}, {} and {} more", items[0], items[1], n - 2),
    }
}

/// A value in backticks, shortened.
pub fn q(s: &str) -> String {
    format!("`{}`", trunc(s, 48))
}

pub fn trunc(s: &str, max: usize) -> String {
    let one_line = s.trim();
    let first = one_line.lines().next().unwrap_or("");
    let multi = one_line.lines().nth(1).is_some();
    if first.chars().count() > max {
        let cut: String = first.chars().take(max - 1).collect();
        format!("{cut}…")
    } else if multi {
        format!("{first} …")
    } else {
        first.to_string()
    }
}

/// " in X" / " of X" etc. when there is a source.
pub(crate) fn suffix(prep: &str, source: Option<String>) -> String {
    match source {
        Some(s) if prep.is_empty() => format!(" {s}"),
        Some(s) => format!(" {prep} {s}"),
        None => String::new(),
    }
}

pub(crate) fn line_count(s: &str) -> usize {
    s.trim_end_matches('\n').lines().count().max(1)
}

pub(crate) fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}
