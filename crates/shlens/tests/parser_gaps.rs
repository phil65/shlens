//! Parser gaps: redirects of blocks, nested code and quoted words (each checked against
//! bash 5.3).

use shlens::Files;

fn files(cmd: &str) -> Files {
    shlens::parse(cmd).files()
}

fn files_in(cmd: &str, cwd: &str) -> Files {
    shlens::parse_with(cmd, Some(cwd)).files()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

// ------------------------------------------------ a block with several redirects

#[test]
fn a_block_with_two_output_redirects_creates_both_files() {
    // bash opens (and empties) f, then g, and the block writes to g.
    for cmd in [
        "{ a; } > f > g",
        "( a ) > f > g",
        "for i in 1 2; do a; done > f > g",
        "while read l; do a; done > f > g",
        "if a; then b; fi > f >> g",
        "case x in x) a;; esac > f > g",
        "{ a; b; } > f > g",
    ] {
        let f = files(cmd);
        assert_eq!(sorted(f.written), ["f", "g"], "{cmd}");
        assert!(f.read.is_empty(), "{cmd}");
    }
}

#[test]
fn a_block_with_input_output_and_errors_lists_each() {
    let f = files("{ a; } < notes.txt > out.txt 2> err.txt");
    assert_eq!(f.read, ["notes.txt"]);
    assert_eq!(sorted(f.written), ["err.txt", "out.txt"]);
    let f = files("{ a; } > out.txt 2> err.txt 2> err2.txt");
    assert_eq!(sorted(f.written), ["err.txt", "err2.txt", "out.txt"]);
}

#[test]
fn a_block_whose_output_goes_nowhere_still_creates_its_files() {
    let f = files("{ a; } > f > /dev/null");
    assert_eq!(f.written, ["f"]);
    let steps = shlens::parse("{ a; } > f > /dev/null").steps();
    assert!(steps[0].op.is_some());
}

#[test]
fn a_block_that_deletes_keeps_what_it_deletes_apart() {
    let f = files("{ rm old.txt; } > f > g");
    assert_eq!(f.deleted, ["old.txt"]);
    assert_eq!(sorted(f.written), ["f", "g"]);
}

#[test]
fn the_steps_of_a_block_say_where_the_output_goes() {
    let steps = shlens::parse("{ a; b; } > f > g").steps();
    let phrases: Vec<&str> = steps.iter().map(|s| s.phrase.as_str()).collect();
    assert_eq!(
        phrases,
        ["run `a`, save to g, also emptying f", "run `b`, save to g"]
    );
}

#[test]
fn nested_blocks_with_several_redirects() {
    let f = files("{ { a; } > f > g; } > h > i");
    assert_eq!(sorted(f.written), ["f", "g", "h", "i"]);
}

// ------------------------------------------------ outer redirects and an inner `cd`

#[test]
fn the_redirect_of_a_nested_shell_is_opened_before_its_cd() {
    for cmd in [
        "sh -c 'cd /x && ls' > out.txt",
        "bash -c 'cd /x && ls' > out.txt",
        "( cd /x && ls ) > out.txt",
        "{ cd /x; ls; } > out.txt",
        "{ cd /x && ls; } > out.txt",
        "if cd /x; then ls; fi > out.txt",
        "while cd /x; do ls; done > out.txt",
        "for d in a; do cd /x; ls; done > out.txt",
        "xargs sh -c 'cd /x && ls' > out.txt",
        "timeout 5 sh -c 'cd /x && ls' > out.txt",
        "eval 'cd /x && ls' > out.txt",
        "find . -exec sh -c 'cd /x && ls' \\; > out.txt",
        "ssh web1 'cd /x && ls' > out.txt",
    ] {
        let f = files_in(cmd, "/w");
        assert_eq!(f.written, ["/w/out.txt"], "{cmd}");
    }
}

#[test]
fn the_redirect_of_a_block_is_opened_where_the_block_starts() {
    let f = files_in("cd build && { cd /x; ls; } > out.txt", "/w");
    assert_eq!(f.written, ["/w/build/out.txt"]);
    let f = files_in("{ cd /x; ls; } > out.txt; cat out.txt", "/w");
    assert_eq!(f.written, ["/w/out.txt"]);
    assert_eq!(f.read, ["/x/out.txt"]);
}

#[test]
fn errors_and_input_of_a_block_are_opened_where_it_starts() {
    let f = files_in("{ cd /x; cat; } < notes.txt", "/w");
    assert_eq!(f.read, ["/w/notes.txt"]);
    let f = files_in("{ cd /x; a; } 2> err.txt", "/w");
    assert_eq!(f.written, ["/w/err.txt"]);
    let f = files_in("sh -c 'cd /x; cat' < notes.txt", "/w");
    assert_eq!(f.read, ["/w/notes.txt"]);
}

#[test]
fn an_inner_redirect_still_follows_the_inner_cd() {
    let f = files_in("{ cd /x; ls > list.txt; } > out.txt", "/w");
    assert_eq!(sorted(f.written), ["/w/out.txt", "/x/list.txt"]);
    let f = files_in("sh -c 'cd /x && cat < notes.txt' > out.txt", "/w");
    assert_eq!(f.read, ["/x/notes.txt"]);
    assert_eq!(f.written, ["/w/out.txt"]);
}

// ------------------------------------------------ assignments with a redirect only

fn complete(cmd: &str) -> bool {
    shlens::parse(cmd).complete
}

#[test]
fn an_assignment_with_a_redirect_in_nested_code_is_complete() {
    // bash sets P and creates f.
    for cmd in [
        "sh -c 'P=new > f'",
        "bash -c 'P=new > f; echo $P'",
        "sh -c 'a && P=new > f'",
        "sh -c 'a | P=new > f'",
        "sh -c 'P=new > f\necho done'",
        "ssh web1 'P=new > f'",
        "cat <<EOF; P=new > f\nx\nEOF",
    ] {
        assert!(complete(cmd), "{cmd}");
        let flow = shlens::parse(cmd);
        let steps = flow.steps();
        assert!(
            steps
                .iter()
                .any(|s| s.phrase.starts_with("set P, save to f")),
            "{cmd}: {:?}",
            steps.iter().map(|s| &s.phrase).collect::<Vec<_>>()
        );
    }
    assert_eq!(files("sh -c 'P=new > f'").written, ["f"]);
}

// ------------------------------------------------ `0<` in nested code

fn phrases(cmd: &str) -> Vec<String> {
    shlens::parse(cmd)
        .steps()
        .iter()
        .map(|s| s.phrase.clone())
        .collect()
}

#[test]
fn a_descriptor_before_a_redirect_in_nested_code() {
    // Each nested code reads as the same code at the top level.
    for (nested, plain) in [
        (r#"sh -c "cat 0< \"notes.txt\"""#, "cat 0< notes.txt"),
        (r#"sh -c "cat 0<<<\"x\"""#, "cat 0<<<x"),
        (r#"sh -c "cat 0<&3 \"-\"""#, "cat 0<&3 -"),
        (
            r#"sh -c "wc -l 0< \"notes.txt\" | sort""#,
            "wc -l 0< notes.txt | sort",
        ),
        (
            r#"sh -c "a && cat 0< \"notes.txt\"""#,
            "a && cat 0< notes.txt",
        ),
        ("sh -c \"cat 0<<\\\"E\\\"\nx\nE\"", "cat 0<<\"E\"\nx\nE"),
    ] {
        let inner = phrases(nested);
        assert_eq!(inner[1..], phrases(plain), "{nested}");
    }
    assert_eq!(files(r#"sh -c "cat 0< \"notes.txt\"""#).read, ["notes.txt"]);
}

#[test]
fn a_descriptor_before_a_redirect_in_the_words_ssh_joins() {
    // The remote shell reads `cat 0< notes.txt`: notes.txt there is the input.
    assert_eq!(
        phrases(r"ssh web1 cat 0\< notes.txt"),
        ["run on `web1`:", "show notes.txt, on `web1`"]
    );
}

#[test]
fn digits_apart_from_a_redirect_stay_arguments_in_nested_code() {
    for (nested, plain) in [
        (r#"sh -c "echo 0 < \"notes.txt\"""#, "echo 0 < notes.txt"),
        (r#"sh -c "head -n 5 \"notes.txt\"""#, "head -n 5 notes.txt"),
        (r#"sh -c "echo a0< \"notes.txt\"""#, "echo a0< notes.txt"),
        (
            r#"sh -c "echo \"a\"0< \"notes.txt\"""#,
            r#"echo "a"0< notes.txt"#,
        ),
        (r#"sh -c "X=0< \"notes.txt\" cat""#, "X=0< notes.txt cat"),
    ] {
        let inner = phrases(nested);
        assert_eq!(inner[1..], phrases(plain), "{nested}");
    }
}

// ------------------------------------------------ words tree-sitter can't parse

/// Whether the command whose text starts with `start` is unknown: no operation, or one
/// that only names the files of its redirects.
fn unknown_step(cmd: &str, start: &str) -> shlens::Step {
    let steps = shlens::parse(cmd).steps();
    let step = steps
        .iter()
        .find(|s| s.text.contains(start))
        .unwrap_or_else(|| panic!("{cmd}: no step {start}"));
    assert!(
        step.op
            .as_ref()
            .is_none_or(|o| o.category == shlens::Category::Other),
        "{cmd}: {:?}",
        step.op
    );
    step.clone()
}

#[test]
fn a_command_with_a_word_that_does_not_parse_is_unknown() {
    for cmd in [
        "cp a ${x#{}{b,c}",
        "rm a ${x#{} b",
        "a && cp a ${x#{}{b,c}",
        "cp a ${x#{}{b,c} | b",
        "cp a ${x#{}{b,c} && b",
        "cat \"notes.txt",
        "echo $((1 +",
        "sudo rm a ${x#{}{b,c}",
    ] {
        let flow = shlens::parse(cmd);
        assert!(!flow.complete, "{cmd}");
        let name = cmd.trim_start_matches("a && ").trim_start_matches("{ ");
        let name = name.trim_start_matches("sudo ");
        unknown_step(cmd, &name[..3]);
        let f = flow.files();
        assert!(f.read.is_empty() && f.deleted.is_empty(), "{cmd}: {f:?}");
    }
}

#[test]
fn a_cd_with_a_word_that_does_not_parse_leaves_the_directory_unknown() {
    let flow = shlens::parse("cd ${x#{}{b,c}; ls; cat notes.txt");
    let steps = flow.steps();
    unknown_step(&flow.source, "cd");
    let ls = steps.iter().find(|s| s.text == "ls").unwrap();
    assert_ne!(ls.cwd, None);
    assert_ne!(ls.cwd.as_deref(), Some("~"));
    assert_ne!(flow.files().read, ["notes.txt"]);
}

#[test]
fn an_assignment_with_a_word_that_does_not_parse_has_no_value() {
    for cmd in [
        "X=notes${x#{}{b,c}; cat $X",
        "export X=notes${x#{}{b,c}; cat $X",
        "local X=notes${x#{}{b,c}; cat $X",
    ] {
        let f = files(cmd);
        assert_ne!(f.read, ["notes"], "{cmd}");
    }
}

#[test]
fn a_redirect_target_that_does_not_parse_is_no_known_file() {
    let flow = shlens::parse("cat notes.txt > out${x#{}{b,c}");
    let step = unknown_step(&flow.source, "cat");
    let written = flow.files().written;
    assert!(!written.contains(&"out".to_string()), "{written:?}");
    assert!(
        step.phrase.starts_with("run `cat notes.txt`"),
        "{}",
        step.phrase
    );
    // The rest of the word is written as it is: dynamic.
    let flow = shlens::parse("{ a; } > out${x#{}{b,c}");
    assert!(!flow.files().written.contains(&"out".to_string()));
}

#[test]
fn the_redirects_of_an_unknown_command_still_count() {
    let flow = shlens::parse("cat > f ${x#{}{b,c}");
    unknown_step(&flow.source, "cat");
    assert_eq!(flow.files().written, ["f"]);
}

#[test]
fn errors_elsewhere_leave_a_command_alone() {
    // An error in nested code is that code's; one on the next line or after `;` is a
    // statement of its own.
    assert_eq!(
        phrases("cat notes.txt; echo $((1 +"),
        ["show notes.txt", "run `echo`", "(could not parse `$((1 +`)"]
    );
    assert_eq!(phrases("cat notes.txt\n)")[0], "show notes.txt");
    assert_eq!(phrases("P=new > f; b"), ["set P, save to f", "run `b`"]);
    assert!(shlens::parse("P=new > f; b").complete);
    let steps = phrases("echo $(cat notes.txt; ls ${x#{}{b,c})");
    assert!(steps.iter().any(|s| s.starts_with("show ")), "{steps:?}");
}

// ------------------------------------------------ code the shell makes several words of

#[test]
fn interpreter_code_the_shell_may_split_is_not_known() {
    // `python -c *.py`: the code is the first file the glob matches, the rest are the
    // program's arguments; `{a,b}` is two words. As for `flock lk -c *.py`.
    for cmd in [
        "python -c *.py",
        "python3 -c {a,b}",
        "node -e *.js more",
        "perl -e x{a,b}",
        "ruby -e *.rb",
        "perl -e 'print 1' -e *.pl",
        "sh -c *.sh",
        "bash -c {a,b}",
    ] {
        let flow = shlens::parse(cmd);
        let steps = flow.steps();
        assert_eq!(steps.len(), 1, "{cmd}");
        assert!(steps[0].op.is_none(), "{cmd}: {:?}", steps[0].op);
        assert!(steps[0].embedded.is_none(), "{cmd}");
    }
}

#[test]
fn interpreter_code_in_one_word_is_still_known() {
    for (cmd, phrase) in [
        ("python -c 'print(1)'", "run Python: `print(1)`"),
        ("python -c \"$CODE\" more", "run Python: `$CODE`"),
        // A variable is one word, as everywhere in shlens (and for `sh -c $CODE`).
        ("node -e $CODE", "run JavaScript: `$CODE`"),
        ("python -c '*.py'", "run Python: `*.py`"),
        // After the code, python's arguments (a second `-c` too).
        ("python -c 'import x' -c *.py", "run Python: `import x`"),
    ] {
        assert_eq!(phrases(cmd), [phrase], "{cmd}");
    }
}

// ------------------------------------------------ a quoted `~`

fn cwds(cmd: &str, base: &str) -> Vec<Option<String>> {
    shlens::parse_with(cmd, Some(base))
        .steps()
        .iter()
        .map(|s| s.cwd.clone())
        .collect()
}

#[test]
fn a_quoted_tilde_is_a_folder_named_so() {
    // bash expands `~` only unquoted at the start of a word (and of its tilde prefix).
    for (cmd, dir) in [
        ("cd '~' && ls", "/w/~"),
        ("cd \"~/x\" && ls", "/w/~/x"),
        ("cd \\~ && ls", "/w/~"),
        ("cd ~\"/x\" && ls", "/w/~/x"),
        ("pushd '~' && ls", "/w/~"),
        ("cd ~ && ls", "~"),
        ("cd ~/x && ls", "~/x"),
        ("cd ~/\"x\" && ls", "~/x"),
        ("D=~/x; cd $D && ls", "~/x"),
    ] {
        assert_eq!(
            cwds(cmd, "/w").last().unwrap().as_deref(),
            Some(dir),
            "{cmd}"
        );
    }
}

#[test]
fn a_quoted_tilde_relative_to_the_start() {
    let flow = shlens::parse("cd '~' && cat notes.txt");
    assert_eq!(flow.files().read, ["./~/notes.txt"]);
    assert_eq!(flow.steps()[1].cwd.as_deref(), Some("./~"));
    let flow = shlens::parse("cd '~' && cd x && cat notes.txt");
    assert_eq!(flow.files().read, ["./~/x/notes.txt"]);
}

#[test]
fn a_quoted_tilde_in_a_file_operand_or_redirect() {
    let f = files("cat '~/notes.txt'");
    assert_eq!(f.read, ["./~/notes.txt"]);
    let f = files("cat ~/notes.txt");
    assert_eq!(f.read, ["~/notes.txt"]);
    let f = files("echo hi > '~/out.txt'");
    assert_eq!(f.written, ["./~/out.txt"]);
    let f = files("echo hi > ~/out.txt");
    assert_eq!(f.written, ["~/out.txt"]);
    let f = files("sort < \"~/notes.txt\"");
    assert_eq!(f.read, ["./~/notes.txt"]);
    let f = files_in("cp \\~/a.txt ~/b.txt", "/w");
    assert_eq!(f.read, ["/w/~/a.txt"]);
    assert_eq!(f.written, ["~/b.txt"]);
    // The text of an argument stays the text.
    assert_eq!(phrases("echo '~'"), ["print `~`"]);
}

#[test]
fn a_quoted_tilde_for_z_is_no_home() {
    let steps = shlens::parse("z '~' && ls").steps();
    assert!(!steps[0].phrase.contains("go to ~"), "{}", steps[0].phrase);
    assert_eq!(steps[1].cwd.as_deref(), Some("$PWD"));
}

#[test]
fn a_tilde_in_nested_code_is_read_from_its_own_text() {
    // The code has escapes: its words don't map onto the source.
    for (cmd, dir) in [
        (r#"sh -c "cd \"~\" && ls""#, "/w/~"),
        (r#"sh -c "cd ~ && ls \"x\"""#, "~"),
    ] {
        assert_eq!(
            cwds(cmd, "/w").last().unwrap().as_deref(),
            Some(dir),
            "{cmd}"
        );
    }
}

// ------------------------------------------------ the size of `find -exec find -exec …`

#[test]
fn nested_find_exec_is_bounded_in_size() {
    // Each level copies the rest of the line: without a budget 5,000 of them made
    // 180 MB of JSON. They count against the budget of `fd -x` and `ssh`; past it a
    // command is described, not its steps, and the flow is incomplete.
    for cmd in [
        format!("{}x", "find . -exec ".repeat(5000)),
        format!("{}x", "find . -execdir ".repeat(5000)),
        format!("{}x", "find . -ok ".repeat(5000)),
        format!("{}x", "fd -x ".repeat(5000)),
    ] {
        let start = std::time::Instant::now();
        let json = shlens::analyze_json(&cmd, None, shlens::Offsets::Bytes);
        assert!(
            json.len() < 16 << 20,
            "{}: {} bytes",
            &cmd[..20],
            json.len()
        );
        assert!(start.elapsed().as_secs() < 20, "{}", &cmd[..20]);
        assert!(!shlens::parse(&cmd).complete, "{}", &cmd[..20]);
    }
    // A few levels are read in full.
    let flow = shlens::parse(r"find . -exec sh -c 'fd -x rm' \;");
    assert!(flow.complete);
    let phrases: Vec<String> = flow.steps().iter().map(|s| s.phrase.clone()).collect();
    assert_eq!(phrases.len(), 4, "{phrases:?}");
}

// ------------------------------------------------ review findings

#[test]
fn a_brace_list_with_rooted_words_is_no_folder_under_the_current_one() {
    // bash expands the braces, then the `~` of each word.
    for (cmd, deleted) in [
        ("rm -rf {~/a,~/b}", "{~/a,~/b}"),
        ("rm {foo,~/secret}", "{/w/foo,~/secret}"),
        ("rm {/etc/a,b}", "{/etc/a,/w/b}"),
        ("rm {,b}/f", "{/f,/w/b/f}"),
        ("cd sub && rm {~/a,b}", "{~/a,/w/sub/b}"),
        // No brace list: as before.
        ("rm x/{~/a,b}", "/w/x/{~/a,b}"),
        ("rm '{~/a,b}'", "/w/{~/a,b}"),
        ("rm ~{a,/b}/f", "~{a,/b}/f"),
    ] {
        assert_eq!(files_in(cmd, "/w").deleted, [deleted], "{cmd}");
    }
    // The `~` of a variable's value is in front of the braces.
    assert_eq!(
        files_in("D=~/d; cat $D/{a,b}.py", "/w").read,
        ["~/d/{a,b}.py"]
    );
    let f = files_in("rm -rf {~/a,~/b}/*.log", "/w");
    assert_eq!(f.deleted, ["{~/a/*.log,~/b/*.log}"]);
    let f = files_in("find {~/a,b} -name '*.log' -delete", "/w");
    assert_eq!(f.deleted_matching[0].resolved, "{~/a,/w/b}", "{f:?}");
}

#[test]
fn a_brace_list_with_a_quoted_tilde_is_not_followed() {
    // `~{'',/sub}/file` is `./~/file` and `$HOME/sub/file`; `{'~/a',b}` is `./~/a`, `b`.
    for cmd in ["rm ~{'',/sub}/file", "rm {'~/a',b}", "rm {\"~\"/a,~/b}"] {
        let flow = shlens::parse_with(cmd, Some("/w"));
        assert!(flow.steps()[0].op.is_none(), "{cmd}");
        assert!(flow.files().deleted.is_empty(), "{cmd}");
    }
}

#[test]
fn a_loop_whose_condition_runs_no_command_opens_its_redirects_where_it_starts() {
    for cmd in [
        "cd /tmp; while f() { :; }; do echo hi; done > f > g",
        "cd /tmp; while (( i++ < 3 )); do echo \"$i\"; done > f > g",
        "cd /tmp; until f() { :; }; do echo hi; done > f > g",
    ] {
        assert_eq!(sorted(files(cmd).written), ["/tmp/f", "/tmp/g"], "{cmd}");
    }
}

#[test]
fn deletes_inside_redirected_blocks_keep_their_redirects_written() {
    for (cmd, written) in [
        ("cd /a; { cd /b; rm x; } > out.txt", vec!["/a/out.txt"]),
        ("{ rm x; } > f > g", vec!["f", "g"]),
        ("{ rm x | cat; } > out.txt", vec!["out.txt"]),
    ] {
        let f = files(cmd);
        assert_eq!(sorted(f.written.clone()), written, "{cmd}");
        assert_eq!(f.deleted.len(), 1, "{cmd}: {f:?}");
        assert!(f.deleted[0].ends_with('x'), "{cmd}: {f:?}");
    }
}

#[test]
fn nested_code_past_the_budget_leaves_the_flow_incomplete() {
    // More than 64 KiB of nested text before: what the last one runs is not read.
    let long = "x".repeat(70 << 10);
    for cmd in [
        format!(r"ssh web1 'echo {long}'; find / -exec rm -rf {{}} \;"),
        format!("ssh web1 'echo {long}'"),
        format!("fd -x echo {long}"),
        format!(r"find . -exec echo {long} \;"),
    ] {
        let flow = shlens::parse(&cmd);
        assert!(!flow.complete, "{}", &cmd[..30]);
    }
    let flow = shlens::parse(&format!(
        r"ssh web1 'echo {long}'; find / -exec rm -rf {{}} \;"
    ));
    let find = flow
        .steps()
        .into_iter()
        .find(|s| s.argv[0] == "find")
        .unwrap();
    assert!(!find.phrase.contains("rm"), "{}", find.phrase);
}

#[test]
fn a_quoted_and_an_unquoted_tilde_of_the_same_text() {
    let f = files_in("mv '~/a' ~/a", "/w");
    assert_eq!(f.deleted, ["/w/~/a"]);
    assert_eq!(f.written, ["~/a"]);
    let f = files_in("cp ~/secret '~/secret'", "/w");
    assert_eq!(f.read, ["~/secret"]);
    assert_eq!(f.written, ["/w/~/secret"]);
    // A word after a redirect's target is an argument too.
    let f = files_in("rm > log '~/notes.txt'", "/w");
    assert_eq!(f.deleted, ["/w/~/notes.txt"]);
    // Handlers that resolve their words in a folder of their own.
    assert_eq!(
        files_in("git -C /repo add '~/notes.txt'", "/w").read,
        ["/repo/~/notes.txt"]
    );
    assert_eq!(
        files_in("fd --base-directory /b x '~/d'", "/w").read,
        ["/b/~/d"]
    );
}

#[test]
fn a_tilde_after_an_expansion_is_not_the_home_folder() {
    // bash expands a `~` only at the start of the word as written.
    let flow = shlens::parse_with("X=\"\"; rm \"$X\"~/file", Some("/w"));
    let f = flow.files();
    assert!(f.deleted.is_empty(), "{f:?}");
    assert_eq!(
        cwds("X=\"\"; cd \"$X\"~ && ls", "/w")
            .last()
            .unwrap()
            .as_deref(),
        Some("$PWD")
    );
    // The value of a variable set to the home folder is that.
    assert_eq!(files_in("D=~/x; rm \"$D\"/f", "/w").deleted, ["~/x/f"]);
    assert_eq!(
        files_in("rm \"\"$HOME/important", "/w").deleted,
        ["$HOME/important"]
    );
    assert_eq!(files_in("rm ''~/x", "/w").deleted, ["/w/~/x"]);
}

#[test]
fn the_file_xargs_reads_its_words_from() {
    // Without a starting folder too: one `sub`, not two.
    assert_eq!(
        files("cd sub; xargs -a list.txt cat").read,
        ["sub/list.txt"]
    );
    assert_eq!(
        files("cd sub; xargs -a list.txt -I{} cat").read,
        ["sub/list.txt"]
    );
    assert_eq!(
        files("cd sub; env -C sub2 xargs -a list.txt -I{} cat").read,
        ["sub/sub2/list.txt"]
    );
}

#[test]
fn a_tilde_in_the_folder_of_a_wrapper() {
    assert_eq!(files("env -C '~' cat notes.txt").read, ["./~/notes.txt"]);
    assert_eq!(
        files_in("env -C '~' cat notes.txt", "/w").read,
        ["/w/~/notes.txt"]
    );
    assert_eq!(
        files_in("env -C ~ cat notes.txt", "/w").read,
        ["~/notes.txt"]
    );
    assert_eq!(
        files_in("sudo -D '~' cat notes.txt", "/w").read,
        ["/w/~/notes.txt"]
    );
    assert_eq!(
        files_in("uv run --directory '~' python x.py", "/w").read,
        ["/w/~/x.py"]
    );
    // The wrapper opens its file before the next one changes the folder.
    assert_eq!(
        files_in("/usr/bin/time -o '~/out' env -C /sub ls", "/w").written,
        ["/w/~/out"]
    );
}

#[test]
fn a_descriptor_in_front_of_a_command_or_alone() {
    // bash: `0> out.txt` creates out.txt; `0< f cat` reads f.
    let flow = shlens::parse("sh -c '0> out.txt'");
    assert_eq!(flow.files().written, ["out.txt"]);
    assert_eq!(files("sh -c '0< f cat'").read, ["f"]);
    assert_eq!(phrases("sh -c '0< f cat'")[1], "show f");
}

#[test]
fn tilde_user_parent_is_not_popped() {
    assert_eq!(files_in("rm -rf ~alice/..", "/repo").deleted, ["~alice/.."]);
    assert_eq!(
        files_in("cat ~alice/../secrets", "/repo").read,
        ["~alice/../secrets"]
    );
    assert_eq!(
        files_in("cd ~alice && rm -rf ../foo", "/repo").deleted,
        ["~alice/../foo"]
    );
    assert_eq!(
        files_in("env -C ~alice rm ../foo", "/repo").deleted,
        ["~alice/../foo"]
    );
    // A literal folder named `~` is popped normally by `..`.
    assert_eq!(
        files_in("cd '~' && rm ../foo", "/repo").deleted,
        ["/repo/foo"]
    );
}

#[test]
fn cd_pushd_popd_options_and_stack() {
    // `cd -- -dir`, flags, `--`, `-- -`
    assert_eq!(
        files_in("cd -- -dir && rm x", "/repo").deleted,
        ["/repo/-dir/x"]
    );
    assert_eq!(phrases("cd -- -dir && rm x"), ["go to -dir", "delete x"]);
    assert_eq!(
        files_in("cd -LP sub && rm x", "/repo").deleted,
        ["/repo/sub/x"]
    );
    assert_eq!(
        files_in("cd sub && cd -- - && rm x", "/repo").deleted,
        ["/repo/x"]
    );
    assert_eq!(files_in("cd -- && rm x", "/repo").deleted, ["~/x"]);
    assert_eq!(files_in("cd -z sub && rm x", "/repo").deleted, ["$PWD/x"]);

    // `pushd -n`, `+N` / `-N`, bare swap, `--`
    assert_eq!(
        files_in("pushd -n sub && rm x", "/repo").deleted,
        ["/repo/x"]
    );
    assert_eq!(phrases("pushd -n sub"), ["add sub to the folder stack"]);
    assert_eq!(
        files_in("pushd -n sub && popd && rm x", "/repo").deleted,
        ["/repo/sub/x"]
    );
    assert_eq!(files_in("pushd +1 && rm x", "/repo").deleted, ["$PWD/x"]);
    assert_eq!(files_in("pushd -1 && rm x", "/repo").deleted, ["$PWD/x"]);
    assert_eq!(files_in("pushd -0 && rm x", "/repo").deleted, ["$PWD/x"]);
    assert_eq!(files_in("pushd +0 && rm x", "/repo").deleted, ["/repo/x"]);
    assert_eq!(phrases("pushd +1"), ["rotate the folder stack"]);
    assert_eq!(phrases("pushd -1"), ["rotate the folder stack"]);
    assert_eq!(
        files_in("pushd a && pushd && rm x", "/repo").deleted,
        ["/repo/x"]
    );
    assert_eq!(
        phrases("pushd a && pushd")[1],
        "swap the top two folders on the stack"
    );
    assert_eq!(files_in("pushd && rm x", "/repo").deleted, ["$PWD/x"]);
    assert_eq!(
        files_in("pushd a && pushd b && pushd +1 && rm x", "/repo").deleted,
        ["/repo/a/x"]
    );
    assert_eq!(
        files_in("pushd a && pushd b && pushd -0 && rm x", "/repo").deleted,
        ["/repo/x"]
    );
    assert_eq!(
        files_in("pushd -- -dir && rm x", "/repo").deleted,
        ["/repo/-dir/x"]
    );
    assert_eq!(
        files_in("pushd -- +1 && rm x", "/repo").deleted,
        ["/repo/+1/x"]
    );

    // `popd -n`, `+N`, `-N`
    assert_eq!(
        files_in("pushd a && popd -n && rm x", "/repo").deleted,
        ["/repo/a/x"]
    );
    assert_eq!(
        files_in("pushd a && popd +1 && rm x", "/repo").deleted,
        ["/repo/a/x"]
    );
    assert_eq!(
        files_in("pushd a && popd +0 && rm x", "/repo").deleted,
        ["/repo/x"]
    );
    assert_eq!(
        files_in("pushd a && popd -0 && rm x", "/repo").deleted,
        ["/repo/a/x"]
    );
    assert_eq!(
        files_in("pushd a && popd -1 && rm x", "/repo").deleted,
        ["/repo/x"]
    );
    assert_eq!(
        files_in("pushd a && pushd b && popd -1 && rm x", "/repo").deleted,
        ["/repo/a/b/x"]
    );
    assert_eq!(
        files_in("pushd a && pushd b && popd -1 && popd && rm x", "/repo").deleted,
        ["/repo/x"]
    );
    assert_eq!(files_in("popd && rm x", "/repo").deleted, ["$PWD/x"]);
    assert_eq!(files_in("popd +1 && rm x", "/repo").deleted, ["/repo/x"]);
    assert_eq!(files_in("popd -0 && rm x", "/repo").deleted, ["/repo/x"]);
    assert_eq!(files_in("popd -1 && rm x", "/repo").deleted, ["$PWD/x"]);
    assert_eq!(
        phrases("popd -n"),
        ["remove an entry from the folder stack"]
    );
    assert_eq!(
        phrases("popd +1"),
        ["remove an entry from the folder stack"]
    );
}
