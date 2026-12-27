//! Redirects count for every command, also for one shlens has no description for.

use shlens::{Category, EdgeKind};

fn phrases(cmd: &str) -> Vec<String> {
    shlens::parse(cmd)
        .steps()
        .iter()
        .map(|s| s.phrase.clone())
        .collect()
}

#[test]
fn output_of_an_unknown_command_is_a_written_file() {
    let flow = shlens::parse("mytool status --all > out.txt && wc -l out.txt");
    assert_eq!(
        phrases(&flow.source),
        [
            "run `mytool status --all`, save to out.txt",
            "count lines in out.txt"
        ]
    );
    assert_eq!(flow.files().written, ["out.txt"]);
    assert_eq!(flow.summary(), "mytool status, count lines");
    let graph = flow.graph();
    assert!(
        graph
            .edges
            .iter()
            .any(|e| e.kind == EdgeKind::File && e.label.as_deref() == Some("out.txt")),
        "{:?}",
        graph.edges
    );
}

#[test]
fn appended_output_of_an_unknown_command() {
    let flow = shlens::parse_with("cd ci && mytool >> build.log 2>&1", Some("/repo"));
    assert_eq!(flow.steps()[1].phrase, "run `mytool`, append to build.log");
    assert_eq!(flow.files().written, ["/repo/ci/build.log"]);
}

#[test]
fn input_file_of_an_unknown_command() {
    let flow = shlens::parse("mysql app < dump.sql");
    assert_eq!(
        phrases(&flow.source),
        ["run `mysql app`, input from dump.sql"]
    );
    assert_eq!(flow.files().read, ["dump.sql"]);
}

#[test]
fn errors_sent_to_a_file() {
    let flow = shlens::parse("pytest -q 2> err.log; grep -rn foo src > out.txt 2>> warn.txt");
    assert_eq!(
        phrases(&flow.source),
        [
            "run the tests, errors to err.log",
            "search src for `foo`, save to out.txt, errors to warn.txt"
        ]
    );
    assert_eq!(flow.files().written, ["err.log", "out.txt", "warn.txt"]);
}

#[test]
fn errors_of_a_block_sent_to_a_file() {
    let flow = shlens::parse("{ make; ls src | sort; } 2> err.log");
    assert_eq!(flow.files().written, ["err.log"]);
    assert!(
        phrases(&flow.source)
            .iter()
            .all(|p| p.ends_with("errors to err.log"))
    );
}

#[test]
fn an_unknown_command_without_a_file_has_no_operation() {
    for cmd in [
        "mytool status",
        "mytool status > /dev/null 2>&1",
        "mytool build . 2>/dev/null",
        "mytool >&2",
        "mytool > /dev/stderr",
    ] {
        let flow = shlens::parse(cmd);
        let steps = flow.steps();
        assert!(steps[0].op.is_none(), "{cmd}: {:?}", steps[0].op);
        assert_eq!(flow.files(), shlens::Files::default(), "{cmd}");
    }
}

#[test]
fn output_to_the_terminal_is_not_a_file() {
    let flow = shlens::parse("echo oops > /dev/stderr; echo hi > /dev/tty; ls 2> /dev/null");
    assert_eq!(flow.files().written, Vec::<String>::new());
    assert_eq!(
        phrases(&flow.source),
        ["print `oops`", "print `hi`", "list the current folder"]
    );
    assert_eq!(
        flow.steps()[0].op.as_ref().unwrap().category,
        Category::Print
    );
}

#[test]
fn a_phrase_stays_on_one_line() {
    // A mis-parsed heredoc can leave a "file name" of many lines.
    for cmd in [
        "git log > \"a\nb\nc\"",
        "git log 2> \"a\nb\"",
        "mysql < \"a\nb\"",
        "echo hi > \"a\nb\"",
        "sort x >> \"a\nb\"",
    ] {
        for p in phrases(cmd) {
            assert!(!p.contains('\n'), "{cmd:?}: {p:?}");
            assert!(p.contains("a …"), "{cmd:?}: {p:?}");
        }
    }
}

/// A printing phrase that doesn't start with "print" keeps its verb.
#[test]
fn printed_output_saved_to_a_file_reads_right() {
    assert_eq!(phrases("echo hi > f"), ["write `hi` to f"]);
    assert_eq!(phrases("uv --version >> f"), ["append the uv version to f"]);
    assert_eq!(
        phrases("uv --help > f"),
        ["show the help of `uv`, save to f"]
    );
    assert_eq!(
        phrases("git help commit >> f"),
        ["show help for git commit, append to f"]
    );
    assert_eq!(
        phrases("uv tree > f"),
        ["show the dependency tree, save to f"]
    );
    assert_eq!(phrases("prek list > f"), ["list the hooks, save to f"]);
    let flow = shlens::parse("uv --help > f");
    let op = flow.steps()[0].op.clone().unwrap();
    assert_eq!(op.category, Category::Write);
    assert_eq!(flow.files().written, ["f"]);
}

/// The redirect of a list's last command sees the values of the time it runs.
#[test]
fn a_redirect_of_a_list_reads_values_when_its_command_runs() {
    let written = |c: &str| shlens::parse(c).files().written;
    assert_eq!(written("X=1; X=2 && echo hi > $X"), ["2"]);
    assert_eq!(written("X=1; true && X=2 && echo hi > $X 2>&1"), ["2"]);
    assert_eq!(written("X=1; X=2 && echo hi | cat > $X"), ["2"]);
    let read = shlens::parse("X=1; X=2 && cat < $X").files().read;
    assert_eq!(read, ["2"]);
    // `X=2` may or may not have run: not known.
    assert_eq!(written("X=1; test -f a && X=2 || echo hi > $X"), ["$X"]);
    // On an assignment bash assigns first: not read.
    assert_ne!(written("X=1; true && X=3 > $X"), ["1"]);
    // A function's redirect is opened when it is called.
    let flow = shlens::parse("X=1; f() { echo hi; } > $X; X=2; f");
    assert!(!flow.render().contains("to 1"), "{}", flow.render());
}

/// Every file a command's redirects open for writing is written, the last one too.
#[test]
fn every_redirect_target_is_written() {
    let written = |c: &str| shlens::parse(c).files().written;
    assert_eq!(written("echo hi > f > g"), ["g", "f"]);
    assert_eq!(written("cmd > f a > g b"), ["g", "f"]);
    assert_eq!(written("echo hi 2> e1 2> e2"), ["e2", "e1"]);
    assert_eq!(
        phrases("echo hi > f > g"),
        ["write `hi` to g, also emptying f"]
    );
    assert_eq!(written("echo hi > /dev/null > g"), ["g"]);
}

/// A list ending in a block: its redirect is read when the block starts.
#[test]
fn a_redirect_of_a_list_ending_in_a_block_reads_values_of_that_time() {
    let written = |c: &str| shlens::parse(c).files().written;
    assert_eq!(
        written("D=out; a && ( b; c ) > $D/log.txt"),
        ["out/log.txt"]
    );
    assert_eq!(
        written("D=out; a && D=tmp && { b; } > $D/log.txt"),
        ["$D/log.txt"]
    );
    assert_eq!(
        written("D=out; a && D=tmp && ( b ) > $D/log.txt"),
        ["$D/log.txt"]
    );
}

/// What the redirects of a delete command write is written, not deleted.
#[test]
fn the_redirect_of_a_delete_is_written() {
    let f = shlens::parse("rm old.txt > log.txt 2> err.txt").files();
    assert_eq!(f.deleted, ["old.txt"]);
    assert_eq!(f.written, ["log.txt", "err.txt"]);

    let f = shlens::parse("{ rm old.txt; } >> log.txt").files();
    assert_eq!(f.deleted, ["old.txt"]);
    assert_eq!(f.written, ["log.txt"]);

    let f = shlens::parse("for f in a b; do rm $f; done > log.txt").files();
    assert_eq!(f.deleted, ["$f"]);
    assert_eq!(f.written, ["log.txt"]);

    let f = shlens::parse("find build -name '*.o' -delete > log.txt").files();
    assert!(f.deleted.is_empty(), "{:?}", f.deleted);
    assert_eq!(f.deleted_matching.len(), 1);
    assert_eq!(f.written, ["log.txt"]);

    let f = shlens::parse("sudo rm -rf cache > log.txt > last.txt").files();
    assert_eq!(f.deleted, ["cache"]);
    assert_eq!(f.written, ["last.txt", "log.txt"]);

    // The file it deletes and the file it writes can be the same one.
    let f = shlens::parse("rm log.txt > log.txt").files();
    assert_eq!(f.deleted, ["log.txt"]);
    assert_eq!(f.written, ["log.txt"]);

    // The same through the JSON of the bindings.
    let json = shlens::analyze_json("rm old.txt > log.txt", None, shlens::Offsets::Bytes);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["files"]["deleted"], serde_json::json!(["old.txt"]));
    assert_eq!(v["files"]["written"], serde_json::json!(["log.txt"]));
}

#[test]
fn a_shell_runs_the_file_it_gets_as_input() {
    let flow = shlens::parse_with("cd ci && bash < deploy.sh", Some("/repo"));
    let step = &flow.steps()[1];
    assert_eq!(step.phrase, "run shell code from deploy.sh");
    assert_eq!(step.op.as_ref().unwrap().category, Category::RunCode);
    assert_eq!(flow.files().read, ["/repo/ci/deploy.sh"]);
    // `-s` takes arguments, the code still comes from the input.
    let flow = shlens::parse("sh -s -- fast < deploy.sh");
    assert_eq!(flow.steps()[0].phrase, "run shell code from deploy.sh");
    assert_eq!(flow.files().read, ["deploy.sh"]);
    // With code or a script of its own, the file is that code's input.
    assert_eq!(
        phrases("bash build.sh < answers.txt"),
        ["run the shell script build.sh"]
    );
    assert_eq!(phrases("bash"), ["start a shell"]);
}

#[test]
fn an_interpreter_runs_the_file_it_gets_as_input() {
    let flow = shlens::parse("python3 < job.py");
    let step = &flow.steps()[0];
    assert_eq!(step.phrase, "run Python code from job.py");
    assert_eq!(step.op.as_ref().unwrap().category, Category::RunCode);
    assert_eq!(flow.files().read, ["job.py"]);
    assert_eq!(
        phrases("python3 job.py < data.csv"),
        ["run the Python script job.py"]
    );
    assert_eq!(phrases("node"), ["start JavaScript"]);
}

#[test]
fn the_words_after_dash_s_are_arguments_not_a_script() {
    // `-s`: the commands come from the input, what follows are `$1`, `$2`.
    let flow = shlens::parse("bash -s -- fast <<'EOF'\nrm -rf build\nEOF");
    assert_eq!(
        phrases(&flow.source),
        [
            "run in a new shell:",
            "delete build (with everything inside)"
        ]
    );
    assert_eq!(flow.files().deleted, ["build"]);
    assert!(flow.files().read.is_empty(), "{:?}", flow.files().read);
    assert_eq!(
        phrases("curl -fsSL https://example.com/install.sh | sh -s -- --yes"),
        [
            "fetch https://example.com/install.sh",
            "run shell code from the input"
        ]
    );
    // Clustered with other flags, and `-c` still wins over `-s`.
    assert_eq!(
        phrases("bash -es fast < deploy.sh"),
        ["run shell code from deploy.sh"]
    );
    assert_eq!(
        phrases("bash +s fast < deploy.sh"),
        ["run shell code from deploy.sh"]
    );
    assert_eq!(
        phrases("bash -s -c 'rm -rf build'"),
        [
            "run in a new shell:",
            "delete build (with everything inside)"
        ]
    );
}

fn argv_and_fds(cmd: &str) -> (Vec<String>, Vec<Option<u32>>) {
    match shlens::parse(cmd).root {
        shlens::Node::Command(c) => (
            c.argv.iter().map(|w| w.text.clone()).collect(),
            c.redirects.iter().map(|r| r.fd).collect(),
        ),
        other => panic!("{cmd}: {other:?}"),
    }
}

/// tree-sitter-bash reads the `0` of `0<` as an argument; bash 5.3 opens the file on
/// descriptor 0 (checked with `cat 0< f`, `cat 0<<EOF`, `cat 0<<<text`).
#[test]
fn a_descriptor_number_right_before_a_redirect() {
    for (cmd, argv, fd) in [
        ("cat 0< notes.txt", vec!["cat"], 0),
        ("cat 3< notes.txt", vec!["cat"], 3),
        ("cat 0<<EOF\nx\nEOF", vec!["cat"], 0),
        ("cat 0<<<text", vec!["cat"], 0),
        ("echo hi 1> f", vec!["echo", "hi"], 1),
        ("echo hi 2>> f", vec!["echo", "hi"], 2),
        ("echo hi 10> f", vec!["echo", "hi"], 10),
        ("cat x 0< notes.txt y", vec!["cat", "x", "y"], 0),
        ("X=1 0<notes.txt cat", vec!["cat"], 0),
    ] {
        let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        assert_eq!(argv_and_fds(cmd), (argv, vec![Some(fd)]), "{cmd}");
    }
    // A separate word, a quoted one: an argument.
    assert_eq!(argv_and_fds("cat 0 < f").0, ["cat", "0"]);
    assert_eq!(argv_and_fds("cat \"0\"< f").0, ["cat", "0"]);
    assert_eq!(phrases("cat 0< notes.txt"), ["show notes.txt"]);
    let flow = shlens::parse_with("cat 0< notes.txt", Some("/work"));
    assert_eq!(flow.files().read, ["/work/notes.txt"]);
}

/// `<&3`: stdin is another descriptor, neither the terminal nor a file shlens knows.
#[test]
fn stdin_from_another_descriptor() {
    assert_eq!(argv_and_fds("cat <&3").1, [Some(0)]);
    assert_eq!(argv_and_fds("cat >&3").1, [None]);
    // ripgrep searches its stdin when it is readable, else the current folder.
    let flow = shlens::parse("rg foo <&3");
    assert!(flow.steps()[0].op.is_none(), "{}", flow.steps()[0].phrase);
    assert_eq!(
        shlens::parse("rg foo").steps()[0].phrase,
        "search the current folder for `foo`"
    );
    // The last redirect of stdin counts: no heredoc after `<&3`.
    let flow = shlens::parse("rg foo <<EOF <&3\nx\nEOF");
    assert!(flow.steps()[0].op.is_none(), "{}", flow.steps()[0].phrase);
    // Other commands read it as `/dev/fd/3` (a device, as `/dev/stdin` is).
    assert_eq!(phrases("cat <&3"), ["show /dev/fd/3"]);
    assert_eq!(phrases("cat <&-"), ["pass the input through"]);
}

/// `0<&3`, `0<&-`, `1>&2`, `1>&-`: the number is the descriptor (bash 5.3: `rm 0<&-`
/// says "missing operand").
#[test]
fn a_descriptor_number_before_a_duplication() {
    for (cmd, argv, fd) in [
        ("cat 0<&3", vec!["cat"], 0),
        ("rm 0<&-", vec!["rm"], 0),
        ("exec 0<&3", vec!["exec"], 0),
        ("echo hi 1>&2", vec!["echo", "hi"], 1),
        ("echo hi 1>&-", vec!["echo", "hi"], 1),
        ("cat 3<&-", vec!["cat"], 3),
    ] {
        let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        assert_eq!(argv_and_fds(cmd), (argv, vec![Some(fd)]), "{cmd}");
    }
    assert!(shlens::parse("rm 0<&-").files().deleted.is_empty());
}

#[test]
fn fd_ge_3_write_all_and_append_all_redirects() {
    // fd >= 3 write redirects are tracked on `exec` and unknown commands.
    let exec_flow = shlens::parse_with("exec 3> out.txt", Some("/repo"));
    assert_eq!(exec_flow.files().written, ["/repo/out.txt"]);
    let tool_flow = shlens::parse_with("mytool 3> out.txt", Some("/repo"));
    assert_eq!(tool_flow.files().written, ["/repo/out.txt"]);

    // `&>` redirects both stdout and stderr, clearing a prior `2>`.
    let both = shlens::parse_with("ls 2> err.log &> both.log", Some("/repo"));
    assert_eq!(
        both.steps()[0].phrase,
        "list the current folder, save to both.log, also emptying err.log"
    );
    assert_eq!(both.files().written, ["/repo/both.log", "/repo/err.log"]);

    // Reverse order keeps `2>` as stderr.
    let rev = shlens::parse_with("ls &> both.log 2> err.log", Some("/repo"));
    assert_eq!(
        rev.steps()[0].phrase,
        "list the current folder, save to both.log, errors to err.log"
    );

    // `&> /dev/null` also clears a prior `2>`.
    let null = shlens::parse_with("ls 2> err.log &> /dev/null", Some("/repo"));
    assert_eq!(
        null.steps()[0].phrase,
        "list the current folder (output discarded), also emptying err.log"
    );

    // `&>>` preserves append mode and distinct RedirectKind::AppendAll.
    let app = shlens::parse_with("echo hi &>> log.txt", Some("/repo"));
    assert_eq!(app.steps()[0].phrase, "append `hi` to log.txt");
    assert_eq!(app.files().written, ["/repo/log.txt"]);
    match &app.root {
        shlens::Node::Command(c) => {
            assert_eq!(c.redirects[0].kind, shlens::RedirectKind::AppendAll);
        }
        other => panic!("expected command: {other:?}"),
    }

    // `&>>` clears a prior `2>` and reports appending.
    let both_app = shlens::parse_with("ls 2> err.log &>> both.log", Some("/repo"));
    assert_eq!(
        both_app.steps()[0].phrase,
        "list the current folder, append to both.log, also emptying err.log"
    );

    // Overridden `&>>` says "opening", not "emptying".
    let overridden = shlens::parse_with("echo hi &>> a.log &> b.log", Some("/repo"));
    assert_eq!(
        overridden.steps()[0].phrase,
        "write `hi` to b.log, also opening a.log"
    );
}
