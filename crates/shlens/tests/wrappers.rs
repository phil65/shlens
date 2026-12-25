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
        "run the default make target, save to build.log, for at most 2 minutes"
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
    assert_eq!(phrase("time make"), "run the default make target, timed");
    assert_eq!(
        phrase("/usr/bin/time -f '%e s' -o t.txt make"),
        "run the default make target, timed (written to t.txt)"
    );
    assert_eq!(
        phrase("nice -n 19 make"),
        "run the default make target, with lower priority"
    );
    assert_eq!(
        phrase("env -i make"),
        "run the default make target, with an empty environment"
    );
    assert_eq!(
        phrase("sudo timeout 5 cat f"),
        "show f, as root, for at most 5 seconds"
    );
}

#[test]
fn wrappers_without_a_note() {
    assert_eq!(phrase("command grep -rn foo src"), "search src for `foo`");
    assert_eq!(phrase("env FOO=1 make"), "run the default make target");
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
        "delete f, as root, in /srv"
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
    assert_eq!(step.phrase, "run the default make target");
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
    // `hatch run NAME` may run a script of the project's hatch configuration: no runner.
    assert_eq!(
        phrase("hatch run mytool"),
        "run `mytool` in a hatch environment"
    );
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
        phrase("uv run --with-editable . --with-requirements req.txt mytool a"),
        "run `mytool a`, via uv with the package in . and the packages of req.txt"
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
        ("npx --prefer-offline mytool a", "via npx"),
        ("npm exec --yes -- mytool a", "via npm"),
        ("bunx --bun mytool a", "via bunx"),
        ("bunx --no-install --env-file .env mytool a", "via bunx"),
        ("bun --bun x mytool a", "via bunx"),
        ("pnpm --reporter silent exec mytool a", "via pnpm"),
        ("pnpm -s exec mytool a", "via pnpm"),
        ("pnpm dlx --allow-build esbuild mytool a", "via pnpm"),
        ("yarn dlx -q mytool a", "via yarn"),
        (
            "pipx run --python python3.14 --no-cache mytool a",
            "via pipx with Python `python3.14`",
        ),
        ("poetry run -- mytool a", "via poetry"),
        ("poetry -P sub run mytool a", "via poetry"),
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
        "bunx --cwd sub prettier --check x; cat y",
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
        "bunx --cwd sub prettier x > out.txt",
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

/// `xargs kill`: the processes come from the input.
#[test]
fn xargs_kill_stops_each_listed_process() {
    assert_eq!(
        shlens::parse("pgrep server | xargs kill").steps()[1].phrase,
        "stop each listed process"
    );
    assert_eq!(
        phrase("xargs kill -9 < pids.txt"),
        "kill each process listed in pids.txt"
    );
    assert_eq!(phrase("kill 123"), "stop the process 123");
}

// ------------------------------------------------------------------ strict options

fn files(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/work")).files()
}

/// The wrapper is not removed and nothing behind it is described.
fn stays_unknown(cmd: &str) {
    let flow = shlens::parse(cmd);
    let step = &flow.steps()[0];
    assert!(step.wrappers.is_empty(), "{cmd}: {:?}", step.wrappers);
    assert!(step.op.is_none(), "{cmd}: {:?}", step.op);
    let f = files(cmd);
    assert!(
        f.read.is_empty() && f.written.is_empty() && f.deleted.is_empty(),
        "{cmd}: {f:?}"
    );
}

#[test]
fn sudo_runs_the_command_where_its_options_say() {
    let flow = shlens::parse_with("sudo -D /srv rm -rf data; rm y", Some("/work"));
    assert_eq!(flow.files().deleted, ["/srv/data", "/work/y"]);
    assert_eq!(
        flow.steps()[0].phrase,
        "delete data (with everything inside), as root, in /srv"
    );
    assert_eq!(files("sudo --chdir=sub cat x").read, ["/work/sub/x"]);
    assert_eq!(files("sudo -Dsub cat x").read, ["/work/sub/x"]);
    // The redirect is the shell's.
    assert_eq!(files("sudo -D /srv cat x > out").written, ["/work/out"]);
}

#[test]
fn sudo_forms_that_dont_run_the_command_here_stay_unknown() {
    for cmd in [
        // Another root, another host.
        "sudo -R /mnt rm -rf data",
        "sudo --chroot=/mnt rm -rf data",
        "sudo -h web1 rm x",
        "sudo -hweb1 rm x",
        "sudo --host web1 rm x",
        // Options sudo doesn't have, a missing value.
        "sudo --bogus 5 rm x",
        "sudo -x rm x",
        "sudo -u",
        "sudo -C",
        // Modes without the command.
        "sudo -l rm x",
        "sudo -v",
        "sudo -K",
        "sudo -k",
        "sudo -V",
        "sudo -i",
        "sudo -s",
        // A value given twice, an empty user (sudo refuses them).
        "sudo -u a -u b rm x",
        "sudo -u '' rm x",
        // sudo 1.9 and sudo-rs read these differently.
        "sudo =x rm x",
        "sudo a-b=c rm x",
        "sudo - rm x",
        // Long options of sudo take no `=` value when they are switches.
        "sudo --non-interactive=1 rm x",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn sudo_reads_clusters_and_abbreviations() {
    assert_eq!(phrase("sudo -nu www rm f"), "delete f, as www");
    assert_eq!(phrase("sudo -uwww rm f"), "delete f, as www");
    assert_eq!(phrase("sudo --us=www rm f"), "delete f, as www");
    assert_eq!(phrase("sudo -k rm f"), "delete f, as root");
    assert_eq!(
        phrase("sudo -b rm f"),
        "delete f, as root, in the background"
    );
    assert_eq!(phrase("sudo -- rm f"), "delete f, as root");
    // After `--` an assignment is the command.
    assert_eq!(argv("sudo -- A=1 rm f"), ["A=1", "rm", "f"]);
}

#[test]
fn sudo_assignments_are_the_environment() {
    let flow = shlens::parse("sudo FOO=1 -u www BAR=2 rm x");
    let step = &flow.steps()[0];
    assert_eq!(step.argv, ["rm", "x"]);
    assert_eq!(step.phrase, "delete x, as www");
    let args: Vec<&str> = step.wrappers[0]
        .args
        .iter()
        .map(|a| a.text.as_str())
        .collect();
    assert_eq!(args, ["-u", "www"]);
    // `/x=y` is the command for both sudo implementations.
    assert_eq!(argv("sudo /x=y a"), ["/x=y", "a"]);
}

#[test]
fn sudo_askpass_from_the_command_line_runs_that_program() {
    stays_unknown("SUDO_ASKPASS=./pw.sh sudo -A rm x");
    assert_eq!(phrase("sudo -A rm x"), "delete x, as root");
}

#[test]
fn sudo_edit_writes_the_files() {
    for cmd in [
        "sudo -e /etc/hosts",
        "sudoedit /etc/hosts",
        "sudo -n -e -- /etc/hosts",
    ] {
        let flow = shlens::parse_with(cmd, Some("/work"));
        let step = &flow.steps()[0];
        assert_eq!(step.phrase, "edit /etc/hosts, as root", "{cmd}");
        assert_eq!(flow.files().written, ["/etc/hosts"], "{cmd}");
    }
    assert_eq!(
        phrase("sudoedit -u www a.conf b.conf"),
        "edit a.conf and b.conf, as www"
    );
    // Edit mode refuses these; `-D` is left unknown.
    for cmd in [
        "sudo -e",
        "sudo -e -s /etc/hosts",
        "sudo -e A=1 /etc/hosts",
        "sudo -e -D /srv hosts",
        "sudoedit -D /srv hosts",
        "sudoedit -R /mnt hosts",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn sudo_shell_runs_the_words_as_shell_code() {
    let flow = shlens::parse_with("sudo -s rm -rf 'my dir'", Some("/work"));
    let steps = flow.steps();
    assert_eq!(steps[0].phrase, "run in a shell, as root:");
    assert_eq!(steps[1].phrase, "delete my dir (with everything inside)");
    assert_eq!(flow.files().deleted, ["/work/my dir"]);
    // sudo escapes every character but letters, digits, `_`, `-` and `$`: `;` stays a word.
    let steps = shlens::parse("sudo -s echo 'a;b'").steps();
    assert_eq!(steps[1].argv, ["echo", "a;b"]);
    // `$NAME` expands there.
    let steps = shlens::parse("sudo -s rm '$HOME/x'").steps();
    assert_eq!(steps[1].argv, ["rm", "$HOME/x"]);
    assert!(steps[1].op.as_ref().is_some());
    // A login shell starts in the home folder when it can go there: not known.
    let flow = shlens::parse_with("sudo -i -u www rm data", Some("/work"));
    assert_eq!(flow.steps()[0].phrase, "run in a login shell, as www:");
    assert_eq!(flow.files().deleted, ["$PWD/data"]);
    // With `-D` the directory is known.
    assert_eq!(files("sudo -i -D /srv rm data").deleted, ["/srv/data"]);
    // Words only known at runtime: the code is not known.
    assert_eq!(shlens::parse("sudo -s rm $X").steps().len(), 1);
}

#[test]
fn a_cd_behind_a_program_wrapper_does_not_move_the_shell() {
    for cmd in [
        "sudo cd /srv; rm data",
        "env cd /srv; rm data",
        "nohup cd /srv; rm data",
    ] {
        assert_eq!(files(cmd).deleted, ["/work/data"], "{cmd}");
    }
    for cmd in [
        "builtin cd /srv; rm data",
        "command cd /srv; rm data",
        "time cd /srv; rm data",
    ] {
        assert_eq!(files(cmd).deleted, ["/srv/data"], "{cmd}");
    }
}

#[test]
fn env_reads_its_options_then_assignments() {
    // After the first assignment no more options: `-i` is the command.
    assert_eq!(argv("env FOO=1 -i rm x"), ["-i", "rm", "x"]);
    assert_eq!(
        phrase("env -i FOO=1 rm x"),
        "delete x, with an empty environment"
    );
    assert_eq!(phrase("env - rm x"), "delete x, with an empty environment");
    assert_eq!(files("env -Csub cat x").read, ["/work/sub/x"]);
    assert_eq!(files("env --chd=sub cat x").read, ["/work/sub/x"]);
    // `-S` splits plain words.
    assert_eq!(argv("env -S 'python3 -u' a.py"), ["python3", "-u", "a.py"]);
    for cmd in [
        "env --bogus rm x",
        "env -u",
        "env -0 rm x",
        "env -C '' rm x",
        "env -S 'A=1 rm' x",
        "env -S \"rm 'x y'\"",
        "env -S rm -i x",
        "env --help rm x",
    ] {
        stays_unknown(cmd);
    }
    // Without a command it prints the environment.
    for cmd in ["env", "env A=1", "env -i", "env -u X"] {
        assert_eq!(phrase(cmd), "print the environment", "{cmd}");
    }
    stays_unknown("env --bogus");
}

#[test]
fn timeout_reads_its_duration() {
    assert_eq!(
        phrase("timeout -k5 -sKILL 1m rm x"),
        "delete x, for at most 1 minute"
    );
    assert_eq!(
        phrase("timeout --sig=HUP 2h rm x"),
        "delete x, for at most 2 hours"
    );
    // A duration of 0 disables the limit.
    assert_eq!(phrase("timeout 0 rm x"), "delete x");
    for cmd in [
        "timeout abc rm x",
        "timeout 5S rm x",
        "timeout -x 5 rm x",
        "timeout -k abc 5 rm x",
        "timeout --v 5 rm x",
        // uutils' timeout reads options after the duration, GNU's runs `-s`.
        "timeout 5 -s KILL rm x",
        "timeout 5",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn the_time_keyword_and_the_time_program() {
    // The keyword takes `-p` only: `-o` is the command.
    assert_eq!(argv("time -o t.txt make"), ["-o", "t.txt", "make"]);
    assert_eq!(argv("time -p -- make"), ["make"]);
    // The program writes its report to the file.
    for cmd in [
        "/usr/bin/time -o t.txt make",
        "X=1 time -o t.txt make",
        "command time -o t.txt make",
    ] {
        assert_eq!(files(cmd).written, ["/work/t.txt"], "{cmd}");
        assert_eq!(shlens::parse(cmd).steps()[0].argv, ["make"], "{cmd}");
    }
    assert_eq!(
        phrase("/usr/bin/time -a -o t.txt make"),
        "run the default make target, timed (appended to t.txt)"
    );
    // A device is no file.
    assert!(
        files("/usr/bin/time -o /dev/stdout make")
            .written
            .is_empty()
    );
    stays_unknown("/usr/bin/time -x make");
}

#[test]
fn nice_reads_its_adjustment() {
    assert_eq!(
        phrase("nice make"),
        "run the default make target, with lower priority"
    );
    assert_eq!(
        phrase("nice -n 5 make"),
        "run the default make target, with lower priority"
    );
    assert_eq!(
        phrase("nice -5 make"),
        "run the default make target, with lower priority"
    );
    assert_eq!(
        phrase("nice -n -5 make"),
        "run the default make target, with higher priority"
    );
    assert_eq!(
        phrase("nice --10 make"),
        "run the default make target, with higher priority"
    );
    // `-10` is +10; the last adjustment counts.
    assert_eq!(
        phrase("nice -n -5 -10 make"),
        "run the default make target, with lower priority"
    );
    assert_eq!(phrase("nice -n 0 make"), "run the default make target");
    for cmd in [
        "nice -n x make",
        "nice -5x make",
        "nice -x make",
        "nice -n 5",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn xargs_options() {
    let steps = shlens::parse("ls | xargs -0 -P4 -n1 rm").steps();
    assert_eq!(steps[1].argv, ["rm"]);
    assert_eq!(steps[1].phrase, "delete each listed file");
    // `-a FILE`: the inputs come from the file.
    let flow = shlens::parse_with("ls | xargs -a list rm", Some("/work"));
    assert_eq!(flow.steps()[1].phrase, "delete each file listed in list");
    assert_eq!(flow.files().read, ["/work/list"]);
    assert_eq!(
        shlens::parse_with("xargs -a list mv -t dst", Some("/work"))
            .files()
            .read,
        ["/work/list"]
    );
    // The placeholder in a cluster, the last one given.
    assert_eq!(
        shlens::parse("ls | xargs -ri mv {} logs/").steps()[1].wrappers[0].placeholder(),
        Some("{}")
    );
    assert_eq!(
        shlens::parse("ls | xargs -I % -I @ mv @ logs/").steps()[1].wrappers[0].placeholder(),
        Some("@")
    );
    assert_eq!(
        shlens::parse("ls | xargs -p rm").steps()[1].phrase,
        "delete each listed file, asking before each run"
    );
    let flow = shlens::parse("ls | xargs --bogus rm");
    assert!(flow.steps()[1].wrappers.is_empty());
    assert!(flow.steps()[1].op.is_none());
}

#[test]
fn builtins_read_their_options() {
    assert_eq!(phrase("command -pv ls"), "locate the command `ls`");
    // `-v` of the command run is not `command`'s.
    assert_eq!(
        phrase("command grep -v test f"),
        "show f without the lines matching `test`"
    );
    assert_eq!(
        phrase("exec -c make"),
        "run the default make target, in place of the shell, with an empty environment"
    );
    assert_eq!(argv("exec -a name make"), ["make"]);
    for cmd in [
        "builtin -x cd",
        "command -x ls",
        "exec --help make",
        "nohup -x make",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn a_function_of_the_flow_still_wins() {
    assert_eq!(
        shlens::parse("sudo() { echo hi; }; sudo rm x").steps()[1].phrase,
        "call the function `sudo` with `rm` and `x`:"
    );
    // `sudo f` runs a program called f.
    let steps = shlens::parse("f() { rm x; }; sudo f").steps();
    assert_eq!(steps.last().unwrap().phrase, "run `f`, as root");
}

// ------------------------------------------------------------------ more wrappers

#[test]
fn more_wrappers_run_their_command() {
    for (cmd, phrase_) in [
        ("stdbuf -oL rm x", "delete x"),
        ("stdbuf --output=0 -eL rm x", "delete x"),
        ("setsid -f rm x", "delete x"),
        ("ionice -c3 rm x", "delete x, with idle I/O priority"),
        ("ionice -c 2 -n 7 rm x", "delete x"),
        ("taskset -c 0,1 rm x", "delete x"),
        ("taskset 03 rm x", "delete x"),
        ("chrt -o 0 rm x", "delete x"),
        ("chrt -b rm x", "delete x"),
        ("chrt 50 rm x", "delete x"),
        (
            "systemd-run --user --scope -q -p MemoryMax=4G rm x",
            "delete x, in a systemd scope",
        ),
        ("runuser -u www -- rm x", "delete x, as www"),
        ("doas -u www rm x", "delete x, as www"),
        ("doas -n rm x", "delete x, as root"),
    ] {
        assert_eq!(phrase(cmd), phrase_, "{cmd}");
        assert_eq!(argv(cmd), ["rm", "x"], "{cmd}");
    }
    for cmd in [
        "stdbuf rm x",
        "stdbuf -x L rm x",
        "ionice -p 5",
        "taskset -p 3 77",
        "chrt -p 5 77",
        "systemd-run rm x",
        "systemd-run --user rm x",
        "systemd-run --scope -H web1 rm x",
        "systemd-run --scope rm '$HOME'",
        "runuser -u www rm -f x",
        "doas -s rm x",
        "doas -C doas.conf rm x",
        "chroot /mnt rm x",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn pkexec_runs_in_the_home_folder() {
    let flow = shlens::parse_with("pkexec rm data", Some("/work"));
    assert_eq!(flow.files().deleted, ["~root/data"]);
    assert_eq!(
        flow.steps()[0].phrase,
        "delete data, as root, in the home folder of root"
    );
    assert_eq!(files("pkexec -u www rm data").deleted, ["~www/data"]);
    assert_eq!(files("pkexec --keep-cwd rm data").deleted, ["/work/data"]);
    // Exact words only, no `--`.
    for cmd in [
        "pkexec --user=www rm x",
        "pkexec -- rm x",
        "pkexec --help rm x",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn flock_holds_a_lock_file() {
    let flow = shlens::parse_with("flock -n lk rm x", Some("/work"));
    assert_eq!(flow.steps()[0].phrase, "delete x, holding a lock on lk");
    assert_eq!(flow.files().written, ["/work/lk"]);
    assert_eq!(flow.files().deleted, ["/work/x"]);
    let flow = shlens::parse_with("flock lk rm lk", Some("/work"));
    assert_eq!(flow.files().deleted, ["/work/lk"]);
    // `-c CODE` after the file is shell code.
    let flow = shlens::parse_with("flock lk -c 'rm x; cat y'", Some("/work"));
    let steps = flow.steps();
    assert_eq!(steps[0].phrase, "run in a shell, holding a lock on lk:");
    assert_eq!(steps[1].phrase, "delete x");
    assert_eq!(flow.files().written, ["/work/lk"]);
    for cmd in [
        "flock 9",
        "flock -c 'rm x' lk",
        "flock lk -c 'rm x' y",
        "flock -q lk rm x",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn su_and_script_run_shell_code() {
    let flow = shlens::parse_with("su -c 'rm data'", Some("/work"));
    assert_eq!(flow.steps()[0].phrase, "run in a shell, as root:");
    assert_eq!(flow.files().deleted, ["/work/data"]);
    // Options after the user, a login shell.
    let flow = shlens::parse_with("su - www -c 'rm data'", Some("/work"));
    assert_eq!(flow.steps()[0].phrase, "run in a login shell, as www:");
    assert_eq!(flow.files().deleted, ["$PWD/data"]);
    assert_eq!(
        shlens::parse("runuser www -c 'rm data'").steps()[0].phrase,
        "run in a shell, as www:"
    );
    let flow = shlens::parse_with("script -qc 'rm data' build.log", Some("/work"));
    assert_eq!(
        flow.steps()[0].phrase,
        "run in a shell, recording the session to build.log:"
    );
    assert_eq!(flow.files().written, ["/work/build.log"]);
    assert_eq!(flow.files().deleted, ["/work/data"]);
    assert_eq!(
        shlens::parse_with("script -c make", Some("/work"))
            .files()
            .written,
        ["/work/typescript"]
    );
    for cmd in [
        "su www -s /bin/fish -c 'rm data'",
        "su www -c 'rm data' extra",
        "su www",
        "script -c make a b",
    ] {
        stays_unknown(cmd);
    }
}

#[test]
fn runner_options_they_dont_know_leave_the_command_unknown() {
    for cmd in [
        "uv run --bogus mytool a",
        "uv run --no-sync=1 mytool a",
        "uv run --show-settings mytool a",
        "uv --frozen run mytool a",
        "uv run -x mytool a",
        "uvx --bogus mytool a",
        "uvx --help mytool",
        "uv tool run --version mytool",
        "npx --bogus mytool a",
        "npm exec --foo bar mytool",
        "bunx --bogus mytool a",
        "pnpm --bogus exec mytool",
        "pipx run --bogus mytool",
        "poetry run --bogus mytool",
        "hatch --bogus run mytool",
        "mise exec --bogus -- mytool",
        "bundle exec --bogus mytool",
        // A value the shell may split: the second wheel would be the command.
        "uv run --with ../w/*.whl pytest",
        "uv run -w *.whl pytest",
    ] {
        let flow = shlens::parse(cmd);
        let step = &flow.steps()[0];
        assert!(step.wrappers.is_empty(), "{cmd}: {:?}", step.wrappers);
        assert!(step.op.is_none(), "{cmd}: {}", step.phrase);
    }
    // Hidden options uv takes.
    for cmd in [
        "uv run --preview mytool a",
        "uv run --native-tls mytool a",
        "uv --preview run mytool a",
        "uvx --native-tls mytool a",
    ] {
        assert_eq!(argv(cmd), ["mytool", "a"], "{cmd}");
    }
}

// ------------------------------------------------------------------ review findings

/// A word the shell makes several (`{A=1,rm}` is `A=1` and `rm`) is no assignment, no
/// value and no code of a wrapper.
#[test]
fn a_word_that_expands_is_no_assignment_value_or_code() {
    for cmd in [
        "env {A=1,rm} echo hi",
        "env {A=1,reboot}",
        "env -S{rm,x} y",
        "sudo {A=1,rm} echo hi",
        "sudo -u{a,b} rm x",
        "flock lk -c *",
        "flock lk -c echo\\ {a,b}",
        "su -c{a,b}",
        "su --command=* www",
        "script -c{a,b}",
        "pkexec -u {a,b} rm x",
    ] {
        stays_unknown(cmd);
    }
}

/// GNU env and uutils env pass a `--` after `-S` on to the command
/// (`env -S 'echo' -- -f x` prints `-- -f x`).
#[test]
fn env_split_string_keeps_a_later_dashdash() {
    assert_eq!(
        argv("env -S 'rm' -- -f secret"),
        ["rm", "--", "-f", "secret"]
    );
    assert_eq!(
        files("env -S 'rm' -- -f secret").deleted,
        ["/work/-f", "/work/secret"]
    );
}

/// `mv -t {d1,d2} src` is `mv -t d1 d2 src`: a value the shell makes several moves the
/// other words.
#[test]
fn copy_and_move_values_that_expand() {
    for cmd in [
        "mv -t {dir1,dir2} src",
        "mv -S {.bak,extra} src dst",
        "cp --target-directory {a,b} src",
        "ln -t * src",
    ] {
        let step = &shlens::parse(cmd).steps()[0];
        assert!(step.op.is_none(), "{cmd}: {}", step.phrase);
    }
    assert_eq!(phrase("mv -t dst a b"), "move a and b to dst");
}

/// A file a wrapper reads and the command moves is read and moved; compared where
/// each one opens it.
#[test]
fn a_file_the_wrapper_reads_and_the_command_moves() {
    let f = files("xargs -a list.txt mv -t archive/ list.txt");
    assert_eq!(f.read, ["/work/list.txt"]);
    assert_eq!(f.deleted, ["/work/list.txt"]);
    let f = files("xargs -a list env -C sub mv -t dst list");
    assert_eq!(f.read, ["/work/list"]);
    assert_eq!(f.deleted, ["/work/sub/list"]);
}

/// pnpm `-w` runs the command in the workspace root, `-r` and `--filter` in packages
/// (tried with pnpm 10); npm's and bun's workspace options alike.
#[test]
fn runner_options_that_move_the_command_leave_it_unknown() {
    for cmd in [
        "pnpm -w exec rm file",
        "pnpm --workspace-root exec rm file",
        "pnpm -r exec rm dist",
        "pnpm --recursive exec rm dist",
        "pnpm --filter web exec rm dist",
        "pnpm -F web exec rm dist",
        "npm exec -w web -- rm dist",
        "npm exec --workspaces -- rm dist",
        "npx --prefix sub rm dist",
        "bun --filter web x rm dist",
        "hatch -p other run rm dist",
    ] {
        let step = &shlens::parse(cmd).steps()[0];
        assert!(step.wrappers.is_empty(), "{cmd}: {:?}", step.wrappers);
    }
    // Those that only pick the environment keep the directory (tried with uv 0.13).
    for cmd in ["uv run --package b rm x", "uv run --project sub rm x"] {
        assert_eq!(files(cmd).deleted, ["/work/x"], "{cmd}");
    }
}

/// GNU xargs gives the command `/dev/null` as stdin when it reads the inputs from it,
/// its own stdin with `-a` (checked with `sh -c cat`).
#[test]
fn xargs_arg_file_keeps_the_commands_stdin() {
    let flow = shlens::parse_with(
        "xargs -a patterns.txt -I {} grep {} < data.txt",
        Some("/work"),
    );
    let step = &flow.steps()[0];
    assert_eq!(step.phrase, "search data.txt for `{}`");
    assert_eq!(flow.files().read, ["/work/data.txt", "/work/patterns.txt"]);
}

/// `sh -c echo\ {a,b}` runs `echo a` (`echo b` is its `$0`): code the shell makes
/// several words of is not parsed.
#[test]
fn shell_code_that_expands_is_not_parsed() {
    for cmd in ["sh -c echo\\ {a,b}", "bash -c *"] {
        assert_eq!(shlens::parse(cmd).steps().len(), 1, "{cmd}");
    }
}

/// Without `-a`, xargs gives the child `/dev/null` as stdin (not the pipe); with `-a`
/// and no `-I`, the child keeps xargs' own stdin rather than reading the list file.
#[test]
fn xargs_stdin_isolation_with_replace_and_arg_file() {
    // Under `-I`, rg sees `/dev/null` and searches the current folder (not the pipe).
    let flow = shlens::parse_with("ls | xargs -I {} rg {}", Some("/work"));
    assert_eq!(flow.steps()[1].phrase, "search the current folder for `{}`");
    assert_eq!(flow.files().read, ["/work"]);
    // Under `-I`, grep sees `/dev/null` (not the pipe).
    let flow = shlens::parse_with("ls | xargs -I {} grep {}", Some("/work"));
    assert_eq!(flow.steps()[1].phrase, "search /dev/null for `{}`");
    // Under `-I`, nested shell commands also get `/dev/null`.
    let flow = shlens::parse("ls | xargs -I {} sh -c 'cat'");
    assert_eq!(flow.steps()[2].phrase, "show /dev/null");
    // `< list.txt` is still recorded as read when xargs consumes stdin.
    let f = files("xargs -I {} mv {} dst < list.txt");
    assert_eq!(f.read, ["/work/list.txt"]);
    assert_eq!(f.written, ["/work/dst"]);
    assert!(f.deleted.is_empty(), "{:?}", f.deleted);
    let f = files("xargs mv -t dst < list.txt");
    assert_eq!(f.read, ["/work/list.txt"]);
    assert_eq!(f.written, ["/work/dst"]);
    assert!(f.deleted.is_empty(), "{:?}", f.deleted);
    // With `-a FILE` and no `-I`, a command reading stdin keeps xargs' stdin, not FILE.
    let flow = shlens::parse_with("xargs -a list.txt cat - a.txt < in.txt", Some("/work"));
    assert_eq!(
        flow.steps()[0].phrase,
        "show in.txt, a.txt and each file listed in list.txt"
    );
    assert_eq!(
        flow.files().read,
        ["/work/in.txt", "/work/a.txt", "/work/list.txt"]
    );
    let flow = shlens::parse_with("xargs -a list.txt sh -c 'cat' _ < in.txt", Some("/work"));
    assert_eq!(flow.steps()[1].phrase, "show in.txt");
    assert_eq!(flow.files().read, ["/work/list.txt", "/work/in.txt"]);
    let f = files("xargs -a list.txt tee < in.txt");
    assert_eq!(f.read, ["/work/in.txt", "/work/list.txt"]);
}

/// `nohup` writes `nohup.out` when stdout is a terminal, not when redirected or piped.
#[test]
fn nohup_writes_nohup_out_when_stdout_is_not_redirected() {
    assert_eq!(files("nohup ./server").written, ["/work/nohup.out"]);
    assert_eq!(
        files("nohup ./server > server.log 2>&1").written,
        ["/work/server.log"]
    );
    assert!(files("nohup ./server > /dev/null 2>&1").written.is_empty());
    assert!(files("nohup ./server | cat").written.is_empty());
    assert_eq!(
        files("nohup env -C sub ./server").written,
        ["/work/nohup.out"]
    );
    let f = files("nohup rm foo");
    assert_eq!(f.written, ["/work/nohup.out"]);
    assert_eq!(f.deleted, ["/work/foo"]);
    let f = files("nohup rm nohup.out > out.log");
    assert_eq!(f.written, ["/work/out.log"]);
    assert_eq!(f.deleted, ["/work/nohup.out"]);
}

#[test]
fn step_env_includes_prefix_and_wrapper_assignments() {
    let pairs = |cmd: &str| -> Vec<(String, Option<String>)> {
        shlens::parse(cmd).steps()[0]
            .env
            .iter()
            .map(|a| (a.name.clone(), a.value.as_ref().map(|w| w.text.clone())))
            .collect()
    };

    // Plain shell prefix assignment
    assert_eq!(
        pairs("NODE_ENV=production npm run build"),
        vec![("NODE_ENV".into(), Some("production".into()))]
    );
    // `env` wrapper assignments
    assert_eq!(
        pairs("env FOO=1 BAR=two echo hi"),
        vec![
            ("FOO".into(), Some("1".into())),
            ("BAR".into(), Some("two".into())),
        ]
    );
    // `sudo` wrapper assignments
    assert_eq!(
        pairs("sudo -u www FOO=1 make"),
        vec![("FOO".into(), Some("1".into()))]
    );
    // `cross-env` runner assignments
    assert_eq!(
        pairs("cross-env NODE_ENV=production DEBUG=app vite build"),
        vec![
            ("NODE_ENV".into(), Some("production".into())),
            ("DEBUG".into(), Some("app".into())),
        ]
    );
    // Combined prefix + wrappers preserve outermost-to-innermost order.
    assert_eq!(
        pairs("A=1 env B=2 sudo C=3 cross-env D=4 echo hi"),
        vec![
            ("A".into(), Some("1".into())),
            ("B".into(), Some("2".into())),
            ("C".into(), Some("3".into())),
            ("D".into(), Some("4".into())),
        ]
    );
    // Dynamic and quoted flags are preserved on values.
    let step = &shlens::parse("TOKEN=\"$SECRET\" echo hi").steps()[0];
    assert_eq!(step.env.len(), 1);
    let val = step.env[0].value.as_ref().unwrap();
    assert_eq!(val.text, "$SECRET");
    assert!(val.dynamic && val.quoted);

    // Ordinary commands have empty env.
    assert!(pairs("echo hi").is_empty());
}
