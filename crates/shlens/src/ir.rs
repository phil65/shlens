//! The flow IR: the structure of a shell command, with an operation on every command.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A range in the source command. Positions count in what the language indexes strings
/// by, so `source[start..end]` is the text: UTF-8 bytes in Rust and in the JSON of the
/// command line, code points in Python, UTF-16 code units in JavaScript.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn slice<'a>(&self, src: &'a str) -> &'a str {
        &src[self.start..self.end]
    }
}

/// The result of [`crate::parse`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Flow {
    /// The command as given.
    pub source: String,
    /// False when the input is unfinished or has syntax errors (e.g. a tool call still
    /// streaming in); the unparsable parts are `opaque` nodes. Also when code runs that is
    /// only known at runtime (`bash -c "$X"`).
    pub complete: bool,
    /// Working directory the command starts in, if given to the parser.
    pub cwd: Option<String>,
    pub root: Node,
}

/// One node of the flow tree.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Node {
    /// Runs one after the other, regardless of success (`a; b`, newlines).
    #[schemars(title = "SeqNode")]
    Seq { items: Vec<Node>, span: Span },
    /// `right` runs only if `left` succeeds (`a && b`).
    #[schemars(title = "AndNode")]
    And {
        left: Box<Node>,
        right: Box<Node>,
        span: Span,
    },
    /// `right` runs only if `left` fails (`a || b`).
    #[schemars(title = "OrNode")]
    Or {
        left: Box<Node>,
        right: Box<Node>,
        span: Span,
    },
    /// Output of each stage is the input of the next (`a | b | c`).
    #[schemars(title = "PipelineNode")]
    Pipeline {
        group: usize,
        stages: Vec<Node>,
        negated: bool,
        span: Span,
    },
    #[schemars(title = "CommandNode")]
    Command(Box<Command>),
    /// `( … )`: runs in a subshell, directory changes inside don't leak out.
    #[schemars(title = "SubshellNode")]
    Subshell { body: Box<Node>, span: Span },
    /// `{ …; }`: grouping only (usually for a shared redirect).
    #[schemars(title = "GroupNode")]
    Group {
        body: Box<Node>,
        redirects: Vec<Redirect>,
        span: Span,
    },
    /// `for`, `while`, `until`.
    #[schemars(title = "LoopNode")]
    Loop {
        kind: LoopKind,
        /// Loop variable (`for f in …`).
        variable: Option<String>,
        /// The items of a `for … in` loop; `None` for `while`/`until` and `for (( ))`.
        items: Option<Vec<Word>>,
        /// The condition of a `while`/`until` loop.
        condition: Option<Box<Node>>,
        body: Box<Node>,
        redirects: Vec<Redirect>,
        span: Span,
    },
    #[schemars(title = "IfNode")]
    If {
        branches: Vec<IfBranch>,
        else_body: Option<Box<Node>>,
        span: Span,
    },
    #[schemars(title = "CaseNode")]
    Case {
        subject: Word,
        arms: Vec<CaseArm>,
        span: Span,
    },
    #[schemars(title = "FunctionDefNode")]
    FunctionDef {
        name: String,
        body: Box<Node>,
        span: Span,
    },
    /// `a &`: runs in the background.
    #[schemars(title = "BackgroundNode")]
    Background { body: Box<Node>, span: Span },
    /// Something shlens could not parse (unfinished input, unsupported syntax).
    #[schemars(title = "OpaqueNode")]
    Opaque { text: String, span: Span },
}

impl Node {
    /// The source range of the node.
    pub fn span(&self) -> Span {
        match self {
            Node::Seq { span, .. }
            | Node::And { span, .. }
            | Node::Or { span, .. }
            | Node::Pipeline { span, .. }
            | Node::Subshell { span, .. }
            | Node::Group { span, .. }
            | Node::Loop { span, .. }
            | Node::If { span, .. }
            | Node::Case { span, .. }
            | Node::FunctionDef { span, .. }
            | Node::Background { span, .. }
            | Node::Opaque { span, .. } => *span,
            Node::Command(c) => c.span,
        }
    }

    /// The nodes directly inside this one, in source order: the parts of a list or
    /// pipeline, the condition and body of a loop or branch, and for a command its
    /// nested flow (`sh -c`, `find -exec`) and its substitutions (`$(…)`).
    pub fn children(&self) -> Vec<&Node> {
        match self {
            Node::Seq { items, .. } => items.iter().collect(),
            Node::Pipeline { stages, .. } => stages.iter().collect(),
            Node::And { left, right, .. } | Node::Or { left, right, .. } => vec![left, right],
            Node::Subshell { body, .. }
            | Node::Group { body, .. }
            | Node::FunctionDef { body, .. }
            | Node::Background { body, .. } => vec![body],
            Node::Loop {
                condition, body, ..
            } => condition.iter().map(|c| &**c).chain([&**body]).collect(),
            Node::If {
                branches,
                else_body,
                ..
            } => branches
                .iter()
                .flat_map(|b| [&b.condition, &b.body])
                .chain(else_body.iter().map(|e| &**e))
                .collect(),
            Node::Case { arms, .. } => arms.iter().filter_map(|a| a.body.as_ref()).collect(),
            Node::Command(c) => c
                .inner
                .iter()
                .map(|i| &**i)
                .chain(&c.substitutions)
                .collect(),
            Node::Opaque { .. } => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum LoopKind {
    For,
    While,
    Until,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct IfBranch {
    pub condition: Node,
    pub body: Node,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct CaseArm {
    pub patterns: Vec<String>,
    pub body: Option<Node>,
    /// What bash does after the arm.
    #[serde(default, skip_serializing_if = "ArmEnd::is_break")]
    pub end: ArmEnd,
}

/// What follows an arm of a `case` that ran.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ArmEnd {
    /// `;;`: the `case` is over.
    #[default]
    Break,
    /// `;&`: the next arm runs, whatever its patterns.
    NextArm,
    /// `;;&`: the next arm with a pattern that matches runs too.
    NextMatch,
}

impl ArmEnd {
    pub(crate) fn is_break(&self) -> bool {
        *self == Self::Break
    }
}

/// A simple command, with what it does.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Command {
    /// Unique per flow, in source order (the step id).
    pub id: usize,
    /// The numbered step this command belongs to (all stages of a pipeline share it).
    pub group: usize,
    /// Name and arguments, after wrappers (`xargs`, `timeout`, `env`, …) are removed.
    pub argv: Vec<Word>,
    /// Wrappers in front of the command, outermost first (`sudo`, `timeout 30`, `xargs`).
    pub wrappers: Vec<Wrapper>,
    /// `VAR=value` assignments in front of the command (or a bare assignment).
    pub env: Vec<Assignment>,
    pub redirects: Vec<Redirect>,
    /// `$(…)` and `<(…)` inside the arguments, as nested flows.
    pub substitutions: Vec<Node>,
    /// Code in another language passed in a heredoc or `-c`/`-e` argument.
    pub embedded: Option<Embedded>,
    /// A nested flow the command runs: `sh -c '…'`, `bash <<EOF`, `find -exec …`.
    pub inner: Option<Box<Node>>,
    /// Present when the command calls (or may call) a function defined in this flow.
    pub function_call: Option<FunctionCall>,
    /// Where the command runs.
    pub cwd: Option<String>,
    /// What it does; `None` for unknown commands.
    pub op: Option<Operation>,
    pub span: Span,
}

/// Marker on a command that calls (or may call) a function defined in this flow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct FunctionCall {
    /// Function name when known; `None` when a dynamic command word may match any
    /// function defined so far.
    pub name: Option<String>,
    /// True when the function's body was lowered as this command's `inner` flow.
    pub followed: bool,
    /// Span of the [`Node::FunctionDef`] being called, when a single definition is known.
    pub definition: Option<Span>,
}

impl Command {
    pub fn name(&self) -> Option<&str> {
        self.argv.first().map(|w| w.text.as_str())
    }
}

/// A command that runs another one: `xargs`, `timeout 30`, `sudo -u www`, `env`, `nohup`,
/// `time`, `nice`, `exec`, `command`, `builtin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Wrapper {
    /// `xargs`, `timeout`, `sudo`, …
    pub name: String,
    /// Its own options and arguments (`30` for `timeout 30`, `-u` and `www` for
    /// `sudo -u www`).
    pub args: Vec<Word>,
    /// What it changes about the command, as the phrases say it: "as root", "for at most
    /// 30 seconds". `None` when there is nothing to add (`command`, `env FOO=1`), and for
    /// `xargs`, which the operation's own phrase covers ("each listed file").
    pub note: Option<String>,
}

impl Wrapper {
    /// The word `xargs` replaces with each input (`-I {}`, `-i`, `--replace=R`).
    pub fn placeholder(&self) -> Option<&str> {
        if self.name != "xargs" {
            return None;
        }
        crate::wrappers::xargs_placeholder(&self.args)
    }
}

/// A shell word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Word {
    /// The word with quotes removed; expansions (`$x`, `$(…)`) stay as written.
    pub text: String,
    /// True when the value is only known at runtime (contains an expansion).
    pub dynamic: bool,
    /// True when it contains an unquoted glob pattern (`*.py`, `?`, `[a-z]`).
    pub glob: bool,
    /// True when bash's brace expansion splits it into several words (`{a,b}`, `{1..3}`).
    pub braces: bool,
    /// True when any part of the word was quoted (`'…'`, `"…"`, `$'…'`, `\x`).
    pub quoted: bool,
    pub span: Span,
}

impl Word {
    /// Whether pathname or brace expansion may turn this word into several words.
    pub(crate) fn may_split(&self) -> bool {
        self.glob || self.braces
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Assignment {
    pub name: String,
    pub value: Option<Word>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Redirect {
    /// File descriptor if given (`2>`).
    pub fd: Option<u32>,
    pub kind: RedirectKind,
    /// File name, fd number (for `>&`), or herestring value.
    pub target: Option<Word>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RedirectKind {
    /// `<`
    Read,
    /// `>`, `>|`
    Write,
    /// `>>`
    Append,
    /// `&>`: stdout and stderr to a file
    WriteAll,
    /// `&>>`: append stdout and stderr to a file
    AppendAll,
    /// `>&`, `<&`: duplicate a descriptor (`2>&1`)
    Dup,
    /// `<<`, `<<-`
    Heredoc,
    /// `<<<`
    Herestring,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Embedded {
    /// `python`, `javascript`, `bash`, `jq`, `awk`, `sql`, or `text`.
    pub language: String,
    pub source: String,
    pub span: Span,
}

/// What a command does, in plain terms.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Operation {
    pub category: Category,
    /// Full description: "replace `a` with `b` in main.rs".
    pub phrase: String,
    /// Compact form for one-line summaries: "replace `a`".
    pub short: String,
    pub inputs: Vec<Target>,
    pub outputs: Vec<Target>,
    pub details: Option<Details>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Category {
    /// Show file contents (cat, head, tail, …).
    Read,
    /// Search text (grep, rg).
    Search,
    /// Find or list files (find, ls, tree, …).
    Find,
    /// Change files in place (sed -i, yq -i).
    Edit,
    /// Transform a text stream (sort, cut, awk, sed without -i, …).
    Transform,
    /// Query structured data (jq, yq, xan, sqlite3).
    Query,
    /// Compare or checksum (diff, comm, sha256sum).
    Compare,
    /// Create or write files (> file, tee, touch, mkdir, cp).
    Write,
    /// Print text (echo, printf, date, …).
    Print,
    Move,
    Delete,
    /// Pack, unpack, encode (tar, gzip, base64).
    Archive,
    /// Get something from the network (curl, wget, git fetch, installs).
    Fetch,
    /// Change something outside this machine (git push, gh pr merge, curl -X POST, npm publish).
    Send,
    /// Run code (python, node, sh scripts).
    RunCode,
    /// Change directory or shell state (cd, export).
    Navigate,
    Other,
}

/// Something an operation reads or writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Target {
    /// A file or directory path (possibly a glob or dynamic), resolved against the
    /// command's working directory when that is known.
    #[schemars(title = "PathTarget")]
    Path {
        path: String,
        resolved: String,
        glob: bool,
        dynamic: bool,
    },
    /// Data from the previous pipeline stage, a heredoc or the terminal.
    #[schemars(title = "StdinTarget")]
    Stdin,
    #[schemars(title = "StdoutTarget")]
    Stdout,
    #[schemars(title = "UrlTarget")]
    Url { url: String },
    /// The entries inside a folder that match a filter (`find DIR -name '*.png'`,
    /// `rm DIR/*.log`); the folder itself is not one of them.
    #[schemars(title = "MatchingTarget")]
    Matching(Matching),
}

/// Entries inside a folder, selected by name, type or other conditions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Matching {
    /// The folder as written.
    pub path: String,
    /// The folder, resolved against the command's working directory when that is known.
    pub resolved: String,
    /// True when the folder is only known at runtime (contains an expansion).
    pub dynamic: bool,
    /// Name or path patterns as given (`-name`, `-path`, `-regex`, the last segment of a
    /// glob); empty: any name.
    pub patterns: Vec<String>,
    /// `file`, `dir`, `link`, or `None` for any.
    pub file_type: Option<String>,
    /// True when entries in subfolders match too (`find`), false for the folder's direct
    /// entries (`DIR/*.log`).
    pub recursive: bool,
    /// Further conditions, as phrases: "modified more than 7 days ago", "skipping `.git`".
    pub conditions: Vec<String>,
}

impl Matching {
    /// A phrase for the entries, with the resolved folder:
    /// "`*.png` files under /repo/out (modified more than 7 days ago)".
    pub fn describe(&self) -> String {
        let noun = match self.file_type.as_deref() {
            Some("dir") => "folders",
            Some("link") => "links",
            Some("file") => "files",
            Some(other) => other,
            None if self.patterns.is_empty() => "everything",
            None => "files",
        };
        let what = if self.patterns.is_empty() {
            noun.to_string()
        } else {
            let names: Vec<String> = self.patterns.iter().map(|p| crate::ops::q(p)).collect();
            format!("{} {noun}", crate::ops::list(names))
        };
        let prep = if self.recursive { "under" } else { "in" };
        let notes = if self.conditions.is_empty() {
            String::new()
        } else {
            format!(" ({})", self.conditions.join(", "))
        };
        format!("{what} {prep} {}{notes}", self.resolved)
    }
}

/// Per-category details of an operation.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Details {
    #[schemars(title = "SearchDetails")]
    Search {
        pattern: String,
        fixed: bool,
        ignore_case: bool,
        invert: bool,
    },
    #[schemars(title = "ReplaceDetails")]
    Replace {
        pattern: String,
        replacement: String,
        global: bool,
    },
    #[schemars(title = "QueryDetails")]
    Query {
        /// `jq`, `yq`, `xan`, `sql`.
        language: String,
        expression: String,
    },
    #[schemars(title = "FindDetails")]
    Find {
        names: Vec<String>,
        /// `file`, `dir`, or `None` for any.
        file_type: Option<String>,
    },
    #[schemars(title = "CodeDetails")]
    Code {
        language: String,
        source: Option<String>,
    },
    #[schemars(title = "FetchDetails")]
    Fetch { url: String, method: String },
}
