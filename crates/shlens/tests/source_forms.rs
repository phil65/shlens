//! The same command written in other ways: quoted with escapes, continued on the next
//! line, in backticks, behind a keyword, as the code of `eval`. What bash runs is there, or
//! the flow is incomplete. Checked against bash 5.2.

use shlens::Offsets;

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

/// The files `cmd` deletes, run in `/w`; the flow is complete.
#[track_caller]
fn deletes(cmd: &str, files: &[&str]) {
    let flow = shlens::parse_with(cmd, Some("/w"));
    assert!(flow.complete, "{cmd:?}: {}", flow.render());
    assert_eq!(flow.files().deleted, files, "{cmd:?}: {}", flow.render());
}

#[track_caller]
fn incomplete(cmd: &str) {
    let flow = shlens::parse(cmd);
    assert!(!flow.complete, "{cmd:?}: {}", flow.render());
}

// ------------------------------------------------------------------ `$'…'`

#[test]
fn ansi_quotes_are_decoded() {
    for (word, text) in [
        (r"$'a\x62c'", "abc"),
        (r"$'\x{62}'", "b"),
        (r"$'\142\1423'", "bb3"),
        (r"$'\u0062\U00000062'", "bb"),
        (r"$'\n\t\r\e\a\b\f\v'", "\n\t\r\x1b\x07\x08\x0c\x0b"),
        (r"$'\cj\c?\c[\c\\'", "\n\x7f\x1b\x1c"),
        (r#"$'\\\'\"\?'"#, "\\'\"?"),
        // Not an escape: the backslash stays.
        (r"$'\q\xg\8'", r"\q\xg\8"),
        // A NUL ends the string.
        (r"$'a\0b'c", "ac"),
        (r"a$'\x62'c", "abc"),
        ("$'a\\\nb'", "a\\\nb"),
        // No quoting of its own inside `\"…\"`.
        (r#""$'a'""#, "$'a'"),
    ] {
        let cmd = format!("echo {word}");
        assert_eq!(argvs(&cmd), [["echo", text]], "{cmd}");
        assert!(shlens::parse(&cmd).complete, "{cmd}");
    }
    // A character that depends on the locale, bytes that are no text.
    incomplete(r"rm $'\u00e9'");
    incomplete(r"rm $'\xff'");
}

#[test]
fn ansi_quotes_in_code_names_and_after_a_quote() {
    deletes(r"$'\x72m' x", &["/w/x"]);
    deletes(r"rm dat$'\x61'", &["/w/data"]);
    deletes(r"cd $'d\x61ta' && rm x", &["/w/data/x"]);
    deletes(r"bash -c $'echo hi\nrm x'", &["/w/x"]);
    deletes(r"bash -c $'echo \'a\'; rm x'", &["/w/x"]);
    deletes(r"echo $'a\\'; rm x", &["/w/x"]);
    deletes(r"echo $'a\'b'; rm x", &["/w/x"]);
}

// ------------------------------------------------------------------ line continuations

#[test]
fn a_continued_line_is_one_line() {
    for cmd in [
        "r\\\nm x",
        "rm \\\n  x",
        "\\\nrm x",
        "echo $(r\\\nm x)",
        "echo `r\\\nm x`",
        "echo $\\\n(rm x)",
        "bash -c 'r\\\nm x'",
        "bash -c \"r\\\nm x\"",
        "bash <<'E'\nr\\\nm x\nE",
        "cat <<E\n$(r\\\nm x)\nE",
        "cat <<E\nx\\\nE\nE\nrm x",
        "echo a &\\\n& rm x",
        "if true; the\\\nn rm x; fi",
        // A comment is not continued.
        "echo a # b \\\nrm x",
        "echo a \\\n#b\nrm x",
        // Nor what is quoted.
        "echo 'a\\\nb'; rm x",
        "cat <<'E'\nx\\\nE\nrm x",
    ] {
        deletes(cmd, &["/w/x"]);
    }
    deletes("rm da\\\nta", &["/w/data"]);
    deletes("rm \"da\\\nta\"", &["/w/data"]);
    assert_eq!(argvs("echo a\\\n#b"), [["echo", "a#b"]]);
    assert_eq!(argvs("echo 'a\\\nb'"), [["echo", "a\\\nb"]]);
}

#[test]
fn spans_are_positions_in_the_source_as_written() {
    let src = "echo é🎉\\\n \"ö\\\nö\" $'\\x61' && r\\\nm -rf bu\\\nild/ä; echo $(r\\\nm ü)";
    let expected = [
        (
            "echo é🎉\\\n \"ö\\\nö\" $'\\x61'",
            vec!["echo", "é🎉", "öö", "a"],
        ),
        ("r\\\nm -rf bu\\\nild/ä", vec!["rm", "-rf", "build/ä"]),
        ("echo $(r\\\nm ü)", vec!["echo", "$(rm ü)"]),
        ("r\\\nm ü", vec!["rm", "ü"]),
    ];
    let chars: Vec<char> = src.chars().collect();
    let units: Vec<u16> = src.encode_utf16().collect();
    for offsets in [Offsets::Bytes, Offsets::Chars, Offsets::Utf16] {
        let json = shlens::analyze_json(src, None, offsets);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let steps = v["steps"].as_array().unwrap();
        assert_eq!(steps.len(), expected.len());
        for (step, (text, argv)) in steps.iter().zip(&expected) {
            let at = |key: &str| step["span"][key].as_u64().unwrap() as usize;
            let range = at("start")..at("end");
            let slice = match offsets {
                Offsets::Bytes => src[range].to_string(),
                Offsets::Chars => chars[range].iter().collect(),
                _ => String::from_utf16(&units[range]).unwrap(),
            };
            assert_eq!(slice, *text);
            assert_eq!(step["argv"], serde_json::json!(argv));
        }
    }
    // Each word too, also in nested code and behind a continued line.
    let src = "echo a \\\n b; bash -c 'rm \\\n x'; time { ls \\\n y; }";
    let flow = shlens::parse(src);
    let mut stack = vec![&flow.root];
    let mut words = 0;
    while let Some(n) = stack.pop() {
        if let shlens::Node::Command(c) = n {
            for w in c.argv.iter().filter(|w| !w.quoted) {
                assert_eq!(&src[w.span.start..w.span.end], w.text);
                words += 1;
            }
        }
        stack.extend(n.children());
    }
    assert_eq!(words, 10);
}

// ------------------------------------------------------------------ `` `…` `` and `$(…)`

#[test]
fn code_in_backticks_and_expansions_is_read() {
    for cmd in [
        "echo `rm x`",
        "echo \"`rm x`\"",
        "echo `echo \\`rm x\\``",
        "echo \"`echo \\\"a\\\"; rm x`\"",
        "echo ${a:-`rm x`}",
        "echo \"${a:-`rm x`}\"",
        "echo \"${a:-'$(rm x)'}\"",
        "echo ${a/`rm x`/b}",
        "echo ${a#$(rm x)}",
        "export A=\"${a:-`rm x`}\"",
        "cat <<< ${a:-`rm x`}",
        "cat <<E\n`rm x`\nE",
        "echo $(( `rm x` + 1 ))",
    ] {
        deletes(cmd, &["/w/x"]);
    }
    for cmd in ["echo '`rm x`'", "echo ${a:+'$(rm x)'}", "echo \\`rm x\\`"] {
        deletes(cmd, &[]);
    }
    // In an unquoted heredoc `\$` and `` \` `` are the character: here, for the new shell.
    deletes("bash <<E\necho \\$(rm x) \\`rm y\\`\nE", &["/w/x", "/w/y"]);
}

#[test]
fn substitutions_of_a_header_run_in_front_of_the_block() {
    deletes(
        "for f in $(rm x) `rm y`; do rm z; done",
        &["/w/x", "/w/y", "/w/z"],
    );
    deletes(
        "for ((i=$(rm x); i<1; i++)); do rm y; done",
        &["/w/x", "/w/y"],
    );
    deletes(
        "case $(rm x) in `rm y`) rm z;; esac",
        &["/w/x", "/w/y", "/w/z"],
    );
    let cmd = "for f in $(ls); do echo $f; done | wc -l";
    assert_eq!(
        phrases(cmd),
        [
            "read the output of commands",
            "print `$f`",
            "count lines",
            "list the current folder"
        ]
    );
}

// ------------------------------------------------------------------ keywords

#[test]
fn a_keyword_in_front_of_a_block() {
    for (cmd, files) in [
        ("time { cd data; rm x; }", &["/w/data/x"][..]),
        ("time -p { rm x; }; rm y", &["/w/x", "/w/y"]),
        ("time (cd data; rm x); rm y", &["/w/data/x", "/w/y"]),
        ("! { rm x; }", &["/w/x"]),
        ("! (rm x) && rm y", &["/w/x", "/w/y"]),
        ("time ! { rm x; }", &["/w/x"]),
        ("time if true; then rm x; fi", &["/w/x"]),
        ("! while true; do rm x; break; done", &["/w/x"]),
        ("time for i in 1; do rm x; done", &["/w/x"]),
        ("time case a in a) rm x;; esac", &["/w/x"]),
        ("true && time { rm x; } | cat", &["/w/x"]),
        ("f() { time { rm $1; }; }; f x", &["/w/x"]),
        // Its own shell: the directory stays there.
        ("coproc rm x", &["/w/x"]),
        ("coproc { cd data; rm x; }; rm y", &["/w/data/x", "/w/y"]),
        ("coproc NAME { rm x; }", &["/w/x"]),
        ("coproc (rm x)", &["/w/x"]),
    ] {
        deletes(cmd, files);
    }
    let flow = shlens::parse("time { rm x; } > log 2>&1");
    assert_eq!(flow.files().written, ["log"]);
    assert_eq!(
        phrases("time { rm x; }"),
        ["measure how long this takes:", "delete x"]
    );
    // Words, not keywords.
    assert_eq!(argvs("echo time { a"), [["echo", "time", "{", "a"]]);
    assert_eq!(phrases("time rm x"), ["delete x, timed"]);
    incomplete("! ! rm x");
}

#[test]
fn many_keywords_stay_within_the_depth_limit() {
    for cmd in [
        format!("{}rm x{}", "time { ".repeat(300), "; }".repeat(300)),
        format!("{}{{ rm x; }}", "time ".repeat(300)),
        format!("{}{{ rm x; }}", "! ".repeat(300)),
        format!("{}rm x", "eval ".repeat(300)),
    ] {
        let flow = shlens::parse(&cmd);
        assert!(
            flow.files().deleted == ["x"] || !flow.complete,
            "{}",
            &cmd[..12]
        );
        flow.render();
        flow.mermaid();
        serde_json::from_str::<shlens::Flow>(&serde_json::to_string(&flow).unwrap()).unwrap();
    }
}

// ------------------------------------------------------------------ redirects

#[test]
fn files_opened_on_other_descriptors() {
    assert_eq!(
        phrases("mytool 3> f 4< g"),
        [
            "run `mytool`, opening f for writing (descriptor 3), opening g for reading \
             (descriptor 4)"
        ]
    );
    let f = shlens::parse_with("exec 3> out 4< in; echo hi >&3", Some("/w")).files();
    assert_eq!(f.written, ["/w/out"]);
    assert_eq!(f.read, ["/w/in"]);
    let f = shlens::parse_with("while read l; do echo $l; done 3< in", Some("/w")).files();
    assert_eq!(f.read, ["/w/in"]);
    assert_eq!(
        phrases("echo a > f > g"),
        ["write `a` to g, also emptying f"]
    );
}

#[test]
fn a_redirect_alone_reads_its_file() {
    assert_eq!(phrases("x=$(< in)"), ["set x", "read in"]);
    let f = shlens::parse_with("x=$(< in)", Some("/w")).files();
    assert_eq!(f.read, ["/w/in"]);
}

// ------------------------------------------------------------------ code in arguments

#[test]
fn the_code_of_eval_and_trap() {
    deletes("eval rm x", &["/w/x"]);
    deletes("eval 'rm x;' rm y", &["/w/x", "/w/y"]);
    deletes("builtin eval 'rm x'", &["/w/x"]);
    assert_eq!(phrases("eval 'rm x'"), ["run in this shell:", "delete x"]);
    // It may leave this shell in another directory.
    let f = shlens::parse_with("eval 'cd a'; rm x", Some("/w")).files();
    assert_eq!(f.deleted, ["$PWD/x"]);
    // Runs later, wherever the shell is then.
    let f = shlens::parse_with("trap 'rm x' EXIT; cd a", Some("/w")).files();
    assert_eq!(f.deleted, ["$PWD/x"]);
    assert_eq!(
        phrases("trap 'rm x' EXIT"),
        ["when the shell ends or gets a signal:", "delete x"]
    );
    for (cmd, phrase) in [
        ("trap - EXIT", "reset the handler of EXIT"),
        ("trap '' INT", "ignore INT"),
        ("trap -p", "list the signal handlers"),
        ("trap 2", "reset the handler of 2"),
    ] {
        assert_eq!(phrases(cmd), [phrase], "{cmd}");
        assert!(shlens::parse(cmd).complete, "{cmd}");
    }
    incomplete("eval \"$CMD\"");
    incomplete("trap \"$CMD\" EXIT");
    incomplete("f() { rm x; }; trap f EXIT");
    incomplete("eval 'f() { rm x; }'; f");
}

#[test]
fn code_only_known_at_runtime() {
    for cmd in [
        "bash -c \"$CMD\"",
        "bash -c \"echo hi; rm $X\"",
        "bash <<E\nrm $X\nE",
        "su -c \"$CMD\"",
        "ssh web1 \"$CMD\"",
        ". /dev/stdin <<< 'rm x'",
        "ksh -c 'rm x'",
    ] {
        incomplete(cmd);
    }
    deletes("bash /dev/stdin <<< 'rm x'", &["/w/x"]);
}

#[test]
fn inputs_that_become_code() {
    for cmd in [
        "ls | xargs -I{} bash -c '{}'",
        "ls | xargs -I% sh -c %",
        "ls | xargs -i sh -c ' {} '",
    ] {
        incomplete(cmd);
        assert_eq!(phrases(cmd)[1], "run each input as shell code", "{cmd}");
        assert!(shlens::parse(cmd).files().read.is_empty(), "{cmd}");
    }
    incomplete("ls | xargs -I{} sh -c 'rm {}'");
    incomplete("find . -exec sh -c '{}' \\;");
    incomplete("find . -exec sh -c 'rm {}' \\;");
    incomplete("fd -x sh -c 'rm {}'");
    // As an argument it is no code.
    let flow = shlens::parse("ls | xargs -I{} sh -c 'rm \"$1\"' _ {}");
    assert!(flow.complete);
}

// ------------------------------------------------------------------ characters

#[test]
fn text_output_shows_control_characters() {
    let cmd = "rm a\u{1b}[2Kb c\u{202e}d; rm e\u{9b}f 'g\rh' i\u{2028}j";
    let flow = shlens::parse(cmd);
    let acts = |c: char| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    for text in [flow.render(), flow.summary(), flow.mermaid()] {
        assert!(!text.contains(acts), "{text:?}");
    }
    let tree = flow.render();
    for shown in ["a\\x1b[2Kb", "c\\u{202e}d", "e\\u{9b}f", "i\\u{2028}j"] {
        assert!(tree.contains(shown), "{tree}");
        assert!(flow.summary().contains(shown), "{}", flow.summary());
    }
    // The data keeps them.
    assert_eq!(flow.source, cmd);
    assert_eq!(flow.steps()[0].argv[2], "c\u{202e}d");
    assert!(flow.files().deleted.contains(&"g\rh".to_string()));
    // Other text is as it was.
    assert_eq!(shlens::parse("rm ä🎉").render(), "① delete ä🎉\n");
}

#[test]
fn every_prefix_of_these_forms_is_read() {
    for cmd in [
        "time { r\\\nm $'\\x61\\'' `echo \\`b\\``; } && coproc N { eval 'rm y'; }",
        "case `a` in $(b)) ! ( x 3< f );; esac; trap 'rm \\\n x' EXIT",
        "cat <<E\n\\$ `a \\\n b` $(c\\\n)\nE\nfor ((i=`d`;;)); do time [[ -e f ]]; done",
    ] {
        for (i, _) in cmd.char_indices() {
            let flow = shlens::parse(&cmd[..i]);
            flow.render();
            flow.files();
            flow.graph();
        }
    }
}
