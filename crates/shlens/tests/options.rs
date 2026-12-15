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
        "run the Python module `pytest -c pytest.ini tests`"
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
        "run the Python module `pytest tests -q`"
    );
    assert_eq!(
        phrase("python3 -um http.server"),
        "run the Python module `http.server`"
    );
    assert_eq!(
        embedded("python3 -mjson.tool <<'EOF'\n{\"a\": 1}\nEOF"),
        None
    );
}
