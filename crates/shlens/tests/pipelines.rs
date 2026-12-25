//! tree-sitter-bash parses `a | b | c && d` as `a | ((b | c) && d)`; bash means
//! `(a | b | c) && d`.

use shlens::{Condition, Node};

#[test]
fn a_list_after_three_stages_is_not_part_of_the_pipeline() {
    let flow = shlens::parse("cat f | sort | uniq && head -3 || tail -1");
    let Node::Or { left, .. } = &flow.root else {
        panic!("not an `||` at the top: {:?}", flow.root);
    };
    let Node::And { left: pipeline, .. } = &**left else {
        panic!("not an `&&` on the left: {left:?}");
    };
    let Node::Pipeline { stages, span, .. } = &**pipeline else {
        panic!("not a pipeline: {pipeline:?}");
    };
    assert_eq!(stages.len(), 3);
    assert_eq!(span.slice(&flow.source), "cat f | sort | uniq");

    let steps = flow.steps();
    let groups: Vec<usize> = steps.iter().map(|s| s.group).collect();
    assert_eq!(groups[0], groups[1]);
    assert_eq!(groups[1], groups[2]);
    assert_ne!(groups[2], groups[3]);
    // `head` reads the terminal, not the pipe.
    assert_eq!(steps[3].phrase, "show the first 3 lines of stdin");
    assert_eq!(
        steps[3].condition,
        Condition::OnSuccess {
            after: vec![groups[0]]
        }
    );
    assert_eq!(steps[1].condition, Condition::Pipe { from: steps[0].id });
    assert_eq!(steps[2].condition, Condition::Pipe { from: steps[1].id });
}

#[test]
fn a_cd_after_a_long_pipeline_counts() {
    let flow = shlens::parse("ls | sort | head -3 && cd sub && ls && cat x");
    let steps = flow.steps();
    assert_eq!(steps.last().unwrap().cwd.as_deref(), Some("sub"));
    assert_eq!(flow.files().read, ["sub/x"]);
}

#[test]
fn negation_and_spans_of_a_long_pipeline_before_a_list() {
    let flow = shlens::parse("! a | b | c || d");
    let Node::Or { left, span, .. } = &flow.root else {
        panic!("not an `||` at the top: {:?}", flow.root);
    };
    assert_eq!(span.slice(&flow.source), "! a | b | c || d");
    let Node::Pipeline {
        stages, negated, ..
    } = &**left
    else {
        panic!("not a pipeline: {left:?}");
    };
    assert_eq!(stages.len(), 3);
    assert!(negated);
}

#[test]
fn a_block_as_a_stage_before_a_list() {
    let flow = shlens::parse("a | while read l; do b; done | (d) || g");
    let Node::Or { left, .. } = &flow.root else {
        panic!("not an `||` at the top: {:?}", flow.root);
    };
    assert!(matches!(&**left, Node::Pipeline { stages, .. } if stages.len() == 3));
    let steps = flow.steps();
    let g = steps.last().unwrap();
    assert_eq!(
        g.condition,
        Condition::OnFailure {
            after: vec![steps[0].group]
        }
    );
}

fn commands(src: &str) -> Vec<String> {
    let flow = shlens::parse(src);
    assert!(flow.complete, "incomplete: {src:?}");
    flow.steps().iter().map(|s| s.argv.join(" ")).collect()
}

/// tree-sitter-bash reads the newline after `a | b | c` as a blank when the next line
/// is a list: `c` then takes the next command's words as its arguments.
#[test]
fn a_newline_after_three_stages_ends_the_command() {
    assert_eq!(
        commands("ls | sort | head\nrm -rf x || echo failed"),
        ["ls", "sort", "head", "rm -rf x", "echo failed"]
    );
    assert_eq!(
        commands("ls | sort | head -n 4\nrm x && echo ok"),
        ["ls", "sort", "head -n 4", "rm x", "echo ok"]
    );
    assert_eq!(
        commands("ls | sort | head -n 4   \n\n  rm x && echo ok\nls | sort | uniq\nrm y || true"),
        [
            "ls",
            "sort",
            "head -n 4",
            "rm x",
            "echo ok",
            "ls",
            "sort",
            "uniq",
            "rm y",
            "true"
        ]
    );
    // The same inside a block, a function body and nested code.
    assert_eq!(
        commands("{ ls | sort | head\nrm x && echo ok; }"),
        ["ls", "sort", "head", "rm x", "echo ok"]
    );
    assert_eq!(
        commands("sh -c 'ls | sort | head\nrm x && echo ok'")[1..],
        ["ls", "sort", "head", "rm x", "echo ok"]
    );
    let flow = shlens::parse("ls | sort | head -n 4\nrm x && echo ok");
    assert_eq!(flow.steps()[3].phrase, "delete x");
    assert_eq!(flow.steps()[2].phrase, "keep the first 4 lines");
}

#[test]
fn a_continued_line_stays_one_command() {
    assert_eq!(
        commands("ls | sort | head \\\n  -n 4 && echo ok"),
        ["ls", "sort", "head -n 4", "echo ok"]
    );
    assert_eq!(
        commands("ls | sort | grep 'a\nb' && echo ok"),
        ["ls", "sort", "grep a\nb", "echo ok"]
    );
}

/// A comment before the misread newline: `;` in its line would not end it.
#[test]
fn a_comment_before_the_misread_newline() {
    assert_eq!(
        commands("ls | sort | head # first lines; ünïcode\nrm x && echo ok"),
        ["ls", "sort", "head", "rm x", "echo ok"]
    );
    assert_eq!(
        commands("ls | sort | head -n 4 # one\n# two\nrm x && echo ok"),
        ["ls", "sort", "head -n 4", "rm x", "echo ok"]
    );
    let flow = shlens::parse("ls | sort | head # first lines\nrm x && echo ok");
    assert_eq!(flow.steps()[2].span.slice(&flow.source), "head");
}
