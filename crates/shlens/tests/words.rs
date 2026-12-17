//! Words: what the shell passes to the command.

fn first(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps()[0].clone()
}

#[test]
fn newlines_inside_double_quotes_are_kept() {
    let step = first("python3 -c \"import os\nprint(1)\n\nprint(2)\"");
    assert_eq!(
        step.embedded.unwrap().source,
        "import os\nprint(1)\n\nprint(2)"
    );
    assert_eq!(step.phrase, "run Python code (4 lines)");

    let step = first("echo \"a\n  b $x\n\nc\n\"");
    assert_eq!(step.argv[1], "a\n  b $x\n\nc\n");

    let step = first("git commit -m \"fix: thing\n\nBody with \\\"quotes\\\" and \\$HOME\"");
    assert_eq!(step.argv[3], "fix: thing\n\nBody with \"quotes\" and $HOME");
}

#[test]
fn shell_code_in_double_quotes_keeps_its_lines() {
    let flow = shlens::parse("bash -c \"cd src\nls | head -3\ncat x\"");
    let steps = flow.steps();
    let phrases: Vec<&str> = steps.iter().map(|s| s.phrase.as_str()).collect();
    assert_eq!(
        phrases,
        [
            "run in a new shell:",
            "go to src",
            "list src",
            "keep the first 3 lines",
            "show x"
        ]
    );
    // The nested code is the text between the quotes: spans point at each command.
    assert_eq!(steps[1].span.slice(&flow.source), "cd src");
    assert_eq!(steps[4].span.slice(&flow.source), "cat x");
}

#[test]
fn an_argument_of_several_lines_does_not_break_the_phrase() {
    for cmd in ["cat \"a\nb\"", "mkdir \"a\n  b\"", "cp x \"a\nb\""] {
        let step = first(cmd);
        assert!(!step.phrase.contains('\n'), "{cmd:?}: {:?}", step.phrase);
        assert!(!step.short.contains('\n'), "{cmd:?}: {:?}", step.short);
    }
    assert_eq!(first("cat \"a\n  b\"").phrase, "show a b");
}

/// The argument words of the first command.
fn args(cmd: &str) -> Vec<shlens::Word> {
    match shlens::parse(cmd).root {
        shlens::Node::Command(c) => c.argv[1..].to_vec(),
        other => panic!("{cmd}: {other:?}"),
    }
}

/// Each shape checked against bash 5.3: `printf '[%s]' WORD` with and without `set +B`.
#[test]
fn unquoted_brace_lists_expand_to_several_words() {
    for w in [
        "{a,b}",
        "x{a,b}y",
        "'foo'{a,b}",
        "{1..3}",
        "{a..c}",
        "{1..9..2}",
        "--include=*.{md,js}",
        "{a,}",
        "{,}",
        "$'a'{b,c}",
        "{x{a,b},c}",
        "x{,a}",
        "{a,b}{c,d}",
        "{a}x{b,c}",
        "{a,\"b c\"}",
        "{a,$(echo x)}",
        "{{a,b}}",
        "{a,b}}",
        "{{a,b}",
        "{+1..3}",
        "{1..3..-1}",
        "{$'a',b}",
        "@{a,b}",
        "${#}{a,b}",
        "\\${a,b}",
        "'$'{a,b}",
        "{\\${a},b}",
        "{a..Z}",
        "{-3..3}",
        "{01..3}",
        "-e{a,b}",
    ] {
        let words = args(&format!("echo {w}"));
        assert!(words[0].braces, "{w}: {:?}", words[0]);
    }
    for w in [
        "'{ name, content }'",
        "{a}",
        "${x}",
        "{}",
        "a\\{b,c}",
        "{a,b\\}",
        "\"{a,b}\"",
        "a{b,c",
        "${a,b}",
        "{1..a}",
        "{1..3..a}",
        "{%..+}",
        "{a..}",
        "{a',b'}",
        "{a\\,b}",
        "${a:-{b,c}}",
        "{aa..cc}",
        "{1.5..3}",
        "{a..c..}",
        "$${a,b}",
        "'{a,b}'x",
        "x'{1..3}'",
    ] {
        let words = args(&format!("echo {w}"));
        assert!(!words[0].braces, "{w}: {:?}", words[0]);
        assert!(!words[0].glob, "{w}: {:?}", words[0]);
    }
}

#[test]
fn brace_lists_where_bash_expands_them() {
    // `for` items and the words of `[`, not `[[ ]]`, plain assignments or herestrings.
    let flow = shlens::parse("for f in {a,b}.txt; do cat $f; done");
    let shlens::Node::Loop {
        items: Some(items), ..
    } = &flow.root
    else {
        panic!("{:?}", flow.root)
    };
    assert!(items[0].braces);
    assert!(!items[0].glob);
    assert!(args("[ x = {a,b} ]")[2].braces);
    assert!(!args("[[ x == {a,b} ]]")[2].braces);
    // `export E={a,b}` is `export E=a E=b`: E is not `{a,b}`.
    let steps = shlens::parse("export E={a,b}; rm $E").steps();
    assert_eq!(steps[1].argv, ["rm", "$E"]);
    let steps = shlens::parse("E={a,b}; rm $E").steps();
    assert_eq!(steps[1].argv, ["rm", "{a,b}"]);
    // Nothing reads an expanding word as one path.
    let flow = shlens::parse_with("rm build/{a,b}.log", Some("/work"));
    assert!(flow.files().deleted.is_empty(), "{:?}", flow.files());
}

/// Checked against bash 5.3 (`printf '[%s]'` with and without `set +B`): inside `"…"`
/// a `$(…)` is read whole, a `${…}` is not; a bare `{` nests inside `${…}`.
#[test]
fn brace_lists_after_quoted_expansions() {
    for w in [
        "a\"$(echo \"'\")\"{b,c}",
        "\"$(echo \"}\")\"{b,c}",
        "\"$(echo \")\")\"{b,c}",
        "${x:-\"'\"}{b,c}",
        "\"${x:-a\"b\"c}\"{b,c}",
        "${x:-}}{b,c}",
        "<(echo x){c,d}",
    ] {
        assert!(args(&format!("echo {w}"))[0].braces, "{w}");
    }
    for w in ["\"${x:-\"'\"}\"{b,c}", "${a:-{}{b,c}", "<(echo {a,b})"] {
        assert!(!args(&format!("echo {w}"))[0].braces, "{w}");
    }
}

#[test]
fn word_quoted_glob_and_braces_are_distinct() {
    // Plain unquoted word
    let w = &args("echo plain")[0];
    assert!(!w.quoted && !w.glob && !w.braces && !w.dynamic);

    // Pure glob
    let w = &args("echo *.rs")[0];
    assert!(w.glob && !w.braces && !w.quoted);

    // Pure brace list
    let w = &args("echo {a,b}.rs")[0];
    assert!(!w.glob && w.braces && !w.quoted);

    // Both glob and brace list
    let w = &args("echo *.{md,js}")[0];
    assert!(w.glob && w.braces && !w.quoted);

    // Quoted forms: single, double, ANSI-C, backslash, partial concatenation
    for raw in [
        "'*.rs'",
        "\"*.rs\"",
        "$'a\\nb'",
        "foo\\ bar",
        "\\*",
        "a'b'",
        "'q'{a,b}",
        "\"$HOME\"",
    ] {
        let w = &args(&format!("echo {raw}"))[0];
        assert!(w.quoted, "{raw}: {w:?}");
    }
    // `'q'{a,b}` is both partially quoted and brace-expanding.
    let w = &args("echo 'q'{a,b}")[0];
    assert!(w.quoted && w.braces && !w.glob);

    // Unquoted expansion is not quoted; backslash-newline line continuation is not a quote.
    let w = &args("echo $HOME")[0];
    assert!(w.dynamic && !w.quoted);
    let w = &args("echo foo \\\nbar")[0];
    assert_eq!(w.text, "foo");
    assert!(!w.quoted);
}
