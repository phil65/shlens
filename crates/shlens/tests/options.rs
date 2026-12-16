//! Options that are easy to misread.

fn phrase(cmd: &str) -> String {
    shlens::parse(cmd).steps()[0].phrase.clone()
}

fn embedded(cmd: &str) -> Option<String> {
    shlens::parse(cmd).steps()[0]
        .embedded
        .as_ref()
        .map(|e| e.source.clone())
}

#[test]
fn grep_s_only_hides_error_messages() {
    assert_eq!(phrase("grep -rns foo src"), "search src for `foo`");
    assert_eq!(phrase("grep -qs foo f"), "check whether f contains `foo`");
    assert_eq!(
        phrase("grep --silent foo f"),
        "check whether f contains `foo`"
    );
}

#[test]
fn code_option_of_an_interpreter() {
    assert_eq!(
        embedded("python -c 'print(1)'").as_deref(),
        Some("print(1)")
    );
    assert_eq!(
        embedded("python3 -X importtime -c 'import x'").as_deref(),
        Some("import x")
    );
    assert_eq!(
        embedded("python -uc 'print(1)'").as_deref(),
        Some("print(1)")
    );
    assert_eq!(
        embedded("python -W ignore -c 'print(1)' -c x").as_deref(),
        Some("print(1)")
    );
    assert_eq!(
        embedded("node -e 'console.log(1)'").as_deref(),
        Some("console.log(1)")
    );
    assert_eq!(
        embedded("node --eval 'console.log(1)'").as_deref(),
        Some("console.log(1)")
    );
    assert_eq!(
        embedded("node -r ts-node/register -p '1+1'").as_deref(),
        Some("1+1")
    );
    assert_eq!(
        embedded("bun -e 'console.log(1)'").as_deref(),
        Some("console.log(1)")
    );
    assert_eq!(embedded("ruby -ne 'puts $_' f").as_deref(), Some("puts $_"));
    assert_eq!(
        embedded("perl -pi -e 's/a/b/' f").as_deref(),
        Some("s/a/b/")
    );
    assert_eq!(
        embedded("perl -i.bak -lne 'print' f").as_deref(),
        Some("print")
    );
    assert_eq!(
        embedded("perl -MJSON -e 'print 1'").as_deref(),
        Some("print 1")
    );
}

#[test]
fn options_of_the_script_are_not_code() {
    assert_eq!(embedded("python train.py -c config.yaml"), None);
    assert_eq!(
        phrase("python train.py -c config.yaml"),
        "run the Python script train.py with `-c config.yaml`"
    );
    assert_eq!(embedded("python -m pytest -c pytest.ini tests"), None);
    assert_eq!(
        phrase("python -m pytest -c pytest.ini tests"),
        "run the tests in tests, via `python -m`"
    );
    assert_eq!(embedded("node server.js -e prod"), None);
    assert_eq!(embedded("python -- -c"), None);
}

#[test]
fn a_heredoc_is_the_code_only_without_a_script() {
    assert_eq!(
        embedded("python3 - <<'EOF'\nprint(1)\nEOF").as_deref(),
        Some("print(1)\n")
    );
    assert_eq!(
        embedded("python3 -u <<'EOF'\nprint(1)\nEOF").as_deref(),
        Some("print(1)\n")
    );
    assert_eq!(
        embedded("python3 -X dev - <<'EOF'\nprint(1)\nEOF").as_deref(),
        Some("print(1)\n")
    );
    assert_eq!(embedded("python3 tool.py <<'EOF'\ndata\nEOF"), None);
    assert_eq!(embedded("python3 -m tool <<'EOF'\ndata\nEOF"), None);
}

#[test]
fn node_print_with_eval() {
    for cmd in [
        "node -pe '1+1'",
        "node -ep '1+1'",
        "node -p -e '1+1'",
        "node --print --eval '1+1'",
        "node -p '1+1'",
        "node --print='1+1'",
    ] {
        assert_eq!(embedded(cmd).as_deref(), Some("1+1"), "{cmd}");
    }
}

#[test]
fn python_module_attached_to_its_option() {
    assert_eq!(
        phrase("python3 -mpytest tests -q"),
        "run the tests in tests, via `python3 -m`"
    );
    assert_eq!(
        phrase("python3 -um http.server"),
        "serve the current folder over HTTP on port 8000"
    );
    assert_eq!(
        embedded("python3 -mjson.tool <<'EOF'\n{\"a\": 1}\nEOF"),
        None
    );
}

#[test]
fn read_options_that_take_a_value_are_not_variables() {
    assert_eq!(phrase("read -r line"), "read a line into line");
    assert_eq!(
        phrase("read -u 3 line"),
        "read a line from file descriptor 3 into line"
    );
    assert_eq!(
        phrase("read -r -p 'Name: ' -t 5 first last"),
        "read a line into first and last"
    );
    assert_eq!(phrase("read -rn1 key"), "read a line into key");
    assert_eq!(phrase("read -d '' -r text"), "read a line into text");
    assert_eq!(phrase("read -ra parts"), "read a line into the array parts");
    assert_eq!(phrase("read -r"), "read a line");
    assert_eq!(
        phrase("read -r a b < notes.txt"),
        "read a line from notes.txt into a and b"
    );
}

#[test]
fn a_dry_run_of_an_install_installs_nothing() {
    for cmd in [
        "npm install --dry-run",
        "npm install left-pad --dry-run",
        "bun install --dry-run",
        "bun add zod --dry-run",
        "uv sync --dry-run",
        "uv lock --dry-run",
        "uv pip sync requirements.txt --dry-run",
        "uv pip install httpx --dry-run",
        "cargo add serde --dry-run",
        "cargo update --dry-run",
        "cargo install ripgrep --dry-run",
    ] {
        let step = shlens::parse(cmd).steps()[0].clone();
        let op = step.op.unwrap_or_else(|| panic!("{cmd}: no description"));
        assert_eq!(
            op.category,
            shlens::Category::Other,
            "{cmd}: {}",
            step.phrase
        );
        assert!(
            step.phrase.starts_with("check what "),
            "{cmd}: {}",
            step.phrase
        );
        assert!(step.phrase.ends_with(" would do"), "{cmd}: {}", step.phrase);
    }
    assert_eq!(
        phrase("npm install left-pad --dry-run"),
        "check what installing `left-pad` would do"
    );
    assert_eq!(
        phrase("uv sync --dry-run"),
        "check what installing the project's dependencies would do"
    );
    // Switched off again, it installs.
    assert_eq!(
        shlens::parse("npm install --dry-run --no-dry-run").steps()[0]
            .op
            .as_ref()
            .unwrap()
            .category,
        shlens::Category::Fetch
    );
}

/// npm and bun let an option take the `--dry-run` after it as its value.
#[test]
fn a_dry_run_flag_taken_as_a_value_is_no_dry_run() {
    let category = |cmd: &str| {
        let step = shlens::parse(cmd).steps()[0].clone();
        step.op
            .unwrap_or_else(|| panic!("{cmd}: no description"))
            .category
    };
    for cmd in [
        "npm install --prefix --dry-run left-pad",
        "npm install --cache --dry-run left-pad",
        "npm install --some-option --dry-run left-pad",
        "npm install $OPTS --dry-run left-pad",
        "bun add --cwd --dry-run zod",
        "bun install --registry --dry-run",
    ] {
        assert_eq!(category(cmd), shlens::Category::Fetch, "{cmd}");
    }
    for cmd in [
        "npm publish --tag --dry-run",
        "npm publish --otp --dry-run",
        "bun publish --tag --dry-run",
        "pnpm publish --some-option --dry-run",
    ] {
        assert_eq!(category(cmd), shlens::Category::Send, "{cmd}");
    }
    // After a switch or an option with its value attached it is a dry run.
    for cmd in [
        "npm install -D --dry-run left-pad",
        "npm install --save-dev --dry-run left-pad",
        "npm install --prefix=web --dry-run",
        "npm install --prefix web --dry-run",
        "bun add -d --dry-run zod",
        "npm publish --access public --dry-run",
    ] {
        assert_eq!(category(cmd), shlens::Category::Other, "{cmd}");
    }
}

/// The second operand of uniq and xxd is the file they write.
#[test]
fn a_second_operand_can_be_the_output() {
    let flow = shlens::parse("uniq a.txt out.txt");
    assert_eq!(flow.files().read, ["a.txt"]);
    assert_eq!(flow.files().written, ["out.txt"]);
    assert_eq!(
        flow.steps()[0].phrase,
        "remove repeated lines of a.txt, save to out.txt"
    );
    let flow = shlens::parse("sort a.txt | uniq -c - counts.txt");
    assert_eq!(flow.files().written, ["counts.txt"]);
    assert_eq!(flow.files().read, ["a.txt"]);
    assert_eq!(phrase("uniq a.txt"), "remove repeated lines of a.txt");

    let flow = shlens::parse("xxd a.bin out.hex");
    assert_eq!(flow.files().read, ["a.bin"]);
    assert_eq!(flow.files().written, ["out.hex"]);
    let flow = shlens::parse("xxd -r dump.hex out.bin");
    assert_eq!(flow.files().read, ["dump.hex"]);
    assert_eq!(flow.files().written, ["out.bin"]);
    assert_eq!(
        flow.steps()[0].phrase,
        "turn the hex dump dump.hex back into bytes, save to out.bin"
    );
    let flow = shlens::parse("cat dump.hex | xxd -r - out.bin");
    assert_eq!(flow.files().written, ["out.bin"]);
    assert_eq!(phrase("xxd a.bin"), "dump the bytes of a.bin");
    assert_eq!(phrase("xxd -l 16 -s 4 a.bin"), "dump the bytes of a.bin");
}
