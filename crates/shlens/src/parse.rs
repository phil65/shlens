//! tree-sitter-bash syntax tree → flow IR.
//!
//! Lowering builds the structure, follows the working directory, unwraps wrappers
//! (`xargs`, `timeout`, `env`, …) and parses nested shell code (`sh -c`, `bash <<EOF`,
//! `find -exec`). Operations are added afterwards by [`crate::annotate`], once every
//! command has all its redirects.

use tree_sitter::Node as TsNode;

use crate::heredoc::{self, Cut, ExpansionKind, Heredoc, Keyword, Prefix, Substitution};
use crate::ir::{
    ArmEnd, Assignment, CaseArm, Command, Embedded, FunctionCall, IfBranch, LoopKind, Node,
    Redirect, RedirectKind, Span, Word, Wrapper,
};
use crate::path;
use crate::program;
use crate::vars::{self, Arg, Defined, Function, Mark, Param, Params, VarFlags, Vars};

/// Counters shared by nested parses (ids and groups stay unique per flow).
#[derive(Debug, Default)]
pub(crate) struct Counters {
    pub next_id: usize,
    pub next_group: usize,
    /// A nested parse (`sh -c`, heredoc line) had syntax errors.
    pub error: bool,
    /// Bytes of variable values put into words so far (see
    /// [`vars::SUBSTITUTION_BUDGET`]).
    pub substituted: std::cell::Cell<usize>,
    /// A `$'…'` whose text is not known (`\u00e9` depends on the locale).
    pub undecoded: std::cell::Cell<bool>,
    /// Bytes of `ssh`, `fd -x` and `find -exec` command text parsed so far (see
    /// [`REMOTE_BUDGET`]).
    pub remote: usize,
    /// Bytes of function definitions parsed again for calls so far, and the calls
    /// followed (see [`CALL_BUDGET`]).
    pub called: usize,
    pub calls_followed: usize,
    /// Commands whose words could not be read reliably (syntax error or unknown `~`), by id.
    pub unread: std::collections::HashSet<usize>,
    /// The names `zoxide init --cmd NAME` gives `z` (and `NAMEi` to `zi`) in the flow.
    pub jump_names: Vec<String>,
    /// The arguments of each command (by id, as positions in its `argv`) that start
    /// with a `~` bash does not expand (`'~/notes.txt'`): a folder of that name, not the
    /// home folder.
    pub literal_tildes: std::collections::HashMap<usize, Vec<usize>>,
    /// The variables exported before each command (by id), its own `PATH` among them;
    /// nothing for a command without any.
    pub environs: std::collections::HashMap<usize, std::rc::Rc<crate::environ::Environ>>,
}

/// How bash reads a `~` in front of a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tilde {
    /// The home folder: unquoted (`~/x`, `~/"x"`), or the value of a variable set so.
    Home,
    /// The character: quoted or escaped (`'~'`, `"~/x"`, `\~`, `~"/x"`).
    Literal,
    /// Not known (`~$USER/x`, `"$X"~/x`, `~{'',/x}`).
    Unknown,
}

/// What is known about the words of the command being built (see [`Lower::pending`]).
#[derive(Debug, Default)]
struct Pending {
    /// One of [`Unread`]'s.
    unread: bool,
    /// For each word of `argv` as built, how bash reads the `~` in front of it (`None`:
    /// none in front). Empty when not known word by word.
    tildes: Vec<Option<Tilde>>,
}

/// How bash reads the `~` in front of a word written as `raw` whose text starts with one
/// (shlens writes the home folder `~`): expanded when the word starts with an unquoted
/// `~` and nothing up to the first `/` is quoted (`~"/x"` is not); a variable's value that
/// starts with `~` was expanded when it was set (a quoted one is not kept, see
/// `literal_value`).
fn tilde_of(raw: &str) -> Tilde {
    if let Some(rest) = raw.strip_prefix('~') {
        let prefix = rest.split('/').next().unwrap_or("");
        return if prefix.contains(['$', '`']) {
            Tilde::Unknown
        } else if prefix.contains(['\'', '"', '\\']) {
            Tilde::Literal
        } else {
            Tilde::Home
        };
    }
    let value = raw.strip_prefix('"').unwrap_or(raw);
    if value.starts_with('$') && !value.starts_with("$'") && !value.starts_with("$\"") {
        // `"$X"~/x` with `X` empty: the `~` is written after the expansion, where bash
        // expands none; with a value of its own in front it would be that value's.
        return if value.contains('~') {
            Tilde::Unknown
        } else {
            Tilde::Home
        };
    }
    Tilde::Literal
}

/// How bash reads the `~` in front of the word `text`, written as `raw`; `None` when
/// none can stand in front of it. A brace list is expanded first: one in front puts
/// words in front (`{~/a,b}`), one in the `~`'s prefix makes a prefix of each word
/// (`~{a,/b}`). Unquoted, each such `~` is a home folder, which shlens writes as it is;
/// with quotes there not every one is, which is not followed.
fn word_tilde(text: &str, raw: &str) -> Option<Tilde> {
    if brace_expands(raw) {
        let quoted = |part: &str| part.contains(['\'', '"', '\\', '$', '`']);
        if raw.starts_with('{') {
            let in_front = text.starts_with('~') || text.contains("{~") || text.contains(",~");
            if in_front && quoted(raw) {
                return Some(Tilde::Unknown);
            }
            return text.starts_with('~').then_some(Tilde::Home);
        }
        if let Some(rest) = raw.strip_prefix('~') {
            let prefix = rest.split('/').next().unwrap_or("");
            if prefix.contains('{') {
                return Some(if quoted(prefix) {
                    Tilde::Unknown
                } else {
                    Tilde::Home
                });
            }
        }
    }
    text.starts_with('~').then(|| tilde_of(raw))
}

/// Bytes of function definitions parsed again for calls in one parse, and the number of
/// calls followed: recursion and calls that call several others grow the flow
/// exponentially. Past either, a call is not followed.
const CALL_BUDGET: usize = 64 << 10;
const MAX_CALLS: usize = 256;

/// The working directory and what `cd -` and `popd` go back to.
type Dirs = (Option<String>, DirStack, Option<Option<String>>);

/// Shared: every branch keeps the one it starts with.
type DirStack = std::rc::Rc<Vec<Option<String>>>;

/// The directories after a statement when it succeeded and when it failed; `None`: the
/// shell doesn't go on there (`exit`).
#[derive(Debug, Clone, Default)]
struct Outcome {
    ok: Ways,
    fail: Ways,
}

/// One result of a statement. The flow counts on `cd DIR` to succeed: that it failed only
/// counts where the command asks for it (`cd DIR || …`, `if cd DIR`).
#[derive(Debug, Clone, Default)]
struct Ways {
    likely: Option<Dirs>,
    unlikely: Option<Dirs>,
}

impl Outcome {
    /// `dirs` whatever the result.
    fn either(dirs: Dirs) -> Self {
        Self {
            ok: Ways::likely(dirs.clone()),
            fail: Ways::likely(dirs),
        }
    }

    /// Success in `dirs`; `failed` is where a failure, not counted on, leaves the shell.
    fn succeeds(dirs: Dirs, failed: Dirs) -> Self {
        Self {
            ok: Ways::likely(dirs),
            fail: Ways {
                likely: None,
                unlikely: Some(failed),
            },
        }
    }

    /// Where the shell goes on, whatever the result; `None` when it doesn't.
    fn end(self) -> Option<Dirs> {
        either_dirs(self.ok.likely, self.fail.likely)
            .or_else(|| either_dirs(self.ok.unlikely, self.fail.unlikely))
    }
}

impl Ways {
    fn likely(dirs: Dirs) -> Self {
        Self {
            likely: Some(dirs),
            unlikely: None,
        }
    }

    fn all(&self) -> Option<Dirs> {
        either_dirs(self.likely.clone(), self.unlikely.clone())
    }

    fn or(self, other: Self) -> Self {
        Self {
            likely: either_dirs(self.likely, other.likely),
            unlikely: either_dirs(self.unlikely, other.unlikely),
        }
    }
}

/// The directories after one of two ways that go on: what they agree on, else unknown.
fn either_dirs(a: Option<Dirs>, b: Option<Dirs>) -> Option<Dirs> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let unknown = unknown_dirs();
            Some((
                if a.0 == b.0 { a.0 } else { unknown.0 },
                if a.1 == b.1 { a.1 } else { unknown.1 },
                if a.2 == b.2 { a.2 } else { unknown.2 },
            ))
        }
        (a, b) => a.or(b),
    }
}

fn unknown_dirs() -> Dirs {
    (
        Some("$PWD".into()),
        DirStack::default(),
        Some(Some("$OLDPWD".into())),
    )
}

/// The state of the function call whose body is being lowered.
#[derive(Debug, Default)]
struct Frame {
    /// Lowering the body for a call (`local` works, `return` ends the body).
    in_call: bool,
    /// Constructs around the statement being lowered that make a `return` in it
    /// uncertain: a branch, a loop, the right side of `&&` / `||`, a subshell.
    guarded: usize,
    /// An unconditional `return` ran: the rest of the body does not.
    returned: bool,
    /// A `return` that may have run: where in the variable log, and the directories
    /// at each.
    maybe_returned: Option<Mark>,
    dirs_at_return: Vec<Dirs>,
    /// Where the statement lowered last left the shell.
    outcome: Option<Outcome>,
    /// The next list starts with the last stage of a pipeline (`a | b && c`).
    piped: bool,
    /// The directories of a list without what its last command did (`a && b | c`).
    before_last: Option<Dirs>,
    /// The variables made local in the call, with the caller's values.
    locals: Vec<(String, Option<std::rc::Rc<str>>)>,
    /// Variables that may or may not be local (`local` in a branch, a loop, a subshell):
    /// not known after the call.
    maybe_locals: Vec<String>,
}

/// Bytes of the command text of `ssh`, `fd -x` and `find -exec` parsed as inner flows in
/// one parse. Each hop of `ssh a ssh b …` (`find -exec find -exec …`) parses (copies) the
/// rest of the line again; past the budget the text stays as written (the command is
/// described, not its steps) and the flow is incomplete: what runs there is not read.
const REMOTE_BUDGET: usize = 64 << 10;

pub(crate) struct Lower<'a, 'c> {
    /// What tree-sitter-bash parsed: `orig` without its heredoc bodies (see
    /// [`crate::heredoc`]). Positions of the tree are mapped to `orig` with `cuts`
    /// ([`Lower::start`], [`Lower::end`]).
    src: &'a str,
    orig: &'a str,
    cuts: &'a [Cut],
    /// The heredocs found in `orig` (see [`crate::heredoc`]), by the position of
    /// their `<<`.
    heredocs: &'a [Heredoc<'a>],
    /// The keywords in front of blocks blanked in `src`, and the ones lowered.
    prefixes: &'a [Prefix],
    prefixes_taken: std::collections::HashSet<usize>,
    /// Every `$(…)` and `` `…` `` in `orig`, and the ones lowered, by their start.
    scanned: &'a [Substitution],
    scanned_taken: std::collections::HashSet<usize>,
    /// The source as written, from `offset` on: `orig` with its line continuations
    /// (`joins`, see [`heredoc::join_lines`]).
    written: &'a str,
    joins: &'a [Cut],
    /// Added to every byte position (nested code inside a word or heredoc).
    offset: usize,
    /// When nested code doesn't map 1:1 onto the outer source (escapes), every span
    /// becomes the span of the outer word.
    fixed_span: Option<Span>,
    counters: &'c mut Counters,
    cwd: Option<String>,
    dir_stack: DirStack,
    /// The directory before the last `cd` (for `cd -`).
    oldpwd: Option<Option<String>>,
    depth: usize,
    /// Variables with a known value at this point (see [`crate::vars`]).
    vars: Vars,
    vflags: VarFlags,
    /// Inside a function body lowered for its definition (no values are known there).
    in_function: usize,
    /// The function call being lowered, if any.
    frame: Frame,
    /// Names assigned by the prefix of the command being lowered: their old value is
    /// not what the later assignments of that prefix see.
    masked: std::collections::HashSet<String>,
    /// The words being read are a prefix assignment's value: `masked` applies.
    masking: bool,
    /// The command being built is a declaration (`export`, `local`, …): its assignments
    /// are applied already.
    in_declaration: bool,
    /// Commands that get the words after a redirect's target (see
    /// [`Lower::statements_around`]), by syntax node id.
    trailing: Vec<usize>,
    /// `cat 0< f`: the words of digits that are the descriptor of the redirect after
    /// them (see [`FdWords`]).
    fd_words: FdWords,
    /// Commands and redirects with a word tree-sitter-bash can't parse (see [`Unread`]).
    unread: Unread,
    /// What is known about the words of the command being built (set right before
    /// `make_command`).
    pending: Pending,
    /// The exported variables at the end of the code [`Lower::nested`] read last.
    nested_environ: Option<std::rc::Rc<crate::environ::Environ>>,
}

/// How deep the flow tree may get, in levels of its JSON; what lies deeper stays
/// unparsed. A link of an `&&` / `||` chain is one level (a chain is a left-nested tree),
/// a statement [`STATEMENT`], and what puts more between a statement and the ones inside
/// it adds that (`Lower::deeper`). Keeps the JSON readable for parsers with a depth limit
/// (the strictest, pydantic on Windows and PyPy, stops at 99 levels when it validates or
/// serializes, 255 elsewhere; serde_json at 128; a few levels lie below the tree) and bounds the recursion of everything that walks the tree, also on a small stack: a
/// link costs none, so at most `MAX_DEPTH / STATEMENT` statements are ever nested.
const MAX_DEPTH: usize = 88;

/// The levels of a statement: its node, and the sequence it may be an item of (the
/// sequence's node and its `items`).
const STATEMENT: usize = 3;

/// `stages` of a pipeline and a stage that is a plain command (not counted as a statement).
const STAGE: usize = 2;

/// `branches` / `arms` and the branch or arm in it.
const BRANCH: usize = 2;

/// `substitutions` of a command and the sequence that keeps the span of each `$(…)`
/// (its node and its `items`).
const SUBSTITUTION: usize = 3;

/// How often a tree whose commands run over a line end is parsed again.
const NEWLINE_REPAIRS: usize = 4;

/// The tree of `src`. Its byte offsets are those of `src`, also where a line end was
/// read as `;` (see [`misread_newlines`]).
pub(crate) fn parse_tree(src: &str) -> Option<tree_sitter::Tree> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_bash::LANGUAGE.into())
        .expect("tree-sitter-bash grammar is compatible");
    let tree = parser.parse(src, None)?;
    if !src.contains('\n') {
        return Some(tree);
    }
    let mut ends = misread_newlines(&tree, src)?;
    if ends.is_empty() {
        return Some(tree);
    }
    // A line end between two commands means what `;` means, and a comment what blanks
    // mean; both replacements keep the length, so the offsets stay those of `src`.
    let mut patched = src.as_bytes().to_vec();
    for _ in 0..NEWLINE_REPAIRS {
        for (comment, at) in ends {
            patched[comment].fill(b' ');
            patched[at] = b';';
        }
        let text = std::str::from_utf8(&patched).ok()?;
        let tree = parser.parse(text, None)?;
        ends = misread_newlines(&tree, text)?;
        if ends.is_empty() {
            return Some(tree);
        }
    }
    None
}

/// The line ends tree-sitter-bash read as blanks inside a simple command: after
/// `a | b | c` with a list on the next line (`c␤d && e`), `c` takes the words of `d` as
/// its arguments. In bash a line end outside a word ends the command unless a backslash
/// stands before it. With each line end comes the comment before it (an empty range
/// without one), which a `;` in its line would not end. `None` when something else
/// stands before the line end: the tree cannot be trusted there.
fn misread_newlines(
    tree: &tree_sitter::Tree,
    src: &str,
) -> Option<Vec<(std::ops::Range<usize>, usize)>> {
    let bytes = src.as_bytes();
    let mut found = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let n = cursor.node();
        // A command of assignments and redirects only swallows lines too: those
        // [`assignment_parts`] splits, from this tree.
        let mut kids = n.walk();
        let children: Vec<TsNode> =
            if n.kind() == "command" && n.start_position().row != n.end_position().row {
                n.children(&mut kids).collect()
            } else {
                Vec::new()
            };
        if assignment_parts(&children, src).is_none() {
            let mut before: Option<TsNode> = None;
            // The first one ends the command: what follows is read anew.
            'command: for k in children {
                // A here-document's lines belong to its redirect.
                let here = |k: &TsNode| k.kind() == "heredoc_redirect";
                if let Some(b) = before.filter(|b| !here(b) && !here(&k)) {
                    let (start, end) = (b.end_byte(), k.start_byte());
                    let gap = bytes.get(start..end).unwrap_or_default();
                    for (i, c) in gap.iter().enumerate() {
                        if *c != b'\n' || (i > 0 && gap[i - 1] == b'\\') {
                            continue;
                        }
                        if !gap[..i].iter().all(u8::is_ascii_whitespace) {
                            return None;
                        }
                        let comment = if b.kind() == "comment" {
                            b.start_byte()..b.end_byte()
                        } else {
                            start..start
                        };
                        found.push((comment, start + i));
                        break 'command;
                    }
                }
                before = Some(k);
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Some(found);
            }
        }
    }
}

impl<'a, 'c> Lower<'a, 'c> {
    pub(crate) fn new(
        prepared: &'a heredoc::Prepared<'a>,
        joined: &'a heredoc::Joined<'a>,
        written: &'a str,
        counters: &'c mut Counters,
        cwd: Option<String>,
    ) -> Self {
        Self {
            src: &prepared.text,
            orig: &joined.text,
            cuts: &prepared.cuts,
            heredocs: &prepared.heredocs,
            prefixes: &prepared.prefixes,
            prefixes_taken: Default::default(),
            scanned: &prepared.substitutions,
            scanned_taken: Default::default(),
            written,
            joins: &joined.cuts,
            offset: 0,
            fixed_span: None,
            counters,
            cwd,
            dir_stack: DirStack::default(),
            oldpwd: None,
            depth: 0,
            vars: Vars::default(),
            vflags: VarFlags::default(),
            in_function: 0,
            frame: Frame::default(),
            masked: Default::default(),
            masking: false,
            in_declaration: false,
            trailing: Vec::new(),
            fd_words: FdWords::default(),
            unread: Unread::default(),
            pending: Pending::default(),
            nested_environ: None,
        }
    }

    /// Lowers a whole program (the root of a tree).
    pub(crate) fn program(&mut self, root: TsNode) -> Node {
        self.fd_words = FdWords::find(root, self.src);
        self.unread = Unread::find(root, self.src);
        let node = self.statements(root, &[]);
        // Code or a keyword that ended up in no step: the flow does not show it.
        let lost = self
            .scanned
            .iter()
            .any(|s| !self.scanned_taken.contains(&s.start))
            || self
                .prefixes
                .iter()
                .any(|p| !self.prefixes_taken.contains(&p.start));
        self.counters.error |= lost;
        node
    }

    fn span(&self, n: TsNode) -> Span {
        if let Some(s) = self.fixed_span {
            return s;
        }
        self.span_of(self.start(n), self.end(n))
    }

    /// The span of a range of `orig`.
    fn span_of(&self, start: usize, end: usize) -> Span {
        if let Some(s) = self.fixed_span {
            return s;
        }
        let from = heredoc::start(self.joins, start);
        let to = if end > start {
            heredoc::end(self.joins, end)
        } else {
            from
        };
        Span {
            start: from + self.offset,
            end: to + self.offset,
        }
    }

    /// The position in `orig` of a position of the outer source.
    fn position(&self, outer: usize) -> Option<usize> {
        let p = outer.checked_sub(self.offset)?;
        Some(heredoc::position(self.joins, p))
    }

    /// The text of `n` with its line continuations.
    fn as_written(&self, n: TsNode) -> &'a str {
        let from = heredoc::start(self.joins, self.start(n));
        let to = heredoc::end(self.joins, self.end(n));
        self.written.get(from..to).unwrap_or("")
    }

    /// Where `n` starts in `orig`.
    fn start(&self, n: TsNode) -> usize {
        heredoc::start(self.cuts, n.start_byte())
    }

    /// Where `n` ends in `orig` (where it starts when it is empty).
    fn end(&self, n: TsNode) -> usize {
        if n.byte_range().is_empty() {
            return self.start(n);
        }
        heredoc::end(self.cuts, n.end_byte())
    }

    /// The text of `n` as written (with the heredoc bodies in it).
    fn text(&self, n: TsNode) -> &'a str {
        self.between(n.start_byte(), n.end_byte())
    }

    /// The heredoc whose opener `n` is (an input redirect in the parsed source).
    fn heredoc_at(&self, n: TsNode) -> Option<&'a Heredoc<'a>> {
        if self.heredocs.is_empty() || n.kind() != "file_redirect" {
            return None;
        }
        let mut c = n.walk();
        let op = self.start(n.children(&mut c).find(|k| k.kind() == "<")?);
        let heredocs = self.heredocs;
        let i = heredocs.binary_search_by_key(&op, |h| h.op).ok()?;
        Some(&heredocs[i])
    }

    /// The `$(…)` / `<(…)` in `n` (see [`collect_substitutions`]); a heredoc opener
    /// whose body runs commands stands for them.
    fn collect_subst<'t>(&self, n: TsNode<'t>, out: &mut Vec<TsNode<'t>>) {
        match self.heredoc_at(n) {
            Some(h) => {
                if h.expansions
                    .iter()
                    .any(|e| matches!(e.kind, ExpansionKind::Command | ExpansionKind::Backtick))
                {
                    out.push(n);
                }
            }
            None => {
                let first = out.len();
                collect_substitutions(n, out);
                let missing = self.not_in_tree(n, &out[first..]);
                if missing.is_empty() {
                    return;
                }
                // The node around each stands for it (see `lower_substitutions`).
                for s in missing {
                    let from = heredoc::position(self.cuts, s.start);
                    let to = heredoc::position(self.cuts, s.end);
                    let around = n.descendant_for_byte_range(from, to).unwrap_or(n);
                    if out[first..].iter().all(|k| k.id() != around.id()) {
                        out.push(around);
                    }
                }
                out[first..].sort_by_key(|k| k.start_byte());
            }
        }
    }

    /// The substitutions in `n` that are in none of `found`, the ones the tree has there
    /// (in source order): the grammar reads some words as plain text (`` ${x:-`cmd`} ``).
    fn not_in_tree(&self, n: TsNode, found: &[TsNode]) -> Vec<Substitution> {
        let (start, end) = (self.start(n), self.end(n));
        let from = self.scanned.partition_point(|s| s.start < start);
        let mut found = found.iter().peekable();
        // Up to here everything is read.
        let mut read = start;
        let mut out = Vec::new();
        for s in self.scanned[from..].iter().take_while(|s| s.start < end) {
            while let Some(k) = found.next_if(|k| self.start(**k) <= s.start) {
                read = read.max(self.end(*k));
            }
            if s.start >= read && s.end <= end {
                out.push(*s);
                read = s.end;
            }
        }
        out
    }

    /// The source between two positions of the tree; empty when they don't form a range.
    fn between(&self, start: usize, end: usize) -> &'a str {
        let (start, end) = (
            heredoc::start(self.cuts, start),
            heredoc::end(self.cuts, end),
        );
        self.orig.get(start..end).unwrap_or("")
    }

    fn next_id(&mut self) -> usize {
        self.counters.next_id += 1;
        self.counters.next_id
    }

    fn next_group(&mut self) -> usize {
        self.counters.next_group += 1;
        self.counters.next_group
    }

    // ---------------------------------------------------------------- statements

    /// Lowers the statement children of `parent` into one node, skipping keyword tokens
    /// listed in `skip` and handling `&`.
    fn statements(&mut self, parent: TsNode, skip: &[&str]) -> Node {
        let children: Vec<TsNode> = {
            let mut c = parent.walk();
            parent.children(&mut c).collect()
        };
        self.statement_list(&children, skip, self.span(parent))
    }

    fn statement_list(&mut self, children: &[TsNode], skip: &[&str], span: Span) -> Node {
        // `a &` puts a node around `a`.
        let background = usize::from(children.iter().any(|c| c.kind() == "&"));
        self.deeper(background, |s| s.statement_items(children, skip, span))
    }

    fn statement_items(&mut self, children: &[TsNode], skip: &[&str], span: Span) -> Node {
        let mut items: Vec<Node> = Vec::new();
        for (i, child) in children.iter().enumerate() {
            let kind = child.kind();
            if kind == "&" {
                if let Some(last) = items.pop() {
                    let span = last.span();
                    items.push(Node::Background {
                        body: Box::new(last),
                        span,
                    });
                }
                continue;
            }
            if skip.contains(&kind) || !child.is_named() || kind == "comment" {
                continue;
            }
            // After a `return` the rest of the body does not run.
            if self.frame.returned {
                break;
            }
            // A background job runs in a subshell: its variables and directory don't leak.
            let background = children.get(i + 1).is_some_and(|k| k.kind() == "&");
            let saved = background.then(|| (self.vars.snapshot(), self.dirs()));
            self.frame.guarded += usize::from(background);
            if let Some(n) = self.statement(*child) {
                items.push(n);
            }
            self.frame.guarded -= usize::from(background);
            if let Some((vars, dirs)) = saved {
                self.vars.restore(&vars);
                (self.cwd, self.dir_stack, self.oldpwd) = dirs;
                self.frame.outcome = None;
            }
        }
        match items.len() {
            1 => items.pop().unwrap(),
            _ => Node::Seq { items, span },
        }
    }

    fn statement(&mut self, n: TsNode) -> Option<Node> {
        if self.depth + STATEMENT > MAX_DEPTH {
            return Some(self.too_deep(n));
        }
        let before = self.dirs();
        self.frame.outcome = None;
        let node = self.deeper(STATEMENT, |s| s.statement_inner(n));
        let inner = self.frame.outcome.take();
        self.frame.outcome = node.as_ref().map(|n| self.outcome(n, before, inner));
        node
    }

    /// Where `node`, just lowered, leaves the shell. `before`: the directories before it,
    /// `inner`: the outcome of the statement lowered last inside it.
    fn outcome(&self, node: &Node, before: Dirs, inner: Option<Outcome>) -> Outcome {
        let here = self.dirs();
        match node {
            Node::Command(c) => {
                // Not a function of that name, nor another program that runs it.
                let shell = c.function_call.is_none()
                    && c.wrappers
                        .iter()
                        .all(|w| matches!(w.name.as_str(), "builtin" | "command"));
                match c.name() {
                    Some("exit" | "return" | "break" | "continue") if shell => Outcome::default(),
                    Some("cd" | "pushd" | "popd") if shell => Outcome::succeeds(here, before),
                    Some("true" | ":" | "echo" | "printf") if shell => {
                        Outcome::succeeds(here.clone(), here)
                    }
                    None if c.redirects.is_empty() && c.substitutions.is_empty() => {
                        Outcome::succeeds(here.clone(), here)
                    }
                    _ => Outcome::either(here),
                }
            }
            Node::Pipeline {
                stages, negated, ..
            } if stages.len() == 1 => {
                let Outcome { ok, fail } = self.outcome(&stages[0], before, inner);
                if *negated {
                    Outcome { ok: fail, fail: ok }
                } else {
                    Outcome { ok, fail }
                }
            }
            Node::Seq { .. }
            | Node::And { .. }
            | Node::Or { .. }
            | Node::Group { .. }
            | Node::If { .. }
            | Node::Case { .. } => inner.unwrap_or_else(|| Outcome::either(here)),
            _ => Outcome::either(here),
        }
    }

    fn set_dirs(&mut self, dirs: Dirs) {
        (self.cwd, self.dir_stack, self.oldpwd) = dirs;
    }

    /// The outcome of the statements lowered last (`None`: there were none).
    fn take_outcome(&mut self) -> Outcome {
        self.frame
            .outcome
            .take()
            .unwrap_or_else(|| Outcome::either(self.dirs()))
    }

    /// After the statements of a branch: where the shell goes on, if it does.
    fn branch_end(&mut self) -> Option<Dirs> {
        self.take_outcome().end().map(|_| self.dirs())
    }

    /// After a statement of which one branch ran, whose ends are `ends`.
    fn after_branches(&mut self, end: Option<Dirs>, before: Dirs) {
        self.frame.outcome = Some(match &end {
            Some(dirs) => Outcome::either(dirs.clone()),
            None => Outcome::default(),
        });
        self.set_dirs(end.unwrap_or(before));
    }

    /// Lowers what lies `levels` deeper in the tree than the statement around it.
    fn deeper<T>(&mut self, levels: usize, lower: impl FnOnce(&mut Self) -> T) -> T {
        self.depth += levels;
        let out = lower(self);
        self.depth -= levels;
        out
    }

    /// The keywords in front of statement `n` that the grammar doesn't know there.
    fn take_prefix(&mut self, n: TsNode) -> Option<&'a Prefix> {
        if self.prefixes.is_empty() {
            return None;
        }
        // Of a list or a pipeline they belong to the first command.
        let mut inner = n;
        while inner.kind() == "redirected_statement" {
            match inner.child_by_field_name("body") {
                Some(b) => inner = b,
                None => break,
            }
        }
        if matches!(
            inner.kind(),
            "list" | "pipeline" | "negated_command" | "program"
        ) {
            return None;
        }
        let start = self.start(n);
        let prefixes = self.prefixes;
        let i = prefixes.binary_search_by_key(&start, |p| p.command).ok()?;
        self.prefixes_taken
            .insert(prefixes[i].start)
            .then_some(&prefixes[i])
    }

    /// Statement `n` behind `time`, `!` or `coproc`.
    fn prefixed(&mut self, n: TsNode, prefix: &Prefix, group: Option<usize>) -> Option<Node> {
        let levels = STATEMENT * prefix.keywords.len();
        if self.depth + levels + STATEMENT > MAX_DEPTH {
            return Some(self.too_deep(n));
        }
        let span = self.span_of(prefix.start, self.end(n));
        // Where each `time` is, the last first.
        let written = self.orig.get(prefix.start..prefix.command).unwrap_or("");
        let words: Vec<usize> = written.match_indices("time").map(|(i, _)| i).collect();
        let mut words = words.into_iter().rev();
        let group = group.unwrap_or_else(|| self.next_group());
        // Ids in source order: `time` comes before what it runs.
        let ids: Vec<usize> = prefix.keywords.iter().map(|_| self.next_id()).collect();
        let coproc = prefix.keywords.iter().find_map(|k| match k {
            Keyword::Coproc(name) => Some(name),
            _ => None,
        });
        let mut node = match coproc {
            // Its own shell, in the background.
            Some(name) => {
                let (vars, dirs) = (self.vars.snapshot(), self.dirs());
                let node = self.guarded(|s| s.deeper(levels, |s| s.statement(n)));
                self.vars.restore(&vars);
                (self.cwd, self.dir_stack, self.oldpwd) = dirs;
                self.forget_var(name);
                self.forget_var(&format!("{name}_PID"));
                node?
            }
            None => self.deeper(levels, |s| s.statement(n))?,
        };
        for (i, (keyword, id)) in prefix.keywords.iter().zip(ids).enumerate().rev() {
            let group = if i == 0 { group } else { self.next_group() };
            node = match keyword {
                Keyword::Coproc(_) => Node::Background {
                    body: Box::new(node),
                    span,
                },
                Keyword::Not => Node::Pipeline {
                    group,
                    stages: vec![node],
                    negated: true,
                    span,
                },
                Keyword::Time => Node::Command(Box::new(Command {
                    id,
                    group,
                    argv: vec![{
                        let at = prefix.start + words.next().unwrap_or(0);
                        self.word_from_text("time", self.span_of(at, at + "time".len()))
                    }],
                    wrappers: Vec::new(),
                    env: Vec::new(),
                    redirects: Vec::new(),
                    substitutions: Vec::new(),
                    embedded: None,
                    inner: Some(Box::new(node)),
                    function_call: None,
                    cwd: self.cwd.clone(),
                    op: None,
                    span,
                })),
            };
        }
        Some(node)
    }

    /// The `$(…)` in the header of `node`, a loop or a `case` (`for f in $(ls)`): bash
    /// runs them first. A step in front of it has them.
    fn behind_header(&mut self, n: TsNode, subst: Vec<TsNode>, node: Node) -> Node {
        if subst.is_empty() {
            return node;
        }
        let span = self.span(subst[0]);
        let first = self.deeper(2, |s| {
            s.make_command(Vec::new(), Vec::new(), Vec::new(), subst, None, span)
        });
        Node::Seq {
            items: vec![first, node],
            span: self.span(n),
        }
    }

    fn statement_inner(&mut self, n: TsNode) -> Option<Node> {
        if let Some(prefix) = self.take_prefix(n) {
            return self.prefixed(n, prefix, None);
        }
        let span = self.span(n);
        Some(match n.kind() {
            "command" => self.command(n, None, Vec::new(), Vec::new()),
            "pipeline" => self.pipeline(n, false),
            "negated_command" => {
                let inner = named_children(n).into_iter().next()?;
                if inner.kind() == "pipeline" {
                    self.pipeline(inner, true)
                } else {
                    let group = self.next_group();
                    let stage = self.deeper(STAGE, |s| s.stage(inner, group))?;
                    Node::Pipeline {
                        group,
                        stages: vec![stage],
                        negated: true,
                        span,
                    }
                }
            }
            "list" => self.list(n),
            "redirected_statement" => self.redirected(n),
            "subshell" => self.subshell(n),
            "compound_statement" if self.text(n).starts_with("((") => self.arithmetic_command(n),
            "compound_statement" => Node::Group {
                body: Box::new(self.statements(n, &["{", "}"])),
                redirects: Vec::new(),
                span,
            },
            "do_group" => self.statements(n, &["do", "done"]),
            "for_statement" => self.for_loop(n),
            "c_style_for_statement" => self.c_style_for(n),
            "while_statement" => self.while_loop(n),
            "if_statement" => self.if_statement(n),
            "case_statement" => self.case_statement(n),
            "function_definition" => self.function_definition(n),
            "variable_assignment" | "variable_assignments" => self.assignment_command(n),
            "declaration_command" | "unset_command" => self.declaration(n),
            "test_command" => self.test_command(n, None),
            "ERROR" => self.error(n),
            // `$(<f)`: reads the file.
            "file_redirect" => {
                let mut subst = Vec::new();
                let redirect = self.redirect_of_statement(n, &mut subst);
                let redirects = redirect.into_iter().collect();
                self.make_command(Vec::new(), Vec::new(), redirects, subst, None, span)
            }
            k if k.ends_with("_statement") || k == "program" => self.statements(n, &[]),
            // `((P++))`: its expressions.
            k if k.ends_with("_expression") || matches!(k, "number" | "variable_name") => {
                self.arithmetic(self.text(n), false);
                self.opaque(n)
            }
            _ => {
                self.forget_everything();
                self.opaque(n)
            }
        })
    }

    /// `(( … ))`: an arithmetic expression evaluated in this shell, a command of its own
    /// (`((i++))`, `while ((i < 3))`).
    fn arithmetic_command(&mut self, n: TsNode) -> Node {
        let span = self.span(n);
        let inner = strip(self.text(n), "((", "))").trim();
        self.risky(n);
        let mut subst = Vec::new();
        self.collect_subst(n, &mut subst);
        let mut expression = self.word_from_text(inner, span);
        expression.dynamic = inner.contains(['$', '`']);
        let argv = vec![self.word_from_text("((", span), expression];
        // bash expands the `$(…)` in the expression before it assigns.
        let node = self.make_command(argv, Vec::new(), Vec::new(), subst, None, span);
        self.arithmetic(inner, false);
        node
    }

    /// `for (( … ))`: the header is arithmetic run in this shell, the first part once.
    fn c_style_for(&mut self, n: TsNode) -> Node {
        let span = self.span(n);
        let body = n.child_by_field_name("body");
        let header_end = body.map_or(n.end_byte(), |b| b.start_byte());
        let header = self.between(n.start_byte(), header_end);
        let mut subst = Vec::new();
        for k in all_children(n) {
            if k.end_byte() <= header_end {
                self.collect_subst(k, &mut subst);
            }
        }
        self.arithmetic(header, false);
        let mark = self.vars.mark();
        let guard = self.loop_start(n);
        let body = self.guarded(|s| body.map(|b| s.body(b)).unwrap_or_else(|| empty(span)));
        self.loop_end(mark, guard);
        let node = Node::Loop {
            kind: LoopKind::For,
            variable: None,
            items: None,
            condition: None,
            body: Box::new(body),
            redirects: Vec::new(),
            span,
        };
        self.behind_header(n, subst, node)
    }

    fn subshell(&mut self, n: TsNode) -> Node {
        let saved = self.cwd.clone();
        let vars = self.vars.snapshot();
        let body = self.guarded(|s| s.statements(n, &["(", ")"]));
        self.cwd = saved;
        self.vars.restore(&vars);
        Node::Subshell {
            body: Box::new(body),
            span: self.span(n),
        }
    }

    /// The body runs when the function is called, with the values of that time: here it
    /// is lowered without values. From now on the name calls it (see [`Lower::call`]),
    /// which lowers its text again with the values, arguments and directory of the call.
    fn function_definition(&mut self, n: TsNode) -> Node {
        let span = self.span(n);
        let name = n
            .child_by_field_name("name")
            .map(|w| self.text(w).to_string())
            .unwrap_or_default();
        let body = self.when_called(|s| s.function_body(n, span));
        if !name.is_empty() {
            let changes = n
                .child_by_field_name("body")
                .map(|b| self.function_changes(b))
                .unwrap_or_default();
            let f = Function {
                text: self.as_written(n).to_string(),
                span,
                offset: self.offset + heredoc::start(self.joins, self.start(n)),
                fixed_span: self.fixed_span,
                defines: changes.direct,
                calls: changes.calls,
            };
            self.vars.define(&name, std::rc::Rc::new(f));
        }
        Node::FunctionDef {
            name,
            body: Box::new(body),
            span,
        }
    }

    /// The body of the function definition `n`, with its redirects.
    fn function_body(&mut self, n: TsNode, span: Span) -> Node {
        // `f() { …; } > file`: the redirect is opened on each call, around the body,
        // with the values of that time.
        let (redirects, subst) = self.redirects_of(n);
        let extra = if redirects.is_empty() { 0 } else { 3 };
        let jobs = self.deeper(2, |s| s.lower_substitutions(subst));
        let mut body = self.deeper(extra, |s| {
            n.child_by_field_name("body")
                .map(|b| s.body(b))
                .unwrap_or_else(|| empty(span))
        });
        if !redirects.is_empty() {
            body = Node::Group {
                body: Box::new(body),
                redirects,
                span,
            };
        }
        if jobs.is_empty() {
            body
        } else {
            self.behind_jobs(jobs, body, n)
        }
    }

    /// Lowers what runs when a function is called: where, and with which values,
    /// arguments and functions, is not known here.
    fn when_called<T>(&mut self, lower: impl FnOnce(&mut Self) -> T) -> T {
        let saved = self.cwd.clone();
        let vars = self.vars.snapshot();
        let frame = std::mem::take(&mut self.frame);
        self.vars.empty_scope();
        self.in_function += 1;
        let out = lower(self);
        self.in_function -= 1;
        self.cwd = saved;
        self.frame = frame;
        self.vars.restore(&vars);
        out
    }

    /// What code may do to the functions: whether it defines or unsets one itself (a
    /// definition, `unset`, `eval`, `source`, a command name only known at runtime), the
    /// names of the commands it runs (functions among them may), and the functions it
    /// defines.
    fn function_changes(&self, n: TsNode) -> FunctionChanges {
        let mut out = FunctionChanges::default();
        let mut stack = vec![n];
        let mut seen = 0;
        while let Some(k) = stack.pop() {
            seen += 1;
            if seen > MAX_LOOP_NODES {
                out.direct = true;
                return out;
            }
            match k.kind() {
                "function_definition" => {
                    out.direct = true;
                    if let Some(name) = k.child_by_field_name("name") {
                        out.defined.push(self.text(name).to_string());
                    }
                }
                "unset_command" => out.direct = true,
                "command" => {
                    // The name and the arguments, as bash reads them; `command` and
                    // `builtin` run the next one (`command command eval …`).
                    let mut c = k.walk();
                    let mut words = k
                        .children(&mut c)
                        .filter(|w| {
                            w.is_named()
                                && !w.kind().ends_with("redirect")
                                && !matches!(w.kind(), "variable_assignment" | "comment")
                        })
                        .map(|w| {
                            self.word_parts(
                                w.named_child(0)
                                    .filter(|_| w.kind() == "command_name")
                                    .unwrap_or(w),
                            )
                        });
                    let mut name = words.next();
                    while let Some((t, false, _, _)) = &name
                        && matches!(t.as_str(), "command" | "builtin")
                    {
                        name = words.by_ref().find(|w| w.1 || !w.0.starts_with('-'));
                    }
                    match name {
                        Some((_, true, _, _)) => out.direct = true,
                        Some((t, false, _, _))
                            if matches!(
                                base_name(&t),
                                "eval" | "source" | "." | "coproc" | "unset"
                            ) =>
                        {
                            out.direct = true;
                        }
                        Some((t, false, _, _)) => out.calls.push(t),
                        None => {}
                    }
                }
                _ => {}
            }
            let mut c = k.walk();
            stack.extend(k.named_children(&mut c));
        }
        out
    }

    /// Whether code may define or unset a function, or run code that may (see
    /// [`Lower::function_changes`]), with the functions as they are now.
    fn may_define_functions(&self, n: TsNode) -> bool {
        let changes = self.function_changes(n);
        let mut seen = std::collections::HashSet::new();
        changes.direct
            || changes
                .calls
                .iter()
                .any(|c| self.function_may_define(c, &mut seen))
    }

    /// Whether calling `name` may define or unset a function: its body does, or a
    /// function it calls as they are now (each looked at once).
    fn function_may_define(
        &self,
        name: &str,
        seen: &mut std::collections::HashSet<String>,
    ) -> bool {
        match self.vars.function(name) {
            Some(Defined::Known(f)) => {
                seen.insert(name.to_string())
                    && (f.defines || f.calls.iter().any(|c| self.function_may_define(c, seen)))
            }
            Some(Defined::Uncertain) => true,
            None => false,
        }
    }

    /// Lowers what may not run, or runs in a subshell: a `return` in it may not end the
    /// body of the call around it.
    fn guarded<T>(&mut self, lower: impl FnOnce(&mut Self) -> T) -> T {
        self.frame.guarded += 1;
        let out = lower(self);
        self.frame.guarded -= 1;
        out
    }

    fn body(&mut self, n: TsNode) -> Node {
        match n.kind() {
            "do_group" | "compound_statement" => self.statements(n, &["do", "done", "{", "}"]),
            _ => self.statement(n).unwrap_or_else(|| empty(self.span(n))),
        }
    }

    fn opaque(&self, n: TsNode) -> Node {
        Node::Opaque {
            text: self.as_written(n).to_string(),
            span: self.span(n),
        }
    }

    /// A part beyond [`MAX_DEPTH`]: kept as text, and the flow is not complete.
    fn too_deep(&mut self, n: TsNode) -> Node {
        self.counters.error = true;
        // Unread code may set anything.
        self.forget_everything();
        self.opaque(n)
    }

    /// Unparsable input: keep the statements tree-sitter recovered inside the error.
    fn error(&mut self, n: TsNode) -> Node {
        // `export() { …; }`: tree-sitter-bash can't read a function named like a
        // declaration builtin; after it that name may be a function.
        if self.text(n).trim_start().starts_with("()")
            && let Some(p) = n.prev_sibling()
            && matches!(p.kind(), "declaration_command" | "unset_command")
            && p.named_child_count() == 0
        {
            let name = self.text(p).trim();
            self.vars.maybe_function(name);
        }
        let kids = named_children(n);
        if kids.iter().any(|k| is_statement(k.kind())) {
            let mut items = Vec::new();
            for k in kids {
                if is_statement(k.kind()) {
                    if let Some(s) = self.statement(k) {
                        items.push(s);
                    }
                } else if k.kind() != "comment" {
                    self.forget_everything();
                    items.push(self.opaque(k));
                }
            }
            return Node::Seq {
                items,
                span: self.span(n),
            };
        }
        self.forget_everything();
        self.opaque(n)
    }

    /// `a && b || c; d`. tree-sitter-bash nests lists left-associatively (`((a && b) || c)`),
    /// so a chain of n commands is n lists deep: they are lowered in a loop, innermost
    /// first, and a chain longer than the depth left keeps its head as one unparsed part.
    fn list(&mut self, n: TsNode) -> Node {
        let mut spine = vec![n];
        while let Some(inner) = left_list(spine[spine.len() - 1]) {
            spine.push(inner);
        }
        // The list itself is counted already; every level below it adds one, and the
        // statements of the deepest level kept must still fit.
        let mut result: Option<Node> = None;
        let mut chain = Chain {
            start: self.vars.mark(),
            dirs: self.dirs(),
            outcome: None,
            before_last: None,
            piped: std::mem::take(&mut self.frame.piped),
            cursor: None,
            all_and: true,
            premise: true,
        };
        let room = (MAX_DEPTH + 1).saturating_sub(self.depth + STATEMENT);
        let over = spine.len().saturating_sub(room);
        if over > 0 {
            let keep = spine.len() - over;
            result = Some(self.too_deep(spine[keep]));
            spine.truncate(keep);
            chain.premise = false;
            chain.outcome = Some(Outcome::either(self.dirs()));
            // The unread head is the link that always runs.
            chain.cursor = Some(self.vars.mark());
        }
        let saved = self.depth;
        for (above, level) in spine.iter().enumerate().rev() {
            // The statements of a level are as deep as there are levels above it.
            self.depth = saved + above;
            // The level below (lowered already, or cut off) is this level's first child.
            result = self.list_level(*level, result, left_list(*level), &mut chain);
        }
        self.depth = saved;
        if let Some(m) = &mut chain.cursor
            && !(chain.all_and && chain.premise)
        {
            self.vars.forget_since(m);
        }
        if let Some(end) = chain.outcome.clone().and_then(Outcome::end) {
            self.set_dirs(end);
        }
        self.frame.outcome = chain.outcome;
        self.frame.before_last = chain.before_last.and_then(Outcome::end);
        result.unwrap_or_else(|| empty(self.span(n)))
    }

    /// Before a link of a chain: what earlier links set may not have happened when this
    /// one runs. In `a && P=x && $P` it did; after `||` or once the chain is over, not
    /// for certain.
    fn chain_link(&mut self, chain: &mut Chain, op: Option<&str>) {
        match op {
            Some("&&") if chain.all_and => return,
            Some("&&") => {}
            Some("||") => chain.all_and = false,
            _ => {}
        }
        if let Some(m) = &mut chain.cursor
            && !(chain.all_and && chain.premise)
        {
            self.vars.forget_since(m);
        }
        if !matches!(op, Some("&&" | "||")) {
            // After `;` the next link always runs.
            chain.cursor = None;
            chain.all_and = true;
            chain.premise = true;
        }
    }

    /// Lowers a link of a chain in the directory it starts in.
    fn chain_statement(
        &mut self,
        child: TsNode,
        op: Option<&str>,
        chain: &mut Chain,
    ) -> Option<Node> {
        let earlier = chain.outcome.take();
        let start = match (&earlier, op) {
            (Some(o), Some("&&")) => o.ok.all(),
            (Some(o), Some("||")) => o.fail.all(),
            (Some(o), _) => o.clone().end(),
            (None, _) => None,
        };
        if let Some(dirs) = start {
            self.set_dirs(dirs);
        }
        let start = self.dirs();
        let node = self.statement(child);
        if std::mem::take(&mut chain.piped) {
            // Its `cd` stays in the pipeline.
            self.set_dirs(start.clone());
            self.frame.outcome = None;
        }
        let join = |now: Outcome| match (earlier.clone(), op) {
            (Some(o), Some("&&")) => Outcome {
                ok: now.ok,
                fail: o.fail.or(now.fail),
            },
            (Some(o), Some("||")) => Outcome {
                ok: o.ok.or(now.ok),
                fail: now.fail,
            },
            _ => now,
        };
        chain.before_last = Some(join(Outcome::either(start)));
        chain.outcome = Some(join(self.take_outcome()));
        node
    }

    /// A link the flow already counts on to succeed: `cd DIR` and `pushd DIR` (the
    /// directory after `cd DIR && …` is DIR), and what can't fail (a plain assignment, a
    /// function definition). What `cd DIR && P=x && f() { …; }` sets stays after it.
    fn premise(&self, n: TsNode) -> bool {
        match n.kind() {
            "function_definition" => true,
            // Without expansions (`${U:?}`, `$((1/0))` fail), to a name that isn't
            // read-only.
            "variable_assignment" | "variable_assignments" => {
                let assignments = if n.kind() == "variable_assignment" {
                    vec![n]
                } else {
                    named_children(n)
                };
                assignments.iter().all(|a| {
                    a.kind() == "variable_assignment"
                        && a.child_by_field_name("name").is_some_and(|name| {
                            name.kind() == "variable_name"
                                && vars::trackable(self.text(name))
                                && !self.vflags.readonly.contains(self.text(name))
                        })
                        && a.child_by_field_name("value")
                            .is_none_or(|v| !self.text(v).contains(['$', '`']))
                })
            }
            // The builtin, not a function of that name.
            "command" => n.child_by_field_name("name").is_some_and(|k| {
                let name = self.text(k);
                matches!(name, "cd" | "pushd") && self.vars.function(name).is_none()
            }),
            _ => false,
        }
    }

    /// One level of a list: `left` (the level below, already lowered, whose node is
    /// `below`) joined with this level's own statements.
    fn list_level(
        &mut self,
        n: TsNode,
        left: Option<Node>,
        below: Option<TsNode>,
        chain: &mut Chain,
    ) -> Option<Node> {
        // Operators are anonymous children.
        let mut result = left;
        let mut op: Option<&str> = None;
        let children = all_children(n);
        // What comes before a `&` runs in the background.
        let background = children.iter().rposition(|k| k.kind() == "&");
        for (i, child) in children.into_iter().enumerate() {
            if below.is_some_and(|b| b.id() == child.id()) {
                continue;
            }
            match child.kind() {
                "&&" | "||" | ";" | "\n" => op = Some(child.kind()),
                "&" => {
                    // In the background: what it set stays there.
                    self.vars.forget_since(&mut chain.start.clone());
                    (self.cwd, self.dir_stack, self.oldpwd) = chain.dirs.clone();
                    chain.outcome = None;
                    if let Some(prev) = result.take() {
                        let span = prev.span();
                        result = Some(Node::Background {
                            body: Box::new(prev),
                            span,
                        });
                    }
                }
                _ if child.is_named() && child.kind() != "comment" => {
                    // After a `return` the rest of the body does not run.
                    if self.frame.returned {
                        break;
                    }
                    if result.is_some() {
                        self.chain_link(chain, op);
                    }
                    chain.premise &= self.premise(child);
                    // A `return` there may not run, or not in this shell.
                    let guard =
                        matches!(op, Some("&&" | "||")) || background.is_some_and(|b| i < b);
                    self.frame.guarded += usize::from(guard);
                    let node = self.chain_statement(child, op, chain);
                    self.frame.guarded -= usize::from(guard);
                    let Some(node) = node else {
                        continue;
                    };
                    if chain.cursor.is_none() {
                        chain.cursor = Some(self.vars.mark());
                    }
                    result = Some(match (result.take(), op.take()) {
                        (None, _) => node,
                        (Some(left), o) => {
                            let span = Span {
                                start: left.span().start,
                                end: node.span().end,
                            };
                            match o {
                                Some("||") => Node::Or {
                                    left: Box::new(left),
                                    right: Box::new(node),
                                    span,
                                },
                                Some("&&") => Node::And {
                                    left: Box::new(left),
                                    right: Box::new(node),
                                    span,
                                },
                                _ => Node::Seq {
                                    items: vec![left, node],
                                    span,
                                },
                            }
                        }
                    });
                }
                _ => {}
            }
        }
        result
    }

    fn pipeline(&mut self, n: TsNode, negated: bool) -> Node {
        let group = self.next_group();
        let mut stages = Vec::new();
        let mut negated = negated;
        let mut vars_mark = self.vars.mark();
        let mut c = n.walk();
        for child in n.children(&mut c) {
            match child.kind() {
                "!" => negated = true,
                _ if child.is_named() && child.kind() != "comment" => {
                    // Every stage runs in its own subshell: `cd` doesn't leak.
                    let saved = self.cwd.clone();
                    let saved_vars = self.vars.snapshot();
                    self.frame.piped = child.kind() == "list" && !stages.is_empty();
                    let stage = self.guarded(|s| s.deeper(STAGE, |s| s.stage(child, group)));
                    self.frame.piped = false;
                    // A list here is a tree-sitter quirk fixed below: most of its commands
                    // are not part of the pipeline, their `cd` does count.
                    let list = stage.as_ref().is_some_and(is_list);
                    if list
                        && child.next_named_sibling().is_some()
                        && let Some(dirs) = self.frame.before_last.take()
                    {
                        // Its last command is the first stage.
                        self.set_dirs(dirs);
                    }
                    if let Some(s) = stage {
                        stages.push(s);
                    }
                    if !list {
                        self.cwd = saved;
                        self.vars.restore_values(&saved_vars);
                    }
                }
                _ => {}
            }
        }
        // With `lastpipe` the last stage runs in this shell: what a stage set is not
        // known either way.
        self.vars.forget_since(&mut vars_mark);
        let span = self.span(n);
        // `! a | b`: tree-sitter-bash negates the first stage, bash the whole pipeline.
        if stages.len() > 1
            && matches!(&stages[0], Node::Pipeline { negated: true, stages: s, .. } if s.len() == 1)
            && let Node::Pipeline { stages: inner, .. } = stages.remove(0)
        {
            negated = true;
            stages.splice(0..0, inner);
            if let Node::Command(c) = &mut stages[0] {
                c.group = group;
            }
        }
        if stages.first().is_some_and(is_list) {
            return splice_pipeline(stages, group, negated, span);
        }
        if stages.len() > 1 && stages.last().is_some_and(is_list) {
            return splice_tail(stages, group, negated, span);
        }
        Node::Pipeline {
            group,
            stages,
            negated,
            span,
        }
    }

    /// A pipeline stage: a plain command joins the pipeline's group.
    fn stage(&mut self, n: TsNode, group: usize) -> Option<Node> {
        if let Some(prefix) = self.take_prefix(n) {
            return self.deeper(STATEMENT, |s| s.prefixed(n, prefix, Some(group)));
        }
        match n.kind() {
            "command" => Some(self.command(n, Some(group), Vec::new(), Vec::new())),
            "redirected_statement"
                if n.child_by_field_name("body")
                    .is_none_or(|b| b.kind() == "command") =>
            {
                Some(self.redirected_in(n, Some(group)))
            }
            // With the step of its header (see `behind_header`): one stage.
            "for_statement" | "c_style_for_statement" | "case_statement" => {
                let node = self.deeper(1, |s| s.statement(n))?;
                Some(if is_list(&node) {
                    Node::Group {
                        span: node.span(),
                        body: Box::new(node),
                        redirects: Vec::new(),
                    }
                } else {
                    node
                })
            }
            _ => self.statement(n),
        }
    }

    fn redirected(&mut self, n: TsNode) -> Node {
        self.redirected_in(n, None)
    }

    /// A statement with trailing redirects; `group` when it is a pipeline stage.
    fn redirected_in(&mut self, n: TsNode, group: Option<usize>) -> Node {
        // tree-sitter-bash puts a list's trailing redirect on the whole list; bash opens
        // it for the last command, after the ones before it ran: read when that command
        // is built, with the values of that time (see `statements_around`).
        let late = n
            .child_by_field_name("body")
            .filter(|b| b.kind() != "command" && !is_compound(b.kind()));
        if let Some(target) = late.and_then(trailing_target) {
            if !self.trailing.contains(&target.id()) {
                self.trailing.push(target.id());
            }
            let Some(node) = late.and_then(|b| self.statement(b)) else {
                self.forget_everything();
                return self.opaque(n);
            };
            return self.heredoc_line(n, node);
        }
        // Not on a command (`a && { …; } > $X`): read now, and again without values in
        // case the list before the last statement changed one they use.
        let before = late.map(|_| {
            let unread = self.unread_redirects(n);
            let state = (
                self.vars.mark(),
                self.vars.ifs_changed(),
                self.vflags.disabled,
            );
            (unread, state)
        });
        let (mut redirects, subst) = self.redirects_of(n);
        let Some(body) = n.child_by_field_name("body") else {
            // A bare redirect (`> file`): truncates or creates the file.
            let group = group.unwrap_or_else(|| self.next_group());
            return self.make_command(
                Vec::new(),
                Vec::new(),
                redirects,
                subst,
                Some(group),
                self.span(n),
            );
        };
        let node = if body.kind() == "command" {
            self.command(body, group, redirects, subst)
        } else if !subst.is_empty() && is_compound(body.kind()) {
            // A block or loop with a `<(…)` in its redirect: bash opens the redirect,
            // and starts what feeds it, before the body runs. Only a command can hold
            // substitutions, so they are background jobs in front of the block (which
            // is what they are); the sequence around both is two levels more.
            let jobs = self.deeper(2, |s| s.lower_substitutions(subst));
            let Some(mut node) = self.deeper(2, |s| s.statement(body)) else {
                self.forget_everything();
                return self.opaque(n);
            };
            attach_redirects(&mut node, redirects);
            self.behind_jobs(jobs, node, n)
        } else {
            // A list ending in something else than a command; a block.
            let extra = if subst.is_empty() { 0 } else { 2 };
            let Some(mut node) = self.deeper(extra, |s| s.statement(body)) else {
                self.forget_everything();
                return self.opaque(n);
            };
            let substitutions = self.deeper(extra, |s| s.lower_substitutions(subst));
            if let Some((unread, (mark, ifs, disabled))) = before {
                let mut c = n.walk();
                let names: Vec<&str> = n
                    .children_by_field_name("redirect", &mut c)
                    .flat_map(|r| vars::identifiers(self.text(r)).map(|(_, t)| t))
                    .collect();
                let changed = self.vflags.disabled != disabled
                    || self.vars.changed_since(&mark, ifs, |v| names.contains(&v));
                if changed {
                    redirects = unread;
                }
            }
            attach_redirects(&mut node, redirects);
            // The redirects (a heredoc among them) arrived after the command was built.
            if let Some(Node::Command(cmd)) = rightmost_command_mut(&mut node) {
                cmd.substitutions.extend(substitutions);
                if cmd.function_call.is_some() || self.counters.unread.contains(&cmd.id) {
                    // A function call or unread command: no program of that name runs.
                } else if cmd.inner.is_none() && cmd.embedded.is_none() {
                    self.specials(cmd);
                } else {
                    self.ssh_heredoc(cmd);
                }
                node
            } else if substitutions.is_empty() {
                node
            } else {
                // No command to hold them: they stay visible as jobs in front.
                self.behind_jobs(substitutions, node, n)
            }
        };
        self.heredoc_line(n, node)
    }

    /// tree-sitter-bash puts the rest of a heredoc's first line (`cat <<EOF > f && x`,
    /// `python - <<EOF 2>&1 | tail`) inside the heredoc node, sometimes as an error.
    /// Parses that rest again as `: <rest>` and puts the heredoc's command (the last
    /// command of `node`) in place of `:`.
    fn heredoc_line(&mut self, n: TsNode, mut node: Node) -> Node {
        let Some(heredoc) = named_children(n)
            .into_iter()
            .find(|k| k.kind() == "heredoc_redirect")
        else {
            return node;
        };
        let Some(start) = named_children(heredoc)
            .into_iter()
            .find(|k| k.kind() == "heredoc_start")
        else {
            return node;
        };
        let from = start.end_byte();
        let line_end = self.src[from..]
            .find('\n')
            .map_or(self.src.len(), |i| from + i);
        let rest = &self.src[from..line_end];
        if rest.trim().is_empty() {
            return node;
        }
        let code = format!(":{rest}");
        // On one line: no body was cut out in there.
        let (orig_from, orig_end) = (
            heredoc::start(self.cuts, from),
            heredoc::end(self.cuts, line_end),
        );
        let orig = format!(":{}", self.orig.get(orig_from..orig_end).unwrap_or(""));
        if orig.len() != code.len() {
            return node;
        }
        // Heredocs found before parsing that open in the rest of the line.
        let heredocs: Vec<Heredoc> = self
            .heredocs
            .iter()
            .filter(|h| (orig_from..orig_end).contains(&h.op))
            .map(|h| h.shifted_back(orig_from - 1))
            .collect();
        let Some(tree) = parse_tree(&code) else {
            return node;
        };
        if has_real_error(tree.root_node(), &code) {
            self.counters.error = true;
        }
        let leaf = if matches!(node, Node::Command(_)) {
            &mut node
        } else {
            match rightmost_command_mut(&mut node) {
                Some(leaf) => leaf,
                None => return node,
            }
        };
        let placeholder_span = Span {
            start: orig_from,
            end: orig_from,
        };
        let Node::Command(mut cmd) = std::mem::replace(leaf, empty(placeholder_span)) else {
            unreachable!("rightmost_command_mut returns commands");
        };
        if cmd.argv.is_empty() {
            // `P=new <<EOF 2>&1 cmd`: the rest may hold the command, and the assignments
            // were its prefix, not the shell's: their old value is gone.
            for a in &cmd.env {
                self.forget_var(&a.name);
            }
        }
        // `:` stands on the byte before `rest`; spans starting there are fixed below.
        let (offset, fixed_span) = match self.fixed_span {
            Some(s) => (0, Some(s)),
            None => (
                self.offset + heredoc::start(self.joins, orig_from - 1),
                None,
            ),
        };
        let joins = heredoc::compose(&[], self.joins, orig_from - 1);
        let seen = self
            .scanned
            .iter()
            .map(|s| s.start)
            .filter(|s| (orig_from..orig_end).contains(s));
        self.scanned_taken.extend(seen);
        let mut lower = Lower {
            src: &code,
            orig: &orig,
            cuts: &[],
            heredocs: &heredocs,
            prefixes: &[],
            prefixes_taken: Default::default(),
            scanned: &[],
            scanned_taken: Default::default(),
            written: &orig,
            joins: &joins,
            offset,
            fixed_span,
            counters: &mut *self.counters,
            cwd: self.cwd.clone(),
            dir_stack: self.dir_stack.clone(),
            oldpwd: self.oldpwd.clone(),
            depth: self.depth + 1,
            // The rest of the line runs in this shell: it shares the variables.
            vars: std::mem::take(&mut self.vars),
            vflags: std::mem::take(&mut self.vflags),
            in_function: self.in_function,
            frame: std::mem::take(&mut self.frame),
            masked: Default::default(),
            masking: false,
            in_declaration: false,
            trailing: Vec::new(),
            fd_words: FdWords::default(),
            unread: Unread::default(),
            pending: Pending::default(),
            nested_environ: None,
        };
        let mut rest_node = lower.program(tree.root_node());
        let (cwd, dir_stack, oldpwd) = (lower.cwd, lower.dir_stack, lower.oldpwd);
        self.vars = lower.vars;
        self.vflags = lower.vflags;
        self.frame = lower.frame;
        let Some(slot) = leftmost_command_mut(&mut rest_node) else {
            *leaf = Node::Command(cmd);
            return node;
        };
        if let Node::Command(placeholder) = slot {
            // Words after the heredoc (`grep <<EOF -i foo`) are arguments too.
            cmd.argv.extend(placeholder.argv.drain(1..));
            cmd.redirects.append(&mut placeholder.redirects);
            cmd.substitutions.append(&mut placeholder.substitutions);
            cmd.group = placeholder.group;
            cmd.span.end = cmd.span.end.max(placeholder.span.end);
        }
        let cmd_start = cmd.span.start;
        *slot = Node::Command(cmd);
        fix_spine_start(&mut rest_node, cmd_start);
        self.cwd = cwd;
        self.dir_stack = dir_stack;
        self.oldpwd = oldpwd;
        *leaf = rest_node;
        node
    }

    /// Trailing redirects and the `$(…)` / `<(…)` inside them. Words after a target
    /// (`> f more`) are not read here (see [`Lower::statements_around`]): the
    /// flow is not complete when `n` has no command for them.
    fn redirects_of<'t>(&mut self, n: TsNode<'t>) -> (Vec<Redirect>, Vec<TsNode<'t>>) {
        let mut out = Vec::new();
        let mut subst = Vec::new();
        let mut c = n.walk();
        for child in n.children_by_field_name("redirect", &mut c) {
            if child.kind() == "file_redirect" && destinations(child).len() > 1 {
                let target = n
                    .child_by_field_name("body")
                    .filter(|_| n.kind() == "redirected_statement")
                    .and_then(trailing_target);
                match target {
                    Some(t) if !self.trailing.contains(&t.id()) => self.trailing.push(t.id()),
                    Some(_) => {}
                    // A syntax error after a block; on a declaration (`export A=1 2>&1
                    // B=2`) more names, not read: any variable may have changed.
                    None => {
                        self.counters.error = true;
                        self.forget_everything();
                    }
                }
            }
            out.extend(self.redirect_of_statement(child, &mut subst));
        }
        (out, subst)
    }

    /// The redirects of statement `n` with their words as written (no values).
    fn unread_redirects(&mut self, n: TsNode) -> Vec<Redirect> {
        self.vflags.suspended += 1;
        let mut c = n.walk();
        let out = n
            .children_by_field_name("redirect", &mut c)
            .filter_map(|r| self.redirect(r))
            .collect();
        self.vflags.suspended -= 1;
        out
    }

    /// A redirect of a statement, and the `$(…)` / `<(…)` in it.
    fn redirect_of_statement<'t>(
        &mut self,
        r: TsNode<'t>,
        subst: &mut Vec<TsNode<'t>>,
    ) -> Option<Redirect> {
        self.risky(r);
        if r.kind() == "heredoc_redirect" {
            // The rest of the heredoc line is parsed again by `heredoc_line`.
            for body in named_children(r)
                .into_iter()
                .filter(|k| k.kind() == "heredoc_body")
            {
                self.collect_subst(body, subst);
            }
        } else {
            self.collect_subst(r, subst);
        }
        self.redirect(r)
    }

    fn for_loop(&mut self, n: TsNode) -> Node {
        let span = self.span(n);
        let variable = n
            .child_by_field_name("variable")
            .map(|v| self.text(v).to_string());
        let items = {
            let mut c = n.walk();
            let values: Vec<TsNode> = n.children_by_field_name("value", &mut c).collect();
            let has_in = {
                let mut c = n.walk();
                n.children(&mut c).any(|k| k.kind() == "in")
            };
            if has_in {
                values.iter().for_each(|v| self.risky(*v));
                let mut items = Vec::new();
                for (v, rest) in glued(&values) {
                    match self.all_args(v).filter(|_| rest.is_empty()) {
                        Some(words) => items.extend(words),
                        None => items.push(self.glued_word(v, &rest)),
                    }
                }
                for w in &mut items {
                    self.mark_braces(w);
                }
                Some(items)
            } else if let Some(all) = self.vars.params().all().filter(|_| {
                !self.vflags.disabled && self.in_function == 0 && self.vflags.suspended == 0
            }) {
                // `for x; do`: the arguments.
                Some(all.iter().map(|a| self.word_from_text(a, span)).collect())
            } else {
                Some(vec![Word {
                    text: "\"$@\"".into(),
                    dynamic: true,
                    glob: false,
                    braces: false,
                    quoted: true,
                    span,
                }])
            }
        };
        // The items are expanded once, before the first round.
        let mut subst = Vec::new();
        {
            let mut c = n.walk();
            let values: Vec<TsNode> = n.children_by_field_name("value", &mut c).collect();
            for v in values {
                self.collect_subst(v, &mut subst);
            }
        }
        let mark = self.vars.mark();
        let ifs = self.loop_start(n);
        if let Some(v) = &variable {
            self.forget_var(v);
        }
        let body = self.guarded(|s| {
            n.child_by_field_name("body")
                .map(|b| s.body(b))
                .unwrap_or_else(|| empty(span))
        });
        self.loop_end(mark, ifs);
        if let Some(v) = &variable {
            self.forget_var(v);
        }
        let node = Node::Loop {
            kind: LoopKind::For,
            variable,
            items,
            condition: None,
            body: Box::new(body),
            redirects: Vec::new(),
            span,
        };
        self.behind_header(n, subst, node)
    }

    fn while_loop(&mut self, n: TsNode) -> Node {
        let span = self.span(n);
        let kind = {
            let mut c = n.walk();
            if n.children(&mut c).any(|k| k.kind() == "until") {
                LoopKind::Until
            } else {
                LoopKind::While
            }
        };
        let cond_nodes: Vec<TsNode> = {
            let mut c = n.walk();
            n.children_by_field_name("condition", &mut c).collect()
        };
        let mark = self.vars.mark();
        let ifs = self.loop_start(n);
        let (condition, body) = self.guarded(|s| {
            let condition = s.statement_list(&cond_nodes, &[], span);
            let body = n
                .child_by_field_name("body")
                .map(|b| s.body(b))
                .unwrap_or_else(|| empty(span));
            (condition, body)
        });
        self.loop_end(mark, ifs);
        Node::Loop {
            kind,
            variable: None,
            items: None,
            condition: Some(Box::new(condition)),
            body: Box::new(body),
            redirects: Vec::new(),
            span,
        }
    }

    fn if_statement(&mut self, n: TsNode) -> Node {
        let span = self.span(n);
        let mut branches = Vec::new();
        let mut else_body = None;
        let children = all_children(n);
        let (cond, body, rest) = split_if(&children);
        // Only one branch runs: each starts where its condition left the shell.
        let before = self.dirs();
        let mut end = None;
        // Values set in one branch are not known in the next one, nor after the `if`.
        let mut vars_mark = self.vars.mark();
        self.depth += BRANCH;
        self.frame.guarded += 1;
        let (branch, mut otherwise) = self.if_branch(&cond, &body, span, &mut end);
        branches.push(branch);
        for clause in rest {
            let kids = all_children(clause);
            match clause.kind() {
                "elif_clause" => {
                    self.set_dirs(otherwise.clone().unwrap_or_else(|| before.clone()));
                    self.vars.forget_since(&mut vars_mark);
                    let (c, b, _) = split_if(&kids);
                    let (branch, failed) = self.if_branch(&c, &b, span, &mut end);
                    branches.push(branch);
                    otherwise = failed;
                }
                "else_clause" => {
                    self.set_dirs(otherwise.take().unwrap_or_else(|| before.clone()));
                    self.vars.forget_since(&mut vars_mark);
                    else_body = Some(Box::new(self.statement_list(
                        &kids,
                        &["else"],
                        self.span(clause),
                    )));
                    end = either_dirs(end, self.branch_end());
                }
                _ => {}
            }
        }
        self.depth -= BRANCH;
        self.frame.guarded -= 1;
        // Which branch ran is unknown: the directory only if they agree.
        self.after_branches(either_dirs(end, otherwise), before);
        self.vars.forget_since(&mut vars_mark);
        Node::If {
            branches,
            else_body,
            span,
        }
    }

    /// A condition and what runs when it succeeds. Adds the end of that to `end` and
    /// returns where the shell is when the condition failed.
    fn if_branch(
        &mut self,
        condition: &[TsNode],
        body: &[TsNode],
        span: Span,
        end: &mut Option<Dirs>,
    ) -> (IfBranch, Option<Dirs>) {
        self.frame.outcome = None;
        let condition = self.statement_list(condition, &[], span);
        let Outcome { ok, fail } = self.take_outcome();
        if let Some(dirs) = ok.all() {
            self.set_dirs(dirs);
        }
        let body = self.statement_list(body, &[], span);
        *end = either_dirs(end.take(), self.branch_end());
        (IfBranch { condition, body }, fail.all())
    }

    fn case_statement(&mut self, n: TsNode) -> Node {
        let span = self.span(n);
        if let Some(v) = n.child_by_field_name("value") {
            self.risky(v);
        }
        let subject = n
            .child_by_field_name("value")
            .map_or_else(|| self.word_from_text("", span), |v| self.word(v));
        let mut subst = Vec::new();
        if let Some(v) = n.child_by_field_name("value") {
            self.collect_subst(v, &mut subst);
        }
        let mut arms = Vec::new();
        let before = self.dirs();
        // Where the shell is after the arms that end the `case`, and where the ones that
        // go on (`;&`, `;;&`) may take it into a later one.
        let mut end = None;
        let mut goes_on: Option<Dirs> = None;
        let mut catch_all = false;
        let mut vars_mark = self.vars.mark();
        self.depth += BRANCH;
        self.frame.guarded += 1;
        for item in named_children(n) {
            self.set_dirs(before.clone());
            if let Some(dirs) = either_dirs(Some(before.clone()), goes_on.clone()) {
                self.set_dirs(dirs);
            }
            self.vars.forget_since(&mut vars_mark);
            // The patterns are expanded in turn until one matches (`$((P=2)))`).
            if item.kind() == "case_item" {
                let mut c = item.walk();
                let patterns: Vec<TsNode> = item.children_by_field_name("value", &mut c).collect();
                for p in patterns {
                    self.risky(p);
                    self.collect_subst(p, &mut subst);
                }
            }
            if item.kind() != "case_item" {
                continue;
            }
            let mut patterns = Vec::new();
            let mut body_nodes = Vec::new();
            let mut arm_end = ArmEnd::Break;
            let mut seen_paren = false;
            let mut c = item.walk();
            for (i, k) in item.children(&mut c).enumerate() {
                let field = item.field_name_for_child(i as u32);
                if !seen_paren {
                    if k.kind() == ")" {
                        seen_paren = true;
                    } else if field == Some("value") {
                        patterns.push(self.text(k).to_string());
                    }
                    continue;
                }
                match k.kind() {
                    ";&" => arm_end = ArmEnd::NextArm,
                    ";;&" => arm_end = ArmEnd::NextMatch,
                    ";;" => {}
                    _ if field == Some("termination") => {}
                    _ => body_nodes.push(k),
                }
            }
            catch_all |= patterns.iter().any(|p| p == "*");
            self.frame.outcome = None;
            let body = if body_nodes.iter().any(|k| k.is_named()) {
                Some(self.statement_list(&body_nodes, &[], self.span(item)))
            } else {
                None
            };
            let after = self.branch_end();
            match arm_end {
                ArmEnd::Break => end = either_dirs(end, after),
                ArmEnd::NextArm => goes_on = after,
                ArmEnd::NextMatch => goes_on = either_dirs(goes_on, after),
            }
            arms.push(CaseArm {
                patterns,
                body,
                end: arm_end,
            });
        }
        self.depth -= BRANCH;
        self.frame.guarded -= 1;
        // The last arm may go on too, and no arm may match.
        end = either_dirs(end, goes_on);
        if !catch_all {
            end = either_dirs(end, Some(before.clone()));
        }
        self.after_branches(end, before);
        self.vars.forget_since(&mut vars_mark);
        let node = Node::Case {
            subject,
            arms,
            span,
        };
        self.behind_header(n, subst, node)
    }

    // ---------------------------------------------------------------- commands

    fn command<'t>(
        &mut self,
        n: TsNode<'t>,
        group: Option<usize>,
        extra_redirects: Vec<Redirect>,
        extra_subst: Vec<TsNode<'t>>,
    ) -> Node {
        let span = self.span(n);
        self.risky(n);
        let children = all_children(n);
        let Some(parts) = assignment_parts(&children, self.src) else {
            return self.simple_command(
                &children,
                span,
                group,
                extra_redirects,
                extra_subst,
                Some(n),
            );
        };
        if parts.len() == 1 {
            // `P=new > out.txt` alone: the grammar adds a missing command name.
            let kids = &children[parts[0].clone()];
            return self.simple_command(kids, span, group, extra_redirects, extra_subst, Some(n));
        }
        if self.depth + 2 > MAX_DEPTH || !splits_in_place(n) {
            // The sequence doesn't fit, or doesn't belong where the grammar put it: read
            // as the grammar has it, not complete, and nothing known after it.
            self.counters.error = true;
            self.forget_everything();
            return self.simple_command(
                &children,
                span,
                group,
                extra_redirects,
                extra_subst,
                Some(n),
            );
        }
        // The commands are a sequence: two levels more when it is an item of another.
        self.deeper(2, |s| {
            let last = parts.len() - 1;
            let mut extra = Some((group, extra_redirects, extra_subst));
            let mut items = Vec::new();
            for (i, range) in parts.into_iter().enumerate() {
                let kids = &children[range];
                let (Some(first), Some(end)) = (kids.first(), kids.last()) else {
                    continue;
                };
                let part_span = s.span_of(s.start(*first), s.end(*end));
                let (g, r, x) = extra.take_if(|_| i == last).unwrap_or_default();
                let tail = (i == last).then_some(n);
                items.push(s.simple_command(kids, part_span, g, r, x, tail));
            }
            Node::Seq { items, span }
        })
    }

    /// A command from `children` (all children of a command node, or a part of them
    /// [`assignment_parts`] found). `tail`: the command node, when this is its last
    /// part: what tree-sitter-bash left after it belongs to this command.
    #[allow(clippy::too_many_arguments)]
    fn simple_command<'t>(
        &mut self,
        children: &[TsNode<'t>],
        span: Span,
        group: Option<usize>,
        extra_redirects: Vec<Redirect>,
        extra_subst: Vec<TsNode<'t>>,
        tail: Option<TsNode<'t>>,
    ) -> Node {
        let mut env = Vec::new();
        let mut argv = Vec::new();
        let mut redirects = Vec::new();
        let mut subst_nodes = Vec::new();
        let mut tildes = Vec::new();
        // tree-sitter-bash reads `P=y > f && echo $P` as one command with an error in it:
        // what is in there is not certain.
        if children.iter().any(|k| k.is_error()) {
            self.forget_everything();
        }
        let words = glued(children);
        // `P=x > f`: assignments without a command set the shell's variables, before
        // the redirect is opened. Not followed: forgotten.
        let named = words
            .iter()
            .any(|(head, _)| is_word_node(*head) && !self.text(*head).is_empty());
        // `X=$a-$b.c cmd`: the grammar's command name is the end of the value.
        let mut name_in_value = false;
        let outer = std::mem::take(&mut self.masked);
        for (child, rest) in &words {
            let child = *child;
            match child.kind() {
                "variable_assignment" => {
                    // The assignments of a prefix see the ones before them, not the old
                    // value; the command's words see the old value.
                    self.masking = true;
                    let mut a = self.assignment(child);
                    if let Some((first, more)) = rest.split_first() {
                        name_in_value |= rest.iter().any(|k| k.kind() == "command_name");
                        match &mut a.value {
                            Some(v) => rest.iter().for_each(|k| self.glue(v, *k)),
                            None => a.value = Some(self.glued_word(*first, more)),
                        }
                    }
                    self.masking = false;
                    if named {
                        self.masked.insert(a.name.clone());
                    } else {
                        self.forget_var(&a.name);
                    }
                    env.push(a);
                }
                k if k.ends_with("redirect") => {
                    let mut redirect = self.redirect(child);
                    let mut words = self.redirect_words(child);
                    let word_tildes = self.redirect_word_tildes(child, &words);
                    if let Some((first, more)) = rest.split_first() {
                        // `>$a-$b.log Y=1 cmd`: the name is the end of the target.
                        name_in_value |= rest.iter().any(|k| k.kind() == "command_name");
                        let target = redirect.as_mut().map(|r| &mut r.target);
                        match (words.last_mut(), target) {
                            (Some(w), _) | (None, Some(Some(w))) => {
                                rest.iter().for_each(|k| self.glue(w, *k));
                            }
                            (None, Some(t @ None)) => *t = Some(self.glued_word(*first, more)),
                            (None, None) => {
                                argv.push(self.glued_word(*first, more));
                                // Glued onto a redirect: not read word by word.
                                tildes.push(Some(Tilde::Unknown));
                            }
                        }
                    }
                    redirects.extend(redirect);
                    // The last word got more glued onto it: its `~` is still read so.
                    tildes.extend(word_tildes);
                    argv.extend(words);
                }
                "comment" => continue,
                // `cat 0< f`: the descriptor of the redirect after it.
                _ if rest.is_empty() && self.fd_words.words.contains(&child.id()) => continue,
                _ if child.is_named() => {
                    let words = match self.all_args(child).filter(|_| rest.is_empty()) {
                        Some(words) => words,
                        None => vec![self.glued_word(child, rest)],
                    };
                    // How bash reads a `~` in front: from the word as written here.
                    let end = rest.last().unwrap_or(&child).end_byte();
                    let raw = self.between(child.start_byte(), end);
                    tildes.extend(words.iter().map(|w| word_tilde(&w.text, raw)));
                    argv.extend(words);
                }
                _ => continue,
            }
            self.collect_subst(child, &mut subst_nodes);
            for k in rest {
                self.collect_subst(*k, &mut subst_nodes);
            }
        }
        self.masked = outer;
        // `{`, `for`, … as the name of a command, a `( … )` among its words: a block the
        // grammar did not see.
        let block = children.iter().any(|k| k.kind() == "subshell")
            || words
                .iter()
                .find(|(head, _)| is_word_node(*head) && !self.text(*head).is_empty())
                .is_some_and(|(head, _)| RESERVED.contains(&self.text(*head)));
        if block {
            self.counters.error = true;
            self.unknown_call();
        }
        // `X=$a-$b.c Y=1 cmd`: `Y=1` is an assignment, not the command. Not read: it
        // may set any variable.
        if name_in_value && argv.first().is_some_and(|w| looks_like_assignment(&w.text)) {
            self.counters.error = true;
            self.forget_all();
        }
        if let Some(n) = tail {
            if !argv.is_empty()
                && let Some(dash) = self.dropped_dash(n)
            {
                argv.push(dash);
                tildes.push(None);
            }
            let (late, words, word_tildes, subst) = self.statements_around(n);
            argv.extend(words);
            tildes.extend(word_tildes);
            redirects.extend(extra_redirects);
            redirects.extend(late);
            subst_nodes.extend(extra_subst);
            subst_nodes.extend(subst);
        } else {
            redirects.extend(extra_redirects);
            subst_nodes.extend(extra_subst);
        }
        let group = group.unwrap_or_else(|| self.next_group());
        self.pending = Pending {
            unread: tail.is_some_and(|t| self.unread.commands.contains(&t.id())),
            tildes,
        };
        self.make_command(argv, env, redirects, subst_nodes, Some(group), span)
    }

    /// `node` with the commands feeding its redirect as background jobs in front of it.
    fn behind_jobs(&self, jobs: Vec<Node>, node: Node, n: TsNode) -> Node {
        let mut items: Vec<Node> = jobs
            .into_iter()
            .map(|job| Node::Background {
                span: job.span(),
                body: Box::new(job),
            })
            .collect();
        items.push(node);
        Node::Seq {
            items,
            span: self.span(n),
        }
    }

    /// tree-sitter-bash leaves a lone `-` right before a heredoc or a redirect with a
    /// descriptor out of the tree (`python3 - <<EOF`, `cat - 2>&1`): the word after the
    /// command `n`, if it is one.
    fn dropped_dash(&self, n: TsNode) -> Option<Word> {
        let rest = self.src.get(n.end_byte()..)?;
        let after = rest.trim_start_matches([' ', '\t']);
        let gap = rest.len() - after.len();
        let tail = after.strip_prefix('-')?;
        let next = tail.trim_start_matches([' ', '\t']);
        let numbered = next
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .starts_with(['<', '>'])
            && next.starts_with(|c: char| c.is_ascii_digit());
        if gap == 0 || next.len() == tail.len() || !(next.starts_with("<<") || numbered) {
            return None;
        }
        let start = self.end(n) + gap;
        Some(Word {
            text: "-".into(),
            dynamic: false,
            glob: false,
            braces: false,
            quoted: false,
            span: self.span_of(start, start + 1),
        })
    }

    fn make_command(
        &mut self,
        argv: Vec<Word>,
        env: Vec<Assignment>,
        redirects: Vec<Redirect>,
        subst_nodes: Vec<TsNode>,
        group: Option<usize>,
        span: Span,
    ) -> Node {
        // Taken before the substitutions are lowered: their commands are others.
        let pending = std::mem::take(&mut self.pending);
        let id = self.next_id();
        let group = group.unwrap_or_else(|| self.next_group());
        let substitutions = self.lower_substitutions(subst_nodes);
        self.finish_command(
            id,
            group,
            argv,
            env,
            redirects,
            substitutions,
            span,
            pending,
        )
    }

    /// A command whose `$(…)` are lowered already.
    #[allow(clippy::too_many_arguments)]
    fn finish_command(
        &mut self,
        id: usize,
        group: usize,
        argv: Vec<Word>,
        env: Vec<Assignment>,
        redirects: Vec<Redirect>,
        substitutions: Vec<Node>,
        span: Span,
        pending: Pending,
    ) -> Node {
        let declaration = std::mem::take(&mut self.in_declaration);
        let (mut argv, mut redirects) = (argv, redirects);
        let mut tildes = pending.tildes;
        if tildes.len() != argv.len() {
            // Not read word by word (a declaration, a test).
            tildes.clear();
        }
        self.descriptor_words(&mut argv, &mut redirects, &mut tildes);
        let built = argv.len();
        let mut cmd = Command {
            id,
            group,
            argv,
            wrappers: Vec::new(),
            env,
            redirects,
            substitutions,
            embedded: None,
            inner: None,
            function_call: None,
            cwd: self.cwd.clone(),
            op: None,
            span,
        };
        // Words bash expands into several by their braces (not in `[[ ]]`).
        if cmd.argv.first().is_none_or(|w| w.text != "[[") {
            for w in &mut cmd.argv {
                self.mark_braces(w);
            }
        }
        // `$P` with `P='f /x'`, `f` a function: the call is `f /x …`.
        if let Some(first) = cmd.argv.first().filter(|w| w.dynamic)
            && let Some(fields) = self.split_fields(first)
            && self.vars.function(&fields[0]).is_some()
        {
            let span = first.span;
            let words = fields.into_iter().map(|f| self.word_from_text(&f, span));
            cmd.argv.splice(0..1, words);
            tildes.clear();
        }
        let known = !tildes.is_empty();
        let marked: Vec<(usize, String, Tilde)> = tildes
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.map(|t| (i, cmd.argv[i].text.clone(), t)))
            .collect();
        // A function of the flow shadows a wrapper of that name (`sudo() { …; }`).
        let time_keyword = self.time_keyword(&cmd);
        // `alias ls=…; ls`: which command that is is not known.
        let renamed = self.vars.environ().has_renamed()
            && cmd
                .argv
                .first()
                .is_some_and(|w| self.vars.environ().is_renamed(&w.text));
        let foreign = unwrap_wrappers_until(
            &mut cmd,
            |name| self.vars.function(name).is_some(),
            time_keyword,
        );
        self.keep_environ(&cmd);
        let tildes = self.place_tildes(&mut cmd, built, &marked, known);
        if foreign && !pending.unread && !renamed {
            // `npx ls`: a package of any code, which changes nothing in this shell.
            self.counters.unread.insert(cmd.id);
            return Node::Command(Box::new(cmd));
        }
        if pending.unread || renamed {
            // A word tree-sitter-bash can't read: what the command is, does and changes
            // is not known (a `cd`, an assignment, a function call alike).
            self.unknown_call();
            self.counters.unread.insert(cmd.id);
            return Node::Command(Box::new(cmd));
        }
        match self.called(&cmd).filter(|_| !declaration) {
            None => {
                self.specials(&mut cmd);
                self.track_cwd(&cmd, &tildes);
                // `cat '~/notes.txt'`: a folder named `~` (see `annotate`).
                let literal: Vec<usize> = (0..cmd.argv.len())
                    .filter(|&i| tildes.get(i) == Some(&Some(Tilde::Literal)))
                    .collect();
                if !literal.is_empty() {
                    self.counters.literal_tildes.insert(cmd.id, literal);
                }
                // `rm "$X"~/x`, `rm ~{'',/x}`: where the file is is not known, nor what
                // the command does there (`cd` knows: the directory is unknown).
                let unknown = tildes.iter().skip(1).any(|t| *t == Some(Tilde::Unknown));
                if unknown && !matches!(cmd.name(), Some("cd" | "pushd")) {
                    self.counters.unread.insert(cmd.id);
                }
                if !declaration {
                    self.effects(&cmd);
                }
                if self.frame.in_call && self.in_function == 0 && is_return(&cmd) {
                    let certain = self.certain_return(&cmd);
                    self.returning(certain);
                }
            }
            Some((name, defined)) => {
                let (followed, definition) = match defined {
                    Defined::Known(f) => (self.call(&mut cmd, &f), Some(f.span)),
                    Defined::Uncertain => (false, None),
                };
                if !followed {
                    self.unknown_call();
                }
                cmd.function_call = Some(FunctionCall {
                    name,
                    followed,
                    definition,
                });
            }
        }
        Node::Command(Box::new(cmd))
    }

    /// Keeps the variables exported now for `cmd` ([`Counters::environs`]), with the `PATH`
    /// in front of it.
    fn keep_environ(&mut self, cmd: &Command) {
        if cmd.argv.is_empty() {
            return;
        }
        let mut environ = std::rc::Rc::clone(self.vars.environ());
        for a in own_env(cmd).iter().filter(|a| a.name == "PATH") {
            let vars = &self.vars;
            std::rc::Rc::make_mut(&mut environ).set("PATH", a.value.clone(), |n| vars.was_set(n));
        }
        if !environ.is_empty() {
            self.counters.environs.insert(cmd.id, environ);
        }
    }

    /// What the command name of `cmd` means when the flow defines a function of that
    /// name: `f`, `time f`, `! f` call it; `command f`, `builtin f` and the other
    /// wrappers (`sudo`, `env`, `xargs`, `exec`, …) run a program of that name. A name
    /// only known at runtime may be any function.
    fn called(&self, cmd: &Command) -> Option<(Option<String>, Defined)> {
        let first = cmd.argv.first()?;
        let name = if first.dynamic {
            match self.split_name(first) {
                Some(name) => name,
                None => {
                    return self
                        .vars
                        .has_functions()
                        .then_some((None, Defined::Uncertain));
                }
            }
        } else {
            first.text.clone()
        };
        let defined = self.vars.function(&name)?;
        // A body lowered for its definition: which functions there are when it runs is
        // not known.
        let defined = if self.in_function > 0 {
            &Defined::Uncertain
        } else {
            defined
        };
        if cmd.wrappers.is_empty() {
            return Some((Some(name), defined.clone()));
        }
        // `time` is a keyword only at the start of the command (`X=1 time f` runs the
        // program `time`) and as written (not `/usr/bin/time`).
        let keyword = cmd.env.is_empty()
            && cmd.wrappers.iter().all(|w| {
                w.name == "time"
                    && w.args
                        .iter()
                        .all(|a| matches!(a.text.as_str(), "-p" | "--"))
            });
        if !keyword {
            return None;
        }
        match self.time_keyword(cmd) {
            Some(true) => Some((Some(name), defined.clone())),
            Some(false) => None,
            None => Some((Some(name), Defined::Uncertain)),
        }
    }

    /// Whether a `time` in front of the command is the bash keyword: written as `time` at
    /// the start of the command (`X=1 time f`, `\time` and `/usr/bin/time` run the
    /// program). `None` in nested code that doesn't map onto the source.
    fn time_keyword(&self, cmd: &Command) -> Option<bool> {
        if !cmd.env.is_empty() {
            return Some(false);
        }
        if self.fixed_span.is_some() {
            return None;
        }
        let written = self.orig.get(self.position(cmd.span.start)?..)?;
        Some(written.starts_with("time") && written[4..].starts_with([' ', '\t']))
    }

    /// The command name `$P` stands for when the value of P is known but splits into
    /// several words (`P="docker exec db psql"; $P -c …`): its first word.
    fn split_name(&self, w: &Word) -> Option<String> {
        let value = self.split_value(w)?;
        let first = value.split([' ', '\t', '\n']).find(|f| !f.is_empty())?;
        (!first.contains(['*', '?', '[', '~'])).then(|| first.to_string())
    }

    /// The words `$P` splits into when its value is known: each a plain word (no glob,
    /// no `~`, which bash doesn't expand there).
    fn split_fields(&self, w: &Word) -> Option<Vec<String>> {
        let fields: Vec<String> = self
            .split_value(w)?
            .split([' ', '\t', '\n'])
            .filter(|f| !f.is_empty())
            .map(str::to_string)
            .collect();
        (!fields.is_empty() && fields.iter().all(|f| !f.contains(['*', '?', '[', '~'])))
            .then_some(fields)
    }

    /// The known value of a word that is just `$P` / `${P}`, when it splits on blanks.
    fn split_value(&self, w: &Word) -> Option<std::rc::Rc<str>> {
        let name = w
            .text
            .strip_prefix("${")
            .and_then(|t| t.strip_suffix('}'))
            .or_else(|| w.text.strip_prefix('$'))?;
        if !vars::trackable(name)
            || self.vflags.disabled
            || self.in_function > 0
            || self.vflags.suspended > 0
            || self.vars.ifs_changed()
            || self.vflags.ifs_loops > 0
        {
            return None;
        }
        self.vars.get(name).cloned()
    }

    /// Lowers the body of `f` for the call `cmd`, in this shell, as the command's inner
    /// flow: with the variables and directory of now and the call's arguments as `$1`,
    /// `$2`, …; what it changes stays (but its locals and arguments). False when the call
    /// is not followed: past a limit, or when the body doesn't parse alone.
    fn call(&mut self, cmd: &mut Command, f: &Function) -> bool {
        // Room for the inner flow and a statement in it.
        if self.depth + 1 + 2 * STATEMENT > MAX_DEPTH
            || self.counters.called + f.text.len() > CALL_BUDGET
            || self.counters.calls_followed >= MAX_CALLS
        {
            return false;
        }
        // Charged before anything can fail: a definition that doesn't parse alone costs
        // its parse at every call.
        self.counters.called += f.text.len();
        self.counters.calls_followed += 1;
        let joined = heredoc::join_lines(&f.text);
        let prepared = heredoc::prepare(&joined.text);
        let Some(tree) = parse_tree(&prepared.text) else {
            return false;
        };
        let root = tree.root_node();
        let def = named_children(root);
        let [def] = def.as_slice() else {
            return false;
        };
        if def.kind() != "function_definition"
            || has_real_error(root, &prepared.text)
            || !prepared.complete()
            || !joined.complete
        {
            return false;
        }
        let name = cmd.argv[0].text.clone();
        let (args, exact) = self.call_args(&cmd.argv[1..]);
        // To go back to when the body doesn't fit after all.
        let before = (
            self.counters.next_id,
            self.counters.next_group,
            self.counters.error,
        );
        let snapshot = self.vars.snapshot();
        let vflags = self.vflags.clone();
        let dirs = self.dirs();
        // `X=1 f`: the body sees X; afterwards its value is not certain.
        let environ = self.vars.keep_environ();
        for a in &cmd.env {
            self.prefix_for_call(a);
            if self.vars.environ().exports(&a.name) {
                self.vars.export(&a.name, a.value.clone());
            }
        }
        let caller = self
            .vars
            .swap_params(self.vars.params().call(&name, args, exact));
        let (offset, fixed_span) = match f.fixed_span {
            Some(s) => (0, Some(s)),
            None => (f.offset, None),
        };
        let mut lower = Lower {
            src: &prepared.text,
            orig: &joined.text,
            cuts: &prepared.cuts,
            heredocs: &prepared.heredocs,
            prefixes: &prepared.prefixes,
            prefixes_taken: Default::default(),
            scanned: &prepared.substitutions,
            scanned_taken: Default::default(),
            written: &f.text,
            joins: &joined.cuts,
            offset,
            fixed_span,
            counters: &mut *self.counters,
            cwd: self.cwd.clone(),
            dir_stack: self.dir_stack.clone(),
            oldpwd: self.oldpwd.clone(),
            depth: self.depth + 1,
            // The same shell.
            vars: std::mem::take(&mut self.vars),
            vflags: std::mem::take(&mut self.vflags),
            in_function: 0,
            frame: Frame {
                in_call: true,
                ..Frame::default()
            },
            masked: Default::default(),
            masking: false,
            in_declaration: false,
            trailing: Vec::new(),
            fd_words: FdWords::default(),
            unread: Unread::default(),
            pending: Pending::default(),
            nested_environ: None,
        };
        lower.fd_words = FdWords::find(root, &prepared.text);
        lower.unread = Unread::find(root, &prepared.text);
        let span = lower.span(*def);
        let body = lower.function_body(*def, span);
        let frame = std::mem::take(&mut lower.frame);
        let end = (lower.cwd, lower.dir_stack, lower.oldpwd);
        self.vars = lower.vars;
        self.vflags = lower.vflags;
        if self.counters.error && !before.2 {
            // A part of the body lay beyond the depth budget: not followed.
            (
                self.counters.next_id,
                self.counters.next_group,
                self.counters.error,
            ) = before;
            // The unread entries in the body are undone with it: their ids go to later commands.
            self.counters.unread.retain(|&id| id <= before.0);
            self.counters.environs.retain(|&id, _| id <= before.0);
            self.vars.restore(&snapshot);
            self.vflags = vflags;
            (self.cwd, self.dir_stack, self.oldpwd) = dirs;
            return false;
        }
        (self.cwd, self.dir_stack, self.oldpwd) = end;
        // A `return` that may have run: what the body did after it may not have happened.
        if let Some(mut mark) = frame.maybe_returned {
            self.vars.forget_since(&mut mark);
            let here = self.dirs();
            if frame.dirs_at_return.iter().any(|d| *d != here) {
                self.dirs_unknown();
            }
        }
        // The caller's values of the locals come back.
        for (local, value) in frame.locals {
            match value {
                Some(v) => self.vars.set(&local, v.to_string()),
                None => self.forget_value(&local),
            }
            self.vars.restore_exported(&environ, &local);
        }
        for local in frame.maybe_locals {
            self.forget_value(&local);
        }
        self.vars.restore_params(caller);
        for a in &cmd.env {
            self.forget_value(&a.name);
            self.vars.restore_exported(&environ, &a.name);
        }
        cmd.inner = Some(Box::new(body));
        true
    }

    /// The arguments of a call as positional parameters, and whether they are all of
    /// them: a word only known at runtime is one parameter when it is quoted as a whole
    /// (`"$X"`); otherwise (`$X`, a glob, a brace list) the count is not known from there.
    fn call_args(&self, words: &[Word]) -> (Vec<Arg>, bool) {
        let mut args = Vec::new();
        for w in words {
            let raw = self.raw(w.span);
            // A brace list makes several words.
            let expands = match raw {
                Some(r) => unquoted_expansion(r, false),
                None => w.text.contains('{'),
            };
            if w.may_split() || expands {
                return (args, false);
            }
            if w.dynamic {
                if raw.is_some_and(one_field) {
                    args.push(Arg::Unknown(Some(w.text.as_str().into())));
                    continue;
                }
                return (args, false);
            }
            // An unquoted `~` is the home folder (bash expands it before the call), as
            // shlens writes it; a quoted one the character.
            if w.text.starts_with('~') && !raw.is_some_and(|r| r.starts_with('~')) {
                args.push(Arg::Unknown(None));
                continue;
            }
            args.push(Arg::Value(w.text.as_str().into()));
        }
        (args, true)
    }

    /// The source text of a span of this code; `None` when nested code doesn't map onto
    /// the source (escapes).
    fn raw(&self, span: Span) -> Option<&'a str> {
        if self.fixed_span.is_some() {
            return None;
        }
        let (s, e) = (self.position(span.start)?, self.position(span.end)?);
        self.orig.get(s..e)
    }

    /// A prefix assignment of a call (`X=1 f`): set while the body runs.
    fn prefix_for_call(&mut self, a: &Assignment) {
        let raw = a.value.as_ref().and_then(|w| self.raw(w.span));
        match raw {
            Some(raw) => self.set_var(&a.name, a.value.as_ref(), raw, false),
            None if a.value.is_none() => self.set_var(&a.name, None, "", false),
            None => self.forget_value(&a.name),
        }
    }

    /// A call that is not followed: it may have changed any variable, function or
    /// directory.
    fn unknown_call(&mut self) {
        self.forget_everything();
        self.dirs_unknown();
    }

    /// Anything may have changed, functions too (`eval`, `source`, unread code).
    fn forget_everything(&mut self) {
        self.forget_all();
        // In a body lowered for its definition no function is followed anyway, and
        // what it changes is undone after it.
        if self.in_function == 0 {
            self.vars.functions_uncertain();
        }
    }

    fn dirs(&self) -> Dirs {
        (
            self.cwd.clone(),
            self.dir_stack.clone(),
            self.oldpwd.clone(),
        )
    }

    /// The working directory may be any: `$PWD`, whatever it is when a later command
    /// runs.
    fn dirs_unknown(&mut self) {
        self.set_dirs(unknown_dirs());
    }

    /// `return` in the body of a call: unconditional, the rest of the body does not
    /// run; otherwise it may or may not have.
    fn returning(&mut self, certain: bool) {
        if certain && self.frame.guarded == 0 {
            self.frame.returned = true;
            return;
        }
        if self.frame.maybe_returned.is_none() {
            self.frame.maybe_returned = Some(self.vars.mark());
        }
        let here = self.dirs();
        self.frame.dirs_at_return.push(here);
    }

    /// Whether `return` certainly returns: at most one word (more is an error: bash 5.3
    /// stops the command line, older ones go on; an unquoted `$X` may be more), and no
    /// redirect that can fail (bash then goes on with the next command).
    fn certain_return(&self, cmd: &Command) -> bool {
        let args = &cmd.argv[1..];
        let args = match args.first() {
            Some(w) if w.text == "--" && !w.dynamic => &args[1..],
            _ => args,
        };
        let one_word = match args {
            [] => true,
            [w] => !w.may_split() && (!w.dynamic || self.raw(w.span).is_some_and(one_field)),
            _ => false,
        };
        let safe = |r: &Redirect| {
            matches!(
                r.kind,
                RedirectKind::Dup | RedirectKind::Heredoc | RedirectKind::Herestring
            ) || r
                .target
                .as_ref()
                .is_some_and(|t| !t.dynamic && t.text == "/dev/null")
        };
        one_word && cmd.redirects.iter().all(safe)
    }

    /// `$(…)` / `<(…)` as nested flows (they run in a subshell: `cd` doesn't leak).
    fn lower_substitutions(&mut self, nodes: Vec<TsNode>) -> Vec<Node> {
        let saved = self.cwd.clone();
        let mut out = Vec::new();
        for s in nodes {
            match self.heredoc_at(s) {
                Some(h) => out.extend(self.heredoc_substitutions(h)),
                None => out.extend(self.node_substitutions(s, &saved)),
            }
        }
        out
    }

    /// The substitutions node `n` stands for: itself, or the ones in it that the tree has
    /// not (see `collect_subst`).
    fn node_substitutions(&mut self, n: TsNode, saved: &Option<String>) -> Vec<Node> {
        if matches!(n.kind(), "command_substitution" | "process_substitution") {
            let scanned = self.scanned;
            let found = scanned.binary_search_by_key(&self.start(n), |s| s.start);
            // The code in backticks is blanked in the tree.
            return match found {
                Ok(i) if self.text(n).starts_with('`') => {
                    vec![self.scanned_substitution(scanned[i], saved)]
                }
                _ => vec![self.substitution(n, saved)],
            };
        }
        let mut found = Vec::new();
        collect_substitutions(n, &mut found);
        self.not_in_tree(n, &found)
            .into_iter()
            .map(|s| self.scanned_substitution(s, saved))
            .collect()
    }

    /// A substitution read from the source, not from the tree.
    fn scanned_substitution(&mut self, s: Substitution, saved: &Option<String>) -> Node {
        // The ones inside it are read with its code.
        let from = self.scanned.partition_point(|i| i.start < s.start);
        let inside = self.scanned[from..].iter().map(|i| i.start);
        self.scanned_taken.extend(inside.take_while(|i| *i < s.end));
        let text = self.orig.get(s.start..s.end).unwrap_or("");
        let outer = self.span_of(s.start, s.end);
        let (open, backtick) = if text.starts_with('`') {
            (1, true)
        } else {
            (2, false)
        };
        let code = text.get(open..text.len().saturating_sub(1)).unwrap_or("");
        let quoted = s.quoted && backtick;
        self.code_substitution(code, s.start + open, backtick, quoted, outer, saved)
    }

    /// The code of a substitution, at `start` of the source: a subshell. `outer`: the span
    /// of all of it. In backticks `\\`, `\$` and `` \` `` stand for the character, inside
    /// `"…"` (`quoted`) also `\"`.
    fn code_substitution(
        &mut self,
        code: &str,
        start: usize,
        backtick: bool,
        quoted: bool,
        outer: Span,
        saved: &Option<String>,
    ) -> Node {
        let (code, fixed) = if backtick && code.contains('\\') {
            let quotes: &[char] = if quoted {
                &['\\', '$', '`', '"']
            } else {
                &['\\', '$', '`']
            };
            // The code no longer maps onto the source.
            (
                std::borrow::Cow::Owned(unescape_only(code, quotes)),
                Some(outer),
            )
        } else {
            (std::borrow::Cow::Borrowed(code), self.fixed_span)
        };
        let vars = self.vars.snapshot();
        let mut body = self.deeper(SUBSTITUTION, |l| l.subshell_code(&code, start, fixed));
        self.cwd = saved.clone();
        self.vars.restore(&vars);
        if let Node::Seq { span, .. } = &mut body {
            *span = outer;
        }
        Node::Seq {
            items: vec![body],
            span: outer,
        }
    }

    /// One `$(…)` / `<(…)` of the tree; `saved`: the directory around it.
    fn substitution(&mut self, s: TsNode, saved: &Option<String>) -> Node {
        self.scanned_taken.insert(self.start(s));
        let vars = self.vars.snapshot();
        let body = self.guarded(|l| {
            l.deeper(SUBSTITUTION, |l| {
                l.statements(s, &["$(", ")", "`", "<(", ">("])
            })
        });
        self.cwd = saved.clone();
        self.vars.restore(&vars);
        // Keep the span of the whole `$(…)`.
        Node::Seq {
            items: vec![body],
            span: self.span(s),
        }
    }

    /// The `$(…)` and `` `…` `` of an unquoted heredoc body: commands that run in a
    /// subshell when the redirect is opened.
    fn heredoc_substitutions(&mut self, h: &Heredoc) -> Vec<Node> {
        let saved = self.cwd.clone();
        let mut out = Vec::new();
        for e in &h.expansions {
            let Some(code) = h.code_of(e) else {
                continue;
            };
            let outer = self.span_of(e.range.start, e.range.end);
            let backtick = e.kind == ExpansionKind::Backtick;
            let text = h.text_of(&code);
            out.push(self.code_substitution(text, code.start, backtick, false, outer, &saved));
        }
        out
    }

    /// For code that is the part of this source from `at` on, joined itself (`cuts`): its
    /// offset, its text as written and its line continuations.
    fn part(&self, at: usize, cuts: &[Cut]) -> (usize, &'a str, Vec<Cut>) {
        let from = heredoc::start(self.joins, at);
        (
            self.offset + from,
            self.written.get(from..).unwrap_or(""),
            heredoc::compose(cuts, self.joins, at),
        )
    }

    /// Code found in this source at `start` (a `$(…)` in a heredoc body) that runs in a
    /// subshell of this shell: it sees the variables.
    fn subshell_code(&mut self, code: &str, start: usize, fixed_span: Option<Span>) -> Node {
        let joined = heredoc::join_lines(code);
        let prepared = heredoc::prepare(&joined.text);
        let outer = fixed_span.unwrap_or_else(|| self.span_of(start, start + code.len()));
        let Some(tree) = parse_tree(&prepared.text) else {
            self.counters.error = true;
            self.forget_all();
            return Node::Opaque {
                text: code.to_string(),
                span: outer,
            };
        };
        let root = tree.root_node();
        if has_real_error(root, &prepared.text) || !prepared.complete() || !joined.complete {
            self.counters.error = true;
        }
        // `code` is a part of this source, unless its span is fixed.
        let (offset, written, joins) = if fixed_span.is_some() {
            (0, code, joined.cuts.clone())
        } else {
            self.part(start, &joined.cuts)
        };
        let mut lower = Lower {
            src: &prepared.text,
            orig: &joined.text,
            cuts: &prepared.cuts,
            heredocs: &prepared.heredocs,
            prefixes: &prepared.prefixes,
            prefixes_taken: Default::default(),
            scanned: &prepared.substitutions,
            scanned_taken: Default::default(),
            written,
            joins: &joins,
            offset,
            fixed_span,
            counters: &mut *self.counters,
            cwd: self.cwd.clone(),
            dir_stack: self.dir_stack.clone(),
            oldpwd: self.oldpwd.clone(),
            depth: self.depth,
            vars: std::mem::take(&mut self.vars),
            vflags: std::mem::take(&mut self.vflags),
            in_function: self.in_function,
            // A subshell: a `return` there ends it, not the body around it.
            frame: Frame {
                in_call: self.frame.in_call,
                guarded: self.frame.guarded + 1,
                ..Frame::default()
            },
            masked: Default::default(),
            masking: false,
            in_declaration: false,
            trailing: Vec::new(),
            fd_words: FdWords::default(),
            unread: Unread::default(),
            pending: Pending::default(),
            nested_environ: None,
        };
        let node = lower.program(root);
        self.vars = lower.vars;
        self.vflags = lower.vflags;
        node
    }

    fn assignment(&mut self, n: TsNode) -> Assignment {
        Assignment {
            name: n
                .child_by_field_name("name")
                .map(|v| self.text(v).to_string())
                .unwrap_or_default(),
            value: n.child_by_field_name("value").map(|v| self.word(v)),
        }
    }

    fn assignment_command(&mut self, n: TsNode) -> Node {
        let mut env = Vec::new();
        let mut substitutions = Vec::new();
        let assigns = if n.kind() == "variable_assignment" {
            vec![n]
        } else {
            named_children(n)
        };
        self.risky(n);
        let id = self.next_id();
        let group = self.next_group();
        for a in assigns {
            if a.kind() == "variable_assignment" {
                // In order: `A=1 B=$A` sees the new A, and the `$(…)` of an assignment
                // runs before the assignments after it.
                let asg = self.assignment(a);
                let mut subst = Vec::new();
                self.collect_subst(a, &mut subst);
                substitutions.extend(self.lower_substitutions(subst));
                self.assign_var(a, &asg);
                self.export_assigned(a, &asg, false);
                env.push(asg);
            }
        }
        let span = self.span(n);
        let node = self.finish_command(
            id,
            group,
            Vec::new(),
            env,
            Vec::new(),
            substitutions,
            span,
            Pending::default(),
        );
        if self.unread.commands.contains(&n.id()) {
            // `X=notes${x#{}…`: the value is not what was read.
            self.forget_everything();
        }
        self.keep_assigned(&node);
        node
    }

    /// `export A=1`, `local x`, `unset y`.
    fn declaration(&mut self, n: TsNode) -> Node {
        let mut argv = Vec::new();
        let mut env = Vec::new();
        let mut subst = Vec::new();
        let builtin = self.text(n).split_whitespace().next().unwrap_or("");
        // `export() { …; }`: a function shadows the builtin.
        if self.vars.function(builtin).is_some() {
            return self.shadowed_declaration(n);
        }
        // A declaration is a command: all its words are expanded (and its `$(…)` run)
        // before it assigns anything. Its effects are applied after the command is built.
        let mut effects: Vec<DeclArg> = Vec::new();
        let mut quoted: Vec<(String, Word)> = Vec::new();
        self.risky(n);
        for (child, rest) in glued(&all_children(n)) {
            let kind = child.kind();
            for k in &rest {
                self.collect_subst(*k, &mut subst);
            }
            match kind {
                "variable_assignment" => {
                    let mut a = self.assignment(child);
                    // `export X=$a-$b.c`: the grammar ends the value at the `$`.
                    if let Some((first, more)) = rest.split_first() {
                        match &mut a.value {
                            Some(v) => rest.iter().for_each(|k| self.glue(v, *k)),
                            None => a.value = Some(self.glued_word(*first, more)),
                        }
                    }
                    // `export E={a,b}` is `export E=a E=b`: the value is not the text.
                    if let Some(v) = a.value.as_mut() {
                        let mut braces = v.clone();
                        self.mark_braces(&mut braces);
                        v.dynamic |= braces.braces;
                    }
                    effects.push(DeclArg::Assign(child, a.clone()));
                    env.push(a);
                    self.collect_subst(child, &mut subst);
                }
                "variable_name"
                | "word"
                | "simple_expansion"
                | "command_substitution"
                | "string"
                | "concatenation"
                | "raw_string"
                | "expansion" => {
                    self.collect_subst(child, &mut subst);
                    let w = self.glued_word(child, &rest);
                    // `export "PATH=/x:$PATH"`: an assignment too.
                    if let Some((name, value)) = quoted_assignment(&w) {
                        quoted.push((name, value));
                    }
                    effects.push(if w.dynamic {
                        DeclArg::Unknown
                    } else if w.text.starts_with(['-', '+']) {
                        DeclArg::Option(w.text.clone())
                    } else if vars::is_identifier(w.text.split('=').next().unwrap_or("")) {
                        DeclArg::Name(w.text.clone())
                    } else {
                        // `{P,Q}`, `P[0]`: not read.
                        DeclArg::Unknown
                    });
                    if matches!(kind, "raw_string" | "expansion") {
                        continue;
                    }
                    if argv.is_empty() {
                        argv.push(self.word_from_text("", self.span(child)));
                    }
                    if w.text.starts_with('-') {
                        argv.push(w);
                    } else {
                        env.push(Assignment {
                            name: w.text,
                            value: None,
                        });
                    }
                }
                _ if !child.is_named() && argv.is_empty() => {
                    argv.push(self.word(child));
                }
                // `$'P'`, `{P,Q}`, …: not read, but shown.
                _ if child.is_named() && kind != "comment" => {
                    self.collect_subst(child, &mut subst);
                    effects.push(DeclArg::Unknown);
                    env.push(Assignment {
                        name: self.glued_word(child, &rest).text,
                        value: None,
                    });
                }
                _ => {}
            }
        }
        if let Some(first) = argv.first_mut()
            && first.text.is_empty()
        {
            first.text = builtin.to_string();
        }
        self.in_declaration = true;
        let unread = self.unread.commands.contains(&n.id());
        self.pending.unread = unread;
        let node = self.make_command(argv, env, Vec::new(), subst, None, self.span(n));
        self.in_declaration = false;
        let mut decl = Declaration::new(builtin);
        for arg in effects {
            match arg {
                DeclArg::Assign(node, a) => self.declare_assignment(&decl, node, &a),
                DeclArg::Option(o) => decl.option(&o),
                DeclArg::Name(name) => self.declare_name(&decl, &name),
                // `unset $V` unsets some variable; `declare $V` may also make a
                // nameref (`-n`) or set an attribute.
                DeclArg::Unknown if builtin == "unset" => self.forget_everything(),
                DeclArg::Unknown => self.vflags.disabled = true,
            }
        }
        if !decl.no_assign && builtin != "unset" {
            for (name, value) in quoted {
                if decl.exported || self.vars.environ().exports(&name) {
                    self.vars.export(&name, Some(value));
                }
            }
        }
        if unread {
            self.forget_everything();
        }
        self.keep_assigned(&node);
        node
    }

    /// For the phrase of assignments (`export PATH=…`): the variables after them.
    fn keep_assigned(&mut self, node: &Node) {
        if let Node::Command(cmd) = node
            && cmd.env.iter().any(|a| a.name == "PATH")
        {
            let environ = std::rc::Rc::clone(self.vars.environ());
            self.counters.environs.insert(cmd.id, environ);
        }
    }

    /// A declaration whose builtin a function of the flow shadows (`export() { …; };
    /// export X=1`): a call with the words as arguments, no assignment.
    fn shadowed_declaration(&mut self, n: TsNode) -> Node {
        self.risky(n);
        let mut argv = Vec::new();
        let mut subst = Vec::new();
        for (child, rest) in glued(&all_children(n)) {
            self.collect_subst(child, &mut subst);
            for k in &rest {
                self.collect_subst(*k, &mut subst);
            }
            let mut word = match child.kind() {
                "comment" => continue,
                "variable_assignment" => {
                    // `X=value`: one word.
                    let name = child
                        .child_by_field_name("name")
                        .map_or("", |k| self.text(k));
                    let mut w = self.word_from_text(&format!("{name}="), self.span(child));
                    if let Some(v) = child.child_by_field_name("value") {
                        let (dynamic, glob, quoted) = self.word_into(v, &mut w.text);
                        w.dynamic = dynamic;
                        w.glob = glob;
                        w.quoted = quoted;
                    }
                    w
                }
                _ if !child.is_named() && argv.is_empty() => self.word(child),
                _ if !child.is_named() => continue,
                _ => match self.all_args(child).filter(|_| rest.is_empty()) {
                    Some(words) => {
                        argv.extend(words);
                        continue;
                    }
                    None => self.glued_word(child, &[]),
                },
            };
            rest.iter().for_each(|k| self.glue(&mut word, *k));
            argv.push(word);
        }
        self.pending.unread = self.unread.commands.contains(&n.id());
        self.make_command(argv, Vec::new(), Vec::new(), subst, None, self.span(n))
    }

    /// `[ … ]` / `[[ … ]]` as a `test` command with the expression's words as argv.
    fn test_command(&mut self, n: TsNode, group: Option<usize>) -> Node {
        let span = self.span(n);
        let bracket = n.child(0).map(|c| self.text(c)).unwrap_or("[");
        self.risky(n);
        let mut argv = vec![self.word_from_text(bracket, span)];
        let mut subst = Vec::new();
        let mut stack: Vec<TsNode> = named_children(n);
        stack.reverse();
        while let Some(k) = stack.pop() {
            match k.kind() {
                "unary_expression"
                | "binary_expression"
                | "parenthesized_expression"
                | "negated_expression" => {
                    let mut kids = all_children(k);
                    kids.reverse();
                    stack.extend(kids);
                }
                _ => {
                    self.collect_subst(k, &mut subst);
                    argv.push(self.word(k));
                }
            }
        }
        self.pending.unread = self.unread.commands.contains(&n.id());
        self.make_command(argv, Vec::new(), Vec::new(), subst, group, span)
    }

    // ---------------------------------------------------------------- words

    pub(crate) fn word(&self, n: TsNode) -> Word {
        let span = self.span(n);
        let (text, dynamic, glob, quoted) = self.word_parts(n);
        Word {
            text,
            dynamic,
            glob,
            braces: false,
            quoted,
            span,
        }
    }

    /// `cat 0< f`, `0<<EOF`, `0<<<text`: tree-sitter-bash reads the `0` before the
    /// operator as an argument (`3< f` as a descriptor). A word of digits as written that
    /// ends where a redirect without a descriptor starts is its descriptor. (In nested code
    /// that doesn't map onto the source the word stays.)
    fn descriptor_words(
        &self,
        argv: &mut Vec<Word>,
        redirects: &mut [Redirect],
        tildes: &mut Vec<Option<Tilde>>,
    ) {
        // `<&3` got descriptor 0 already: `0<&3` is the same.
        let open = |r: &Redirect| {
            r.fd.is_none()
                || (r.kind == RedirectKind::Dup
                    && r.fd == Some(0)
                    && self.raw(r.span).is_some_and(|t| t.starts_with("<&")))
        };
        for r in redirects.iter_mut().filter(|r| open(r)) {
            let Some(i) = argv
                .iter()
                .position(|w| !w.dynamic && w.span.end == r.span.start)
            else {
                continue;
            };
            let Some(raw) = self.raw(argv[i].span) else {
                continue;
            };
            if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(fd) = raw.parse() else { continue };
            argv.remove(i);
            if i < tildes.len() {
                tildes.remove(i);
            }
            r.fd = Some(fd);
        }
    }

    /// Marks a word that bash's brace expansion makes several (`{a,b}`, `{1..3}`). Read
    /// from the source as written; in nested code that doesn't map onto it, from the text
    /// (a `{…}` with `,` or `..`).
    fn mark_braces(&self, w: &mut Word) {
        w.braces = match self.raw(w.span) {
            Some(raw) => brace_expands(raw),
            None => may_hold_brace_list(&w.text),
        };
    }

    fn word_from_text(&self, text: &str, span: Span) -> Word {
        Word {
            text: text.to_string(),
            dynamic: false,
            glob: false,
            braces: false,
            quoted: false,
            span,
        }
    }

    fn word_parts(&self, n: TsNode) -> (String, bool, bool, bool) {
        let mut text = String::new();
        let (dynamic, glob, quoted) = self.word_into(n, &mut text);
        (text, dynamic, glob, quoted)
    }

    /// Appends the text of a word to `out`; returns whether it is dynamic, a glob, and
    /// whether any part was quoted.
    fn word_into(&self, n: TsNode, out: &mut String) -> (bool, bool, bool) {
        let raw = self.text(n);
        match n.kind() {
            "word" | "number" | "test_operator" | "extglob_pattern" | "variable_name" => {
                out.push_str(&unescape(raw));
                (false, has_unescaped_glob(raw), has_backslash_quote(raw))
            }
            "raw_string" => {
                out.push_str(strip(raw, "'", "'"));
                (false, false, true)
            }
            "ansi_c_string" => {
                let inner = strip(raw, "$'", "'");
                let decoded = heredoc::decode_ansi(inner.as_bytes());
                match decoded.and_then(|b| String::from_utf8(b).ok()) {
                    Some(text) => {
                        out.push_str(&text);
                        (false, false, true)
                    }
                    None => {
                        self.counters.undecoded.set(true);
                        out.push_str(inner);
                        (true, false, true)
                    }
                }
            }
            "string" | "translated_string" => {
                let mut dynamic = false;
                // Line breaks (and the blanks after them) lie between the children, not
                // in them: what no child covers is part of the string too.
                let mut pos = n.start_byte();
                let mut c = n.walk();
                for child in n.children(&mut c) {
                    out.push_str(&unescape_dq(self.between(pos, child.start_byte())));
                    pos = child.end_byte();
                    match child.kind() {
                        "\"" | "$\"" => {}
                        "string_content" => out.push_str(&unescape_dq(self.text(child))),
                        _ if child.is_named() => match self.value_of(child, true, out.is_empty()) {
                            Some(v) => out.push_str(&v),
                            None => {
                                dynamic = true;
                                match self.stand_in(child) {
                                    Some(s) => out.push_str(&s),
                                    None => out.push_str(self.text(child)),
                                }
                            }
                        },
                        _ => out.push_str(self.text(child)),
                    }
                }
                // An unfinished string has no closing quote.
                out.push_str(&unescape_dq(self.between(pos, n.end_byte())));
                (dynamic, false, true)
            }
            "concatenation" => {
                let (mut dynamic, mut glob, mut quoted) = (false, false, false);
                let mut c = n.walk();
                for child in n.children(&mut c) {
                    let (d, g, q) = self.word_into(child, out);
                    dynamic |= d;
                    glob |= g;
                    quoted |= q;
                }
                (dynamic, glob, quoted)
            }
            "simple_expansion" | "expansion" => match self.value_of(n, false, out.is_empty()) {
                Some(v) => {
                    out.push_str(&v);
                    (false, false, false)
                }
                None => {
                    match self.stand_in(n) {
                        Some(s) => out.push_str(&s),
                        None => out.push_str(raw),
                    }
                    (true, false, false)
                }
            },
            "command_substitution"
            | "process_substitution"
            | "arithmetic_expansion"
            | "brace_expression" => {
                out.push_str(raw);
                (true, false, false)
            }
            _ if n.child_count() == 0 => {
                out.push_str(raw);
                (false, has_unescaped_glob(raw), has_backslash_quote(raw))
            }
            _ => {
                out.push_str(raw);
                (true, false, false)
            }
        }
    }

    /// The known value of `$P` / `${P}` / `${P:-x}` (`quoted`: inside double quotes;
    /// `at_start`: nothing comes before it in its word).
    fn value_of(&self, n: TsNode, quoted: bool, at_start: bool) -> Option<std::rc::Rc<str>> {
        // A function body runs when called, with the IFS, attributes and functions of
        // that time; in some loops a later round reads values differently.
        if self.vflags.disabled || self.in_function > 0 || self.vflags.suspended > 0 {
            return None;
        }
        let value = match param_ref(n, self.src) {
            Some(p) => self.param_value(n, &p, quoted)?,
            None => {
                let name = expansion_name(n, self.src)?;
                if self.masking && self.masked.contains(name) {
                    return None;
                }
                let value = self.vars.get(name)?;
                if let Some(op) = n.child_by_field_name("operator") {
                    // `${P-x}` is the value when P is set, `${P:-x}` when it is not empty
                    // either.
                    let set = match self.text(op) {
                        "-" => true,
                        ":-" => !value.is_empty(),
                        _ => false,
                    };
                    if !set {
                        return None;
                    }
                }
                std::rc::Rc::clone(value)
            }
        };
        let value = &value;
        // Checked first: what follows reads the value.
        let used = self.counters.substituted.get() + value.len();
        if used > vars::SUBSTITUTION_BUDGET {
            return None;
        }
        // Unquoted, bash splits and globs the value: kept as written unless it stays one
        // word as it is.
        if !quoted
            && (self.vars.ifs_changed() || self.vflags.ifs_loops > 0 || !vars::safe_unquoted(value))
        {
            return None;
        }
        // `~` is the home folder at the start of a word only.
        if value.starts_with('~') && !at_start {
            return None;
        }
        self.counters.substituted.set(used);
        Some(std::rc::Rc::clone(value))
    }

    /// The value of a positional or special parameter (see [`param_ref`]), with its
    /// default (`${2:-x}`, `${2-x}`) when that is plain text.
    fn param_value(&self, n: TsNode, p: &ParamRef, quoted: bool) -> Option<std::rc::Rc<str>> {
        let params = self.vars.params();
        let param = match p.kind {
            ParamKind::Index(i) => params.get(i),
            ParamKind::Zero => params.zero.clone().map_or(Param::Unknown, Param::Set),
            ParamKind::Function => params.function.clone().map_or(Param::Unknown, Param::Set),
            ParamKind::Count => params
                .count()
                .map_or(Param::Unknown, |c| Param::Set(c.to_string().into())),
            // Several arguments are several words: as one value only when there is one
            // (`"$@"` alone in a word becomes its words in [`Lower::all_args`]).
            ParamKind::All { star } => match params.all() {
                // No arguments: unset (`${*-x}` is x); `"$@"` alone in a word is no word
                // at all, which a value can't say.
                Some(all) if all.is_empty() && (star || p.operator.is_some()) => Param::Unset,
                Some(all) if all.len() == 1 => Param::Set(std::rc::Rc::clone(&all[0])),
                // `"$*"` joins them with the first character of IFS.
                Some(all)
                    if star && quoted && !self.vars.ifs_changed() && self.vflags.ifs_loops == 0 =>
                {
                    Param::Set(all.join(" ").into())
                }
                _ => Param::Unknown,
            },
        };
        let use_default = match (p.operator, &param) {
            (_, Param::Unknown) => return None,
            (None, Param::Set(v)) => return Some(format!("{v}{}", p.suffix).into()),
            // Unset, without a default: empty.
            (None, Param::Unset) => return Some(p.suffix.into()),
            (Some("-"), Param::Set(_)) => false,
            (Some(":-"), Param::Set(v)) => v.is_empty(),
            (Some("-" | ":-"), Param::Unset) => true,
            _ => return None,
        };
        if !use_default {
            let Param::Set(v) = param else { return None };
            return Some(v);
        }
        // The default: plain text only. In double quotes a `'` is a character.
        if quoted && self.text(n).contains('\'') {
            return None;
        }
        let mut text = String::new();
        let mut c = n.walk();
        let mut after = false;
        for k in n.children(&mut c) {
            if k.kind() == "}" {
                break;
            }
            if after {
                let (dynamic, glob, _) = self.word_into(k, &mut text);
                if dynamic || glob {
                    return None;
                }
            }
            after |= n
                .child_by_field_name("operator")
                .is_some_and(|op| op.id() == k.id());
        }
        Some(text.into())
    }

    /// What to show for `$N` when the argument is one word only known at runtime: the
    /// caller's word (`$d` for `f "$d"`). The word stays dynamic.
    fn stand_in(&self, n: TsNode) -> Option<String> {
        if self.in_function > 0 {
            return None;
        }
        let p = param_ref(n, self.src)?;
        let ParamKind::Index(i) = p.kind else {
            return None;
        };
        if p.operator.is_some() {
            return None;
        }
        match self.vars.params().args.get(i - 1)? {
            Arg::Unknown(Some(shown)) => Some(format!("{shown}{}", p.suffix)),
            _ => None,
        }
    }

    /// `"$@"`, `"${@}"`, `$@` or `$*` as a whole word in a call: one word per argument,
    /// when their count is known (unquoted: when each stays one word).
    fn all_args(&self, n: TsNode) -> Option<Vec<Word>> {
        if self.vflags.disabled || self.in_function > 0 || self.vflags.suspended > 0 {
            return None;
        }
        let (expansion, quoted) = match n.kind() {
            "string" if n.child_count() == 3 => (n.named_child(0)?, true),
            "simple_expansion" | "expansion" => (n, false),
            _ => return None,
        };
        let p = param_ref(expansion, self.src)?;
        let star = match p.kind {
            ParamKind::All { star } if p.operator.is_none() => star,
            _ => return None,
        };
        if quoted && star {
            return None;
        }
        let params = self.vars.params();
        if !params.exact || !quoted && (self.vars.ifs_changed() || self.vflags.ifs_loops > 0) {
            return None;
        }
        let span = self.span(n);
        let mut used = self.counters.substituted.get();
        let mut out = Vec::new();
        for (i, a) in params.args.iter().enumerate() {
            let word = match a {
                Arg::Value(v) if quoted || vars::safe_unquoted(v) => {
                    used += v.len();
                    Word {
                        text: v.to_string(),
                        dynamic: false,
                        glob: false,
                        braces: false,
                        quoted,
                        span,
                    }
                }
                Arg::Unknown(shown) if quoted => Word {
                    text: shown
                        .as_deref()
                        .map_or_else(|| format!("${{{}}}", i + 1), str::to_string),
                    dynamic: true,
                    glob: false,
                    braces: false,
                    quoted: true,
                    span,
                },
                _ => return None,
            };
            out.push(word);
        }
        if used > vars::SUBSTITUTION_BUDGET {
            return None;
        }
        self.counters.substituted.set(used);
        Some(out)
    }

    fn redirect(&self, n: TsNode) -> Option<Redirect> {
        let span = self.span(n);
        if let Some(h) = self.heredoc_at(n) {
            return Some(self.heredoc_redirect(n, h));
        }
        match n.kind() {
            "file_redirect" => {
                let fd = self.descriptor(n);
                let op = all_children(n)
                    .into_iter()
                    .find(|k| !k.is_named())
                    .map(|k| self.text(k))
                    .unwrap_or(">");
                let kind = match op {
                    "<" | "<>" => RedirectKind::Read,
                    ">>" => RedirectKind::Append,
                    "&>" => RedirectKind::WriteAll,
                    "&>>" => RedirectKind::AppendAll,
                    ">&" | "<&" | ">&-" | "<&-" => RedirectKind::Dup,
                    _ => RedirectKind::Write,
                };
                // Only the first word is the target (see `redirect_words`).
                let target = destinations(n).into_iter().next().map(|(d, rest)| {
                    let mut w = self.glued_word(d, &rest);
                    // A quoted name that looks like a process substitution is a file:
                    // written so that nothing takes it for one.
                    if (d.kind() != "process_substitution" || !rest.is_empty())
                        && (w.text.starts_with("<(") || w.text.starts_with(">("))
                    {
                        w.text.insert_str(0, "./");
                    }
                    // `> '~/out.txt'`: a folder named `~` (bash expands only an unquoted
                    // one), written so that nothing takes it for the home folder.
                    let end = rest.last().unwrap_or(&d).end_byte();
                    if w.text.starts_with('~')
                        && tilde_of(self.between(d.start_byte(), end)) == Tilde::Literal
                    {
                        w.text.insert_str(0, "./");
                    }
                    // `> out${x#{}…`: tree-sitter-bash can't read the rest of the word.
                    if let Some(glued) = self.unread.redirects.get(&n.id()) {
                        if let Some(end) = *glued {
                            w.text = self.between(d.start_byte(), end).to_string();
                        }
                        w.dynamic = true;
                    }
                    w
                });
                // `> &2` style or `>&file`: `>&` with a non-number target writes a file.
                let kind = match (&kind, &target) {
                    (RedirectKind::Dup, Some(t))
                        if !t.text.chars().all(|c| c.is_ascii_digit() || c == '-') =>
                    {
                        RedirectKind::WriteAll
                    }
                    _ => kind,
                };
                // `<&3` is `0<&3`: stdin becomes another descriptor (`>&3` is stdout's).
                let fd = match fd {
                    None if kind == RedirectKind::Dup && op.starts_with('<') => Some(0),
                    fd => fd,
                };
                Some(Redirect {
                    fd,
                    kind,
                    target,
                    span,
                })
            }
            "heredoc_redirect" => {
                let body = named_children(n)
                    .into_iter()
                    .find(|k| k.kind() == "heredoc_body");
                let target = body.map(|b| {
                    let mut w = self.word(b);
                    w.text = self.text(b).to_string();
                    w.dynamic = named_children(b).iter().any(|k| {
                        matches!(
                            k.kind(),
                            "simple_expansion" | "expansion" | "command_substitution"
                        )
                    });
                    w
                });
                Some(Redirect {
                    fd: self.descriptor(n),
                    kind: RedirectKind::Heredoc,
                    target,
                    span,
                })
            }
            "herestring_redirect" => {
                let target = named_children(n)
                    .into_iter()
                    .find(|k| k.kind() != "file_descriptor")
                    .map(|w| self.word(w));
                Some(Redirect {
                    fd: self.descriptor(n),
                    kind: RedirectKind::Herestring,
                    target,
                    span,
                })
            }
            _ => None,
        }
    }

    /// The descriptor a redirect names (`3<<EOF`).
    fn descriptor(&self, n: TsNode) -> Option<u32> {
        n.child_by_field_name("descriptor")
            .and_then(|d| self.text(d).parse().ok())
            .or_else(|| self.fd_words.fds.get(&n.id()).copied())
    }

    /// A heredoc found before parsing (see [`crate::heredoc`]); `n` is its opener.
    fn heredoc_redirect(&self, n: TsNode, h: &Heredoc) -> Redirect {
        Redirect {
            fd: self.descriptor(n),
            kind: RedirectKind::Heredoc,
            target: Some(Word {
                text: if h.quoted {
                    h.text().into_owned()
                } else {
                    unescape_only(&h.text(), &['\\', '$', '`'])
                },
                dynamic: !h.expansions.is_empty(),
                glob: false,
                braces: false,
                quoted: false,
                span: self.span_of(h.body_start, h.body_start + h.body.len()),
            }),
            span: self.span_of(self.start(n), h.end.max(self.end(n))),
        }
    }

    /// tree-sitter-bash takes every word after a redirect's target as a further target
    /// (`echo hi > f more`); for bash they are arguments of the command (`echo hi more
    /// > f`). The words after the target of `n`.
    fn redirect_words(&self, n: TsNode) -> Vec<Word> {
        if n.kind() != "file_redirect" {
            return Vec::new();
        }
        destinations(n)
            .into_iter()
            .skip(1)
            .map(|(d, rest)| self.glued_word(d, &rest))
            .collect()
    }

    /// How bash reads the `~` in front of each of `words`, the words after the target
    /// of `n` ([`Lower::redirect_words`]).
    fn redirect_word_tildes(&self, n: TsNode, words: &[Word]) -> Vec<Option<Tilde>> {
        if n.kind() != "file_redirect" {
            return Vec::new();
        }
        destinations(n)
            .into_iter()
            .skip(1)
            .zip(words)
            .map(|((d, rest), w)| {
                let end = rest.last().unwrap_or(&d).end_byte();
                word_tilde(&w.text, self.between(d.start_byte(), end))
            })
            .collect()
    }

    /// What tree-sitter-bash put on the statements around command `n` and bash gives
    /// `n`, in source order: the words after redirect targets, when `n` is the body of
    /// a statement with redirects (`cat a 2>&1 b`) or the last command of a list or
    /// pipeline that is (`a && b > f more`); in the second case also the redirects and
    /// their `$(…)` (the ones of `n`'s own statement come with the call).
    fn statements_around<'t>(
        &mut self,
        n: TsNode<'t>,
    ) -> (
        Vec<Redirect>,
        Vec<Word>,
        Vec<Option<Tilde>>,
        Vec<TsNode<'t>>,
    ) {
        let (mut redirects, mut words, mut subst) = (Vec::new(), Vec::new(), Vec::new());
        let mut tildes = Vec::new();
        // Walking up costs (tree-sitter finds a parent from the root): only where needed.
        let Some(pos) = self.trailing.iter().position(|id| *id == n.id()) else {
            return (redirects, words, tildes, subst);
        };
        self.trailing.swap_remove(pos);
        let mut cur = n;
        while let Some(p) = cur.parent() {
            match p.kind() {
                "redirected_statement"
                    if p.child_by_field_name("body")
                        .is_some_and(|b| b.id() == cur.id()) =>
                {
                    let own = cur.id() == n.id();
                    let mut c = p.walk();
                    let rs: Vec<TsNode<'t>> =
                        p.children_by_field_name("redirect", &mut c).collect();
                    for r in rs {
                        if !own {
                            redirects.extend(self.redirect_of_statement(r, &mut subst));
                        }
                        let more = self.redirect_words(r);
                        tildes.extend(self.redirect_word_tildes(r, &more));
                        words.extend(more);
                    }
                }
                "list" | "pipeline" | "negated_command"
                    if last_statement(p).is_some_and(|l| l.id() == cur.id()) => {}
                _ => break,
            }
            cur = p;
        }
        (redirects, words, tildes, subst)
    }

    /// One word from `head` and the siblings the grammar split off it (see [`glued`]).
    fn glued_word(&self, head: TsNode, rest: &[TsNode]) -> Word {
        let mut w = self.word(
            head.named_child(0)
                .filter(|_| head.kind() == "command_name")
                .unwrap_or(head),
        );
        for k in rest {
            self.glue(&mut w, *k);
        }
        w
    }

    /// Appends `k`, split off by the grammar, to `w`. What the grammar read as plain text
    /// after a lone `$` is an expansion (`$b.c`): the word is dynamic.
    fn glue(&self, w: &mut Word, k: TsNode) {
        let k = k
            .named_child(0)
            .filter(|_| k.kind() == "command_name")
            .unwrap_or(k);
        let (_, glob, quoted) = self.word_into(k, &mut w.text);
        w.dynamic = true;
        w.glob |= glob;
        w.quoted |= quoted;
        w.span.end = w.span.end.max(self.span(k).end);
    }

    // ---------------------------------------------------------------- variables

    /// A statement-level `P=value` (not a command's prefix): from now on P has this
    /// value, if it is known.
    fn assign_var(&mut self, n: TsNode, a: &Assignment) {
        let Some(name) = n.child_by_field_name("name") else {
            return;
        };
        if name.kind() != "variable_name" {
            // `A[0]=x`: an array element.
            let base = name.child_by_field_name("name").unwrap_or(name);
            let base = self.text(base).to_string();
            self.forget_value(&base);
            return;
        }
        let append = all_children(n).iter().any(|k| k.kind() == "+=");
        let raw = n.child_by_field_name("value").map_or("", |v| self.text(v));
        self.set_var(&a.name, a.value.as_ref(), raw, append);
    }

    /// Sets a variable to a word's value (`raw`: the word as written), or forgets it when
    /// the value is not certain.
    fn set_var(&mut self, name: &str, value: Option<&Word>, raw: &str, append: bool) {
        if !vars::trackable(name)
            || self.vflags.disabled
            || self.vflags.poisoned.contains(name)
            || self.vflags.readonly.contains(name)
        {
            self.forget_value(name);
            return;
        }
        let text = match value {
            None => "",
            Some(w) if w.dynamic => {
                self.forget_value(name);
                // `N=$((…))` holds a number: arithmetic naming it assigns nothing.
                if !append && is_arithmetic_only(raw) {
                    self.vflags.expressions.remove(name);
                }
                return;
            }
            Some(w) => w.text.as_str(),
        };
        // `P+=~/b`: bash expands the `~`.
        if !literal_value(text, raw) || (append && text.starts_with('~')) {
            self.forget_value(name);
            return;
        }
        let value = if append {
            match self.vars.get(name) {
                Some(old) => format!("{old}{text}"),
                None => {
                    self.forget_value(name);
                    return;
                }
            }
        } else {
            text.to_string()
        };
        self.vars.set(name, value);
        // Arithmetic reads the known value (see `evaluates_expression`).
        self.vflags.expressions.remove(name);
    }

    /// Hands an assignment (`exported`: of `export`, `declare -x`) to the commands after
    /// it, when they see that variable.
    fn export_assigned(&mut self, n: TsNode, a: &Assignment, exported: bool) {
        // `BASH_CMDS[ls]=/tmp/x/ls`, `BASH_ALIASES[ls]=…`: what bash runs for `ls`.
        let (name, subscript) = a.name.split_once('[').unwrap_or((&a.name, ""));
        if matches!(name, "BASH_CMDS" | "BASH_ALIASES") {
            let key = subscript.trim_end_matches(']').trim_matches(['"', '\'']);
            let plain = !key.is_empty() && !key.contains(['$', '`']);
            self.vars
                .environ_mut()
                .rename(if plain { key } else { "*" });
            return;
        }
        if !exported && !self.vars.environ().exports(&a.name) {
            return;
        }
        let append = all_children(n).iter().any(|k| k.kind() == "+=");
        let mut value = a.value.clone().unwrap_or_else(|| {
            let mut empty = crate::environ::unknown("");
            empty.text.clear();
            empty.dynamic = false;
            empty
        });
        if append {
            // What is added to `PATH` comes after the folders it has, also without a `:`.
            let colon = if a.name == "PATH" { ":" } else { "" };
            value.text = format!("${}{colon}{}", a.name, value.text);
            value.dynamic = true;
        }
        self.vars.export(&a.name, Some(value));
    }

    /// The value of `name` may have changed, also the one the commands after it see.
    fn forget_var(&mut self, name: &str) {
        self.forget_value(name);
        if self.vars.environ().exports(name) {
            let mut value = crate::environ::unknown(name);
            if name == "PATH" {
                // Not `$PATH`, which is the one it had.
                value.text = "?".into();
            }
            self.vars.export(name, Some(value));
        }
    }

    /// The value of `name` may have changed: it is not put into words anymore.
    fn forget_value(&mut self, name: &str) {
        if name == "IFS" {
            self.vars.set_ifs_changed();
        }
        self.vars.forget(name);
        // Its value may now be anything, an arithmetic expression too.
        if vars::is_identifier(name) && !self.vflags.expressions.contains(name) {
            self.vflags.expressions.insert(name.to_string());
        }
    }

    /// Anything may have changed (`eval`, `source`, an unknown command name).
    fn forget_all(&mut self) {
        self.vars.clear();
        // Including how unquoted values split, and which values are expressions.
        self.vars.set_ifs_changed();
        self.vflags.all_expressions = true;
    }

    /// An assignment of `export`, `local`, `declare`, `typeset`, `readonly`.
    fn declare_assignment(&mut self, decl: &Declaration, n: TsNode, a: &Assignment) {
        if decl.nameref {
            self.vflags.disabled = true;
        }
        if !decl.no_assign && decl.builtin != "unset" {
            self.export_assigned(n, a, decl.exported);
        }
        let local_outside = decl.builtin == "local" && self.in_function == 0 && !self.frame.in_call;
        self.make_local(decl, &a.name);
        if decl.attributes || local_outside || decl.no_assign {
            // `declare -i N=1+1` stores 2; `local` outside a function fails.
            if decl.attributes {
                self.vflags.poisoned.insert(a.name.clone());
            }
            self.forget_value(&a.name);
            return;
        }
        if decl.builtin == "unset" {
            self.forget_value(&a.name);
            return;
        }
        self.assign_var(n, a);
        if decl.readonly {
            self.vflags.readonly.insert(a.name.clone());
        }
    }

    /// A name without a value: `export P`, `local P`, `unset P`, `readonly P`.
    fn declare_name(&mut self, decl: &Declaration, text: &str) {
        if decl.nameref {
            self.vflags.disabled = true;
        }
        // `export "P=x"`: forgotten rather than read.
        let name = text.split(['=', '[']).next().unwrap_or(text);
        if decl.attributes {
            self.vflags.poisoned.insert(name.to_string());
        }
        if decl.readonly {
            self.vflags.readonly.insert(name.to_string());
        }
        self.make_local(decl, name);
        if decl.exported && decl.function_names {
            self.vars.environ_mut().export_function(name);
        } else if decl.exported
            && !decl.no_assign
            && name.len() == text.len()
            && !self.vars.environ().exports(name)
        {
            // `P=x; export P`; one that comes from outside of the flow stays as it is.
            if let Some(v) = self.vars.get(name).cloned() {
                let mut value = crate::environ::unknown(name);
                value.text = v.to_string();
                value.dynamic = false;
                self.vars.export(name, Some(value));
            } else if self.vars.was_set(name) {
                self.vars.export(name, Some(crate::environ::unknown(name)));
            }
        }
        match decl.builtin {
            // The value stays.
            "export" | "readonly" if !decl.attributes && name.len() == text.len() => {}
            // `unset -f f` removes the function; `unset f` the variable, or the function
            // when there is no variable of that name.
            // `unset -fv f` fails: bash unsets neither.
            "unset" if decl.functions && decl.variables => {}
            "unset" if decl.functions => self.vars.undefine(name),
            "unset" => {
                if !decl.variables {
                    self.vars.function_uncertain(name);
                }
                self.forget_value(name);
                if self.vars.environ().exports(name) {
                    self.vars.export(name, None);
                }
            }
            _ => self.forget_value(name),
        }
    }

    /// `local P` in the body of a call: P gets the caller's value back after it.
    fn make_local(&mut self, decl: &Declaration, name: &str) {
        if !self.frame.in_call || self.in_function > 0 || !decl.local() {
            return;
        }
        // In a branch, a loop or a subshell: maybe it is local after it, maybe not.
        if self.frame.guarded > 0 {
            self.frame.maybe_locals.push(name.to_string());
            return;
        }
        if self.frame.locals.iter().any(|(n, _)| n == name) {
            return;
        }
        let value = self.vars.get(name).cloned();
        self.frame.locals.push((name.to_string(), value));
    }

    /// What a command does to the shell's variables.
    fn effects(&mut self, cmd: &Command) {
        let Some(first) = cmd.argv.first() else {
            return;
        };
        if first.dynamic {
            match self.split_name(first) {
                // `P="docker exec db psql"; $P …`: a program can't change the shell.
                Some(n) if !SHELL_STATE.contains(&base_name(&n)) => {}
                // A builtin that may change anything, `cd` too.
                Some(_) => self.unknown_call(),
                // Could be `eval`, `read`, …
                None => self.forget_all(),
            }
            return;
        }
        let name = base_name(&first.text);
        if matches!(name, "eval" | "source" | "." | "coproc") {
            self.forget_everything();
            return;
        }
        if SPECIAL_BUILTINS.contains(&name) {
            // In POSIX mode their prefix assignments stay.
            for a in &cmd.env {
                self.forget_value(&a.name);
            }
        }
        let args = &cmd.argv[1..];
        // `exec {fd}>file` stores the new descriptor in `fd`.
        for w in &cmd.argv {
            if let Some(v) = w.text.strip_prefix('{').and_then(|t| t.strip_suffix('}'))
                && vars::is_identifier(v)
            {
                self.forget_var(v);
            }
        }
        match name {
            // The shell's own `shift` / `set` (not `./set`, `sudo shift`, `env set`).
            "shift" | "set"
                if first.text != name
                    || !cmd
                        .wrappers
                        .iter()
                        .all(|w| matches!(w.name.as_str(), "builtin" | "command")) => {}
            "shift" => self.shift(args),
            "set" => {
                self.set_args(args);
                // `set -a`, `set -o allexport`: every assignment from here on exports.
                for (i, w) in args.iter().enumerate() {
                    let on = w.text.starts_with('-');
                    if !on && !w.text.starts_with('+') || w.text == "--" {
                        break;
                    }
                    let named = args.get(i + 1).is_some_and(|n| n.text == "allexport");
                    if w.text.contains('a') || w.text.ends_with('o') && named {
                        self.vars.environ_mut().export_all(on);
                    }
                }
            }
            // The names an alias or bash's table of programs gives another command.
            "alias" => {
                for w in args {
                    let name = w.text.split_once('=').map(|(n, _)| n);
                    if let Some(name) = name.or(w.dynamic.then_some("*")) {
                        let any = name.contains(['$', '`']);
                        self.vars.environ_mut().rename(if any { "*" } else { name });
                    }
                }
            }
            "hash" | "enable"
                if args
                    .iter()
                    .any(|w| w.text.starts_with(if name == "hash" { "-p" } else { "-f" })) =>
            {
                for w in args {
                    let any = w.dynamic || w.may_split();
                    self.vars
                        .environ_mut()
                        .rename(if any { "*" } else { &w.text });
                }
            }
            "read" | "mapfile" | "readarray" | "getopts" | "unset" | "export" | "declare"
            | "typeset" | "local" | "readonly" => {
                // `builtin export PATH=/x:$PATH`.
                if matches!(name, "export" | "declare" | "typeset") {
                    for (name, value) in args.iter().filter_map(quoted_assignment) {
                        self.vars.export(&name, Some(value));
                    }
                }
                for w in args {
                    if w.dynamic {
                        self.forget_everything();
                        return;
                    }
                    // An option cluster may end in a value (`-raNAME`): every tail of it
                    // counts as a name too.
                    let t = w.text.trim_start_matches(['-', '+']);
                    let n = t.split(['=', '[']).next().unwrap_or(t);
                    if w.text.contains('=') {
                        self.forget_value(n);
                    } else {
                        self.forget_var(n);
                    }
                    if name == "unset" {
                        self.vars.function_uncertain(n);
                    }
                    if w.text.starts_with('-') {
                        for (i, _) in n.char_indices().skip(1) {
                            self.forget_var(&n[i..]);
                        }
                    }
                    if name == "readonly" {
                        self.vflags.readonly.insert(n.to_string());
                    }
                }
                // Reached through `command` / `builtin`: options aren't read here.
                if matches!(
                    name,
                    "export" | "declare" | "typeset" | "local" | "readonly"
                ) {
                    self.vflags.disabled |= args.iter().any(|w| w.text.starts_with(['-', '+']));
                }
            }
            // `printf -v NAME`, `wait -p NAME`, `compgen -V NAME`.
            "printf" | "wait" | "compgen" => {
                let flag = match name {
                    "printf" => 'v',
                    "wait" => 'p',
                    _ => 'V',
                };
                // Options come first, also in clusters (`wait -np NAME`, `-vNAME`).
                let mut i = 0;
                while let Some(w) = args.get(i) {
                    i += 1;
                    if w.dynamic {
                        // `printf "$OPT" P …`: could be `-v`.
                        self.forget_all();
                        return;
                    }
                    let Some(cluster) = w.text.strip_prefix('-') else {
                        break;
                    };
                    if cluster.is_empty() || cluster == "-" {
                        break;
                    }
                    let Some(pos) = cluster.find(flag) else {
                        continue;
                    };
                    let rest = &cluster[pos + 1..];
                    let target = if rest.is_empty() {
                        i += 1;
                        match args.get(i - 1) {
                            Some(t) if !t.dynamic => t.text.as_str(),
                            Some(_) => {
                                self.forget_all();
                                return;
                            }
                            None => break,
                        }
                    } else {
                        rest
                    };
                    let target = target.split('[').next().unwrap_or(target).to_string();
                    self.forget_var(&target);
                }
            }
            "let" => {
                for w in args {
                    if w.dynamic {
                        self.forget_all();
                        return;
                    }
                    self.arithmetic(&w.text, false);
                }
            }
            // A DEBUG, RETURN or ERR trap runs between the commands: nothing is certain
            // anymore. The action (the first operand) runs later; the signals follow it.
            "trap"
                if args
                    .iter()
                    .skip_while(|w| w.text.starts_with('-') && !w.dynamic)
                    .skip(1)
                    .any(|w| {
                        w.dynamic
                            || matches!(
                                w.text.to_ascii_uppercase().as_str(),
                                "DEBUG" | "RETURN" | "ERR" | "SIGDEBUG" | "SIGRETURN" | "SIGERR"
                            )
                    }) =>
            {
                self.vflags.disabled = true;
            }
            _ => {}
        }
    }

    /// `shift [n]`: the first n arguments go (none when there are fewer).
    fn shift(&mut self, args: &[Word]) {
        let n = match args {
            [] => Some(1),
            [w] if !w.dynamic => w.text.parse::<usize>().ok(),
            _ => None,
        };
        let (known, exact) = (self.vars.params().args.len(), self.vars.params().exact);
        let Some(n) = n.filter(|n| *n <= known || exact) else {
            self.vars.forget_params();
            return;
        };
        if n > known {
            // Fails; nothing changes.
            return;
        }
        let mut next = self.vars.params().clone();
        next.args.drain(..n);
        self.vars.set_params(next);
    }

    /// `set -- a b`, `set a b` (not `set -e`): new arguments.
    fn set_args(&mut self, args: &[Word]) {
        let mut i = 0;
        let new = loop {
            let Some(w) = args.get(i) else {
                // Options only.
                return;
            };
            if w.dynamic {
                self.vars.forget_params();
                return;
            }
            let t = w.text.as_str();
            match t {
                "--" => break &args[i + 1..],
                // Without words after it, the arguments stay.
                "-" if i + 1 == args.len() => return,
                "-" => break &args[i + 1..],
                // `-o name`, `-eo pipefail`, `-oo errexit pipefail`: each `o` takes the
                // next word (an unquoted `$OPT` may be several).
                _ if t.starts_with(['-', '+']) => {
                    let names = t[1..].matches(['o', 'O']).count();
                    if args[i + 1..]
                        .iter()
                        .take(names)
                        .any(|w| w.dynamic || w.may_split())
                    {
                        self.vars.forget_params();
                        return;
                    }
                    i += 1 + names;
                }
                _ => break &args[i..],
            }
        };
        let (words, exact) = self.call_args(new);
        let next = Params {
            args: words,
            exact,
            ..self.vars.params().clone()
        };
        self.vars.set_params(next);
    }

    /// Arithmetic text (`P++`, `$((P = 1))`, `a[i=0]`, `let`, `((…))`): what it assigns
    /// is forgotten; through `$N` or `!` it could be any variable. Bash also evaluates
    /// the value of every variable it names as an expression, which may assign too
    /// (`A='P=2'; ((A))`). `skip_first`: the first name is not evaluated (`a` of
    /// `a[i]`, `P` of `${P:1}`).
    fn arithmetic(&mut self, text: &str, skip_first: bool) {
        if self.evaluates_expression(text, skip_first) {
            self.forget_all();
            return;
        }
        self.assignments_in(text);
    }

    /// What `${P:=x}`-like text assigns (not evaluated as arithmetic).
    fn assignments_in(&mut self, text: &str) {
        if !vars::assigns(text) {
            return;
        }
        let body = text.strip_prefix('$').unwrap_or(text);
        if body.contains(['$', '!', '`']) {
            self.forget_all();
            return;
        }
        let names: Vec<String> = vars::identifiers(text)
            .map(|(_, n)| n.to_string())
            .collect();
        for n in names {
            self.forget_var(&n);
        }
    }

    /// Whether arithmetic `text` names a variable whose value may be an expression:
    /// known and not a plain number, or set from something shlens doesn't know. A
    /// variable this flow never set (from the environment) is not counted.
    fn evaluates_expression(&self, text: &str, skip_first: bool) -> bool {
        vars::identifiers(text)
            .skip(usize::from(skip_first))
            .any(|(_, name)| match self.vars.get(name) {
                Some(v) => !vars::is_integer(v),
                None => self.vflags.all_expressions || self.vflags.expressions.contains(name),
            })
    }

    /// Forgets what the expansions in `n` may assign (`${P:=x}`, `$((P++))`, subscripts,
    /// `[[ … -eq … ]]`), before its words are read. Not inside `$(…)`: a subshell.
    fn risky(&mut self, n: TsNode) {
        if self.vars.is_empty()
            && self.vflags.expressions.is_empty()
            && !self.vflags.all_expressions
            && !self.text(n).contains("IFS")
        {
            return;
        }
        let mut stack = vec![n];
        while let Some(k) = stack.pop() {
            if let Some(h) = self.heredoc_at(k) {
                self.risky_body(h);
                continue;
            }
            match k.kind() {
                "command_substitution" | "process_substitution" => {}
                "arithmetic_expansion" => self.arithmetic(self.text(k), false),
                "subscript" => self.arithmetic(self.text(k), true),
                "expansion" => {
                    // `${P:off:len}` and `${a[i]}` evaluate arithmetic.
                    let offset = all_children(k)
                        .iter()
                        .any(|c| c.kind() == "subscript" || self.text(*c) == ":");
                    if offset {
                        self.arithmetic(self.text(k), true);
                    } else {
                        self.assignments_in(self.text(k));
                    }
                }
                "binary_expression" if is_arithmetic_test(k, self.src) => {
                    self.arithmetic(self.text(k), false);
                }
                _ => {
                    let mut c = k.walk();
                    stack.extend(k.named_children(&mut c));
                }
            }
        }
    }

    /// [`Lower::risky`] for the expansions of an unquoted heredoc body.
    fn risky_body(&mut self, h: &Heredoc) {
        for e in &h.expansions {
            let text = h.text_of(&e.range);
            match e.kind {
                ExpansionKind::Arithmetic => self.arithmetic(text, false),
                ExpansionKind::Variable if text.starts_with("${") => {
                    // `${P:off:len}` and `${a[i]}` evaluate arithmetic.
                    let rest = text[2..].trim_start_matches(|c: char| {
                        c.is_ascii_alphanumeric() || matches!(c, '_' | '#' | '!')
                    });
                    let offset = rest.starts_with('[')
                        || (rest.starts_with(':') && !rest[1..].starts_with(['-', '=', '?', '+']));
                    if offset {
                        self.arithmetic(text, true);
                    } else {
                        self.assignments_in(text);
                    }
                }
                _ => {}
            }
        }
    }

    /// Before a loop: the second round sees what the first one set at its end, so a
    /// value is known inside only if nothing in the loop can change it. A loop that may
    /// change how a later round reads values (a function defined in it, an attribute,
    /// `trap`, `eval`, a builtin assigning a name known only at runtime, arithmetic that
    /// evaluates an expression) uses no values at all.
    fn loop_start(&mut self, n: TsNode) -> LoopGuard {
        let text = self.text(n);
        // A larger loop is not read.
        let big = text.len() > MAX_LOOP_TEXT;
        let ifs = big || vars::identifiers(text).any(|(_, t)| t == "IFS");
        if ifs {
            self.vflags.ifs_loops += 1;
        }
        // A later round may call a function an earlier one defined or unset.
        if self.in_function == 0 {
            // A function the loop defines: in a later round its name calls it.
            for name in self.function_changes(n).defined {
                self.vars.maybe_function(&name);
            }
            if self.vars.has_functions() && self.may_define_functions(n) {
                self.vars.functions_uncertain();
            }
        }
        if !text.is_empty() && self.in_function == 0 {
            self.exported_in_loop(n);
        }
        let mut suspend = big;
        let mut risky = Vec::new();
        let mut stack = vec![n];
        let mut seen = 0;
        while !suspend && let Some(k) = stack.pop() {
            seen += 1;
            if let Some(h) = self.heredoc_at(k) {
                risky.push(k);
                suspend = h.expansions.iter().any(|e| {
                    e.kind == ExpansionKind::Arithmetic
                        && self.loop_arithmetic_unsafe(h.text_of(&e.range))
                });
                continue;
            }
            suspend = seen > MAX_LOOP_NODES
                || match k.kind() {
                    "function_definition" => true,
                    "declaration_command" | "unset_command" => !self.plain_declaration(k),
                    "command" => self.may_change_anything(k) || self.assigns_unknown_name(k),
                    "arithmetic_expansion" => {
                        risky.push(k);
                        self.loop_arithmetic_unsafe(self.text(k))
                    }
                    "binary_expression" if is_arithmetic_test(k, self.src) => {
                        risky.push(k);
                        self.loop_arithmetic_unsafe(self.text(k))
                    }
                    "subscript" | "expansion" => {
                        risky.push(k);
                        false
                    }
                    "compound_statement" | "c_style_for_statement" => {
                        // `(( … ))`, `for (( … ))`
                        let t = self.text(k);
                        let arith = t.starts_with("((") || k.kind() == "c_style_for_statement";
                        arith && self.loop_arithmetic_unsafe(t)
                    }
                    _ => false,
                };
            let mut c = k.walk();
            stack.extend(k.named_children(&mut c));
        }
        if suspend {
            self.forget_all();
            self.vflags.suspended += 1;
            return LoopGuard { ifs, suspend };
        }
        // A name written anywhere but in `$P` / `${P}` may be assigned (`P=`, `read P`,
        // `((P++))`, `${P:=x}`, `for P`).
        let b = text.as_bytes();
        let mut forget = Vec::new();
        for (pos, t) in vars::identifiers(text) {
            if self.vars.get(t).is_none() {
                continue;
            }
            let end = pos + t.len();
            let plain = (pos >= 1 && b[pos - 1] == b'$')
                || (pos >= 2 && &b[pos - 2..pos] == b"${" && b.get(end) == Some(&b'}'));
            if !plain {
                forget.push(t.to_string());
            }
        }
        for t in forget {
            self.forget_value(&t);
        }
        for k in risky {
            self.risky(k);
        }
        LoopGuard { ifs, suspend }
    }

    /// What a loop assigns holds for its first commands in a later round: `for i in 1 2;
    /// do ls; PATH=/tmp/x:$PATH; done`.
    fn exported_in_loop(&mut self, n: TsNode) {
        let mut found = Vec::new();
        let mut stack = vec![(n, false)];
        while let Some((k, declared)) = stack.pop() {
            match k.kind() {
                "variable_assignment" => found.push((k, declared)),
                // Only for that command, or not in this shell.
                "command" | "subshell" | "command_substitution" | "function_definition" => continue,
                _ => {}
            }
            let export = k.kind() == "declaration_command" && {
                let t = self.text(k);
                t.starts_with("export")
                    || t.starts_with("declare -x")
                    || t.starts_with("typeset -x")
            };
            let mut c = k.walk();
            stack.extend(k.named_children(&mut c).map(|c| (c, export)));
        }
        if found.is_empty() {
            return;
        }
        let mut before = self.vars.mark();
        for (k, declared) in found {
            let a = self.assignment(k);
            self.export_assigned(k, &a, declared);
        }
        self.vars.may_have_exported(&mut before);
    }

    /// Arithmetic in a loop that may assign a variable shlens can't name, or evaluate an
    /// expression (in a later round it may have changed anything before it).
    fn loop_arithmetic_unsafe(&self, text: &str) -> bool {
        (vars::assigns(text) && text.contains(['$', '!', '`']))
            || self.evaluates_expression(text, false)
    }

    /// A declaration that only sets or exports plain names (`local x=1`, `export A`).
    fn plain_declaration(&self, n: TsNode) -> bool {
        let builtin = self.text(n).split_whitespace().next().unwrap_or("");
        if builtin == "readonly" {
            return false;
        }
        named_children(n).iter().all(|k| match k.kind() {
            "variable_assignment" => k
                .child_by_field_name("name")
                .is_some_and(|name| name.kind() == "variable_name"),
            "variable_name" | "word" => {
                let t = self.text(*k);
                vars::is_identifier(t)
                    || t.strip_prefix('-')
                        .is_some_and(|o| o.chars().all(|c| "xg".contains(c)))
            }
            "comment" => true,
            _ => false,
        })
    }

    /// `read`, `unset`, `printf -v`, `let`, … with a name or option known only at
    /// runtime.
    fn assigns_unknown_name(&self, n: TsNode) -> bool {
        let words: Vec<(String, bool, bool, bool)> = all_children(n)
            .into_iter()
            .filter(|k| {
                k.is_named()
                    && !k.kind().ends_with("redirect")
                    && k.kind() != "variable_assignment"
                    && k.kind() != "comment"
            })
            .map(|k| {
                self.word_parts(
                    k.named_child(0)
                        .filter(|_| k.kind() == "command_name")
                        .unwrap_or(k),
                )
            })
            .collect();
        let Some((name, false, _, _)) = words.first() else {
            return false;
        };
        let args = &words[1..];
        match name.as_str() {
            "read" | "unset" | "mapfile" | "readarray" | "getopts" | "export" | "declare"
            | "typeset" | "local" => args.iter().any(|w| w.1),
            // Options come first.
            "printf" | "wait" | "compgen" => args.first().is_some_and(|w| w.1),
            "let" => args
                .iter()
                .any(|w| w.1 || self.loop_arithmetic_unsafe(&w.0)),
            "readonly" | "trap" => true,
            _ => false,
        }
    }

    /// Whether a command (not lowered yet) may change any variable: `eval`, `source`,
    /// `.`, `trap`, a function of the flow, a name only known at runtime; also behind
    /// `command` / `builtin`.
    fn may_change_anything(&self, n: TsNode) -> bool {
        let mut words = all_children(n).into_iter().filter(|k| {
            k.is_named() && !k.kind().ends_with("redirect") && k.kind() != "variable_assignment"
        });
        let Some(first) = words.next() else {
            return false;
        };
        let mut name = self.word_parts(first.named_child(0).unwrap_or(first));
        while !name.1 && matches!(name.0.as_str(), "command" | "builtin") {
            let Some(next) = words
                .by_ref()
                .map(|w| self.word_parts(w))
                .find(|w| w.1 || !w.0.starts_with('-'))
            else {
                return false;
            };
            name = next;
        }
        let (name, dynamic, _, _) = name;
        dynamic
            || matches!(
                base_name(&name),
                "eval" | "source" | "." | "trap" | "coproc"
            )
            || self.vars.function(&name).is_some()
    }

    /// After a loop: what it set is not known (it may have run any number of times).
    fn loop_end(&mut self, mut mark: Mark, guard: LoopGuard) {
        self.vars.forget_since(&mut mark);
        if guard.ifs {
            self.vflags.ifs_loops -= 1;
        }
        if guard.suspend {
            self.vflags.suspended -= 1;
        }
    }

    // ---------------------------------------------------------------- specials

    /// Nested shell code and embedded code in other languages.
    fn specials(&mut self, cmd: &mut Command) {
        // The last redirect of stdin counts (`<<A <<B` reads B, `<<A < f` the file).
        let heredoc = stdin_text(&cmd.redirects);
        // The code it runs sees the variables in front of the command.
        let own = own_env(cmd);
        if own.is_empty() {
            self.specials_with(cmd, heredoc);
            return;
        }
        let environ = self.vars.keep_environ();
        for a in own {
            match a.name.strip_prefix("BASH_FUNC_") {
                Some(f) => {
                    let name = f.trim_end_matches(['%', '(', ')']);
                    self.vars.environ_mut().export_function(name);
                }
                None => self.vars.export(&a.name, a.value),
            }
        }
        self.specials_with(cmd, heredoc);
        self.vars.restore_environ(&environ);
    }

    /// [`Lower::specials`] with the text the command reads on stdin, if it is given
    /// (`heredoc`): its own heredoc, or the one `ssh` passes on to the command it runs.
    fn specials_with(&mut self, cmd: &mut Command, heredoc: Option<Word>) {
        let Some(name) = cmd.argv.first().map(|w| base_name(&w.text).to_string()) else {
            return;
        };
        // `/tmp/x/bash -c …`: what a program of that name does with the code is not known.
        // Code for an interpreter is shown all the same.
        let interpreter = matches!(
            name.as_str(),
            "python" | "python3" | "node" | "js-exec" | "bun" | "ruby" | "perl"
        );
        if !interpreter && !program::usual_place(&cmd.argv[0].text) {
            return;
        }
        match name.as_str() {
            "sh" | "bash" | "zsh" | "dash" => {
                let args = shell_args(&cmd.argv[1..]);
                // `bash <<EOF … EOF` or `bash -s <<EOF`: the heredoc is the script.
                let code = match (args.code, args.script) {
                    (Some(c), _) => Some(c.clone()),
                    (None, None) => heredoc.clone(),
                    // `bash /dev/stdin <<EOF`
                    (None, Some(f)) if is_stdin_file(f) => heredoc.clone(),
                    (None, Some(_)) => None,
                };
                // `sh -c *.sh`: the code is the first word the glob makes, the others are
                // its parameters (as for `flock lk -c *.sh`, `wrappers::shell_code`).
                if args.code.is_some_and(Word::may_split) {
                    self.counters.unread.insert(cmd.id);
                    self.counters.error = true;
                    return;
                }
                // `xargs -I{} sh -c 'cp {} d'`: the inputs become part of the code.
                if placeholder(cmd).is_some_and(|token| self.inputs_as_code(cmd, token)) {
                    return;
                }
                if let Some(code) = code {
                    if code.dynamic || code.may_split() {
                        // What runs is only known at runtime.
                        self.counters.error = true;
                        return;
                    }
                    let params = self.shell_params(cmd, &args);
                    let cwd = run_cwd(cmd);
                    cmd.inner = Some(Box::new(self.nested(&code, cwd, params)));
                }
            }
            "python" | "python3" | "node" | "js-exec" | "bun" | "ruby" | "perl" => {
                let lang = match name.as_str() {
                    "python" | "python3" => "python",
                    "ruby" => "ruby",
                    "perl" => "perl",
                    _ => "javascript",
                };
                // A heredoc is the program when the arguments name none (`python <<EOF`,
                // `python - <<EOF`); with a script or module it is their input.
                let args = interpreter_args(&name, &cmd.argv[1..]);
                // `python -c *.py`: the code is the first word the glob makes, the others
                // are the program's arguments.
                if args.code.as_ref().is_some_and(Word::may_split) {
                    self.counters.unread.insert(cmd.id);
                    return;
                }
                let code = match args {
                    InterpreterArgs { code: Some(c), .. } => Some(c),
                    InterpreterArgs {
                        module: None,
                        script: None,
                        ..
                    } => heredoc.clone(),
                    _ => None,
                };
                if let Some(code) = code {
                    cmd.embedded = Some(Embedded {
                        language: lang.into(),
                        source: code.text,
                        span: code.span,
                    });
                }
            }
            "sqlite3" => {
                if let Some(h) = heredoc {
                    cmd.embedded = Some(Embedded {
                        language: "sql".into(),
                        source: h.text,
                        span: h.span,
                    });
                }
            }
            "awk" | "gawk" | "mawk" | "nawk" => {
                if let Some(script) = crate::ops::text::awk_script(&cmd.argv[1..]) {
                    cmd.embedded = Some(Embedded {
                        language: "awk".into(),
                        source: script.text.clone(),
                        span: script.span,
                    });
                }
            }
            "find" => self.find_exec(cmd),
            "fd" | "fdfind" => self.fd_exec(cmd),
            "hyperfine" => self.hyperfine(cmd),
            "watchexec" => self.watchexec(cmd),
            "just" => self.just_command(cmd),
            "ssh" => {
                // Another machine, with variables of its own.
                let environ = self.vars.keep_environ();
                self.vars.clear_environ();
                self.ssh(cmd);
                self.vars.restore_environ(&environ);
            }
            "sudo" | "su" | "runuser" | "flock" | "script" => self.shell_runner(cmd, &name),
            // Shells whose code is not read.
            "ksh" | "mksh" | "ash" | "fish" | "csh" | "tcsh" | "busybox" => {
                self.counters.error |= cmd.argv[1..]
                    .iter()
                    .any(|w| w.text.starts_with('-') && w.text.contains('c'));
            }
            // `. /dev/stdin <<EOF`: code that is not read.
            "source" | "." => {
                self.counters.error |=
                    heredoc.is_some() && cmd.argv.get(1).is_some_and(is_stdin_file);
            }
            "eval" => self.eval(cmd),
            "trap" => self.trap(cmd),
            "nu" => {
                cmd.embedded = crate::ops::modern::nu_embedded(&cmd.argv[1..], heredoc);
            }
            _ => {}
        }
    }

    /// `xargs -I{} sh -c 'cp {} d'`, `find -exec sh -c 'cp {} d'`: what the inputs add to
    /// the code is not known. Returns whether they are all of it (`sh -c '{}'`).
    fn inputs_as_code(&mut self, cmd: &Command, token: &str) -> bool {
        if !matches!(
            cmd.name().map(base_name),
            Some("sh" | "bash" | "zsh" | "dash")
        ) {
            return false;
        }
        let Some(code) = shell_args(&cmd.argv[1..]).code else {
            return false;
        };
        self.counters.error |= code.text.contains(token);
        code.text.trim() == token
    }

    /// `eval WORDS…`: the words, joined with blanks, run as code of this shell. What it
    /// changes is not followed (see [`Lower::effects`]); nor are functions it may call.
    fn eval(&mut self, cmd: &mut Command) {
        let words = &cmd.argv[1..];
        let words = match words.first() {
            Some(w) if w.text == "--" => &words[1..],
            _ => words,
        };
        let (Some(first), Some(last)) = (words.first(), words.last()) else {
            return;
        };
        let known = !words.iter().any(|w| w.dynamic || w.may_split());
        let mut code = first.clone();
        code.text = crate::ops::remote::joined(words);
        code.span.end = last.span.end.max(code.span.end);
        if !known || xargs_adds(cmd) || self.vars.has_functions() || !self.remote_budget(&code) {
            self.counters.error = true;
            return;
        }
        let node = self.nested(&code, run_cwd(cmd), Params::default());
        let (directory, function) = changes_shell(&node);
        if directory {
            self.dirs_unknown();
        }
        // It runs in this shell: what it exports stays.
        if let Some(environ) = self.nested_environ.take() {
            self.vars.adopt_environ(environ);
        }
        // Calls of a function it defines are not followed.
        self.counters.error |= function;
        cmd.inner = Some(Box::new(node));
    }

    /// `trap CODE SIGNAL…`: code that runs later, wherever the shell is then. `trap -
    /// SIGNAL`, `trap SIGNAL` and `trap -p` set none.
    fn trap(&mut self, cmd: &mut Command) {
        let words = &cmd.argv[1..];
        let words = match words.first() {
            Some(w) if w.text == "--" => &words[1..],
            Some(w) if w.text.starts_with('-') && !w.dynamic => return,
            _ => words,
        };
        let [code, _, ..] = words else { return };
        let reset = !code.text.is_empty() && code.text.bytes().all(|b| b.is_ascii_digit());
        if code.text.is_empty() || (reset && !code.dynamic) {
            return;
        }
        let known = !code.dynamic && !code.may_split();
        if !known || self.vars.has_functions() || !self.remote_budget(code) {
            self.counters.error = true;
            return;
        }
        let node = self.nested(code, Some("$PWD".into()), Params::default());
        cmd.inner = Some(Box::new(node));
    }

    /// `sudo -s CMD…`, `su -c CODE`, `flock FILE -c CODE`, `script -c CODE`: another shell
    /// runs the code, a nested flow. `sudo -s` joins its words: they must be known as
    /// written (as for `ssh`). A login shell (`sudo -i`, `su -`) starts in the home folder
    /// when it can go there: the directory is not known (`$PWD`).
    fn shell_runner(&mut self, cmd: &mut Command, name: &str) {
        let Some(sc) = crate::wrappers::shell_code(name, &cmd.argv[1..]) else {
            return;
        };
        if sc.code.dynamic || (!sc.words.is_empty() && self.remote_command(&sc.words).is_none()) {
            self.counters.error = true;
            return;
        }
        let cwd = match (&sc.dir, sc.login) {
            (Some(d), _) => Some(path::join(run_cwd(cmd).as_deref(), d)),
            (None, true) => Some("$PWD".to_string()),
            (None, false) => run_cwd(cmd),
        };
        cmd.inner = Some(Box::new(self.nested(&sc.code, cwd, Params::default())));
    }

    /// `ssh host CMD…`: ssh joins the command words with blanks and the shell there
    /// parses the text again, an inner flow whose commands carry an `ssh` wrapper. With
    /// no command, the login shell there reads its commands from stdin (`ssh host <<EOF`).
    /// When the local shell expands something in the words that shlens doesn't know, the
    /// text is not known: no inner flow.
    fn ssh(&mut self, cmd: &mut Command) {
        // `xargs` adds words at runtime: at the end, or in place of its placeholder.
        let added = cmd.wrappers.iter().any(|w| {
            w.name == "xargs"
                && w.placeholder()
                    .is_none_or(|p| cmd.argv.iter().any(|a| a.text.contains(p)))
        });
        if added {
            self.counters.error = true;
            return;
        }
        let Some(s) = crate::ops::remote::ssh_args(&cmd.argv[1..]) else {
            // What is an option, the host or a command is not known.
            self.counters.error |= cmd.argv.iter().any(|w| w.dynamic || w.may_split());
            return;
        };
        if s.mode != crate::ops::remote::SshMode::Connect {
            return;
        }
        // Without `-n`, ssh sends its stdin to the command there.
        let stdin = stdin_text(&cmd.redirects).filter(|_| !s.no_stdin);
        let mut inner = if !s.has_command() {
            match stdin {
                Some(code) if !s.no_command && !code.dynamic => {
                    self.nested(&code, None, Params::default())
                }
                Some(_) if !s.no_command => {
                    self.counters.error = true;
                    return;
                }
                _ => return,
            }
        } else {
            let Some(code) = self.remote_command(s.command) else {
                self.counters.error = true;
                return;
            };
            if self.counters.remote + code.text.len() > REMOTE_BUDGET {
                self.counters.error = true;
                return;
            }
            self.counters.remote += code.text.len();
            let mut node = self.nested(&code, None, Params::default());
            // One command there reads the heredoc: `ssh host 'bash -s' <<EOF`,
            // `ssh host python3 - <<EOF`.
            if let (Some(text), Node::Command(c)) = (stdin, &mut node)
                && c.inner.is_none()
                && c.embedded.is_none()
            {
                self.deeper(1 + STATEMENT, |l| l.specials_with(c, Some(text)));
            }
            node
        };
        let wrapper = Wrapper {
            name: "ssh".into(),
            args: s.own.to_vec(),
            note: Some(crate::ops::remote::note(&s)),
        };
        mark_remote(&mut inner, &wrapper);
        cmd.inner = Some(Box::new(inner));
    }

    /// A heredoc that reached an `ssh` command after it was built (`a && ssh host
    /// 'bash -s' <<EOF`: a trailing redirect binds to the whole list).
    fn ssh_heredoc(&mut self, cmd: &mut Command) {
        if !cmd
            .argv
            .first()
            .is_some_and(|w| program::runs(&w.text, "ssh"))
        {
            return;
        }
        let Some(Node::Command(c)) = cmd.inner.as_deref_mut() else {
            return;
        };
        let Some(wrapper) = c.wrappers.first().filter(|w| w.name == "ssh").cloned() else {
            return;
        };
        if c.inner.is_some() || c.embedded.is_some() {
            return;
        }
        let Some(s) = crate::ops::remote::ssh_args(&cmd.argv[1..]) else {
            return;
        };
        let Some(text) = stdin_text(&cmd.redirects).filter(|_| !s.no_stdin) else {
            return;
        };
        self.deeper(1 + STATEMENT, |l| l.specials_with(c, Some(text)));
        if let Some(n) = c.inner.as_deref_mut() {
            mark_remote(n, &wrapper);
        }
    }

    /// The text `ssh` sends for its command words, as one word in the outer source;
    /// `None` when the local shell expands something in them whose result is not known:
    /// an unknown value or `$(…)`, a glob, a `~` (the home folder here; also inside a
    /// known value, which bash expanded when it was assigned), or `$'…'` next to other
    /// text.
    fn remote_command(&self, words: &[Word]) -> Option<Word> {
        // In nested code that doesn't map onto the source, a word's own text is not
        // there: decided by what the code may hold.
        let fixed = self.fixed_span.is_some();
        if fixed && (self.orig.contains("$'") || self.orig.contains("$\"")) {
            return None;
        }
        for w in words {
            if w.dynamic || w.may_split() {
                return None;
            }
            if fixed {
                // What may be an expansion here, quoted or not.
                if w.text.contains(['~', '{']) {
                    return None;
                }
                continue;
            }
            let raw = self.full_source_slice(w.span);
            if is_ansi_string(raw) {
                // Decoded (else the word is dynamic); nothing in it is expanded.
                continue;
            }
            if raw.contains("$'") || raw.contains("$\"") || expands_here(raw) {
                return None;
            }
            if w.text.contains('~') && raw.contains('$') {
                return None;
            }
        }
        let (first, last) = (words.first()?, words.last()?);
        Some(Word {
            text: crate::ops::remote::joined(words),
            dynamic: false,
            glob: false,
            braces: false,
            quoted: false,
            span: Span {
                start: first.span.start,
                end: last.span.end.max(first.span.start),
            },
        })
    }

    /// `sh -c CODE NAME ARGS…` (NAME is `$0`), `bash -s ARGS…`: what the shell's code
    /// sees as `$0` and its arguments.
    fn shell_params(&self, cmd: &Command, args: &ShellArgs) -> Params {
        let (mut words, mut exact) = self.call_args(args.rest);
        // `xargs` adds words at the end.
        if cmd
            .wrappers
            .iter()
            .any(|w| w.name == "xargs" && w.placeholder().is_none())
        {
            exact = false;
        }
        // Without a NAME after the code, `$0` is the shell's name as called.
        let zero = if args.code.is_some() && !words.is_empty() {
            words.remove(0).value().cloned()
        } else if args.code.is_none() || exact {
            cmd.name().map(Into::into)
        } else {
            None
        };
        Params {
            zero,
            function: None,
            args: words,
            exact,
        }
    }

    /// Parses shell code found inside a word or heredoc as a nested flow, `params` its
    /// `$0` and arguments.
    fn nested(&mut self, code: &Word, cwd: Option<String>, params: Params) -> Node {
        let joined = heredoc::join_lines(&code.text);
        let prepared = heredoc::prepare(&joined.text);
        let Some(tree) = parse_tree(&prepared.text) else {
            return Node::Opaque {
                text: code.text.clone(),
                span: code.span,
            };
        };
        // Spans map 1:1 when the text appears verbatim inside the word.
        let verbatim = if self.fixed_span.is_some() || code.text.is_empty() {
            None
        } else {
            let outer = self.full_source_slice(code.span);
            outer
                .find(code.text.as_str())
                .and_then(|pos| Some(self.position(code.span.start)? + pos))
        };
        let (fixed_span, (offset, written, joins)) = match verbatim {
            Some(at) => (None, self.part(at, &joined.cuts)),
            None => (
                Some(self.fixed_span.unwrap_or(code.span)),
                (0, code.text.as_str(), joined.cuts.clone()),
            ),
        };
        if has_real_error(tree.root_node(), &prepared.text)
            || !prepared.complete()
            || !joined.complete
        {
            self.counters.error = true;
        }
        let counters = &mut *self.counters;
        let vars = Vars::for_shell(params, self.vars.environ());
        let mut lower = Lower {
            src: &prepared.text,
            orig: &joined.text,
            cuts: &prepared.cuts,
            heredocs: &prepared.heredocs,
            prefixes: &prepared.prefixes,
            prefixes_taken: Default::default(),
            scanned: &prepared.substitutions,
            scanned_taken: Default::default(),
            written,
            joins: &joins,
            offset,
            fixed_span,
            counters,
            cwd,
            dir_stack: DirStack::default(),
            oldpwd: None,
            depth: self.depth + 1,
            // Another shell: it sees exported variables only. Simple and safe: no values
            // for its words, but what they make its commands run.
            vars,
            vflags: VarFlags::default(),
            in_function: 0,
            frame: Frame::default(),
            masked: Default::default(),
            masking: false,
            in_declaration: false,
            trailing: Vec::new(),
            fd_words: FdWords::default(),
            unread: Unread::default(),
            pending: Pending::default(),
            nested_environ: None,
        };
        let node = lower.program(tree.root_node());
        let environ = std::rc::Rc::clone(lower.vars.environ());
        self.nested_environ = Some(environ);
        node
    }

    /// The outer source text for a span (spans are in outer coordinates).
    fn full_source_slice(&self, span: Span) -> &'a str {
        match (self.position(span.start), self.position(span.end)) {
            (Some(start), Some(end)) => self.orig.get(start..end).unwrap_or(""),
            _ => "",
        }
    }

    /// `find … -exec cmd {} \;` → the exec'd command(s) as a nested flow.
    fn find_exec(&mut self, cmd: &mut Command) {
        if xargs_adds(cmd) {
            let execs = crate::ops::files::find_execs(&cmd.argv[1..]);
            self.counters.error |= !matches!(execs, crate::ops::files::FindExecs::None);
            return;
        }
        let execs = match crate::ops::files::find_execs(&cmd.argv[1..]) {
            crate::ops::files::FindExecs::Execs(execs) => execs,
            crate::ops::files::FindExecs::Unterminated => {
                self.counters.error = true;
                return;
            }
            crate::ops::files::FindExecs::None => return,
        };
        let mut items = Vec::new();
        for exec in execs {
            // `find -exec find -exec …`: each a level deeper.
            if self.depth + STATEMENT > MAX_DEPTH {
                self.counters.error = true;
                return;
            }
            // … and each copies the rest of the line: counted as `fd -x` and `ssh` count it.
            let size: usize = exec.argv.iter().map(|w| w.text.len() + 1).sum();
            if self.counters.remote + size > REMOTE_BUDGET {
                self.counters.error = true;
                return;
            }
            self.counters.remote += size;
            let span = Span {
                start: exec.argv[0].span.start,
                end: exec
                    .argv
                    .last()
                    .map_or(exec.argv[0].span.end, |w| w.span.end),
            };
            let id = self.next_id();
            let group = self.next_group();
            // `-execdir` / `-okdir` run in each matched file's directory, not `find`'s cwd.
            let cwd = if exec.in_match_dir {
                None
            } else {
                run_cwd(cmd)
            };
            let mut inner = Command {
                id,
                group,
                argv: exec.argv,
                wrappers: Vec::new(),
                env: Vec::new(),
                redirects: Vec::new(),
                substitutions: Vec::new(),
                embedded: None,
                inner: None,
                function_call: None,
                cwd,
                op: None,
                span,
            };
            let foreign = unwrap_wrappers(&mut inner);
            self.keep_environ(&inner);
            // `-exec ssh host cat {} \;`: the found names become part of the command text
            // there, which is then not known.
            let each_name_there = inner.name().map(base_name) == Some("ssh")
                && inner.argv.iter().any(|w| w.text.contains("{}"));
            if foreign {
                self.counters.unread.insert(inner.id);
            } else if each_name_there {
                self.counters.error = true;
            } else if !self.inputs_as_code(&inner, "{}") {
                self.deeper(STATEMENT, |l| l.specials(&mut inner));
            }
            items.push(Node::Command(Box::new(inner)));
        }
        cmd.inner = seq(items).map(Box::new);
    }

    /// `fd … -x CMD… \;` / `-X`: each command runs directly (no shell) for each found
    /// file or once with all, in the folder of `-C`; without a `{}` the path is added
    /// at the end. As for `find -exec`, its inner flow.
    fn fd_exec(&mut self, cmd: &mut Command) {
        let Some(runs) = crate::ops::modern::fd_runs(&cmd.argv[1..]) else {
            return;
        };
        if xargs_adds(cmd) {
            self.counters.error = true;
            return;
        }
        let cwd = match &runs.base {
            Some(b) if b.dynamic => {
                self.counters.error = true;
                return;
            }
            Some(b) => Some(path::join(run_cwd(cmd).as_deref(), &b.text)),
            None => run_cwd(cmd),
        };
        let mut items = Vec::new();
        for words in runs.commands {
            let Some(node) = self.exec_words(words, cwd.clone(), true) else {
                self.counters.error = true;
                return;
            };
            items.push(node);
        }
        cmd.inner = seq(items).map(Box::new);
    }

    /// `hyperfine CMD…`: each command, `--setup`, `--reference`, the `--prepare`,
    /// `--conclude` and `--cleanup` hooks run in a shell of their own (`sh -c`, or the
    /// shell of `-S`), or with `-N` directly (when a shell would read the same words).
    /// A command with a parameter (`{name}` of `-L` / `-P`) is only known at runtime.
    fn hyperfine(&mut self, cmd: &mut Command) {
        match self.hyperfine_runs(cmd) {
            Some(inner) => cmd.inner = Some(Box::new(inner)),
            None => {
                self.counters.error |= crate::ops::modern::hyperfine_runs(&cmd.argv[1..])
                    .is_some_and(|h| !h.codes.is_empty());
            }
        }
    }

    fn hyperfine_runs(&mut self, cmd: &Command) -> Option<Node> {
        if xargs_adds(cmd) {
            return None;
        }
        let h = crate::ops::modern::hyperfine_runs(&cmd.argv[1..])?;
        let with_parameter = |c: &Word| {
            h.parameters
                .iter()
                .any(|p| c.text.contains(&format!("{{{p}}}")))
        };
        if h.codes.iter().any(|c| c.dynamic || with_parameter(c)) {
            return None;
        }
        // Each is known before any is parsed.
        enum Run {
            Code(Word),
            Words(Vec<Word>),
        }
        let mut runs = Vec::new();
        for code in &h.codes {
            runs.push(match h.shell {
                crate::ops::modern::RunShell::Shell => {
                    Run::Code(self.remote_command(std::slice::from_ref(code))?)
                }
                crate::ops::modern::RunShell::Direct => {
                    Run::Words(crate::ops::modern::direct_words(code)?)
                }
            });
        }
        let cwd = run_cwd(cmd);
        let mut items = Vec::new();
        for run in runs {
            items.push(match run {
                Run::Code(code) => {
                    if !self.remote_budget(&code) {
                        return None;
                    }
                    self.nested(&code, cwd.clone(), Params::default())
                }
                Run::Words(words) => self.exec_words(words, cwd.clone(), false)?,
            });
        }
        seq(items)
    }

    /// `watchexec CMD…`: the words joined with blanks, run by a shell (`$SHELL`, else
    /// `sh`; `--shell`), or as they are with `-n` / `--shell=none`; in `--workdir`.
    fn watchexec(&mut self, cmd: &mut Command) {
        // The shell of `$SHELL`: one set for the command may be any.
        if xargs_adds(cmd) || cmd.env.iter().any(|a| a.name == "SHELL") {
            return;
        }
        let Some(w) = crate::ops::modern::watchexec_runs(&cmd.argv[1..], &cmd.env) else {
            return;
        };
        let cwd = match &w.workdir {
            Some(d) if d.dynamic => return,
            Some(d) => Some(path::join(run_cwd(cmd).as_deref(), &d.text)),
            None => run_cwd(cmd),
        };
        let words: Vec<Word> = w.words.into_iter().cloned().collect();
        let node = match w.shell {
            crate::ops::modern::RunShell::Shell => {
                let Some(code) = self.remote_command(&words) else {
                    return;
                };
                if !self.remote_budget(&code) {
                    return;
                }
                self.nested(&code, cwd, Params::default())
            }
            crate::ops::modern::RunShell::Direct => {
                // One word is the program's name, blanks and all.
                if words.iter().any(Word::may_split)
                    || words[0]
                        .text
                        .contains(|c: char| c.is_whitespace() || "'\"".contains(c))
                {
                    return;
                }
                let Some(node) = self.exec_words(words, cwd, false) else {
                    return;
                };
                node
            }
        };
        cmd.inner = Some(Box::new(node));
    }

    /// `just -c CMD…`: the words run directly (no shell) in the justfile's folder: `-d`,
    /// the folder of `-f`, else the one just finds it in, not known here.
    fn just_command(&mut self, cmd: &mut Command) {
        if xargs_adds(cmd) {
            return;
        }
        let Some((words, dir)) = crate::ops::modern::just_runs(&cmd.argv[1..], &cmd.env) else {
            return;
        };
        let cwd = match dir {
            crate::ops::modern::JustDir::Here => run_cwd(cmd),
            crate::ops::modern::JustDir::Known(d) => Some(path::join(run_cwd(cmd).as_deref(), &d)),
            crate::ops::modern::JustDir::Unknown => Some("$PWD".to_string()),
        };
        if let Some(node) = self.exec_words(words, cwd, false) {
            cmd.inner = Some(Box::new(node));
        }
    }

    /// Counts `code` against [`REMOTE_BUDGET`]: whether it may be parsed (text a tool
    /// passes on to a shell, which may hold the same tool again, as `ssh`'s).
    fn remote_budget(&mut self, code: &Word) -> bool {
        if self.counters.remote + code.text.len() > REMOTE_BUDGET {
            self.counters.error = true;
            return false;
        }
        self.counters.remote += code.text.len();
        true
    }

    /// A command a tool runs directly from its words (no shell), in `cwd`, as an inner
    /// step; `None` when its program is only known at runtime, a word is a glob, past
    /// [`REMOTE_BUDGET`] (its words count as `ssh`'s text), or the flow is too deep for
    /// it (then not complete). With `placeholder` (the `{}` of `fd -x`), `ssh host … {}`
    /// makes the found names part of the text there: not parsed.
    fn exec_words(
        &mut self,
        words: Vec<Word>,
        cwd: Option<String>,
        placeholder: bool,
    ) -> Option<Node> {
        if self.depth + STATEMENT > MAX_DEPTH {
            self.counters.error = true;
            return None;
        }
        let first = words.first()?;
        if first.dynamic || words.iter().any(Word::may_split) {
            return None;
        }
        // `fd -x fd -x …` copies the rest of the line at each level, as `ssh` parses it.
        let size: usize = words.iter().map(|w| w.text.len() + 1).sum();
        if self.counters.remote + size > REMOTE_BUDGET {
            self.counters.error = true;
            return None;
        }
        self.counters.remote += size;
        let span = Span {
            start: first.span.start,
            end: words
                .last()
                .map_or(first.span.end, |w| w.span.end)
                .max(first.span.start),
        };
        let id = self.next_id();
        let group = self.next_group();
        let mut inner = Command {
            id,
            group,
            argv: words,
            wrappers: Vec::new(),
            env: Vec::new(),
            redirects: Vec::new(),
            substitutions: Vec::new(),
            embedded: None,
            inner: None,
            function_call: None,
            cwd,
            op: None,
            span,
        };
        let foreign = unwrap_wrappers(&mut inner);
        self.keep_environ(&inner);
        let each_name_there = placeholder
            && inner.name().map(base_name) == Some("ssh")
            && inner.argv.iter().any(|w| w.text.contains("{}"));
        if foreign {
            self.counters.unread.insert(inner.id);
        } else if each_name_there {
            self.counters.error = true;
        } else if !(placeholder && self.inputs_as_code(&inner, "{}")) {
            self.deeper(STATEMENT, |l| l.specials(&mut inner));
        }
        Some(Node::Command(Box::new(inner)))
    }

    /// `z` / `zi`, the functions of `zoxide init` (or the names of its `--cmd`): after
    /// them the directory is one zoxide's database knows, unless `z` goes home, back, or
    /// to a folder that exists wherever the shell is. Whether it handled `cmd`.
    fn zoxide_jump(&mut self, cmd: &Command, name: &str, tildes: &[Option<Tilde>]) -> bool {
        if name == "zoxide" {
            if let Some(n) = crate::ops::modern::zoxide_cmd(&cmd.argv[1..])
                && !self.counters.jump_names.contains(&n)
            {
                self.counters.jump_names.push(n);
            }
            return false;
        }
        // `command z`, `builtin z`: a program or builtin of that name.
        if cmd
            .wrappers
            .iter()
            .any(|w| matches!(w.name.as_str(), "builtin" | "command"))
        {
            return false;
        }
        let interactive = |base: &str| name.strip_suffix('i') == Some(base);
        let is = |base: &str| name == base;
        let names = std::iter::once("z").chain(self.counters.jump_names.iter().map(String::as_str));
        let (mut jump, mut choose) = (false, false);
        for n in names {
            jump |= is(n);
            choose |= interactive(n);
        }
        if choose {
            self.dirs_unknown();
            return true;
        }
        if !jump {
            return false;
        }
        match crate::ops::modern::z_jump(&cmd.argv[1..]) {
            crate::ops::modern::Jump::Home => {
                self.oldpwd = Some(self.cwd.replace("~".into()));
            }
            crate::ops::modern::Jump::Back => {
                // As `cd -` (the function runs `cd "$OLDPWD"`).
                let prev = self.oldpwd.clone().unwrap_or(Some("$OLDPWD".into()));
                self.oldpwd = Some(std::mem::replace(&mut self.cwd, prev));
            }
            // `z '~'`: quoted, no home folder for the function's `-d`, a keyword: where
            // it goes is not known, nor what it does.
            crate::ops::modern::Jump::To(w)
                if w.text.starts_with('~')
                    && self.tilde(tildes, word_index(cmd, w), w) != Tilde::Home =>
            {
                self.counters.unread.insert(cmd.id);
                self.dirs_unknown();
            }
            crate::ops::modern::Jump::To(w) => {
                let new = Some(path::join(self.cwd.as_deref(), &w.text));
                self.oldpwd = Some(std::mem::replace(&mut self.cwd, new));
            }
            crate::ops::modern::Jump::Ranked => self.dirs_unknown(),
        }
        true
    }

    /// The readings of the `~` in front of the words of `cmd` (`marked`: position in
    /// the `argv` as built, `built` words long, text and reading), placed on its `argv`
    /// after the wrappers took theirs from the front; a wrapper's word with a `~` that is
    /// no home folder gets a `./` (`env -C '~'`: a folder of that name). Without the
    /// readings word by word (`known`), from the source as written where it maps.
    fn place_tildes(
        &self,
        cmd: &mut Command,
        built: usize,
        marked: &[(usize, String, Tilde)],
        known: bool,
    ) -> Vec<Option<Tilde>> {
        let len = cmd.argv.len();
        if !known || len > built {
            return cmd
                .argv
                .iter()
                .map(|w| {
                    w.text
                        .starts_with('~')
                        .then(|| self.raw(w.span).map_or(Tilde::Unknown, tilde_of))
                })
                .collect();
        }
        let taken = built - len;
        let mut out = vec![None; len];
        let mut wrapper_words = cmd.wrappers.iter_mut().flat_map(|w| w.args.iter_mut());
        for (j, text, how) in marked {
            if let Some(i) = j.checked_sub(taken) {
                // The wrappers take words from the front only: the rest stays in place.
                out[i] = Some(if cmd.argv[i].text == *text {
                    *how
                } else {
                    Tilde::Unknown
                });
                continue;
            }
            // A wrapper's word: the next of theirs with this text.
            for w in wrapper_words.by_ref() {
                if w.text == *text {
                    if *how == Tilde::Literal {
                        w.text.insert_str(0, "./");
                    }
                    break;
                }
            }
        }
        out
    }

    /// How bash reads the `~` in front of word `i` of a command, `w` (see
    /// [`Lower::place_tildes`]).
    fn tilde(&self, tildes: &[Option<Tilde>], i: usize, w: &Word) -> Tilde {
        match tildes.get(i) {
            Some(Some(how)) => *how,
            _ => self.raw(w.span).map_or(Tilde::Unknown, tilde_of),
        }
    }

    /// The directory `cd W` goes to (`W` is word `i`): `~` is the home folder only where
    /// bash expands it (`cd '~'` goes to a folder of that name); `$PWD` when that is not
    /// known.
    fn directory(&self, w: &Word, i: usize, tildes: &[Option<Tilde>]) -> Option<String> {
        if !w.text.starts_with('~') {
            return Some(path::join(self.cwd.as_deref(), &w.text));
        }
        match self.tilde(tildes, i, w) {
            Tilde::Home => Some(path::join(self.cwd.as_deref(), &w.text)),
            Tilde::Literal => Some(path::join(self.cwd.as_deref(), &format!("./{}", w.text))),
            Tilde::Unknown => Some("$PWD".into()),
        }
    }

    /// `cd`, `pushd`, `popd` change the directory of the following commands;
    /// `git -C`, `make -C`, `uv --directory` only their own.
    fn track_cwd(&mut self, cmd: &Command, tildes: &[Option<Tilde>]) {
        let Some(name) = cmd.name() else { return };
        // Behind `sudo`, `env`, `nohup`, … a program of that name runs, not the shell's.
        let mut wrappers = cmd.wrappers.iter().peekable();
        if wrappers.peek().is_some_and(|w| w.name == "time") && self.time_keyword(cmd) == Some(true)
        {
            wrappers.next();
        }
        if !wrappers.all(|w| matches!(w.name.as_str(), "builtin" | "command")) {
            return;
        }
        if self.zoxide_jump(cmd, name, tildes) {
            return;
        }
        match name {
            "cd" => match crate::ops::misc::parse_cd(&cmd.argv[1..]) {
                crate::ops::misc::Cd::Home => {
                    self.oldpwd = Some(self.cwd.replace("~".into()));
                }
                crate::ops::misc::Cd::Previous => {
                    // Without a known previous directory: wherever `$OLDPWD` is (inherited
                    // from the shell that started this one).
                    let new = self.oldpwd.clone().unwrap_or(Some("$OLDPWD".into()));
                    self.oldpwd = Some(std::mem::replace(&mut self.cwd, new));
                }
                crate::ops::misc::Cd::Dir(w) => {
                    let new = self.directory(w, word_index(cmd, w), tildes);
                    self.oldpwd = Some(std::mem::replace(&mut self.cwd, new));
                }
                crate::ops::misc::Cd::Unknown => self.dirs_unknown(),
            },
            "pushd" => match crate::ops::misc::parse_pushd(&cmd.argv[1..]) {
                None => self.dirs_unknown(),
                Some(p) => match p.action {
                    crate::ops::misc::PushdAction::Dir(w) => {
                        let new = if w.text == "-" {
                            self.oldpwd.clone().unwrap_or(Some("$OLDPWD".into()))
                        } else {
                            self.directory(w, word_index(cmd, w), tildes)
                        };
                        if p.no_cd {
                            std::rc::Rc::make_mut(&mut self.dir_stack).push(new);
                        } else {
                            std::rc::Rc::make_mut(&mut self.dir_stack).push(self.cwd.clone());
                            self.oldpwd = Some(self.cwd.clone());
                            self.cwd = new;
                        }
                    }
                    crate::ops::misc::PushdAction::Swap => {
                        if !p.no_cd {
                            if let Some(top) = std::rc::Rc::make_mut(&mut self.dir_stack).last_mut()
                            {
                                let old = std::mem::replace(&mut self.cwd, top.clone());
                                *top = old.clone();
                                self.oldpwd = Some(old);
                            } else {
                                self.dirs_unknown();
                            }
                        }
                    }
                    crate::ops::misc::PushdAction::Rotate(off) => {
                        let stack_len = self.dir_stack.len();
                        match off.index(stack_len) {
                            Some(0) => {}
                            Some(k) => {
                                let mut dirs = Vec::with_capacity(stack_len + 1);
                                dirs.push(self.cwd.clone());
                                dirs.extend(self.dir_stack.iter().rev().cloned());
                                dirs.rotate_left(k);
                                let top = dirs.remove(0);
                                dirs.reverse();
                                self.dir_stack = std::rc::Rc::new(dirs);
                                if !p.no_cd {
                                    self.oldpwd = Some(std::mem::replace(&mut self.cwd, top));
                                }
                            }
                            None if p.no_cd => {
                                std::rc::Rc::make_mut(&mut self.dir_stack).clear();
                            }
                            None => self.dirs_unknown(),
                        }
                    }
                },
            },
            "popd" => match crate::ops::misc::parse_popd(&cmd.argv[1..]) {
                None => self.dirs_unknown(),
                Some(p) => {
                    let stack_len = self.dir_stack.len();
                    let idx = match p.offset {
                        None => Some(0),
                        Some(off) => off.index(stack_len),
                    };
                    match idx {
                        Some(0) if p.no_cd => {
                            std::rc::Rc::make_mut(&mut self.dir_stack).pop();
                        }
                        Some(0) => {
                            if let Some(prev) = std::rc::Rc::make_mut(&mut self.dir_stack).pop() {
                                self.oldpwd = Some(std::mem::replace(&mut self.cwd, prev));
                            } else {
                                self.dirs_unknown();
                            }
                        }
                        Some(k) => {
                            let stack = std::rc::Rc::make_mut(&mut self.dir_stack);
                            let pos = stack.len() - k;
                            stack.remove(pos);
                        }
                        None if p.no_cd => {
                            std::rc::Rc::make_mut(&mut self.dir_stack).clear();
                        }
                        // `popd +N` (N >= 1) and `popd -0` never change cwd even when the
                        // entry came from before this flow.
                        None if matches!(
                            p.offset,
                            Some(
                                crate::ops::misc::StackOffset::FromLeft(_)
                                    | crate::ops::misc::StackOffset::FromRight(0)
                            )
                        ) => {}
                        None => self.dirs_unknown(),
                    }
                }
            },
            _ => {}
        }
    }
}

// -------------------------------------------------------------------- helpers

/// Whether an `xargs` around the command adds words to it at runtime (at the end, or
/// in place of a placeholder a tool may read too: `fd -x` takes `{}`).
/// The position of `w`, a word of `cmd`, in its `argv` (past the end when it is none).
fn word_index(cmd: &Command, w: &Word) -> usize {
    cmd.argv
        .iter()
        .position(|x| std::ptr::eq(x, w))
        .unwrap_or(usize::MAX)
}

fn xargs_adds(cmd: &Command) -> bool {
    cmd.wrappers.iter().any(|w| w.name == "xargs")
}

/// Whether a file argument is what the command reads on stdin.
fn is_stdin_file(w: &Word) -> bool {
    matches!(
        w.text.as_str(),
        "/dev/stdin" | "/dev/fd/0" | "/proc/self/fd/0"
    )
}

/// The text `xargs -I` replaces with each input in the words of `cmd`.
fn placeholder(cmd: &Command) -> Option<&str> {
    cmd.wrappers.iter().rev().find_map(Wrapper::placeholder)
}

/// Whether code run in this shell may take it to another directory, and whether it defines
/// a function.
fn changes_shell(node: &Node) -> (bool, bool) {
    // A stack of our own: the flow is as deep as the depth budget lets it be.
    let mut stack = vec![node];
    let (mut directory, mut function) = (false, false);
    while let Some(n) = stack.pop() {
        match n {
            Node::Command(c) => {
                directory |= matches!(
                    c.name(),
                    Some("cd" | "pushd" | "popd" | "eval" | "source" | "." | "z" | "zi")
                );
            }
            Node::FunctionDef { .. } => function = true,
            _ => {}
        }
        stack.extend(n.children());
    }
    (directory, function)
}

/// Commands that run one after another as one inner flow.
fn seq(mut items: Vec<Node>) -> Option<Node> {
    if items.len() < 2 {
        return items.pop();
    }
    let start = items.iter().map(|n| n.span().start).min()?;
    let end = items.iter().map(|n| n.span().end).max()?;
    Some(Node::Seq {
        items,
        span: Span { start, end },
    })
}

/// The variable of `$P`, `${P}` or `${P-x}` / `${P:-x}`; `None` for other expansions
/// (`${#P}`, `${P%x}`, `${!P}`, `$1`, …).
fn expansion_name<'s>(n: TsNode, src: &'s str) -> Option<&'s str> {
    let name = match n.kind() {
        "simple_expansion" => {
            if n.child_count() != 2 {
                return None;
            }
            n.child(1)?
        }
        "expansion" => {
            let name = n.child(1)?;
            let plain = n.child_count() == 3;
            let default = n.child_count() == 5
                && n.child(2)
                    .is_some_and(|op| matches!(src.get(op.byte_range()), Some("-" | ":-")));
            if !plain && !default {
                return None;
            }
            name
        }
        _ => return None,
    };
    if name.kind() != "variable_name" {
        return None;
    }
    let text = src.get(name.byte_range())?;
    vars::trackable(text).then_some(text)
}

/// A parameter that is no variable: `$1`, `${10}`, `$#`, `$@`, `$*`, `$0`, `$FUNCNAME`.
#[derive(Debug)]
struct ParamRef<'s> {
    kind: ParamKind,
    /// `-` or `:-` (`${1:-x}`); `""` for other operators.
    operator: Option<&'s str>,
    /// `$10` is `$1` followed by `0`.
    suffix: &'s str,
}

#[derive(Debug, Clone, Copy)]
enum ParamKind {
    Index(usize),
    Zero,
    Function,
    Count,
    All { star: bool },
}

/// The parameter `n` expands, when it is one of [`ParamRef`]'s and has no operator but
/// `-` / `:-`.
fn param_ref<'s>(n: TsNode, src: &'s str) -> Option<ParamRef<'s>> {
    let text = |k: TsNode| src.get(k.byte_range()).unwrap_or("");
    let (name, operator) = match n.kind() {
        "simple_expansion" if n.child_count() == 2 => (n.child(1)?, None),
        "expansion" => {
            let name = n.child(1)?;
            match n.child_by_field_name("operator") {
                None if n.child_count() == 3 => (name, None),
                Some(op) if n.child(2).is_some_and(|k| k.id() == op.id()) => match text(op) {
                    o @ ("-" | ":-") => (name, Some(o)),
                    _ => return None,
                },
                _ => return None,
            }
        }
        _ => return None,
    };
    let t = text(name);
    let braced = n.kind() == "expansion";
    let (kind, suffix) = match (name.kind(), t) {
        ("special_variable_name", "#") => (ParamKind::Count, ""),
        ("special_variable_name", "@") => (ParamKind::All { star: false }, ""),
        ("special_variable_name", "*") => (ParamKind::All { star: true }, ""),
        ("variable_name", "FUNCNAME") => (ParamKind::Function, ""),
        ("variable_name", _) if t.starts_with(|c: char| c.is_ascii_digit()) => {
            // Unbraced, one digit only: `$10` is `${1}0`.
            let len = if braced { t.len() } else { 1 };
            if !t[..len].bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            match t[..len].parse::<usize>().ok()? {
                0 => (ParamKind::Zero, &t[len..]),
                i => (ParamKind::Index(i), &t[len..]),
            }
        }
        _ => return None,
    };
    Some(ParamRef {
        kind,
        operator,
        suffix,
    })
}

/// Where a chain (`a && b || c; d`) is: values set since `cursor` (after the link that
/// always runs) are certain while only `&&` came after it.
struct Chain {
    start: Mark,
    /// The directories before the chain (a background chain doesn't change them).
    dirs: Dirs,
    /// What the links so far did to the directories, and the same if the last of them
    /// had not changed them.
    outcome: Option<Outcome>,
    before_last: Option<Outcome>,
    /// The first link is the last stage of a pipeline.
    piped: bool,
    cursor: Option<Mark>,
    all_and: bool,
    /// Every link so far is one the flow counts on to succeed (see [`Lower::premise`]).
    premise: bool,
}

/// The size of a loop [`Lower::loop_start`] reads (bytes, syntax nodes); a larger loop
/// forgets every value.
const MAX_LOOP_TEXT: usize = 16 << 10;
const MAX_LOOP_NODES: usize = 4096;

/// See [`Lower::function_changes`].
#[derive(Default)]
struct FunctionChanges {
    direct: bool,
    calls: Vec<String>,
    defined: Vec<String>,
}

/// The words that are part of a block where a command starts.
const RESERVED: &[&str] = &[
    "!", "{", "}", "if", "then", "elif", "else", "fi", "for", "select", "while", "until", "do",
    "done", "case", "esac", "coproc", "function",
];

/// Bash's special builtins: before them a prefix assignment stays in POSIX mode.
const SPECIAL_BUILTINS: &[&str] = &[
    ":", ".", "break", "continue", "eval", "exec", "exit", "export", "readonly", "return", "set",
    "shift", "times", "trap", "unset",
];

/// Builtins that may change variables, functions or the directory: a command name that
/// expands to one of them is not followed.
const SHELL_STATE: &[&str] = &[
    "eval",
    "source",
    ".",
    "coproc",
    "unset",
    "export",
    "declare",
    "typeset",
    "local",
    "readonly",
    "read",
    "mapfile",
    "readarray",
    "getopts",
    "printf",
    "wait",
    "compgen",
    "let",
    "trap",
    "set",
    "shift",
    "cd",
    "pushd",
    "popd",
    "exec",
    "builtin",
    "command",
    "time",
    "enable",
    "shopt",
    "alias",
    "unalias",
    "hash",
    "fc",
    "return",
    "exit",
    "break",
    "continue",
];

/// `$((…))` alone: the value is a number.
fn is_arithmetic_only(raw: &str) -> bool {
    let inner = raw
        .strip_prefix("\"")
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(raw);
    let Some(body) = inner.strip_prefix("$((").and_then(|r| r.strip_suffix("))")) else {
        return false;
    };
    // One expansion, not `$((a))x$((b))`.
    !body.contains("$((") && !body.contains("))")
}

/// What [`Lower::loop_start`] changed, undone by [`Lower::loop_end`].
#[derive(Clone, Copy)]
struct LoopGuard {
    ifs: bool,
    suspend: bool,
}

/// `[[ a -eq b ]]` and the like: both sides are arithmetic.
fn is_arithmetic_test(n: TsNode, src: &str) -> bool {
    n.child_by_field_name("operator").is_some_and(|op| {
        matches!(
            src.get(op.byte_range()),
            Some("-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge")
        )
    })
}

/// An argument of a declaration builtin, as it affects the variables.
enum DeclArg<'t> {
    Assign(TsNode<'t>, Assignment),
    Option(String),
    Name(String),
    /// A name or option only known at runtime, or a word shlens doesn't read.
    Unknown,
}

/// The options of a declaration builtin seen so far.
struct Declaration<'s> {
    builtin: &'s str,
    /// `-r` or `readonly`: later assignments fail.
    readonly: bool,
    /// An attribute that changes what is stored (`-i`, `-l`, `-a`, …).
    attributes: bool,
    /// `-n`: a nameref, assignments to it set another variable.
    nameref: bool,
    /// `-p` prints, `-f` / `-F` name functions: a `NAME=value` is not assigned.
    no_assign: bool,
    /// `-g`: global, also in a function.
    global: bool,
    /// `export`, `declare -x`: the commands after it see it.
    exported: bool,
    /// `export -f`, `declare -f`: the names are functions.
    function_names: bool,
    /// `unset -f`: functions; `unset -v`: variables.
    functions: bool,
    variables: bool,
}

impl<'s> Declaration<'s> {
    fn new(builtin: &'s str) -> Self {
        Self {
            builtin,
            readonly: builtin == "readonly",
            attributes: false,
            nameref: false,
            no_assign: false,
            global: false,
            exported: builtin == "export",
            function_names: false,
            functions: false,
            variables: false,
        }
    }

    /// Makes the names local when it runs in a function.
    fn local(&self) -> bool {
        !self.no_assign && !self.global && matches!(self.builtin, "local" | "declare" | "typeset")
    }

    fn option(&mut self, word: &str) {
        // Options that change nothing about the value; for `export`, `-n` un-exports.
        let harmless = match self.builtin {
            "export" => "n",
            "readonly" => "",
            "unset" => "fvn",
            _ => "xrg",
        };
        for c in word.chars().skip(1) {
            if matches!(self.builtin, "declare" | "typeset" | "local") && c == 'x' {
                self.exported = word.starts_with('-');
            }
            self.function_names |= c == 'f' && self.builtin != "unset";
            match c {
                'f' if self.builtin == "unset" => self.functions = true,
                'v' if self.builtin == "unset" => self.variables = true,
                'g' if matches!(self.builtin, "declare" | "typeset" | "local") => {
                    self.global = true;
                }
                'p' | 'f' | 'F' if self.builtin != "unset" => self.no_assign = true,
                'r' if !matches!(self.builtin, "export" | "unset") => self.readonly = true,
                'n' if matches!(self.builtin, "declare" | "typeset" | "local") => {
                    self.nameref = true;
                }
                c if harmless.contains(c) => {}
                _ => self.attributes = true,
            }
        }
    }
}

/// Whether an assignment's value (text after shlens' unquoting, `raw` as written) is the
/// value bash stores. Not for `$'…'` (escapes aren't decoded), `$"…"`, a quoted `~`
/// (bash expands only an unquoted one) or `~` after `:` (bash expands it in assignments).
fn literal_value(text: &str, raw: &str) -> bool {
    if raw.contains("$'") || raw.contains("$\"") || text.contains(":~") {
        return false;
    }
    !text.starts_with('~') || raw.starts_with('~') || raw.starts_with("${") || {
        raw.strip_prefix('$')
            .or_else(|| raw.strip_prefix("\"$"))
            .is_some_and(|r| {
                r.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '{')
            })
    }
}

/// Puts the `ssh` wrapper in front of the wrappers of every command in `node`, the flow
/// ssh runs on its host: in its nested code and `$(…)` too, except where a further `ssh`
/// runs it elsewhere (those commands carry the wrapper of that host already).
fn mark_remote(node: &mut Node, wrapper: &Wrapper) {
    // A stack of our own: the flow is as deep as the depth budget lets it be.
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        match n {
            Node::Command(c) => {
                if c.wrappers.iter().any(|w| w.name == "ssh") {
                    continue;
                }
                c.wrappers.insert(0, wrapper.clone());
                stack.extend(c.inner.as_deref_mut());
                stack.extend(c.substitutions.iter_mut());
            }
            Node::Seq { items, .. } => stack.extend(items.iter_mut()),
            Node::Pipeline { stages, .. } => stack.extend(stages.iter_mut()),
            Node::And { left, right, .. } | Node::Or { left, right, .. } => {
                stack.push(left);
                stack.push(right);
            }
            Node::Subshell { body, .. }
            | Node::Group { body, .. }
            | Node::FunctionDef { body, .. }
            | Node::Background { body, .. } => stack.push(body),
            Node::Loop {
                condition, body, ..
            } => {
                stack.extend(condition.as_deref_mut());
                stack.push(body);
            }
            Node::If {
                branches,
                else_body,
                ..
            } => {
                for b in branches {
                    stack.push(&mut b.condition);
                    stack.push(&mut b.body);
                }
                stack.extend(else_body.as_deref_mut());
            }
            Node::Case { arms, .. } => {
                stack.extend(arms.iter_mut().filter_map(|a| a.body.as_mut()))
            }
            Node::Opaque { .. } => {}
        }
    }
}

/// Whether the local shell may expand a word as written into another text, or several
/// words, by what shlens doesn't follow: an unquoted `~` (the home folder here) or a
/// brace list (`{a,b}`, `{1..3}`). (Variables, `$(…)` and globs make a word dynamic
/// already; tree-sitter-bash reads an unquoted extglob pattern as a syntax error.)
fn expands_here(raw: &str) -> bool {
    unquoted_expansion(raw, true)
}

/// [`expands_here`]; without `tilde`, only brace lists.
fn unquoted_expansion(raw: &str, tilde: bool) -> bool {
    let mut quote: Option<char> = None;
    // Unquoted `{` not closed yet.
    let mut braces = 0usize;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\\') | (Some('"'), '\\') => {
                chars.next();
            }
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '~') if tilde => return true,
            (None, '{') => braces += 1,
            (None, '}') => braces = braces.saturating_sub(1),
            (None, ',') if braces > 0 => return true,
            (None, '.') if braces > 0 && chars.peek() == Some(&'.') => return true,
            _ => {}
        }
    }
    false
}

/// Whether a word as written is one word whatever its expansions hold: every `$` and
/// backtick inside double quotes, no `"$@"` or `${a[@]}`, no unquoted glob, brace or `~`.
fn one_field(raw: &str) -> bool {
    if raw.contains('@') {
        return false;
    }
    let mut double = false;
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '"' => double = !double,
            '\'' if !double => {
                if !chars.by_ref().any(|c| c == '\'') {
                    return false;
                }
            }
            '$' | '`' | '*' | '?' | '[' | '{' | '~' if !double => return false,
            _ => {}
        }
    }
    !double
}

/// `return`, also behind `builtin` / `command`.
fn is_return(cmd: &Command) -> bool {
    cmd.name() == Some("return")
        && cmd
            .wrappers
            .iter()
            .all(|w| matches!(w.name.as_str(), "builtin" | "command"))
}

/// The text a command reads on stdin when the last redirect of its stdin (`<`, `<<`,
/// `<<<`, on no descriptor or 0) is a heredoc or herestring: bash applies them left to
/// right, the last one wins.
pub(crate) fn stdin_text(redirects: &[Redirect]) -> Option<Word> {
    let last = redirects.iter().rev().find(|r| {
        r.fd.is_none_or(|fd| fd == 0)
            && matches!(
                r.kind,
                RedirectKind::Read | RedirectKind::Heredoc | RedirectKind::Herestring
            )
            || (r.fd == Some(0) && r.kind == RedirectKind::Dup)
    })?;
    match last.kind {
        RedirectKind::Heredoc | RedirectKind::Herestring => last.target.clone(),
        _ => None,
    }
}

/// The command whose redirects a trailing redirect becomes (see [`attach_redirects`]).
fn rightmost_command_mut(n: &mut Node) -> Option<&mut Node> {
    if matches!(n, Node::Command(_)) {
        return Some(n);
    }
    match n {
        Node::And { right, .. } | Node::Or { right, .. } => rightmost_command_mut(right),
        Node::Seq { items, .. } => items.last_mut().and_then(rightmost_command_mut),
        Node::Pipeline { stages, .. } => stages.last_mut().and_then(rightmost_command_mut),
        Node::Background { body, .. } => rightmost_command_mut(body),
        _ => None,
    }
}

/// Sets the start of the nodes on the left edge of `n` (after `heredoc_line` replaced
/// its `:` placeholder).
fn fix_spine_start(n: &mut Node, start: usize) {
    match n {
        Node::And { left, span, .. } | Node::Or { left, span, .. } => {
            span.start = start;
            fix_spine_start(left, start);
        }
        Node::Seq { items, span } => {
            span.start = start;
            if let Some(first) = items.first_mut() {
                fix_spine_start(first, start);
            }
        }
        Node::Pipeline { stages, span, .. } => {
            span.start = start;
            if let Some(first) = stages.first_mut() {
                fix_spine_start(first, start);
            }
        }
        Node::Group { body, span, .. } | Node::Background { body, span } => {
            span.start = start;
            fix_spine_start(body, start);
        }
        _ => {}
    }
}

/// The first command of a flow (the `:` placeholder of [`Lower::heredoc_line`]).
fn leftmost_command_mut(n: &mut Node) -> Option<&mut Node> {
    let is_cmd = matches!(n, Node::Command(c) if c.argv.first().is_some_and(|w| w.text == ":"));
    if is_cmd {
        return Some(n);
    }
    match n {
        Node::And { left, .. } | Node::Or { left, .. } => leftmost_command_mut(left),
        Node::Seq { items, .. } => items.first_mut().and_then(leftmost_command_mut),
        Node::Pipeline { stages, .. } => stages.first_mut().and_then(leftmost_command_mut),
        Node::Group { body, .. } | Node::Background { body, .. } => leftmost_command_mut(body),
        _ => None,
    }
}

/// `cat 0< f`, `0<<EOF`, `0<<<x`: tree-sitter-bash reads the `0` as an argument (`3< f`
/// as a descriptor). For bash an argument of digits only that ends where a redirect
/// without a descriptor starts is that redirect's descriptor. Found on the syntax tree,
/// whose positions hold also in nested code that doesn't map onto the source
/// ([`Lower::descriptor_words`] reads the words as written, for the rest).
#[derive(Debug, Default)]
struct FdWords {
    /// The words, by syntax node id: no arguments.
    words: std::collections::HashSet<usize>,
    /// The descriptor of each redirect after one of them, by syntax node id.
    fds: std::collections::HashMap<usize, u32>,
}

impl FdWords {
    /// One walk over the tree in source order (a loop: the tree is as deep as the input
    /// is long).
    fn find(root: TsNode, src: &str) -> Self {
        let mut out = Self::default();
        // Without a digit in front of a `<` or `>` there is nothing to find.
        let candidate = src
            .as_bytes()
            .windows(2)
            .any(|w| w[0].is_ascii_digit() && matches!(w[1], b'<' | b'>'));
        if !candidate {
            return out;
        }
        let mut cursor = root.walk();
        // The end of the node before the current one at its level.
        let mut prev_end: Option<usize> = None;
        // A word of digits waiting for a redirect at its end.
        let mut pending: Option<(TsNode, u32)> = None;
        // The kinds of the nodes above (`parent()` searches from the root).
        let mut parents: Vec<&str> = Vec::new();
        loop {
            let n = cursor.node();
            if let Some((word, fd)) = pending {
                if n.start_byte() > word.end_byte() {
                    pending = None;
                } else if n.start_byte() == word.end_byte()
                    && matches!(
                        n.kind(),
                        "file_redirect" | "heredoc_redirect" | "herestring_redirect"
                    )
                    && n.child_by_field_name("descriptor").is_none()
                {
                    out.words.insert(word.id());
                    out.fds.insert(n.id(), fd);
                    pending = None;
                }
            }
            let digits = src
                .get(n.byte_range())
                .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()));
            if let Some(fd) = digits.and_then(|t| t.parse().ok())
                && matches!(n.kind(), "number" | "word")
                && cursor.field_name() == Some("argument")
                && parents.last() == Some(&"command")
                // Not glued to what is before it (`"a"0< f` is the word `a0`).
                && prev_end != Some(n.start_byte())
            {
                pending = Some((n, fd));
            }
            if cursor.goto_first_child() {
                parents.push(n.kind());
                prev_end = None;
                continue;
            }
            loop {
                let end = cursor.node().end_byte();
                if cursor.goto_next_sibling() {
                    prev_end = Some(end);
                    break;
                }
                if !cursor.goto_parent() {
                    return out;
                }
                parents.pop();
            }
        }
    }
}

/// Commands with a word tree-sitter-bash can't parse (an ERROR or MISSING node among
/// their words, or an ERROR right after them on their line: `cp a ${x#{}{b,c}` is `cp
/// a` and an error): what they are and do is not known. The redirects whose target is
/// such a word (`> out${x#{}…`) are only known to write somewhere.
#[derive(Debug, Default)]
struct Unread {
    /// Commands, declarations, tests and assignments, by syntax node id.
    commands: std::collections::HashSet<usize>,
    /// File redirects, by syntax node id; with where the word really ends when the
    /// error follows the target (`> out${x#{}{b,c}`).
    redirects: std::collections::HashMap<usize, Option<usize>>,
}

impl Unread {
    /// Walks the parts of the tree with errors (a loop; `has_error` is known for every
    /// node), as [`has_real_error`] does: the errors that `heredoc_line` and
    /// [`assignment_parts`] deal with don't count.
    fn find(root: TsNode, src: &str) -> Self {
        let mut out = Self::default();
        // A node, the command its words belong to, the redirect they are the target of.
        let mut stack = vec![(root, None, None)];
        while let Some((n, owner, redirect)) = stack.pop() {
            if !n.has_error() || n.kind() == "heredoc_redirect" {
                continue;
            }
            if n.is_error() || n.is_missing() {
                out.commands.extend(owner);
                if let Some(r) = redirect {
                    out.redirects.entry(r).or_insert(None);
                }
            }
            let kids = all_children(n);
            let parts = (n.kind() == "command")
                .then(|| assignment_parts(&kids, src))
                .flatten();
            let kids: Vec<TsNode> = match parts {
                Some(parts) => parts.into_iter().flat_map(|r| kids[r].to_vec()).collect(),
                None => kids,
            };
            // An error right after a statement on its line: more words of its last
            // command; right after a redirect's target, the rest of that word.
            let pairs = if kids.iter().any(|k| k.is_error()) {
                kids.windows(2)
            } else {
                [].windows(2)
            };
            for pair in pairs {
                let [prev, next] = [pair[0], pair[1]];
                if !next.is_error() {
                    continue;
                }
                let Some(gap) = src.get(prev.end_byte()..next.start_byte()) else {
                    continue;
                };
                // Blanks only, and line breaks escaped with a `\`.
                if !gap
                    .split("\\\n")
                    .all(|part| part.bytes().all(|b| b == b' ' || b == b'\t'))
                {
                    continue;
                }
                let owner_of_prev = if is_unread_owner(prev.kind()) {
                    Some(prev)
                } else {
                    trailing_command(prev)
                };
                out.commands.extend(owner_of_prev.map(|c| c.id()));
                if gap.is_empty()
                    && let Some(r) = last_redirect(prev)
                {
                    out.redirects.insert(r.id(), Some(next.end_byte()));
                }
            }
            let body = n.child_by_field_name("body").map(|b| b.id());
            // The parts without errors have nothing to find.
            for k in kids.into_iter().filter(|k| k.has_error()) {
                let (o, r) = match n.kind() {
                    // Code of its own: its commands own their words.
                    "command_substitution" | "process_substitution" => (None, None),
                    "redirected_statement" if Some(k.id()) != body => {
                        (trailing_command(n).map(|c| c.id()), Some(k.id()))
                    }
                    "file_redirect" => (owner, Some(n.id())),
                    kind if is_unread_owner(kind) => (owner.or(Some(n.id())), redirect),
                    kind if is_statement(kind) || kind == "program" => (None, None),
                    _ => (owner, redirect),
                };
                // Tokens only and no command to mark: nothing to find in there.
                if o.is_none() && r.is_none() && k.named_child_count() == 0 {
                    continue;
                }
                stack.push((k, o, r));
            }
        }
        out
    }
}

/// Statements whose words are their own (see [`Unread`]).
fn is_unread_owner(kind: &str) -> bool {
    matches!(
        kind,
        "command"
            | "declaration_command"
            | "unset_command"
            | "test_command"
            | "variable_assignment"
            | "variable_assignments"
    )
}

/// The command that gets words written after statement `n` on its line: its last one.
fn trailing_command(n: TsNode) -> Option<TsNode> {
    let mut cur = n;
    loop {
        match cur.kind() {
            kind if is_unread_owner(kind) => return Some(cur),
            "redirected_statement" => cur = cur.child_by_field_name("body")?,
            "list" | "pipeline" | "negated_command" => cur = last_statement(cur)?,
            _ => return None,
        }
    }
}

/// The file redirect `n` ends with (`cat > out`), if any.
fn last_redirect(n: TsNode) -> Option<TsNode> {
    let mut cur = n;
    loop {
        if cur.kind() == "file_redirect" {
            return Some(cur);
        }
        let last = cur.child(cur.child_count().checked_sub(1)?)?;
        if last.end_byte() != cur.end_byte()
            || !matches!(
                last.kind(),
                "file_redirect"
                    | "redirected_statement"
                    | "list"
                    | "pipeline"
                    | "negated_command"
                    | "command"
            )
        {
            return None;
        }
        cur = last;
    }
}

/// Syntax errors outside heredoc lines (those are parsed again, see `heredoc_line`) and
/// outside the commands [`assignment_parts`] puts right.
pub(crate) fn has_real_error(root: TsNode, src: &str) -> bool {
    // A stack of our own: the syntax tree can be as deep as the input is long.
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if !n.has_error() {
            continue;
        }
        if n.is_error() || n.is_missing() {
            return true;
        }
        if n.kind() == "heredoc_redirect" {
            continue;
        }
        let kids = all_children(n);
        match (n.kind() == "command")
            .then(|| assignment_parts(&kids, src))
            .flatten()
        {
            Some(parts) => stack.extend(parts.into_iter().flat_map(|r| kids[r].to_vec())),
            None => stack.extend(kids),
        }
    }
    false
}

/// tree-sitter-bash doesn't end a command of assignments and redirects only
/// (`P=new > out.txt`): it reads what follows into it, the next command after a `;`
/// (as an error) or on the next line, and alone it gets a missing command name. When
/// `kids` (the children of a command) are such a command: the ranges of them that are
/// commands of their own. Once swallowing, every `;` and line break ends a command (bash
/// never has them inside one); the `;`, the missing name and lines of comments only are
/// left out. Other operators (`&&`, `|`, `&`) are not put right: the error stays.
fn assignment_parts(kids: &[TsNode], src: &str) -> Option<Vec<std::ops::Range<usize>>> {
    if !kids
        .first()
        .is_some_and(|k| k.kind() == "variable_assignment" || k.kind().ends_with("redirect"))
    {
        return None;
    }
    let line_break = |a: TsNode, b: TsNode| {
        src.get(a.end_byte()..b.start_byte())
            .is_some_and(|gap| gap.replace("\\\n", "").contains('\n'))
    };
    let semicolon =
        |k: &TsNode| k.is_error() && all_children(*k).iter().map(|t| t.kind()).eq([";"]);
    let missing_name = |i: usize, k: &TsNode| {
        k.kind() == "command_name" && k.byte_range().is_empty() && i + 1 == kids.len()
    };
    // Where the commands end: before a line break, at a `;`, at the missing name.
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, k) in kids.iter().enumerate() {
        if i > start && line_break(kids[i - 1], *k) {
            parts.push(start..i);
            start = i;
        }
        if semicolon(k) || missing_name(i, k) {
            parts.push(start..i);
            start = i + 1;
        }
    }
    parts.push(start..kids.len());
    // It swallows only after a first command of assignments and redirects.
    let first = &kids[parts[0].clone()];
    let only = first.iter().all(|k| {
        matches!(
            k.kind(),
            "variable_assignment" | "file_redirect" | "herestring_redirect" | "comment"
        )
    });
    let assigned = first.iter().any(|k| k.kind() == "variable_assignment");
    let redirected = first.iter().any(|k| k.kind().ends_with("redirect"));
    if parts.len() < 2 || !only || !assigned || !redirected {
        return None;
    }
    parts.retain(|r| kids[r.clone()].iter().any(|k| k.kind() != "comment"));
    Some(parts)
}

/// Whether the commands of a swallowed command (see [`assignment_parts`]) can stand in
/// its place. After `&&`, `||`, `|` or `!` they can't: bash ends the list at the `;` or
/// line break, the grammar's tree has the commands after it inside.
fn splits_in_place(n: TsNode) -> bool {
    let mut cur = n;
    while let Some(p) = cur.parent() {
        match p.kind() {
            "list" | "pipeline" => {
                let mut c = p.walk();
                let first = p.named_children(&mut c).find(|k| k.kind() != "comment");
                if first.is_none_or(|f| f.id() != cur.id()) {
                    return false;
                }
            }
            "negated_command" => return false,
            "redirected_statement" => {}
            _ => return true,
        }
        cur = p;
    }
    true
}

/// Whether `k` can be (part of) a word: an argument or a command name.
fn is_word_node(k: TsNode) -> bool {
    k.is_named()
        && !k.kind().ends_with("redirect")
        && !matches!(k.kind(), "variable_assignment" | "comment" | "ERROR")
}

/// tree-sitter-bash ends a word at a `$` no name follows right away (`$a-$b.c` reads as
/// `$a-$` and `b.c`) and before a `<(…)` (`a<(x)`); bash ends a word only at a blank or
/// an operator. `children` (siblings) grouped into words: each with the siblings that
/// touch it (no byte between them) glued onto it. A word glues onto a word, an
/// assignment's value and a redirect's last word.
fn glued<'t>(children: &[TsNode<'t>]) -> Vec<(TsNode<'t>, Vec<TsNode<'t>>)> {
    let mut out: Vec<(TsNode<'t>, Vec<TsNode<'t>>)> = Vec::new();
    for &k in children {
        if let Some((head, rest)) = out.last_mut()
            && is_word_node(k)
            && (is_word_node(*head)
                || matches!(
                    head.kind(),
                    "variable_assignment" | "file_redirect" | "herestring_redirect"
                ))
            && rest.last().unwrap_or(head).end_byte() == k.start_byte()
        {
            rest.push(k);
            continue;
        }
        out.push((k, Vec::new()));
    }
    out
}

/// The words of a file redirect: the target, then the words tree-sitter-bash adds to it.
fn destinations<'t>(n: TsNode<'t>) -> Vec<(TsNode<'t>, Vec<TsNode<'t>>)> {
    let mut c = n.walk();
    let kids: Vec<TsNode> = n.children_by_field_name("destination", &mut c).collect();
    glued(&kids)
}

/// The last statement of a list or pipeline (the command of `! cmd`).
fn last_statement(n: TsNode) -> Option<TsNode> {
    let mut c = n.walk();
    n.named_children(&mut c)
        .filter(|k| k.kind() != "comment")
        .last()
}

/// The command that gets the words after a redirect's target on `n` (see
/// [`Lower::statements_around`]). After a block, a loop or a function bash reports a
/// syntax error: none.
fn trailing_target(n: TsNode) -> Option<TsNode> {
    let mut cur = n;
    loop {
        cur = match cur.kind() {
            "command" => return Some(cur),
            "list" | "pipeline" | "negated_command" => last_statement(cur)?,
            "redirected_statement" => cur.child_by_field_name("body")?,
            _ => return None,
        };
    }
}

/// `NAME=…`, `NAME+=…`, `NAME[i]=…`.
fn looks_like_assignment(text: &str) -> bool {
    text.split_once('=').is_some_and(|(name, _)| {
        let name = name.strip_suffix('+').unwrap_or(name);
        vars::is_identifier(name.split('[').next().unwrap_or(name))
    })
}

/// The list a list starts with (`(a && b) || c`), if it does.
fn left_list(n: TsNode) -> Option<TsNode> {
    let mut c = n.walk();
    let first = n
        .children(&mut c)
        .find(|k| k.is_named() && k.kind() != "comment")?;
    (first.kind() == "list").then_some(first)
}

fn is_list(n: &Node) -> bool {
    matches!(n, Node::And { .. } | Node::Or { .. } | Node::Seq { .. })
}

/// tree-sitter-bash parses `a && b 2>&1 | c` as `(a && b 2>&1) | c`; bash means
/// `a && (b 2>&1 | c)`. Moves the pipeline onto the last command of the list.
fn splice_pipeline(mut stages: Vec<Node>, group: usize, negated: bool, span: Span) -> Node {
    let mut head = stages.remove(0);
    let leaf = rightmost_mut(&mut head);
    let placeholder = Node::Seq {
        items: Vec::new(),
        span,
    };
    let leaf_node = std::mem::replace(leaf, placeholder);
    let (new_group, mut new_stages, leaf_negated) = match leaf_node {
        Node::Pipeline {
            group: g,
            stages: s,
            negated: n,
            ..
        } => (g, s, n),
        Node::Command(c) => (c.group, vec![Node::Command(c)], false),
        other => (group, vec![other], false),
    };
    for s in &mut stages {
        if let Node::Command(c) = s
            && c.group == group
        {
            c.group = new_group;
        }
    }
    new_stages.extend(stages);
    let start = new_stages.first().map_or(span.start, |n| n.span().start);
    *leaf = Node::Pipeline {
        group: new_group,
        stages: new_stages,
        negated: negated || leaf_negated,
        span: Span {
            start,
            end: span.end,
        },
    };
    head
}

/// tree-sitter-bash parses `a | b | c && d` as `a | ((b | c) && d)`; bash means
/// `(a | b | c) && d`. Moves the stages in front of the list onto its first command.
fn splice_tail(mut stages: Vec<Node>, group: usize, negated: bool, span: Span) -> Node {
    let mut list = stages.pop().expect("a list as the last stage");
    let leaf = leftmost_mut(&mut list);
    let leaf_node = std::mem::replace(leaf, empty(span));
    let end = leaf_node.span().end;
    let (new_group, tail) = match leaf_node {
        Node::Pipeline {
            group: g,
            stages: s,
            negated: false,
            ..
        } => (g, s),
        Node::Command(c) => (c.group, vec![Node::Command(c)]),
        other => (group, vec![other]),
    };
    for s in &mut stages {
        if let Node::Command(c) = s
            && c.group == group
        {
            c.group = new_group;
        }
    }
    stages.extend(tail);
    *leaf = Node::Pipeline {
        group: new_group,
        stages,
        negated,
        span: Span {
            start: span.start,
            end,
        },
    };
    fix_spine_start(&mut list, span.start);
    list
}

/// The first statement of a list.
fn leftmost_mut(n: &mut Node) -> &mut Node {
    let descend = match n {
        Node::And { .. } | Node::Or { .. } => true,
        Node::Seq { items, .. } => !items.is_empty(),
        _ => false,
    };
    if !descend {
        return n;
    }
    match n {
        Node::And { left, .. } | Node::Or { left, .. } => leftmost_mut(left),
        Node::Seq { items, .. } => leftmost_mut(items.first_mut().unwrap()),
        _ => unreachable!(),
    }
}

fn rightmost_mut(n: &mut Node) -> &mut Node {
    let descend = match n {
        Node::And { .. } | Node::Or { .. } => true,
        Node::Seq { items, .. } => !items.is_empty(),
        _ => false,
    };
    if !descend {
        return n;
    }
    match n {
        Node::And { right, .. } | Node::Or { right, .. } => rightmost_mut(right),
        Node::Seq { items, .. } => rightmost_mut(items.last_mut().unwrap()),
        _ => unreachable!(),
    }
}

fn empty(span: Span) -> Node {
    Node::Seq {
        items: Vec::new(),
        span,
    }
}

fn is_statement(kind: &str) -> bool {
    matches!(
        kind,
        "command"
            | "pipeline"
            | "list"
            | "redirected_statement"
            | "subshell"
            | "compound_statement"
            | "for_statement"
            | "c_style_for_statement"
            | "while_statement"
            | "if_statement"
            | "case_statement"
            | "function_definition"
            | "negated_command"
            | "variable_assignment"
            | "variable_assignments"
            | "declaration_command"
            | "unset_command"
            | "test_command"
    )
}

fn named_children(n: TsNode) -> Vec<TsNode> {
    let mut c = n.walk();
    n.named_children(&mut c).collect()
}

fn all_children(n: TsNode) -> Vec<TsNode> {
    let mut c = n.walk();
    n.children(&mut c).collect()
}

/// Splits the children of an `if`/`elif` into condition, body, and trailing clauses.
fn split_if<'t>(children: &[TsNode<'t>]) -> (Vec<TsNode<'t>>, Vec<TsNode<'t>>, Vec<TsNode<'t>>) {
    let mut cond = Vec::new();
    let mut body = Vec::new();
    let mut rest = Vec::new();
    let mut in_body = false;
    for k in children {
        match k.kind() {
            "if" | "elif" | "fi" => {}
            "then" => in_body = true,
            "elif_clause" | "else_clause" => rest.push(*k),
            _ if in_body => body.push(*k),
            _ => cond.push(*k),
        }
    }
    (cond, body, rest)
}

/// The `$(…)` / `<(…)` in `n` (not the ones inside them), in source order. A loop with
/// its own stack: a word nests as deep as the input likes (`${a:-${b:-…}}`).
fn collect_substitutions<'t>(n: TsNode<'t>, out: &mut Vec<TsNode<'t>>) {
    let mut todo = vec![n];
    while let Some(n) = todo.pop() {
        if matches!(n.kind(), "command_substitution" | "process_substitution") {
            out.push(n);
            continue;
        }
        let first = todo.len();
        let mut c = n.walk();
        todo.extend(n.named_children(&mut c));
        todo[first..].reverse();
    }
}

/// Puts the redirects of `{ …; } > f`, `a && b > f`, `while …; done < f` where bash
/// applies them.
/// A statement that holds other statements and takes a redirect as a whole.
fn is_compound(kind: &str) -> bool {
    matches!(
        kind,
        "compound_statement"
            | "subshell"
            | "while_statement"
            | "for_statement"
            | "c_style_for_statement"
            | "if_statement"
            | "case_statement"
    )
}

fn attach_redirects(node: &mut Node, redirects: Vec<Redirect>) {
    if redirects.is_empty() {
        return;
    }
    match node {
        Node::Command(c) => c.redirects.extend(redirects),
        Node::Group { redirects: r, .. } | Node::Loop { redirects: r, .. } => r.extend(redirects),
        // tree-sitter-bash attaches a trailing redirect to the whole list;
        // bash applies it to the last command only.
        Node::And { right, .. } | Node::Or { right, .. } => attach_redirects(right, redirects),
        Node::Seq { items, .. } if !items.is_empty() => {
            attach_redirects(items.last_mut().unwrap(), redirects);
        }
        Node::Pipeline { stages, .. } if !stages.is_empty() => {
            attach_redirects(stages.last_mut().unwrap(), redirects);
        }
        Node::Background { body, .. } => attach_redirects(body, redirects),
        _ => {
            let span = node.span();
            let inner = std::mem::replace(
                node,
                Node::Seq {
                    items: Vec::new(),
                    span,
                },
            );
            *node = Node::Group {
                body: Box::new(inner),
                redirects,
                span,
            };
        }
    }
}

fn strip<'s>(s: &'s str, prefix: &str, suffix: &str) -> &'s str {
    let s = s.strip_prefix(prefix).unwrap_or(s);
    s.strip_suffix(suffix).unwrap_or(s)
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\n') | None => {}
                Some(n) => out.push(n),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether `s` contains a backslash that quotes the next character (not a `\`-newline
/// line continuation).
fn has_backslash_quote(s: &str) -> bool {
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && !matches!(chars.next(), Some('\n') | None) {
            return true;
        }
    }
    false
}

fn unescape_dq(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some('"' | '\\' | '$' | '`')) {
            out.push(chars.next().unwrap());
        } else {
            out.push(c);
        }
    }
    out
}

/// `s` without the backslashes in front of one of `quotes`: the code of `` `…` ``, the body
/// of a heredoc.
fn unescape_only(s: &str, quotes: &[char]) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(n) if c == '\\' && quotes.contains(n) => {
                out.push(*n);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// Whether a word as written is one `$'…'`.
fn is_ansi_string(raw: &str) -> bool {
    let Some(inner) = raw.strip_prefix("$'").and_then(|r| r.strip_suffix('\'')) else {
        return false;
    };
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\'' || (c == '\\' && chars.next().is_none()) {
            return false;
        }
    }
    true
}

/// Whether bash's brace expansion makes several words of a word as written (`raw`, with
/// its quotes): an unquoted, unescaped `{…}` with an unquoted `,` at its own level
/// (`{a,b}`, `{a,}`, `{,}`, `x{a,b}y`, `'q'{a,b}`, `--include=*.{md,js}`) or a sequence
/// (`{1..3}`, `{a..e}`, `{01..9..2}`). Not: quoted or escaped braces, `{a}`, `{}`, `${…}`
/// (also `$${a,b}`; but `\${a,b}` and `'$'{a,b}` expand), what is inside `$(…)`, backticks
/// and quotes.
/// A `{` that starts no list is a plain character: the scan goes on after it
/// (`{{a,b}}` expands the inner list). Checked against bash 5.3 (`printf '[%s]' WORD`).
fn brace_expands(raw: &str) -> bool {
    let b = raw.as_bytes();
    // The `{` still open, innermost last: where its contents start, and whether a `,`
    // stood at its own level. One pass: a word can hold thousands of braces.
    let mut open: Vec<(usize, bool)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => {
                open.push((i + 1, false));
                i += 1;
            }
            b',' => {
                if let Some(innermost) = open.last_mut() {
                    innermost.1 = true;
                }
                i += 1;
            }
            b'}' => {
                if let Some((from, comma)) = open.pop()
                    && (comma || is_sequence(&raw[from..i]))
                {
                    return true;
                }
                i += 1;
            }
            _ => i = skip_quoted(b, i),
        }
    }
    false
}

/// The index after what starts at `b[i]` when it is quoted or an expansion bash keeps
/// whole (`'…'`, `"…"`, `$'…'`, `\\x`, `$(…)`, `<(…)`, `>(…)`, `${…}`, `` `…` ``); else
/// `i + 1`.
///
/// As bash's `brace_gobbler`: inside `"…"` a `$(…)` is read whole (its quotes are its
/// own), a `${…}` is not (`"${x:-"'"}"` ends at the second `"`), a backtick is a plain
/// character; inside `${…}` a bare `{` nests and quotes are read; inside `$(…)` its
/// parentheses nest and quotes are read. One pass with the open contexts on a list: a
/// command can nest these thousands deep.
fn skip_quoted(b: &[u8], i: usize) -> usize {
    #[derive(Clone, Copy, PartialEq)]
    enum Ctx {
        Double,
        Paren,
        Brace,
    }
    let close = |from: usize, end: u8, escapes: bool| {
        let mut j = from;
        while j < b.len() {
            if escapes && b[j] == b'\\' {
                j += 2;
                continue;
            }
            if b[j] == end {
                return j + 1;
            }
            j += 1;
        }
        b.len()
    };
    let mut open: Vec<Ctx> = Vec::new();
    let mut j = i;
    while j < b.len() {
        let next = b.get(j + 1).copied();
        let top = open.last().copied();
        j = if top == Some(Ctx::Double) {
            match (b[j], next) {
                (b'\\', _) => j + 2,
                (b'"', _) => {
                    open.pop();
                    j + 1
                }
                (b'$', Some(b'(')) => {
                    open.push(Ctx::Paren);
                    j + 2
                }
                _ => j + 1,
            }
        } else {
            match (b[j], next) {
                (b'\\', _) => j + 2,
                (b'\'', _) => close(j + 1, b'\'', false),
                (b'"', _) => {
                    open.push(Ctx::Double);
                    j + 1
                }
                (b'`', _) => close(j + 1, b'`', true),
                (b'$', Some(b'\'')) => close(j + 2, b'\'', true),
                (b'$' | b'<' | b'>', Some(b'(')) => {
                    open.push(Ctx::Paren);
                    j + 2
                }
                (b'$', Some(b'{')) => {
                    open.push(Ctx::Brace);
                    j + 2
                }
                (b'(', _) if top == Some(Ctx::Paren) => {
                    open.push(Ctx::Paren);
                    j + 1
                }
                (b'{', _) if top == Some(Ctx::Brace) => {
                    open.push(Ctx::Brace);
                    j + 1
                }
                (b')', _) if top == Some(Ctx::Paren) => {
                    open.pop();
                    j + 1
                }
                (b'}', _) if top == Some(Ctx::Brace) => {
                    open.pop();
                    j + 1
                }
                _ => j + 1,
            }
        };
        if open.is_empty() {
            break;
        }
    }
    j.min(b.len())
}

/// `x..y` or `x..y..incr` as bash's `expand_seqterm` takes it: integers (a sign allowed)
/// or single letters, the increment an integer.
fn is_sequence(s: &str) -> bool {
    // Only these characters: decided at the first other one, however long the text.
    if !s
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-'))
    {
        return false;
    }
    let int = |t: &str| {
        let d = t.strip_prefix(['+', '-']).unwrap_or(t);
        !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit())
    };
    let letter = |t: &str| t.len() == 1 && t.bytes().all(|c| c.is_ascii_alphabetic());
    let parts: Vec<&str> = s.split("..").collect();
    let (x, y) = match parts.as_slice() {
        [x, y] => (x, y),
        [x, y, incr] if int(incr) => (x, y),
        _ => return false,
    };
    (int(x) && int(y)) || (letter(x) && letter(y))
}

/// Whether a word's text, its quotes no longer known, may hold a brace list: a `{…}`
/// with a `,` or `..` inside. For nested code whose words don't map onto the source.
fn may_hold_brace_list(s: &str) -> bool {
    // The `{` still open, innermost last, and whether a `,` or `..` stood inside it (one
    // pass: an inner list is found when it closes itself).
    let mut open: Vec<bool> = Vec::new();
    let b = s.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'{' => open.push(false),
            b'}' => {
                if open.pop() == Some(true) {
                    return true;
                }
            }
            b',' => {
                if let Some(seen) = open.last_mut() {
                    *seen = true;
                }
            }
            b'.' if b.get(i + 1) == Some(&b'.') => {
                if let Some(seen) = open.last_mut() {
                    *seen = true;
                }
            }
            _ => {}
        }
    }
    false
}

fn has_unescaped_glob(s: &str) -> bool {
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '*' | '?' | '[' => return true,
            _ => {}
        }
    }
    false
}

pub(crate) fn base_name(s: &str) -> &str {
    s.rsplit('/').next().unwrap_or(s)
}

/// What the arguments of an interpreter (`python`, `node`, `perl`, `ruby`, …) name as the
/// program: code (`-c` / `-e`), a module (`python -m`), a script file, or none of them
/// (the program comes from stdin). Everything after it belongs to the program.
pub(crate) struct InterpreterArgs<'a> {
    pub code: Option<Word>,
    pub module: Option<Word>,
    pub script: Option<&'a Word>,
    /// The arguments after the module or script.
    pub rest: &'a [Word],
}

/// The options of one interpreter that matter for finding its program.
struct InterpreterOptions {
    /// Short options followed by code (`-c`, `-e`).
    code: &'static str,
    /// Long options followed by code (`--eval`).
    code_long: &'static [&'static str],
    /// The code option may be repeated (`perl -e a -e b`).
    repeated: bool,
    /// Short option naming a module to run (`python -m`).
    module: Option<char>,
    /// Short options with a value, attached or as the next word (`-X dev`, `-MJSON`).
    value: &'static str,
    /// Short options with an optional attached value (`-i.bak`); digits after an option
    /// (`-0777`, `-l012`) need no entry, they read as options without a meaning here.
    attached: &'static str,
    /// Long options whose value is the next word.
    value_long: &'static [&'static str],
}

fn interpreter_options(name: &str) -> InterpreterOptions {
    match name {
        "python" | "python3" => InterpreterOptions {
            code: "c",
            code_long: &[],
            repeated: false,
            module: Some('m'),
            value: "XWQ",
            attached: "",
            value_long: &["--check-hash-based-pycs"],
        },
        "perl" => InterpreterOptions {
            code: "eE",
            code_long: &[],
            repeated: true,
            module: None,
            value: "IMm",
            attached: "iFxCD",
            value_long: &[],
        },
        "ruby" => InterpreterOptions {
            code: "e",
            code_long: &[],
            repeated: true,
            module: None,
            value: "rICE",
            attached: "iFxKT",
            value_long: &["--encoding", "--external-encoding", "--internal-encoding"],
        },
        // node, bun, deno, js-exec
        _ => InterpreterOptions {
            code: "ep",
            code_long: &["--eval", "--print"],
            repeated: false,
            module: None,
            value: "rC",
            attached: "",
            value_long: &[
                "--require",
                "--preload",
                "--import",
                "--loader",
                "--experimental-loader",
                "--conditions",
                "--env-file",
                "--cwd",
                "--config",
            ],
        },
    }
}

pub(crate) fn interpreter_args<'a>(name: &str, args: &'a [Word]) -> InterpreterArgs<'a> {
    let opts = interpreter_options(name);
    let mut out = InterpreterArgs {
        code: None,
        module: None,
        script: None,
        rest: &[],
    };
    let add_code = |out: &mut InterpreterArgs<'a>, w: Word| match &mut out.code {
        Some(code) => {
            code.text.push('\n');
            code.text.push_str(&w.text);
            code.dynamic |= w.dynamic;
            code.glob |= w.glob;
            code.braces |= w.braces;
            code.quoted |= w.quoted;
        }
        None => out.code = Some(w),
    };
    // `node -p -e CODE`, `node -pe CODE`: of two code options the first only says what
    // to do with the result; the code follows the last.
    let is_code_option = |w: &Word| {
        let t = w.text.as_str();
        opts.code_long.contains(&t)
            || t.strip_prefix('-').is_some_and(|cluster| {
                !cluster.is_empty() && cluster.chars().all(|c| opts.code.contains(c))
            })
    };
    let mut i = 0;
    while i < args.len() {
        let w = &args[i];
        let t = w.text.as_str();
        i += 1;
        if t == "-" {
            // The program comes from stdin.
            break;
        }
        if t == "--" || !t.starts_with('-') {
            let script = if t == "--" { args.get(i) } else { Some(w) };
            // After code, the remaining words are the program's arguments.
            if out.code.is_none() {
                out.script = script.filter(|s| s.text != "-");
                out.rest = args.get(i + usize::from(t == "--")..).unwrap_or(&[]);
            }
            break;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (key, value) = match long.split_once('=') {
                Some((k, v)) => (&t[..2 + k.len()], Some(v)),
                None => (t, None),
            };
            if opts.code_long.contains(&key) {
                if value.is_none() && args.get(i).is_some_and(is_code_option) {
                    continue;
                }
                let code = match value {
                    Some(v) => Some(part_of(w, v)),
                    None => {
                        i += 1;
                        args.get(i - 1).cloned()
                    }
                };
                if let Some(c) = code {
                    add_code(&mut out, c);
                }
                if !opts.repeated {
                    break;
                }
            } else if value.is_none() && opts.value_long.contains(&key) {
                i += 1;
            }
            continue;
        }
        // A cluster of short options: `-uc CODE`, `-pi.bak`, `-MJSON`, `-lne CODE`.
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            let rest = &cluster[pos + c.len_utf8()..];
            if opts.code.contains(c) {
                // The rest of the cluster is more code options (`-pe`): the code is the
                // next word; so it is after a second code option (`-p -e CODE`).
                let clustered = !rest.is_empty() && rest.chars().all(|r| opts.code.contains(r));
                if rest.is_empty() && args.get(i).is_some_and(is_code_option) {
                    break;
                }
                if let Some(code) = option_value(w, if clustered { "" } else { rest }, args, &mut i)
                {
                    add_code(&mut out, code);
                }
                if !opts.repeated {
                    return out;
                }
                break;
            }
            if opts.module == Some(c) {
                // `-m pytest`, `-mpytest`
                out.module = option_value(w, rest, args, &mut i);
                out.rest = args.get(i..).unwrap_or(&[]);
                return out;
            }
            if opts.value.contains(c) {
                option_value(w, rest, args, &mut i);
                break;
            }
            if opts.attached.contains(c) {
                break;
            }
        }
    }
    out
}

/// The value of a short option: the rest of its word, else the next word (taken from
/// `args` at `next`).
fn option_value(w: &Word, rest: &str, args: &[Word], next: &mut usize) -> Option<Word> {
    if rest.is_empty() {
        *next += 1;
        args.get(*next - 1).cloned()
    } else {
        Some(part_of(w, rest))
    }
}

/// A word made from part of another (a value attached to its option).
fn part_of(w: &Word, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: w.dynamic,
        glob: false,
        braces: false,
        quoted: w.quoted,
        span: w.span,
    }
}

/// What `sh` / `bash` arguments mean: `-c CODE` (also clustered: `-ec`, `-lc`), a script
/// file, or neither (commands from stdin; with `-s` the words after the options are
/// `$1`, `$2`, not a script).
pub(crate) struct ShellArgs<'a> {
    pub code: Option<&'a Word>,
    pub script: Option<&'a Word>,
    /// The words after the code (`$0`, `$1`, …) or, reading the commands from stdin,
    /// after the options (`$1`, …).
    pub rest: &'a [Word],
}

pub(crate) fn shell_args(args: &[Word]) -> ShellArgs<'_> {
    let mut c_mode = false;
    let mut s_mode = false;
    let mut i = 0;
    while i < args.len() {
        let t = args[i].text.as_str();
        if t == "--" || t == "-" {
            i += 1;
            break;
        }
        if let Some(long) = t.strip_prefix("--") {
            i += if matches!(long, "rcfile" | "init-file") {
                2
            } else {
                1
            };
            continue;
        }
        if (t.starts_with('-') || t.starts_with('+')) && t.len() > 1 {
            if t[1..].contains('c') {
                c_mode = true;
            }
            // bash reads the input for `+s` too (dash runs the script: the vaguer
            // reading is taken).
            if t[1..].contains('s') {
                s_mode = true;
            }
            // `-o pipefail`, `+O extglob`: the option name is the next word.
            i += if t[1..].ends_with('o') || t[1..].ends_with('O') {
                2
            } else {
                1
            };
            continue;
        }
        break;
    }
    let first = args.get(i);
    if c_mode {
        ShellArgs {
            code: first,
            script: None,
            rest: args.get(i + 1..).unwrap_or(&[]),
        }
    } else {
        let script = first.filter(|_| !s_mode);
        ShellArgs {
            code: None,
            script,
            // A trailing option that takes a value (`bash -o`) leaves `i` past the end.
            rest: match script {
                Some(_) => &[],
                None => args.get(i..).unwrap_or(&[]),
            },
        }
    }
}

/// Removes wrappers (`sudo`, `env`, `timeout`, `xargs`, … and the runners) from the front
/// of argv, recording them in `wrappers` (see [`crate::wrappers`]). Whether what is left is
/// a package of any code, not the program of its name (`npx ls`, see [`crate::program`]).
pub(crate) fn unwrap_wrappers(cmd: &mut Command) -> bool {
    unwrap_wrappers_until(cmd, |_| false, Some(false))
}

/// [`unwrap_wrappers`], stopping at a name `function` says is a function of the flow,
/// while the shell itself runs it (after `time`, not after `sudo`). `time_keyword`: whether
/// a `time` at the front is the bash keyword (`None`: not known).
pub(crate) fn unwrap_wrappers_until(
    cmd: &mut Command,
    function: impl Fn(&str) -> bool,
    time_keyword: Option<bool>,
) -> bool {
    loop {
        if cmd.wrappers.iter().all(|w| w.name == "time")
            && cmd
                .argv
                .first()
                .is_some_and(|w| !w.dynamic && function(&w.text))
        {
            return false;
        }
        let Some(name) = cmd.argv.first().map(|w| base_name(&w.text).to_string()) else {
            return false;
        };
        // `./sudo ls`: some program of that name.
        if !cmd
            .argv
            .first()
            .is_some_and(|w| program::usual_place(&w.text))
        {
            return false;
        }
        // tree-sitter-bash drops the `-` of `uv run - <<EOF`: a heredoc can be the program.
        let stdin_text = cmd
            .redirects
            .iter()
            .any(|r| matches!(r.kind, RedirectKind::Heredoc | RedirectKind::Herestring));
        if let Some(r) = crate::runner::runner(&name, &cmd.argv[1..], stdin_text) {
            let source = r.source.clone();
            unwrap_runner(cmd, name, r);
            let known = |registry| {
                cmd.argv
                    .first()
                    .is_some_and(|w| program::packaged(registry, w, &source.from).is_some())
            };
            if source.elsewhere || source.registry.is_some_and(|r| !known(r)) {
                return true;
            }
            continue;
        }
        if !crate::wrappers::is_wrapper(&name) {
            return false;
        }
        let assigned: Vec<&str> = cmd.env.iter().map(|a| a.name.as_str()).collect();
        let cx = crate::wrappers::Context {
            time_keyword: if cmd.wrappers.is_empty() {
                time_keyword
            } else {
                Some(false)
            },
            assigned: &assigned,
        };
        let Some(p) = crate::wrappers::parse(&name, &cmd.argv[1..], &cx) else {
            return false;
        };
        let span = cmd.argv[0].span;
        let skip = p.start.min(cmd.argv.len() - 1);
        let mut removed: Vec<Word> = cmd.argv.drain(..1 + skip).collect();
        cmd.argv.splice(0..0, p.prefix);
        // `xargs` alone runs `echo`.
        if cmd.argv.is_empty() {
            cmd.argv = vec![Word {
                text: "echo".into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span,
            }];
        }
        // The assignments of `env` and `sudo` are the command's environment, not their
        // own arguments.
        let mut args = Vec::new();
        for (i, w) in removed.drain(1..).enumerate() {
            if !p.env.contains(&i) {
                args.push(w);
                continue;
            }
            if let Some((k, v)) = w.text.split_once('=') {
                cmd.env.push(Assignment {
                    name: k.to_string(),
                    value: Some(Word {
                        text: v.to_string(),
                        dynamic: w.dynamic,
                        glob: false,
                        braces: false,
                        quoted: w.quoted,
                        span: w.span,
                    }),
                });
            }
        }
        let note = crate::wrappers::note(&name, &args);
        cmd.wrappers.push(Wrapper { name, args, note });
    }
}

/// The variables set for `cmd` alone: in front of it, by `env`, `sudo` and `cross-env`.
fn own_env(cmd: &Command) -> Vec<Assignment> {
    let mut env = cmd.env.clone();
    for w in &cmd.wrappers {
        env.extend(crate::wrappers::env_assignments(&w.name, &w.args));
    }
    env
}

/// `"PATH=/x:$PATH"`: the name and the value of a word that is an assignment for `export`.
fn quoted_assignment(w: &Word) -> Option<(String, Word)> {
    let (name, value) = w.text.split_once('=')?;
    vars::is_identifier(name).then(|| {
        let mut word = w.clone();
        word.text = value.to_string();
        (name.to_string(), word)
    })
}

/// The directory a command runs in: `cmd.cwd` (where the shell is) changed by its
/// wrappers (`env -C DIR`, `sudo -D DIR`, `uv run --directory DIR`). Its redirects stay
/// in `cmd.cwd`: the shell opens them before the wrapper changes the directory.
pub(crate) fn run_cwd(cmd: &Command) -> Option<String> {
    wrapper_cwd(cmd.cwd.clone(), &cmd.wrappers)
}

/// The directory after `wrappers`, starting in `cwd`.
pub(crate) fn wrapper_cwd(cwd: Option<String>, wrappers: &[Wrapper]) -> Option<String> {
    wrappers.iter().fold(cwd, |cwd, w| {
        let dir =
            crate::wrappers::dir(&w.name, &w.args).or_else(|| crate::runner::dir(&w.name, &w.args));
        match dir.filter(|d| !d.is_empty()) {
            Some(d) => Some(path::join(cwd.as_deref(), &d)),
            None => cwd,
        }
    })
}

/// Moves a runner (`uv run`, `npx`, …) from `argv` to the wrappers. The words it puts in
/// front of the command (`python` for `uv run script.py`) point at the runner's name.
fn unwrap_runner(cmd: &mut Command, name: String, r: crate::runner::Runner) {
    let span = cmd.argv[0].span;
    let mut removed: Vec<Word> = cmd.argv.drain(..(1 + r.skip).min(cmd.argv.len())).collect();
    let prefix = r.prefix.iter().map(|text| Word {
        text: (*text).to_string(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span,
    });
    cmd.argv.splice(0..0, prefix);
    let args = removed.drain(1..).collect();
    cmd.wrappers.push(Wrapper {
        name,
        args,
        note: Some(r.note),
    });
}
