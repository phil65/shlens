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
        "restart the service `app`, as root"
    );
}

#[test]
fn a_time_limit_is_part_of_the_phrase() {
    assert_eq!(
        phrase("timeout 30 pytest -q"),
        "run the tests, for at most 30 seconds"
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
    assert_eq!(shlens::parse("timeout 30 pytest -q").summary(), "run tests");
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

// ------------------------------------------------------------------ runners

fn wrapper_names(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).steps()[0]
        .wrappers
        .iter()
        .map(|w| w.name.clone())
        .collect()
}

fn argv(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).steps()[0].argv.clone()
}

#[test]
fn runners_run_the_command_as_if_it_stood_alone() {
    assert_eq!(
        phrase("uv run grep -rn foo src"),
        "search src for `foo`, via uv"
    );
    assert_eq!(phrase("uv run mytool -x a"), "run `mytool -x a`, via uv");
    assert_eq!(
        phrase("uvx mytool --check"),
        "run `mytool --check`, via uvx"
    );
    assert_eq!(phrase("uv tool run mytool"), "run `mytool`, via uvx");
    assert_eq!(phrase("npx mytool ."), "run `mytool .`, via npx");
    assert_eq!(phrase("npm exec -- mytool ."), "run `mytool .`, via npm");
    assert_eq!(phrase("npm x mytool"), "run `mytool`, via npm");
    assert_eq!(phrase("bunx mytool ."), "run `mytool .`, via bunx");
    assert_eq!(phrase("bun x mytool ."), "run `mytool .`, via bunx");
    assert_eq!(phrase("pnpm exec mytool"), "run `mytool`, via pnpm");
    assert_eq!(phrase("pnpm dlx mytool"), "run `mytool`, via pnpm");
    assert_eq!(phrase("yarn exec mytool"), "run `mytool`, via yarn");
    assert_eq!(phrase("yarn dlx mytool"), "run `mytool`, via yarn");
    assert_eq!(phrase("pipx run mytool"), "run `mytool`, via pipx");
    assert_eq!(phrase("poetry run mytool"), "run `mytool`, via poetry");
    assert_eq!(phrase("hatch run mytool"), "run `mytool`, via hatch");
    assert_eq!(phrase("mise exec -- mytool"), "run `mytool`, via mise");
    assert_eq!(phrase("bundle exec rake"), "run `rake`, via bundler");
    assert_eq!(argv("uv run mytool -x a"), ["mytool", "-x", "a"]);
    assert_eq!(shlens::parse("uv run mytool -x").summary(), "mytool");
}

#[test]
fn runners_are_structured() {
    let flow = shlens::parse("uv run --no-sync -q mytool a");
    let step = &flow.steps()[0];
    assert_eq!(step.wrappers.len(), 1);
    assert_eq!(step.wrappers[0].name, "uv");
    let args: Vec<&str> = step.wrappers[0]
        .args
        .iter()
        .map(|a| a.text.as_str())
        .collect();
    assert_eq!(args, ["run", "--no-sync", "-q"]);
    assert_eq!(step.wrappers[0].note.as_deref(), Some("via uv"));
    assert_eq!(wrapper_names("bun x mytool"), ["bun"]);
    assert_eq!(wrapper_names("uv tool run mytool"), ["uv"]);
    assert_eq!(wrapper_names("npm exec mytool"), ["npm"]);
}

#[test]
fn options_of_uv_run_are_skipped_with_their_values() {
    for cmd in [
        "uv run --no-sync mytool a",
        "uv run --frozen --locked --isolated --no-project mytool a",
        "uv run --group dev --no-group docs --extra all --all-extras mytool a",
        "uv run --only-group lint --package core --env-file .env mytool a",
        "uv run --project sub --no-dev mytool a",
        "uv run --refresh-package x --upgrade-package y mytool a",
        "uv run --with-editable . --with-requirements req.txt mytool a",
        "uv run -P pkg -i https://example.org/simple mytool a",
        "uv run -q -v mytool a",
        "uv run -qq mytool a",
        "uv run --extra=all mytool a",
        "uv run -- mytool a",
        "uv -q run mytool a",
        "uv --project sub run mytool a",
        "uv --cache-dir /tmp/c run --no-sync mytool a",
    ] {
        assert_eq!(argv(cmd), ["mytool", "a"], "{cmd}");
        assert_eq!(phrase(cmd), "run `mytool a`, via uv", "{cmd}");
    }
}

#[test]
fn the_python_and_packages_of_a_runner_are_in_its_note() {
    for cmd in [
        "uv run --python 3.14 mytool a",
        "uv run -p 3.14 mytool a",
        "uv run -p3.14 mytool a",
        "uv run --python=3.14 mytool a",
    ] {
        assert_eq!(argv(cmd), ["mytool", "a"], "{cmd}");
        assert_eq!(
            phrase(cmd),
            "run `mytool a`, via uv with Python 3.14",
            "{cmd}"
        );
    }
    assert_eq!(
        phrase("uv run --with httpx -w rich mytool"),
        "run `mytool`, via uv with `httpx` and `rich`"
    );
    assert_eq!(
        phrase("uv run -p 3.15 --with httpx mytool"),
        "run `mytool`, via uv with Python 3.15 and `httpx`"
    );
    assert_eq!(
        phrase("uvx --from my-pkg mytool"),
        "run `mytool`, via uvx from `my-pkg`"
    );
    assert_eq!(
        phrase("uvx --python 3.14 --with plugin mytool"),
        "run `mytool`, via uvx with Python 3.14 and `plugin`"
    );
    assert_eq!(
        phrase("npx -p my-pkg mytool"),
        "run `mytool`, via npx from `my-pkg`"
    );
    assert_eq!(
        phrase("npx --package=my-pkg mytool"),
        "run `mytool`, via npx from `my-pkg`"
    );
    assert_eq!(
        phrase("bunx -p my-pkg mytool"),
        "run `mytool`, via bunx from `my-pkg`"
    );
    assert_eq!(
        phrase("pipx run --spec my-pkg mytool"),
        "run `mytool`, via pipx from `my-pkg`"
    );
    assert_eq!(
        phrase("mise exec node@22 -- mytool"),
        "run `mytool`, via mise with `node@22`"
    );
}

#[test]
fn options_of_other_runners_are_skipped() {
    for (cmd, note) in [
        ("uvx -q mytool a", "via uvx"),
        ("uvx --refresh --offline mytool a", "via uvx"),
        ("uvx -c constraints.txt mytool a", "via uvx"),
        ("npx -y mytool a", "via npx"),
        ("npx --yes mytool a", "via npx"),
        ("npx --no-install mytool a", "via npx"),
        ("npx -w web mytool a", "via npx"),
        ("npm exec --yes -- mytool a", "via npm"),
        ("bunx --bun mytool a", "via bunx"),
        ("bunx --no-install --env-file .env mytool a", "via bunx"),
        ("bun --bun x mytool a", "via bunx"),
        ("pnpm --filter web exec mytool a", "via pnpm"),
        ("pnpm -r exec mytool a", "via pnpm"),
        ("pnpm dlx --allow-build esbuild mytool a", "via pnpm"),
        ("yarn dlx -q mytool a", "via yarn"),
        (
            "pipx run --python python3.14 --no-cache mytool a",
            "via pipx with Python `python3.14`",
        ),
        ("poetry run -- mytool a", "via poetry"),
        ("poetry -P sub run mytool a", "via poetry"),
        ("hatch -e test run mytool a", "via hatch"),
        ("hatch run +py=3.14 mytool a", "via hatch"),
        ("mise x -- mytool a", "via mise"),
        ("bundle exec --gemfile Gemfile mytool a", "via bundler"),
    ] {
        assert_eq!(argv(cmd), ["mytool", "a"], "{cmd}");
        assert_eq!(phrase(cmd), format!("run `mytool a`, {note}"), "{cmd}");
    }
}

#[test]
fn a_runner_directory_is_the_working_directory_of_its_command() {
    for cmd in [
        "uv run --directory sub cat x; cat y",
        "uv --directory sub run cat x; cat y",
        "uv run --directory=sub cat x; cat y",
        "bunx --cwd sub cat x; cat y",
        "pnpm -C sub exec cat x; cat y",
        "pnpm --dir sub exec cat x; cat y",
        "yarn --cwd sub exec cat x; cat y",
        "poetry -C sub run cat x; cat y",
        "mise -C sub exec -- cat x; cat y",
    ] {
        let flow = shlens::parse_with(cmd, Some("/repo"));
        assert_eq!(flow.files().read, ["/repo/sub/x", "/repo/y"], "{cmd}");
        let steps = shlens::parse(cmd).steps();
        assert_eq!(steps[0].cwd.as_deref(), Some("sub"), "{cmd}");
        assert!(flow.steps()[0].phrase.ends_with(", in sub"), "{cmd}");
    }
    assert_eq!(
        phrase("uv run --directory sub cat x"),
        "show x, via uv, in sub"
    );
    // `--project` finds the project there, but the command runs here.
    assert_eq!(
        shlens::parse("uv run --project sub cat x").steps()[0].cwd,
        None
    );
}

#[test]
fn uv_run_with_a_python_script_or_module() {
    let flow = shlens::parse("uv run tools/gen.py --out x");
    let step = &flow.steps()[0];
    assert_eq!(step.argv, ["python", "tools/gen.py", "--out", "x"]);
    assert_eq!(
        step.phrase,
        "run the Python script tools/gen.py with `--out x`, via uv"
    );
    assert_eq!(flow.files().read, ["tools/gen.py"]);
    assert_eq!(
        phrase("uv run --with httpx ./fetch.py"),
        "run the Python script ./fetch.py, via uv with `httpx`"
    );
    assert_eq!(
        phrase("uv run -m mypkg.cli serve"),
        "run the Python module `mypkg.cli serve`, via uv"
    );
    assert_eq!(
        phrase("uv run -qm mypkg"),
        "run the Python module `mypkg`, via uv"
    );
    assert_eq!(
        phrase("uv run --module mypkg"),
        "run the Python module `mypkg`, via uv"
    );
    assert_eq!(
        phrase("uv run --script tools/gen"),
        "run the Python script tools/gen, via uv"
    );
    assert_eq!(argv("uv run -m mypkg a"), ["python", "-m", "mypkg", "a"]);
}

#[test]
fn uv_run_python_code_is_embedded() {
    let flow = shlens::parse("uv run python -c 'print(1)'");
    let step = &flow.steps()[0];
    assert_eq!(step.phrase, "run Python: `print(1)`, via uv");
    assert_eq!(
        step.embedded.as_ref().map(|e| e.source.as_str()),
        Some("print(1)")
    );
    assert_eq!(
        step.embedded.as_ref().map(|e| e.language.as_str()),
        Some("python")
    );
    let flow = shlens::parse("uv run --no-project - <<'EOF'\nprint(1)\nprint(2)\nEOF");
    let step = &flow.steps()[0];
    assert_eq!(step.phrase, "run Python code (2 lines), via uv");
    assert_eq!(
        step.embedded.as_ref().map(|e| e.source.as_str()),
        Some("print(1)\nprint(2)\n")
    );
    let step = &shlens::parse("uvx --with rich python -c 'import rich'").steps()[0];
    assert_eq!(
        step.phrase,
        "run Python: `import rich`, via uvx with `rich`"
    );
    let step = &shlens::parse("bunx node -e 'console.log(1)'").steps()[0];
    assert_eq!(step.phrase, "run JavaScript: `console.log(1)`, via bunx");
}

#[test]
fn runners_combine_with_other_wrappers() {
    assert_eq!(
        phrase("timeout 60 uv run mytool"),
        "run `mytool`, for at most 60 seconds, via uv"
    );
    assert_eq!(
        phrase("uv run timeout 60 mytool"),
        "run `mytool`, via uv, for at most 60 seconds"
    );
    assert_eq!(wrapper_names("uv run timeout 60 mytool"), ["uv", "timeout"]);
    let steps = shlens::parse("ls | xargs uv run mytool").steps();
    assert_eq!(steps[1].argv, ["mytool"]);
    let names: Vec<&str> = steps[1].wrappers.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["xargs", "uv"]);
    let flow = shlens::parse("find . -name '*.py' -exec uv run mytool {} +");
    let inner = flow.steps();
    assert!(
        inner
            .iter()
            .any(|s| s.argv.first().map(String::as_str) == Some("mytool")),
        "{inner:?}"
    );
}

#[test]
fn a_runner_with_nothing_to_run_stays_unknown() {
    for cmd in [
        "uv run",
        "uv run --no-sync",
        "uv run --with",
        "uv run -p",
        "uv run --",
        "uv run -m",
        "uv run --script",
        "uv",
        "uv --directory",
        "uv tool",
        "uv tool run",
        "uv sync",
        "uvx",
        "uvx --from pkg",
        "npx",
        "npx -y",
        "npx --",
        "npx -c 'mytool a'",
        "npm exec",
        "npm install",
        "bunx",
        "bunx --cwd",
        "bun x",
        "bun -e 'x' x",
        "pnpm exec",
        "pnpm -c exec 'mytool a'",
        "pnpm dlx -c 'mytool a'",
        "pnpm install",
        "yarn exec",
        "yarn dlx",
        "yarn",
        "pipx run",
        "pipx install mytool",
        "poetry run",
        "poetry install",
        "hatch run",
        "hatch run test:cov",
        "mise exec",
        "mise exec node@22",
        "mise exec --",
        "mise exec -c 'mytool a' --",
        "bundle exec",
        "bundle install",
    ] {
        let flow = shlens::parse(cmd);
        let step = &flow.steps()[0];
        assert!(step.wrappers.is_empty(), "{cmd}: {:?}", step.wrappers);
        assert_eq!(step.argv.join(" "), shlex_join(cmd), "{cmd}");
    }
}

/// The words of a simple test command (no quotes with spaces inside except one pair).
fn shlex_join(cmd: &str) -> String {
    cmd.replace('\'', "")
}

#[test]
fn runner_options_never_panic() {
    let heads = [
        "uv",
        "uv run",
        "uv tool run",
        "uv -q",
        "uvx",
        "npx",
        "npm exec",
        "npm",
        "bunx",
        "bun",
        "bun x",
        "pnpm",
        "pnpm exec",
        "pnpm dlx",
        "yarn",
        "yarn dlx",
        "pipx run",
        "poetry",
        "poetry run",
        "hatch run",
        "mise",
        "mise exec",
        "bundle exec",
    ];
    let tokens = [
        "-p",
        "--with",
        "-m",
        "--",
        "-",
        "-qm",
        "-p3",
        "--from=x",
        "x.py",
        "-c",
        "--cwd",
        "+a",
        "x:y",
        "--directory",
        "-C",
        "run",
        "exec",
        "x",
        "é",
    ];
    for head in heads {
        for a in tokens {
            for b in tokens {
                for c in ["", "--", "-é"] {
                    for tail in ["", " <<< 'print(1)'"] {
                        let cmd = format!("{head} {a} {b} {c}{tail}");
                        let flow = shlens::parse(&cmd);
                        let _ = (flow.steps(), flow.render(), flow.files(), flow.graph());
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ review findings

#[test]
fn redirects_are_opened_where_the_shell_is() {
    for cmd in [
        "uv run --directory sub cat x > out.txt",
        "env -C sub cat x > out.txt",
        "bunx --cwd sub cat x > out.txt",
    ] {
        let flow = shlens::parse_with(cmd, Some("/repo"));
        assert_eq!(flow.files().read, ["/repo/sub/x"], "{cmd}");
        assert_eq!(flow.files().written, ["/repo/out.txt"], "{cmd}");
    }
    let flow = shlens::parse_with("env -C sub sort < in.txt 2> err.log", Some("/repo"));
    assert_eq!(flow.files().read, ["/repo/in.txt"]);
    assert_eq!(flow.files().written, ["/repo/err.log"]);
    // A nested shell runs in the wrapper's directory.
    let flow = shlens::parse_with("env -C sub sh -c 'cat x'", Some("/repo"));
    assert_eq!(flow.files().read, ["/repo/sub/x"]);
}

#[test]
fn an_empty_directory_is_no_directory() {
    let step = &shlens::parse("uv run --directory= cat x").steps()[0];
    assert_eq!(step.phrase, "show x, via uv");
    assert_eq!(step.cwd, None);
    let step = &shlens::parse("env --chdir= cat x").steps()[0];
    assert_eq!(step.cwd, None);
}

#[test]
fn attached_options_of_mise() {
    let flow = shlens::parse_with("mise exec -Csub -- cat x", Some("/repo"));
    assert_eq!(flow.files().read, ["/repo/sub/x"]);
    let flow = shlens::parse_with("mise exec --cd=sub -- cat x", Some("/repo"));
    assert_eq!(flow.files().read, ["/repo/sub/x"]);
    // `-c` runs a shell string: not unwrapped.
    assert!(
        shlens::parse("mise exec -c'echo hi' -- foo").steps()[0]
            .wrappers
            .is_empty()
    );
    assert!(
        shlens::parse("mise exec --command=x -- foo").steps()[0]
            .wrappers
            .is_empty()
    );
}

#[test]
fn hatch_run_selectors_are_words_with_a_sign() {
    // `hatch run` has no options of its own: every leading `+x` / `-x` selects matrix
    // variables (hatch's `run` command), so `-i` is a selector and `py=3.14` the command.
    assert_eq!(argv("hatch run -i py=3.14 pytest"), ["py=3.14", "pytest"]);
}

/// `xargs kill`: the processes come from the input.
#[test]
fn xargs_kill_stops_each_listed_process() {
    assert_eq!(
        shlens::parse("pgrep server | xargs kill").steps()[1].phrase,
        "stop each listed process"
    );
    assert_eq!(
        phrase("xargs kill -9 < pids.txt"),
        "stop each process listed in pids.txt"
    );
    assert_eq!(phrase("kill 123"), "stop the process 123");
}
