//! The operation registry: what a known command does, in plain terms.

/// The arguments of the command of `$cx` read with an option table ([`Cx::strict`], or
/// [`Cx::strict_words`] over `$words`); returns `None` from the handler when they don't
/// fit the table, and the help or version operation when they ask for it.
macro_rules! args {
    ($cx:expr, $table:expr, $syntax:expr) => {
        args!($cx, $cx.args, $table, $syntax)
    };
    ($cx:expr, $words:expr, $table:expr, $syntax:expr) => {{
        let a = $cx.strict_words($words, $table, $syntax)?;
        if let Some(o) = a.special($cx.name) {
            return Some(o);
        }
        a
    }};
}

mod browser;
mod dev;
mod docker;
pub(crate) mod files;
mod gh;
mod git;
mod loads;
mod media;
pub(crate) mod misc;
pub(crate) mod modern;
pub(crate) mod remote;
mod rsync;
mod search;
mod system;
pub(crate) mod text;
mod tools;
mod xan;

use crate::ir::{Category, Command, Details, Matching, Operation, Target, Word};
use crate::parse::base_name;
use crate::path;
use crate::program;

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
    /// When `xargs` reads its appended arguments from a file (`-a FILE` or `< FILE`),
    /// that file's name as shown, keeping [`Self::stdin`] for the command's own stdin.
    pub args_from_file: Option<Word>,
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
    /// Commands whose words could not be read reliably (syntax error or unknown `~`), by id.
    pub unread: std::rc::Rc<std::collections::HashSet<usize>>,
    /// The variables the flow exported before each command (by id), when there are any.
    pub environs:
        std::rc::Rc<std::collections::HashMap<usize, std::rc::Rc<crate::environ::Environ>>>,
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
    // `fd -x` / `-X`, when its commands are steps of their own.
    if let Some(first) = cmd.argv.first()
        && matches!(base_name(&first.text), "fd" | "fdfind")
        && program::usual_place(&first.text)
        && cmd.inner.is_some()
    {
        return Some(modern::fd_each(&Cx {
            cmd,
            io,
            name: base_name(&first.text),
            args: &cmd.argv[1..],
        }));
    }
    with_find(cmd, io, files::find_each).flatten()
}

fn with_find<T>(cmd: &Command, io: &Io, f: impl FnOnce(&Cx) -> T) -> Option<T> {
    let first = &cmd.argv.first()?.text;
    let name = base_name(first);
    program::runs(first, "find").then(|| {
        f(&Cx {
            cmd,
            io,
            name,
            args: &cmd.argv[1..],
        })
    })
}

pub(crate) fn describe(cmd: &Command, io: &Io) -> Option<Operation> {
    if cmd.argv.is_empty() {
        if cmd.env.is_empty() {
            // The header of a loop or `case` (`for f in $(ls)`): its `$(…)` run first.
            if cmd.redirects.is_empty() && !cmd.substitutions.is_empty() {
                return Some(op(Category::Other, "read the output of commands", ""));
            }
            // `$(<f)`, `< f`.
            if let Stdin::File(f) = &io.stdin
                && !is_device(f)
                && io.stdout_to.is_none()
            {
                let cx = Cx {
                    cmd,
                    io,
                    name: "",
                    args: &[],
                };
                let phrase = format!("read {}", file_name(f));
                return Some(
                    op(Category::Read, &phrase, &phrase)
                        .inputs(vec![cx.redirect_target(f)])
                        .outputs(vec![Target::Stdout]),
                );
            }
            return Some(op(Category::Other, "redirect only", "redirect"));
        }
        let phrase = format!("set {}", list(variables(cmd, io)));
        return Some(op(Category::Navigate, &phrase, &phrase));
    }
    // The program that runs, not the last part of its path alone.
    let program = program::identify(cmd)?;
    let cx = Cx {
        cmd,
        io,
        name: program.name,
        args: &cmd.argv[1..],
    };
    let described = with_code(&cx, by_handler(&cx)?, program.doubt)?;
    if io.args_from_stdin && !has_added_words(&cx, &described) {
        return with_known_files(&cx, described);
    }
    Some(described)
}

/// The names of assignments for a phrase: the ones that make a later command run something
/// first, with their value.
pub(crate) fn variables(cmd: &Command, io: &Io) -> Vec<String> {
    let after = io.environs.get(&cmd.id);
    let mut names: Vec<(bool, String)> = cmd
        .env
        .iter()
        .map(|a| match crate::environ::assigned(a, after) {
            Some(shown) => (false, shown),
            None => (true, a.name.clone()),
        })
        .collect();
    names.sort_by_key(|(plain, _)| *plain);
    names.into_iter().map(|(_, n)| n).collect()
}

/// `o` with the code its variables, its runner or its toolchain make the command run.
/// `None` when that makes it another program than the one described (`doubt`, an unusual
/// `PATH`): what such a command does is not known, only, when it runs code anyway, that.
fn with_code(cx: &Cx, mut o: Operation, doubt: Option<String>) -> Option<Operation> {
    use crate::environ::Effect;
    // Categories that promise no harm, for a command that runs code besides.
    const QUIET: &[Category] = &[
        Category::Read,
        Category::Search,
        Category::Find,
        Category::Transform,
        Category::Query,
        Category::Compare,
        Category::Print,
        Category::Navigate,
    ];
    let cmd = cx.cmd;
    let harmless =
        |c: Category| QUIET.contains(&c) || matches!(c, Category::Other | Category::Fetch);
    let mut other = doubt.is_some();
    let mut notes: Vec<String> = doubt.into_iter().collect();
    let mut runs = false;
    if let Some(folder) = toolchain_folder(cx) {
        other = true;
        notes.push(format!(", with the toolchain in {}", q(&folder)));
    }
    let terminal = !cx.io.piped_out && cx.io.stdout_to.is_none();
    for effect in crate::environ::effects(cmd, cx.io.environs.get(&cmd.id), terminal) {
        let (Effect::Other(note) | Effect::Runs(note)) = &effect;
        match effect {
            Effect::Other(_) => other = true,
            // Where the code comes from that runs anyway.
            Effect::Runs(_)
                if o.category == Category::RunCode && note.starts_with("with PYTHONPATH") =>
            {
                continue;
            }
            Effect::Runs(_) => runs = true,
        }
        notes.push(format!(", {note}"));
    }
    for code in loads::loaded(cx) {
        if code.config && o.category == Category::RunCode {
            continue;
        }
        other |= code.other;
        // `npm install` runs scripts anyway.
        if harmless(o.category) && o.category != Category::Fetch {
            o.category = Category::RunCode;
        }
        notes.push(code.note);
    }
    if other && (o.category != Category::RunCode || cmd.inner.is_some()) {
        return None;
    }
    for source in cmd
        .wrappers
        .iter()
        .filter_map(|w| crate::runner::source(&w.name, &w.args))
    {
        // The note of the runner names them.
        runs |= source.runs;
        if source.extra && QUIET.contains(&o.category) {
            o.category = Category::RunCode;
        }
    }
    if runs && harmless(o.category) {
        o.category = Category::RunCode;
    }
    let colon = o.phrase.ends_with(':');
    if colon && !notes.is_empty() {
        o.phrase.pop();
    }
    let some = !notes.is_empty();
    notes.iter().for_each(|n| o.phrase.push_str(n));
    if colon && some {
        o.phrase.push(':');
    }
    Some(fetched(cx, o))
}

/// Tools that download an input given as an address.
const FETCHES: &[&str] = &[
    "deno", "convert", "dprint", "magick", "identify", "montage", "mogrify", "ffmpeg", "ffprobe",
    "qsv", "taplo",
];

/// `identify https://host/a.png`: a request to that host, whatever is done with the answer.
fn fetched(cx: &Cx, mut o: Operation) -> Operation {
    // `deno lint URL` asks for nothing.
    if !FETCHES.contains(&cx.name) || cx.name == "deno" && o.phrase.starts_with("lint") {
        return o;
    }
    let urls = o.inputs.iter().filter_map(|t| match t {
        Target::Url { url } => Some(url.clone()),
        _ => None,
    });
    let urls: Vec<String> = urls.collect();
    if urls.is_empty() {
        return o;
    }
    // A configuration or schema: its address is not in the phrase.
    let hidden: Vec<String> = urls
        .iter()
        .filter(|u| !o.phrase.contains(u.as_str()))
        .cloned()
        .collect();
    let quiet = matches!(
        o.category,
        Category::Read
            | Category::Query
            | Category::Print
            | Category::Transform
            | Category::Other
            | Category::Search
            | Category::Find
            | Category::Compare
    );
    if quiet {
        o.category = Category::Fetch;
    }
    if !hidden.is_empty() {
        o.phrase.push_str(&format!(", fetching {}", list(hidden)));
    } else if quiet && !o.phrase.contains("fetch") && !o.phrase.contains("download") {
        o.phrase = format!("fetch and {}", o.phrase);
    }
    o
}

/// The folder of `cargo +FOLDER …`, `rustup run FOLDER …`.
fn toolchain_folder(cx: &Cx) -> Option<String> {
    let rust = matches!(
        cx.name,
        "cargo" | "rustc" | "rustfmt" | "rustdoc" | "rustup" | "clippy-driver"
    ) || cx.name.starts_with("cargo-");
    let own = cx
        .args
        .first()
        .and_then(|w| w.text.strip_prefix('+'))
        .filter(|_| rust);
    let run = cx
        .cmd
        .wrappers
        .iter()
        .filter(|w| w.name == "rustup")
        .flat_map(|w| w.args.iter().rfind(|a| a.text != "--"))
        .map(|w| w.text.as_str());
    own.into_iter()
        .chain(run)
        .find(|t| program::toolchain_folder(t))
        .map(str::to_string)
}

/// The tools whose subcommands do something else with more words: `git checkout` with a
/// file, `npm run` with a script, `bash` with one.
const MORE_WORDS_CHANGE: &[&str] = &[
    "git",
    "gh",
    "docker",
    "podman",
    "docker-compose",
    "npm",
    "pnpm",
    "yarn",
    "bun",
    "deno",
    "pip",
    "pip3",
    "uv",
    "cargo",
    "curl",
    "wget",
    "tar",
    "bash",
    "sh",
    "zsh",
    "dash",
    "python",
    "python3",
    "node",
    "perl",
    "ruby",
];

/// The ones that run a script with the words after it.
const INTERPRETERS: &[&str] = &[
    "bash", "sh", "zsh", "dash", "python", "python3", "node", "perl", "ruby",
];

/// Whether the description counts with the words `xargs` adds: it mentions them, or they
/// go to code it has (`sh -c '…' _`, `python x.py`).
fn has_added_words(cx: &Cx, o: &Operation) -> bool {
    !MORE_WORDS_CHANGE.contains(&cx.name)
        || o.phrase.contains("each listed")
        || o.phrase.contains("each file listed")
        || cx.cmd.inner.is_some()
        || cx.cmd.embedded.is_some()
        || o.category == Category::RunCode
            && INTERPRETERS.contains(&cx.name)
            && cx.args.iter().any(|w| !w.text.starts_with('-'))
}

/// The command left unknown, but with the files an archiver or a download names itself
/// (`xargs tar czf a.tgz`, `xargs curl -o out`): it writes them whatever the words are.
fn with_known_files(cx: &Cx, o: Operation) -> Option<Operation> {
    // Not a name that the URL gives (`curl -O`).
    let path = |t: &Target| match t {
        Target::Path { path, .. } => {
            path == "." || !path.is_empty() && cx.args.iter().any(|w| w.text.ends_with(path))
        }
        _ => false,
    };
    let known = o.category == Category::Archive || matches!(cx.name, "curl" | "wget" | "tar");
    if !known || !o.outputs.iter().any(path) {
        return None;
    }
    let argv: Vec<&str> = cx.cmd.argv.iter().map(|w| w.text.as_str()).collect();
    let files = |ts: Vec<Target>| ts.into_iter().filter(path).collect();
    Some(
        op(
            Category::Other,
            &unknown_phrase(&argv),
            &unknown_short(&argv),
        )
        .inputs(files(o.inputs))
        .outputs(files(o.outputs)),
    )
}

fn by_handler(cx: &Cx) -> Option<Operation> {
    if let Some(o) = dev::describe(cx) {
        return Some(o);
    }
    text::describe(cx)
        .or_else(|| search::describe(cx))
        .or_else(|| files::describe(cx))
        .or_else(|| system::describe(cx))
        .or_else(|| docker::describe(cx))
        .or_else(|| media::describe(cx))
        .or_else(|| browser::describe(cx))
        .or_else(|| tools::describe(cx))
        .or_else(|| misc::describe(cx))
        .or_else(|| remote::describe(cx))
        .or_else(|| rsync::describe(cx))
        .or_else(|| git::describe(cx))
        .or_else(|| gh::describe(cx))
        .or_else(|| xan::describe(cx))
        .or_else(|| modern::describe(cx))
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

/// Whether the shell may make several words of `w`: an unquoted glob or brace list
/// (`Word.glob || Word.braces`). A variable is one word, as everywhere in shlens.
pub(crate) fn may_split(w: &Word) -> bool {
    w.may_split()
}

/// Whether the shell may expand a brace list in `w` (`-e{a,b}`, `--include=*.{md,js}`).
/// An unquoted `*` alone in an option word only matches files named like the option.
pub(crate) fn may_expand_braces(w: &Word) -> bool {
    w.braces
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

/// `https://host/x`.
pub(crate) fn is_address(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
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

    /// `words` (the command's arguments, or words made from them) read with the tool's
    /// complete option `table` ([`strict`]); `None` when one is not in it. With
    /// `POSIXLY_CORRECT` set for the command GNU getopt stops at the first operand,
    /// uutils' clap does not: where the two readings differ the command stays unknown.
    fn strict_words<'w>(
        &self,
        words: &'w [Word],
        table: &'static str,
        syntax: Syntax,
    ) -> Option<Args<'w>> {
        let mut a = strict(words, table, syntax)?;
        let posix = self.cmd.env.iter().any(|v| v.name == "POSIXLY_CORRECT");
        if posix && syntax.permute {
            let p = strict(
                words,
                table,
                Syntax {
                    permute: false,
                    ..syntax
                },
            )?;
            let same = p.operands.len() == a.operands.len()
                && p.operands
                    .iter()
                    .zip(&a.operands)
                    .all(|(x, y)| std::ptr::eq(*x, *y));
            if !same {
                return None;
            }
        }
        if DASH_IS_STDIN.contains(&self.name) && !self.io.args_from_stdin {
            dash_files(&mut a.operands, 0);
        }
        Some(a)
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

    /// Whether the word holds the placeholder of `xargs -I` / `find -exec`: it stands
    /// for another file on every run.
    fn holds_placeholder(&self, w: &Word) -> bool {
        self.io
            .placeholder
            .as_ref()
            .is_some_and(|(token, _)| w.text.contains(token.as_str()))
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
        // The words `xargs` adds come last.
        let added = self
            .io
            .args_from_stdin
            .then(|| match &self.io.args_from_file {
                Some(f) => format!("each file listed in {}", f.text),
                None => "each listed file".to_string(),
            });
        if operands.is_empty() {
            return added;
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
                .chain(added)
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
        // No local file is meant by that.
        if is_address(&w.text) {
            return Target::Url {
                url: w.text.clone(),
            };
        }
        Target::Path {
            path: w.text.clone(),
            resolved: path::join(self.cwd(), &w.text),
            glob: w.may_split(),
            dynamic: w.dynamic,
        }
    }

    /// The file of a redirect (`< in.txt`): opened where the shell is.
    fn redirect_target(&self, w: &Word) -> Target {
        Target::Path {
            path: w.text.clone(),
            resolved: path::join(self.io.shell_cwd.as_deref(), &w.text),
            glob: w.may_split(),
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
        let added = if self.io.args_from_stdin {
            self.io.found.clone().unwrap_or_else(|| vec![Target::Stdin])
        } else {
            Vec::new()
        };
        operands
            .iter()
            .flat_map(|w| match (&self.io.placeholder, &self.io.found) {
                (Some((token, _)), Some(found)) if w.text == *token => found.clone(),
                _ => vec![self.glob_target(w)],
            })
            .chain(added)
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
        // A brace list (`build/{a,b}.log`) names several entries too.
        let has_glob = |s: &str| s.contains(['*', '?', '[', '{']);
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

    /// All entries inside a folder that is emptied before writing (`mkdocs build`,
    /// `tsdown`, `uv build --clear`).
    fn emptied(&self, dir: &Word) -> Target {
        let t = self.target(dir);
        let Target::Path {
            path,
            resolved,
            dynamic,
            ..
        } = t
        else {
            return t;
        };
        Target::Matching(Matching {
            path,
            resolved,
            dynamic,
            patterns: Vec::new(),
            file_type: None,
            recursive: true,
            conditions: Vec::new(),
        })
    }

    /// Input targets: the operands, else stdin (or the `< file`).
    fn inputs(&self, operands: &[&Word]) -> Vec<Target> {
        if operands.is_empty() {
            if self.io.args_from_stdin {
                return vec![Target::Stdin];
            }
            return vec![self.stdin_target()];
        }
        let added = self.io.args_from_stdin.then_some(Target::Stdin);
        operands
            .iter()
            .map(|w| {
                if self.dash_input(w) {
                    self.stdin_target()
                } else {
                    self.target(w)
                }
            })
            .chain(added)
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

impl Args<'_> {
    /// Whether one of `names` was given without an attached value, where the
    /// implementations of a tool read the next word differently (`mkdir --context X`:
    /// the context for uutils, a folder for GNU).
    pub fn detached(&self, names: &[&str]) -> bool {
        self.flags
            .iter()
            .any(|(f, v)| v.is_none() && names.contains(&f.as_str()))
    }

    /// The help or the version, when the first of them asks for it (the tools answer
    /// the first one they read and stop).
    pub fn special(&self, name: &str) -> Option<Operation> {
        self.flags.iter().find_map(|(f, _)| match f.as_str() {
            "--help" => Some(system::help_op(name)),
            "--version" => Some(system::version_op(name)),
            _ => None,
        })
    }
}

// ------------------------------------------------------------------ strict options

/// How a tool reads its options, for [`strict`].
#[derive(Clone, Copy)]
pub(crate) struct Syntax {
    /// A long option may be shortened to a prefix of one option's names only
    /// (getopt_long; clap's `infer_long_args`, which uutils turns on).
    pub abbreviate: bool,
    /// Options may follow operands (getopt_long and clap; not when `POSIXLY_CORRECT` is
    /// set for GNU getopt, see [`Cx::strict_words`]).
    pub permute: bool,
    /// A switch `--NAME` of the table may be turned off as `--no-NAME` (curl, wget):
    /// [`Args`] lists the name as given. (`--NAME` for a listed `--no-NAME` is not taken:
    /// wget's `--config` takes a file where `--no-config` is a switch. The tables list
    /// those that are switches.)
    pub negate: bool,
}

/// GNU getopt_long and uutils' clap: abbreviated long options, options after operands.
pub(crate) const GNU: Syntax = Syntax {
    abbreviate: true,
    permute: true,
    negate: false,
};

/// Exact long names only, options after operands.
pub(crate) const EXACT: Syntax = Syntax {
    abbreviate: false,
    permute: true,
    negate: false,
};

/// The arguments of a command whose complete option set is `table`, read as getopt_long
/// does: `-abc` clusters, `-n5` / `-n 5`, `--long=v` / `--long v`, `--` ends the options,
/// `-` is an operand. The table is written as the others of shlens (see
/// [`modern::lookup`]): each word names one option, its names joined with `|`, the first
/// long name is the one [`Args`] lists it by; `=` after it: it takes a value (the next
/// word also when it starts with `-`, as getopt takes it), `=?` a value only when
/// attached (`--backup=numbered`, `-i.bak`: getopt's optional argument), `=2` the next
/// two words (`jq --arg NAME VALUE`).
///
/// `None` for an option not in the table (also an ambiguous abbreviation and an option
/// word only known at runtime, `-$FLAGS`), a value given to a switch, a missing value,
/// a value of its own word the shell may make several words, an attached value with a
/// brace list (`-S{a,b}`: several options).
pub(crate) fn strict<'a>(
    words: &'a [Word],
    table: &'static str,
    syntax: Syntax,
) -> Option<Args<'a>> {
    use modern::Takes;
    use search::{attached_value, next_value};
    let mut flags: Vec<(String, Option<Word>)> = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" {
            operands.extend(&words[i..]);
            break;
        }
        if t == "-" || !t.starts_with('-') {
            operands.push(w);
            if !syntax.permute {
                operands.extend(&words[i..]);
                break;
            }
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            // A name the shell may change (`--$OPT`, `--he?p`).
            if shell_changes(w, name) {
                return None;
            }
            let Some(o) = long_option(table, name, syntax.abbreviate) else {
                // `--no-NAME` of a switch of the table.
                let negated = syntax.negate.then(|| negated(table, name)).flatten();
                match (negated, attached) {
                    (Some(n), None) => flags.push((n, None)),
                    _ => return None,
                }
                continue;
            };
            let canonical = o.canonical.to_string();
            match (o.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing | Takes::Attached, None) => flags.push((canonical, None)),
                (Takes::Value | Takes::Attached, Some(v)) => {
                    flags.push((canonical, Some(attached_value(w, v)?)));
                }
                (Takes::Value, None) => {
                    flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                }
                (Takes::Count(n), None) => {
                    for _ in 0..n {
                        flags.push((canonical.clone(), Some(next_value(words, &mut i)?.clone())));
                    }
                }
                _ => return None,
            }
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            if shell_changes(w, &c.to_string()) {
                return None;
            }
            let o = modern::lookup(table, &format!("-{c}"))?;
            let canonical = o.canonical.to_string();
            let rest = &cluster[pos + c.len_utf8()..];
            match o.takes {
                Takes::Nothing => {
                    flags.push((canonical, None));
                    continue;
                }
                Takes::Attached if rest.is_empty() => flags.push((canonical, None)),
                Takes::Value | Takes::Attached if !rest.is_empty() => {
                    flags.push((canonical, Some(attached_value(w, rest)?)));
                }
                Takes::Value => {
                    flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                }
                Takes::Count(n) if rest.is_empty() => {
                    for _ in 0..n {
                        flags.push((canonical.clone(), Some(next_value(words, &mut i)?.clone())));
                    }
                }
                _ => return None,
            }
            break;
        }
    }
    Some(Args { flags, operands })
}

/// `--no-NAME` when the table has the switch `--NAME`, `--NAME` when it has the switch
/// `--no-NAME`: the name as given (`--no-` and the option's first long name).
fn negated(table: &'static str, name: &str) -> Option<String> {
    let base = name.strip_prefix("no-").filter(|b| !b.starts_with("no-"))?;
    let o = modern::lookup(table, &format!("--{base}"))?;
    (o.takes == modern::Takes::Nothing && o.canonical.starts_with("--"))
        .then(|| format!("--no-{}", &o.canonical[2..]))
}

/// Whether the shell may make something else of the option letters or name `part` of
/// `w`: a glob character in a word it globs (`-?`, `tar ?f`), an expansion in a word only
/// known at runtime (`-$l`).
pub(crate) fn shell_changes(w: &Word, part: &str) -> bool {
    w.glob && part.contains(['*', '?', '[']) || w.dynamic && part.contains(['$', '`'])
}

/// The long option `--name` of `table`: its exact name, else (with `abbreviate`) the one
/// option one of whose long names starts with it (several names of one option count
/// once). `None` when there is none, or several.
fn long_option(table: &'static str, name: &str, abbreviate: bool) -> Option<modern::Opt> {
    let full = format!("--{name}");
    if let Some(o) = modern::lookup(table, &full) {
        return Some(o);
    }
    if !abbreviate || name.is_empty() {
        return None;
    }
    let mut found = table.split_ascii_whitespace().filter_map(|word| {
        let names = word.split_once('=').map_or(word, |(n, _)| n);
        names
            .split('|')
            .find(|n| n.starts_with("--") && n.starts_with(&full))
    });
    let first = found.next()?;
    if found.next().is_some() {
        return None;
    }
    modern::lookup(table, first)
}

/// A word made from part of another (an option value attached to its flag).
fn sub_word(w: &Word, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: w.dynamic,
        glob: w.glob,
        braces: w.braces,
        quoted: w.quoted,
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
