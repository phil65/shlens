//! Plain-text tree rendering of the steps.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::ir::{ArmEnd, Category, Flow, LoopKind};
use crate::views::{Block, Condition, Step};

const INDENT: &str = "   ";
/// The width of the pipe arrow ("  → ").
const PIPE_INDENT: &str = "    ";

pub(crate) fn render(flow: &Flow, steps: &[Step]) -> String {
    let mut out = String::new();
    let mut steps: &[Step] = steps;
    let mut hoisted: Option<usize> = None;
    // `cd x && …` at the start becomes a header.
    if let [first, second, ..] = steps
        && first.blocks.is_empty()
        && second.blocks.is_empty()
        && first.argv.first().is_some_and(|a| a == "cd")
        && first.argv.len() == 2
        && !first.argv[1].starts_with('-')
        && first
            .op
            .as_ref()
            .is_some_and(|o| o.category == Category::Navigate)
        && second.condition
            == (Condition::OnSuccess {
                after: vec![first.group],
            })
    {
        out.push_str(&format!("in {}\n", visible(&first.argv[1])));
        hoisted = Some(first.group);
        steps = &steps[1..];
    }
    // Lay the lines out first: which steps carry a number is known only then.
    let mut lines: Vec<Line> = Vec::new();
    // Blocks that are a stage of a pipeline (`a | while …; done`, `a | (b; c)`), as the
    // blocks down to them: what is inside them, and in the other parts of the same
    // statement (a loop's condition and body share its span), is indented past the pipe
    // arrow. Spans alone don't tell: each call of a function points into its definition.
    let mut piped: Vec<&[Block]> = Vec::new();
    let mut prev: &[Block] = &[];
    for (i, step) in steps.iter().enumerate() {
        piped.retain(|path| {
            let (last, above) = path.split_last().expect("a piped block");
            step.blocks.starts_with(above)
                && step
                    .blocks
                    .get(above.len())
                    .is_some_and(|b| b.span() == last.span())
        });
        let common = prev
            .iter()
            .zip(&step.blocks)
            .take_while(|(a, b)| a == b)
            .count();
        let mut cond = if i == 0 && !out.is_empty() {
            Condition::Start
        } else {
            step.condition.clone()
        };
        for (depth, block) in step.blocks.iter().enumerate().skip(common) {
            let Some(header) = header(block, &flow.source) else {
                continue;
            };
            let shift = piped.iter().filter(|p| p.len() <= depth + 1).count();
            let pipe = matches!(cond, Condition::Pipe { .. });
            lines.push(Line {
                indent: indent(depth, shift),
                cond: std::mem::replace(&mut cond, Condition::Start),
                group: None,
                text: header,
            });
            // The block takes the pipe; its first step starts the block.
            if pipe {
                piped.push(&step.blocks[..=depth]);
            }
        }
        let phrase = if step.negated {
            format!("{} (success and failure swapped)", step.phrase)
        } else {
            step.phrase.clone()
        };
        lines.push(Line {
            indent: indent(step.blocks.len(), piped.len()),
            cond,
            group: Some(step.group),
            text: phrase,
        });
        prev = &step.blocks;
    }
    // Numbers in the order shown: a pipeline has one, on its first stage (the hoisted
    // `cd` takes none).
    let mut numbers: HashMap<usize, usize> = HashMap::new();
    for line in &lines {
        if let Some(g) = line.group
            && g != 0
            && !matches!(line.cond, Condition::Pipe { .. })
        {
            let next = numbers.len() + 1;
            numbers.entry(g).or_insert(next);
        }
    }
    let num = |g: &usize| -> String {
        if Some(*g) == hoisted {
            return "the `cd`".into();
        }
        match numbers.get(g) {
            Some(n) => circled(*n),
            // A group without a line of its own (only ever a pipeline stage).
            None => "the step before".into(),
        }
    };
    for line in &lines {
        let text = visible(&line.text);
        let body = match (&line.cond, line.group) {
            (Condition::Pipe { .. }, _) => format!("  → {text}"),
            (c, None) => format!("{}{text}", cond_word(c, &num)),
            (c, Some(0)) => format!("· {}{text}", cond_word(c, &num)),
            (c, Some(g)) => format!("{} {}{text}", num(&g), cond_word(c, &num)),
        };
        out.push_str(&format!("{}{body}\n", line.indent));
    }
    if !flow.complete {
        out.push_str("(incomplete)\n");
    }
    out
}

/// `text` with the characters that act on a terminal or change the order of the text
/// (control characters, line ends among them, and bidirectional controls) written as
/// escapes: `\r`, `\x1b`, `\u{202e}`. For text that is shown; the views keep the characters.
pub(crate) fn visible(text: &str) -> Cow<'_, str> {
    if !text.contains(acts_on_text) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii() && acts_on_text(c) => {
                out.push_str(&format!("\\x{:02x}", u32::from(c)));
            }
            c if acts_on_text(c) => out.push_str(&format!("\\u{{{:x}}}", u32::from(c))),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

/// See [`visible`].
pub(crate) fn acts_on_text(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// A line of the tree: a block header (`group` is `None`) or a step.
struct Line {
    indent: String,
    /// How it is reached: a condition word, or the pipe arrow.
    cond: Condition,
    group: Option<usize>,
    text: String,
}

/// Indentation at `depth` blocks, `piped` of them being a stage of a pipeline.
fn indent(depth: usize, piped: usize) -> String {
    format!("{}{}", INDENT.repeat(depth), PIPE_INDENT.repeat(piped))
}

fn cond_word(c: &Condition, num: &dyn Fn(&usize) -> String) -> String {
    match c {
        Condition::Start | Condition::Next | Condition::Pipe { .. } => String::new(),
        Condition::OnSuccess { .. } => "then ".into(),
        Condition::OnFailure { after } => {
            let which: Vec<String> = after.iter().map(num).collect();
            match which.as_slice() {
                [] => "otherwise: ".into(),
                [one] => format!("if {one} fails: "),
                [rest @ .., last] => format!("if {} or {last} fails: ", rest.join(", ")),
            }
        }
    }
}

fn header(block: &Block, src: &str) -> Option<String> {
    Some(match block {
        Block::Loop {
            loop_kind: LoopKind::For,
            variable,
            items,
            ..
        } => match (variable, items) {
            (Some(v), Some(items)) => format!(
                "for each {v} in {}:",
                crate::ops::trunc(&items.join(" "), 60)
            ),
            _ => "repeat:".into(),
        },
        Block::Loop { .. } => "do:".into(),
        Block::LoopCondition { loop_kind, .. } => match loop_kind {
            LoopKind::Until => "repeat until:".into(),
            _ => "repeat while:".into(),
        },
        Block::IfCondition { branch: 0, .. } => "if:".into(),
        Block::IfCondition { .. } => "else if:".into(),
        Block::IfBody { .. } => "then:".into(),
        Block::Else { .. } => "else:".into(),
        Block::CaseArm {
            subject,
            patterns,
            after,
            ..
        } => {
            let otherwise = patterns.iter().any(|p| p == "*");
            let when = if otherwise {
                "otherwise".to_string()
            } else {
                format!("if {subject} is {}", patterns.join(" or "))
            };
            match after {
                ArmEnd::NextArm => format!("{when}, or after the arm above:"),
                ArmEnd::NextMatch if otherwise => format!("{when}, or after an arm above:"),
                _ => format!("{when}:"),
            }
        }
        Block::Subshell { .. } => "in a subshell:".into(),
        Block::Background { .. } => "in the background:".into(),
        Block::Function { name, .. } => format!("define the function {name}:"),
        Block::Substitution { span, .. } => {
            let text = src.get(span.start..span.end).unwrap_or("$(…)");
            let text = if text.starts_with("$(") || text.starts_with('`') || text.starts_with("<(")
            {
                text.to_string()
            } else {
                format!("$({text})")
            };
            format!("{} comes from:", crate::ops::q(&text))
        }
        Block::Inner {
            each: Some(each), ..
        } => format!("for {each}:"),
        Block::Inner { .. } => return None,
    })
}

pub(crate) fn circled(n: usize) -> String {
    match n {
        1..=20 => char::from_u32(0x2460 + n as u32 - 1).unwrap().to_string(),
        21..=35 => char::from_u32(0x3251 + n as u32 - 21).unwrap().to_string(),
        _ => format!("({n})"),
    }
}
