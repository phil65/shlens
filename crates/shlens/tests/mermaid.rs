//! The Mermaid view: snapshots, and every diagram must parse and lay out with merman.
//! Update with `INSTA_UPDATE=always cargo test -p shlens --test mermaid`, then read the diff.

use merman::{OperationControl, RenderOutput, RenderRequest, Renderer, SvgRequest};

/// Parses and renders `diagram` to SVG; panics with merman's error otherwise.
fn check(renderer: &Renderer, cmd: &str, diagram: &str) {
    let out = renderer
        .render(RenderRequest::svg(
            diagram,
            OperationControl::new(),
            SvgRequest::default(),
        ))
        .unwrap_or_else(|e| panic!("invalid Mermaid for {cmd:?}: {e}\n{diagram}"));
    assert!(
        matches!(out, RenderOutput::Svg(Some(_))),
        "no diagram for {cmd:?}:\n{diagram}"
    );
}

fn show(cases: &[&str]) -> String {
    let renderer = Renderer::new();
    let mut out = String::new();
    for c in cases {
        let diagram = shlens::parse(c).mermaid();
        check(&renderer, c, &diagram);
        out.push_str(&format!("$ {c}\n{diagram}\n"));
    }
    out
}

#[test]
fn mermaid_structure() {
    insta::assert_snapshot!(show(&[
        "",
        "cat README.md",
        "a; b",
        "a && b && c",
        "a || b",
        "a && b || c; d",
        "(a || b) && c",
        "[ -d .git ] || git init; ls",
        "cat package.json | jq -r '.dependencies | keys[]' | sort",
        "! grep -q foo f && echo missing",
        "rg -l old_name src | xargs sed -i 's/old_name/new_name/g'",
        "find . -name '*.md' -exec grep -l TODO {} \\;",
        "find . -name '*.pyc' -exec rm {} + && echo cleaned",
        "find out -name '*.png' -mtime +7 -delete; find build -mindepth 1 -delete",
        "find . -name '*.tmp' -print0 | xargs -0 rm -f",
        "cd \"$(git rev-parse --show-toplevel)\" && ls",
        "wc -l $(git ls-files '*.py') | sort -n | tail -5",
        "diff <(sort a) <(sort b)",
        "for f in data/*.json; do jq '.name' \"$f\" >> names.txt; done && sort names.txt",
        "for ((i=0; i<3; i++)); do echo $i; done",
        "while read -r line; do echo \"$line\"; done < list.txt",
        "until curl -s localhost:8000/health; do sleep 1; done; echo up",
        "if [ -f x ]; then cat x; elif test -d y; then ls y; else echo none; fi",
        "if [ -f .env ]; then source .env; fi; make",
        "case \"$1\" in start|run) ./run.sh ;; *) echo usage ;; esac",
        "case $x in a) echo a ;; esac && echo done",
        "(cd sub && ls) && echo back",
        "for r in api web; do (cd $r && uv run pytest -q) || echo \"broken $r\"; done",
        "sleep 10 & wait",
        "f() { ls; }; f",
        "{ echo a; echo b; } > out.txt",
        "bash -c 'cd /tmp && ls -la'",
    ]));
}

#[test]
fn mermaid_code_files_and_quoting() {
    insta::assert_snapshot!(show(&[
        "python3 - <<'EOF'\nimport json\nprint(json.dumps({'a': 1}))\nEOF",
        "python3 -c 'import sys; print(sys.argv[1:])' \"a|b\"",
        "cat <<'EOF' > /tmp/patch.py\nprint(1)\nEOF\npython3 /tmp/patch.py && rm /tmp/patch.py",
        "echo x > a.txt && sort a.txt | uniq > b.txt; cat $(ls b.txt)",
        "grep -rn 'deprecated' --include='*.ts' src | cut -d: -f1 | sort | uniq -c > counts.txt && head counts.txt",
        "echo \"a \\\"quoted\\\" <b>bold</b> & #hash; `tick` | pipe [x] {y} (z)\"",
        "sed -i 's/[<>]/#/g; s/\"/\\x27/g' \"f;g.txt\"",
        "jq '.items[] | select(.n > 1) | {id, \"x\": .y}' data.json",
        "awk -F'|' '{print $1 \"#\" $2}' t.txt",
        "echo 'end' && echo 'subgraph' && echo 'click x call y()'",
        "printf '%s\\n' \"%%{init: {}}%%\" 'graph LR; A-->B'",
        "git commit -m \"fix: handle `a` & <b>\"",
    ]));
}

#[test]
fn mermaid_incomplete() {
    insta::assert_snapshot!(show(&[
        "cd src && rg -l 'old",
        "for f in a b; do",
        "if [ -f x ]; then cat x",
        "cat a.txt | ",
        "echo \"unterminated && ls",
        "python3 - <<'EOF'\nimport json",
    ]));
}

/// The check above catches broken diagrams (so passing it means something).
#[test]
fn merman_rejects_broken_mermaid() {
    let renderer = Renderer::new();
    for bad in [
        "flowchart TD\n    s1[\"a \"quoted\" b\"]",
        "flowchart TD\n    s1[\"unterminated]",
        "flowchart TD\n    s1[\"a\"] -->|\"x\" s2[\"b\"]",
        "flowchart TD\n    subgraph g1 [\"a\"]\n    s1[\"a\"]",
    ] {
        let parsed = renderer.parse_semantic(bad, OperationControl::new());
        assert!(!matches!(parsed, Ok(Some(_))), "accepted {bad:?}");
    }
}

/// Every prefix of a command (a tool call streaming in) gives a diagram merman parses.
#[test]
fn mermaid_prefixes_parse() {
    let renderer = Renderer::new();
    let cases = [
        "cd src && rg -l 'old_name' | xargs sed -i 's/old_name/new_name/g' && cat out.json | jq '.items[].id'",
        "for r in api web; do (cd $r && uv run pytest -q) || echo \"broken $r\"; done",
        "if [ -f x ]; then cat x; elif test -d y; then ls y; else echo none; fi",
        "case \"$1\" in start|run) ./run.sh ;; *) echo usage ;; esac",
        "find . -name '*.md' -exec grep -l TODO {} \\; && wc -l $(ls)",
        "echo \"ä <b> | `x` #y\" | sed 's/ä/ae/' > \"o;u.txt\"",
    ];
    for c in cases {
        for (i, _) in c.char_indices().chain([(c.len(), ' ')]) {
            let cmd = &c[..i];
            let diagram = shlens::parse(cmd).mermaid();
            let parsed = renderer.parse_semantic(&diagram, OperationControl::new());
            assert!(
                matches!(parsed, Ok(Some(_))),
                "invalid Mermaid for {cmd:?}: {parsed:?}\n{diagram}"
            );
        }
    }
}

/// The direction is the first line; the diagram is the same.
#[test]
fn direction_is_an_option() {
    let cmd = "cat a.txt | wc -l && echo done; for f in *.md; do wc -l \"$f\"; done";
    let flow = shlens::parse(cmd);
    let down = flow.mermaid();
    let right = flow.mermaid_with(shlens::Direction::LeftRight);
    assert!(down.starts_with("flowchart TD\n"), "{down}");
    assert!(right.starts_with("flowchart LR\n"), "{right}");
    assert_eq!(
        down.split_once('\n').map(|(_, body)| body),
        right.split_once('\n').map(|(_, body)| body)
    );
    assert_eq!(flow.mermaid_with(shlens::Direction::TopDown), down);
    assert_eq!(flow.mermaid_with(shlens::Direction::default()), down);
    check(&Renderer::new(), cmd, &right);
}
