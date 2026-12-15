//! Heredocs are found the way bash finds them: the body never becomes steps, and what
//! follows the opener on its line or the closing line after it is all there, in order.

fn argvs(cmd: &str) -> Vec<Vec<String>> {
    shlens::parse(cmd)
        .steps()
        .into_iter()
        .map(|s| s.argv)
        .collect()
}

fn phrases(cmd: &str) -> Vec<String> {
    shlens::parse(cmd)
        .steps()
        .into_iter()
        .map(|s| s.phrase)
        .collect()
}

/// The text of a heredoc a command reads.
fn heredoc(flow: &shlens::Flow, name: &str) -> String {
    fn find<'f>(n: &'f shlens::Node, name: &str) -> Option<&'f shlens::Command> {
        let mut stack = vec![n];
        while let Some(n) = stack.pop() {
            match n {
                shlens::Node::Command(c) if c.argv.first().is_some_and(|w| w.text == name) => {
                    return Some(c);
                }
                shlens::Node::Command(c) => {
                    stack.extend(c.substitutions.iter());
                    stack.extend(c.inner.as_deref());
                }
                shlens::Node::Seq { items, .. } => stack.extend(items.iter().rev()),
                shlens::Node::And { left, right, .. } | shlens::Node::Or { left, right, .. } => {
                    stack.push(right);
                    stack.push(left);
                }
                shlens::Node::Pipeline { stages, .. } => stack.extend(stages.iter().rev()),
                shlens::Node::Loop { body, .. }
                | shlens::Node::Subshell { body, .. }
                | shlens::Node::Group { body, .. }
                | shlens::Node::Background { body, .. }
                | shlens::Node::FunctionDef { body, .. } => stack.push(body),
                _ => {}
            }
        }
        None
    }
    let cmd = find(&flow.root, name).unwrap_or_else(|| panic!("no {name}: {:?}", flow.root));
    let r = cmd
        .redirects
        .iter()
        .find(|r| r.kind == shlens::RedirectKind::Heredoc)
        .expect("a heredoc");
    r.target.as_ref().expect("a body").text.clone()
}

/// Every step's text is the source at its span.
fn spans_match(cmd: &str) {
    let flow = shlens::parse(cmd);
    for s in flow.steps() {
        assert_eq!(&cmd[s.span.start..s.span.end], s.text, "{cmd:?}");
    }
}

fn texts(cmd: &str) -> Vec<String> {
    shlens::parse(cmd)
        .steps()
        .into_iter()
        .map(|s| s.text)
        .collect()
}

// ------------------------------------------------- statements after the opener

#[test]
fn statements_after_the_opener_on_its_line_run_after_it() {
    let cmd = "cat <<'EOF'; a; b\nfeat: y\nEOF";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(argvs(cmd), [["cat"], ["a"], ["b"]]);
    assert_eq!(heredoc(&flow, "cat"), "feat: y\n");
    assert_eq!(texts(cmd), ["cat", "a", "b"]);
    spans_match(cmd);

    let cmd = "cat <<EOF; echo done\nbody\nEOF";
    assert!(shlens::parse(cmd).complete);
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "done"]]);
    assert_eq!(texts(cmd), ["cat", "echo done"]);
}

#[test]
fn a_pipeline_and_a_list_after_the_opener() {
    let cmd = "git commit -F - <<'EOF' | grep x; git log -1; git status\nfix: y\n\n- one\nEOF";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(
        argvs(cmd),
        [
            vec!["git", "commit", "-F", "-"],
            vec!["grep", "x"],
            vec!["git", "log", "-1"],
            vec!["git", "status"],
        ]
    );
    assert_eq!(phrases(cmd)[0], "commit staged changes: `fix: y …`");
    assert_eq!(texts(cmd)[2..], ["git log -1", "git status"]);
    spans_match(cmd);

    let cmd = "cat <<A | sort | uniq; echo end\nb\na\nA\necho after";
    assert_eq!(
        argvs(cmd),
        [
            vec!["cat"],
            vec!["sort"],
            vec!["uniq"],
            vec!["echo", "end"],
            vec!["echo", "after"],
        ]
    );
    spans_match(cmd);
}

#[test]
fn statements_after_the_closing_line_follow() {
    let cmd = "cat <<A; echo one\nbody\nA\necho two && echo three";
    assert_eq!(
        argvs(cmd),
        [
            vec!["cat"],
            vec!["echo", "one"],
            vec!["echo", "two"],
            vec!["echo", "three"]
        ]
    );
    assert_eq!(texts(cmd), ["cat", "echo one", "echo two", "echo three"]);
    // The line break after `&&` ends the opener's line: the body comes first.
    let cmd = "echo x <<A &&\nbody\nA\necho y";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(argvs(cmd), [["echo", "x"], ["echo", "y"]]);
    spans_match(cmd);
}

#[test]
fn a_quoted_line_break_does_not_end_the_opener_line() {
    let cmd = "cat <<A; echo \"q\nw\"\nbody\nA\necho z";
    assert_eq!(
        argvs(cmd),
        [vec!["cat"], vec!["echo", "q\nw"], vec!["echo", "z"]]
    );
    assert_eq!(heredoc(&shlens::parse(cmd), "cat"), "body\n");
}

// ------------------------------------------------- where a body ends

#[test]
fn a_line_that_starts_with_the_delimiter_does_not_end_the_body() {
    let cmd = "cat > pr.md <<'E'\nEach item is new\n- point\nE";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(phrases(cmd), ["write 2 lines of text to pr.md"]);
    assert_eq!(flow.files().written, ["pr.md"]);

    // Indented, as in code.
    let cmd = "cat > f.ts <<'E'\nconst x = [\n  Entry,\n];\n}\nE\necho done";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "done"]]);
    assert_eq!(heredoc(&flow, "cat"), "const x = [\n  Entry,\n];\n}\n");

    // Blanks around the delimiter: not the delimiter.
    let cmd = "cat <<A\n  A\nA \nA\necho z";
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "z"]]);
    assert_eq!(heredoc(&shlens::parse(cmd), "cat"), "  A\nA \n");
}

#[test]
fn a_dash_strips_tabs_before_the_delimiter() {
    let cmd = "cat <<-A\n\tx\n\tA\necho after";
    assert!(shlens::parse(cmd).complete);
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "after"]]);
    // Spaces are not stripped.
    let cmd = "cat <<-A\n  A\nA\necho after";
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "after"]]);
    assert_eq!(heredoc(&shlens::parse(cmd), "cat"), "  A\n");
}

#[test]
fn a_line_continued_in_an_unquoted_body_is_not_the_delimiter() {
    // bash joins `a\` and `EOF` to `aEOF`.
    let cmd = "cat <<EOF\na\\\nEOF\nEOF\necho b";
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "b"]]);
    assert_eq!(heredoc(&shlens::parse(cmd), "cat"), "a\\\nEOF\n");
    // In a quoted one the backslash is text.
    let cmd = "cat <<'EOF'\na\\\nEOF\necho b";
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "b"]]);
}

#[test]
fn a_heredoc_without_its_delimiter_takes_the_rest() {
    let cmd = "cat <<EOF\nhello\nrm x";
    let flow = shlens::parse(cmd);
    assert!(!flow.complete);
    assert_eq!(argvs(cmd), [["cat"]]);
    assert!(flow.files().deleted.is_empty());
    assert_eq!(heredoc(&flow, "cat"), "hello\nrm x");
    // No line after the opener.
    let flow = shlens::parse("cat <<EOF");
    assert!(!flow.complete);
    assert_eq!(argvs("cat <<EOF"), [["cat"]]);
}

// ------------------------------------------------- several heredocs

#[test]
fn two_heredocs_on_one_line_take_their_bodies_in_order() {
    let cmd = "python3 - <<A; bash <<B\nprint(1)\nA\nrm x\nB\necho c";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    let steps = flow.steps();
    assert_eq!(steps[0].phrase, "run Python: `print(1)`");
    assert_eq!(
        steps.iter().map(|s| s.argv.clone()).collect::<Vec<_>>(),
        [
            vec!["python3", "-"],
            vec!["bash"],
            vec!["rm", "x"],
            vec!["echo", "c"]
        ]
    );
    assert_eq!(flow.files().deleted, ["x"]);
    spans_match(cmd);

    // On one command the last one is the input.
    let cmd = "cat <<A <<B\na\nA\nb\nB\necho c";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "c"]]);
}

// ------------------------------------------------- what the body expands

#[test]
fn an_unquoted_body_expands_its_substitutions() {
    let cmd = "cat <<EOF\nnow: $(date) in $HOME\nEOF";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(argvs(cmd), [["cat"], ["date"]]);
    let date = &flow.steps()[1];
    assert_eq!(&cmd[date.span.start..date.span.end], "date");
    // Backticks too.
    assert_eq!(argvs("cat <<EOF\n`date`\nEOF"), [["cat"], ["date"]]);
    // Not when escaped or quoted.
    assert_eq!(argvs("cat <<EOF\n\\$(date) \\`date\\`\nEOF"), [["cat"]]);
    assert_eq!(argvs("cat <<'EOF'\n$(date) `date`\nEOF"), [["cat"]]);
    assert_eq!(argvs("cat <<\"EOF\"\n$(date)\nEOF"), [["cat"]]);
    assert_eq!(argvs("cat <<\\EOF\n$(date)\nEOF"), [["cat"]]);
}

#[test]
fn substitutions_inside_other_expansions_of_a_body() {
    let cmd = "cat <<EOF\n${a:-$(date)} $(( $(id -u) + (1) ))\nEOF";
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["date"], vec!["id", "-u"]]);
    spans_match(cmd);
}

#[test]
fn a_body_that_assigns_makes_the_value_unknown() {
    for body in ["${P:=x}", "$((P=5))", "$((P++))", "${x:-${P:=y}}"] {
        let cmd = format!("P=old; cat <<EOF\n{body}\nEOF\nrm $P");
        let deleted = shlens::parse(&cmd).files().deleted;
        assert_ne!(deleted, ["old"], "{body}");
    }
    // In a quoted body nothing is expanded.
    let cmd = "P=old; cat <<'EOF'\n${P:=x}\nEOF\nrm $P";
    assert_eq!(shlens::parse(cmd).files().deleted, ["old"]);
}

// ------------------------------------------------- where a heredoc stands

#[test]
fn a_heredoc_in_a_substitution() {
    let cmd = "git commit -m \"$(cat <<'EOF'\nfeat: x\n\nEach line\nEOF\n)\" && git push";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    let p = phrases(cmd);
    assert_eq!(p[0], "commit staged changes: `feat: x …`");
    assert_eq!(argvs(cmd).last().unwrap(), &["git", "push"]);
    spans_match(cmd);
}

#[test]
fn a_heredoc_in_a_substitution_ends_before_its_closing_parenthesis() {
    // bash takes `EOF)` as the end of the heredoc and of the substitution.
    let cmd = "x=$(cat <<EOF\nEach\nEOF)\necho \"$x\"";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(argvs(cmd), [vec![], vec!["cat"], vec!["echo", "$x"]]);
    assert_eq!(heredoc(&flow, "cat"), "Each\n");
    // In backticks too.
    let cmd = "x=`cat <<E\nEach\nE`; echo y";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(argvs(cmd), [vec![], vec!["cat"], vec!["echo", "y"]]);
    assert_eq!(heredoc(&flow, "cat"), "Each\n");
    spans_match(cmd);
}

#[test]
fn heredocs_in_loops_and_functions() {
    let cmd = "for f in a b; do cat <<EOF > $f.txt; echo done\nhi\nEOF\ndone; echo end";
    assert_eq!(
        argvs(cmd),
        [vec!["cat"], vec!["echo", "done"], vec!["echo", "end"]]
    );
    let cmd = "f() { cat <<A; echo in\nx\nA\n}; f";
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["echo", "in"], vec!["f"]]);
    spans_match(cmd);
}

#[test]
fn heredocs_in_nested_code() {
    // `sh -c '…'`: the quoted code is parsed again.
    let cmd = "sh -c 'cat <<A; echo x\nbody\nA'";
    assert_eq!(argvs(cmd)[1..], [vec!["cat"], vec!["echo", "x"]]);
    assert!(shlens::parse(cmd).complete);
    spans_match(cmd);
    // A heredoc inside the script of `bash <<EOF`.
    let cmd = "bash <<'EOF'\ncat <<A; rm x\nEach\nA\nEOF";
    let flow = shlens::parse(cmd);
    assert!(flow.complete);
    assert_eq!(argvs(cmd), [vec!["bash"], vec!["cat"], vec!["rm", "x"]]);
    assert_eq!(flow.files().deleted, ["x"]);
    spans_match(cmd);
}

#[test]
fn embedded_code_keeps_its_whole_body() {
    let cmd = "python3 - <<'EOF'\nif x:\n    EOF_seen = 1\nEOF";
    let s = &shlens::parse(cmd).steps()[0];
    assert_eq!(
        s.embedded.as_ref().unwrap().source,
        "if x:\n    EOF_seen = 1\n"
    );
}

#[test]
fn double_angle_brackets_that_are_no_heredoc() {
    for cmd in [
        "x=$((1<<2))\necho next",
        "echo $((1 << 2)); echo next",
        "((x <<= 1))\necho next",
        "[[ a << b ]]\necho next",
        "echo '<<A' \"<<A\" \\<<A\necho next",
        "echo hi # <<A\necho next",
        "cat <<< x\necho next",
    ] {
        let all = argvs(cmd);
        assert_eq!(all.last().unwrap(), &["echo", "next"], "{cmd:?}");
    }
}

#[test]
fn a_herestring_after_a_heredoc_line() {
    let cmd = "cat <<A; grep x <<< y\nbody\nA";
    assert_eq!(argvs(cmd), [vec!["cat"], vec!["grep", "x"]]);
}

#[test]
fn spans_after_a_heredoc_with_wide_characters() {
    let cmd = "cat <<'É'; echo ü\nÉtat\nÉ\necho ö";
    assert_eq!(
        argvs(cmd),
        [vec!["cat"], vec!["echo", "ü"], vec!["echo", "ö"]]
    );
    spans_match(cmd);
    let json = shlens::analyze_json(cmd, None, shlens::Offsets::Chars);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let chars: Vec<char> = cmd.chars().collect();
    for s in v["steps"].as_array().unwrap() {
        let (a, b) = (
            s["span"]["start"].as_u64().unwrap() as usize,
            s["span"]["end"].as_u64().unwrap() as usize,
        );
        assert_eq!(
            chars[a..b].iter().collect::<String>(),
            s["text"].as_str().unwrap()
        );
    }
}
