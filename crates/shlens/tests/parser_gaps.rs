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
    assert_eq!(phrases, ["run `a`, save to g", "run `b`, save to g"]);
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
    // command is described, not its steps.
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
    }
    // A few levels are read in full.
    let flow = shlens::parse(r"find . -exec sh -c 'find . -exec rm {} +' \;");
    assert!(flow.complete);
    let phrases: Vec<String> = flow.steps().iter().map(|s| s.phrase.clone()).collect();
    assert_eq!(phrases.len(), 4, "{phrases:?}");
}
