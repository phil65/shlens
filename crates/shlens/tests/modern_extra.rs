//! Extra modern CLI tools: `fzf`, `typos`, `taplo`, `dprint`, `git-cliff`, `htmlq`,
//! `tldr`, `glow`, `mdcat`, and `btm`.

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

// ------------------------------------------------------------------ fzf

#[test]
fn fzf_basic_and_filter() {
    assert_eq!(
        phrase("fzf"),
        "fuzzy-find files under the current folder interactively"
    );
    assert_eq!(category("fzf"), Some(Category::Find));
    assert_eq!(inputs("fzf"), ["/home/me/proj"]);
    assert_eq!(outputs("fzf"), ["<stdout>"]);

    assert_eq!(
        phrase("ls | fzf -m --height=40% --layout=reverse"),
        "fuzzy-filter input interactively (multi-select)"
    );
    assert_eq!(
        category("ls | fzf -m --height=40% --layout=reverse"),
        Some(Category::Transform)
    );
    assert_eq!(inputs("ls | fzf -m"), ["<stdin>"]);
    assert_eq!(outputs("ls | fzf -m"), ["<stdout>"]);

    // Non-interactive `--filter` / `-f`.
    assert_eq!(
        phrase("cat items.txt | fzf -f foo"),
        "fuzzy-filter input for `foo`"
    );
    assert_eq!(
        category("cat items.txt | fzf -f foo"),
        Some(Category::Transform)
    );
    assert_eq!(
        phrase("fzf -f main --walker-root src tests"),
        "fuzzy-filter files under src and tests for `main`"
    );
    assert_eq!(
        inputs("fzf -f main --walker-root src tests"),
        ["/home/me/proj/src", "/home/me/proj/tests"]
    );
    assert_eq!(inputs("fzf --walker-root=src"), ["/home/me/proj/src"]);

    // `+` negations, `--no-…` resets, attached short values, optional numerics/strings, `--`.
    assert_eq!(
        phrase("ls | fzf +x +i +s -e -qhello -m5 --border rounded -- -1"),
        "fuzzy-filter input interactively (initial query `hello`, multi-select, exact match)"
    );
    assert_eq!(
        phrase("ls | fzf -m --no-multi"),
        "fuzzy-filter input interactively"
    );
    assert_eq!(
        phrase("ls | fzf --border -i"),
        "fuzzy-filter input interactively"
    );
    assert_eq!(
        phrase("ls | fzf --multi 3 --gap 1"),
        "fuzzy-filter input interactively (multi-select)"
    );
}

#[test]
fn fzf_history_read_and_written() {
    assert_eq!(
        inputs("ls | fzf --history=.fzf_hist"),
        ["<stdin>", "/home/me/proj/.fzf_hist"]
    );
    assert_eq!(
        outputs("ls | fzf --history=.fzf_hist"),
        ["<stdout>", "/home/me/proj/.fzf_hist"]
    );
    // `--no-history` clears an earlier `--history`.
    assert_eq!(
        inputs("ls | fzf --history=.fzf_hist --no-history"),
        ["<stdin>"]
    );
    assert_eq!(
        outputs("ls | fzf --history=.fzf_hist --no-history"),
        ["<stdout>"]
    );
}

#[test]
fn fzf_code_execution_safety() {
    // `--preview` runs shell code.
    assert_eq!(
        category("ls | fzf --preview 'bat {}'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        phrase("ls | fzf --preview 'bat {}'"),
        "fuzzy-filter input interactively, previewing with `bat {}`"
    );
    // `--no-preview` turns off an earlier `--preview`.
    assert_eq!(
        category("ls | fzf --preview 'bat {}' --no-preview"),
        Some(Category::Transform)
    );
    // `--info-command` runs shell code.
    assert_eq!(
        category("ls | fzf --info-command 'echo hi'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("ls | fzf --info-command 'echo hi' --no-info-command"),
        Some(Category::Transform)
    );

    // `--bind` with pure UI actions stays non-RunCode.
    assert_eq!(
        category("ls | fzf --bind 'ctrl-a:select-all,ctrl-d:deselect-all,ctrl-/:toggle-preview'"),
        Some(Category::Transform)
    );
    assert_eq!(
        category("ls | fzf --bind 'ctrl-u:change-prompt(Files> )+clear-query'"),
        Some(Category::Transform)
    );

    // `--bind` with command-running actions MUST be `Category::RunCode`.
    for cmd in [
        "ls | fzf --bind 'enter:execute(vim {})'",
        "ls | fzf --bind 'ctrl-y:execute-silent(pbcopy <<< {})'",
        "ls | fzf --bind 'enter:become(vim {})'",
        "ls | fzf --bind 'change:reload(rg --files)'",
        "ls | fzf --bind 'change:reload:rg --column {q}'",
        "ls | fzf --bind 'ctrl-r:reload-sync(find .)'",
        "ls | fzf --bind 'focus:transform-header(echo {})'",
        "ls | fzf --bind 'focus:transform(echo accept)'",
        "ls | fzf --bind 'focus:bg-transform-preview-label(echo {})'",
        "ls | fzf --bind 'ctrl-p:preview(cat {})'",
        "ls | fzf --bind 'ctrl-p:change-preview(head {})'",
        "ls | fzf --bind \"$BIND\"",
    ] {
        assert_eq!(category(cmd), Some(Category::RunCode), "{cmd}");
    }

    // Unrecognized or malformed `--bind` action stays unknown.
    unknown("ls | fzf --bind 'enter:mystery-action(foo)'");
    unknown("ls | fzf --bind 'enter:execute(unclosed'");
    unknown("ls | fzf --bind 'not-a-binding'");
}

#[test]
fn fzf_help_version_shell_integration_and_rejects() {
    assert_eq!(phrase("fzf --help"), "show the help of `fzf`");
    assert_eq!(phrase("fzf -h"), "show the help of `fzf`");
    assert_eq!(phrase("fzf --version"), "print the fzf version");
    assert_eq!(phrase("fzf --man"), "show the man page of `fzf`");
    assert_eq!(
        phrase("fzf --bash"),
        "print the bash integration script of `fzf`"
    );
    assert_eq!(
        phrase("fzf --zsh"),
        "print the zsh integration script of `fzf`"
    );
    assert_eq!(
        phrase("fzf --fish"),
        "print the fish integration script of `fzf`"
    );
    // Last exiting mode wins.
    assert_eq!(phrase("fzf --bash --version"), "print the fzf version");

    // Env vars that inject options/commands/shell leave it unknown.
    unknown("FZF_DEFAULT_OPTS='--preview cat' fzf");
    unknown("FZF_DEFAULT_OPTS_FILE=opts fzf");
    unknown("FZF_DEFAULT_COMMAND='fd' fzf");
    unknown("SHELL=/bin/sh fzf");

    // `--listen` / `--listen-unsafe` leave it unknown unless negated.
    unknown("fzf --listen 6266");
    unknown("fzf --listen-unsafe");
    assert_eq!(category("fzf --listen --no-listen"), Some(Category::Find));

    // Invalid syntax / unknown options / clusters / positional args / xargs.
    unknown("fzf -ei");
    unknown("fzf -- foo");
    unknown("fzf foo");
    unknown("fzf --exact=1");
    unknown("fzf --multi=foo");
    unknown("fzf -m=5");
    unknown("fzf --bogus");
    unknown("fzf --version --bogus");
    unknown("echo a | xargs fzf");
    unknown("echo a | xargs -I {} fzf -q {}");
    // Walker root is a path slot, so xargs -I {} is allowed there.
    assert_eq!(
        category("xargs -a dirs.txt -I {} fzf --walker-root {}"),
        Some(Category::Find)
    );
}

// ------------------------------------------------------------------ typos

#[test]
fn typos_check_edit_and_config() {
    assert_eq!(phrase("typos"), "check the current folder for typos");
    assert_eq!(category("typos"), Some(Category::Other));
    assert_eq!(inputs("typos"), ["/home/me/proj"]);
    assert_eq!(outputs("typos"), ["<stdout>"]);

    assert_eq!(
        phrase("typos src/ README.md"),
        "check src/ and README.md for typos"
    );
    assert_eq!(
        inputs("typos -c _typos.toml src/"),
        ["/home/me/proj/_typos.toml", "/home/me/proj/src/"]
    );

    // `-w` / `--write-changes` edits files in place.
    assert_eq!(phrase("typos -w"), "fix typos in the current folder");
    assert_eq!(category("typos -w"), Some(Category::Edit));
    assert_eq!(outputs("typos -w"), ["/home/me/proj"]);

    assert_eq!(
        phrase("typos --write-changes src/main.rs"),
        "fix typos in src/main.rs"
    );
    assert_eq!(
        category("typos --write-changes src/main.rs"),
        Some(Category::Edit)
    );
    assert_eq!(
        inputs("typos -c _typos.toml -w src/main.rs"),
        ["/home/me/proj/_typos.toml", "/home/me/proj/src/main.rs"]
    );
    assert_eq!(
        outputs("typos -c _typos.toml -w src/main.rs"),
        ["/home/me/proj/src/main.rs"]
    );

    // Stdin (`-`): check vs `-w` transform.
    assert_eq!(phrase("echo teh | typos -"), "check the input for typos");
    assert_eq!(category("echo teh | typos -"), Some(Category::Other));
    assert_eq!(inputs("echo teh | typos -"), ["<stdin>"]);
    assert_eq!(phrase("echo teh | typos -w -"), "fix typos in the input");
    assert_eq!(category("echo teh | typos -w -"), Some(Category::Transform));
    assert_eq!(outputs("echo teh | typos -w -"), ["<stdout>"]);

    // `--dump-config`: file vs stdout (`-`).
    assert_eq!(
        phrase("typos --dump-config out.toml"),
        "write the resolved `typos` config to out.toml"
    );
    assert_eq!(
        category("typos --dump-config out.toml"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("typos --dump-config out.toml"),
        ["/home/me/proj/out.toml"]
    );
    assert_eq!(
        phrase("typos --dump-config -"),
        "print the resolved `typos` config"
    );
    assert_eq!(category("typos --dump-config -"), Some(Category::Print));
    assert_eq!(outputs("typos --dump-config -"), ["<stdout>"]);

    // `--diff`, `--files`, `--type-list`, `--file-list`, `--help`, `--version`.
    assert_eq!(category("typos --diff src/"), Some(Category::Other));
    assert_eq!(category("typos --files src/"), Some(Category::Find));
    assert_eq!(category("typos --type-list"), Some(Category::Print));
    assert_eq!(
        inputs("typos --file-list paths.txt"),
        ["/home/me/proj/paths.txt"]
    );
    assert_eq!(
        category("typos -w --file-list paths.txt"),
        Some(Category::Edit)
    );
    assert_eq!(
        outputs("typos -w --file-list paths.txt"),
        Vec::<String>::new()
    );
    assert_eq!(phrase("typos --help"), "show the help of `typos`");
    assert_eq!(phrase("typos -V"), "print the typos version");

    // xargs appends files.
    assert_eq!(category("fd -e rs | xargs typos -w"), Some(Category::Edit));
    assert_eq!(outputs("fd -e rs | xargs typos -w"), ["<stdin>"]);

    // Rejections: mutually exclusive modes, conflicts, bad values, unknown flags, placeholders.
    unknown("typos --diff -w");
    unknown("typos --file-list paths.txt src/");
    unknown("typos --format bogus");
    unknown("typos --bogus");
    unknown("echo x | xargs -I {} typos --locale {} src/");
    unknown("fd | xargs typos --file-list paths.txt");
}

// ------------------------------------------------------------------ taplo

#[test]
fn taplo_fmt_lint_get_and_config() {
    // `fmt` edits in place.
    assert_eq!(phrase("taplo fmt"), "format TOML in the current folder");
    assert_eq!(category("taplo fmt"), Some(Category::Edit));
    assert_eq!(inputs("taplo fmt"), ["/home/me/proj"]);
    assert_eq!(outputs("taplo fmt"), ["/home/me/proj"]);

    assert_eq!(
        phrase("taplo format -c .taplo.toml Cargo.toml"),
        "format TOML in Cargo.toml"
    );
    assert_eq!(
        inputs("taplo fmt -c .taplo.toml Cargo.toml"),
        ["/home/me/proj/.taplo.toml", "/home/me/proj/Cargo.toml"]
    );
    assert_eq!(
        outputs("taplo fmt -c .taplo.toml Cargo.toml"),
        ["/home/me/proj/Cargo.toml"]
    );

    // `fmt --check` does not edit.
    assert_eq!(
        phrase("taplo fmt --check Cargo.toml"),
        "check TOML formatting in Cargo.toml"
    );
    assert_eq!(
        category("taplo fmt --check Cargo.toml"),
        Some(Category::Other)
    );
    assert_eq!(outputs("taplo fmt --check Cargo.toml"), ["<stdout>"]);

    // `fmt -` transforms stdin.
    assert_eq!(
        phrase("cat Cargo.toml | taplo fmt -"),
        "format TOML from the input"
    );
    assert_eq!(
        category("cat Cargo.toml | taplo fmt -"),
        Some(Category::Transform)
    );
    assert_eq!(inputs("cat Cargo.toml | taplo fmt -"), ["<stdin>"]);
    assert_eq!(outputs("cat Cargo.toml | taplo fmt -"), ["<stdout>"]);
    assert_eq!(
        category("cat Cargo.toml | taplo fmt --check -"),
        Some(Category::Other)
    );

    // `lint` / `check` / `validate`.
    assert_eq!(phrase("taplo check Cargo.toml"), "lint TOML in Cargo.toml");
    assert_eq!(category("taplo check Cargo.toml"), Some(Category::Other));
    assert_eq!(
        inputs("taplo lint -c taplo.toml Cargo.toml"),
        ["/home/me/proj/taplo.toml", "/home/me/proj/Cargo.toml"]
    );
    assert_eq!(
        inputs("taplo validate --schema https://example.com/s.json Cargo.toml"),
        ["url:https://example.com/s.json", "/home/me/proj/Cargo.toml"]
    );

    // `get` queries TOML.
    assert_eq!(
        phrase("taplo get -f Cargo.toml package.version"),
        "query TOML in Cargo.toml: `package.version`"
    );
    assert_eq!(
        category("taplo get -f Cargo.toml package.version"),
        Some(Category::Query)
    );
    assert_eq!(
        inputs("taplo get -f Cargo.toml package.version"),
        ["/home/me/proj/Cargo.toml"]
    );
    match step("taplo get -f Cargo.toml -o json package.version")
        .op
        .unwrap()
        .details
    {
        Some(Details::Query {
            language,
            expression,
        }) => assert_eq!(
            (language.as_str(), expression.as_str()),
            ("toml", "package.version")
        ),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        phrase("cat Cargo.toml | taplo get package.name"),
        "query TOML: `package.name`"
    );
    assert_eq!(
        inputs("cat Cargo.toml | taplo get package.name"),
        ["<stdin>"]
    );

    // `config`, `completions`, `lsp`, `--help`, `--version`.
    assert_eq!(category("taplo config default"), Some(Category::Print));
    assert_eq!(category("taplo cfg schema"), Some(Category::Print));
    assert_eq!(category("taplo completions bash"), Some(Category::Print));
    assert_eq!(category("taplo lsp stdio"), Some(Category::Other));
    assert_eq!(phrase("taplo --help"), "show the help of `taplo`");
    assert_eq!(phrase("taplo -V"), "print the taplo version");
    assert_eq!(phrase("taplo fmt --help"), "show the help of `taplo fmt`");

    // xargs & rejections.
    assert_eq!(
        category("fd -e toml | xargs taplo fmt"),
        Some(Category::Edit)
    );
    unknown("TAPLO_CONFIG=x.toml taplo fmt");
    unknown("taplo --bogus fmt");
    unknown("taplo fmt --bogus");
    unknown("taplo get -o bogus package.name");
    unknown("taplo get a b");
    unknown("echo x | xargs taplo get");
    unknown("echo x | xargs -I {} taplo get -f Cargo.toml {}");
}

// ------------------------------------------------------------------ dprint

#[test]
fn dprint_subcommands() {
    // `fmt` edits in place.
    assert_eq!(
        phrase("dprint fmt"),
        "format the current folder with `dprint`"
    );
    assert_eq!(category("dprint fmt"), Some(Category::Edit));
    assert_eq!(inputs("dprint fmt"), ["/home/me/proj"]);
    assert_eq!(outputs("dprint fmt"), ["/home/me/proj"]);

    assert_eq!(
        inputs("dprint -c custom.json fmt src/"),
        ["/home/me/proj/custom.json", "/home/me/proj/src/"]
    );
    assert_eq!(
        outputs("dprint fmt -c custom.json src/"),
        ["/home/me/proj/src/"]
    );
    assert_eq!(
        outputs("dprint fmt --lines src/main.ts:10-20"),
        ["/home/me/proj/src/main.ts"]
    );

    // `fmt --stdin` transforms stdin.
    assert_eq!(
        phrase("cat a.ts | dprint fmt --stdin ts"),
        "format input as `ts` with `dprint`"
    );
    assert_eq!(
        category("cat a.ts | dprint fmt --stdin ts"),
        Some(Category::Transform)
    );
    assert_eq!(inputs("cat a.ts | dprint fmt --stdin ts"), ["<stdin>"]);
    assert_eq!(outputs("cat a.ts | dprint fmt --stdin ts"), ["<stdout>"]);

    // `check`.
    assert_eq!(
        phrase("dprint check src/"),
        "check formatting of src/ with `dprint`"
    );
    assert_eq!(category("dprint check src/"), Some(Category::Other));
    assert_eq!(outputs("dprint check src/"), ["<stdout>"]);

    // `init` writes `dprint.json`.
    assert_eq!(
        phrase("dprint init"),
        "initialize `dprint` config in dprint.json"
    );
    assert_eq!(category("dprint init"), Some(Category::Write));
    assert_eq!(outputs("dprint init"), ["/home/me/proj/dprint.json"]);
    assert_eq!(
        outputs("dprint config init -c my.json"),
        ["/home/me/proj/my.json"]
    );

    // `output-file-paths` and `output-resolved-config`.
    assert_eq!(category("dprint output-file-paths"), Some(Category::Print));
    assert_eq!(category("dprint file-paths src/"), Some(Category::Print));
    assert_eq!(
        inputs("dprint output-resolved-config -c dprint.json --file src/a.ts"),
        ["/home/me/proj/dprint.json", "/home/me/proj/src/a.ts"]
    );
    assert_eq!(
        category("dprint output-resolved-config"),
        Some(Category::Print)
    );

    // `config` subcommands.
    assert_eq!(
        category("dprint config add typescript"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("dprint config add typescript"),
        ["/home/me/proj/dprint.json"]
    );
    assert_eq!(category("dprint config update"), Some(Category::Edit));
    assert_eq!(
        category("dprint config update --dry-run"),
        Some(Category::Fetch)
    );
    assert_eq!(category("dprint config edit"), Some(Category::Edit));
    assert_eq!(category("dprint clear-cache"), Some(Category::Delete));

    // Help & version.
    assert_eq!(phrase("dprint"), "show the help of `dprint`");
    assert_eq!(phrase("dprint --help"), "show the help of `dprint`");
    assert_eq!(phrase("dprint --version"), "print the dprint version");
    assert_eq!(phrase("dprint -v"), "print the dprint version");

    // Env vars, `--plugins` (can run process-plugin executables), conflicts, placeholders.
    unknown("DPRINT_CONFIG_DIR=/tmp dprint fmt");
    unknown("DPRINT_CONFIG_DISCOVERY=false dprint check");
    unknown("DPRINT_EDITOR=vim dprint config edit");
    unknown("dprint fmt --plugins ./my-plugin");
    unknown("dprint fmt --staged --dirty");
    unknown("dprint fmt --bogus");
    unknown("echo x | xargs -I {} dprint fmt --stdin {}");
    assert_eq!(
        category("fd -e ts | xargs dprint fmt"),
        Some(Category::Edit)
    );
}

// ------------------------------------------------------------------ git-cliff

#[test]
fn git_cliff_print_write_prepend_and_init() {
    // Default prints to stdout.
    assert_eq!(phrase("git-cliff"), "generate a changelog");
    assert_eq!(category("git-cliff"), Some(Category::Print));
    assert_eq!(outputs("git-cliff"), ["<stdout>"]);

    assert_eq!(
        phrase("git-cliff -u --tag v1.2.0"),
        "generate a changelog for unreleased commits (tagged `v1.2.0`)"
    );
    assert_eq!(
        phrase("git-cliff v1.0.0..v2.0.0"),
        "generate a changelog for `v1.0.0..v2.0.0`"
    );

    // `-o` / `--output` writes file (default `CHANGELOG.md`).
    assert_eq!(
        phrase("git-cliff -o CHANGELOG.md"),
        "generate a changelog and write it to CHANGELOG.md"
    );
    assert_eq!(category("git-cliff -o CHANGELOG.md"), Some(Category::Write));
    assert_eq!(
        outputs("git-cliff -o CHANGELOG.md"),
        ["/home/me/proj/CHANGELOG.md"]
    );
    assert_eq!(category("git-cliff -o"), Some(Category::Write));
    assert_eq!(outputs("git-cliff -o"), ["/home/me/proj/CHANGELOG.md"]);
    // `-o -` writes to stdout.
    assert_eq!(category("git-cliff -o -"), Some(Category::Print));
    assert_eq!(outputs("git-cliff -o -"), ["<stdout>"]);

    // `-p` / `--prepend` edits file in place (both input and output).
    assert_eq!(
        phrase("git-cliff -u -p CHANGELOG.md"),
        "prepend changelog entries for unreleased commits to CHANGELOG.md"
    );
    assert_eq!(
        category("git-cliff -u -p CHANGELOG.md"),
        Some(Category::Edit)
    );
    assert_eq!(
        inputs("git-cliff -u -p CHANGELOG.md"),
        ["/home/me/proj/CHANGELOG.md"]
    );
    assert_eq!(
        outputs("git-cliff -u -p CHANGELOG.md"),
        ["/home/me/proj/CHANGELOG.md"]
    );
    assert_eq!(category("git-cliff --prepend"), Some(Category::Edit));
    assert_eq!(
        outputs("git-cliff --prepend"),
        ["/home/me/proj/CHANGELOG.md"]
    );

    // `-c` / `--config` is read.
    assert_eq!(
        inputs("git-cliff -c cliff.toml -o NOTES.md"),
        ["/home/me/proj/cliff.toml"]
    );
    assert_eq!(
        outputs("git-cliff -c cliff.toml -o NOTES.md"),
        ["/home/me/proj/NOTES.md"]
    );

    // `--init` writes `cliff.toml`.
    assert_eq!(
        phrase("git-cliff --init"),
        "write a default `git-cliff` config to cliff.toml"
    );
    assert_eq!(category("git-cliff --init"), Some(Category::Write));
    assert_eq!(outputs("git-cliff --init"), ["/home/me/proj/cliff.toml"]);
    assert_eq!(
        phrase("git-cliff --init detailed"),
        "write the `detailed` `git-cliff` config to cliff.toml"
    );

    // `--bumped-version`, `--list-templates`, `--help`, `--version`.
    assert_eq!(
        category("git-cliff --bumped-version"),
        Some(Category::Print)
    );
    assert_eq!(
        category("git-cliff --list-templates"),
        Some(Category::Print)
    );
    assert_eq!(phrase("git-cliff --help"), "show the help of `git-cliff`");
    assert_eq!(phrase("git-cliff -V"), "print the git-cliff version");

    // Env vars and rejections.
    unknown("GIT_CLIFF_OUTPUT=CHANGELOG.md git-cliff");
    unknown("GIT_CLIFF_PREPEND=CHANGELOG.md git-cliff");
    unknown("GIT_CLIFF_CONFIG=x.toml git-cliff");
    unknown("git-cliff --bump bogus");
    unknown("git-cliff --bogus");
    unknown("git-cliff a b");
    unknown("echo v1..v2 | xargs git-cliff");
    unknown("echo v1..v2 | xargs -I {} git-cliff {}");
}

// ------------------------------------------------------------------ htmlq

#[test]
fn htmlq_query_and_output() {
    assert_eq!(
        phrase("curl -s https://example.com | htmlq 'a.link'"),
        "query HTML: `a.link`"
    );
    assert_eq!(
        category("curl -s https://example.com | htmlq 'a.link'"),
        Some(Category::Query)
    );
    assert_eq!(
        inputs("curl -s https://example.com | htmlq 'a.link'"),
        ["<stdin>"]
    );
    assert_eq!(
        outputs("curl -s https://example.com | htmlq 'a.link'"),
        ["<stdout>"]
    );

    assert_eq!(
        phrase("htmlq -f page.html -t 'article h1'"),
        "query HTML in page.html: `article h1` (text only)"
    );
    assert_eq!(
        inputs("htmlq -f page.html -t 'article h1'"),
        ["/home/me/proj/page.html"]
    );
    assert_eq!(
        phrase("htmlq -f page.html -a href a -o links.txt"),
        "query HTML in page.html: `a` (attribute `href`), write to links.txt"
    );
    assert_eq!(
        category("htmlq -f page.html -a href a -o links.txt"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("htmlq -f page.html -a href a -o links.txt"),
        ["/home/me/proj/links.txt"]
    );
    match step("htmlq -f page.html 'div > p'").op.unwrap().details {
        Some(Details::Query {
            language,
            expression,
        }) => assert_eq!((language.as_str(), expression.as_str()), ("css", "div > p")),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        phrase("htmlq -p -f page.html"),
        "pretty-print HTML from page.html"
    );
    assert_eq!(phrase("htmlq --help"), "show the help of `htmlq`");
    assert_eq!(phrase("htmlq -V"), "print the htmlq version");

    unknown("htmlq --bogus 'a'");
    unknown("echo a | xargs htmlq");
    unknown("echo a | xargs -I {} htmlq {}");
    assert_eq!(
        category("echo a.html | xargs -I {} htmlq -f {} 'h1'"),
        Some(Category::Query)
    );
}

// ------------------------------------------------------------------ tldr

#[test]
fn tldr_tealdeer_and_tlrc() {
    assert_eq!(phrase("tldr tar"), "show the tldr page for `tar`");
    assert_eq!(category("tldr tar"), Some(Category::Read));
    assert_eq!(outputs("tldr tar"), ["<stdout>"]);

    assert_eq!(phrase("tldr git log"), "show the tldr page for `git log`");
    assert_eq!(category("tldr -u"), Some(Category::Fetch));
    assert_eq!(category("tldr --update"), Some(Category::Fetch));
    assert_eq!(category("tldr --list"), Some(Category::Print));
    assert_eq!(category("tldr -a"), Some(Category::Print));
    assert_eq!(category("tldr --search archive"), Some(Category::Search));
    assert_eq!(category("tldr --clear-cache"), Some(Category::Delete));
    assert_eq!(category("tldr --clean-cache"), Some(Category::Delete));
    assert_eq!(category("tldr --seed-config"), Some(Category::Write));
    assert_eq!(category("tldr --gen-config"), Some(Category::Print));
    assert_eq!(inputs("tldr -f custom.md"), ["/home/me/proj/custom.md"]);
    assert_eq!(category("tldr --render custom.md"), Some(Category::Read));
    assert_eq!(phrase("tldr --help"), "show the help of `tldr`");
    assert_eq!(phrase("tldr -v"), "print the tldr version");

    // Ambiguous flags between tealdeer and tlrc stay unknown.
    unknown("tldr -c");
    unknown("tldr -r tar");
    unknown("tldr --config-path");
    unknown("tldr");
    unknown("tldr --bogus tar");
    unknown("PAGER=less tldr --pager tar");
    unknown("TEALDEER_CONFIG_DIR=/tmp tldr tar");
    unknown("TLRC_CONFIG=/tmp/c.toml tldr tar");
    unknown("echo tar | xargs tldr");
    unknown("echo tar | xargs -I {} tldr {}");
}

// ------------------------------------------------------------------ glow & mdcat

#[test]
fn glow_local_stdin_remote_and_subcommands() {
    assert_eq!(phrase("glow README.md"), "render markdown from README.md");
    assert_eq!(category("glow README.md"), Some(Category::Read));
    assert_eq!(inputs("glow README.md"), ["/home/me/proj/README.md"]);
    assert_eq!(outputs("glow README.md"), ["<stdout>"]);

    assert_eq!(
        phrase("cat README.md | glow"),
        "render markdown from the input"
    );
    assert_eq!(inputs("cat README.md | glow"), ["<stdin>"]);
    assert_eq!(inputs("glow -"), ["<stdin>"]);

    assert_eq!(
        phrase("glow"),
        "browse markdown files in the current folder"
    );
    assert_eq!(inputs("glow"), ["/home/me/proj"]);

    // Remote URLs / github.com fetch over the network!
    assert_eq!(
        category("glow https://example.com/README.md"),
        Some(Category::Fetch)
    );
    assert_eq!(
        inputs("glow https://example.com/README.md"),
        ["url:https://example.com/README.md"]
    );
    assert_eq!(
        category("glow github.com/charmbracelet/glow"),
        Some(Category::Fetch)
    );

    // Custom JSON style path and `--config` are read.
    assert_eq!(
        inputs("glow --config glow.yml -s theme.json README.md"),
        [
            "/home/me/proj/glow.yml",
            "/home/me/proj/theme.json",
            "/home/me/proj/README.md"
        ]
    );
    // Built-in style is not treated as a file.
    assert_eq!(
        inputs("glow -s dark README.md"),
        ["/home/me/proj/README.md"]
    );

    assert_eq!(category("glow config"), Some(Category::Edit));
    assert_eq!(category("glow man"), Some(Category::Print));
    assert_eq!(category("glow completion zsh"), Some(Category::Print));
    assert_eq!(phrase("glow --help"), "show the help of `glow`");
    assert_eq!(phrase("glow -v"), "print the glow version");

    unknown("glow -p -t README.md");
    unknown("glow a.md b.md");
    unknown("glow --bogus README.md");
    unknown("PAGER=more glow -p README.md");
    unknown("GLOW_CONFIG_HOME=/tmp glow README.md");
    unknown("EDITOR=vim glow config");
    unknown("echo README.md | xargs glow");
}

#[test]
fn mdcat_files_stdin_and_options() {
    assert_eq!(
        phrase("mdcat README.md docs/guide.md"),
        "render markdown from README.md and docs/guide.md"
    );
    assert_eq!(category("mdcat README.md"), Some(Category::Read));
    assert_eq!(
        inputs("mdcat README.md docs/guide.md"),
        ["/home/me/proj/README.md", "/home/me/proj/docs/guide.md"]
    );
    assert_eq!(outputs("mdcat README.md"), ["<stdout>"]);

    assert_eq!(
        phrase("cat README.md | mdcat --local --columns 100"),
        "render markdown from the input"
    );
    assert_eq!(inputs("cat README.md | mdcat"), ["<stdin>"]);
    assert_eq!(inputs("mdcat -"), ["<stdin>"]);
    assert_eq!(category("mdcat --detect-terminal"), Some(Category::Print));
    assert_eq!(category("mdcat --completions bash"), Some(Category::Print));
    assert_eq!(phrase("mdcat --help"), "show the help of `mdcat`");
    assert_eq!(phrase("mdcat -V"), "print the mdcat version");

    // xargs appends files.
    assert_eq!(category("fd -e md | xargs mdcat"), Some(Category::Read));
    assert_eq!(inputs("fd -e md | xargs mdcat"), ["<stdin>"]);

    // Rejections.
    unknown("mdcat --ansi --no-colour README.md");
    unknown("PAGER=less mdcat -p README.md");
    // `-p -P` turns paging back off, so PAGER is unused.
    assert_eq!(
        category("PAGER=less mdcat -p -P README.md"),
        Some(Category::Read)
    );
    unknown("mdcat --bogus README.md");
    unknown("echo 80 | xargs -I {} mdcat --columns {} README.md");
}

// ------------------------------------------------------------------ btm

#[test]
fn btm_system_monitor() {
    assert_eq!(phrase("btm"), "monitor system resources with `btm`");
    assert_eq!(category("btm"), Some(Category::Read));
    assert_eq!(inputs("btm"), Vec::<String>::new());
    assert_eq!(outputs("btm"), ["<stdout>"]);

    assert_eq!(
        phrase("btm -b -T --read-only -r 500ms"),
        "monitor system resources with `btm` (basic mode, process tree, read-only, refresh every 500ms)"
    );
    assert_eq!(
        inputs("btm -C bottom.toml --theme gruvbox --default_widget_type cpu"),
        ["/home/me/proj/bottom.toml"]
    );
    assert_eq!(phrase("btm --help"), "show the help of `btm`");
    assert_eq!(phrase("btm -V"), "print the btm version");

    // Rejections: positional args, mutually exclusive temperature flags, unknown options, xargs.
    unknown("btm foo");
    unknown("btm -c -f");
    unknown("btm --bogus");
    unknown("echo x | xargs btm");
    unknown("echo 500ms | xargs -I {} btm -r {}");
}
