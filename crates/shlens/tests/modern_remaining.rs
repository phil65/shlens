//! Remaining modern CLI tools: `sk` (skim), `jless`, `xsv`, `qsv`, `nu` (Nushell), and `fnm`.

use shlens::{Category, Details, Node, Step, Target};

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

// ------------------------------------------------------------------ sk (skim)

#[test]
fn sk_basic_and_filter() {
    assert_eq!(
        phrase("sk"),
        "fuzzy-find files under the current folder interactively"
    );
    assert_eq!(category("sk"), Some(Category::Find));
    assert_eq!(inputs("sk"), ["/home/me/proj"]);
    assert_eq!(outputs("sk"), ["<stdout>"]);

    assert_eq!(
        phrase("ls | sk -m --height=40% --layout=reverse"),
        "fuzzy-filter input interactively (multi-select)"
    );
    assert_eq!(
        category("ls | sk -m --height=40% --layout=reverse"),
        Some(Category::Transform)
    );
    assert_eq!(inputs("ls | sk -m"), ["<stdin>"]);
    assert_eq!(outputs("ls | sk -m"), ["<stdout>"]);

    assert_eq!(
        phrase("cat items.txt | sk -f foo"),
        "fuzzy-filter input for `foo`"
    );
    assert_eq!(
        category("cat items.txt | sk -f foo"),
        Some(Category::Transform)
    );

    assert_eq!(
        phrase("sk -f main"),
        "fuzzy-filter files under the current folder for `main`"
    );
    assert_eq!(inputs("sk -f main"), ["/home/me/proj"]);

    assert_eq!(
        phrase("ls | sk -e -q hello -m --no-multi"),
        "fuzzy-filter input interactively (initial query `hello`, exact match)"
    );

    assert_eq!(category("sk --help"), Some(Category::Print));
    assert_eq!(category("sk -V"), Some(Category::Print));
    assert_eq!(phrase("sk --man"), "show the man page of `sk`");
    assert_eq!(
        phrase("sk --shell zsh"),
        "print the zsh completion script of `sk`"
    );
    assert_eq!(
        phrase("sk --shell zsh --shell-bindings"),
        "print the zsh completion and key-binding script of `sk`"
    );
}

#[test]
fn sk_files_and_code_execution() {
    assert_eq!(
        inputs("ls | sk --history=.sk_hist --cmd-history=.sk_cmd --pre-select-file=sel.txt"),
        [
            "<stdin>",
            "/home/me/proj/.sk_hist",
            "/home/me/proj/.sk_cmd",
            "/home/me/proj/sel.txt"
        ]
    );
    assert_eq!(
        outputs("ls | sk --history=.sk_hist --cmd-history=.sk_cmd --log-file=sk.log"),
        [
            "<stdout>",
            "/home/me/proj/.sk_hist",
            "/home/me/proj/.sk_cmd",
            "/home/me/proj/sk.log"
        ]
    );

    // `--preview` runs shell code.
    assert_eq!(
        category("ls | sk --preview 'bat {}'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        phrase("ls | sk --preview 'bat {}'"),
        "fuzzy-filter input interactively, previewing with `bat {}`"
    );

    // `-c` / `--cmd` and `-i` / `--interactive` run shell code.
    assert_eq!(
        category("sk -i -c 'rg --color=always \"{}\"'"),
        Some(Category::RunCode)
    );
    assert!(
        phrase("sk -i -c 'rg --color=always \"{}\"'")
            .contains("running `rg --color=always \"{}\"` for items")
    );
    assert_eq!(category("sk -i"), Some(Category::RunCode));
    assert_eq!(category("sk -c 'fd --type f'"), Some(Category::RunCode));

    // `--bind`: safe UI actions vs command-running actions.
    assert_eq!(
        category("ls | sk --bind 'ctrl-a:select-all,tab:toggle+down'"),
        Some(Category::Transform)
    );
    assert_eq!(
        category("ls | sk --bind 'ctrl-o:execute(vim {})'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("ls | sk --bind 'ctrl-r:reload(fd .)'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("ls | sk --bind 'ctrl-p:set-preview-cmd(cat {})'"),
        Some(Category::RunCode)
    );
}

#[test]
fn sk_refusals() {
    unknown("sk --unknown-flag");
    unknown("sk positional.txt");
    unknown("sk --listen");
    unknown("sk --listen=my-sock");
    unknown("sk --remote=my-sock");
    unknown("sk --info-command 'echo hi'");
    unknown("sk --with-shell 'bash -c'");
    unknown("sk --no-strip-ansi");
    unknown("sk --shell-bindings");
    unknown("ls | sk --bind 'ctrl-x:nonexistent-action'");
    unknown("ls | sk --bind 'malformed'");
    unknown("SKIM_DEFAULT_OPTIONS='--preview cat' sk");
    unknown("SKIM_OPTIONS_FILE=opts.txt sk");
    unknown("SKIM_DEFAULT_COMMAND='fd' sk");
    unknown("SKIM_LOG_FILE=out.log sk");
    unknown("SHELL=/bin/zsh sk");
    unknown("ls | xargs sk");
}

// ------------------------------------------------------------------ jless

#[test]
fn jless_basic_and_strict() {
    assert_eq!(phrase("jless data.json"), "view JSON in data.json");
    assert_eq!(category("jless data.json"), Some(Category::Read));
    assert_eq!(inputs("jless data.json"), ["/home/me/proj/data.json"]);
    assert_eq!(outputs("jless data.json"), ["<stdout>"]);

    assert_eq!(phrase("jless config.yaml"), "view YAML in config.yaml");
    assert_eq!(phrase("jless --yaml data.txt"), "view YAML in data.txt");
    assert_eq!(phrase("jless --json config.yml"), "view JSON in config.yml");

    assert_eq!(
        phrase("cat data.json | jless -m line -N -r --scrolloff 5"),
        "view JSON from the input"
    );
    assert_eq!(inputs("cat data.json | jless"), ["<stdin>"]);
    assert_eq!(inputs("jless -"), ["<stdin>"]);
    assert_eq!(phrase("jless < data.json"), "view JSON from data.json");
    assert_eq!(inputs("jless < data.json"), ["/home/me/proj/data.json"]);

    assert_eq!(category("jless --help"), Some(Category::Print));
    assert_eq!(category("jless -V"), Some(Category::Print));

    // Strict refusals.
    unknown("jless --json --yaml data.json");
    unknown("jless --mode bogus data.json");
    unknown("jless --scrolloff nope data.json");
    unknown("jless a.json b.json");
    unknown("jless --unknown data.json");
    unknown("ls | xargs jless");
}

// ------------------------------------------------------------------ xsv

#[test]
fn xsv_commands_and_targets() {
    assert_eq!(
        phrase("xsv headers users.csv"),
        "show the column names in users.csv"
    );
    assert_eq!(category("xsv headers users.csv"), Some(Category::Query));
    assert_eq!(inputs("xsv headers users.csv"), ["/home/me/proj/users.csv"]);
    assert_eq!(outputs("xsv headers users.csv"), ["<stdout>"]);

    assert_eq!(
        phrase("xsv select name,email users.csv"),
        "select columns `name,email` from users.csv"
    );
    assert_eq!(
        phrase("xsv sort -s age -N -R users.csv -o sorted.csv"),
        "sort rows of users.csv by `age`, save to sorted.csv"
    );
    assert_eq!(
        category("xsv sort -s age -N -R users.csv -o sorted.csv"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("xsv sort -s age users.csv -o sorted.csv"),
        ["/home/me/proj/sorted.csv"]
    );

    assert_eq!(
        phrase("xsv search -i -s city '^ber' users.csv"),
        "search for `^ber` in `city` in users.csv"
    );
    assert_eq!(
        phrase("xsv search -v '^test' users.csv"),
        "keep rows not matching `^test` in users.csv"
    );
    assert_eq!(
        phrase("xsv join --left id a.csv user_id b.csv"),
        "left-join a.csv and b.csv on `id` = `user_id`"
    );
    assert_eq!(
        inputs("xsv join id a.csv id b.csv"),
        ["/home/me/proj/a.csv", "/home/me/proj/b.csv"]
    );

    // `index`, `partition`, `split` write files.
    assert_eq!(
        phrase("xsv index users.csv"),
        "create a CSV index for users.csv"
    );
    assert_eq!(category("xsv index users.csv"), Some(Category::Write));
    assert_eq!(
        outputs("xsv index users.csv"),
        ["/home/me/proj/users.csv.idx"]
    );
    assert_eq!(
        outputs("xsv index -o custom.idx users.csv"),
        ["/home/me/proj/custom.idx"]
    );

    assert_eq!(
        phrase("xsv partition country chunks users.csv"),
        "partition users.csv by `country` into chunks"
    );
    assert_eq!(
        category("xsv partition country chunks users.csv"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("xsv partition country chunks users.csv"),
        ["/home/me/proj/chunks"]
    );

    assert_eq!(
        phrase("xsv split -s 500 outdir users.csv"),
        "split users.csv into chunks in outdir"
    );
    assert_eq!(
        category("xsv split -s 500 outdir users.csv"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("xsv split -s 500 outdir users.csv"),
        ["/home/me/proj/outdir"]
    );

    assert_eq!(
        phrase("xsv cat rows a.csv b.csv"),
        "concatenate a.csv and b.csv by row"
    );
    assert_eq!(phrase("xsv count users.csv"), "count rows in users.csv");
    assert_eq!(
        phrase("xsv stats --everything users.csv"),
        "compute column statistics of users.csv"
    );
    assert_eq!(
        phrase("xsv frequency -l 5 users.csv"),
        "count values in users.csv"
    );
    assert_eq!(
        phrase("xsv table users.csv"),
        "show users.csv as an aligned table"
    );
    assert_eq!(
        phrase("xsv slice -s 10 -l 20 users.csv"),
        "take a slice of rows of users.csv"
    );
    assert_eq!(
        phrase("xsv sample 100 users.csv"),
        "sample 100 rows of users.csv"
    );
    assert_eq!(
        phrase("xsv flatten users.csv"),
        "show each row of users.csv field by field"
    );
    assert_eq!(
        phrase("xsv fmt -t '\\t' users.csv"),
        "format CSV from users.csv with delimiter `\\t`"
    );
    assert_eq!(
        phrase("xsv fixlengths users.csv"),
        "normalize row lengths in users.csv"
    );
    assert_eq!(
        phrase("xsv input --no-quoting users.csv"),
        "normalize CSV quoting in users.csv"
    );
    assert_eq!(
        phrase("xsv reverse users.csv"),
        "reverse the rows of users.csv"
    );
    assert_eq!(category("xsv --list"), Some(Category::Print));
    assert_eq!(category("xsv --version"), Some(Category::Print));
    assert_eq!(category("xsv help select"), Some(Category::Print));
    assert_eq!(category("xsv select -h"), Some(Category::Print));
    assert!(matches!(
        step("xsv count users.csv").op.unwrap().details,
        Some(Details::Query { ref language, ref expression, .. })
            if language == "xsv" && expression == "users.csv"
    ));
}

#[test]
fn xsv_refusals() {
    unknown("xsv bogus users.csv");
    unknown("xsv count --unknown users.csv");
    unknown("xsv join --keys-output k.csv id a.csv id b.csv");
    unknown("xsv index -");
    unknown("xsv select *.csv");
    unknown("ls | xargs xsv count");
}

// ------------------------------------------------------------------ qsv

#[test]
fn qsv_commands_and_targets() {
    assert_eq!(phrase("qsv count -H users.csv"), "count rows in users.csv");
    assert_eq!(category("qsv count -H users.csv"), Some(Category::Query));
    assert_eq!(
        phrase("qsv select 1-3 users.csv -o subset.csv"),
        "select columns `1-3` from users.csv, save to subset.csv"
    );
    assert_eq!(
        category("qsv select 1-3 users.csv -o subset.csv"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("qsv select 1-3 users.csv -o subset.csv"),
        ["/home/me/proj/subset.csv"]
    );

    assert_eq!(
        phrase("qsv behead users.csv"),
        "drop the header row from users.csv"
    );
    assert_eq!(
        phrase("qsv cat rowskey a.csv b.csv"),
        "concatenate a.csv and b.csv by row (matching headers)"
    );
    assert_eq!(
        phrase("qsv diff a.csv b.csv"),
        "compare CSV a.csv and b.csv"
    );
    assert_eq!(category("qsv diff a.csv b.csv"), Some(Category::Compare));
    assert_eq!(
        category("qsv diff a.csv b.csv -o diff.csv"),
        Some(Category::Write)
    );

    // `dedup -D` writes dupes output.
    assert_eq!(
        category("qsv dedup -D dupes.csv users.csv"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("qsv dedup -D dupes.csv users.csv"),
        ["/home/me/proj/dupes.csv", "<stdout>"]
    );

    // `edit -i` edits in place.
    assert_eq!(
        phrase("qsv edit -i users.csv email 2 bob@example.com"),
        "set cell (`2`, `email`) to `bob@example.com` in users.csv in place"
    );
    assert_eq!(
        category("qsv edit -i users.csv email 2 bob@example.com"),
        Some(Category::Edit)
    );
    assert_eq!(
        outputs("qsv edit -i users.csv email 2 bob@example.com"),
        ["/home/me/proj/users.csv"]
    );

    // `schema` writes `<input>.schema.json` by default unless `--stdout`.
    assert_eq!(
        phrase("qsv schema users.csv"),
        "infer a JSON Schema from users.csv, save to users.csv.schema.json"
    );
    assert_eq!(category("qsv schema users.csv"), Some(Category::Write));
    assert_eq!(
        outputs("qsv schema users.csv"),
        ["/home/me/proj/users.csv.schema.json"]
    );
    assert_eq!(
        outputs("qsv schema --polars users.csv"),
        ["/home/me/proj/users.csv.pschema.json"]
    );
    assert_eq!(
        category("qsv schema --stdout users.csv"),
        Some(Category::Query)
    );
    assert_eq!(outputs("qsv schema --stdout users.csv"), ["<stdout>"]);

    // `sniff` on local file vs URL + `--save-urlsample`.
    assert_eq!(
        phrase("qsv sniff users.csv"),
        "inspect CSV metadata of users.csv"
    );
    assert_eq!(category("qsv sniff users.csv"), Some(Category::Query));
    assert_eq!(
        category("qsv sniff --save-urlsample sample.csv https://example.com/data.csv"),
        Some(Category::Fetch)
    );
    assert_eq!(
        inputs("qsv sniff --save-urlsample sample.csv https://example.com/data.csv"),
        ["url:https://example.com/data.csv"]
    );
    assert_eq!(
        outputs("qsv sniff --save-urlsample sample.csv https://example.com/data.csv"),
        ["/home/me/proj/sample.csv", "<stdout>"]
    );

    // `searchset` reads regexset file and writes `--unmatched-output`.
    assert_eq!(
        inputs("qsv searchset patterns.txt users.csv"),
        ["/home/me/proj/patterns.txt", "/home/me/proj/users.csv"]
    );
    assert_eq!(
        category("qsv searchset --unmatched-output miss.csv patterns.txt users.csv"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("qsv searchset --unmatched-output miss.csv patterns.txt users.csv"),
        ["/home/me/proj/miss.csv", "<stdout>"]
    );

    // `split` requires size/chunks/kb-size.
    assert_eq!(
        category("qsv split -s 1000 outdir users.csv"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("qsv split --chunks 4 outdir users.csv"),
        ["/home/me/proj/outdir"]
    );

    // `validate`, `lens`, `clean`, `stats`, `excel`, `json`, `tojsonl`, `implode`, `explode`, `replace`.
    assert_eq!(
        phrase("qsv validate users.csv schema.json"),
        "validate users.csv against schema.json, writing users.csv.valid, users.csv.invalid and users.csv.validation-errors.tsv if rows fail"
    );
    assert_eq!(
        outputs("qsv validate --sarif report.sarif users.csv schema.json"),
        [
            "/home/me/proj/users.csv.valid",
            "/home/me/proj/users.csv.invalid",
            "/home/me/proj/users.csv.validation-errors.tsv",
            "/home/me/proj/report.sarif",
            "<stdout>",
        ]
    );
    assert_eq!(category("qsv lens users.csv"), Some(Category::Read));
    assert_eq!(
        inputs("qsv lens --prompt file:prompt.txt users.csv"),
        ["/home/me/proj/users.csv", "/home/me/proj/prompt.txt"]
    );
    assert_eq!(category("qsv clean users.csv"), Some(Category::Delete));
    assert_eq!(category("qsv clean -n users.csv"), Some(Category::Other));
    assert_eq!(
        phrase("qsv stats -E users.csv"),
        "compute column statistics of users.csv"
    );
    assert_eq!(
        phrase("qsv excel -s Sheet1 book.xlsx"),
        "export spreadsheet from book.xlsx to CSV (sheet `Sheet1`)"
    );
    assert_eq!(
        phrase("qsv json --jaq '.items' data.json"),
        "convert JSON in data.json to CSV (jaq `.items`)"
    );
    assert_eq!(
        phrase("qsv tojsonl users.csv"),
        "convert CSV in users.csv to JSONL"
    );
    assert_eq!(
        phrase("qsv implode -k id -v tag ',' users.csv"),
        "group rows and join `tag` with `,` in users.csv"
    );
    assert_eq!(
        phrase("qsv explode tags ',' users.csv"),
        "split `tags` on `,` into rows in users.csv"
    );
    assert_eq!(
        phrase("qsv replace foo bar users.csv"),
        "replace `foo` with `bar` in users.csv"
    );
    assert_eq!(
        phrase("qsv sortcheck users.csv"),
        "check whether users.csv is sorted"
    );
    assert_eq!(category("qsv --list"), Some(Category::Print));
    assert_eq!(category("qsv --envlist"), Some(Category::Print));
    assert_eq!(category("qsv --capabilities"), Some(Category::Print));
    assert_eq!(category("qsv -v"), Some(Category::Print));
    assert_eq!(category("qsv help stats"), Some(Category::Print));
}

#[test]
fn qsv_refusals() {
    // Subcommands that execute arbitrary code, hit external APIs/LLMs, or use complex engines.
    for cmd in [
        "qsv foreach name 'echo {}' users.csv",
        "qsv luau map x 'return 1' users.csv",
        "qsv py map x '1 + 1' users.csv",
        "qsv apply operations upper name users.csv",
        "qsv sqlp users.csv 'SELECT * FROM users'",
        "qsv scoresql users.csv 'SELECT 1'",
        "qsv fetch url users.csv",
        "qsv fetchpost url users.csv",
        "qsv describegpt --all users.csv",
        "qsv geocode suggest city users.csv",
        "qsv geoconvert data.geojson",
        "qsv get https://example.com/data.csv",
        "qsv pro info",
        "qsv prompt",
        "qsv clipboard",
        "qsv to sqlite out.db users.csv",
        "qsv viz users.csv",
        "qsv extsort users.csv out.csv",
        "qsv extdedup users.csv out.csv",
        "qsv template --template t.tpl users.csv",
    ] {
        unknown(cmd);
    }

    // Risky flags inside supported subcommands.
    unknown("qsv split --filter 'gzip' -s 100 outdir users.csv");
    unknown("qsv split outdir users.csv"); // missing --size/--chunks/--kb-size
    unknown("qsv frequency --stats-filter 'nullcount > 0' users.csv");
    unknown("qsv frequency --frequency-jsonl users.csv");
    unknown("qsv stats --stats-jsonl users.csv");
    unknown("qsv stats -c 100 users.csv");
    unknown("qsv validate --split-ragged users.csv");
    unknown("qsv validate --valid ok users.csv schema.json");
    unknown("qsv validate --ckan-api https://example.com users.csv");
    unknown("qsv validate files.infile-list schema.json");
    unknown("qsv schema --stdout --polars users.csv");
    unknown("qsv schema --stdout -o out.json users.csv");
    unknown("qsv edit -i - col 1 val");
    unknown("qsv --update");
    unknown("qsv --updatenow");
    unknown("QSV_AUTOINDEX_SIZE=1000 qsv count users.csv");
    unknown("qsv count --unknown-flag users.csv");
    unknown("ls | xargs qsv count");
}

// ------------------------------------------------------------------ nu (Nushell)

#[test]
fn nu_commands_and_embedded() {
    let flow = shlens::parse_with("nu -c 'ls | where size > 1mb'", Some("/home/me/proj"));
    let Node::Command(cmd) = &flow.root else {
        panic!("expected command node");
    };
    // Nushell is NOT bash: must NOT recursively parse into `inner`, must set `embedded`.
    assert!(cmd.inner.is_none());
    let emb = cmd.embedded.as_ref().expect("embedded nushell code");
    assert_eq!(emb.language, "nushell");
    assert_eq!(emb.source, "ls | where size > 1mb");

    let s = flow.steps().pop().unwrap();
    assert_eq!(s.phrase, "run Nushell: `ls | where size > 1mb`");
    assert_eq!(s.op.as_ref().unwrap().category, Category::RunCode);
    assert!(matches!(
        s.op.as_ref().unwrap().details,
        Some(Details::Code { ref language, ref source, .. })
            if language == "nushell" && source.as_deref() == Some("ls | where size > 1mb")
    ));

    // Flags after `-c CODE` are arguments to the command, NOT nu's own flags.
    assert_eq!(
        phrase("nu -c 'echo hi' --help --unknown-flag"),
        "run Nushell: `echo hi`"
    );

    // Short clusters (`-nc`), `--commands=`, `--stdin`, piped stdin.
    assert_eq!(phrase("nu -nc 'print 1'"), "run Nushell: `print 1`");
    assert_eq!(phrase("nu --commands='print 1'"), "run Nushell: `print 1`");
    assert_eq!(
        inputs("cat data.json | nu --stdin -c 'from json | length'"),
        ["<stdin>"]
    );

    // Script file + args (options after script belong to the script).
    assert_eq!(
        phrase("nu scripts/deploy.nu --env prod"),
        "run the Nushell script scripts/deploy.nu with `--env prod`"
    );
    assert_eq!(
        inputs("nu scripts/deploy.nu --env prod"),
        ["/home/me/proj/scripts/deploy.nu"]
    );
    assert_eq!(
        phrase("nu -- scripts/deploy.nu"),
        "run the Nushell script scripts/deploy.nu"
    );

    // `-e` / `--execute` runs code then starts interactive shell.
    assert_eq!(
        phrase("nu -e 'use std'"),
        "run Nushell: `use std` and start an interactive shell"
    );

    // Heredoc populates `embedded` with language `nushell`.
    let hd = shlens::parse_with(
        "nu <<'EOF'\nlet x = 1\nprint $x\nEOF",
        Some("/home/me/proj"),
    );
    let Node::Command(hcmd) = &hd.root else {
        panic!("expected command");
    };
    assert!(hcmd.inner.is_none());
    assert_eq!(hcmd.embedded.as_ref().unwrap().language, "nushell");
    assert_eq!(hd.steps()[0].phrase, "run Nushell code (2 lines)");

    // Config inputs & log output.
    assert_eq!(
        inputs("nu --config cfg.nu --env-config env.nu -c 'print 1'"),
        ["/home/me/proj/cfg.nu", "/home/me/proj/env.nu"]
    );
    assert_eq!(
        outputs("nu --log-level info --log-target file --log-file nu.log -c 'print 1'"),
        ["/home/me/proj/nu.log"]
    );

    // Server and IDE modes.
    assert_eq!(
        phrase("nu --mcp --mcp-transport http --mcp-port 3000"),
        "start the Nushell MCP server on 127.0.0.1:3000"
    );
    assert_eq!(category("nu --lsp"), Some(Category::RunCode));
    assert_eq!(category("nu --dap"), Some(Category::RunCode));
    assert_eq!(
        phrase("nu --ide-check 50 script.nu"),
        "check script.nu with Nushell"
    );
    assert_eq!(
        category("nu --ide-check 50 script.nu"),
        Some(Category::Other)
    );
    assert_eq!(
        phrase("nu --ide-ast script.nu"),
        "print the AST of script.nu with Nushell"
    );
    assert_eq!(category("nu --ide-ast script.nu"), Some(Category::Print));

    // Bare / login / pipe / help / version.
    assert_eq!(phrase("nu"), "start Nushell");
    assert_eq!(phrase("nu -l"), "start a Nushell login shell");
    assert_eq!(
        phrase("echo 'print 1' | nu"),
        "run Nushell code from the input"
    );
    assert_eq!(phrase("nu < job.nu"), "run Nushell code from job.nu");
    assert_eq!(category("nu --help"), Some(Category::Print));
    assert_eq!(category("nu -v"), Some(Category::Print));
}

#[test]
fn nu_refusals() {
    unknown("nu --plugins /usr/bin/nu_plugin_polars -c 'print 1'");
    unknown("nu --plugin-config plugins.msgpackz -c 'print 1'");
    unknown("nu --unknown-flag -c 'print 1'");
    unknown("nu --ide-check 10 --config cfg.nu script.nu");
    unknown("nu --ide-check 10");
    unknown("nu -c *.nu");
    unknown("ls | xargs nu -c 'print 1'");
}

// ------------------------------------------------------------------ fnm

#[test]
fn fnm_subcommands() {
    assert_eq!(phrase("fnm install 20"), "install Node.js `20` with fnm");
    assert_eq!(category("fnm install 20"), Some(Category::Fetch));
    assert_eq!(
        phrase("fnm i --lts --use"),
        "install the latest LTS Node.js version with fnm and switch to it"
    );
    assert_eq!(
        phrase("fnm install --latest --corepack-enabled"),
        "install the latest Node.js version with fnm (enabling corepack)"
    );
    assert_eq!(outputs("fnm --fnm-dir /opt/fnm install 20"), ["/opt/fnm"]);

    assert_eq!(phrase("fnm use 20"), "switch to Node.js `20` with fnm");
    assert_eq!(category("fnm use 20"), Some(Category::Edit));
    assert_eq!(
        phrase("fnm use --install-if-missing"),
        "switch to the project's Node.js version with fnm, installing it if missing"
    );
    assert_eq!(
        category("fnm use --install-if-missing"),
        Some(Category::Fetch)
    );

    assert_eq!(phrase("fnm ls"), "list installed Node.js versions");
    assert_eq!(category("fnm ls"), Some(Category::Print));
    assert_eq!(
        phrase("fnm ls-remote --lts --latest"),
        "list available remote LTS Node.js versions (latest only)"
    );
    assert_eq!(category("fnm ls-remote --lts"), Some(Category::Fetch));
    assert_eq!(
        phrase("fnm list-remote --lts=iron --filter 20"),
        "list available remote LTS Node.js versions (`iron`) matching `20`"
    );

    assert_eq!(
        phrase("fnm env --shell zsh --use-on-cd"),
        "print the fnm shell environment for zsh (switching on cd)"
    );
    assert_eq!(
        phrase("fnm env --json"),
        "print the fnm environment as JSON"
    );
    assert_eq!(
        phrase("fnm completions --shell bash"),
        "print the bash completion script of `fnm`"
    );

    assert_eq!(
        phrase("fnm alias 20 prod"),
        "alias Node.js `20` as `prod` in fnm"
    );
    assert_eq!(category("fnm alias 20 prod"), Some(Category::Edit));
    assert_eq!(phrase("fnm unalias prod"), "remove the fnm alias `prod`");
    assert_eq!(category("fnm unalias prod"), Some(Category::Delete));

    assert_eq!(
        phrase("fnm default"),
        "print the default Node.js version in fnm"
    );
    assert_eq!(category("fnm default"), Some(Category::Print));
    assert_eq!(
        phrase("fnm default 20"),
        "set Node.js `20` as the default in fnm"
    );
    assert_eq!(category("fnm default 20"), Some(Category::Edit));

    assert_eq!(
        phrase("fnm current"),
        "print the current Node.js version in fnm"
    );
    assert_eq!(
        phrase("fnm uninstall 18"),
        "uninstall Node.js `18` with fnm"
    );
    assert_eq!(category("fnm uni 18"), Some(Category::Delete));

    assert_eq!(category("fnm --help"), Some(Category::Print));
    assert_eq!(category("fnm -V"), Some(Category::Print));
    assert_eq!(category("fnm help install"), Some(Category::Print));
    assert_eq!(category("fnm exec --help"), Some(Category::Print));
}

#[test]
fn fnm_exec_runner() {
    let s = step("fnm exec --using=20 node --version");
    assert_eq!(s.wrappers.len(), 1);
    assert_eq!(s.wrappers[0].name, "fnm");
    assert_eq!(s.phrase, "print the node version, via fnm with Node `20`");
    assert_eq!(s.op.as_ref().unwrap().category, Category::Print);

    let s2 = step("fnm exec --using 22 -- npm test");
    assert_eq!(s2.wrappers[0].name, "fnm");
    assert_eq!(
        s2.phrase,
        "run the package script `test`, via fnm with Node `22`"
    );
    assert_eq!(s2.op.as_ref().unwrap().category, Category::RunCode);

    let s3 = step("fnm --fnm-dir /opt/fnm exec npm run build");
    assert_eq!(s3.wrappers[0].name, "fnm");
    assert_eq!(s3.phrase, "run the package script `build`, via fnm");
}

#[test]
fn fnm_refusals() {
    unknown("fnm bogus");
    unknown("fnm install --lts --latest");
    unknown("fnm install --lts 20");
    unknown("fnm env --json --shell bash");
    unknown("fnm alias 20");
    unknown("fnm --resolve-engines=maybe ls");
    unknown("fnm --unknown ls");
    unknown("fnm exec");
    unknown("fnm exec --using=20");
    unknown("fnm exec --unknown node -v");
    unknown("fnm exec --resolve-engines=bad node -v");
    unknown("ls | xargs fnm install");
}
