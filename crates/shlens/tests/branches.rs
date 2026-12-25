//! The working directory after `&&` / `||`, `if` and `case`: certain only when every way
//! through ends in the same one. And `case` arms that go on with a later one.

/// The files `cmd` deletes, run in `/w`.
#[track_caller]
fn deletes(cmd: &str, files: &[&str]) {
    let flow = shlens::parse_with(cmd, Some("/w"));
    assert_eq!(flow.files().deleted, files, "{cmd}\n{}", flow.render());
    assert!(flow.complete, "{cmd}");
}

#[test]
fn after_or_the_directory_is_known_when_both_sides_agree() {
    deletes("cd a || cd b; rm x", &["$PWD/x"]);
    deletes("[ -d a ] || cd b; rm x", &["$PWD/x"]);
    deletes("cd a || true; rm x", &["$PWD/x"]);
    // The right side starts where the left one failed.
    deletes("cd a || rm x", &["/w/x"]);
    deletes("cd a || cd b && rm x", &["$PWD/x"]);
    deletes("cd a && make || rm x", &["$PWD/x"]);
    // Or it ends there.
    for exit in [
        "exit",
        "exit 1",
        "{ echo no; exit 1; }",
        "{ echo no && exit 1; }",
        "{ if [ -t 1 ]; then echo no; fi; exit 1; }",
    ] {
        deletes(&format!("cd a || {exit}; rm x"), &["/w/a/x"]);
        deletes(&format!("cd a 2> /dev/null || {exit}\nrm x"), &["/w/a/x"]);
    }
    deletes("for d in a; do cd /s || continue; rm x; done", &["/s/x"]);
    deletes("f() { cd a || return; rm x; }; f", &["/w/a/x"]);
    deletes("(cd a || cd b); rm x", &["/w/x"]);
    deletes("[ -d a ] || mkdir a; rm x", &["/w/x"]);
}

#[test]
fn after_and_the_directory_is_known_when_both_results_agree() {
    deletes("[ -d a ] && cd a; rm x", &["$PWD/x"]);
    deletes("[ -d a ] && cd a && rm x", &["/w/a/x"]);
    // `cd` itself is counted on to succeed.
    deletes("cd a && rm x", &["/w/a/x"]);
    deletes("cd a; rm x", &["/w/a/x"]);
    deletes("cd a && cd b; rm x", &["/w/a/b/x"]);
    deletes("cd a && make; rm x", &["/w/a/x"]);
    deletes("cd a && make && cd ..; rm x", &["$PWD/x"]);
    deletes("echo hi && cd a; rm x", &["/w/a/x"]);
    deletes("! cd a || rm x", &["/w/a/x"]);
    deletes("cd a & rm x", &["/w/x"]);
    // An absolute directory after it is known again.
    deletes("[ -d a ] && cd a; cd /s; rm x", &["/s/x"]);
}

#[test]
fn a_list_in_front_of_a_pipeline() {
    // Its last command is the first stage of the pipeline.
    deletes("true && cd a 2>&1 | true; rm x", &["/w/x"]);
    deletes("cd a && cd b 2>&1 | true; rm x", &["/w/a/x"]);
    // As the first command of a list behind a pipeline is its last stage.
    deletes("true | cat | cd a && rm x", &["/w/x"]);
}

#[test]
fn after_if_the_directory_is_known_when_the_branches_agree() {
    for (cmd, file) in [
        ("if [ -d a ]; then cd a; fi; rm x", "$PWD/x"),
        ("if [ -d a ]; then cd a; else cd b; fi; rm x", "$PWD/x"),
        ("if [ -d a ]; then cd /s; else cd /s; fi; rm x", "/s/x"),
        ("if [ -d a ]; then cd a; else exit 1; fi; rm x", "/w/a/x"),
        ("if [ -d a ]; then echo; fi; rm x", "/w/x"),
        ("if [ -d a ]; then cd a; cd ..; fi; rm x", "/w/x"),
        ("if [ ! -d a ]; then exit 1; fi; rm x", "/w/x"),
        ("if ! cd a; then exit 1; fi; rm x", "/w/a/x"),
        ("if cd a; then echo; fi; rm x", "$PWD/x"),
        ("if cd a; then rm x; fi", "/w/a/x"),
        ("if cd a; then echo; else rm x; fi", "/w/x"),
        ("if cd a; then exit; elif cd b; then rm x; fi", "/w/b/x"),
        (
            "if t; then exit; elif u; then cd a; else cd a; fi; rm x",
            "/w/a/x",
        ),
        ("cd /s; if t; then cd /t; cd -; fi; rm x", "/s/x"),
    ] {
        deletes(cmd, &[file]);
    }
}

#[test]
fn after_case_the_directory_is_known_when_the_arms_agree() {
    for (cmd, file) in [
        ("case $x in a) cd a;; esac; rm x", "$PWD/x"),
        ("case $x in a) cd a;; *) cd a;; esac; rm x", "/w/a/x"),
        ("case $x in a) cd a;; *) exit 1;; esac; rm x", "/w/a/x"),
        ("case $x in a) cd a;; b) rm x;; esac", "/w/x"),
        ("case $x in a) echo;; esac; rm x", "/w/x"),
        // An arm that goes on with the next one, or with a later one.
        ("case x in x) cd a;& y) rm x;; esac", "$PWD/x"),
        ("case x in x) cd a;;& y) rm x;; esac", "$PWD/x"),
        ("case x in x) echo;& y) rm x;; esac", "/w/x"),
    ] {
        deletes(cmd, &[file]);
    }
}

#[test]
fn arms_that_go_on_say_so() {
    let headers = |cmd: &str| -> Vec<String> {
        shlens::parse(cmd)
            .render()
            .lines()
            .filter(|l| l.ends_with(':'))
            .map(String::from)
            .collect()
    };
    assert_eq!(
        headers("case x in x) a;; *) b;; esac"),
        ["if x is x:", "otherwise:"]
    );
    assert_eq!(
        headers("case x in x) a;& y) b;; *) c;; esac"),
        [
            "if x is x:",
            "if x is y, or after the arm above:",
            "otherwise:"
        ]
    );
    assert_eq!(
        headers("case x in x) a;;& y) b;; *) c;; esac"),
        [
            "if x is x:",
            "if x is y:",
            "otherwise, or after an arm above:"
        ]
    );
    // An empty arm that goes on is one more pattern.
    assert_eq!(headers("case x in x) ;& y) b;; esac"), ["if x is x or y:"]);
    let chart = shlens::parse("case x in x) a;& *) b;; esac").mermaid();
    assert!(chart.contains("s1 --> s2"), "{chart}");
    let chart = shlens::parse("case x in x) a;; *) b;; esac").mermaid();
    assert!(!chart.contains("s1 --> s2"), "{chart}");
}

#[test]
fn the_diagram_of_a_long_case_stays_small() {
    let command = |arms: usize| {
        let arms: String = (1..=arms).map(|i| format!("p{i}) a{i} ;;& ")).collect();
        format!("case $x in {arms}*) z;; esac")
    };
    let edges = |chart: &str| chart.lines().filter(|l| l.contains("-->")).count();
    // A short one has every way: to each arm (4), and from each to the ones below it.
    let chart = shlens::parse(&command(3)).mermaid();
    for edge in ["s1 -->|\"if p3\"| s3", "s1 --> s4", "s3 --> s4"] {
        assert!(chart.contains(edge), "{chart}");
    }
    assert_eq!(edges(&chart), 4 + 3 + 2 + 1, "{chart}");
    // A long one only those to the next arm, and to `*`, where all of them go on.
    let chart = shlens::parse(&command(100)).mermaid();
    for edge in ["s1 -->|\"if p2\"| s2", "s1 --> s101", "s100 --> s101"] {
        assert!(chart.contains(edge), "{chart}");
    }
    assert_eq!(edges(&chart), 101 + 99 + 100, "{chart}");
}

#[test]
fn the_json_has_how_an_arm_ends() {
    let flow = shlens::parse("case x in x) a;& y) b;;& z) c;; esac");
    let v = serde_json::to_value(&flow).unwrap();
    let arms = &v["root"]["arms"];
    assert_eq!(arms[0]["end"], "next_arm");
    assert_eq!(arms[1]["end"], "next_match");
    assert!(arms[2].get("end").is_none());
    let back: shlens::Flow = serde_json::from_value(v).unwrap();
    assert_eq!(back.render(), flow.render());
}
