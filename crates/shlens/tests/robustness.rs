//! Long and deeply nested commands: every command is kept up to the depth limit, and what
//! lies beyond it is reported as unparsed, never dropped silently and never a crash
//! (`stack.rs` has the test of the stack this needs).

mod common;

use common::{chain, deep_shapes, exercise, nest};

#[test]
fn long_chains_keep_every_command() {
    for (n, op) in [(80, " && "), (80, " || "), (40, " && true || ")] {
        let flow = shlens::parse(&chain(n, op));
        let steps = flow.steps();
        let opaque: Vec<&str> = steps
            .iter()
            .filter(|s| s.opaque)
            .map(|s| s.text.as_str())
            .collect();
        assert!(opaque.is_empty(), "unparsed with {op:?}: {opaque:?}");
        assert!(flow.complete);
        assert_eq!(steps.first().unwrap().argv, ["c1"]);
        assert_eq!(steps.last().unwrap().argv, [format!("c{n}")]);
    }
}

#[test]
fn the_end_of_a_long_chain_has_its_full_depth() {
    // The last commands of a chain are near the top of the tree: blocks and chains
    // inside them have the whole depth left.
    for tail in [
        "(echo hi)",
        &format!("({})", chain(50, " || ")),
        "{ a && (b; c); }",
    ] {
        let cmd = format!("{} && {tail}", chain(70, " && "));
        let flow = shlens::parse(&cmd);
        let opaque: Vec<String> = flow
            .steps()
            .iter()
            .filter(|s| s.opaque)
            .map(|s| s.text.clone())
            .collect();
        assert!(opaque.is_empty(), "{tail}: unparsed {opaque:?}");
        assert!(flow.complete, "{tail}");
    }
}

#[test]
fn a_chain_beyond_the_limit_is_reported_as_incomplete() {
    let flow = shlens::parse(&chain(5000, " && "));
    let steps = flow.steps();
    assert!(!flow.complete, "unparsed parts make the flow incomplete");
    // The head of the chain is one unparsed part, the rest is kept.
    assert!(steps[0].opaque);
    assert!(steps[0].text.starts_with("c1 && c2"));
    assert_eq!(steps.iter().filter(|s| s.opaque).count(), 1);
    assert_eq!(steps.last().unwrap().argv, ["c5000"]);
    exercise(&flow);
}

#[test]
fn nesting_beyond_the_limit_is_reported_as_incomplete() {
    let deep = format!("{}x{}", "( ".repeat(1000), " )".repeat(1000));
    let flow = shlens::parse(&deep);
    assert!(!flow.complete);
    assert!(flow.steps().iter().any(|s| s.opaque));
    exercise(&flow);
}

#[test]
fn nesting_of_real_commands_is_kept_in_full() {
    for cmd in [
        format!("echo {}", nest("$(echo ", ")", 12)),
        format!("echo {}", nest("\"$(a; echo ", ")\"", 12)),
        nest("if a; then b; ", "; fi", 12),
        nest("for i in 1; do a; ", "; done", 12),
        nest("( a; ", " )", 12),
        nest("case x in a) b; ", ";; esac", 12),
        nest(
            "for f in *; do if a; then ( b && c | while read l; do echo $(",
            "); done ); fi; done",
            3,
        ),
    ] {
        let flow = shlens::parse(&cmd);
        assert!(flow.complete, "{cmd}");
        assert!(!flow.steps().iter().any(|s| s.opaque), "{cmd}");
    }
}

/// How deep objects and arrays nest below `v`.
fn nesting(v: &serde_json::Value) -> usize {
    match v {
        serde_json::Value::Object(o) => 1 + o.values().map(nesting).max().unwrap_or(0),
        serde_json::Value::Array(a) => 1 + a.iter().map(nesting).max().unwrap_or(0),
        _ => 0,
    }
}

/// The JSON of a flow nests fewer than 99 levels, however deep the command: the limit of
/// pydantic on Windows and PyPy (validating and serializing; 255 elsewhere), the
/// strictest of the common readers (serde_json stops at 128).
#[test]
fn the_json_of_deep_input_is_shallow_enough_for_every_parser() {
    for c in deep_shapes() {
        let json = shlens::analyze_json(&c, None, shlens::Offsets::Bytes);
        let parsed = serde_json::from_str::<serde_json::Value>(&json);
        let start: String = c.chars().take(40).collect();
        assert!(parsed.is_ok(), "{start}…: {:?}", parsed.err());
        let depth = nesting(&parsed.unwrap()["flow"]);
        assert!(depth <= 95, "{start}…: {depth} levels");
    }
}
