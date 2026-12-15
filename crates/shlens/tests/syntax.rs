//! Syntax the grammar reads wrongly or not at all, put right while lowering.

fn steps(cmd: &str) -> Vec<shlens::Step> {
    shlens::parse(cmd).steps()
}

fn phrases(cmd: &str) -> Vec<String> {
    steps(cmd).into_iter().map(|s| s.phrase).collect()
}

/// tree-sitter-bash leaves a lone `-` right before a heredoc out of the tree.
#[test]
fn a_dash_before_a_heredoc_is_an_argument() {
    let s = &steps("cat - <<EOF\nhi\nEOF")[0];
    assert_eq!(s.argv, ["cat", "-"]);

    let s = &steps("sort -u - <<'EOF'\nb\na\nEOF")[0];
    assert_eq!(s.argv, ["sort", "-u", "-"]);

    let flow = shlens::parse("tool --input - <<EOF\nx\nEOF\necho done");
    let all = flow.steps();
    assert_eq!(all[0].argv, ["tool", "--input", "-"]);
    assert_eq!(all[1].argv, ["echo", "done"]);

    // In a pipeline and with words after the heredoc's start.
    let s = &steps("echo a | cat - <<EOF | wc -l\nb\nEOF")[1];
    assert_eq!(s.argv, ["cat", "-"]);

    // No dash, or a dash that is part of a word: nothing is added.
    assert_eq!(steps("cat <<EOF\nhi\nEOF")[0].argv, ["cat"]);
    assert_eq!(steps("cat -n <<EOF\nhi\nEOF")[0].argv, ["cat", "-n"]);
    // `<<-` strips tabs: the dash belongs to the operator.
    assert_eq!(steps("cat <<-EOF\n\thi\nEOF")[0].argv, ["cat"]);
}

#[test]
fn the_dash_keeps_what_the_commands_say() {
    assert_eq!(
        phrases("python3 - <<EOF\nprint(1)\nEOF"),
        ["run Python: `print(1)`"]
    );
    assert_eq!(
        phrases("git commit -F - <<EOF\nfix: x\nEOF"),
        ["commit staged changes: `fix: x`"]
    );
    assert_eq!(
        phrases("uv run - <<EOF\nprint(1)\nEOF"),
        ["run Python: `print(1)`, via uv"]
    );
}

/// `-` among the files of a text tool is the standard input.
#[test]
fn a_dash_operand_is_the_input() {
    for (dash, plain) in [
        ("echo x | cat -", "echo x | cat"),
        ("cat - <<EOF\nhi\nEOF", "cat <<EOF\nhi\nEOF"),
        ("cat - < notes.txt", "cat < notes.txt"),
        ("ls | head -n 3 -", "ls | head -n 3"),
        ("ls | sort -u -", "ls | sort -u"),
        ("ls | wc -l -", "ls | wc -l"),
        ("ls | grep -i foo -", "ls | grep -i foo"),
        ("ls | sed 's/a/b/' -", "ls | sed 's/a/b/'"),
        ("ls | awk '{print $1}' -", "ls | awk '{print $1}'"),
        ("grep foo - < log.txt", "grep foo < log.txt"),
    ] {
        assert_eq!(phrases(dash), phrases(plain), "{dash}");
        let files = |c: &str| format!("{:?}", shlens::parse(c).files());
        assert_eq!(files(dash), files(plain), "{dash}");
    }
    // A pattern that is a dash stays the pattern, an option's value its value.
    assert_eq!(phrases("grep - notes.txt"), ["search notes.txt for `-`"]);
    assert_eq!(
        format!("{:?}", shlens::parse("sort -o - a.txt").files().written),
        "[\"-\"]"
    );
}

/// `(( … ))` is a command of its own: an arithmetic expression that is evaluated.
#[test]
fn an_arithmetic_command_is_a_step() {
    assert_eq!(phrases("((i++))"), ["calculate `i++`"]);
    assert_eq!(
        phrases("(( total = a + b ))"),
        ["calculate `total = a + b`"]
    );
    assert_eq!(
        phrases("while ((i<3)); do echo x; done"),
        ["calculate `i<3`", "print `x`"]
    );
    assert_eq!(
        phrases("if (( a > b )); then echo more; fi"),
        ["calculate `a > b`", "print `more`"]
    );
    assert_eq!(
        phrases("((n > 0)) && echo yes"),
        ["calculate `n > 0`", "print `yes`"]
    );
    for cmd in ["((i++))", "while ((i<3)); do echo x; ((i++)); done"] {
        let flow = shlens::parse(cmd);
        assert!(flow.complete, "{cmd}");
        assert!(flow.steps().iter().all(|s| !s.opaque), "{cmd}");
    }
    // Nothing is printed and no file is touched.
    let op = steps("((i++))")[0].op.clone().unwrap();
    assert_eq!(op.category, shlens::Category::Other);
    assert!(op.inputs.is_empty() && op.outputs.is_empty());
    // A block in braces is still a block.
    assert_eq!(phrases("{ echo a; }"), ["print `a`"]);
}

/// A `<(…)` in the redirect of a block or loop runs too: it is a step of the flow.
#[test]
fn a_process_substitution_on_a_block_is_kept() {
    for cmd in [
        "while read l; do echo $l; done < <(ls src)",
        "{ cat; } < <(ls src)",
        "if read x; then echo $x; fi < <(ls src)",
        "for i in 1 2; do read x; done < <(ls src)",
        "( cat ) < <(ls src)",
        "case $x in a) cat;; esac < <(ls src)",
        "{ echo a; } > >(ls src)",
    ] {
        let flow = shlens::parse(cmd);
        assert!(flow.complete, "{cmd}");
        let all = flow.steps();
        assert!(
            all.iter().any(|s| s.argv == ["ls", "src"]),
            "{cmd}: {:?}",
            all.iter().map(|s| &s.phrase).collect::<Vec<_>>()
        );
        assert!(all.iter().all(|s| !s.opaque), "{cmd}");
    }
    // What it deletes shows up in the files.
    let files = shlens::parse("while read l; do echo $l; done < <(rm -v old.txt)").files();
    assert_eq!(files.deleted, ["old.txt"]);
    // bash opens the redirect before the body runs: it sees the old value.
    let files = shlens::parse("A=old; { A=new; } < <(cat $A)").files();
    assert_eq!(files.read, ["old"]);
}

/// A redirect from `<(…)` or to `>(…)` is a pipe to that command, not a file.
#[test]
fn a_redirect_to_a_process_substitution_is_no_file() {
    let flow = shlens::parse("cat < <(ls src)");
    assert_eq!(flow.files().read, ["src"]);
    assert_eq!(flow.steps()[0].phrase, "pass the input through");

    let flow = shlens::parse("echo a > >(tee log.txt)");
    assert_eq!(flow.files().written, ["log.txt"]);
    assert_eq!(flow.steps()[0].phrase, "print `a`");

    let flow = shlens::parse("make 2> >(tee err.log) > out.txt");
    assert_eq!(flow.files().written, ["out.txt", "err.log"]);

    let flow = shlens::parse("while read l; do echo $l; done < <(ls src)");
    assert_eq!(flow.files().read, ["src"]);
    assert_eq!(flow.steps()[1].phrase, "read a line from the input into l");
}

#[test]
fn unset_names_what_it_unsets() {
    assert_eq!(phrases("unset A B"), ["unset A and B"]);
    assert_eq!(phrases("unset $'A'"), ["unset A"]);
    assert_eq!(phrases("unset -f helper"), ["unset helper"]);
}

/// The grammar also leaves the dash out before a redirect with a descriptor (`2>&1`).
#[test]
fn a_dash_before_a_numbered_redirect_is_an_argument() {
    assert_eq!(steps("cat - 2>&1")[0].argv, ["cat", "-"]);
    assert_eq!(steps("cat a - 2>/dev/null")[0].argv, ["cat", "a", "-"]);
    assert_eq!(
        steps("tool --input - 3< data.bin")[0].argv,
        ["tool", "--input", "-"]
    );
    assert_eq!(
        steps("ls | sort - 2>> err.log | wc -l")[1].argv,
        ["sort", "-"]
    );
    // No dash: nothing is added.
    assert_eq!(steps("cat a 2>&1")[0].argv, ["cat", "a"]);
    assert_eq!(steps("cat -n 2>&1")[0].argv, ["cat", "-n"]);
}

/// Whatever carries the redirect, the command in its `<(…)` is a step.
#[test]
fn a_process_substitution_is_kept_on_any_statement() {
    // The redirect of a function is opened when it is called: a step of its body.
    for cmd in [
        "f() { cat; } < <(rm -v old.txt)",
        "function f { cat; } < <(rm -v old.txt)",
    ] {
        let all = steps(cmd);
        assert!(
            all.iter().any(|s| s.argv == ["rm", "-v", "old.txt"]),
            "{cmd}"
        );
    }
    assert_eq!(
        phrases("f() { echo hi; } > out.txt"),
        ["write `hi` to out.txt"]
    );
    for cmd in [
        "true && cat < <(rm -v old.txt)",
        "[[ -t 0 ]] < <(rm -v old.txt)",
        "export A=1 > >(rm -v old.txt)",
        "! cat < <(rm -v old.txt)",
        "ls | cat < <(rm -v old.txt)",
        "(( 1 )) < <(rm -v old.txt)",
    ] {
        let flow = shlens::parse(cmd);
        assert_eq!(flow.files().deleted, ["old.txt"], "{cmd}");
    }
}

/// A quoted name that looks like a process substitution is a file.
#[test]
fn a_quoted_name_is_no_process_substitution() {
    let files = shlens::parse("echo payload > '>(target)'").files();
    assert_eq!(files.written, [">(target)"]);
    let files = shlens::parse("cat < '<(notes)'").files();
    assert_eq!(files.read, ["<(notes)"]);
    let files = shlens::parse("cat < \"<($name)\"").files();
    assert_eq!(files.read, ["<($name)"]);
    let files = shlens::parse("{ cat; } < '<(notes)'").files();
    assert_eq!(files.read, ["<(notes)"]);
    // As an operand too.
    let files = shlens::parse("cat '<(notes)'").files();
    assert_eq!(files.read, ["<(notes)"]);
    assert_eq!(phrases("cat '<(notes)'"), ["show <(notes)"]);
    // The real thing stays a pipe.
    assert!(shlens::parse("cat <(ls src)").files().read == ["src"]);
}

/// bash runs the `$(…)` of an arithmetic command before it assigns.
#[test]
fn an_arithmetic_command_expands_before_it_assigns() {
    let files = shlens::parse("F=count.txt; (( F = $(cat $F) ))").files();
    assert_eq!(files.read, ["count.txt"]);
}

/// A dash next to other files: the input is read as well.
#[test]
fn a_dash_among_files_adds_the_input() {
    let flow = shlens::parse("cat a.txt - < more.txt");
    assert_eq!(flow.files().read, ["a.txt", "more.txt"]);
    assert_eq!(flow.steps()[0].phrase, "show a.txt and more.txt");

    assert_eq!(
        phrases("ls | cat head.txt -")[1],
        "show head.txt and the input"
    );
    assert_eq!(
        phrases("cat a.txt - <<EOF\nx\nEOF"),
        ["show a.txt and the given text"]
    );
    for cmd in [
        "sed 's/a/b/' a.txt - < more.txt",
        "awk '{print}' a.txt - < more.txt",
        "grep foo a.txt - < more.txt",
        "sort a.txt - < more.txt",
        "wc -l - a.txt < more.txt",
    ] {
        let mut read = shlens::parse(cmd).files().read;
        read.sort();
        assert_eq!(read, ["a.txt", "more.txt"], "{cmd}");
    }
    // Editing in place has no input to edit.
    let files = shlens::parse("sed -i 's/a/b/' a.txt -").files();
    assert_eq!(files.written, ["a.txt"]);
}

/// With `-e` or `-f` every operand of grep is a file.
#[test]
fn a_dash_after_a_pattern_option_is_the_input() {
    for (dash, plain) in [
        ("grep -e foo - < log.txt", "grep -e foo < log.txt"),
        (
            "grep -f words.txt - < log.txt",
            "grep -f words.txt < log.txt",
        ),
        ("ls | rg -e foo -", "ls | rg -e foo"),
    ] {
        assert_eq!(phrases(dash), phrases(plain), "{dash}");
        let files = |c: &str| format!("{:?}", shlens::parse(c).files());
        assert_eq!(files(dash), files(plain), "{dash}");
    }
}

/// Tools that take `-` as a file name keep it as one.
#[test]
fn a_dash_is_a_file_where_the_tool_says_so() {
    for cmd in ["rev -", "hexdump -", "column -", "more -"] {
        assert_eq!(shlens::parse(cmd).files().read, ["-"], "{cmd}");
    }
}

fn all_commands(n: &shlens::Node, out: &mut Vec<shlens::Command>) {
    if let shlens::Node::Command(c) = n {
        out.push((**c).clone());
    }
    for c in n.children() {
        all_commands(c, out);
    }
}

/// The command of the step with the given argv[0] (after wrappers).
fn command_named(flow: &shlens::Flow, name: &str) -> shlens::Command {
    let step = flow
        .steps()
        .into_iter()
        .find(|s| s.argv.first().is_some_and(|a| a == name))
        .unwrap_or_else(|| panic!("a step `{name}` in {:?}", flow.source));
    let mut all = Vec::new();
    all_commands(&flow.root, &mut all);
    all.into_iter()
        .find(|c| c.id == step.id)
        .expect("a command")
}

fn argvs(cmd: &str) -> Vec<Vec<String>> {
    steps(cmd).into_iter().map(|s| s.argv).collect()
}

/// tree-sitter-bash takes every word after a redirect's target as a further target
/// (`echo hi > f more`); bash passes them to the command, in source order.
#[test]
fn words_after_a_redirect_are_arguments() {
    assert_eq!(argvs("cat a 2>&1 b"), [["cat", "a", "b"]]);
    assert_eq!(argvs("echo hi > f more"), [["echo", "hi", "more"]]);
    assert_eq!(phrases("echo hi > f more"), ["write `hi more` to f"]);
    let files = shlens::parse("rm -rf a 2>/dev/null b").files();
    assert_eq!(files.deleted, ["a", "b"]);
    // Several redirects with words after each.
    assert_eq!(
        argvs("echo a > f b 2>&1 c d"),
        [["echo", "a", "b", "c", "d"]]
    );
    // Leading redirects were read right already.
    assert_eq!(argvs("> out.txt echo hi more"), [["echo", "hi", "more"]]);
    assert_eq!(argvs("2>&1 cat a b"), [["cat", "a", "b"]]);
    assert_eq!(argvs("cat <<< x more"), [["cat", "more"]]);
    // The span is the word's.
    let flow = shlens::parse("cat a 2>&1 b");
    let b = &command_named(&flow, "cat").argv[2];
    assert_eq!(&flow.source[b.span.start..b.span.end], "b");
}

/// On a list or pipeline the redirect belongs to the last command, and so do the words.
#[test]
fn words_after_a_redirect_of_a_list_go_to_its_last_command() {
    assert_eq!(argvs("a && b > f more"), [vec!["a"], vec!["b", "more"]]);
    assert_eq!(argvs("a && b > g 2>&1 c"), [vec!["a"], vec!["b", "c"]]);
    assert_eq!(
        argvs("a | b 2>&1 c | d"),
        [vec!["a"], vec!["b", "c"], vec!["d"]]
    );
    assert_eq!(
        argvs("a && b 2>&1 c | d"),
        [vec!["a"], vec!["b", "c"], vec!["d"]]
    );
    // The command is read with all its words: a wrapper, a directory change.
    let all = steps("true && sudo 2>/dev/null rm x");
    assert_eq!(all[1].argv, ["rm", "x"]);
    assert_eq!(
        shlens::parse("true && sudo 2>/dev/null rm x")
            .files()
            .deleted,
        ["x"]
    );
    let all = steps("true && cd 2>/dev/null src && ls");
    assert_eq!(all[2].cwd.as_deref(), Some("src"));
    let all = steps("cd 2>/dev/null src; ls");
    assert_eq!(all[1].cwd.as_deref(), Some("src"));
}

/// The words get what any argument gets: values, `$(…)`, globs.
#[test]
fn words_after_a_redirect_are_read_like_arguments() {
    // The value at the time the command runs.
    assert_eq!(
        argvs("D=x; D=y && rm z 2>/dev/null $D")[2],
        ["rm", "z", "y"]
    );
    assert_eq!(argvs("D=x; rm z 2>/dev/null $D")[1], ["rm", "z", "x"]);
    let flow = shlens::parse("echo a 2>&1 $(rm -v old.txt)");
    assert_eq!(flow.files().deleted, ["old.txt"]);
    let echo = command_named(&flow, "echo");
    assert_eq!(echo.substitutions.len(), 1);
    assert!(echo.argv[2].dynamic);
    let flow = shlens::parse("true && echo a 2>&1 $(rm -v old.txt)");
    assert_eq!(flow.files().deleted, ["old.txt"]);
    let rm = command_named(&shlens::parse("rm a 2>/dev/null *.log"), "rm");
    assert!(rm.argv[2].glob);
}

/// Heredocs and the dash the grammar drops keep their place.
#[test]
fn words_after_a_redirect_keep_heredocs_and_dashes() {
    assert_eq!(argvs("cat <<EOF more\nx\nEOF"), [["cat", "more"]]);
    assert_eq!(argvs("cat <<EOF 2>&1 more\nx\nEOF"), [["cat", "more"]]);
    assert_eq!(argvs("cat a - 2>&1 b"), [["cat", "a", "-", "b"]]);
}

/// After a block, loop or function bash reports a syntax error: nothing is made up.
#[test]
fn words_after_a_redirect_of_a_block_make_the_flow_incomplete() {
    for cmd in [
        "{ a; } > f more",
        "(a) > f more",
        "while a; do b; done < f more",
        "f() { a; } > f more",
        "if a; then b; fi 2>&1 more",
    ] {
        assert!(!shlens::parse(cmd).complete, "{cmd}");
    }
    // Without words they are fine.
    assert!(shlens::parse("{ a; } > f").complete);
    assert!(shlens::parse("a && b > f").complete);
}

/// tree-sitter-bash ends a word at a `$` no name follows right away: `$a-$b.c` reads
/// as `$a-$` and `b.c`. Words that touch are one word.
#[test]
fn a_word_is_not_split_after_a_bare_dollar() {
    for word in [
        "$a-$b.c",
        "$a.$b.c",
        "$a-$b/c",
        "${a}-$b.c",
        "x$a-$b.c",
        "$a/$b.c/$d.e",
    ] {
        assert_eq!(
            argvs(&format!("echo {word} d")),
            [["echo", word, "d"]],
            "{word}"
        );
    }
    assert_eq!(argvs("echo \"$a\"-$b.c d"), [["echo", "$a-$b.c", "d"]]);
    let flow = shlens::parse("rm $D-$N.txt");
    assert_eq!(flow.files().deleted, ["$D-$N.txt"]);
    let w = &command_named(&flow, "rm").argv[1];
    assert!(w.dynamic);
    assert_eq!(&flow.source[w.span.start..w.span.end], "$D-$N.txt");
    assert_eq!(argvs("cp $a-$b.c $c-$d.e")[0].len(), 3);
    // The command name.
    assert_eq!(argvs("$D-$N.sh arg"), [["$D-$N.sh", "arg"]]);
    // Inside `$(…)`.
    let files = shlens::parse("echo $(rm $D-$N.txt)").files();
    assert_eq!(files.deleted, ["$D-$N.txt"]);
    // Shapes the grammar reads right stay as they are.
    assert_eq!(argvs("echo $a-$b d"), [["echo", "$a-$b", "d"]]);
    assert_eq!(argvs("echo a>f b"), [["echo", "a", "b"]]);
}

/// The glued word is dynamic even when the first part has a known value.
#[test]
fn a_glued_word_is_dynamic() {
    let flow = shlens::parse("a=1; echo $a-$b.c");
    let w = &command_named(&flow, "echo").argv[1];
    assert_eq!(w.text, "1-$b.c");
    assert!(w.dynamic);
}

#[test]
fn an_assignment_is_not_split_after_a_bare_dollar() {
    // Not a command `b.c`: an assignment alone.
    let flow = shlens::parse("X=$a-$b.c");
    let all = flow.steps();
    assert_eq!(all.len(), 1);
    assert!(all[0].argv.is_empty(), "{:?}", all[0].argv);
    // A prefix of `cmd`.
    let flow = shlens::parse("X=$a-$b.c cmd arg");
    assert_eq!(argvs("X=$a-$b.c cmd arg"), [["cmd", "arg"]]);
    let cmd = command_named(&flow, "cmd");
    assert_eq!(cmd.env[0].value.as_ref().unwrap().text, "$a-$b.c");
    // The value is not known.
    let flow = shlens::parse("a=1; X=$a-$b.c; echo $X");
    let w = &command_named(&flow, "echo").argv[1];
    assert_eq!(w.text, "$X");
    assert!(w.dynamic);
    for cmd in ["export", "local", "declare", "readonly"] {
        let flow = shlens::parse(&format!("a=1; {cmd} X=$a-$b.c; echo $X"));
        let w = &command_named(&flow, "echo").argv[1];
        assert_eq!(w.text, "$X", "{cmd}");
        assert_eq!(phrases(&format!("{cmd} X=$a-$b.c")).len(), 1);
    }
    assert_eq!(phrases("export X=$a-$b.c"), phrases("export X=$a-${b}.c"));
    // A further assignment after the glued one: not read as a command.
    assert!(!shlens::parse("X=$a-$b.c Y=1 cmd").complete);
}

#[test]
fn a_redirect_target_is_not_split_after_a_bare_dollar() {
    let flow = shlens::parse("echo hi > $D-$N.log x");
    assert_eq!(flow.files().written, ["$D-$N.log"]);
    assert_eq!(argvs("echo hi > $D-$N.log x"), [["echo", "hi", "x"]]);
    let flow = shlens::parse(">$D-$N.log echo hi");
    assert_eq!(flow.files().written, ["$D-$N.log"]);
    assert_eq!(argvs(">$D-$N.log echo hi"), [["echo", "hi"]]);
    // A herestring.
    let flow = shlens::parse("cat <<< $a-$b.c d");
    assert_eq!(argvs("cat <<< $a-$b.c d"), [["cat", "d"]]);
    let cat = command_named(&flow, "cat");
    assert_eq!(cat.redirects[0].target.as_ref().unwrap().text, "$a-$b.c");
}

#[test]
fn loop_items_are_not_split_after_a_bare_dollar() {
    let flow = shlens::parse("for f in $a-$b.c d; do echo $f; done");
    let shlens::Node::Loop { items, .. } = &flow.root else {
        panic!("a loop: {:?}", flow.root);
    };
    let items: Vec<&str> = items
        .as_ref()
        .unwrap()
        .iter()
        .map(|w| w.text.as_str())
        .collect();
    assert_eq!(items, ["$a-$b.c", "d"]);
}

/// tree-sitter-bash reads `P=new > out.txt` (assignments and a redirect, no command)
/// with whatever follows as one command.
#[test]
fn an_assignment_with_a_redirect_is_a_statement_of_its_own() {
    for (cmd, rest) in [
        ("P=new > out.txt; echo $P", "echo"),
        ("P=new > out.txt\necho $P", "echo"),
        ("P=new > out.txt # note\necho $P", "echo"),
        ("P=new < in.txt; cat", "cat"),
        ("P=new > out.txt; Q=1 > g.txt; echo $P", "echo"),
        ("P=new > out.txt\nQ=1 > g.txt\necho $P", "echo"),
    ] {
        let flow = shlens::parse(cmd);
        assert!(flow.complete, "{cmd}");
        let all = flow.steps();
        let last = all.last().unwrap();
        assert_eq!(last.argv[0], rest, "{cmd}");
        assert!(all[0].argv.is_empty(), "{cmd}: {:?}", all[0].argv);
        if rest == "echo" {
            // The output goes to the terminal, not to a file of the assignment.
            assert_eq!(last.phrase, "print `$P`", "{cmd}");
        }
    }
    let flow = shlens::parse("P=new > out.txt");
    assert!(flow.complete);
    assert_eq!(flow.files().written, ["out.txt"]);
    assert!(flow.steps()[0].argv.is_empty());
    // The value is not followed: unknown afterwards.
    let flow = shlens::parse("P=old; P=new > out.txt; echo $P");
    let w = &command_named(&flow, "echo").argv[1];
    assert_eq!(w.text, "$P");
    // The redirect of a list still goes to the last command.
    let flow = shlens::parse("echo; P=new > out.txt; ls > x.txt");
    assert!(flow.complete);
    assert_eq!(flow.files().written, ["out.txt", "x.txt"]);
}

/// The paths `rm` deletes in `cmd`.
fn deleted(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().deleted
}

/// bash joins a word and a `<(…)` that touch it (`a<(x)` is `a/dev/fd/63`).
#[test]
fn a_process_substitution_that_touches_a_word_is_part_of_it() {
    assert_eq!(
        argvs("printf %s a<(true) b")[0],
        ["printf", "%s", "a<(true)", "b"]
    );
    let flow = shlens::parse("rm old.txt<(true)");
    assert!(!flow.files().deleted.contains(&"old.txt".to_string()));
}

/// After `&&`, `||` or `|` the command the grammar swallows is not part of the list:
/// not read as if it were.
#[test]
fn an_assignment_with_a_redirect_in_a_list_is_not_split_into_it() {
    for cmd in [
        "false && P=new > out.txt; rm x",
        "false && P=new > out.txt\nrm x",
        "true || P=new > out.txt\nrm x",
    ] {
        let flow = shlens::parse(cmd);
        assert!(!flow.complete, "{cmd}");
    }
    // In a pipeline the grammar ends it right.
    let flow = shlens::parse("echo 1 | P=new > out.txt\nxargs kill");
    assert!(flow.complete);
    let all = flow.steps();
    assert_ne!(all[2].group, all[0].group);
    // At the start of a list it is.
    let flow = shlens::parse("P=new > out.txt; b && c");
    assert!(flow.complete);
    let all = flow.steps();
    assert_eq!(all.len(), 3);
    assert!(matches!(
        all[2].condition,
        shlens::Condition::OnSuccess { .. }
    ));
}

/// What the grammar swallows after `P=new > out.txt` ends at every line break.
#[test]
fn every_line_of_a_swallowed_command_is_a_statement() {
    assert_eq!(
        deleted("F=safe.txt; P=new > out.txt\nF=other.txt\nrm $F"),
        ["$F"]
    );
    let flow = shlens::parse("P=new > out.txt\n> other.txt\necho hi");
    assert!(flow.complete);
    assert_eq!(flow.files().written, ["out.txt", "other.txt"]);
    assert_eq!(flow.steps().last().unwrap().phrase, "print `hi`");
    let flow = shlens::parse("P=new > out.txt\n# note\nQ=2 > err.txt\necho hi");
    assert!(flow.complete);
    assert_eq!(flow.steps().last().unwrap().phrase, "print `hi`");
    // A trailing `;` adds nothing.
    let flow = shlens::parse("P=new > out.txt;");
    assert!(flow.complete);
    assert_eq!(flow.steps().len(), 1);
    // A declaration on a line of its own: its variable is not the old value.
    assert_eq!(
        deleted("F=safe.txt; P=new > out.txt\nexport F=other.txt\nrm $F"),
        ["$F"]
    );
    assert_eq!(
        deleted("F=safe.txt; P=new > out.txt\nunset F\nrm $F"),
        ["$F"]
    );
}

/// An assignment where the grammar's command name was: not read, nothing kept.
#[test]
fn an_assignment_after_a_glued_name_forgets_the_variables() {
    assert!(!shlens::parse(">$a-$b.log Y=1 rm -rf data").complete);
    assert_ne!(
        deleted("F=safe.txt; >$a-$b.log F=other.txt; rm $F"),
        ["safe.txt"]
    );
    assert_ne!(
        deleted("F=safe.txt; X=$a-$b.c F=other.txt; rm $F"),
        ["safe.txt"]
    );
}

/// Words after a redirect on a declaration are not read: nothing is kept either.
#[test]
fn words_after_a_redirect_of_a_declaration_forget_the_variables() {
    let flow = shlens::parse("F=safe.txt; export X=1 2>/dev/null F=other.txt; rm $F");
    assert!(!flow.complete);
    assert_ne!(flow.files().deleted, ["safe.txt"]);
    let flow = shlens::parse("F=safe.txt; unset X 2>/dev/null F; echo $F");
    assert!(!flow.complete);
    assert!(command_named(&flow, "echo").argv[1].dynamic);
    // A heredoc's line: the assignment is the prefix of the command after it, the
    // shell's value stays.
    let flow = shlens::parse("P=old; P=new <<EOF 2>/dev/null rm x\nhi\nEOF\necho $P");
    assert_eq!(flow.files().deleted, ["x"]);
    assert_eq!(command_named(&flow, "echo").argv[1].text, "old");
}
