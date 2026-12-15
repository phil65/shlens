//! Variables the command sets itself: `P=.venv/bin/python; $P -m pytest` is described as
//! if the value stood there. Every rule has a test for the case where the value must not
//! be used: a wrong value would make shlens state something false about the command.

use shlens::{Command, Flow, Node, Step, Target, Word};

fn commands(n: &Node, out: &mut Vec<Command>) {
    if let Node::Command(c) = n {
        out.push((**c).clone());
    }
    for c in n.children() {
        commands(c, out);
    }
}

fn command(flow: &Flow, id: usize) -> Command {
    let mut all = Vec::new();
    commands(&flow.root, &mut all);
    all.into_iter().find(|c| c.id == id).expect("a command")
}

fn last_step(src: &str) -> Step {
    shlens::parse(src).steps().pop().expect("a step")
}

/// The words of the last step with arguments (after wrappers).
fn words(src: &str) -> Vec<Word> {
    let flow = shlens::parse(src);
    let step = flow
        .steps()
        .into_iter()
        .rfind(|s| s.argv.len() > 1)
        .expect("a step with arguments");
    command(&flow, step.id).argv
}

/// The last argument of the last step, as the shell would pass it.
fn last_word(src: &str) -> Word {
    words(src).pop().expect("an argument")
}

/// `$P` (or whatever was written) stays as written and is marked dynamic.
#[track_caller]
fn unresolved(src: &str, written: &str) {
    let w = last_word(src);
    assert_eq!(w.text, written, "{src:?}");
    assert!(w.dynamic, "{src:?}: {w:?}");
}

#[track_caller]
fn resolved(src: &str, value: &str) {
    let w = last_word(src);
    assert_eq!(w.text, value, "{src:?}");
    assert!(!w.dynamic, "{src:?}: {w:?}");
}

/// The last step of `with_var` reads like the last step of `literal`.
#[track_caller]
fn same(with_var: &str, literal: &str) {
    let (a, b) = (last_step(with_var), last_step(literal));
    assert_eq!(a.phrase, b.phrase, "{with_var:?}");
    assert_eq!(a.argv, b.argv, "{with_var:?}");
    let json = |s: &Step| serde_json::to_value(&s.op).unwrap();
    assert_eq!(json(&a), json(&b), "{with_var:?}");
}

fn paths(ts: &[Target]) -> Vec<(String, bool)> {
    ts.iter()
        .filter_map(|t| match t {
            Target::Path { path, dynamic, .. } => Some((path.clone(), *dynamic)),
            _ => None,
        })
        .collect()
}

// ------------------------------------------------------------------ known values

#[test]
fn a_command_name_from_a_variable() {
    same(
        "P=.venv/bin/python; $P -m pytest tests/",
        ".venv/bin/python -m pytest tests/",
    );
    same(
        "P=.venv/bin/python\n$P -m pytest tests/",
        ".venv/bin/python -m pytest tests/",
    );
    same("T=./tool.sh && $T keys", "./tool.sh keys");
    same("R=rg; \"$R\" -n foo src", "rg -n foo src");
}

#[test]
fn paths_from_a_variable_are_file_targets() {
    let flow = shlens::parse("OUT=build/out; rm -rf \"$OUT\" && mkdir -p \"$OUT\"");
    let files = flow.files();
    assert_eq!(files.deleted, ["build/out"]);
    assert_eq!(files.written, ["build/out"]);
    let steps = flow.steps();
    assert_eq!(steps[1].phrase, "delete build/out (with everything inside)");
    let op = steps[1].op.as_ref().unwrap();
    assert_eq!(paths(&op.outputs), [("build/out".to_string(), false)]);
}

#[test]
fn every_way_to_write_the_value() {
    resolved("OUT=\"build/out\"; cat $OUT", "build/out");
    resolved("OUT='build/out'; cat $OUT", "build/out");
    resolved("OUT=build/out; cat ${OUT}", "build/out");
    resolved("OUT=build/out; cat \"${OUT}/a.txt\"", "build/out/a.txt");
    resolved("OUT=build/out; cat \"$OUT/a.txt\"", "build/out/a.txt");
    resolved("OUT=build/out; cat $OUT/a.txt", "build/out/a.txt");
    resolved("S=src; cat x$S'/a b'", "xsrc/a b");
    resolved("N=3; head -n $N", "3");
    resolved("P=a; P+=b; echo $P", "ab");
}

#[test]
fn a_value_built_from_known_values() {
    resolved("A=src; B=$A/lib; cat $B/x.rs", "src/lib/x.rs");
    resolved("A=src B=$A/lib; cat $B", "src/lib");
    resolved("A=1; A=$A$A; echo $A", "11");
}

#[test]
fn declarations_with_a_value() {
    resolved("export P=x; echo $P", "x");
    resolved("declare P=x; echo $P", "x");
    resolved("typeset P=x; echo $P", "x");
    resolved("readonly P=x; echo $P", "x");
    resolved("declare -x P=x; echo $P", "x");
    // A declaration expands all its words before it assigns.
    resolved("A=0; export A=1 B=$A; echo $B", "0");
    resolved("A=0; declare A=1 B=$A; echo $B", "0");
    unresolved("export A=1 B=$A; echo $B", "$B");
    resolved("export A=1 B=2; echo $A", "1");
    // `export P` keeps the value.
    resolved("P=x; export P; echo $P", "x");
}

#[test]
fn default_value_of_a_known_variable() {
    resolved("P=x; echo ${P:-y}", "x");
    resolved("P=x; echo ${P-y}", "x");
    // Empty: `:-` takes the default, which shlens doesn't evaluate.
    unresolved("P=; echo ${P:-y}", "${P:-y}");
    unresolved("echo ${P:-y}", "${P:-y}");
}

#[test]
fn the_directory_follows_a_variable() {
    let flow = shlens::parse_with("D=sub; cd \"$D\" && cat f", Some("/repo"));
    assert_eq!(flow.files().read, ["/repo/sub/f"]);
}

#[test]
fn the_source_and_spans_stay_as_written() {
    let flow = shlens::parse("P=x; cat \"$P/a\"");
    let step = flow.steps().pop().unwrap();
    assert_eq!(step.text, "cat \"$P/a\"");
    assert_eq!(step.argv, ["cat", "x/a"]);
    let w = command(&flow, step.id).argv[1].clone();
    assert_eq!(w.span.slice(&flow.source), "\"$P/a\"");
}

#[test]
fn a_value_inside_and_after_an_and_chain() {
    resolved("P=x && echo $P", "x");
    resolved("cd d && P=x && echo $P", "x");
    resolved("P=x && cd d; echo $P", "x");
    resolved("P=x || exit 1; echo $P", "x");
}

#[test]
fn a_value_before_a_block_is_known_inside() {
    resolved("P=x; if a; then echo $P; fi", "x");
    resolved("P=x; while a; do echo $P; done", "x");
    resolved("P=x; for i in 1 2; do echo $P; done", "x");
    resolved("P=x; case y in y) echo $P;; esac", "x");
    resolved("P=x; a || echo $P", "x");
    resolved("P=x; { echo $P; }", "x");
    resolved("P=x; (echo $P)", "x");
    resolved("P=x; cat f | grep $P", "x");
}

#[test]
fn a_value_in_a_group_is_known_after_it() {
    resolved("{ P=x; }; echo $P", "x");
    resolved("if a; then P=x; echo $P; fi", "x");
}

// ------------------------------------------------------------------ not known

#[test]
fn dynamic_values_are_not_known() {
    unresolved("D=$HOME/x; ls $D", "$D");
    unresolved("P=`which python`; echo $P", "$P");
    unresolved("P=$UNSET; echo $P", "$P");
    unresolved("P=$((1 + 2)); echo $P", "$P");
    unresolved("P=(a b); echo $P", "$P");
    unresolved("P=\"$1\"; echo $P", "$P");
    unresolved("P=x; P=$(cat f); echo $P", "$P");
    unresolved("A=x; B=$A$C; echo $B", "$B");
    // The words of an unknown command name are not touched.
    let w = words("P=$(which python); $P -m x");
    assert_eq!(w[0].text, "$P");
    assert!(w[0].dynamic);
}

#[test]
fn environment_and_special_variables_are_never_known() {
    for name in [
        "PATH", "HOME", "IFS", "PWD", "OLDPWD", "RANDOM", "SECONDS", "LINENO", "BASH_ENV",
        "BASHPID", "PPID", "UID", "REPLY", "OPTARG", "OPTIND", "CDPATH",
    ] {
        unresolved(&format!("{name}=/x; echo ${name}"), &format!("${name}"));
    }
    unresolved("echo $HOME", "$HOME");
    unresolved("echo $1", "$1");
    // `set --` sets them.
    resolved("set -- a; echo $1", "a");
    unresolved("echo $?", "$?");
    unresolved("echo $$", "$$");
}

#[test]
fn single_quotes_are_not_expanded() {
    let w = last_word("P=x; echo '$P'");
    assert_eq!(w.text, "$P");
    assert!(!w.dynamic);
}

#[test]
fn other_expansions_stay_dynamic() {
    for e in [
        "${#P}", "${P%x}", "${P#x}", "${P/a/b}", "${!P}", "${P:1}", "${P^^}", "${P[0]}", "${P:+y}",
    ] {
        unresolved(&format!("P=xax; echo {e}"), e);
    }
}

#[test]
fn unquoted_values_that_would_split_or_glob() {
    unresolved("P='a b'; rm $P", "$P");
    unresolved("P='a\tb'; rm $P", "$P");
    unresolved("P='*.py'; rm $P", "$P");
    unresolved("P='a?'; rm x/$P", "x/$P");
    unresolved("P='[ab]'; rm $P", "$P");
    // Empty: the word goes away.
    unresolved("P=; rm $P", "$P");
    unresolved("P=''; rm $P", "$P");
    // Quoted, the value is one word as it is.
    resolved("P='a b'; rm \"$P\"", "a b");
    resolved("P='*.py'; rm \"$P\"", "*.py");
    assert!(!last_word("P='*.py'; rm \"$P\"").glob);
    resolved("P=; rm \"$P\"", "");
}

#[test]
fn a_changed_ifs_splits_differently() {
    unresolved("IFS=/; P=a/b; rm $P", "$P");
    unresolved("P=a/b; IFS=/; rm $P", "$P");
    unresolved("P=a; unset IFS; rm $P", "$P");
    unresolved("P=a; read -r IFS; rm $P", "$P");
    resolved("IFS=/; P=a/b; rm \"$P\"", "a/b");
    // Only for the command: the shell's IFS stays.
    resolved("P=a/b; while IFS= read -r l; do :; done < f; rm $P", "a/b");
}

#[test]
fn tilde_in_a_value() {
    // An unquoted `~` at the start is the home folder, written as `~` like `cd ~`.
    resolved("T=~/tools/t.sh; cat $T", "~/tools/t.sh");
    resolved("T=~/tools; cat \"$T/a\"", "~/tools/a");
    // Quoted, it is a folder named `~`; after `:` bash expands it too.
    unresolved("T=\"~/tools\"; cat $T", "$T");
    unresolved("T='~/tools'; cat $T", "$T");
    unresolved("T=\\~/tools; cat $T", "$T");
    unresolved("T=a:~/tools; cat $T", "$T");
    // Not at the start of the word: not the home folder.
    unresolved("T=~/tools; cat a$T", "a$T");
    unresolved("T=~/tools; B=a$T; cat $B", "$B");
}

#[test]
fn a_prefix_assignment_is_for_that_command_only() {
    // bash expands the words before the assignment applies.
    unresolved("P=x cmd $P", "$P");
    resolved("P=x; P=y cmd $P", "x");
    // The shell's value stays.
    resolved("P=x; P=y cmd; echo $P", "x");
    unresolved("P=y cmd; echo $P", "$P");
    // Assignments of one prefix see each other: not the old value.
    let flow = shlens::parse("A=0; A=1 B=$A cmd");
    let step = flow.steps().pop().unwrap();
    let env = command(&flow, step.id).env;
    let b = env[1].value.clone().unwrap();
    assert_eq!(b.text, "$A");
    assert!(b.dynamic);
    // Before a special builtin a prefix assignment may stay (POSIX mode).
    unresolved("P=x; P=y :; echo $P", "$P");
    unresolved("P=x; P=y export Q; echo $P", "$P");
    // Assignments alone with a redirect do set the variable.
    unresolved("P=x; P=y > f; echo $P", "$P");
}

#[test]
fn ways_a_value_becomes_unknown() {
    for cmd in [
        "read P",
        "read -r P Q",
        "read -a P",
        "IFS=: read -r P",
        "unset P",
        "unset -v P",
        "getopts ab P",
        "mapfile P",
        "readarray -t P",
        "printf -v P %s y",
        "printf -vP %s y",
        "wait -p P",
        "let P=2",
        "let P++",
        "((P++))",
        "(( P = 3 ))",
        "echo $((P=3))",
        ": ${P:=y}",
        ": $(( $Q = 1 ))",
        "P=$(date)",
        "P=$Q",
        "P+=$Q",
        "declare -i P=1+1",
        "declare -n P=Q",
        "declare -a P",
        "declare -l P=X",
        "local P=y",
        "declare P",
        "exec {P}>f",
        "source env.sh",
        ". ./env.sh",
        "eval \"$X\"",
        "eval P=y",
        "trap 'P=y' DEBUG",
        "$CMD",
        "\"$CMD\" arg",
        "read $V",
        "unset \"$V\"",
        "export \"$V\"",
    ] {
        unresolved(&format!("P=x; {cmd}; echo $P"), "$P");
    }
}

#[test]
fn traps() {
    unresolved("P=x; trap 'P=y' DEBUG; echo $P", "$P");
    unresolved("trap 'P=y' RETURN; P=x; echo $P", "$P");
    unresolved("trap \"$A\" $SIG; P=x; echo $P", "$P");
    // An EXIT trap runs at the end.
    resolved("T=out; trap \"rm -rf $T\" EXIT; rm $T", "out");
}

#[test]
fn readonly_values_stay() {
    // The assignment fails: shlens doesn't claim either value.
    unresolved("readonly P=x; P=y; echo $P", "$P");
    unresolved("declare -r P=x; P=y; echo $P", "$P");
}

#[test]
fn a_nameref_turns_tracking_off() {
    unresolved("P=x; declare -n R=P; R=y; echo $P", "$P");
    unresolved("declare -n R=P; P=x; R=y; echo $P", "$P");
    unresolved("declare -n R=P; P=x; echo $P", "$P");
    unresolved("declare $F R=P; P=x; echo $P", "$P");
}

#[test]
fn conditional_assignments_are_not_known_after_the_branch() {
    for cmd in [
        "if a; then P=y; fi",
        "if a; then :; else P=y; fi",
        "if a; then :; elif b; then P=y; fi",
        "if P=y; then :; fi",
        "case $1 in a) P=y;; esac",
        "a && P=y",
        "a || P=y",
        "a && P=y || b",
        "a && b && P=y",
        "while a; do P=y; done",
        "until a; do P=y; done",
        "for i in 1; do P=y; done",
        "for ((i=0; i<3; i++)); do P=y; done",
        "while read -r P; do :; done < f",
        "a && { P=y; }",
    ] {
        unresolved(&format!("P=x; {cmd}; echo $P"), "$P");
        unresolved(&format!("{cmd}; echo $P"), "$P");
    }
}

#[test]
fn alternatives_dont_see_each_others_values() {
    unresolved("P=x; if a; then P=y; elif b; then echo $P; fi", "$P");
    unresolved("P=x; if a; then P=y; else echo $P; fi", "$P");
    unresolved("P=x; case $1 in a) P=y;; b) echo $P;; esac", "$P");
    unresolved("P=x; case $1 in a) P=y;& b) echo $P;; esac", "$P");
    unresolved("P=x; a || P=y && echo $P", "$P");
    unresolved("P=x; a && P=y || echo $P", "$P");
    unresolved("a || P=y && echo $P", "$P");
}

#[test]
fn a_loop_body_sees_its_own_later_assignments() {
    // The second time round, `$P` is what the end of the body set.
    for rest in [
        "P=y",
        "P=$i",
        "read P",
        "((P++))",
        "eval z",
        "f",
        "g; g() { P=y; }",
        "command eval z",
        "$CMD",
        ". ./env.sh",
    ] {
        let src = format!("P=x; f() {{ P=y; }}; for i in 1 2; do echo $P; {rest}; done");
        let flow = shlens::parse(&src);
        let echo = flow
            .steps()
            .into_iter()
            .find(|s| s.argv.first().is_some_and(|a| a == "echo"))
            .unwrap();
        let w = command(&flow, echo.id).argv[1].clone();
        assert_eq!(w.text, "$P", "{src}");
        assert!(w.dynamic, "{src}");
    }
    resolved("P=x; while a; do echo $P; Q=y; done", "x");
}

#[test]
fn the_loop_variable_is_never_known() {
    unresolved("for P in a b; do echo $P; done", "$P");
    unresolved("P=x; for P in a b; do echo $P; done", "$P");
    unresolved("P=x; for P in a b; do :; done; echo $P", "$P");
    unresolved("P=x; select P in a b; do :; done; echo $P", "$P");
    unresolved("P=x; for P; do :; done; echo $P", "$P");
    // The items are expanded before the loop starts.
    let flow = shlens::parse("P=x; for i in $P; do P=y; done");
    let Node::Seq { items, .. } = &flow.root else {
        panic!()
    };
    let Node::Loop { items: Some(w), .. } = &items[1] else {
        panic!()
    };
    assert_eq!(w[0].text, "x");
}

#[test]
fn functions() {
    // The body runs when the function is called: values may have changed by then.
    unresolved("P=x; f() { echo $P; }", "$P");
    // A call runs the body in this shell (see `tests/functions.rs`).
    resolved("f() { P=y; }; P=x; f; echo $P", "y");
    resolved("f() { :; }; P=x; f; echo $P", "x");
    resolved("f() { :; }; P=x; f arg | cat; echo $P", "x");
    // A call that is not followed can change any variable.
    unresolved("c && f() { :; }; P=x; f; echo $P", "$P");
    // Defining it changes nothing.
    resolved("P=x; f() { P=y; }; echo $P", "x");
    // `local` outside a function fails.
    unresolved("local P=x; echo $P", "$P");
}

#[test]
fn links_after_a_cd_ran() {
    // The flow counts on `cd DIR` in `cd DIR && …` (the directory after it is DIR): what
    // the links after it set, when only links that can't fail come between, stays.
    resolved("cd /tmp && P=x; echo $P", "x");
    resolved("cd /tmp && Q=1 && P=x\necho $P", "x");
    unresolved("make && P=x; echo $P", "$P");
    unresolved("cd /tmp && make && P=x; echo $P", "$P");
    unresolved("cd /tmp || P=x; echo $P", "$P");
    unresolved("cd /tmp && Q=$(a) && P=x; echo $P", "$P");
}

// ------------------------------------------------------------------ scopes

#[test]
fn subshells_see_the_outer_values_and_keep_their_own() {
    resolved("P=x; (echo $P)", "x");
    resolved("(P=x; echo $P)", "x");
    unresolved("(P=x); echo $P", "$P");
    resolved("P=x; (P=y); echo $P", "x");
    resolved("P=x; (unset P); echo $P", "x");
    resolved("P=x; (eval z); echo $P", "x");
}

#[test]
fn command_substitutions_keep_their_own_values() {
    resolved("echo $(P=x; echo $P)", "x");
    unresolved("echo $(P=x); echo $P", "$P");
    resolved("P=x; echo $(P=y); echo $P", "x");
    resolved("P=x; echo $(echo $P)", "x");
    resolved("P=x; cat <(echo $P)", "x");
    unresolved("cat <(P=x); echo $P", "$P");
}

#[test]
fn pipeline_stages_keep_their_own_values() {
    resolved("P=x; cat f | grep $P", "x");
    unresolved("echo a | P=x; echo $P", "$P");
    // With `lastpipe` the last stage runs in the shell: unknown, not the old value.
    unresolved("P=x; echo a | read P; echo $P", "$P");
    unresolved("P=x; echo a | P=y; echo $P", "$P");
    // A stage doesn't see the values of another.
    unresolved("P=x | echo $P", "$P");
}

#[test]
fn background_jobs_keep_their_own_values() {
    resolved("P=x; P=y & echo $P", "x");
    unresolved("P=y & echo $P", "$P");
    // The whole list runs in the background.
    resolved("P=x; a && P=y & echo $P", "x");
}

#[test]
fn nested_shell_code_starts_without_values() {
    // The inner shell expands `$P` itself: not exported, it is unknown there.
    let flow = shlens::parse("P=x; sh -c 'echo $P'");
    let step = flow.steps().pop().unwrap();
    assert_eq!(step.argv, ["echo", "$P"]);
    let flow = shlens::parse("P=x; bash <<'EOF'\necho $P\nEOF");
    let step = flow.steps().pop().unwrap();
    assert_eq!(step.argv, ["echo", "$P"]);
    // In double quotes the outer shell expands it.
    same(
        "P=.venv/bin/python; bash -c \"$P -m pytest\"",
        "bash -c '.venv/bin/python -m pytest'",
    );
    // Values set inside don't come out.
    unresolved("bash -c 'P=x'; echo $P", "$P");
}

#[test]
fn the_rest_of_a_heredoc_line_shares_the_values() {
    let flow = shlens::parse("P=out.txt; cat <<'EOF' > \"$P\"\nhi\nEOF");
    assert_eq!(flow.files().written, ["out.txt"]);
    resolved("cat <<'EOF' > out.txt; P=y\nhi\nEOF\necho $P", "y");
}

#[test]
fn unparsed_parts_forget_every_value() {
    // Groups share the shell: what lies beyond the depth limit may set anything.
    let deep = format!("P=x; {}P=y{}; echo $P", "{ ".repeat(60), "; }".repeat(60));
    assert!(!shlens::parse(&deep).complete);
    unresolved(&deep, "$P");
    let long = format!(
        "P=x; {} && P=y; echo $P",
        (0..300)
            .map(|i| format!("c{i}"))
            .collect::<Vec<_>>()
            .join(" && ")
    );
    unresolved(&long, "$P");
    let long = format!(
        "P=x; {}; echo $P",
        (0..300)
            .map(|i| format!("P=c{i}"))
            .collect::<Vec<_>>()
            .join(" && ")
    );
    unresolved(&long, "$P");
}

// ------------------------------------------------------------------ limits

#[test]
fn values_that_grow_are_capped() {
    let mut cmd = "A=aaaaaaaa".to_string();
    for _ in 0..40 {
        cmd.push_str("; A=$A$A");
    }
    cmd.push_str("; echo $A");
    let start = std::time::Instant::now();
    unresolved(&cmd, "$A");
    assert!(start.elapsed().as_secs() < 2);
}

#[test]
fn substituted_text_is_capped() {
    let cmd = format!("A={}; echo {}", "x".repeat(4000), "$A".repeat(5000));
    let start = std::time::Instant::now();
    let flow = shlens::parse(&cmd);
    let len: usize = flow
        .steps()
        .iter()
        .flat_map(|s| s.argv.iter())
        .map(String::len)
        .sum();
    assert!(len < 4 << 20, "{len}");
    assert!(start.elapsed().as_secs() < 2);
}

// ------------------------------------------------------------------ review findings

#[test]
fn declaration_arguments_shlens_does_not_read() {
    for cmd in [
        "unset $'P'",
        "unset {P,Q}",
        "unset P[0]",
        "unset 'P'",
        "unset \"P\"",
        "unset $(echo P)",
        "declare $'P=y'",
        "export {P,Q}=y",
    ] {
        unresolved(&format!("P=x; {cmd}; echo $P"), "$P");
    }
}

#[test]
fn substitutions_see_the_values_before_later_assignments() {
    // `$(…)` of an assignment runs before the assignments after it.
    let flow = shlens::parse("A=old; B=$(rm -rf \"$A\") A=new");
    assert_eq!(flow.files().deleted, ["old"]);
    let flow = shlens::parse("A=old; export B=$(rm -rf \"$A\") A=new");
    assert_eq!(flow.files().deleted, ["old"]);
    // A redirect after a list is opened for its last command, after the others ran.
    let flow = shlens::parse("A=old; A=new && cat < <(rm -rf \"$A\")");
    assert_eq!(flow.files().deleted, ["new"]);
}

#[test]
fn loops_that_change_how_values_are_read() {
    for (cmd, last) in [
        ("for i in 1 2; do P=x; f; echo $P; f() { P=y; }; done", "$P"),
        ("for i in 1 2; do P=1+1; echo $P; declare -i P; done", "$P"),
        (
            "for i in 1 2; do P=x; R=y; echo $P; declare -n R=P; done",
            "$P",
        ),
        ("P=x; for i in 1 2; do echo $P; unset \"$V\"; done", "$P"),
        ("P=x; for i in 1 2; do echo $P; read \"$V\"; done", "$P"),
        ("for i in 1 2; do P=x; echo $P; readonly P; done", "$P"),
        (
            "for i in 1 2; do P=x; echo $P; trap 'P=y' DEBUG; done",
            "$P",
        ),
        ("P=x; for i in 1 2; do echo $P; (( $V = 2 )); done", "$P"),
    ] {
        let flow = shlens::parse(cmd);
        let echo = flow
            .steps()
            .into_iter()
            .find(|s| s.argv.first().is_some_and(|a| a == "echo"))
            .unwrap();
        let w = command(&flow, echo.id).argv[1].clone();
        assert_eq!(w.text, last, "{cmd}");
        assert!(w.dynamic, "{cmd}");
    }
    // The header of `for ((…))` runs in this shell.
    unresolved(
        "for (( IFS=0; IFS<1; IFS++ )); do :; done; P=a1b; rm $P",
        "$P",
    );
}

#[test]
fn function_bodies_use_no_values() {
    // The body runs when called: IFS, attributes and other functions may differ then.
    unresolved("f() { local P=a/b; rm $P; }; IFS=/; f", "$P");
    // A call follows the body with the values of the call: `g` sets the local of `f`.
    resolved("f() { local P=x; g; echo $P; }; g() { P=y; }; f", "y");
    let flow = shlens::parse("f() { P=1+1; echo $P; }; declare -i P; f");
    let echo = flow
        .steps()
        .into_iter()
        .find(|s| s.argv.first().is_some_and(|a| a == "echo"))
        .unwrap();
    assert_eq!(echo.argv[1], "$P");
    unresolved("f() { local P=x; echo \"$P\"; }", "$P");
}

#[test]
fn arithmetic_evaluates_the_values_it_names() {
    for cmd in [
        "A='P=2'; (( A ))",
        "A='P=2'; echo $(( A ))",
        "A='P=2'; let A",
        "A='P=2'; [[ A -eq 2 ]]",
        "A=$(cat f); (( A ))",
        "A=$(cat f); : $(( A + 1 ))",
        "A='P=2'; echo ${X[A]}",
    ] {
        unresolved(&format!("P=1; {cmd}; echo $P"), "$P");
    }
    // A plain number or a value only from arithmetic can't assign.
    resolved("P=1; N=3; (( N + 1 )); echo $P", "1");
    resolved("P=1; N=$((N + 1)); echo $(( N * 2 )); echo $P", "1");
}

#[test]
fn declaration_options_that_dont_assign() {
    for cmd in [
        "declare -p P=new",
        "export -f P=new",
        "declare -f P=new",
        "declare -F P=new",
        "readonly -p P=new",
    ] {
        let src = format!("P=old; {cmd}; echo $P");
        assert_ne!(last_word(&src).text, "new", "{src}");
    }
}

#[test]
fn ifs_set_in_arithmetic_and_case_patterns() {
    unresolved(": $((IFS=1)); P=a1b; rm $P", "$P");
    unresolved("P=1; case 99 in $((P=2))) : ;; 99) echo $P ;; esac", "$P");
    unresolved("P=1; case 99 in $((P=2))) : ;; esac; echo $P", "$P");
}

#[test]
fn more_builtins_that_assign() {
    for cmd in [
        "wait -np P",
        "wait -n -p P",
        "compgen -cV P",
        "read -raP",
        "read -ra P",
        "printf \"$OPT\" P %s y",
        "wait $PID",
    ] {
        unresolved(&format!("P=old; {cmd}; echo $P"), "$P");
    }
    // `readonly` behind `builtin`: the next assignment fails.
    unresolved("builtin readonly P=x; P=y; echo $P", "$P");
    // A function name is matched as written.
    resolved("foo/bar() { P=y; }; P=x; foo/bar; echo $P", "y");
    resolved("foo/bar() { P=y; }; P=x; bar; echo $P", "x");
    // `+=` with a `~`: bash expands it.
    unresolved("P=a; P+=~/b; echo $P", "$P");
    // Assignments without a command are made before the redirect is opened.
    let flow = shlens::parse("P=old; P=new > \"$P\"");
    assert!(!flow.files().written.contains(&"old".to_string()));
}
