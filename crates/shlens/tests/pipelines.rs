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
    let flow = shlens::parse("ls | sort | head -3 && cd sub && ls; cat x");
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
