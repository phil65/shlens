//! The modern text and data tools: `sd` (like sed: edits the files it is given in place),
//! `choose` (like cut), `jaq` (like jq), `hexyl` (like xxd), `delta` and `difft` (diffs).
//! Options outside each tool's table leave the command unknown.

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
            other => format!("{other:?}"),
        })
        .collect()
}

fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

// ------------------------------------------------------------------ sd

#[test]
fn sd_edits_files_in_place() {
    assert_eq!(
        phrase("sd foo bar src/main.rs"),
        "replace `foo` with `bar` in src/main.rs"
    );
    assert_eq!(category("sd foo bar src/main.rs"), Some(Category::Edit));
    assert_eq!(
        inputs("sd foo bar src/main.rs"),
        ["/home/me/proj/src/main.rs"]
    );
    assert_eq!(
        outputs("sd foo bar src/main.rs"),
        ["/home/me/proj/src/main.rs"]
    );
    assert_eq!(
        phrase("sd -F 'a.b' 'a::b' src/*.rs"),
        "replace `a.b` with `a::b` in src/*.rs (plain text)"
    );
    assert_eq!(
        phrase("sd -n 1 -f i foo bar x.txt"),
        "replace `foo` with `bar` in x.txt (ignoring case, at most 1 per file)"
    );
    assert_eq!(
        phrase("sd 'console\\.log\\(.*\\);' '' app.js"),
        "delete `console\\.log\\(.*\\);` in app.js"
    );
    match step("sd foo bar x.txt").op.unwrap().details {
        Some(Details::Replace {
            pattern,
            replacement,
            global,
        }) => {
            assert_eq!(
                (pattern.as_str(), replacement.as_str(), global),
                ("foo", "bar", true)
            );
        }
        other => panic!("{other:?}"),
    }
    // xargs appends the files.
    assert_eq!(
        phrase("rg -l foo | xargs sd foo bar"),
        "replace `foo` with `bar` in each listed file"
    );
    assert_eq!(
        category("rg -l foo | xargs sd foo bar"),
        Some(Category::Edit)
    );
}

#[test]
fn sd_filters_a_stream_or_previews() {
    assert_eq!(phrase("echo x | sd x y"), "replace `x` with `y`");
    assert_eq!(category("echo x | sd x y"), Some(Category::Transform));
    assert_eq!(inputs("echo x | sd x y"), ["<stdin>"]);
    assert_eq!(outputs("echo x | sd x y"), ["<stdout>"]);
    assert_eq!(
        phrase("sd -p foo bar src/main.rs"),
        "show src/main.rs with `foo` replaced by `bar`"
    );
    assert_eq!(
        category("sd -p foo bar src/main.rs"),
        Some(Category::Transform)
    );
    assert_eq!(outputs("sd -p foo bar src/main.rs"), ["<stdout>"]);
    // `-s` is the old name of `-F`.
    assert_eq!(
        phrase("sd -s . _ x.txt"),
        "replace `.` with `_` in x.txt (plain text)"
    );
    unknown("sd foo");
    unknown("sd --bogus a b x");
    unknown("sd -f z a b x");
    // A pattern or replacement the shell may split moves the files.
    unknown("sd *.rs b x");
    unknown("sd a {b,c} x");
    unknown("xargs sd foo");
}

// ------------------------------------------------------------------ choose

#[test]
fn choose_extracts_fields() {
    assert_eq!(
        phrase("echo a b | choose 0"),
        "extract field `0` (counting from 0)"
    );
    assert_eq!(
        phrase("choose -f , -i data.csv 1 3"),
        "extract fields `1` and `3` of data.csv (counting from 0, split on `,`)"
    );
    assert_eq!(
        phrase("ps | choose -1"),
        "extract field `-1` (counting from 0)"
    );
    assert_eq!(
        phrase("ps | choose 0:2 -x"),
        "extract fields `0:2` (counting from 0, end excluded)"
    );
    assert_eq!(phrase("ps | choose --one-indexed 1"), "extract field `1`");
    assert_eq!(
        phrase("ps | choose -c 0:3"),
        "extract characters `0:3` (counting from 0)"
    );
    assert_eq!(category("ps | choose 0"), Some(Category::Transform));
    assert_eq!(inputs("choose -i data.txt 0"), ["/home/me/proj/data.txt"]);
    assert_eq!(inputs("ps | choose 0"), ["<stdin>"]);
    // A word that is no option is a choice; one that is no choice fails.
    unknown("choose -z");
    unknown("choose foo");
    unknown("choose");
    unknown("choose -f, 1");
    unknown("choose 0 $N");
}

// ------------------------------------------------------------------ jaq

#[test]
fn jaq_queries_like_jq() {
    assert_eq!(
        phrase("jaq .name data.json"),
        "query JSON in data.json: `.name`"
    );
    assert_eq!(
        phrase("jaq . data.json"),
        "pretty-print JSON from data.json"
    );
    assert_eq!(
        phrase("cat x | jaq -r '.[] | .id'"),
        "query JSON: `.[] | .id` (as plain text)"
    );
    assert_eq!(phrase("jaq -n '{a: 1}'"), "build JSON: `{a: 1}`");
    assert_eq!(
        phrase("jaq --from yaml .a config.yaml"),
        "query YAML in config.yaml: `.a`"
    );
    assert_eq!(category("jaq .a x.json"), Some(Category::Query));
    match step("jaq .a x.json").op.unwrap().details {
        Some(Details::Query {
            language,
            expression,
        }) => {
            assert_eq!((language.as_str(), expression.as_str()), ("jq", ".a"));
        }
        other => panic!("{other:?}"),
    }
    // Options after operands and in clusters; a value option takes the next word, also
    // from inside a cluster.
    assert_eq!(
        phrase("jaq .a -cr x.json"),
        "query JSON in x.json: `.a` (as plain text)"
    );
    assert_eq!(
        phrase("jaq -oc out.json .a x.json"),
        "query JSON in x.json: `.a`, write to out.json"
    );
    assert_eq!(
        outputs("jaq -o out.json .a x.json"),
        ["/home/me/proj/out.json"]
    );
    assert_eq!(category("jaq -o out.json .a x.json"), Some(Category::Write));
    // `-f` is a switch: the filter operand names the file.
    assert_eq!(
        phrase("jaq -f q.jq x.json"),
        "query JSON in x.json: filter from q.jq"
    );
    assert_eq!(
        inputs("jaq -f q.jq x.json"),
        ["/home/me/proj/q.jq", "/home/me/proj/x.json"]
    );
    // Files read through options.
    assert_eq!(
        inputs("jaq --slurpfile s s.json --rawfile r r.txt .a x.json"),
        [
            "/home/me/proj/s.json",
            "/home/me/proj/r.txt",
            "/home/me/proj/x.json"
        ]
    );
    // `--args`: the operands after the filter are values, not files.
    assert_eq!(inputs("jaq -n '$ARGS' --args a b"), Vec::<String>::new());
    assert_eq!(inputs("echo 1 | jaq '$ARGS' --args a b"), ["<stdin>"]);
    unknown("jaq --indent=4 . x");
    unknown("jaq -oout.json . x");
    unknown("jaq --bogus . x");
    unknown("jaq --arg x");
    unknown("jaq *.json x");
}

#[test]
fn jaq_in_place_edits() {
    assert_eq!(
        phrase("jaq -i '.v = 2' a.json b.json"),
        "edit JSON in a.json and b.json: `.v = 2`"
    );
    assert_eq!(category("jaq -i '.v = 2' a.json"), Some(Category::Edit));
    assert_eq!(outputs("jaq -i '.v = 2' a.json"), ["/home/me/proj/a.json"]);
    unknown("echo 1 | jaq -i .");
}

// ------------------------------------------------------------------ hexyl

#[test]
fn hexyl_dumps_bytes() {
    assert_eq!(phrase("hexyl app.bin"), "dump the bytes of app.bin");
    assert_eq!(
        phrase("hexyl -n 64 app.bin"),
        "dump the first 64 bytes of app.bin"
    );
    assert_eq!(
        phrase("hexyl -s 0x10 -n 32 app.bin"),
        "dump the first 32 bytes of app.bin from byte 0x10"
    );
    assert_eq!(phrase("cat x | hexyl"), "dump the bytes of the input");
    assert_eq!(phrase("cat x | hexyl -"), "dump the bytes of the input");
    assert_eq!(category("hexyl app.bin"), Some(Category::Read));
    assert_eq!(inputs("hexyl app.bin"), ["/home/me/proj/app.bin"]);
    unknown("hexyl a b");
    unknown("hexyl --bogus a");
}

// ------------------------------------------------------------------ delta, difft

#[test]
fn delta_shows_and_compares() {
    assert_eq!(phrase("git diff | delta"), "show the diff");
    assert_eq!(category("git diff | delta"), Some(Category::Read));
    assert_eq!(inputs("git diff | delta -s"), ["<stdin>"]);
    assert_eq!(phrase("delta < fix.patch"), "show the diff in fix.patch");
    assert_eq!(phrase("delta old.rs new.rs"), "compare old.rs and new.rs");
    assert_eq!(
        phrase("delta -s --line-numbers old.rs new.rs"),
        "compare old.rs and new.rs (side by side)"
    );
    assert_eq!(category("delta old.rs new.rs"), Some(Category::Compare));
    assert_eq!(
        inputs("delta old.rs new.rs"),
        ["/home/me/proj/old.rs", "/home/me/proj/new.rs"]
    );
    // Optional values only after `=`.
    assert_eq!(
        phrase("delta -n old.rs new.rs"),
        "compare old.rs and new.rs"
    );
    assert_eq!(
        phrase("delta --side-by-side=hunk old.rs new.rs"),
        "compare old.rs and new.rs (side by side)"
    );
    assert_eq!(
        phrase("delta --show-config"),
        "show the configuration of `delta`"
    );
    unknown("delta one.rs");
    unknown("delta --bogus a b");
    unknown("delta --tui");
    unknown("delta --diff-args=-U5 a b");
    // Another program named delta has these subcommands.
    unknown("delta blame src/main.rs");
    unknown("delta thread list");
    // The pager, also from the environment.
    assert_eq!(
        category("git diff | delta --pager 'less -R'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("git diff | delta --pager 'less -R' --paging never"),
        Some(Category::Read)
    );
    unknown("git diff | DELTA_PAGER=x delta");
    unknown("git diff | DELTA_FEATURES=+side-by-side delta");
    unknown("git diff | GIT_CONFIG_GLOBAL=x delta");
}

#[test]
fn difft_compares_structurally() {
    assert_eq!(phrase("difft old.rs new.rs"), "compare old.rs and new.rs");
    assert_eq!(phrase("difft --display inline a b"), "compare a and b");
    assert_eq!(
        phrase("difft --check-only a b"),
        "check whether a and b differ"
    );
    assert_eq!(
        phrase("difft merged.rs"),
        "show the merge conflicts in merged.rs"
    );
    assert_eq!(category("difft old.rs new.rs"), Some(Category::Compare));
    assert_eq!(
        inputs("difft old.rs new.rs"),
        ["/home/me/proj/old.rs", "/home/me/proj/new.rs"]
    );
    assert_eq!(
        inputs("echo x | difft a.rs -"),
        ["/home/me/proj/a.rs", "<stdin>"]
    );
    assert_eq!(
        phrase("difft --list-languages"),
        "list the languages of `difft`"
    );
    unknown("difft a b c");
    unknown("difft --dump-ts a");
    unknown("difft --bogus a b");
    assert_eq!(phrase("DFT_DISPLAY=inline difft a b"), "compare a and b");
}
