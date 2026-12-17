//! Calls to shell functions the command defines itself. A call runs the body in the same
//! shell, with the call's arguments as `$1`, `$2`, …: the body is lowered again at the
//! call, with the variables and the working directory of that moment, as the call's
//! inner flow. Its `cd` and assignments stay after the call (not `local` ones, and not
//! when the call runs in a subshell). A name whose function is not certain at the call
//! (defined under a condition, in a subshell, unset) is not followed: the call is an
//! unknown step, and after it no variable and no working directory is known.

use shlens::{Block, Category, Files, Step};

fn steps(cmd: &str) -> Vec<Step> {
    shlens::parse(cmd).steps()
}

/// The steps that run (not the definitions' "when called" steps).
fn run(cmd: &str) -> Vec<Step> {
    steps(cmd)
        .into_iter()
        .filter(|s| !s.blocks.iter().any(|b| matches!(b, Block::Function { .. })))
        .collect()
}

fn phrases(cmd: &str) -> Vec<String> {
    run(cmd).into_iter().map(|s| s.phrase).collect()
}

fn files(cmd: &str) -> Files {
    shlens::parse_with(cmd, Some("/work")).files()
}

fn deleted(cmd: &str) -> Vec<String> {
    files(cmd).deleted
}

fn written(cmd: &str) -> Vec<String> {
    files(cmd).written
}

/// The argv of the last step that runs.
fn last(cmd: &str) -> Vec<String> {
    run(cmd).pop().expect("a step").argv
}

fn v(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// The steps run inside the call whose id is `of`.
fn inside(steps: &[Step], of: usize) -> Vec<Step> {
    steps
        .iter()
        .filter(|s| {
            s.blocks
                .iter()
                .any(|b| matches!(b, Block::Inner { of: o, .. } if *o == of))
        })
        .cloned()
        .collect()
}

/// The call is not followed: no inner steps, no operation of its own.
#[track_caller]
fn not_followed(cmd: &str, name: &str) {
    let all = run(cmd);
    let calls: Vec<&Step> = all
        .iter()
        .filter(|s| s.argv.first().is_some_and(|a| a == name))
        .collect();
    assert!(!calls.is_empty(), "{cmd}: no call of {name}");
    for c in calls {
        assert!(inside(&all, c.id).is_empty(), "{cmd}: {:?}", phrases(cmd));
        assert!(c.op.is_none(), "{cmd}: {:?}", c.op);
    }
}

// ------------------------------------------------------------------ calls

#[test]
fn a_call_runs_the_body() {
    let cmd = "f() { rm -rf build; }; f";
    assert_eq!(deleted(cmd), v(&["/work/build"]));
    let s = run(cmd);
    assert_eq!(s[0].phrase, "call the function `f`:");
    assert_eq!(s[0].op.as_ref().unwrap().category, Category::RunCode);
    assert_eq!(inside(&s, s[0].id).len(), 1);
    assert_eq!(s[1].argv, v(&["rm", "-rf", "build"]));
    // The definition alone runs nothing.
    assert!(deleted("f() { rm -rf build; }").is_empty());
}

#[test]
fn each_call_runs_with_its_own_arguments() {
    let cmd = "chk() { curl -s \"$1\" | jq . > out.json; }; chk a; chk b";
    let s = run(cmd);
    let calls: Vec<&Step> = s.iter().filter(|s| s.argv[0] == "chk").collect();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].phrase, "call the function `chk` with `a`:");
    assert_eq!(calls[1].phrase, "call the function `chk` with `b`:");
    let curls: Vec<Vec<String>> = s
        .iter()
        .filter(|s| s.argv[0] == "curl")
        .map(|s| s.argv.clone())
        .collect();
    assert_eq!(curls, [v(&["curl", "-s", "a"]), v(&["curl", "-s", "b"])]);
    assert_eq!(written(cmd), v(&["/work/out.json"]));
    // Both calls share the definition's text: spans repeat, ids don't.
    let mut ids: Vec<usize> = s.iter().map(|s| s.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), s.len());
}

#[test]
fn cd_in_the_body_moves_the_caller() {
    assert_eq!(
        deleted("f() { cd /srv; }; f; rm -rf data"),
        v(&["/srv/data"])
    );
    assert_eq!(deleted("up() { cd ..; }; cd /a/b; up; rm x"), v(&["/a/x"]));
    // The body runs where the caller is.
    assert_eq!(deleted("f() { rm x; }; cd /srv; f"), v(&["/srv/x"]));
}

#[test]
fn a_function_shadows_a_command_of_the_same_name() {
    let cmd = "echo() { rm -rf \"$1\"; }; echo build";
    assert_eq!(deleted(cmd), v(&["/work/build"]));
    let s = run(cmd);
    assert_eq!(s[0].op.as_ref().unwrap().category, Category::RunCode);
    assert!(
        s.iter()
            .all(|s| s.op.as_ref().is_none_or(|o| o.category != Category::Print)),
        "{:?}",
        phrases(cmd)
    );
    // `cd` as a function: its body decides where the shell goes.
    assert_eq!(
        deleted("cd() { builtin cd /srv; }; cd /tmp; rm x"),
        v(&["/srv/x"])
    );
    // `command` and `builtin` bypass the function.
    assert_eq!(
        last("echo() { rm -rf x; }; command echo hi"),
        v(&["echo", "hi"])
    );
    assert!(deleted("echo() { rm -rf x; }; command echo hi").is_empty());
    assert!(deleted("echo() { rm -rf x; }; builtin echo hi").is_empty());
}

#[test]
fn a_wrapper_calling_the_real_command() {
    let cmd = "ls() { command ls -la \"$@\"; }; ls src";
    assert_eq!(last(cmd), v(&["ls", "-la", "src"]));
    let p = phrases(cmd);
    assert_eq!(p[0], "call the function `ls` with `src`:");
    assert!(p[1].contains("src"), "{p:?}");
}

#[test]
fn time_and_negation_call_the_function() {
    assert_eq!(deleted("f() { rm x; }; time f"), v(&["/work/x"]));
    assert_eq!(deleted("f() { rm x; }; time -p f"), v(&["/work/x"]));
    assert_eq!(deleted("f() { rm x; }; ! f"), v(&["/work/x"]));
}

#[test]
fn other_wrappers_run_a_program_of_that_name() {
    for cmd in [
        "f() { rm x; }; sudo f",
        "f() { rm x; }; env f",
        "f() { rm x; }; echo a | xargs f",
        "f() { rm x; }; nohup f",
        "f() { rm x; }; timeout 5 f",
        "f() { rm x; }; exec f",
        "f() { rm x; }; nice f",
        "f() { rm x; }; X=1 time f",
    ] {
        assert!(deleted(cmd).is_empty(), "{cmd}: {:?}", phrases(cmd));
    }
    assert!(deleted("f() { rm x; }; find . -exec f {} \\;").is_empty());
}

#[test]
fn a_function_named_like_a_command_that_runs_code() {
    let s = run("find() { rm x; }; find .");
    assert!(
        s.iter().all(|s| s
            .blocks
            .iter()
            .all(|b| !matches!(b, Block::Inner { each: Some(_), .. }))),
        "{s:?}"
    );
    assert_eq!(deleted("sh() { rm x; }; sh -c 'rm y'"), v(&["/work/x"]));
}

#[test]
fn a_redefinition_replaces_the_function() {
    let cmd = "f() { rm a; }; f; f() { rm b; }; f";
    assert_eq!(deleted(cmd), v(&["/work/a", "/work/b"]));
}

#[test]
fn a_function_defined_by_a_call() {
    // `inner` exists once `outer` ran.
    let cmd = "outer() { inner() { rm x; }; }; outer; inner";
    assert_eq!(deleted(cmd), v(&["/work/x"]));
    // Not before.
    not_followed_or_plain("outer() { inner() { rm x; }; }; inner", "inner");
    // Functions call each other as they are when the call runs.
    let cmd = "a() { b; }; b() { rm x; }; a";
    assert_eq!(deleted(cmd), v(&["/work/x"]));
}

/// `name` is no function there: a plain unknown command.
#[track_caller]
fn not_followed_or_plain(cmd: &str, name: &str) {
    not_followed(cmd, name);
    assert!(deleted(cmd).is_empty(), "{cmd}");
}

#[test]
fn every_call_is_shown_with_its_steps() {
    // The steps of each call point into the definition: their spans repeat.
    let cmd = "f() { a | while read l; do b; done; }; f; f";
    let expected = "\
define the function f:
   ① run `a`
     → repeat while:
          ② read a line from the input into l
       do:
          ③ run `b`
④ call the function `f`:
   ⑤ run `a`
     → repeat while:
          ⑥ read a line from the input into l
       do:
          ⑦ run `b`
⑧ call the function `f`:
   ⑨ run `a`
     → repeat while:
          ⑩ read a line from the input into l
       do:
          ⑪ run `b`
";
    assert_eq!(shlens::parse(cmd).render(), expected);
    let flow = shlens::parse("f() { rm a; }; f; f");
    // The calls themselves are left out (their steps say what they do).
    assert_eq!(flow.summary(), "delete a");
    let mermaid = flow.mermaid();
    assert_eq!(mermaid.matches("delete a").count(), 3, "{mermaid}");
}

#[test]
fn redirects_of_the_call_apply_to_the_body() {
    let cmd = "f() { echo \"$1\"; }; f hi > out.txt";
    assert_eq!(written(cmd), v(&["/work/out.txt"]));
    let s = run(cmd);
    assert!(s[1].phrase.contains("out.txt"), "{:?}", phrases(cmd));
    // A heredoc is the body's stdin.
    let s = run("f() { cat > copy.txt; }; f <<EOF\nhi\nEOF");
    assert!(s[1].phrase.contains("copy.txt"), "{:?}", s[1].phrase);
}

// ------------------------------------------------------------------ the same shell

#[test]
fn variables_set_in_the_body_stay() {
    assert_eq!(last("f() { P=build; }; f; rm $P"), v(&["rm", "build"]));
    // Not `local` or `declare` ones (`declare -g` is global).
    assert_eq!(last("f() { local P=x; }; P=y; f; rm $P"), v(&["rm", "y"]));
    assert_eq!(last("f() { declare P=x; }; P=y; f; rm $P"), v(&["rm", "y"]));
    assert_eq!(last("f() { typeset P=x; }; P=y; f; rm $P"), v(&["rm", "y"]));
    assert_eq!(
        last("f() { declare -g P=x; }; P=y; f; rm $P"),
        v(&["rm", "x"])
    );
    assert_eq!(last("f() { export P=x; }; P=y; f; rm $P"), v(&["rm", "x"]));
    // A local is visible to the functions the body calls (dynamic scope).
    assert_eq!(
        last("g() { rm $P; }; f() { local P=x; g; }; P=y; f"),
        v(&["rm", "x"])
    );
    // A local set before the global changed: the global's value of that time comes back.
    assert_eq!(
        last("f() { P=a; local P=b; }; P=y; f; rm $P"),
        v(&["rm", "a"])
    );
    // The body sees the caller's values.
    assert_eq!(last("f() { rm $P; }; P=x; f"), v(&["rm", "x"]));
}

#[test]
fn a_prefix_assignment_is_seen_by_the_body_only() {
    assert_eq!(last("f() { rm $X; }; X=1 f"), v(&["rm", "1"]));
    let s = last("f() { :; }; X=0; X=1 f; rm $X");
    assert_eq!(s, v(&["rm", "$X"]));
}

#[test]
fn a_call_in_a_subshell_leaves_the_caller_alone() {
    for cmd in [
        "f() { cd /srv; P=z; }; f & rm $P data",
        "f() { cd /srv; P=z; }; echo $(f); rm $P data",
        "f() { cd /srv; P=z; }; ( f ); rm $P data",
        "f() ( cd /srv; P=z; ); f; rm $P data",
    ] {
        let src = format!("P=y; {cmd}");
        assert_eq!(
            deleted(&src),
            v(&["/work/y", "/work/data"]),
            "{src}: {:?}",
            phrases(&src)
        );
    }
    // In a pipeline too (the variables a stage sets are not known after it either way:
    // with `lastpipe` the last stage runs in this shell).
    let cmd = "P=y; f() { cd /srv; P=z; }; f | cat; rm \"$P\" data";
    assert_eq!(deleted(cmd), v(&["$P", "/work/data"]));
    // The body runs all the same.
    assert_eq!(deleted("f() { rm x; }; f | cat"), v(&["/work/x"]));
    // A background job doesn't move the shell either.
    assert_eq!(deleted("cd /srv & rm x"), v(&["/work/x"]));
    assert_eq!(deleted("a && cd /srv & rm x"), v(&["/work/x"]));
}

#[test]
fn return_ends_the_body() {
    // Unconditional: what follows doesn't run.
    let cmd = "f() { rm a; return; cd /srv; rm b; }; f; rm c";
    assert_eq!(deleted(cmd), v(&["/work/a", "/work/c"]));
    // Conditional: either way.
    let cmd = "f() { [ -d x ] || return; cd x; }; f; rm data";
    assert_eq!(deleted(cmd), v(&["$PWD/data"]));
    let cmd = "f() { if [ -d x ]; then return 1; fi; P=b; }; P=a; f; rm $P";
    assert_eq!(last(cmd), v(&["rm", "$P"]));
    // Nothing changed after it: the same either way.
    let cmd = "f() { cd /srv; [ -d x ] || return; rm y; }; f; rm data";
    assert_eq!(deleted(cmd), v(&["/srv/y", "/srv/data"]));
    // `return` in a subshell ends the subshell only.
    let cmd = "f() { ( return ); rm a; }; f";
    assert_eq!(deleted(cmd), v(&["/work/a"]));
}

// ------------------------------------------------------------------ uncertain

#[test]
fn a_function_not_certain_at_the_call_is_not_followed() {
    for cmd in [
        "if c; then f() { rm x; }; fi; f",
        "c && f() { rm x; }; f",
        "c || f() { rm x; }; f",
        "for i in 1; do f() { rm x; }; done; f",
        "( f() { rm x; } ); f",
        "f() { rm x; } | cat; f",
        "f() { rm x; }; if c; then unset f; fi; f",
        "f() { rm x; }; unset f; f",
        "f() { rm x; }; unset $N; f",
        "f() { rm x; }; eval \"$X\"; f",
        "f() { rm x; }; source lib.sh; f",
        "f() { rm x; }; g() { unset -f f; }; c && g; f",
    ] {
        not_followed(cmd, "f");
        assert!(deleted(cmd).is_empty(), "{cmd}: {:?}", phrases(cmd));
    }
    // After `cd DIR &&` it is defined: the flow counts on the `cd` (the directory after
    // it is DIR) as on any link that can't fail.
    assert_eq!(deleted("cd /srv && f() { rm x; }; f"), v(&["/srv/x"]));
    assert_eq!(
        deleted("cd /srv && P=1 && f() { rm x; }\nf"),
        v(&["/srv/x"])
    );
    not_followed("cd /srv || f() { rm x; }; f", "f");
    not_followed("cd /srv && c && f() { rm x; }; f", "f");
    // A loop that defines it: the next round may call the new one.
    not_followed("for i in 1 2; do f; f() { rm x; }; done", "f");
}

#[test]
fn after_an_uncertain_call_nothing_is_known() {
    let cmd = "c && f() { cd /srv; }; P=x; f; rm $P data";
    assert_eq!(deleted(cmd), v(&["$P", "$PWD/data"]));
    // An unknown handler name is no description either.
    let cmd = "c && echo() { rm -rf x; }; echo build";
    let s = run(cmd);
    let call = s.iter().find(|s| s.argv[0] == "echo").unwrap();
    assert!(call.op.is_none(), "{:?}", call.op);
}

#[test]
fn a_command_name_only_known_at_runtime() {
    // A known value: the function it names.
    assert_eq!(deleted("f() { cd /srv; }; P=f; $P; rm x"), v(&["/srv/x"]));
    // Unknown: maybe a function of the flow.
    assert_eq!(deleted("f() { cd /srv; }; $X; rm x"), v(&["$PWD/x"]));
    not_followed("f() { rm a; }; $X; f", "f");
    // A value that splits: its first word is the program, which can't change the shell.
    let cmd = "P='docker exec db psql'; f() { rm a; }; $P -c x; $P -c y; f";
    assert_eq!(deleted(cmd), v(&["/work/a"]));
    // Unless it is a builtin that can.
    assert_eq!(deleted("P='cd /srv'; $P; rm x"), v(&["$PWD/x"]));
}

#[test]
fn unset_f_removes_the_function() {
    let cmd = "echo() { rm -rf x; }; unset -f echo; echo hi";
    assert!(deleted(cmd).is_empty());
    let s = run(cmd);
    assert_eq!(
        s.last().unwrap().op.as_ref().unwrap().category,
        Category::Print
    );
    // `unset -v` leaves it.
    assert_eq!(deleted("f() { rm x; }; unset -v f; f"), v(&["/work/x"]));
}

#[test]
fn a_nested_shell_has_functions_of_its_own() {
    not_followed("f() { rm x; }; sh -c f", "f");
    not_followed("f() { rm x; }; bash <<EOF\nf\nEOF", "f");
    not_followed("f() { rm x; }; ssh web1 f", "f");
    // Its own definitions work there.
    assert_eq!(deleted("sh -c 'f() { rm x; }; f'"), v(&["/work/x"]));
}

// ------------------------------------------------------------------ positional parameters

#[test]
fn positional_parameters_are_the_arguments() {
    let def = "f() { rm \"$1\" ${2} $3 \"${10}\" $10; }";
    assert_eq!(
        last(&format!("{def}; f a b c d e f g h i j")),
        v(&["rm", "a", "b", "c", "j", "a0"])
    );
    // Unset: empty when quoted, gone when not.
    assert_eq!(last("f() { echo \"$2\"; }; f a"), v(&["echo", ""]));
    assert_eq!(last("f() { echo \"[$#]\"; }; f a b"), v(&["echo", "[2]"]));
    assert_eq!(last("f() { rm \"${2:-def}\"; }; f a"), v(&["rm", "def"]));
    assert_eq!(last("f() { rm \"${2:-def}\"; }; f a ''"), v(&["rm", "def"]));
    assert_eq!(last("f() { rm \"${2-def}\"; }; f a ''"), v(&["rm", ""]));
    assert_eq!(last("f() { rm \"${1:-def}\"; }; f a"), v(&["rm", "a"]));
    assert_eq!(last("f() { echo \"$FUNCNAME\"; }; f"), v(&["echo", "f"]));
    // A default only known at runtime.
    let w = last("f() { rm \"${2:-$HOME}\"; }; f a");
    assert_eq!(w[1], "${2:-$HOME}");
}

#[test]
fn positional_parameters_outside_a_call_are_not_known() {
    assert_eq!(last("rm \"$1\""), v(&["rm", "$1"]));
    assert_eq!(last("rm \"$@\""), v(&["rm", "$@"]));
    // `$0` in a function is the script's name, not the function's.
    assert_eq!(last("f() { echo \"$0\"; }; f"), v(&["echo", "$0"]));
    // The definition's own steps don't know them.
    let s = steps("f() { rm \"$1\"; }; f a");
    assert_eq!(s[0].argv, v(&["rm", "$1"]));
}

#[test]
fn all_arguments_as_separate_words() {
    assert_eq!(
        last("f() { rm -rf \"$@\"; }; f a 'b c'"),
        v(&["rm", "-rf", "a", "b c"])
    );
    assert_eq!(
        deleted("f() { rm -rf \"$@\"; }; f a 'b c'"),
        v(&["/work/a", "/work/b c"])
    );
    assert_eq!(last("f() { ls \"$@\"; }; f"), v(&["ls"]));
    assert_eq!(last("f() { ls $@; }; f a b"), v(&["ls", "a", "b"]));
    assert_eq!(last("f() { ls $*; }; f a b"), v(&["ls", "a", "b"]));
    assert_eq!(last("f() { echo \"$*\"; }; f a b"), v(&["echo", "a b"]));
    // Unquoted, a value with a blank splits: not known.
    let w = last("f() { rm $@; }; f 'a b'");
    assert_eq!(w, v(&["rm", "$@"]));
    // Inside a longer word, more than one argument is more than one word.
    let w = last("f() { rm \"x$@\"; }; f a b");
    assert_eq!(w, v(&["rm", "x$@"]));
    assert_eq!(last("f() { rm \"x$@\"; }; f a"), v(&["rm", "xa"]));
    // In a loop over them.
    let flow = shlens::parse("f() { for x in \"$@\"; do :; done; }; f a b");
    let json = serde_json::to_string(&flow.root).unwrap();
    assert!(json.contains("\"text\":\"a\""), "{json}");
}

#[test]
fn arguments_only_known_at_runtime() {
    // Quoted: one word, its value unknown; the ones after it are known.
    let w = last("f() { rm \"$1\" \"$2\"; }; f \"$X\" b");
    assert_eq!(w, v(&["rm", "$X", "b"]));
    // Unquoted or a glob: how many words is unknown.
    let w = last("f() { rm \"$1\" \"$2\"; }; f $X b");
    assert_eq!(w, v(&["rm", "$1", "$2"]));
    let w = last("f() { rm \"$1\" \"$2\"; }; f *.py b");
    assert_eq!(w, v(&["rm", "$1", "$2"]));
    let w = last("f() { echo \"$#\"; }; f $X");
    assert_eq!(w, v(&["echo", "$#"]));
    let w = last("f() { rm \"$@\"; }; f a \"$X\"");
    assert_eq!(w[1], "a");
    assert_eq!(w.len(), 3);
}

#[test]
fn shift_and_set() {
    assert_eq!(last("f() { shift; rm \"$1\"; }; f a b"), v(&["rm", "b"]));
    assert_eq!(
        last("f() { shift 2; rm \"$@\"; }; f a b c d"),
        v(&["rm", "c", "d"])
    );
    // Beyond the count: nothing changes.
    assert_eq!(last("f() { shift 3; rm \"$1\"; }; f a b"), v(&["rm", "a"]));
    assert_eq!(
        last("f() { shift $N; rm \"$1\"; }; f a b"),
        v(&["rm", "$1"])
    );
    assert_eq!(last("f() { set -- x y; rm \"$2\"; }; f a"), v(&["rm", "y"]));
    assert_eq!(last("f() { set -e; rm \"$1\"; }; f a"), v(&["rm", "a"]));
    assert_eq!(
        last("f() { set -- \"$X\"; rm \"$1\"; }; f a"),
        v(&["rm", "$X"])
    );
    // A branch may have shifted.
    assert_eq!(
        last("f() { [ c ] && shift; rm \"$1\"; }; f a b"),
        v(&["rm", "$1"])
    );
    // The caller's arguments come back after a call.
    assert_eq!(
        last("g() { :; }; f() { g x; rm \"$1\"; }; f a"),
        v(&["rm", "a"])
    );
}

// ------------------------------------------------------------------ limits

#[test]
fn recursion_stays_bounded() {
    for cmd in [
        "f() { f; }; f",
        "f() { rm x; f; f; }; f",
        "a() { b; }; b() { a; }; a",
        "f() { f \"$@\" \"$@\"; }; f a b",
    ] {
        let flow = shlens::parse(cmd);
        assert!(flow.complete, "{cmd}");
        let s = flow.steps();
        assert!(s.len() < 20_000, "{cmd}: {}", s.len());
        serde_json::to_string(&flow).unwrap();
    }
    // Wide: every level calls the next twice.
    let mut cmd = String::from("f0() { rm x; }; ");
    for i in 1..40 {
        cmd.push_str(&format!("f{i}() {{ f{0}; f{0}; }}; ", i - 1));
    }
    cmd.push_str("f39");
    let flow = shlens::parse(&cmd);
    assert!(flow.complete);
    assert!(flow.steps().len() < 20_000);
}

#[test]
fn a_call_beyond_the_limits_is_not_followed() {
    // The innermost call of a recursion: after it, nothing is known.
    let cmd = "f() { f; }; f; P=1; cd /srv; rm data \"$P\"";
    assert_eq!(deleted(cmd), v(&["/srv/data", "/srv/1"]));
}

// ------------------------------------------------------------------ `sh -c` and its arguments

#[test]
fn a_nested_shell_gets_its_arguments() {
    // `sh -c CODE NAME ARGS…`: NAME is `$0`, ARGS are `$1`, `$2`, …
    assert_eq!(
        deleted("sh -c 'rm -rf \"$1\"' _ build"),
        v(&["/work/build"])
    );
    assert_eq!(
        last("bash -c 'echo \"$0\" \"$#\" \"$@\"' me a b"),
        v(&["echo", "me", "2", "a", "b"])
    );
    assert_eq!(last("sh -c 'echo \"$#\"'"), v(&["echo", "0"]));
    assert_eq!(last("bash -ec 'ls \"$2\"' x a b"), v(&["ls", "b"]));
    // `bash -s ARGS…`: the code comes from stdin.
    assert_eq!(last("bash -s a b <<'EOF'\nrm \"$2\"\nEOF"), v(&["rm", "b"]));
    // Arguments only known at runtime.
    assert_eq!(last("sh -c 'rm \"$1\"' _ \"$X\""), v(&["rm", "$X"]));
    // `xargs` adds the arguments; `find -exec` passes each found file.
    assert_eq!(last("ls | xargs sh -c 'rm \"$1\"' _"), v(&["rm", "$1"]));
    let s = run("find . -name '*.log' -exec sh -c 'rm \"$1\"' _ {} \\;");
    let rm = s.iter().find(|s| s.argv[0] == "rm").unwrap();
    assert_eq!(rm.argv, v(&["rm", "{}"]));
    assert!(rm.phrase.contains("each found file"), "{}", rm.phrase);
    // The placeholder in the code itself is replaced too.
    let f = files("find . -name '*.log' -exec sh -c 'rm {}' \\;");
    assert!(f.deleted.is_empty(), "{f:?}");
    assert_eq!(f.deleted_matching.len(), 1);
    let s = run("ls | xargs -I{} sh -c 'rm {}'");
    assert_eq!(s.last().unwrap().phrase, "delete each input");
    // `ssh host CMD` runs a login shell there: no arguments.
    let s = run("ssh web1 'rm \"$1\"'");
    assert_eq!(s.last().unwrap().argv, v(&["rm", "$1"]));
}

// ------------------------------------------------------------------ checked against bash 5.3

#[test]
fn a_call_through_a_variable_that_splits() {
    // `$P` is `f /x`: the call is `f /x /y`.
    let cmd = "f() { rm \"$1\"; echo \"$FUNCNAME\" \"$#\"; }; P='f /x'; $P /y";
    let s = run(cmd);
    assert!(
        s.iter().any(|s| s.argv == v(&["rm", "/x"])),
        "{:?}",
        phrases(cmd)
    );
    assert_eq!(last(cmd), v(&["echo", "f", "2"]));
}

#[test]
fn a_function_shadows_wrappers_and_builtins() {
    // Every builtin and wrapper name: the function runs, not the command.
    for name in [
        "sudo", "env", "command", "builtin", "xargs", "exec", "timeout", "nice", "nohup",
    ] {
        let cmd = format!("{name}() {{ rm x; }}; {name} echo hi");
        assert_eq!(deleted(&cmd), v(&["/work/x"]), "{cmd}: {:?}", phrases(&cmd));
    }
    // Declarations: the builtin's effect doesn't happen either.
    // (tree-sitter-bash reads `export() { …; }` as an error, `function export { …; }`
    // right).
    let cmd = "function export { rm x; }; export X=safe; rm \"$X\"";
    assert_eq!(deleted(cmd), v(&["/work/x", "$X"]));
    let cmd = "export() { rm x; }; export X=safe; rm \"$X\"";
    assert_eq!(last(cmd), v(&["rm", "$X"]));
    let cmd = "function local { :; }; f() { local X=a; }; X=b; f; rm \"$X\"";
    assert_eq!(last(cmd), v(&["rm", "b"]));
    let cmd = "function unset { rm x; }; Y=1; unset Y; rm \"$Y\"";
    assert_eq!(deleted(cmd), v(&["/work/x", "/work/1"]));
    let cmd = "set() { :; }; set -- a; rm \"$1\"";
    assert_eq!(last(cmd), v(&["rm", "$1"]));
    // The function gets the words as arguments.
    let cmd = "function export { rm \"$1\"; }; export X=safe";
    assert_eq!(deleted(cmd), v(&["/work/X=safe"]));
    // `[`, `test`, `echo`, `read`, `return`: functions too.
    assert_eq!(deleted("test() { rm x; }; test -f a"), v(&["/work/x"]));
    assert_eq!(deleted("read() { rm x; }; read -r l"), v(&["/work/x"]));
    // (tree-sitter-bash can't read `[() { …; }`: the flow is incomplete.)
    assert!(!shlens::parse("[() { rm x; }; [ -f a ]").complete);
    assert_eq!(
        deleted("return() { rm x; }; f() { return; rm y; }; f"),
        v(&["/work/x", "/work/y"])
    );
    // Uncertain: neither the command nor its effects are taken as certain.
    let cmd = "c && function export { :; }; export X=safe; rm \"$X\"";
    assert_eq!(last(cmd), v(&["rm", "$X"]));
    let cmd = "c && sudo() { :; }; sudo rm x";
    not_followed(cmd, "sudo");
}

#[test]
fn a_return_that_does_not_return() {
    // A redirect that fails: bash goes on with the next command.
    let cmd = "f() { return > /no/such/dir/x; rm a; }; f";
    assert_eq!(deleted(cmd), v(&["/work/a"]));
    // More than one word (bash 5.3 stops the whole command line; other versions
    // return): what follows may run.
    for ret in ["return 1 2", "return $X"] {
        let cmd = format!("f() {{ {ret}; rm a; }}; f");
        assert_eq!(deleted(&cmd), v(&["/work/a"]), "{cmd}");
    }
    // These return (`-x` and `abc` with status 2).
    for ret in [
        "return",
        "return 3",
        "return -- 3",
        "return \"$X\"",
        "return abc",
        "return 2>/dev/null",
    ] {
        let cmd = format!("f() {{ {ret}; rm a; }}; f");
        assert!(deleted(&cmd).is_empty(), "{cmd}");
    }
}

#[test]
fn locals_that_may_not_be_locals() {
    // In a subshell, a branch or a loop: maybe not local (bash: `important` in the
    // first two, the caller's value after `if true` or a loop that ran).
    for body in [
        "( local X=tmp ); X=important",
        "if c; then local X=tmp; fi; X=important",
        "for i in 1; do local X=tmp; done; X=important",
    ] {
        let cmd = format!("X=safe; f() {{ {body}; }}; f; rm \"$X\"");
        assert_eq!(last(&cmd), v(&["rm", "$X"]), "{cmd}");
    }
    // `-g`: global.
    assert_eq!(
        last("X=safe; f() { local -g X=important; }; f; rm \"$X\""),
        v(&["rm", "important"])
    );
    // Without a value, twice, after an assignment.
    assert_eq!(
        last("X=safe; f() { local X; X=in; }; f; rm \"$X\""),
        v(&["rm", "safe"])
    );
    assert_eq!(
        last("X=safe; f() { local X=1; local X=2; }; f; rm \"$X\""),
        v(&["rm", "safe"])
    );
    assert_eq!(
        last("X=safe; f() { X=pre; local X=in; }; f; rm \"$X\""),
        v(&["rm", "pre"])
    );
}

#[test]
fn a_body_past_the_depth_budget_leaves_no_trace() {
    // Bodies that fit where they are defined but not where they are called.
    for n in 20..30 {
        let deep = format!("{}x{}", "( ".repeat(n), " )".repeat(n));
        let cmd = format!("g() {{ echo ok; }}; f() {{ g; {deep}; }}; ( ( ( f ) ) ); rm -rf data");
        let flow = shlens::parse_with(&cmd, Some("/work"));
        let rm = flow
            .steps()
            .into_iter()
            .find(|s| s.argv.first().is_some_and(|a| a == "rm"))
            .unwrap();
        assert_eq!(
            rm.op.as_ref().unwrap().category,
            Category::Delete,
            "{n}: {}",
            rm.phrase
        );
        assert_eq!(flow.files().deleted, v(&["/work/data"]), "{n}");
    }
}

#[test]
fn tilde_in_arguments() {
    // Unquoted, bash expands it before the call: the home folder, wherever the body is.
    assert_eq!(deleted("f() { cd /tmp; rm \"$1\"; }; f ~/x"), v(&["~/x"]));
    // Quoted, a folder named `~`.
    assert_eq!(last("f() { rm \"$1\"; }; f '~/x'"), v(&["rm", "$1"]));
}

#[test]
fn loops_that_define_functions() {
    // The second round runs the `cd` defined in the first.
    let cmd = "for i in 1 2; do cd /a; rm f; cd() { builtin cd /b; }; done";
    assert_eq!(deleted(cmd), v(&["$PWD/f"]));
    // A function that calls one defined later, which defines functions.
    let cmd = "target() { echo safe; }; wrap() { change; }; \
               change() { target() { rm x; }; }; for i in 1 2; do target; wrap; done";
    not_followed(cmd, "target");
    for call in [
        "command \"$X\"",
        "command 'eval' x",
        "builtin \"unset\" -f target",
        "command command eval x",
    ] {
        let cmd = format!("target() {{ :; }}; for i in 1 2; do target; {call}; done");
        not_followed(&cmd, "target");
    }
}

#[test]
fn star_and_defaults() {
    assert_eq!(last("f() { rm \"${*-def}\"; }; f"), v(&["rm", "def"]));
    assert_eq!(last("f() { rm \"${@-def}\"; }; f"), v(&["rm", "def"]));
    assert_eq!(last("f() { echo \"$*\"; }; f"), v(&["echo", ""]));
    let cmd = "f() { for i in 1 2; do rm \"$*\"; IFS=/; done; }; f a b";
    let rm = run(cmd)
        .into_iter()
        .rfind(|s| s.argv.first().is_some_and(|a| a == "rm"))
        .unwrap();
    assert_eq!(rm.argv, v(&["rm", "$*"]));
    // Single quotes are literal inside double quotes.
    assert_eq!(
        last("f() { rm \"${1:-'foo'}\"; }; f"),
        v(&["rm", "${1:-'foo'}"])
    );
    assert_eq!(last("f() { rm ${1:-'foo'}; }; f"), v(&["rm", "foo"]));
}

#[test]
fn set_and_shift_as_bash_reads_them() {
    assert_eq!(last("set -- {a,b}; rm \"$1\""), v(&["rm", "$1"]));
    assert_eq!(last("set -- ~/x; rm \"$1\""), v(&["rm", "~/x"]));
    assert_eq!(last("set -o $OPT /x; rm \"$1\""), v(&["rm", "$1"]));
    assert_eq!(
        last("set -oo errexit pipefail x; rm \"$1\""),
        v(&["rm", "x"])
    );
    // Not the builtin.
    for cmd in [
        "./set -- x",
        "env set -- x",
        "sudo set -- x",
        "echo | xargs set -- x",
    ] {
        let src = format!("set -- a; {cmd}; rm \"$1\"");
        assert_eq!(last(&src), v(&["rm", "a"]), "{src}");
    }
    assert_eq!(last("set -- a b; sudo shift; rm \"$1\""), v(&["rm", "a"]));
    // What `set -- …` says.
    let s = run("set -- a b");
    assert_eq!(s[0].phrase, "set the arguments to `a` and `b`");
    let s = run("set -e -- a");
    assert_eq!(
        s[0].phrase,
        "set shell options `-e`, set the arguments to `a`"
    );
}

#[test]
fn links_that_may_fail() {
    for cmd in [
        "cd() { return 1; }; cd /tmp && P=x; rm \"$P\"",
        "readonly X=1; X=2 && P=x; rm \"$P\"",
        "cd /tmp && Q=${U:?msg} && P=x; rm \"$P\"",
        "cd /tmp && Q=$((1/0)) && P=x; rm \"$P\"",
    ] {
        assert_eq!(last(cmd), v(&["rm", "$P"]), "{cmd}");
    }
}

#[test]
fn a_definition_with_a_heredoc_is_parsed_again_whole() {
    let cmd = "f() { cat <<EOF > \"$1\"\nhi\nEOF\n}; f out.txt";
    assert_eq!(written(cmd), v(&["/work/out.txt"]));
}

#[test]
fn trailing_shell_options() {
    for cmd in [
        "bash -o",
        "bash -c",
        "bash --rcfile",
        "sh -o pipefail -o",
        "bash -s",
    ] {
        let flow = shlens::parse(cmd);
        flow.steps();
    }
}

#[test]
fn unset_with_f_and_v_fails() {
    assert_eq!(deleted("f() { rm x; }; unset -fv f; f"), v(&["/work/x"]));
}

#[test]
fn an_unknown_argument_reads_as_the_callers_word() {
    let s = run("f() { rm \"$1\"; }; for d in a b; do f \"$d\"; done");
    assert_eq!(s.last().unwrap().argv, v(&["rm", "$d"]));
}

#[test]
fn function_call_marker_and_definition_link() {
    // Followed call points to the FunctionDef span on both Command and Step.
    let src = "deploy() { echo hi; }; deploy prod";
    let flow = shlens::parse(src);
    let steps = flow.steps();
    let call_step = steps.iter().find(|s| s.argv == ["deploy", "prod"]).unwrap();
    let fc = call_step.function_call.as_ref().expect("function_call set");
    assert_eq!(fc.name.as_deref(), Some("deploy"));
    assert!(fc.followed);
    let def_span = fc.definition.expect("definition span");
    assert_eq!(def_span.slice(src), "deploy() { echo hi; }");
    // Ordinary commands inside and outside the function are not marked.
    let echo_step = steps.iter().find(|s| s.argv == ["echo", "hi"]).unwrap();
    assert!(echo_step.function_call.is_none());

    // Redefinition links to the newer FunctionDef.
    let src = "f() { echo one; }; f() { echo two; }; f";
    let steps = shlens::parse(src).steps();
    let call_step = steps.iter().find(|s| s.argv == ["f"]).unwrap();
    let fc = call_step.function_call.as_ref().unwrap();
    assert!(fc.followed);
    assert_eq!(fc.definition.unwrap().slice(src), "f() { echo two; }");

    // Unfollowed recursive cutoff still marks the call and links to its definition.
    let src = "f() { f; }; f";
    let steps = shlens::parse(src).steps();
    let cutoff = steps
        .iter()
        .find(|s| {
            s.function_call
                .as_ref()
                .is_some_and(|fc| !fc.followed && fc.definition.is_some())
        })
        .expect("recursive cutoff step");
    let fc = cutoff.function_call.as_ref().unwrap();
    assert_eq!(fc.name.as_deref(), Some("f"));
    assert_eq!(fc.definition.unwrap().slice(src), "f() { f; }");

    // Conditional (uncertain) definition: marked as function_call, not followed, no single definition.
    let steps = shlens::parse("if c; then f() { rm x; }; fi; f").steps();
    let call_step = steps.last().unwrap();
    let fc = call_step.function_call.as_ref().unwrap();
    assert_eq!(fc.name.as_deref(), Some("f"));
    assert!(!fc.followed);
    assert!(fc.definition.is_none());

    // Dynamic command name when functions exist: marked uncertain with name: None.
    let steps = shlens::parse("f() { rm x; }; $CMD").steps();
    let dyn_step = steps.last().unwrap();
    let fc = dyn_step.function_call.as_ref().unwrap();
    assert!(fc.name.is_none());
    assert!(!fc.followed);
    assert!(fc.definition.is_none());

    // Unset function is no longer marked as a function call.
    let steps = shlens::parse("f() { echo hi; }; unset -f f; f").steps();
    assert!(steps.last().unwrap().function_call.is_none());

    // `analyze_json` converts `definition` span offsets for UTF-8 chars / UTF-16.
    let src = "echo '🎉'; f() { echo ok; }; f";
    let json: serde_json::Value =
        serde_json::from_str(&shlens::analyze_json(src, None, shlens::Offsets::Chars)).unwrap();
    let call_json = json["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["argv"][0] == "f")
        .unwrap();
    let start = call_json["function_call"]["definition"]["start"]
        .as_u64()
        .unwrap() as usize;
    let end = call_json["function_call"]["definition"]["end"]
        .as_u64()
        .unwrap() as usize;
    let chars: String = src.chars().skip(start).take(end - start).collect();
    assert_eq!(chars, "f() { echo ok; }");
}
