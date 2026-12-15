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
