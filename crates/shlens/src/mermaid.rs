//! Mermaid flowchart of the flow: control flow and data flow in one diagram.
//!
//! Layout is `flowchart TD` unless asked otherwise ([`Direction`]): node labels are
//! sentences ("search src for `x`, list matching files"), so stacking the usual 2–6 steps
//! top to bottom keeps the diagram as narrow as its longest phrase, which fits chat and
//! side panes; with `LR` the same chain grows sideways by a full sentence per step, which
//! suits a wide page. The direction is the first line only; the rest is the same.
//!
//! - one node per command, labelled with its phrase; unparsed parts are dashed and grey,
//!   and unfinished input without one ends in a grey "… (incomplete)" node
//! - control flow: `;` plain arrow, `&&` "then", `||` "if it fails", the branches of an
//!   `if` "then" / "else", case arms "if <pattern>"; an arm that ends in `;;&` goes on to
//!   every arm below it that may match, in a long `case` only to the next one
//!   (`MAX_JUMPS`)
//! - data flow: pipes `==>`, `$(…)` / `<(…)` `==>` labelled with the syntax, a file one step
//!   writes and a later one reads `-.->` labelled with the file
//! - nested code a command runs (`sh -c`, `bash <<EOF`, `find -exec`): an arrow labelled
//!   "runs" or "for each found file"
//! - loops, subshells, background jobs and function bodies are subgraphs; edges from and
//!   to such a block attach to the subgraph
//!
//! After `a && b`, a following `; c` is drawn from `b` only: `a` failing also reaches `c`,
//! but drawing every such edge clutters the common `cd x && … ; …` chains.

use std::collections::{HashMap, HashSet};

use crate::ir::{ArmEnd, Flow, LoopKind, Node};
use crate::ops::trunc;
use crate::views::{self, EdgeKind, Step};

/// The edges a `case` gets from arms that end in `;;&` over the next arm to later ones: all
/// of them or, if there were more, none. Their number grows with the square of the number of
/// arms, and Mermaid draws no more than 500 edges.
const MAX_JUMPS: usize = 60;

/// How a path leaves a fragment, i.e. under which outcome the next part runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Out {
    /// Whatever the result.
    Any,
    /// Only on success (the left side of `||` succeeded).
    Ok,
    /// Only on failure (the left side of `&&` failed).
    Fail,
    /// An `if` / `case` that ran no branch.
    Skip,
}

#[derive(Default)]
struct Frag {
    entry: Option<String>,
    exits: Vec<(String, Out)>,
}

impl Frag {
    fn single(id: String) -> Self {
        Frag {
            entry: Some(id.clone()),
            exits: vec![(id, Out::Any)],
        }
    }
}

/// An arm of a `case`, drawn.
struct Arm {
    entry: Option<String>,
    exits: Vec<(String, Out)>,
    end: ArmEnd,
    /// When it runs; `None` for `*`.
    label: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arrow {
    /// Control flow.
    Normal,
    /// Data through stdout (pipes, substitutions).
    Thick,
    /// A file handed from one step to another.
    Dotted,
}

struct Builder<'a> {
    flow: &'a Flow,
    steps: HashMap<usize, &'a Step>,
    lines: Vec<String>,
    /// Node and subgraph ids in declaration order (edges are sorted by it).
    order: HashMap<String, usize>,
    edges: Vec<(String, String, String)>,
    /// The lines of `edges`: each is drawn once.
    drawn: HashSet<String>,
    depth: usize,
    blocks: usize,
    opaque: Vec<String>,
    decisions: usize,
}

/// The direction a Mermaid flowchart is laid out in ([`Flow::mermaid_with`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Direction {
    /// Top to bottom (`flowchart TD`): as narrow as the longest phrase, for chat and
    /// side panes.
    #[default]
    TopDown,
    /// Left to right (`flowchart LR`): for a wide page.
    LeftRight,
}

impl Direction {
    /// The keyword Mermaid uses: `TD` or `LR`.
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::TopDown => "TD",
            Direction::LeftRight => "LR",
        }
    }
}

pub(crate) fn mermaid(flow: &Flow, steps: &[Step], direction: Direction) -> String {
    let mut b = Builder {
        flow,
        steps: steps
            .iter()
            .filter(|s| !s.opaque)
            .map(|s| (s.id, s))
            .collect(),
        lines: Vec::new(),
        order: HashMap::new(),
        edges: Vec::new(),
        drawn: HashSet::new(),
        depth: 1,
        blocks: 0,
        opaque: Vec::new(),
        decisions: 0,
    };
    let frag = b.node(&flow.root);
    for e in views::graph(steps).edges {
        if e.kind == EdgeKind::File && b.steps.contains_key(&e.from) && b.steps.contains_key(&e.to)
        {
            let label = e.label.as_deref().map(|l| trunc(l, 40));
            b.edge(
                &format!("s{}", e.from),
                &format!("s{}", e.to),
                Arrow::Dotted,
                label.as_deref(),
            );
        }
    }
    // Unfinished input usually ends in an unparsed part; otherwise say so.
    if !flow.complete && b.opaque.is_empty() {
        b.declare("more", r#"    more["… (incomplete)"]"#.into());
        b.opaque.push("more".into());
        for (from, out) in &frag.exits {
            if *out != Out::Fail {
                b.edge(from, "more", Arrow::Dotted, None);
            }
        }
    }
    let mut out = format!("flowchart {}\n", direction.as_str());
    for l in &b.lines {
        out.push_str(l);
        out.push('\n');
    }
    let pos = |id: &str| b.order.get(id).copied().unwrap_or(usize::MAX);
    b.edges.sort_by_key(|(from, to, _)| (pos(from), pos(to)));
    for (_, _, e) in &b.edges {
        out.push_str("    ");
        out.push_str(e);
        out.push('\n');
    }
    if !b.opaque.is_empty() {
        out.push_str("    classDef opaque stroke-dasharray:4 3,color:#888\n");
        out.push_str(&format!("    class {} opaque\n", b.opaque.join(",")));
    }
    out
}

impl Builder<'_> {
    fn indent(&self) -> String {
        "    ".repeat(self.depth)
    }

    fn declare(&mut self, id: &str, line: String) {
        self.order.insert(id.to_string(), self.order.len());
        self.lines.push(line);
    }

    fn edge(&mut self, from: &str, to: &str, arrow: Arrow, label: Option<&str>) {
        let a = match arrow {
            Arrow::Normal => "-->",
            Arrow::Thick => "==>",
            Arrow::Dotted => "-.->",
        };
        let line = match label {
            Some(l) => format!("{from} {a}|\"{}\"| {to}", esc(l)),
            None => format!("{from} {a} {to}"),
        };
        if self.drawn.insert(line.clone()) {
            self.edges.push((from.to_string(), to.to_string(), line));
        }
    }

    /// Connects the exits of `from` that match `pick` to `to`'s entry.
    fn connect(
        &mut self,
        from: &[(String, Out)],
        to: &Frag,
        pick: impl Fn(Out) -> Option<&'static str>,
    ) {
        let Some(entry) = &to.entry else { return };
        for (id, out) in from {
            if let Some(label) = pick(*out) {
                let label = (!label.is_empty()).then_some(label);
                self.edge(id, entry, Arrow::Normal, label);
            }
        }
    }

    /// `l && right` / `l || right`: `l` is what stands left of the link, drawn already.
    fn link(&mut self, link: &Node, l: Frag) -> Frag {
        let (right, and) = match link {
            Node::And { right, .. } => (right, true),
            Node::Or { right, .. } => (right, false),
            _ => return l,
        };
        let r = self.node(right);
        if r.entry.is_none() {
            return l;
        }
        if and {
            self.connect(&l.exits, &r, |o| match o {
                Out::Any | Out::Ok => Some("then"),
                Out::Skip => Some("otherwise"),
                Out::Fail => None,
            });
        } else {
            self.connect(&l.exits, &r, |o| match o {
                Out::Any | Out::Fail => Some("if it fails"),
                _ => None,
            });
        }
        // What leaves the left side without running the right one.
        let mut exits = r.exits;
        exits.extend(l.exits.into_iter().filter_map(|(id, o)| match (and, o) {
            (true, Out::Any | Out::Fail) => Some((id, Out::Fail)),
            (false, Out::Any | Out::Ok | Out::Skip) => Some((id, Out::Ok)),
            _ => None,
        }));
        Frag {
            entry: l.entry.or(r.entry),
            exits,
        }
    }

    /// Draws `node`. It calls itself once per level of nesting, and in an unoptimised
    /// build its frame holds the temporaries of every arm: each kind has its own function.
    fn node(&mut self, node: &Node) -> Frag {
        match node {
            Node::Seq { .. } => self.sequence(node),
            Node::And { .. } | Node::Or { .. } => {
                // A chain is a left-nested tree: drawn in a loop, a long one costs no stack.
                let (first, links) = views::chain(node);
                let mut frag = self.node(first);
                for link in links.into_iter().rev() {
                    frag = self.link(link, frag);
                }
                frag
            }
            Node::Pipeline { .. } => self.pipeline(node),
            Node::Command(_) => self.command(node),
            Node::Group { body, .. } => self.node(body),
            Node::Subshell { body, .. } => self.block("in a subshell", |b| b.node(body)),
            Node::Background { body, .. } => self.block("in the background", |b| b.node(body)),
            Node::FunctionDef { name, body, .. } => {
                self.block(&format!("define the function {name}"), |b| b.node(body))
            }
            Node::Loop { .. } => self.repeat(node),
            Node::If { .. } => self.branches(node),
            Node::Case { .. } => self.case(node),
            Node::Opaque { .. } => self.unparsed(node),
        }
    }

    /// `a; b`: one part after the other.
    fn sequence(&mut self, node: &Node) -> Frag {
        let Node::Seq { items, .. } = node else {
            return Frag::default();
        };
        let mut frag = Frag::default();
        for item in items {
            let f = self.node(item);
            if f.entry.is_none() {
                continue;
            }
            // `;` runs the next part whatever happened; failure paths of `&&` are
            // left implicit (see the module docs).
            self.connect(&frag.exits, &f, |o| match o {
                Out::Any | Out::Ok => Some(""),
                Out::Skip => Some("otherwise"),
                Out::Fail => None,
            });
            if frag.entry.is_none() {
                frag.entry = f.entry;
            }
            frag.exits = f.exits;
        }
        frag
    }

    /// `a | b`: thick arrows from stage to stage.
    fn pipeline(&mut self, node: &Node) -> Frag {
        let Node::Pipeline { stages, .. } = node else {
            return Frag::default();
        };
        let mut frag = Frag::default();
        for stage in stages {
            let f = self.node(stage);
            let Some(entry) = f.entry.clone() else {
                continue;
            };
            let from: Vec<String> = frag
                .exits
                .iter()
                .filter(|(_, o)| *o != Out::Fail)
                .map(|(id, _)| id.clone())
                .collect();
            for id in from {
                self.edge(&id, &entry, Arrow::Thick, None);
            }
            if frag.entry.is_none() {
                frag.entry = f.entry;
            }
            frag.exits = f.exits;
        }
        frag
    }

    /// A command, the code it runs and its `$(…)`.
    fn command(&mut self, node: &Node) -> Frag {
        let Node::Command(cmd) = node else {
            return Frag::default();
        };
        let id = format!("s{}", cmd.id);
        let label = match self.steps.get(&cmd.id) {
            Some(s) if s.negated => format!("{} (success and failure swapped)", s.phrase),
            Some(s) => s.phrase.clone(),
            None => trunc(cmd.span.slice(&self.flow.source), 60),
        };
        let line = format!("{}{id}[\"{}\"]", self.indent(), esc(&label));
        self.declare(&id, line);
        if let Some(inner) = &cmd.inner {
            let f = self.node(inner);
            // The code `ssh` runs is on its host.
            let host = cmd
                .name()
                .filter(|n| crate::parse::base_name(n) == "ssh")
                .and_then(|_| crate::ops::remote::ssh_args(&cmd.argv[1..]))
                .map(|s| crate::ops::remote::note(&s));
            let label = if crate::views::runs_each(cmd) {
                "for each found file".to_string()
            } else if let Some(note) = host {
                format!("runs {note}")
            } else {
                "runs".to_string()
            };
            if let Some(entry) = &f.entry {
                self.edge(&id, entry, Arrow::Normal, Some(&label));
            }
        }
        for s in &cmd.substitutions {
            let f = self.node(s);
            let span = s.span();
            let text = self.flow.source.get(span.start..span.end).unwrap_or("");
            let label = if text.starts_with("<(") {
                "<(…)"
            } else if text.starts_with(">(") {
                ">(…)"
            } else {
                "$(…)"
            };
            for (from, o) in &f.exits {
                if *o != Out::Fail {
                    self.edge(from, &id, Arrow::Thick, Some(label));
                }
            }
        }
        Frag::single(id)
    }

    /// A loop: its condition and its body in one box.
    fn repeat(&mut self, node: &Node) -> Frag {
        let Node::Loop {
            kind,
            variable,
            items,
            condition,
            body,
            ..
        } = node
        else {
            return Frag::default();
        };
        let title = match (kind, variable, items) {
            (LoopKind::For, Some(v), Some(items)) => {
                let items: Vec<&str> = items.iter().map(|w| w.text.as_str()).collect();
                format!("for each {v} in {}", trunc(&items.join(" "), 60))
            }
            (LoopKind::For, ..) => "repeat".into(),
            (LoopKind::While, ..) => "repeat while".into(),
            (LoopKind::Until, ..) => "repeat until".into(),
        };
        self.block(&title, |b| {
            let c = condition.as_ref().map(|c| b.node(c));
            let body = b.node(body);
            let Some(c) = c else {
                return body;
            };
            let until = *kind == LoopKind::Until;
            b.connect(&c.exits, &body, |o| match (o, until) {
                (Out::Any | Out::Ok | Out::Skip, false) => Some("then"),
                (Out::Any | Out::Fail, true) => Some("if it fails"),
                _ => None,
            });
            Frag {
                entry: c.entry.or(body.entry),
                exits: body.exits,
            }
        })
    }

    /// `if` / `elif` / `else`.
    fn branches(&mut self, node: &Node) -> Frag {
        let Node::If {
            branches,
            else_body,
            ..
        } = node
        else {
            return Frag::default();
        };
        let mut entry = None;
        let mut exits = Vec::new();
        // Exits of the previous condition, waiting for the next `elif` / `else`.
        let mut pending: Vec<(String, Out)> = Vec::new();
        for br in branches {
            let c = self.node(&br.condition);
            let body = self.node(&br.body);
            self.connect(&pending, &c, |o| (o != Out::Ok).then_some("else"));
            self.connect(&c.exits, &body, |o| (o != Out::Fail).then_some("then"));
            if entry.is_none() {
                entry = c.entry.clone();
            }
            exits.extend(body.exits);
            pending = c.exits;
        }
        let e = else_body.as_ref().map(|e| self.node(e)).unwrap_or_default();
        if e.entry.is_some() {
            self.connect(&pending, &e, |o| (o != Out::Ok).then_some("else"));
            exits.extend(e.exits);
        } else {
            exits.extend(
                pending
                    .into_iter()
                    .filter(|(_, o)| *o != Out::Ok)
                    .map(|(id, _)| (id, Out::Skip)),
            );
        }
        Frag { entry, exits }
    }

    /// `case`: a decision with an arrow per arm.
    fn case(&mut self, node: &Node) -> Frag {
        let Node::Case { subject, arms, .. } = node else {
            return Frag::default();
        };
        self.decisions += 1;
        let id = format!("k{}", self.decisions);
        let label = format!("match `{}`", trunc(&subject.text, 40));
        let line = format!("{}{id}{{\"{}\"}}", self.indent(), esc(&label));
        self.declare(&id, line);
        let mut catch_all = false;
        let mut drawn = Vec::new();
        for (patterns, _, body) in views::case_entries(arms) {
            let end = arms
                .iter()
                .find(|a| a.body.as_ref().is_some_and(|b| std::ptr::eq(b, body)))
                .map_or(ArmEnd::Break, |a| a.end);
            let f = self.node(body);
            let all = patterns.iter().any(|p| p == "*");
            let label = if all {
                "otherwise".to_string()
            } else {
                format!("if {}", patterns.join(" or "))
            };
            let label = trunc(&label, 40);
            if let Some(entry) = &f.entry {
                self.edge(&id, entry, Arrow::Normal, Some(&label));
            }
            catch_all |= all;
            drawn.push(Arm {
                entry: f.entry,
                exits: f.exits,
                end,
                label: (!all).then_some(label),
            });
        }
        let mut exits = self.leave_arms(&drawn);
        if !catch_all {
            exits.push((id.clone(), Out::Skip));
        }
        Frag {
            entry: Some(id),
            exits,
        }
    }

    /// Connects the arms that go on with a later one (`;&`, `;;&`). Returns the exits that
    /// may leave the `case`.
    fn leave_arms(&mut self, arms: &[Arm]) -> Vec<(String, Out)> {
        // For each arm the next `*` below it: no arm goes on beyond that one.
        let mut otherwise = arms.len();
        let mut stops = vec![0; arms.len()];
        for (i, arm) in arms.iter().enumerate().rev() {
            stops[i] = otherwise;
            if arm.entry.is_some() && arm.label.is_none() {
                otherwise = i;
            }
        }
        let jumps: usize = arms
            .iter()
            .zip(&stops)
            .enumerate()
            .filter(|(_, (arm, _))| arm.end == ArmEnd::NextMatch)
            .map(|(i, (arm, stop))| arm.exits.len() * stop.saturating_sub(i + 2))
            .sum();
        let mut exits = Vec::new();
        for (i, arm) in arms.iter().enumerate() {
            // Where it goes on whatever the subject is, and where if that matches.
            let (always, matching) = match arm.end {
                ArmEnd::Break => (None, 0..0),
                ArmEnd::NextArm => (arms.get(i + 1), 0..0),
                ArmEnd::NextMatch if jumps > MAX_JUMPS => {
                    (arms.get(stops[i]), i + 1..stops[i].min(i + 2))
                }
                ArmEnd::NextMatch => (arms.get(stops[i]), i + 1..stops[i]),
            };
            for to in &arms[matching] {
                if let Some(entry) = &to.entry {
                    for (exit, _) in &arm.exits {
                        self.edge(exit, entry, Arrow::Normal, to.label.as_deref());
                    }
                }
            }
            if let Some(entry) = always.and_then(|a| a.entry.as_ref()) {
                for (exit, _) in &arm.exits {
                    self.edge(exit, entry, Arrow::Normal, None);
                }
            } else {
                exits.extend(arm.exits.iter().cloned());
            }
        }
        exits
    }

    /// A part shlens could not parse.
    fn unparsed(&mut self, node: &Node) -> Frag {
        let Node::Opaque { text, .. } = node else {
            return Frag::default();
        };
        let id = format!("u{}", self.opaque.len() + 1);
        let label = views::opaque_phrase(text);
        let line = format!("{}{id}[\"{}\"]", self.indent(), esc(&label));
        self.declare(&id, line);
        self.opaque.push(id.clone());
        Frag::single(id)
    }

    /// A subgraph around what `body` emits; from outside, the subgraph is one unit.
    fn block(&mut self, title: &str, body: impl FnOnce(&mut Self) -> Frag) -> Frag {
        self.blocks += 1;
        let id = format!("g{}", self.blocks);
        let start = self.lines.len();
        let header = format!("{}subgraph {id} [\"{}\"]", self.indent(), esc(title));
        self.declare(&id, header);
        self.depth += 1;
        let inner = body(self);
        self.depth -= 1;
        if self.lines.len() == start + 1 {
            // Nothing inside (unfinished input): no empty subgraph.
            self.lines.truncate(start);
            self.order.remove(&id);
            return inner;
        }
        let end = format!("{}end", self.indent());
        self.lines.push(end);
        Frag::single(id)
    }
}

/// Escapes text for a quoted Mermaid label: everything that could end the string, start
/// an entity, a Markdown string, an HTML tag, a line break or a directive becomes an entity
/// code.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("#quot;"),
            '#' => out.push_str("#35;"),
            '`' => out.push_str("#96;"),
            '<' => out.push_str("#lt;"),
            '>' => out.push_str("#gt;"),
            '&' => out.push_str("#amp;"),
            '|' => out.push_str("#124;"),
            // Mermaid.js turns a literal `\n` into a line break.
            '\\' => out.push_str("#92;"),
            // `%%{init: …}%%` anywhere in the text is a Mermaid directive.
            '%' => out.push_str("#37;"),
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => {}
            // `\u{202e}`: bidirectional controls would reorder the label.
            c if crate::render::acts_on_text(c) => {
                out.push_str(&format!("#92;u{{{:x}}}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out
}
