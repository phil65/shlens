//! Parse shell commands into a readable flow of operations.
//!
//! ```
//! let flow = shlens::parse("rg -l old_name src | xargs sed -i 's/old_name/new_name/g'");
//! let steps = flow.steps();
//! assert_eq!(steps[0].op.as_ref().unwrap().phrase, "search src for `old_name`, list matching files");
//! assert_eq!(steps[1].op.as_ref().unwrap().phrase, "replace `old_name` with `new_name` in each listed file");
//! ```

mod annotate;
mod environ;
mod heredoc;
pub mod ir;
mod mermaid;
mod ops;
mod parse;
pub mod path;
mod program;
mod render;
mod runner;
mod vars;
mod views;
mod wrappers;

pub use ir::*;
pub use mermaid::Direction;
pub use views::{Block, ChangeTarget, Condition, Edge, EdgeKind, Files, Graph, GraphNode, Step};

/// Parses a shell command. Never fails: unfinished or unknown parts become
/// [`Node::Opaque`] and [`Flow::complete`] is false.
pub fn parse(source: &str) -> Flow {
    parse_with(source, None)
}

/// Like [`parse`], with the directory the command starts in (used to resolve paths).
pub fn parse_with(source: &str, cwd: Option<&str>) -> Flow {
    let mut counters = parse::Counters::default();
    let cwd_owned = cwd.map(str::to_string);
    // tree-sitter-bash reads heredocs wrongly: they are found first (see `heredoc`).
    let joined = heredoc::join_lines(source);
    let prepared = heredoc::prepare(&joined.text);
    let (mut root, complete) = match parse::parse_tree(&prepared.text) {
        Some(tree) => {
            let root = tree.root_node();
            let mut lower =
                parse::Lower::new(&prepared, &joined, source, &mut counters, cwd_owned.clone());
            let node = lower.program(root);
            (
                node,
                !parse::has_real_error(root, &prepared.text)
                    && !counters.error
                    && !counters.undecoded.get()
                    && joined.complete
                    && prepared.complete(),
            )
        }
        None => (
            Node::Opaque {
                text: source.to_string(),
                span: Span {
                    start: 0,
                    end: source.len(),
                },
            },
            false,
        ),
    };
    annotate::annotate(
        &mut root,
        &ops::Io {
            base_cwd: cwd_owned.clone(),
            unread: std::rc::Rc::new(std::mem::take(&mut counters.unread)),
            environs: std::rc::Rc::new(std::mem::take(&mut counters.environs)),
            ..ops::Io::default()
        },
        &counters.literal_tildes,
    );
    Flow {
        source: source.to_string(),
        complete,
        cwd: cwd_owned,
        root,
    }
}

/// JSON Schema of [`Flow`] and the views.
pub fn schema() -> serde_json::Value {
    #[derive(schemars::JsonSchema)]
    #[allow(dead_code)]
    struct Shlens {
        flow: Flow,
        steps: Vec<Step>,
        graph: Graph,
        files: Files,
        change_targets: Vec<ChangeTarget>,
    }
    serde_json::to_value(schemars::schema_for!(Shlens)).expect("schema serialises")
}

/// The unit [`Span`] positions are counted in, in the JSON of [`analyze_json`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Offsets {
    /// UTF-8 bytes: what `&str` indexes by, and what [`Flow`] holds.
    Bytes,
    /// Unicode code points: what a Python `str` indexes by.
    Chars,
    /// UTF-16 code units: what a JavaScript string indexes by.
    Utf16,
}

/// Parses `source` and returns the flow with all its views as one JSON document:
/// `{"flow", "steps", "graph", "files", "change_targets", "summary", "render", "mermaid"}`. For bindings to
/// other languages: `offsets` is the unit their strings are indexed by, so that
/// `source[span.start..span.end]` is right there too.
pub fn analyze_json(source: &str, cwd: Option<&str>, offsets: Offsets) -> String {
    #[derive(serde::Serialize)]
    struct Analysis<'a> {
        flow: &'a Flow,
        steps: &'a [Step],
        graph: Graph,
        files: Files,
        change_targets: Vec<ChangeTarget>,
        summary: String,
        render: String,
        mermaid: String,
    }
    let flow = parse_with(source, cwd);
    let steps = flow.steps();
    let analysis = Analysis {
        flow: &flow,
        steps: &steps,
        graph: views::graph(&steps),
        files: views::files(&flow, &steps),
        change_targets: views::change_targets(&steps),
        summary: views::summary(&steps),
        render: render::render(&flow, &steps),
        mermaid: mermaid::mermaid(&flow, &steps, Direction::default()),
    };
    // In ASCII text all three units are the same.
    if offsets == Offsets::Bytes || source.is_ascii() {
        return serde_json::to_string(&analysis).expect("serialisable");
    }
    let mut value = serde_json::to_value(&analysis).expect("serialisable");
    convert_spans(&mut value, &unit_positions(source, offsets));
    value.to_string()
}

/// For every byte position of `source`, the position in the units of `offsets`.
fn unit_positions(source: &str, offsets: Offsets) -> Vec<usize> {
    let mut table = Vec::with_capacity(source.len() + 1);
    let mut units = 0;
    for c in source.chars() {
        table.extend(std::iter::repeat_n(units, c.len_utf8()));
        units += match offsets {
            Offsets::Bytes => c.len_utf8(),
            Offsets::Chars => 1,
            Offsets::Utf16 => c.len_utf16(),
        };
    }
    table.push(units);
    table
}

/// Rewrites every serialised [`Span`] (`{"start": …, "end": …}`) with `positions`.
fn convert_spans(value: &mut serde_json::Value, positions: &[usize]) {
    use serde_json::Value;
    // A stack of our own: the tree is as deep as the command is nested.
    let mut stack = vec![value];
    while let Some(v) = stack.pop() {
        match v {
            Value::Object(o) => {
                if o.len() == 2
                    && let (Some(start), Some(end)) = (
                        o.get("start").and_then(Value::as_u64),
                        o.get("end").and_then(Value::as_u64),
                    )
                {
                    let at = |byte: u64| {
                        let last = positions.len() - 1;
                        positions[usize::try_from(byte).map_or(last, |b| b.min(last))]
                    };
                    o.insert("start".into(), at(start).into());
                    o.insert("end".into(), at(end).into());
                } else {
                    stack.extend(o.values_mut());
                }
            }
            Value::Array(a) => stack.extend(a.iter_mut()),
            _ => {}
        }
    }
}

impl Flow {
    /// The flow as a flat list of steps, each with its condition and enclosing blocks.
    pub fn steps(&self) -> Vec<Step> {
        views::steps(self)
    }

    /// Data flow: operations as nodes, edges for pipes, files and substitutions.
    pub fn graph(&self) -> Graph {
        views::graph(&self.steps())
    }

    /// Files and folders read, written and deleted (resolved against the working directory);
    /// entries deleted inside a folder that stays (`find DIR -name '*.png' -delete`) are in
    /// [`Files::deleted_matching`], not in [`Files::deleted`].
    pub fn files(&self) -> Files {
        views::files(self, &self.steps())
    }

    /// Local paths the steps may change, keyed by step id. These are candidates for
    /// capturing a before/after diff, not a record of changes that happened.
    pub fn change_targets(&self) -> Vec<ChangeTarget> {
        views::change_targets(&self.steps())
    }

    /// One line: "search for `x`, replace `a`, query JSON `.items`".
    pub fn summary(&self) -> String {
        views::summary(&self.steps())
    }

    /// The flow as an indented text tree.
    pub fn render(&self) -> String {
        render::render(self, &self.steps())
    }

    /// The flow as a Mermaid flowchart (`flowchart TD`): one node per command with its
    /// phrase, arrows for `;` / `&&` / `||`, thick arrows for pipes and `$(…)`, dotted
    /// arrows for files handed from one step to a later one, subgraphs for loops,
    /// subshells and background jobs. Always valid Mermaid, also for incomplete input.
    pub fn mermaid(&self) -> String {
        self.mermaid_with(Direction::default())
    }

    /// [`Flow::mermaid`] laid out in `direction`: only the first line differs
    /// (`flowchart LR`).
    pub fn mermaid_with(&self, direction: Direction) -> String {
        mermaid::mermaid(self, &self.steps(), direction)
    }
}

/// The raw tree-sitter syntax tree (for debugging) of the text that is parsed: without
/// the heredoc bodies (see `heredoc`).
#[doc(hidden)]
pub fn dump_tree(src: &str) -> String {
    let mut out = String::new();
    let joined = heredoc::join_lines(src);
    let prepared = heredoc::prepare(&joined.text);
    let src: &str = &prepared.text;
    let Some(tree) = parse::parse_tree(src) else {
        return out;
    };
    // With a cursor, not by recursion: the syntax tree is as deep as the input likes.
    let mut cursor = tree.walk();
    let mut depth = 0;
    loop {
        let n = cursor.node();
        let text = if n.child_count() == 0 {
            format!(" {:?}", &src[n.byte_range()])
        } else {
            String::new()
        };
        let field = cursor
            .field_name()
            .map(|f| format!("{f}: "))
            .unwrap_or_default();
        out.push_str(&format!(
            "{}{field}{}{text}\n",
            "  ".repeat(depth),
            n.kind()
        ));
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return out;
            }
            depth -= 1;
        }
    }
}
