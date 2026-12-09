//! Plain-text tree rendering of the steps.

use crate::ir::{Category, Flow, LoopKind};
use crate::views::{Block, Condition, Step};

const INDENT: &str = "   ";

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
        && first.argv[1] != "-"
        && first
            .op
            .as_ref()
            .is_some_and(|o| o.category == Category::Navigate)
        && second.condition
            == (Condition::OnSuccess {
                after: vec![first.group],
            })
    {
        out.push_str(&format!("in {}\n", first.argv[1]));
        hoisted = Some(first.group);
        steps = &steps[1..];
    }
    // Display numbers in order of appearance (the hoisted `cd` takes none).
    let mut numbers: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for s in steps {
        let next = numbers.len() + 1;
        if s.group != 0 {
            numbers.entry(s.group).or_insert(next);
        }
    }
    // The hoisted `cd` has no number: conditions name it.
    let num = |g: &usize| -> String {
        if Some(*g) == hoisted {
            return "the `cd`".into();
        }
        circled(numbers.get(g).copied().unwrap_or(*g))
    };
    let mut prev: Vec<Block> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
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
            let prefix = if matches!(cond, Condition::Pipe { .. }) {
                format!("{}→ ", "  ")
            } else {
                cond_word(&cond, &num)
            };
            out.push_str(&format!("{}{prefix}{header}\n", INDENT.repeat(depth)));
            if !matches!(cond, Condition::Pipe { .. }) {
                cond = Condition::Start;
            }
        }
        let depth = step.blocks.len();
        let phrase = if step.negated {
            format!("{} (success and failure swapped)", step.phrase)
        } else {
            step.phrase.clone()
        };
        let line = match &cond {
            Condition::Pipe { .. } => format!("  → {phrase}"),
            c => {
                let n = if step.group == 0 {
                    "·".to_string()
                } else {
                    num(&step.group)
                };
                format!("{n} {}{phrase}", cond_word(c, &num))
            }
        };
        out.push_str(&format!("{}{line}\n", INDENT.repeat(depth)));
        prev = step.blocks.clone();
    }
    if !flow.complete {
        out.push_str("(incomplete)\n");
    }
    out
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
        Block::CaseArm { patterns, .. } if patterns.iter().any(|p| p == "*") => "otherwise:".into(),
        Block::CaseArm {
            subject, patterns, ..
        } => format!("if {subject} is {}:", patterns.join(" or ")),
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
