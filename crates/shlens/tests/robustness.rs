//! Long and deeply nested commands: every command is kept up to the depth limit, and what
//! lies beyond it is reported as unparsed, never dropped silently and never a crash.

/// Every view and the JSON of a flow (all of them walk the tree recursively).
fn exercise(flow: &shlens::Flow) {
    let _ = (
        flow.steps(),
        flow.render(),
        flow.summary(),
        flow.files(),
        flow.graph(),
        flow.mermaid(),
    );
    serde_json::to_string(flow).expect("serialisable");
}

fn chain(n: usize, op: &str) -> String {
    (1..=n)
        .map(|i| format!("c{i}"))
        .collect::<Vec<_>>()
        .join(op)
}

#[test]
fn long_chains_keep_every_command() {
    for op in [" && ", " || ", " && true || "] {
        let flow = shlens::parse(&chain(60, op));
        let steps = flow.steps();
        let opaque: Vec<&str> = steps
            .iter()
            .filter(|s| s.opaque)
            .map(|s| s.text.as_str())
            .collect();
        assert!(opaque.is_empty(), "unparsed with {op:?}: {opaque:?}");
        assert!(flow.complete);
        assert_eq!(steps.first().unwrap().argv, ["c1"]);
        assert!(steps.iter().any(|s| s.argv == ["c60"]));
    }
}

#[test]
fn the_end_of_a_long_chain_has_its_full_depth() {
    // The last commands of a chain are near the top of the tree: blocks and chains
    // inside them have the whole depth left.
    for tail in [
        "(echo hi)",
        &format!("({})", chain(60, " || ")),
        "{ a && (b; c); }",
    ] {
        let cmd = format!("{} && {tail}", chain(120, " && "));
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

/// The limits hold on a small stack (wasm has 1 MiB, threads of some hosts less than the
/// main thread); this runs unoptimised, where frames are larger than in a release build.
#[test]
fn deep_input_fits_a_small_stack() {
    let cases = [
        chain(5000, " && "),
        chain(5000, " | "),
        chain(5000, "; "),
        format!("{}x{}", "(".repeat(5000), ")".repeat(5000)),
        format!("{}x", "(".repeat(5000)),
        format!("{}x{}", "{ ".repeat(5000), "; }".repeat(5000)),
        format!("echo {}x{}", "$(echo ".repeat(5000), ")".repeat(5000)),
        format!("echo {}x{}", "\"$(echo ".repeat(2000), ")\"".repeat(2000)),
        format!("{}x{}", "if a; then ".repeat(2000), "; fi".repeat(2000)),
        format!(
            "{}x{}",
            "for i in 1; do ".repeat(2000),
            "; done".repeat(2000)
        ),
        format!("{} (", chain(5000, " && ")),
        format!("( {}", chain(5000, " && ")),
        format!("{}a", "! ".repeat(5000)),
        // Chains inside blocks inside chains.
        format!("({}) && ({})", chain(100, " && "), chain(100, " || ")),
    ];
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            for c in &cases {
                exercise(&shlens::parse(c));
            }
        })
        .unwrap()
        .join()
        .expect("no panic");
}
