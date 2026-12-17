//! Search and network: `rga` (ripgrep-all: ripgrep's options plus its own, searching
//! inside documents and archives too), `ast-grep` / `sg` (code patterns; `-U` and `-i`
//! rewrite files), `xh` (HTTP requests like curl and httpie).

use shlens::{Category, Details, Step, Target};

fn step(cmd: &str) -> Step {
    let mut s = shlens::parse_with(cmd, Some("/home/me/proj")).steps();
    s.pop().expect(cmd)
}

fn phrase(cmd: &str) -> String {
    let s = step(cmd);
    assert!(s.op.is_some(), "{cmd}: unknown");
    s.phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn inputs(cmd: &str) -> Vec<String> {
    names(step(cmd).op.expect(cmd).inputs)
}

fn outputs(cmd: &str) -> Vec<String> {
    names(step(cmd).op.expect(cmd).outputs)
}

fn names(ts: Vec<Target>) -> Vec<String> {
    ts.into_iter()
        .map(|t| match t {
            Target::Path { resolved, .. } => resolved,
            Target::Stdin => "<stdin>".into(),
            Target::Stdout => "<stdout>".into(),
            Target::Url { url } => format!("url:{url}"),
            other => format!("{other:?}"),
        })
        .collect()
}

fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

fn method(cmd: &str) -> Option<String> {
    match step(cmd).op.expect(cmd).details {
        Some(Details::Fetch { method, .. }) => Some(method),
        _ => None,
    }
}

// ------------------------------------------------------------------ rga

#[test]
fn rga_searches_like_ripgrep_and_inside_documents() {
    assert_eq!(
        phrase("rga invoice docs"),
        "search docs for `invoice`, also inside documents and archives"
    );
    assert_eq!(category("rga invoice docs"), Some(Category::Search));
    assert_eq!(
        phrase("rga -i --rga-adapters=+pdfpages total reports"),
        "search reports for `total` (ignoring case), also inside documents and archives"
    );
    assert_eq!(
        phrase("rga --rga-no-cache -l invoice ."),
        "search the current folder for `invoice`, list matching files, also inside documents and archives"
    );
    assert_eq!(inputs("rga invoice docs"), ["/home/me/proj/docs"]);
    // The cache it writes, when its path is given.
    assert_eq!(
        outputs("rga --rga-cache-path=cache invoice docs"),
        ["<stdout>", "/home/me/proj/cache"]
    );
    assert_eq!(
        phrase("rga --rga-list-adapters"),
        "list the adapters of `rga`"
    );
    assert_eq!(phrase("rga --rg-version"), "print the rg version");
    // Its options need `=`; unknown ones and ripgrep's own preprocessing leave it unknown.
    unknown("rga --rga-adapters zip x .");
    unknown("rga --rga-bogus x .");
    unknown("rga --pre cat x .");
    unknown("rga -z x .");
    unknown("rga --bogus x .");
    // Configuration that can name other programs.
    unknown("rga --rga-config-file=my.jsonc x .");
    unknown("RGA_CONFIG=x rga x .");
    unknown("RIPGREP_CONFIG_PATH=rc rga x .");
}

// ------------------------------------------------------------------ ast-grep

#[test]
fn ast_grep_searches_code_patterns() {
    assert_eq!(
        phrase("ast-grep -p 'foo($A)' src"),
        "search src for the code pattern `foo($A)`"
    );
    assert_eq!(
        phrase("ast-grep run -p 'foo($A)' -l rust"),
        "search the current folder for the code pattern `foo($A)` (language `rust`)"
    );
    assert_eq!(
        phrase("sg -p 'foo($A)' -l rust"),
        "search the current folder for the code pattern `foo($A)` (language `rust`)"
    );
    // shadow's `sg` runs a command as a group.
    unknown("sg run -p x");
    unknown("sg test -c make");
    unknown("sg wheel -c make");
    unknown("sg - wheel");
    assert_eq!(
        phrase("ast-grep run -k call_expression src"),
        "search src for `call_expression` nodes"
    );
    assert_eq!(category("ast-grep -p x src"), Some(Category::Search));
    assert_eq!(
        inputs("ast-grep -p x src lib"),
        ["/home/me/proj/src", "/home/me/proj/lib"]
    );
    assert_eq!(inputs("ast-grep -p x"), ["/home/me/proj"]);
    assert_eq!(
        inputs("cat a.rs | ast-grep -p x --stdin -l rust"),
        ["<stdin>"]
    );
    assert_eq!(
        phrase("ast-grep -p x --files-with-matches src"),
        "search src for the code pattern `x`, list matching files"
    );
    // A rewrite without `-U` or `-i` only shows it.
    assert_eq!(
        phrase("ast-grep -p 'foo($A)' -r 'bar($A)' src"),
        "search src for the code pattern `foo($A)`, showing `bar($A)` in place of each match"
    );
    assert_eq!(
        category("ast-grep -p 'foo($A)' -r 'bar($A)' src"),
        Some(Category::Search)
    );
    unknown("ast-grep src -p x");
    unknown("ast-grep -p x --bogus src");
    unknown("ast-grep -p *.rs src");
    assert_eq!(phrase("ast-grep --version"), "print the ast-grep version");
    assert_eq!(phrase("sg -h"), "show the help of `ast-grep`");
}

#[test]
fn ast_grep_rewrites_files() {
    assert_eq!(
        phrase("ast-grep -p 'foo($A)' -r 'bar($A)' -U src"),
        "rewrite the code pattern `foo($A)` to `bar($A)` in src"
    );
    assert_eq!(
        category("ast-grep -p 'foo($A)' -r 'bar($A)' -U src"),
        Some(Category::Edit)
    );
    assert_eq!(outputs("ast-grep -p a -r b -U src"), ["/home/me/proj/src"]);
    assert_eq!(outputs("ast-grep -p a -r b -U"), ["/home/me/proj"]);
    assert_eq!(
        phrase("ast-grep run -p a -r b -i src"),
        "rewrite the code pattern `a` to `b` in src interactively"
    );
    assert_eq!(category("ast-grep run -p a -i src"), Some(Category::Edit));
    match step("ast-grep -p a -r b -U src").op.unwrap().details {
        Some(Details::Replace {
            pattern,
            replacement,
            ..
        }) => {
            assert_eq!((pattern.as_str(), replacement.as_str()), ("a", "b"));
        }
        other => panic!("{other:?}"),
    }
    // Native language libraries are code.
    assert_eq!(
        category("ast-grep -p x --custom-languages allow src"),
        Some(Category::RunCode)
    );
    unknown("ast-grep -p x --custom-languages revoke src");
}

#[test]
fn ast_grep_scan_test_new() {
    assert_eq!(
        phrase("ast-grep scan"),
        "check the current folder with the ast-grep rules"
    );
    assert_eq!(category("ast-grep scan src"), Some(Category::Other));
    assert_eq!(
        phrase("ast-grep scan -U src"),
        "check and fix src with the ast-grep rules"
    );
    assert_eq!(category("ast-grep scan -U src"), Some(Category::Edit));
    assert_eq!(outputs("ast-grep scan -U src"), ["/home/me/proj/src"]);
    assert_eq!(
        phrase("ast-grep scan -r rules/no-unwrap.yml src"),
        "check src with the ast-grep rules in rules/no-unwrap.yml"
    );
    assert_eq!(
        inputs("ast-grep scan -r r.yml -c sg.yml src"),
        [
            "/home/me/proj/sg.yml",
            "/home/me/proj/r.yml",
            "/home/me/proj/src"
        ]
    );
    assert_eq!(phrase("ast-grep test"), "test the ast-grep rules");
    assert_eq!(category("ast-grep test"), Some(Category::Other));
    assert_eq!(
        phrase("ast-grep test -U"),
        "test the ast-grep rules, updating the snapshots"
    );
    assert_eq!(category("ast-grep test -U"), Some(Category::Write));
    assert_eq!(
        phrase("ast-grep new -y"),
        "create an ast-grep project in the current folder"
    );
    assert_eq!(category("ast-grep new -y"), Some(Category::Write));
    assert_eq!(
        phrase("ast-grep new rule no-unwrap -l rust -y"),
        "create the ast-grep rule `no-unwrap`"
    );
    assert_eq!(phrase("ast-grep lsp"), "start the ast-grep language server");
    assert_eq!(
        phrase("ast-grep completions zsh"),
        "print the zsh completion script of `ast-grep`"
    );
    unknown("ast-grep scan --bogus");
    // A placeholder in pattern / kind / rewrite leaves ast-grep unknown; in paths it works.
    for cmd in [
        "ls | xargs -I {} ast-grep -p {} src",
        "ls | xargs -I {} ast-grep -k {} src",
        "ls | xargs -I {} ast-grep -p a -r {} -U src",
    ] {
        assert_eq!(
            shlens::parse(cmd).steps()[1]
                .op
                .as_ref()
                .map(|o| o.category),
            None,
            "{cmd}"
        );
    }
    assert_eq!(
        shlens::parse("ls | xargs -I {} ast-grep -p 'foo($A)' {}").steps()[1].phrase,
        "search each input for the code pattern `foo($A)`"
    );
}

// ------------------------------------------------------------------ xh

#[test]
fn xh_fetches_and_sends() {
    // Without `-I`, xh sends its input as the body when the input is no terminal.
    assert_eq!(phrase("xh -I example.com/api"), "fetch example.com/api");
    assert_eq!(category("xh -I example.com/api"), Some(Category::Fetch));
    assert_eq!(method("xh -I example.com/api").as_deref(), Some("GET"));
    assert_eq!(inputs("xh -I example.com/api"), ["url:example.com/api"]);
    assert_eq!(
        phrase("xh example.com/api"),
        "send a request to example.com/api (a POST of the input, unless it is a terminal)"
    );
    assert_eq!(category("xh example.com/api"), Some(Category::Send));
    assert_eq!(method("xh example.com/api"), None);
    assert_eq!(
        phrase("xh -I example.com q==1 X-Token:abc"),
        "fetch example.com"
    );
    // A body makes it a POST.
    assert_eq!(
        phrase("xh -I api.example.com/users name=ann"),
        "send a POST request to api.example.com/users"
    );
    assert_eq!(
        category("xh -I api.example.com/users name=ann"),
        Some(Category::Send)
    );
    assert_eq!(
        method("xh -I api.example.com/users 'tags:=[1]'").as_deref(),
        Some("POST")
    );
    assert_eq!(
        phrase("xh -I put api.example.com/users/1 name=ann"),
        "send a PUT request to api.example.com/users/1"
    );
    assert_eq!(
        phrase("xh -I delete api.example.com/users/1"),
        "send a DELETE request to api.example.com/users/1"
    );
    assert_eq!(category("xh -I get example.com a=1"), Some(Category::Send));
    assert_eq!(
        phrase("echo '{}' | xh api.example.com"),
        "send a POST request to api.example.com with the input"
    );
    assert_eq!(
        phrase("xh api.example.com < body.json"),
        "send a POST request to api.example.com with the contents of body.json"
    );
    assert_eq!(
        inputs("xh api.example.com < body.json"),
        ["url:api.example.com", "/home/me/proj/body.json"]
    );
    // Files the items read.
    assert_eq!(
        inputs("xh -I -f example.com/up pic@cat.png note=@note.txt X-Key:@key.txt"),
        [
            "url:example.com/up",
            "/home/me/proj/cat.png",
            "/home/me/proj/note.txt",
            "/home/me/proj/key.txt"
        ]
    );
    assert_eq!(
        phrase("xh -I example.com @body.json"),
        "send a POST request to example.com with the contents of body.json"
    );
    // A leading word of letters is the method.
    assert_eq!(
        phrase("xh -I head example.com"),
        "fetch the headers of example.com"
    );
}

#[test]
fn xh_files_and_modes() {
    assert_eq!(
        phrase("xh -I -d example.com/f.zip -o f.zip"),
        "download example.com/f.zip to f.zip"
    );
    assert_eq!(
        outputs("xh -I -d example.com/f.zip -o f.zip"),
        ["/home/me/proj/f.zip"]
    );
    assert_eq!(
        phrase("xh -I -o page.html example.com"),
        "download example.com to page.html"
    );
    assert_eq!(
        phrase("xh -I -d example.com/f.zip"),
        "download example.com/f.zip to a file in the current folder"
    );
    // A session file is read and written.
    assert_eq!(
        inputs("xh -I --session ./s.json example.com"),
        ["url:example.com", "/home/me/proj/s.json"]
    );
    assert_eq!(
        outputs("xh -I --session ./s.json example.com"),
        ["<stdout>", "/home/me/proj/s.json"]
    );
    assert_eq!(
        outputs("xh -I --session-read-only ./s.json example.com"),
        ["<stdout>"]
    );
    // A bare session name lives in xh's config folder.
    assert_eq!(
        inputs("xh -I --session api example.com"),
        [
            "url:example.com",
            "~/.config/xh/sessions/example.com/api.json"
        ]
    );
    assert_eq!(
        outputs("xh -I --session api example.com"),
        ["<stdout>", "~/.config/xh/sessions/example.com/api.json"]
    );
    assert_eq!(
        outputs("xh -I --session-read-only api example.com"),
        ["<stdout>"]
    );
    assert_eq!(
        inputs("xh -I --session-read-only api :8080/health"),
        [
            "url::8080/health",
            "~/.config/xh/sessions/localhost_8080/api.json"
        ]
    );
    // Nothing is sent.
    assert_eq!(
        phrase("xh --offline example.com a=1"),
        "show the POST request to example.com without sending it"
    );
    assert_eq!(
        category("xh --offline example.com a=1"),
        Some(Category::Print)
    );
    assert_eq!(
        phrase("xh --curl -I example.com"),
        "print the curl command for the GET request to example.com"
    );
    assert_eq!(
        category("xh --offline --no-offline -I example.com"),
        Some(Category::Fetch)
    );
    assert_eq!(phrase("xhs -I example.com"), "fetch https://example.com");
    assert_eq!(phrase("xh --version"), "print the xh version");
    assert_eq!(phrase("xh --help"), "show the help of `xh`");
    // `-h` is `--headers`.
    assert_eq!(phrase("xh -I -h example.com"), "fetch example.com");
    unknown("xh");
    unknown("xh -I --bogus example.com");
    unknown("xh -I example.com bad-item");
    unknown("XH_CONFIG_DIR=cfg xh -I example.com");
    unknown("xh -I example.com *.json");
}
