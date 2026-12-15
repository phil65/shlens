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
