//! Wrappers (`sudo`, `timeout`, `xargs`, …): structured, and visible in the phrase when
//! they change how the command runs.

fn phrase(cmd: &str) -> String {
    shlens::parse(cmd).steps()[0].phrase.clone()
}

#[test]
fn sudo_is_part_of_the_phrase() {
    assert_eq!(
        phrase("sudo rm -rf /var/cache/x"),
        "delete /var/cache/x (with everything inside), as root"
    );
    assert_eq!(phrase("sudo -u www-data rm f"), "delete f, as www-data");
    assert_eq!(
        phrase("doas systemctl restart app"),
        "run `systemctl restart app`, as root"
    );
}

#[test]
fn a_time_limit_is_part_of_the_phrase() {
    assert_eq!(
        phrase("timeout 30 pytest -q"),
        "run `pytest -q`, for at most 30 seconds"
    );
    assert_eq!(
        phrase("timeout -k 5 2m make > build.log"),
        "run `make`, save to build.log, for at most 2 minutes"
    );
    assert_eq!(
        phrase("timeout 10 grep -rn foo src"),
        "search src for `foo`, for at most 10 seconds"
    );
}

#[test]
fn other_wrappers_with_something_to_say() {
    assert_eq!(
        phrase("nohup ./server"),
        "run `./server`, keeps running when the shell exits"
    );
    assert_eq!(phrase("time make"), "run `make`, timed");
    assert_eq!(
        phrase("/usr/bin/time -f '%e s' -o t.txt make"),
        "run `make`, timed"
    );
    assert_eq!(phrase("nice -n 19 make"), "run `make`, with lower priority");
    assert_eq!(
        phrase("env -i make"),
        "run `make`, with an empty environment"
    );
    assert_eq!(
        phrase("sudo timeout 5 cat f"),
        "show f, as root, for at most 5 seconds"
    );
}

#[test]
fn wrappers_without_a_note() {
    assert_eq!(phrase("command grep -rn foo src"), "search src for `foo`");
    assert_eq!(phrase("env FOO=1 make"), "run `make`");
    assert_eq!(phrase("builtin cd src"), "go to src");
    assert_eq!(shlens::parse("timeout 30 pytest -q").summary(), "pytest");
}

#[test]
fn wrappers_are_structured() {
    let flow = shlens::parse("sudo -u www timeout 30 pytest -q");
    let step = &flow.steps()[0];
    let names: Vec<&str> = step.wrappers.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["sudo", "timeout"]);
    let args: Vec<Vec<&str>> = step
        .wrappers
        .iter()
        .map(|w| w.args.iter().map(|a| a.text.as_str()).collect())
        .collect();
    assert_eq!(args, [vec!["-u", "www"], vec!["30"]]);
    assert_eq!(step.wrappers[0].note.as_deref(), Some("as www"));
    assert_eq!(
        step.wrappers[1].note.as_deref(),
        Some("for at most 30 seconds")
    );
    assert_eq!(step.argv, ["pytest", "-q"]);
}

#[test]
fn xargs_placeholder() {
    for (cmd, placeholder) in [
        ("ls | xargs -I {} mv {} logs/", Some("{}")),
        ("ls | xargs -I% mv % logs/", Some("%")),
        ("ls | xargs -i mv {} logs/", Some("{}")),
        ("ls | xargs --replace=@ mv @ logs/", Some("@")),
        ("ls | xargs -n 1 rm", None),
    ] {
        let flow = shlens::parse(cmd);
        let step = &flow.steps()[1];
        assert_eq!(step.wrappers[0].name, "xargs", "{cmd}");
        assert_eq!(step.wrappers[0].placeholder(), placeholder, "{cmd}");
        assert_eq!(step.wrappers[0].note, None);
    }
    assert_eq!(
        shlens::parse("ls | xargs -I {} mv {} logs/").steps()[1].phrase,
        "move each input to logs/"
    );
}

#[test]
fn env_chdir_is_the_working_directory_of_its_command() {
    let flow = shlens::parse_with("env -C sub cat x; cat y", Some("/repo"));
    assert_eq!(flow.files().read, ["/repo/sub/x", "/repo/y"]);
    assert_eq!(flow.steps()[0].phrase, "show x, in sub");
}

#[test]
fn long_options_of_sudo() {
    assert_eq!(phrase("sudo --user www rm f"), "delete f, as www");
    assert_eq!(phrase("sudo --user=www rm f"), "delete f, as www");
    assert_eq!(
        phrase("sudo --group wheel --chdir /srv rm f"),
        "delete f, as root"
    );
    // The value of another option is not the user.
    assert_eq!(phrase("sudo -p -u rm f"), "delete f, as root");
}

#[test]
fn assignments_of_env_are_the_environment_not_its_arguments() {
    let flow = shlens::parse("env -u OLD FOO=1 BAR=2 make");
    let step = &flow.steps()[0];
    let args: Vec<&str> = step.wrappers[0]
        .args
        .iter()
        .map(|a| a.text.as_str())
        .collect();
    assert_eq!(args, ["-u", "OLD"]);
    assert_eq!(step.phrase, "run `make`");
    // `-C` here is the variable to unset, not a directory.
    let step = &shlens::parse("env -u -C FOO=1 cat x").steps()[0];
    assert_eq!(step.phrase, "show x");
    assert_eq!(step.cwd, None);
}

#[test]
fn xargs_replace_with_an_empty_value_means_braces() {
    let step = &shlens::parse("ls | xargs --replace= mv {} logs/").steps()[1];
    assert_eq!(step.wrappers[0].placeholder(), Some("{}"));
    assert_eq!(step.phrase, "move each input to logs/");
}
