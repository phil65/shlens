//! tree-sitter-bash syntax tree → flow IR.
//!
//! Lowering builds the structure, follows the working directory, unwraps wrappers
//! (`xargs`, `timeout`, `env`, …) and parses nested shell code (`sh -c`, `bash <<EOF`,
//! `find -exec`). Operations are added afterwards by [`crate::annotate`], once every
//! command has all its redirects.

use tree_sitter::Node as TsNode;

use crate::ir::{
    Assignment, CaseArm, Command, Embedded, IfBranch, LoopKind, Node, Redirect, RedirectKind, Span,
    Word, Wrapper,
};
use crate::path;

/// Counters shared by nested parses (ids and groups stay unique per flow).
#[derive(Debug, Default)]
pub(crate) struct Counters {
    pub next_id: usize,
    pub next_group: usize,
    /// A nested parse (`sh -c`, heredoc line) had syntax errors.
    pub error: bool,
}

pub(crate) struct Lower<'a, 'c> {
    src: &'a str,
    /// Added to every byte position (nested code inside a word or heredoc).
    offset: usize,
    /// When nested code doesn't map 1:1 onto the outer source (escapes), every span
    /// becomes the span of the outer word.
    fixed_span: Option<Span>,
    counters: &'c mut Counters,
    cwd: Option<String>,
    dir_stack: Vec<Option<String>>,
    /// The directory before the last `cd` (for `cd -`).
    oldpwd: Option<Option<String>>,
    depth: usize,
}

/// How deep the flow tree may get, in levels of its JSON; what lies deeper stays
/// unparsed. A link of an `&&` / `||` chain is one level (a chain is a left-nested tree),
/// a statement [`STATEMENT`], and what puts more between a statement and the ones inside
/// it adds that (`Lower::deeper`). Keeps the JSON readable for parsers with a depth limit
/// (the strictest, serde_json, stops at 128 levels; a few lie around and below the tree)
/// and bounds the recursion of everything that walks the tree, also on a small stack: a
/// link costs none, so at most `MAX_DEPTH / STATEMENT` statements are ever nested.
const MAX_DEPTH: usize = 112;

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

pub(crate) fn parse_tree(src: &str) -> Option<tree_sitter::Tree> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_bash::LANGUAGE.into())
        .expect("tree-sitter-bash grammar is compatible");
    parser.parse(src, None)
}

impl<'a, 'c> Lower<'a, 'c> {
    pub(crate) fn new(src: &'a str, counters: &'c mut Counters, cwd: Option<String>) -> Self {
        Self {
            src,
            offset: 0,
            fixed_span: None,
            counters,
            cwd,
            dir_stack: Vec::new(),
            oldpwd: None,
            depth: 0,
        }
    }

    /// Lowers a whole program (the root of a tree).
    pub(crate) fn program(&mut self, root: TsNode) -> Node {
        self.statements(root, &[])
    }

    fn span(&self, n: TsNode) -> Span {
        if let Some(s) = self.fixed_span {
            return s;
        }
        Span {
            start: n.start_byte() + self.offset,
            end: n.end_byte() + self.offset,
        }
    }

    fn text(&self, n: TsNode) -> &'a str {
        &self.src[n.byte_range()]
    }

    /// The source between two positions; empty when they don't form a range.
    fn between(&self, start: usize, end: usize) -> &'a str {
        self.src.get(start..end).unwrap_or("")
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
        for child in children {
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
            if let Some(n) = self.statement(*child) {
                items.push(n);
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
        self.deeper(STATEMENT, |s| s.statement_inner(n))
    }

    /// Lowers what lies `levels` deeper in the tree than the statement around it.
    fn deeper<T>(&mut self, levels: usize, lower: impl FnOnce(&mut Self) -> T) -> T {
        self.depth += levels;
        let out = lower(self);
        self.depth -= levels;
        out
    }

    fn statement_inner(&mut self, n: TsNode) -> Option<Node> {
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
            "subshell" => {
                let saved = self.cwd.clone();
                let body = self.statements(n, &["(", ")"]);
                self.cwd = saved;
                Node::Subshell {
                    body: Box::new(body),
                    span,
                }
            }
            "compound_statement" => Node::Group {
                body: Box::new(self.statements(n, &["{", "}"])),
                redirects: Vec::new(),
                span,
            },
            "do_group" => self.statements(n, &["do", "done"]),
            "for_statement" => self.for_loop(n),
            "c_style_for_statement" => {
                let body = n
                    .child_by_field_name("body")
                    .map(|b| self.body(b))
                    .unwrap_or_else(|| empty(span));
                Node::Loop {
                    kind: LoopKind::For,
                    variable: None,
                    items: None,
                    condition: None,
                    body: Box::new(body),
                    redirects: Vec::new(),
                    span,
                }
            }
            "while_statement" => self.while_loop(n),
            "if_statement" => self.if_statement(n),
            "case_statement" => self.case_statement(n),
            "function_definition" => {
                let name = n
                    .child_by_field_name("name")
                    .map(|w| self.text(w).to_string())
                    .unwrap_or_default();
                let saved = self.cwd.clone();
                let body = n
                    .child_by_field_name("body")
                    .map(|b| self.body(b))
                    .unwrap_or_else(|| empty(span));
                self.cwd = saved;
                Node::FunctionDef {
                    name,
                    body: Box::new(body),
                    span,
                }
            }
            "variable_assignment" | "variable_assignments" => self.assignment_command(n),
            "declaration_command" | "unset_command" => self.declaration(n),
            "test_command" => self.test_command(n, None),
            "ERROR" => self.error(n),
            k if k.ends_with("_statement") || k == "program" => self.statements(n, &[]),
            _ => self.opaque(n),
        })
    }

    fn body(&mut self, n: TsNode) -> Node {
        match n.kind() {
            "do_group" | "compound_statement" => self.statements(n, &["do", "done", "{", "}"]),
            _ => self.statement(n).unwrap_or_else(|| empty(self.span(n))),
        }
    }

    fn opaque(&self, n: TsNode) -> Node {
        Node::Opaque {
            text: self.text(n).to_string(),
            span: self.span(n),
        }
    }

    /// A part beyond [`MAX_DEPTH`]: kept as text, and the flow is not complete.
    fn too_deep(&mut self, n: TsNode) -> Node {
        self.counters.error = true;
        self.opaque(n)
    }

    /// Unparsable input: keep the statements tree-sitter recovered inside the error.
    fn error(&mut self, n: TsNode) -> Node {
        let kids = named_children(n);
        if kids.iter().any(|k| is_statement(k.kind())) {
            let mut items = Vec::new();
            for k in kids {
                if is_statement(k.kind()) {
                    if let Some(s) = self.statement(k) {
                        items.push(s);
                    }
                } else if k.kind() != "comment" {
                    items.push(self.opaque(k));
                }
            }
            return Node::Seq {
                items,
                span: self.span(n),
            };
        }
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
        let room = (MAX_DEPTH + 1).saturating_sub(self.depth + STATEMENT);
        let over = spine.len().saturating_sub(room);
        if over > 0 {
            let keep = spine.len() - over;
            result = Some(self.too_deep(spine[keep]));
            spine.truncate(keep);
        }
        let saved = self.depth;
        for (above, level) in spine.iter().enumerate().rev() {
            // The statements of a level are as deep as there are levels above it.
            self.depth = saved + above;
            // The level below (lowered already, or cut off) is this level's first child.
            result = self.list_level(*level, result, left_list(*level));
        }
        self.depth = saved;
        result.unwrap_or_else(|| empty(self.span(n)))
    }

    /// One level of a list: `left` (the level below, already lowered, whose node is
    /// `below`) joined with this level's own statements.
    fn list_level(&mut self, n: TsNode, left: Option<Node>, below: Option<TsNode>) -> Option<Node> {
        // Operators are anonymous children.
        let mut result = left;
        let mut op: Option<&str> = None;
        let mut c = n.walk();
        for child in n.children(&mut c) {
            if below.is_some_and(|b| b.id() == child.id()) {
                continue;
            }
            match child.kind() {
                "&&" | "||" | ";" | "\n" => op = Some(child.kind()),
                "&" => {
                    if let Some(prev) = result.take() {
                        let span = prev.span();
                        result = Some(Node::Background {
                            body: Box::new(prev),
                            span,
                        });
                    }
                }
                _ if child.is_named() && child.kind() != "comment" => {
                    let Some(node) = self.statement(child) else {
                        continue;
                    };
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
        let mut c = n.walk();
        for child in n.children(&mut c) {
            match child.kind() {
                "!" => negated = true,
                _ if child.is_named() && child.kind() != "comment" => {
                    // Every stage runs in its own subshell: `cd` doesn't leak.
                    let saved = self.cwd.clone();
                    let stage = self.deeper(STAGE, |s| s.stage(child, group));
                    // A list here is a tree-sitter quirk fixed below: most of its commands
                    // are not part of the pipeline, their `cd` does count.
                    let list = stage.as_ref().is_some_and(is_list);
                    if let Some(s) = stage {
                        stages.push(s);
                    }
                    if !list {
                        self.cwd = saved;
                    }
                }
                _ => {}
            }
        }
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
        match n.kind() {
            "command" => Some(self.command(n, Some(group), Vec::new(), Vec::new())),
            "redirected_statement"
                if n.child_by_field_name("body")
                    .is_none_or(|b| b.kind() == "command") =>
            {
                Some(self.redirected_in(n, Some(group)))
            }
            _ => self.statement(n),
        }
    }

    fn redirected(&mut self, n: TsNode) -> Node {
        self.redirected_in(n, None)
    }

    /// A statement with trailing redirects; `group` when it is a pipeline stage.
    fn redirected_in(&mut self, n: TsNode, group: Option<usize>) -> Node {
        let (redirects, subst) = self.redirects_of(n);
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
        } else {
            let Some(mut node) = self.statement(body) else {
                return self.opaque(n);
            };
            let substitutions = self.lower_substitutions(subst);
            attach_redirects(&mut node, redirects);
            // The redirects (a heredoc among them) arrived after the command was built.
            if let Some(Node::Command(cmd)) = rightmost_command_mut(&mut node) {
                cmd.substitutions.extend(substitutions);
                if cmd.inner.is_none() && cmd.embedded.is_none() {
                    self.specials(cmd);
                }
            }
            node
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
        let Some(tree) = parse_tree(&code) else {
            return node;
        };
        if tree.root_node().has_error() {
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
            start: from,
            end: from,
        };
        let Node::Command(mut cmd) = std::mem::replace(leaf, empty(placeholder_span)) else {
            unreachable!("rightmost_command_mut returns commands");
        };
        // `:` stands on the byte before `rest`; spans starting there are fixed below.
        let (offset, fixed_span) = match self.fixed_span {
            Some(s) => (0, Some(s)),
            None => (self.offset + from - 1, None),
        };
        let mut lower = Lower {
            src: &code,
            offset,
            fixed_span,
            counters: &mut *self.counters,
            cwd: self.cwd.clone(),
            dir_stack: self.dir_stack.clone(),
            oldpwd: self.oldpwd.clone(),
            depth: self.depth + 1,
        };
        let mut rest_node = lower.program(tree.root_node());
        let (cwd, dir_stack, oldpwd) = (lower.cwd, lower.dir_stack, lower.oldpwd);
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

    /// Trailing redirects and the `$(…)` / `<(…)` inside them.
    fn redirects_of<'t>(&mut self, n: TsNode<'t>) -> (Vec<Redirect>, Vec<TsNode<'t>>) {
        let mut out = Vec::new();
        let mut subst = Vec::new();
        let mut c = n.walk();
        for child in n.children_by_field_name("redirect", &mut c) {
            if let Some(r) = self.redirect(child) {
                out.push(r);
            }
            if child.kind() == "heredoc_redirect" {
                // The rest of the heredoc line is parsed again by `heredoc_line`.
                for body in named_children(child)
                    .into_iter()
                    .filter(|k| k.kind() == "heredoc_body")
                {
                    collect_substitutions(body, &mut subst);
                }
            } else {
                collect_substitutions(child, &mut subst);
            }
        }
        (out, subst)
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
                Some(values.into_iter().map(|v| self.word(v)).collect())
            } else {
                Some(vec![Word {
                    text: "\"$@\"".into(),
                    dynamic: true,
                    glob: false,
                    span,
                }])
            }
        };
        let body = n
            .child_by_field_name("body")
            .map(|b| self.body(b))
            .unwrap_or_else(|| empty(span));
        Node::Loop {
            kind: LoopKind::For,
            variable,
            items,
            condition: None,
            body: Box::new(body),
            redirects: Vec::new(),
            span,
        }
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
        let condition = self.statement_list(&cond_nodes, &[], span);
        let body = n
            .child_by_field_name("body")
            .map(|b| self.body(b))
            .unwrap_or_else(|| empty(span));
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
        // Only one branch runs: each starts from the directory before the `if`.
        let saved = self.cwd.clone();
        self.depth += BRANCH;
        branches.push(IfBranch {
            condition: self.statement_list(&cond, &[], span),
            body: self.statement_list(&body, &[], span),
        });
        for clause in rest {
            let kids = all_children(clause);
            match clause.kind() {
                "elif_clause" => {
                    self.cwd = saved.clone();
                    let (c, b, _) = split_if(&kids);
                    branches.push(IfBranch {
                        condition: self.statement_list(&c, &[], span),
                        body: self.statement_list(&b, &[], span),
                    });
                }
                "else_clause" => {
                    self.cwd = saved.clone();
                    else_body = Some(Box::new(self.statement_list(
                        &kids,
                        &["else"],
                        self.span(clause),
                    )));
                }
                _ => {}
            }
        }
        self.depth -= BRANCH;
        // Which branch ran is unknown: continue from the directory before the `if`.
        self.cwd = saved;
        Node::If {
            branches,
            else_body,
            span,
        }
    }

    fn case_statement(&mut self, n: TsNode) -> Node {
        let span = self.span(n);
        let subject = n
            .child_by_field_name("value")
            .map_or_else(|| self.word_from_text("", span), |v| self.word(v));
        let mut arms = Vec::new();
        let saved = self.cwd.clone();
        self.depth += BRANCH;
        for item in named_children(n) {
            self.cwd = saved.clone();
            if item.kind() != "case_item" {
                continue;
            }
            let mut patterns = Vec::new();
            let mut body_nodes = Vec::new();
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
                if field != Some("termination") && k.kind() != ";;" {
                    body_nodes.push(k);
                }
            }
            let body = if body_nodes.iter().any(|k| k.is_named()) {
                Some(self.statement_list(&body_nodes, &[], self.span(item)))
            } else {
                None
            };
            arms.push(CaseArm { patterns, body });
        }
        self.depth -= BRANCH;
        self.cwd = saved;
        Node::Case {
            subject,
            arms,
            span,
        }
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
        let mut env = Vec::new();
        let mut argv = Vec::new();
        let mut redirects = Vec::new();
        let mut subst_nodes = Vec::new();
        let mut c = n.walk();
        for child in n.children(&mut c) {
            match child.kind() {
                "variable_assignment" => {
                    env.push(self.assignment(child));
                    collect_substitutions(child, &mut subst_nodes);
                }
                "command_name" => {
                    let w = child.named_child(0).unwrap_or(child);
                    argv.push(self.word(w));
                    collect_substitutions(child, &mut subst_nodes);
                }
                k if k.ends_with("redirect") => {
                    if let Some(r) = self.redirect(child) {
                        redirects.push(r);
                    }
                    collect_substitutions(child, &mut subst_nodes);
                }
                "comment" => {}
                _ if child.is_named() => {
                    argv.push(self.word(child));
                    collect_substitutions(child, &mut subst_nodes);
                }
                _ => {}
            }
        }
        redirects.extend(extra_redirects);
        subst_nodes.extend(extra_subst);
        let group = group.unwrap_or_else(|| self.next_group());
        self.make_command(argv, env, redirects, subst_nodes, Some(group), span)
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
        let id = self.next_id();
        let group = group.unwrap_or_else(|| self.next_group());
        let substitutions = self.lower_substitutions(subst_nodes);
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
            cwd: self.cwd.clone(),
            op: None,
            span,
        };
        unwrap_wrappers(&mut cmd);
        self.specials(&mut cmd);
        self.track_cwd(&cmd);
        Node::Command(Box::new(cmd))
    }

    /// `$(…)` / `<(…)` as nested flows (they run in a subshell: `cd` doesn't leak).
    fn lower_substitutions(&mut self, nodes: Vec<TsNode>) -> Vec<Node> {
        let saved = self.cwd.clone();
        nodes
            .into_iter()
            .map(|s| {
                let body = self.deeper(SUBSTITUTION, |l| {
                    l.statements(s, &["$(", ")", "`", "<(", ">("])
                });
                self.cwd = saved.clone();
                // Keep the span of the whole `$(…)`.
                Node::Seq {
                    items: vec![body],
                    span: self.span(s),
                }
            })
            .collect()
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
        let mut subst = Vec::new();
        let assigns = if n.kind() == "variable_assignment" {
            vec![n]
        } else {
            named_children(n)
        };
        for a in assigns {
            if a.kind() == "variable_assignment" {
                env.push(self.assignment(a));
                collect_substitutions(a, &mut subst);
            }
        }
        self.make_command(Vec::new(), env, Vec::new(), subst, None, self.span(n))
    }

    /// `export A=1`, `local x`, `unset y`.
    fn declaration(&mut self, n: TsNode) -> Node {
        let mut argv = Vec::new();
        let mut env = Vec::new();
        let mut subst = Vec::new();
        let mut c = n.walk();
        for child in n.children(&mut c) {
            match child.kind() {
                "variable_assignment" => {
                    env.push(self.assignment(child));
                    collect_substitutions(child, &mut subst);
                }
                "variable_name"
                | "word"
                | "simple_expansion"
                | "command_substitution"
                | "string"
                | "concatenation" => {
                    collect_substitutions(child, &mut subst);
                    if argv.is_empty() {
                        argv.push(self.word_from_text("", self.span(child)));
                    }
                    let w = self.word(child);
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
                _ => {}
            }
        }
        if let Some(first) = argv.first_mut()
            && first.text.is_empty()
        {
            first.text = self
                .text(n)
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
        }
        self.make_command(argv, env, Vec::new(), subst, None, self.span(n))
    }

    /// `[ … ]` / `[[ … ]]` as a `test` command with the expression's words as argv.
    fn test_command(&mut self, n: TsNode, group: Option<usize>) -> Node {
        let span = self.span(n);
        let bracket = n.child(0).map(|c| self.text(c)).unwrap_or("[");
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
                    collect_substitutions(k, &mut subst);
                    argv.push(self.word(k));
                }
            }
        }
        self.make_command(argv, Vec::new(), Vec::new(), subst, group, span)
    }

    // ---------------------------------------------------------------- words

    pub(crate) fn word(&self, n: TsNode) -> Word {
        let span = self.span(n);
        let (text, dynamic, glob) = self.word_parts(n);
        Word {
            text,
            dynamic,
            glob,
            span,
        }
    }

    fn word_from_text(&self, text: &str, span: Span) -> Word {
        Word {
            text: text.to_string(),
            dynamic: false,
            glob: false,
            span,
        }
    }

    fn word_parts(&self, n: TsNode) -> (String, bool, bool) {
        let raw = self.text(n);
        match n.kind() {
            "word" | "number" | "test_operator" | "extglob_pattern" | "variable_name" => {
                let glob = has_unescaped_glob(raw);
                (unescape(raw), false, glob)
            }
            "raw_string" => (strip(raw, "'", "'").to_string(), false, false),
            "ansi_c_string" => (strip(raw, "$'", "'").to_string(), false, false),
            "string" | "translated_string" => {
                let mut text = String::new();
                let mut dynamic = false;
                // Line breaks (and the blanks after them) lie between the children, not
                // in them: what no child covers is part of the string too.
                let mut pos = n.start_byte();
                let mut c = n.walk();
                for child in n.children(&mut c) {
                    text.push_str(&unescape_dq(self.between(pos, child.start_byte())));
                    pos = child.end_byte();
                    match child.kind() {
                        "\"" | "$\"" => {}
                        "string_content" => text.push_str(&unescape_dq(self.text(child))),
                        _ if child.is_named() => {
                            dynamic = true;
                            text.push_str(self.text(child));
                        }
                        _ => text.push_str(self.text(child)),
                    }
                }
                // An unfinished string has no closing quote.
                text.push_str(&unescape_dq(self.between(pos, n.end_byte())));
                (text, dynamic, false)
            }
            "concatenation" => {
                let mut text = String::new();
                let (mut dynamic, mut glob) = (false, false);
                let mut c = n.walk();
                for child in n.children(&mut c) {
                    let (t, d, g) = self.word_parts(child);
                    text.push_str(&t);
                    dynamic |= d;
                    glob |= g;
                }
                (text, dynamic, glob)
            }
            "simple_expansion"
            | "expansion"
            | "command_substitution"
            | "process_substitution"
            | "arithmetic_expansion"
            | "brace_expression" => (raw.to_string(), true, false),
            _ if n.child_count() == 0 => (raw.to_string(), false, has_unescaped_glob(raw)),
            _ => (raw.to_string(), true, false),
        }
    }

    fn redirect(&self, n: TsNode) -> Option<Redirect> {
        let span = self.span(n);
        match n.kind() {
            "file_redirect" => {
                let fd = n
                    .child_by_field_name("descriptor")
                    .and_then(|d| self.text(d).parse().ok());
                let op = all_children(n)
                    .into_iter()
                    .find(|k| !k.is_named())
                    .map(|k| self.text(k))
                    .unwrap_or(">");
                let kind = match op {
                    "<" | "<>" => RedirectKind::Read,
                    ">>" => RedirectKind::Append,
                    "&>" | "&>>" => RedirectKind::WriteAll,
                    ">&" | "<&" | ">&-" | "<&-" => RedirectKind::Dup,
                    _ => RedirectKind::Write,
                };
                let target = n.child_by_field_name("destination").map(|d| self.word(d));
                // `> &2` style or `>&file`: `>&` with a non-number target writes a file.
                let kind = match (&kind, &target) {
                    (RedirectKind::Dup, Some(t))
                        if !t.text.chars().all(|c| c.is_ascii_digit() || c == '-') =>
                    {
                        RedirectKind::WriteAll
                    }
                    _ => kind,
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
                    fd: None,
                    kind: RedirectKind::Heredoc,
                    target,
                    span,
                })
            }
            "herestring_redirect" => {
                let target = named_children(n).into_iter().next().map(|w| self.word(w));
                Some(Redirect {
                    fd: None,
                    kind: RedirectKind::Herestring,
                    target,
                    span,
                })
            }
            _ => None,
        }
    }

    // ---------------------------------------------------------------- specials

    /// Nested shell code and embedded code in other languages.
    fn specials(&mut self, cmd: &mut Command) {
        let Some(name) = cmd.argv.first().map(|w| base_name(&w.text).to_string()) else {
            return;
        };
        let heredoc = cmd
            .redirects
            .iter()
            .find(|r| matches!(r.kind, RedirectKind::Heredoc | RedirectKind::Herestring))
            .and_then(|r| r.target.clone());
        match name.as_str() {
            "sh" | "bash" | "zsh" | "dash" => {
                let args = shell_args(&cmd.argv[1..]);
                // `bash <<EOF … EOF` or `bash -s <<EOF`: the heredoc is the script.
                let code = match (args.code, args.script) {
                    (Some(c), _) => Some(c.clone()),
                    (None, None) => heredoc.clone(),
                    (None, Some(_)) => None,
                };
                if let Some(code) = code
                    && !code.dynamic
                {
                    cmd.inner = Some(Box::new(self.nested(&code, run_cwd(cmd))));
                }
            }
            "python" | "python3" | "node" | "js-exec" | "deno" | "bun" | "ruby" | "perl" => {
                let lang = match name.as_str() {
                    "python" | "python3" => "python",
                    "ruby" => "ruby",
                    "perl" => "perl",
                    _ => "javascript",
                };
                // A heredoc is the program when the arguments name none (`python <<EOF`,
                // `python - <<EOF`); with a script or module it is their input.
                let args = interpreter_args(&name, &cmd.argv[1..]);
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
            "awk" | "gawk" | "mawk" => {
                if let Some(script) = awk_script(&cmd.argv[1..]) {
                    cmd.embedded = Some(Embedded {
                        language: "awk".into(),
                        source: script.text.clone(),
                        span: script.span,
                    });
                }
            }
            "find" => self.find_exec(cmd),
            _ => {}
        }
    }

    /// Parses shell code found inside a word or heredoc as a nested flow.
    fn nested(&mut self, code: &Word, cwd: Option<String>) -> Node {
        let Some(tree) = parse_tree(&code.text) else {
            return Node::Opaque {
                text: code.text.clone(),
                span: code.span,
            };
        };
        let (offset, fixed_span) = match self.fixed_span {
            Some(s) => (0, Some(s)),
            None => {
                // Spans map 1:1 when the text appears verbatim inside the word.
                let outer = &self.full_source_slice(code.span);
                match outer.find(code.text.as_str()) {
                    Some(pos) if !code.text.is_empty() => (code.span.start + pos, None),
                    _ => (0, Some(code.span)),
                }
            }
        };
        if tree.root_node().has_error() {
            self.counters.error = true;
        }
        let counters = &mut *self.counters;
        let mut lower = Lower {
            src: &code.text,
            offset,
            fixed_span,
            counters,
            cwd,
            dir_stack: Vec::new(),
            oldpwd: None,
            depth: self.depth + 1,
        };
        lower.program(tree.root_node())
    }

    /// The outer source text for a span (spans are in outer coordinates).
    fn full_source_slice(&self, span: Span) -> String {
        let start = span.start.saturating_sub(self.offset);
        let end = span.end.saturating_sub(self.offset);
        self.src.get(start..end).unwrap_or("").to_string()
    }

    /// `find … -exec cmd {} \;` → the exec'd command as a nested flow.
    fn find_exec(&mut self, cmd: &mut Command) {
        let Some(pos) = cmd
            .argv
            .iter()
            .position(|w| matches!(w.text.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir"))
        else {
            return;
        };
        let rest: Vec<Word> = cmd.argv[pos + 1..]
            .iter()
            .take_while(|w| w.text != ";" && w.text != "+")
            .cloned()
            .collect();
        if rest.is_empty() {
            return;
        }
        let span = Span {
            start: rest[0].span.start,
            end: rest.last().map_or(rest[0].span.end, |w| w.span.end),
        };
        let id = self.next_id();
        let group = self.next_group();
        let mut inner = Command {
            id,
            group,
            argv: rest,
            wrappers: Vec::new(),
            env: Vec::new(),
            redirects: Vec::new(),
            substitutions: Vec::new(),
            embedded: None,
            inner: None,
            cwd: run_cwd(cmd),
            op: None,
            span,
        };
        unwrap_wrappers(&mut inner);
        self.specials(&mut inner);
        cmd.inner = Some(Box::new(Node::Command(Box::new(inner))));
    }

    /// `cd`, `pushd`, `popd` change the directory of the following commands;
    /// `git -C`, `make -C`, `uv --directory` only their own.
    fn track_cwd(&mut self, cmd: &Command) {
        let Some(name) = cmd.name() else { return };
        let operand = cmd.argv[1..]
            .iter()
            .find(|w| !w.text.starts_with('-') || w.text == "-");
        match name {
            "cd" => {
                let new = match operand {
                    // Without a known previous directory, `cd -` leaves it unknown: keep it.
                    Some(w) if w.text == "-" => match self.oldpwd.clone() {
                        Some(prev) => prev,
                        None => return,
                    },
                    Some(w) => Some(path::join(self.cwd.as_deref(), &w.text)),
                    None => Some("~".into()),
                };
                self.oldpwd = Some(std::mem::replace(&mut self.cwd, new));
            }
            "pushd" => {
                if let Some(w) = operand {
                    self.dir_stack.push(self.cwd.clone());
                    self.oldpwd = Some(self.cwd.clone());
                    self.cwd = Some(path::join(self.cwd.as_deref(), &w.text));
                }
            }
            "popd" => {
                if let Some(prev) = self.dir_stack.pop() {
                    self.oldpwd = Some(std::mem::replace(&mut self.cwd, prev));
                }
            }
            _ => {}
        }
    }
}

// -------------------------------------------------------------------- helpers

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

/// Syntax errors outside heredoc lines (those are parsed again, see `heredoc_line`).
pub(crate) fn has_real_error(root: TsNode) -> bool {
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
        let mut c = n.walk();
        stack.extend(n.children(&mut c));
    }
    false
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
        span: w.span,
    }
}

/// What `sh` / `bash` arguments mean: `-c CODE` (also clustered: `-ec`, `-lc`), a script
/// file, or neither (commands from stdin).
pub(crate) struct ShellArgs<'a> {
    pub code: Option<&'a Word>,
    pub script: Option<&'a Word>,
}

pub(crate) fn shell_args(args: &[Word]) -> ShellArgs<'_> {
    let mut c_mode = false;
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
        }
    } else {
        ShellArgs {
            code: None,
            script: first,
        }
    }
}

/// The awk program: the first operand that isn't an option or option value.
pub(crate) fn awk_script(args: &[Word]) -> Option<&Word> {
    let mut i = 0;
    while i < args.len() {
        let t = args[i].text.as_str();
        if t == "--" {
            return args.get(i + 1);
        }
        if matches!(t, "-F" | "-v" | "-f") {
            if t == "-f" {
                return None;
            }
            i += 2;
            continue;
        }
        if t.starts_with("-F") || t.starts_with("-v") {
            i += 1;
            continue;
        }
        if t.starts_with('-') && t.len() > 1 {
            i += 1;
            continue;
        }
        return Some(&args[i]);
    }
    None
}

/// Removes `xargs`, `timeout`, `time`, `env`, `nice`, `nohup`, `exec`, `command`,
/// `builtin`, `sudo` from the front of argv, recording them in `wrappers`.
pub(crate) fn unwrap_wrappers(cmd: &mut Command) {
    loop {
        let Some(name) = cmd.argv.first().map(|w| base_name(&w.text).to_string()) else {
            return;
        };
        // tree-sitter-bash drops the `-` of `uv run - <<EOF`: a heredoc can be the program.
        let stdin_text = cmd
            .redirects
            .iter()
            .any(|r| matches!(r.kind, RedirectKind::Heredoc | RedirectKind::Herestring));
        if let Some(r) = crate::runner::runner(&name, &cmd.argv[1..], stdin_text) {
            unwrap_runner(cmd, name, r);
            continue;
        }
        let args = &cmd.argv[1..];
        let mut env = Vec::new();
        // Where the `VAR=value` words of `env` are (among `args`).
        let mut assigned = Vec::new();
        let skip = match name.as_str() {
            "xargs" => skip_flags(
                args,
                &[
                    "-I",
                    "-n",
                    "-P",
                    "-d",
                    "-L",
                    "-E",
                    "-s",
                    "-a",
                    "--max-args",
                    "--max-procs",
                    "--delimiter",
                    "--arg-file",
                    "--max-lines",
                ],
            ),
            "timeout" => skip_flags(args, &["-s", "-k", "--signal", "--kill-after"]).map(|n| n + 1),
            "time" => skip_flags(args, &["-f", "-o", "--format", "--output"]),
            "nohup" | "exec" | "builtin" => skip_flags(args, &[]),
            "nice" => skip_flags(args, &["-n", "--adjustment"]),
            "command" => {
                if args.iter().any(|w| w.text == "-v" || w.text == "-V") {
                    return;
                }
                skip_flags(args, &[])
            }
            "sudo" | "doas" => skip_flags(args, SUDO_VALUE_FLAGS),
            "env" => {
                let mut i = 0;
                while i < args.len() {
                    let t = &args[i].text;
                    if ENV_VALUE_FLAGS.contains(&t.as_str()) {
                        i += 2;
                    } else if t.starts_with('-') {
                        i += 1;
                    } else if let Some((k, v)) = t.split_once('=') {
                        assigned.push(i);
                        env.push(Assignment {
                            name: k.to_string(),
                            value: Some(Word {
                                text: v.to_string(),
                                dynamic: args[i].dynamic,
                                glob: false,
                                span: args[i].span,
                            }),
                        });
                        i += 1;
                    } else {
                        break;
                    }
                }
                Some(i)
            }
            _ => return,
        };
        let Some(skip) = skip else { return };
        let alone = 1 + skip >= cmd.argv.len();
        // `xargs` alone runs echo; the others do something else alone (`env` prints the
        // environment, `exec 3>&1` only redirects).
        if alone && name != "xargs" {
            return;
        }
        let span = cmd.argv[0].span;
        let mut removed: Vec<Word> = cmd.argv.drain(..(1 + skip).min(cmd.argv.len())).collect();
        if alone {
            cmd.argv = vec![Word {
                text: "echo".into(),
                dynamic: false,
                glob: false,
                span,
            }];
        }
        // The assignments of `env` are the command's environment, not its own arguments.
        let args: Vec<Word> = removed
            .drain(1..)
            .enumerate()
            .filter(|(i, _)| !assigned.contains(i))
            .map(|(_, w)| w)
            .collect();
        if name == "env" {
            cmd.env.extend(env);
        }
        let note = crate::ops::wrapper_note(&name, &args);
        cmd.wrappers.push(Wrapper { name, args, note });
    }
}

/// The directory a command runs in: `cmd.cwd` (where the shell is) changed by its
/// wrappers (`env -C DIR`, `uv run --directory DIR`). Its redirects stay in `cmd.cwd`:
/// the shell opens them before the wrapper changes the directory.
pub(crate) fn run_cwd(cmd: &Command) -> Option<String> {
    cmd.wrappers.iter().fold(cmd.cwd.clone(), |cwd, w| {
        let dir = match w.name.as_str() {
            "env" => value_of("env", &w.args, &["-C", "--chdir"]),
            name => crate::runner::dir(name, &w.args),
        };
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

const SUDO_VALUE_FLAGS: &[&str] = &[
    "-u",
    "--user",
    "-g",
    "--group",
    "-C",
    "--close-from",
    "-D",
    "--chdir",
    "-h",
    "--host",
    "-p",
    "--prompt",
    "-U",
    "--other-user",
    "-R",
    "--chroot",
    "-r",
    "--role",
    "-t",
    "--type",
    "-T",
    "--command-timeout",
];
const ENV_VALUE_FLAGS: &[&str] = &["-u", "--unset", "-C", "--chdir"];

/// The value of the first of `flags` among the arguments of a wrapper (`-C dir`,
/// `--chdir=dir`); the values of its other options are not options.
pub(crate) fn value_of(name: &str, args: &[Word], flags: &[&str]) -> Option<String> {
    let value_flags = match name {
        "sudo" | "doas" => SUDO_VALUE_FLAGS,
        "env" => ENV_VALUE_FLAGS,
        _ => &[],
    };
    let mut it = args.iter();
    while let Some(w) = it.next() {
        if flags.contains(&w.text.as_str()) {
            return it.next().map(|v| v.text.clone());
        }
        if value_flags.contains(&w.text.as_str()) {
            it.next();
            continue;
        }
        if let Some((k, v)) = w.text.split_once('=')
            && flags.contains(&k)
        {
            return Some(v.to_string());
        }
    }
    None
}

/// Number of leading option words (with their values) before the wrapped command.
fn skip_flags(args: &[Word], value_flags: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        let t = args[i].text.as_str();
        if t == "--" {
            return Some(i + 1);
        }
        if !t.starts_with('-') || t == "-" {
            return Some(i);
        }
        if value_flags.contains(&t) {
            i += 2;
        } else {
            i += 1;
        }
    }
    Some(i)
}
