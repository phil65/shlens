//! Views derived from the flow tree: steps, graph, files, summary.

use std::collections::{BTreeSet, HashMap};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ir::{
    ArmEnd, Assignment, CaseArm, Category, Command, Flow, FunctionCall, LoopKind, Matching, Node,
    Operation, Redirect, RedirectKind, Span, Target, Wrapper,
};
use crate::ops::{self, trunc};

/// One command of the flow, flattened.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Step {
    /// The command id (unique, source order); 0 for unparsed parts.
    pub id: usize,
    /// The numbered step it belongs to (pipeline stages share it).
    pub group: usize,
    /// How this step is reached from the step before it in the same block.
    pub condition: Condition,
    /// Enclosing blocks, outermost first (loops, branches, subshells, …).
    pub blocks: Vec<Block>,
    /// The command name and arguments (after wrappers); empty for unparsed parts.
    pub argv: Vec<String>,
    /// Wrappers removed from the front (`xargs`, `timeout`, …).
    pub wrappers: Vec<Wrapper>,
    /// Environment variables set for this command (`NODE_ENV=production cmd`, `env FOO=1`,
    /// `sudo FOO=1`, `cross-env FOO=1`).
    pub env: Vec<Assignment>,
    /// Working directory, relative to where the command starts (`None`: unchanged).
    pub cwd: Option<String>,
    /// What it does; `None` for unknown commands and unparsed parts.
    pub op: Option<Operation>,
    /// The text to show: the operation's phrase, or "run `cmd`" for unknown commands.
    pub phrase: String,
    /// Compact form for one-line summaries.
    pub short: String,
    /// Embedded code (heredoc, `python -c`).
    pub embedded: Option<crate::ir::Embedded>,
    /// Present when this step calls (or may call) a function defined in the flow.
    pub function_call: Option<FunctionCall>,
    /// True for a part shlens could not parse.
    pub opaque: bool,
    /// `! cmd`: the exit status of this step (the last of its pipeline) is inverted.
    pub negated: bool,
    /// The source text of the step.
    pub text: String,
    pub span: Span,
}

impl Step {
    fn with_phrases(mut self) -> Self {
        self.phrase = self.make_phrase();
        self.short = self.make_short();
        self
    }

    fn make_phrase(&self) -> String {
        match &self.op {
            Some(op) => op.phrase.clone(),
            None if self.opaque => opaque_phrase(&self.text),
            None => {
                let mut phrase = ops::unknown_phrase(&self.argv_refs());
                phrase.push_str(&crate::environ::notes(
                    &self.argv,
                    &self.wrappers,
                    &self.env,
                ));
                ops::with_notes(phrase, &self.wrappers)
            }
        }
    }

    fn make_short(&self) -> String {
        match &self.op {
            Some(op) => op.short.clone(),
            None if self.opaque => "…".into(),
            None => match remote(self) {
                Some(w) => format!(
                    "{} {}",
                    ops::unknown_short(&self.argv_refs()),
                    w.note.as_deref().unwrap_or("")
                ),
                None => ops::unknown_short(&self.argv_refs()),
            },
        }
    }

    fn argv_refs(&self) -> Vec<&str> {
        self.argv.iter().map(String::as_str).collect()
    }
}

/// The `ssh` wrapper of a step that runs on another machine (in the flow `ssh host '…'`
/// runs there): its paths are not files of this machine.
pub(crate) fn remote(s: &Step) -> Option<&Wrapper> {
    s.wrappers.iter().find(|w| w.name == "ssh")
}

/// The machine a step's paths are on: "" for this one, ssh's options and destination
/// for another.
fn machine(s: &Step) -> String {
    remote(s).map_or(String::new(), |w| {
        w.args
            .iter()
            .map(|a| a.text.as_str())
            .collect::<Vec<_>>()
            .join("\0")
    })
}

/// The phrase of a part shlens could not parse.
pub(crate) fn opaque_phrase(text: &str) -> String {
    format!("(could not parse `{}`)", trunc(text, 40))
}

/// How a step is reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Condition {
    /// The first step of its block.
    #[schemars(title = "StartCondition")]
    Start,
    /// After the previous step, whatever its result (`;`, newline).
    #[schemars(title = "NextCondition")]
    Next,
    /// Only if the given steps (groups) succeeded (`&&`).
    #[schemars(title = "OnSuccessCondition")]
    OnSuccess { after: Vec<usize> },
    /// Only if the given steps (groups) failed (`||`).
    #[schemars(title = "OnFailureCondition")]
    OnFailure { after: Vec<usize> },
    /// Reads the output of the given step (by id) (`|`).
    #[schemars(title = "PipeCondition")]
    Pipe { from: usize },
}

/// A block enclosing steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Block {
    /// Body of a `for` / `while` / `until` loop.
    #[schemars(title = "LoopBlock")]
    Loop {
        loop_kind: LoopKind,
        variable: Option<String>,
        items: Option<Vec<String>>,
        span: Span,
    },
    /// The condition of a `while` / `until` loop.
    #[schemars(title = "LoopConditionBlock")]
    LoopCondition { loop_kind: LoopKind, span: Span },
    /// The condition of an `if` (branch 0) or `elif` (branch 1, 2, …).
    #[schemars(title = "IfConditionBlock")]
    IfCondition { branch: usize, span: Span },
    /// The body run when that condition succeeded.
    #[schemars(title = "IfBodyBlock")]
    IfBody { branch: usize, span: Span },
    #[schemars(title = "ElseBlock")]
    Else { span: Span },
    #[schemars(title = "CaseArmBlock")]
    CaseArm {
        subject: String,
        patterns: Vec<String>,
        /// How an arm above may lead here: `next_arm` when the one directly above goes on
        /// with this one (`;&`), `next_match` when one goes on testing patterns (`;;&`).
        #[serde(default, skip_serializing_if = "ArmEnd::is_break")]
        after: ArmEnd,
        span: Span,
    },
    #[schemars(title = "SubshellBlock")]
    Subshell { span: Span },
    #[schemars(title = "BackgroundBlock")]
    Background { span: Span },
    /// A function body (runs when called).
    #[schemars(title = "FunctionBlock")]
    Function { name: String, span: Span },
    /// `$(…)` / `<(…)` whose output the command `of` uses.
    #[schemars(title = "SubstitutionBlock")]
    Substitution { of: usize, span: Span },
    /// Code a command runs: `sh -c`, `bash <<EOF`, `find -exec`.
    #[schemars(title = "InnerBlock")]
    Inner {
        of: usize,
        /// "each found file" for `find -exec`.
        each: Option<String>,
        span: Span,
    },
}

impl Block {
    /// The source range of the statement the block belongs to (a loop's condition and
    /// body share it, as do the branches of an `if` and the arms of a `case`).
    pub fn span(&self) -> Span {
        match self {
            Block::Loop { span, .. }
            | Block::LoopCondition { span, .. }
            | Block::IfCondition { span, .. }
            | Block::IfBody { span, .. }
            | Block::Else { span }
            | Block::CaseArm { span, .. }
            | Block::Subshell { span }
            | Block::Background { span }
            | Block::Function { span, .. }
            | Block::Substitution { span, .. }
            | Block::Inner { span, .. } => *span,
        }
    }
}

// ------------------------------------------------------------------ steps

pub(crate) fn steps(flow: &Flow) -> Vec<Step> {
    let mut out = Vec::new();
    walk(
        &flow.root,
        &flow.source,
        Condition::Start,
        &mut Vec::new(),
        &mut out,
    );
    out
}

/// Appends the steps of `node`. It calls itself once per level of nesting, and in an
/// unoptimised build its frame holds the temporaries of every arm: each kind with more
/// than a call has its own function.
fn walk(node: &Node, src: &str, cond: Condition, blocks: &mut Vec<Block>, out: &mut Vec<Step>) {
    match node {
        Node::Seq { items, .. } => {
            let mut c = cond;
            for item in items {
                walk(item, src, c, blocks, out);
                c = Condition::Next;
            }
        }
        Node::And { .. } | Node::Or { .. } => chain_steps(node, src, cond, blocks, out),
        Node::Pipeline { .. } => pipeline_steps(node, src, cond, blocks, out),
        Node::Command(cmd) => command(cmd, src, cond, blocks, out),
        Node::Subshell { body, span } => {
            nested(
                body,
                src,
                cond,
                Block::Subshell { span: *span },
                blocks,
                out,
            );
        }
        Node::Background { body, span } => {
            nested(
                body,
                src,
                cond,
                Block::Background { span: *span },
                blocks,
                out,
            );
        }
        Node::Group { body, .. } => walk(body, src, cond, blocks, out),
        Node::FunctionDef { .. } => function_steps(node, src, cond, blocks, out),
        Node::Loop { .. } => loop_steps(node, src, cond, blocks, out),
        Node::If { .. } => if_steps(node, src, cond, blocks, out),
        Node::Case { .. } => case_steps(node, src, cond, blocks, out),
        Node::Opaque { text, span } => opaque_step(text, *span, cond, blocks, out),
    }
}

/// `a && b || c`. A chain is a left-nested tree: walked in a loop, a long one costs no
/// stack.
fn chain_steps(
    node: &Node,
    src: &str,
    cond: Condition,
    blocks: &mut Vec<Block>,
    out: &mut Vec<Step>,
) {
    let (first, links) = chain(node);
    walk(first, src, cond, blocks, out);
    for link in links.into_iter().rev() {
        let (right, cond) = match link {
            Node::And { left, right, .. } => {
                let after = last_groups(left);
                (right, Condition::OnSuccess { after })
            }
            Node::Or { left, right, .. } => {
                let after = fail_groups(left);
                (right, Condition::OnFailure { after })
            }
            _ => continue,
        };
        walk(right, src, cond, blocks, out);
    }
}

/// The stages of a pipeline, then the steps of their substitutions.
fn pipeline_steps(
    node: &Node,
    src: &str,
    cond: Condition,
    blocks: &mut Vec<Block>,
    out: &mut Vec<Step>,
) {
    let Node::Pipeline {
        stages, negated, ..
    } = node
    else {
        return;
    };
    let start = out.len();
    let depth = blocks.len();
    let mut c = cond;
    for stage in stages {
        walk(stage, src, c, blocks, out);
        c = Condition::Pipe {
            from: last_id(stage).unwrap_or(0),
        };
    }
    // Substitutions of the stages come after the whole pipeline, so the stages
    // stay together.
    let (mut main, subst): (Vec<Step>, Vec<Step>) = out
        .drain(start..)
        .partition(|s| !matches!(s.blocks.get(depth), Some(Block::Substitution { .. })));
    if *negated && let Some(last) = main.iter_mut().rev().find(|s| s.blocks.len() == depth) {
        last.negated = true;
    }
    out.append(&mut main);
    out.extend(subst);
}

fn function_steps(
    node: &Node,
    src: &str,
    cond: Condition,
    blocks: &mut Vec<Block>,
    out: &mut Vec<Step>,
) {
    let Node::FunctionDef { name, body, span } = node else {
        return;
    };
    let block = Block::Function {
        name: name.clone(),
        span: *span,
    };
    nested(body, src, cond, block, blocks, out);
}

/// The condition of a loop, then its body.
fn loop_steps(
    node: &Node,
    src: &str,
    cond: Condition,
    blocks: &mut Vec<Block>,
    out: &mut Vec<Step>,
) {
    let Node::Loop {
        kind,
        variable,
        items,
        condition,
        body,
        span,
        ..
    } = node
    else {
        return;
    };
    let mut c = cond;
    if let Some(cn) = condition {
        nested(
            cn,
            src,
            c,
            Block::LoopCondition {
                loop_kind: *kind,
                span: *span,
            },
            blocks,
            out,
        );
        c = Condition::Next;
    }
    let block = Block::Loop {
        loop_kind: *kind,
        variable: variable.clone(),
        items: items
            .as_ref()
            .map(|ws| ws.iter().map(|w| w.text.clone()).collect()),
        span: *span,
    };
    nested(body, src, c, block, blocks, out);
}

/// Condition and body of every branch, then the `else` part.
fn if_steps(node: &Node, src: &str, cond: Condition, blocks: &mut Vec<Block>, out: &mut Vec<Step>) {
    let Node::If {
        branches,
        else_body,
        span,
    } = node
    else {
        return;
    };
    let mut c = cond;
    for (i, b) in branches.iter().enumerate() {
        nested(
            &b.condition,
            src,
            c,
            Block::IfCondition {
                branch: i,
                span: *span,
            },
            blocks,
            out,
        );
        nested(
            &b.body,
            src,
            Condition::Start,
            Block::IfBody {
                branch: i,
                span: *span,
            },
            blocks,
            out,
        );
        c = Condition::Next;
    }
    if let Some(e) = else_body {
        nested(
            e,
            src,
            Condition::Start,
            Block::Else { span: *span },
            blocks,
            out,
        );
    }
}

/// The arms of a `case` that have a body.
fn case_steps(
    node: &Node,
    src: &str,
    cond: Condition,
    blocks: &mut Vec<Block>,
    out: &mut Vec<Step>,
) {
    let Node::Case {
        subject,
        arms,
        span,
    } = node
    else {
        return;
    };
    let mut c = cond;
    for (patterns, after, body) in case_entries(arms) {
        let block = Block::CaseArm {
            subject: subject.text.clone(),
            patterns,
            after,
            span: *span,
        };
        nested(body, src, c, block, blocks, out);
        c = Condition::Start;
    }
}

/// The arms with a body: when each runs (its patterns and those of the empty arms above
/// that go on with it, `a) ;& b) x;;`), and how an arm above may lead there.
pub(crate) fn case_entries(arms: &[CaseArm]) -> Vec<(Vec<String>, ArmEnd, &Node)> {
    let mut out = Vec::new();
    let mut patterns: Vec<String> = Vec::new();
    let mut after = ArmEnd::Break;
    let mut goes_on = false;
    for arm in arms {
        patterns.extend(arm.patterns.iter().cloned());
        if let Some(body) = &arm.body {
            out.push((std::mem::take(&mut patterns), after, body));
            goes_on |= arm.end == ArmEnd::NextMatch;
        } else if arm.end == ArmEnd::NextArm {
            continue;
        }
        patterns.clear();
        after = match arm.end {
            ArmEnd::NextArm => ArmEnd::NextArm,
            _ if goes_on => ArmEnd::NextMatch,
            _ => ArmEnd::Break,
        };
    }
    out
}

fn opaque_step(text: &str, span: Span, cond: Condition, blocks: &[Block], out: &mut Vec<Step>) {
    out.push(
        Step {
            id: 0,
            group: 0,
            condition: cond,
            blocks: blocks.to_vec(),
            argv: Vec::new(),
            wrappers: Vec::new(),
            env: Vec::new(),
            cwd: None,
            op: None,
            phrase: String::new(),
            short: String::new(),
            embedded: None,
            function_call: None,
            opaque: true,
            negated: false,
            text: text.to_string(),
            span,
        }
        .with_phrases(),
    );
}

fn nested(
    node: &Node,
    src: &str,
    cond: Condition,
    block: Block,
    blocks: &mut Vec<Block>,
    out: &mut Vec<Step>,
) {
    // The condition applies to the block's first step; inside, the block starts fresh.
    let first = out.len();
    blocks.push(block);
    walk(node, src, Condition::Start, blocks, out);
    blocks.pop();
    if let Some(s) = out.get_mut(first)
        && cond != Condition::Start
        && s.condition == Condition::Start
    {
        s.condition = cond;
    }
}

fn command(
    cmd: &Command,
    src: &str,
    cond: Condition,
    blocks: &mut Vec<Block>,
    out: &mut Vec<Step>,
) {
    let mut env = cmd.env.clone();
    for w in &cmd.wrappers {
        env.extend(crate::wrappers::env_assignments(&w.name, &w.args));
    }
    out.push(
        Step {
            id: cmd.id,
            group: cmd.group,
            condition: cond,
            blocks: blocks.clone(),
            argv: cmd.argv.iter().map(|w| w.text.clone()).collect(),
            wrappers: cmd.wrappers.clone(),
            env,
            cwd: cmd.cwd.clone(),
            op: cmd.op.clone(),
            phrase: String::new(),
            short: String::new(),
            embedded: cmd.embedded.clone(),
            function_call: cmd.function_call.clone(),
            opaque: false,
            negated: false,
            text: src
                .get(cmd.span.start..cmd.span.end)
                .unwrap_or("")
                .to_string(),
            span: cmd.span,
        }
        .with_phrases(),
    );
    if let Some(inner) = &cmd.inner {
        let each = runs_each(cmd).then(|| "each found file".to_string());
        nested(
            inner,
            src,
            Condition::Start,
            Block::Inner {
                of: cmd.id,
                each,
                span: cmd.span,
            },
            blocks,
            out,
        );
    }
    for s in &cmd.substitutions {
        nested(
            s,
            src,
            Condition::Start,
            Block::Substitution {
                of: cmd.id,
                span: s.span(),
            },
            blocks,
            out,
        );
    }
}

/// `find … -exec`, `fd -x`: the inner command runs once per found file (not the body of
/// a function named `find`).
pub(crate) fn runs_each(cmd: &Command) -> bool {
    if cmd.function_call.is_some() {
        return false;
    }
    let name = cmd.name().map(crate::parse::base_name);
    name == Some("find")
        && cmd.inner.is_some()
        && matches!(
            crate::ops::files::find_execs(&cmd.argv[1..]),
            crate::ops::files::FindExecs::Execs(_)
        )
        // `fd -x` / `-X`, when its commands are its inner flow.
        || matches!(name, Some("fd" | "fdfind"))
            && cmd.inner.is_some()
            && crate::ops::modern::fd_runs(&cmd.argv[1..]).is_some()
}

/// The groups whose result decides whether `&&` / `||` after `node` runs.
fn last_groups(node: &Node) -> Vec<usize> {
    match node {
        Node::Seq { items, .. } => items.last().map(last_groups).unwrap_or_default(),
        Node::And { right, .. } => last_groups(right),
        Node::Or { .. } => {
            // Either side can be the last to run; a run of `||` is read in a loop.
            let mut g = Vec::new();
            let mut link = node;
            while let Node::Or { left, right, .. } = link {
                g.extend(last_groups(right));
                link = left;
            }
            g.extend(last_groups(link));
            g.sort_unstable();
            g.dedup();
            g
        }
        Node::Pipeline { group, .. } => vec![*group],
        Node::Command(c) => vec![c.group],
        Node::Subshell { body, .. } | Node::Group { body, .. } | Node::Background { body, .. } => {
            last_groups(body)
        }
        Node::Loop { body, .. } => last_groups(body),
        Node::If {
            branches,
            else_body,
            ..
        } => {
            let mut g: Vec<usize> = branches.iter().flat_map(|b| last_groups(&b.body)).collect();
            if let Some(e) = else_body {
                g.extend(last_groups(e));
            }
            g
        }
        Node::Case { arms, .. } => arms
            .iter()
            .filter_map(|a| a.body.as_ref())
            .flat_map(last_groups)
            .collect(),
        Node::FunctionDef { .. } | Node::Opaque { .. } => Vec::new(),
    }
}

/// The groups whose failure makes the `||` after `node` run: in `a && b || c`,
/// either `a` or `b` failing runs `c`.
fn fail_groups(node: &Node) -> Vec<usize> {
    let mut g = match node {
        Node::And { .. } => {
            // Any command of a run of `&&` can be the one that fails.
            let mut g = Vec::new();
            let mut link = node;
            while let Node::And { left, right, .. } = link {
                g.extend(fail_groups(right));
                link = left;
            }
            g.extend(fail_groups(link));
            g
        }
        Node::Or { right, .. } => fail_groups(right),
        Node::Seq { items, .. } => items.last().map(fail_groups).unwrap_or_default(),
        Node::Subshell { body, .. } | Node::Group { body, .. } => fail_groups(body),
        n => last_groups(n),
    };
    g.sort_unstable();
    g.dedup();
    g
}

/// The first command of an `&&` / `||` chain and its links, outermost (last) first.
pub(crate) fn chain(node: &Node) -> (&Node, Vec<&Node>) {
    let mut links = Vec::new();
    let mut first = node;
    while let Node::And { left, .. } | Node::Or { left, .. } = first {
        links.push(first);
        first = left;
    }
    (first, links)
}

/// The id of the command whose output leaves `node` (for pipes).
fn last_id(node: &Node) -> Option<usize> {
    match node {
        Node::Command(c) => Some(c.id),
        Node::Pipeline { stages, .. } => stages.last().and_then(last_id),
        Node::Seq { items, .. } => items.last().and_then(last_id),
        Node::And { right, .. } | Node::Or { right, .. } => last_id(right),
        Node::Subshell { body, .. } | Node::Group { body, .. } | Node::Background { body, .. } => {
            last_id(body)
        }
        Node::Loop { body, .. } => last_id(body),
        Node::If {
            branches,
            else_body,
            ..
        } => else_body
            .as_ref()
            .and_then(|e| last_id(e))
            .or_else(|| branches.last().and_then(|b| last_id(&b.body))),
        Node::Case { arms, .. } => arms
            .iter()
            .rev()
            .find_map(|a| a.body.as_ref().and_then(last_id)),
        _ => None,
    }
}

// ------------------------------------------------------------------ files

/// Paths touched by the flow, resolved against each command's working directory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Files {
    pub read: Vec<String>,
    pub written: Vec<String>,
    /// Files and folders deleted as a whole (a folder with everything inside).
    pub deleted: Vec<String>,
    /// Entries deleted inside a folder that stays: `find DIR -name '*.png' -delete`,
    /// `find … -exec rm {} +`, `find … | xargs rm`, `rm DIR/*.log`.
    pub deleted_matching: Vec<Matching>,
}

/// A local path that a step may change. This is a candidate for before/after capture,
/// not an observed file change. The same target may appear for several steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct ChangeTarget {
    /// The id of the step that names this target.
    pub step_id: usize,
    /// A path or matching entries inside a folder. Dynamic targets need resolution at
    /// execution time; an unknown command may change paths not listed here.
    pub target: Target,
}

pub(crate) fn change_targets(steps: &[Step]) -> Vec<ChangeTarget> {
    let mut out = Vec::new();
    for step in steps
        .iter()
        .filter(|s| !in_function(s) && remote(s).is_none())
    {
        let Some(op) = &step.op else { continue };
        let first = out.len();
        let mut add = |target: &Target| {
            if matches!(target, Target::Path { .. } | Target::Matching(_))
                && !out[first..]
                    .iter()
                    .any(|entry: &ChangeTarget| entry.target == *target)
            {
                out.push(ChangeTarget {
                    step_id: step.id,
                    target: target.clone(),
                });
            }
        };
        // Moving a file changes its source as well as its destination. Including any
        // extra input is conservative: callers use these as candidates to snapshot.
        if op.category == Category::Move {
            op.inputs.iter().for_each(&mut add);
        }
        op.outputs.iter().for_each(&mut add);
    }
    out
}

pub(crate) fn files(flow: &Flow, steps: &[Step]) -> Files {
    let mut f = Files::default();
    let mut redirected = HashMap::new();
    redirected_files(&flow.root, &mut RedirectScope::default(), &mut redirected);
    // What each list holds already, as a set: a command can name thousands of files.
    let mut seen: [std::collections::HashSet<String>; 3] = Default::default();
    const READ: usize = 0;
    const WRITTEN: usize = 1;
    const DELETED: usize = 2;
    let mut push = |f: &mut Files, list: usize, p: &str| {
        if seen[list].insert(p.to_string()) {
            match list {
                READ => f.read.push(p.to_string()),
                WRITTEN => f.written.push(p.to_string()),
                _ => f.deleted.push(p.to_string()),
            }
        }
    };
    // Steps on another machine touch no files of this one.
    for s in steps
        .iter()
        .filter(|s| !in_function(s) && remote(s).is_none())
    {
        let Some(op) = &s.op else { continue };
        let paths = |ts: &[Target]| -> Vec<String> {
            ts.iter()
                .filter_map(|t| match t {
                    Target::Path { resolved, .. } => Some(resolved.clone()),
                    _ => None,
                })
                .collect()
        };
        let ins = paths(&op.inputs);
        let outs = paths(&op.outputs);
        // Files the wrappers open (`xargs -a list`, `flock lk`) are read and written, also
        // when the command deletes or moves what it names.
        let (wrapper_read, wrapper_written) = crate::wrappers::file_paths(&s.wrappers);
        let info = redirected.get(&s.id);
        match op.category {
            Category::Delete => {
                // What it reads besides (`rsync --delete SRC DST` reads SRC).
                ins.iter().for_each(|p| push(&mut f, READ, p));
                // Its outputs name what it deletes; the files its redirects and wrappers
                // write (`rm x > log`, `nohup rm x`) come last among them.
                let mut open = info.map(|i| i.writes.clone()).unwrap_or_default();
                open.extend(wrapper_written);
                if s.wrappers.iter().any(|w| w.name == "nohup")
                    && info.is_none_or(|i| !i.stdout_redirected)
                {
                    open.push("nohup.out".into());
                }
                let mut deleted = op.outputs.len();
                while let Some(Target::Path { path, .. }) = op.outputs[..deleted].last()
                    && let Some(i) = open.iter().position(|t| t == path)
                {
                    open.swap_remove(i);
                    deleted -= 1;
                }
                let (outs, written) =
                    (paths(&op.outputs[..deleted]), paths(&op.outputs[deleted..]));
                outs.iter().for_each(|p| push(&mut f, DELETED, p));
                written.iter().for_each(|p| push(&mut f, WRITTEN, p));
                for t in &op.outputs {
                    if let Target::Matching(m) = t
                        && !f.deleted_matching.contains(m)
                    {
                        f.deleted_matching.push(m.clone());
                    }
                }
            }
            Category::Move => {
                // The files the wrappers read come last among the inputs (`xargs -a list
                // mv list dst` moves the list it read: it is there twice).
                let mut open = wrapper_read;
                if s.wrappers
                    .iter()
                    .any(|w| w.name == "xargs" && crate::wrappers::xargs_input(&w.args).is_none())
                    && let Some(stdin) = info.and_then(|i| i.stdin_file.as_ref())
                {
                    open.push(stdin.clone());
                }
                open.extend(info.iter().flat_map(|i| i.reads.iter().cloned()));
                let mut moved = op.inputs.len();
                while let Some(Target::Path { path, .. }) = op.inputs[..moved].last()
                    && let Some(i) = open.iter().position(|t| t == path)
                {
                    open.swap_remove(i);
                    moved -= 1;
                }
                paths(&op.inputs[..moved])
                    .iter()
                    .for_each(|p| push(&mut f, DELETED, p));
                paths(&op.inputs[moved..])
                    .iter()
                    .for_each(|p| push(&mut f, READ, p));
                let moved_in: std::collections::HashSet<&String> = ins.iter().collect();
                outs.iter()
                    .filter(|p| !moved_in.contains(p))
                    .for_each(|p| push(&mut f, WRITTEN, p));
            }
            _ => {
                ins.iter().for_each(|p| push(&mut f, READ, p));
                outs.iter().for_each(|p| push(&mut f, WRITTEN, p));
                for t in &op.outputs {
                    if let Target::Matching(m) = t
                        && !f.deleted_matching.contains(m)
                    {
                        f.deleted_matching.push(m.clone());
                    }
                }
            }
        }
    }
    f
}

#[derive(Default, Clone)]
struct RedirectScope {
    writes: Vec<String>,
    /// `3< file`: read on another descriptor than stdin, by the next command.
    reads: Vec<String>,
    stdout_redirected: bool,
    stdin_file: Option<String>,
}

/// The files the redirects around each command open for writing, whether stdout is
/// redirected/piped (for `nohup.out`), and `< file` on stdin (for `xargs mv < list`),
/// by the command's id.
fn redirected_files(
    node: &Node,
    scope: &mut RedirectScope,
    out: &mut HashMap<usize, RedirectScope>,
) {
    let apply = |redirects: &[Redirect], s: &mut RedirectScope| {
        for r in redirects {
            let Some(t) = r.target.as_ref() else { continue };
            match r.kind {
                RedirectKind::Write | RedirectKind::Append | RedirectKind::WriteAll => {
                    s.writes.push(t.text.clone());
                    if r.fd.is_none_or(|fd| fd == 1) && t.text != "/dev/tty" {
                        s.stdout_redirected = true;
                    }
                }
                RedirectKind::Read if r.fd.is_some_and(|fd| fd > 2) => {
                    s.reads.push(t.text.clone());
                }
                RedirectKind::Read if r.fd.is_none_or(|fd| fd == 0) => {
                    if t.text.starts_with("<(") {
                        s.stdin_file = None;
                    } else {
                        s.stdin_file = Some(t.text.clone());
                    }
                }
                RedirectKind::Heredoc | RedirectKind::Herestring
                    if r.fd.is_none_or(|fd| fd == 0) =>
                {
                    s.stdin_file = None;
                }
                _ => {}
            }
        }
    };
    let outer = scope.writes.len();
    let prev_out = scope.stdout_redirected;
    let prev_in = scope.stdin_file.clone();
    match node {
        Node::Command(c) => {
            apply(&c.redirects, scope);
            if c.op
                .as_ref()
                .is_some_and(|o| matches!(o.category, Category::Delete | Category::Move))
            {
                out.insert(c.id, scope.clone());
            }
            scope.reads.clear();
            for sub in &c.substitutions {
                let mut sub_scope = RedirectScope {
                    stdout_redirected: true,
                    ..RedirectScope::default()
                };
                redirected_files(sub, &mut sub_scope, out);
            }
            if let Some(inner) = c.inner.as_deref() {
                redirected_files(inner, scope, out);
            }
        }
        Node::Pipeline { stages, .. } => {
            let last = stages.len().saturating_sub(1);
            for (i, stage) in stages.iter().enumerate() {
                let mut stage_scope = RedirectScope {
                    writes: scope.writes.clone(),
                    reads: std::mem::take(&mut scope.reads),
                    stdout_redirected: i < last || scope.stdout_redirected,
                    stdin_file: if i == 0 {
                        scope.stdin_file.clone()
                    } else {
                        None
                    },
                };
                redirected_files(stage, &mut stage_scope, out);
            }
        }
        Node::Group { redirects, .. } | Node::Loop { redirects, .. } => {
            apply(redirects, scope);
            for child in node.children() {
                redirected_files(child, scope, out);
            }
        }
        Node::And { .. } | Node::Or { .. } => {
            let mut link = node;
            while let Node::And { left, right, .. } | Node::Or { left, right, .. } = link {
                redirected_files(right, scope, out);
                link = left;
            }
            redirected_files(link, scope, out);
        }
        Node::FunctionDef { body, .. } => {
            redirected_files(body, &mut RedirectScope::default(), out);
        }
        _ => {
            for child in node.children() {
                redirected_files(child, scope, out);
            }
        }
    }
    scope.writes.truncate(outer);
    scope.stdout_redirected = prev_out;
    scope.stdin_file = prev_in;
}

fn in_function(s: &Step) -> bool {
    s.blocks.iter().any(|b| matches!(b, Block::Function { .. }))
}

// ------------------------------------------------------------------ graph

/// Data flow between steps.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct GraphNode {
    /// The step id.
    pub id: usize,
    pub group: usize,
    pub category: Option<Category>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub kind: EdgeKind,
    /// The file for `file` edges.
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum EdgeKind {
    /// stdout → stdin (`|`).
    Pipe,
    /// One step writes a file a later step reads.
    File,
    /// The output of `$(…)` becomes part of a command.
    Substitution,
    /// `find -exec`: runs once for each result.
    Each,
}

pub(crate) fn graph(steps: &[Step]) -> Graph {
    let mut g = Graph::default();
    // A file by the machine it is on and its path.
    let mut writers: HashMap<(String, String), usize> = HashMap::new();
    for s in steps.iter().filter(|s| !s.opaque) {
        let machine = machine(s);
        g.nodes.push(GraphNode {
            id: s.id,
            group: s.group,
            category: s.op.as_ref().map(|o| o.category),
            label: s.phrase.clone(),
        });
        if let Condition::Pipe { from } = s.condition {
            g.edges.push(Edge {
                from,
                to: s.id,
                kind: EdgeKind::Pipe,
                label: None,
            });
        }
        // Inputs written by an earlier step.
        if let Some(op) = &s.op {
            let mut seen = BTreeSet::new();
            for t in &op.inputs {
                if let Target::Path { resolved, .. } = t
                    && let Some(&from) = writers.get(&(machine.clone(), resolved.clone()))
                    && from != s.id
                    && seen.insert(resolved.clone())
                {
                    g.edges.push(Edge {
                        from,
                        to: s.id,
                        kind: EdgeKind::File,
                        label: Some(resolved.clone()),
                    });
                }
            }
            for t in &op.outputs {
                if let Target::Path { resolved, .. } = t
                    && op.category != Category::Delete
                {
                    writers.insert((machine.clone(), resolved.clone()), s.id);
                }
            }
        }
    }
    // Substitutions and inner code: the last step of the block feeds the command.
    for (i, s) in steps.iter().enumerate() {
        let Some(block) = s.blocks.last() else {
            continue;
        };
        let next_in_block = steps.get(i + 1).is_some_and(|n| {
            n.blocks.len() >= s.blocks.len() && n.blocks[..s.blocks.len()] == s.blocks[..]
        });
        match block {
            Block::Substitution { of, .. } if !next_in_block => g.edges.push(Edge {
                from: s.id,
                to: *of,
                kind: EdgeKind::Substitution,
                label: None,
            }),
            Block::Inner {
                of, each: Some(_), ..
            } if s.condition == Condition::Start => g.edges.push(Edge {
                from: *of,
                to: s.id,
                kind: EdgeKind::Each,
                label: None,
            }),
            _ => {}
        }
    }
    g
}

// ------------------------------------------------------------------ summary

pub(crate) fn summary(steps: &[Step]) -> String {
    crate::render::visible(&summary_text(steps)).into_owned()
}

fn summary_text(steps: &[Step]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let only_navigation = steps.iter().all(|s| {
        s.op.as_ref()
            .is_some_and(|o| o.category == Category::Navigate)
    });
    // Steps the summary has a part for (before leaving out the ssh steps).
    let shown = |s: &Step| {
        !in_function(s)
            && (only_navigation
                || !s
                    .op
                    .as_ref()
                    .is_some_and(|o| o.category == Category::Navigate))
            && !s
                .blocks
                .iter()
                .any(|b| matches!(b, Block::Substitution { .. }))
            && !s.short.is_empty()
    };
    // A step that runs code on another machine, when the steps there that are shown
    // say what (and where) it is, and it does nothing else (no forwarding, background,
    // local file or wrapper: its phrase is "run on `host`:" alone). Likewise the call of
    // a function of the flow ("call the function `f`:"), whose steps follow.
    let hops: BTreeSet<usize> = steps
        .iter()
        .filter(|s| shown(s))
        .flat_map(|s| {
            s.blocks.iter().filter_map(|b| match b {
                Block::Inner { of, .. } => Some(*of),
                _ => None,
            })
        })
        .collect();
    for s in steps.iter().filter(|s| shown(s)) {
        let hop = s
            .argv
            .first()
            .is_some_and(|a| crate::parse::base_name(a) == "ssh")
            || s.phrase.starts_with("call the function ");
        if hops.contains(&s.id) && hop && s.phrase.ends_with(':') && !s.phrase.contains(", ") {
            continue;
        }
        let short = s.short.clone();
        if short.is_empty() || parts.last() == Some(&short) {
            continue;
        }
        parts.push(short);
    }
    const MAX: usize = 5;
    if parts.len() > MAX {
        let more = parts.len() - MAX;
        parts.truncate(MAX);
        parts.push(format!("{more} more"));
    }
    parts.join(", ")
}
