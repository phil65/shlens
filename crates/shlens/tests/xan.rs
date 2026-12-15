//! `xan`, the CSV toolkit (0.61.0): every subcommand reads its tables from the operands
//! its usage line names (stdin when none, or `-`), files named by options (`--paths`,
//! `--patterns`, `--stoplist`, …) are read too, and what it writes (`-o`, `split`,
//! `partition`, `parallel map`, `fmt -i`) is listed. An option or subcommand xan doesn't
//! have leaves the command unknown, and so does an expression only known at runtime.
//! Expressions that run commands or write files say so.

use shlens::{Category, Files, Step};

fn steps(cmd: &str) -> Vec<Step> {
    shlens::parse(cmd).steps()
}

fn step(cmd: &str) -> Step {
    steps(cmd).remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn files(cmd: &str) -> Files {
    shlens::parse_with(cmd, Some("/home/me/proj")).files()
}

fn io(read: &[&str], written: &[&str]) -> Files {
    let mut f = Files::default();
    f.read = read.iter().map(|p| format!("/home/me/proj/{p}")).collect();
    f.written = written
        .iter()
        .map(|p| {
            if p.is_empty() {
                "/home/me/proj".to_string()
            } else {
                format!("/home/me/proj/{p}")
            }
        })
        .collect();
    f
}

/// Unknown: no operation.
fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

fn query(cmd: &str, expected: &str, read: &[&str]) {
    let s = step(cmd);
    assert_eq!(s.phrase, expected, "{cmd}");
    assert_eq!(s.op.map(|o| o.category), Some(Category::Query), "{cmd}");
    assert_eq!(files(cmd), io(read, &[]), "{cmd}");
}

// ------------------------------------------------------------------ files written

#[test]
fn output_file_is_written() {
    let cmd = "xan sort -s age people.csv -o sorted.csv";
    assert_eq!(
        phrase(cmd),
        "sort rows of people.csv by `age`, save to sorted.csv"
    );
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd), io(&["people.csv"], &["sorted.csv"]));
    // Long form, `=` form, before the subcommand's operands.
    assert_eq!(
        files("xan head --output=top.csv -l 5 people.csv"),
        io(&["people.csv"], &["top.csv"])
    );
    assert_eq!(
        files("xan count people.csv --output n.txt"),
        io(&["people.csv"], &["n.txt"])
    );
    // `-o -` is stdout.
    query(
        "xan head -o - people.csv",
        "show the first 10 rows of people.csv",
        &["people.csv"],
    );
}

#[test]
fn split_writes_chunks_into_a_folder() {
    let cmd = "xan split -S 1000 big.csv -O parts";
    assert_eq!(
        phrase(cmd),
        "split big.csv into files of 1000 rows in parts"
    );
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd), io(&["big.csv"], &["parts"]));
    assert_eq!(
        phrase("xan split -c 4 big.csv"),
        "split big.csv into 4 files in the current folder"
    );
    assert_eq!(files("xan split -c 4 big.csv"), io(&["big.csv"], &[""]));
    // `--segments` only prints the byte offsets.
    let s = step("xan split -c 4 --segments big.csv");
    assert_eq!(s.op.map(|o| o.category), Some(Category::Query));
    assert_eq!(
        files("xan split -c 4 --segments big.csv"),
        io(&["big.csv"], &[])
    );
}

#[test]
fn partition_writes_one_file_per_value() {
    let cmd = "xan partition country people.csv";
    assert_eq!(
        phrase(cmd),
        "split people.csv into one file per `country` value in the current folder"
    );
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd), io(&["people.csv"], &[""]));
    assert_eq!(
        files("xan partition -O by_country --filename '{}_people.csv' country people.csv"),
        io(&["people.csv"], &["by_country"])
    );
    // A template with a folder writes elsewhere.
    unknown("xan partition -f '../{}.csv' country people.csv");
    unknown("xan split -f 'out/{}.csv' big.csv");
    // xan refuses a template without exactly one `{}`.
    unknown("xan partition -f fixed.csv country people.csv");
    unknown("xan split -f 'a{}{}.csv' big.csv");
}

#[test]
fn parallel_map_writes_next_to_each_input() {
    let cmd = "xan parallel map '{}_freq.csv' -P 'freq -s age' data/a.csv b.csv";
    let s = step(cmd);
    assert_eq!(
        s.op.map(|o| o.category),
        Some(Category::RunCode),
        "{}",
        s.phrase
    );
    assert_eq!(
        files(cmd),
        io(&["data/a.csv", "b.csv"], &["data/a_freq.csv", "b_freq.csv"])
    );
    // `{}` is the name up to its first dot, also an empty one; `..` is followed.
    assert_eq!(
        files("xan p map '{}_m.csv' -H 'cat' data/.hidden.csv data/b.x.csv"),
        io(
            &["data/.hidden.csv", "data/b.x.csv"],
            &["data/_m.csv", "data/b_m.csv"]
        )
    );
    assert_eq!(
        files("xan p map '../{}.up.csv' -P slice data/a.csv"),
        io(&["data/a.csv"], &["a.up.csv"])
    );
    // An absolute template is the path itself.
    let mut abs = io(&["data/a.csv"], &[]);
    abs.written = vec!["/out/a.csv".to_string()];
    assert_eq!(files("xan p map '/out/{}.csv' -P slice data/a.csv"), abs);
    // xan refuses a template without exactly one `{}`, and `map` without preprocessing.
    unknown("xan p map '{}-{}.csv' -P slice a.csv");
    unknown("xan p map 'fixed.csv' -P slice a.csv");
    unknown("xan p map '{}.copy.csv' orders.csv");
    // A `~` is no home folder to xan: not described.
    unknown("xan p map '~/{}.csv' -P slice a.csv");
}

#[test]
fn fmt_in_place_edits_the_input() {
    let cmd = "xan fmt -i -t ';' people.csv";
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(files(cmd), io(&["people.csv"], &["people.csv"]));
    // From stdin it fails: not described as an edit of something.
    unknown("xan fmt -i -t ';'");
}

// ------------------------------------------------------------------ files read

#[test]
fn files_are_found_by_position_not_by_extension() {
    query(
        "xan search -s name -e ann people.txt",
        "search rows of people.txt for `ann`",
        &["people.txt"],
    );
    query(
        "xan slice -s 10 -e 20 people.csv",
        "take a slice of rows of people.csv",
        &["people.csv"],
    );
    query(
        "xan select name,age people.csv",
        "select columns `name,age` of people.csv",
        &["people.csv"],
    );
    query("xan count data", "count rows in data", &["data"]);
}

#[test]
fn stdin_when_no_file_or_dash() {
    let s = &steps("cat people.csv | xan count")[1];
    assert_eq!(s.phrase, "count rows");
    query(
        "xan count < people.csv",
        "count rows in people.csv",
        &["people.csv"],
    );
    query(
        "xan count - < people.csv",
        "count rows in people.csv",
        &["people.csv"],
    );
}

#[test]
fn files_named_by_options_are_read() {
    query(
        "xan search --patterns names.txt -s name people.csv",
        "search rows of people.csv for the patterns in names.txt",
        &["names.txt", "people.csv"],
    );
    assert_eq!(
        files("xan search -x pattern.txt people.csv"),
        io(&["pattern.txt", "people.csv"], &[])
    );
    assert_eq!(
        files("xan tokenize words --stoplist stop.txt -V vocab.csv text docs.csv"),
        io(&["stop.txt", "vocab.csv", "docs.csv"], &[])
    );
    assert_eq!(
        files("xan network edgelist --nodes nodes.csv source target edges.csv"),
        io(&["nodes.csv", "edges.csv"], &[])
    );
    assert_eq!(
        files("xan cat rows --paths list.txt -o all.csv"),
        io(&["list.txt"], &["all.csv"])
    );
    assert_eq!(
        phrase("xan cat rows --paths list.txt"),
        "concatenate the rows of the files listed in list.txt"
    );
    assert_eq!(
        files("xan merge -s age a.csv b.csv"),
        io(&["a.csv", "b.csv"], &[])
    );
}

#[test]
fn join_reads_both_tables() {
    query(
        "xan join id people.csv person_id orders.csv",
        "join people.csv on `id` with orders.csv on `person_id`",
        &["people.csv", "orders.csv"],
    );
    query(
        "xan join --left id people.csv orders.csv",
        "join people.csv and orders.csv on `id`",
        &["people.csv", "orders.csv"],
    );
    query(
        "xan join --cross people.csv orders.csv",
        "join every row of people.csv with every row of orders.csv",
        &["people.csv", "orders.csv"],
    );
}

#[test]
fn cat_reads_every_table() {
    query(
        "xan cat rows a.csv b.csv c.csv",
        "concatenate the rows of a.csv, b.csv and c.csv",
        &["a.csv", "b.csv", "c.csv"],
    );
    query(
        "xan cat columns a.csv b.csv",
        "concatenate the columns of a.csv and b.csv",
        &["a.csv", "b.csv"],
    );
}

// ------------------------------------------------------------------ unknown

#[test]
fn unknown_subcommands_and_options() {
    unknown("xan frobnicate --wild 5 people.csv");
    unknown("xan count --wild people.csv");
    // No abbreviations: `--out` is no `--output`.
    unknown("xan sort --out=sorted.csv people.csv");
    // A switch with a value.
    unknown("xan count --parallel=3 people.csv");
    // A value option without its value.
    unknown("xan head -l");
    // A subcommand only known at runtime.
    unknown("xan $SUB people.csv");
    // An option of another subcommand.
    unknown("xan count -s name people.csv");
    // Too many operands.
    unknown("xan count a.csv b.csv");
    // `xargs` adds operands.
    let s = &steps("ls *.csv | xargs xan count")[1];
    assert!(s.op.is_none(), "{}", s.phrase);
}

#[test]
fn a_glob_may_shift_the_operands() {
    // One more file would make it `<columns1> <input1> <columns2> <input2>`.
    unknown("xan join id *.csv orders.csv");
    // With more files no usage line fits (xan refuses): one file, a glob input.
    assert_eq!(
        category("xan join id *.csv id orders.csv"),
        Some(Category::Query)
    );
    // The last operand too, when more words fit another slot or usage line.
    unknown("xan select {name,secret.csv}");
    unknown("xan pivot {country,'shell(\"id\")',data.csv}");
    unknown("xan join id a.csv {id2,b.csv}");
    unknown("xan search *.txt");
    // Option values: the extra words become operands.
    unknown("xan sort -o *.csv");
    unknown("xan head -l {5,secret.csv}");
    unknown("xan head -l{5,secret.csv}");
    unknown("xan pivot -g {g,country,'shell(\"id\")',data.csv}");
    // Where more words would only make xan refuse, or stay files of `[<inputs>...]`.
    assert_eq!(category("xan count data/*.csv"), Some(Category::Query));
    assert_eq!(category("xan cat rows parts/*.csv"), Some(Category::Query));
    assert_eq!(
        files("xan sort -o sorted_*.csv people.csv"),
        io(&["people.csv"], &["sorted_*.csv"])
    );
    assert_eq!(
        category("xan map '{a: 1, b: 2} as m' people.csv"),
        Some(Category::Query)
    );
    // Quoted braces are one word (the input is stdin).
    assert_eq!(
        category("xan map '{a: 1, b: 2} as m'"),
        Some(Category::Query)
    );
}

#[test]
fn bare_names_are_columns_calls_are_calls() {
    // `x | shell` reads the column `shell` (xan: cannot find column "shell"); a call
    // needs parentheses, also through the pipe or as a method.
    for cmd in [
        "xan eval '\"echo hi\" | shell(_)'",
        "xan eval '\"echo hi\".shell()'",
        "xan map 'cmd_col | Shell (_) as out' jobs.csv",
        "xan map 'map(cmds, c => shell(c)) as out' jobs.csv",
        "xan scrape -e 'h1 {t: text; u: attr(\"x\") | shell(_)}' page.html",
    ] {
        assert_eq!(category(cmd), Some(Category::RunCode), "{cmd}");
    }
    assert_eq!(
        category("xan map 'path | read(_) as txt' files.csv"),
        Some(Category::Query)
    );
    assert!(phrase("xan map 'path | read(_) as txt' files.csv").contains("reads files"));
}

#[test]
fn scrape_builtin_comes_first() {
    // docopt takes the first usage line: `urls` is the scraper (xan prints `path,url`),
    // the `-e` expression is still checked (`article` evaluates it).
    query(
        "xan scrape -e 'h1 {t: text}' urls page.html",
        "scrape `urls` from page.html",
        &["page.html"],
    );
    assert_eq!(
        category("xan scrape article -e 'h1 {t: attr(\"x\") | shell(_)}' page.html"),
        Some(Category::RunCode)
    );
    // Quoted, `{…,…}` is one word; unquoted, a list whose words would be more documents.
    assert_eq!(
        category("xan scrape -e 'h1 {t: text, shell(_)}' page.html"),
        Some(Category::RunCode)
    );
    unknown("xan scrape -e 'h1 '{t,u} page.html");
}

#[test]
fn options_like_getopt() {
    query(
        "xan count -nd, people.csv",
        "count rows in people.csv",
        &["people.csv"],
    );
    query(
        "xan head -l5 people.csv",
        "show the first 5 rows of people.csv",
        &["people.csv"],
    );
    query(
        "xan drop -- -x people.csv",
        "drop columns `-x` of people.csv",
        &["people.csv"],
    );
}

#[test]
fn help_and_version() {
    for cmd in [
        "xan sort --help",
        "xan sort -h people.csv",
        "xan --help",
        "xan",
    ] {
        assert_eq!(category(cmd), Some(Category::Print), "{cmd}");
        assert_eq!(files(cmd), Files::default(), "{cmd}");
    }
    assert_eq!(phrase("xan sort --help"), "show the help of `xan sort`");
    assert_eq!(phrase("xan --version"), "print the xan version");
    assert_eq!(
        phrase("xan help functions"),
        "show the xan help on `functions`"
    );
    assert_eq!(category("xan help functions -O"), Some(Category::Other));
}

// ------------------------------------------------------------------ expressions

#[test]
fn expressions_that_run_commands_or_touch_files() {
    let cmd = "xan map 'shell(\"wc -l \" ++ path) as lines' files.csv";
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert!(phrase(cmd).contains("runs commands"), "{}", phrase(cmd));
    // Any case, spaces before the parenthesis, `cmd`.
    assert_eq!(
        category("xan filter 'CMD (\"test\", [\"-f\", path])' files.csv"),
        Some(Category::RunCode)
    );
    let write = "xan map 'write(text, name ++ \".txt\") as out' docs.csv";
    assert_eq!(category(write), Some(Category::Write));
    assert!(phrase(write).contains("writes files"), "{}", phrase(write));
    for f in ["copy", "move"] {
        let c = format!("xan map '{f}(src, dst) as done' moves.csv");
        assert_eq!(category(&c), Some(Category::Write), "{c}");
    }
    let read = "xan map 'read(path) as text' files.csv";
    assert_eq!(category(read), Some(Category::Query));
    assert!(phrase(read).contains("reads files"), "{}", phrase(read));
    // In aggregations and options that take expressions.
    assert_eq!(
        category("xan agg 'sum(int(shell(\"echo 1\")))' people.csv"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("xan dedup -C 'shell(\"true\")' people.csv"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("xan eval 'shell(\"date\")'"),
        Some(Category::RunCode)
    );
    // A column named like a function is no call.
    query(
        "xan map 'shell_name ++ \"x\" as y' people.csv",
        "add computed columns to people.csv: `shell_name ++ \"x\" as y`",
        &["people.csv"],
    );
}

#[test]
fn expressions_only_known_at_runtime_are_unknown() {
    unknown("xan filter \"age > $MIN\" people.csv");
    unknown("xan map \"$EXPR\" people.csv");
    unknown("xan dedup -C \"$KEY\" people.csv");
}

#[test]
fn expression_files_run_code() {
    let cmd = "xan map -f expr.txt people.csv";
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(files(cmd), io(&["expr.txt", "people.csv"], &[]));
    assert_eq!(
        files("xan explode -f split.txt tags people.csv"),
        io(&["split.txt", "people.csv"], &[])
    );
}

#[test]
fn pipelines_and_preprocessing_run_code() {
    let run = "xan run 'search -s name ann | count' people.csv";
    assert_eq!(category(run), Some(Category::RunCode));
    assert_eq!(files(run), io(&["people.csv"], &[]));
    let script = "xan run -f steps.xan people.csv";
    assert_eq!(category(script), Some(Category::RunCode));
    assert_eq!(files(script), io(&["steps.xan", "people.csv"], &[]));
    assert_eq!(
        category("xan parallel count -H 'zcat' a.csv.gz b.csv.gz"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("xan cat rows -P 'search -s name ann' a.csv b.csv"),
        Some(Category::RunCode)
    );
    query(
        "xan parallel count a.csv b.csv",
        "count rows of a.csv and b.csv in parallel",
        &["a.csv", "b.csv"],
    );
}

// ------------------------------------------------------------------ phrases

#[test]
fn phrases() {
    query(
        "xan headers people.csv",
        "show the column names in people.csv",
        &["people.csv"],
    );
    query(
        "xan view people.csv",
        "show people.csv as a table",
        &["people.csv"],
    );
    query(
        "xan groupby country 'count() as n' people.csv",
        "aggregate rows of people.csv by `country`: `count() as n`",
        &["people.csv"],
    );
    query(
        "xan filter 'age > 30' people.csv",
        "filter rows of people.csv: `age > 30`",
        &["people.csv"],
    );
    query(
        "xan frequency -s country people.csv",
        "count values of `country` in people.csv",
        &["people.csv"],
    );
    query(
        "xan to json people.csv",
        "convert people.csv to `json`",
        &["people.csv"],
    );
    query(
        "xan from -f xlsx people.xlsx",
        "convert people.xlsx from `xlsx` to CSV",
        &["people.xlsx"],
    );
    query(
        "xan separate name ' ' people.csv",
        "split column `name` of people.csv at ` `",
        &["people.csv"],
    );
    query(
        "xan bins -s age people.csv",
        "bin the values of `age` in people.csv",
        &["people.csv"],
    );
    // `range` reads no file.
    let r = "xan range 10 ignored.csv";
    assert_eq!(phrase(r), "print the numbers 0 to 10 as a table");
    assert_eq!(files(r), Files::default());
}

#[test]
fn every_subcommand() {
    use Category::{Other, Print, Query, RunCode, Write};
    let cases: &[(&str, Category)] = &[
        ("xan agg 'sum(age) as total' people.csv", Query),
        ("xan behead people.csv", Query),
        ("xan guillotine people.csv", Query),
        ("xan bins -s age people.csv", Query),
        ("xan bisect age 30 people.csv", Query),
        ("xan blank -s country people.csv", Query),
        ("xan cat rows a.csv b.csv", Query),
        ("xan cluster name people.csv", Query),
        ("xan complete -m 1 -M 9 n numbers.csv", Query),
        ("xan completions bash", Print),
        ("xan count people.csv", Query),
        ("xan dedup -s name people.csv", Query),
        ("xan drop age people.csv", Query),
        ("xan enum people.csv", Query),
        ("xan eval '1 + 2'", Query),
        ("xan explode tags people.csv", Query),
        ("xan fill people.csv", Query),
        ("xan filter 'age > 30' people.csv", Query),
        ("xan fixlengths people.csv", Query),
        ("xan flatten people.csv", Query),
        ("xan f people.csv", Query),
        ("xan fmt -t ';' people.csv", Query),
        ("xan frequency -s country people.csv", Query),
        ("xan freq people.csv", Query),
        ("xan from people.json", Query),
        ("xan groupby country 'count() as n' people.csv", Query),
        ("xan head people.csv", Query),
        ("xan headers people.csv", Query),
        ("xan h people.csv", Query),
        ("xan heatmap matrix.csv", Query),
        ("xan help cheatsheet", Print),
        ("xan hist counts.csv", Query),
        ("xan implode tags people.csv", Query),
        ("xan input --tabs people.tsv", Query),
        ("xan join id people.csv person_id orders.csv", Query),
        ("xan map 'age + 1 as next' people.csv", Query),
        ("xan matrix corr people.csv", Query),
        ("xan merge -s age a.csv b.csv", Query),
        ("xan network edgelist source target edges.csv", Query),
        ("xan parallel count a.csv b.csv", Query),
        ("xan p freq -s country a.csv b.csv", Query),
        ("xan partition country people.csv", Write),
        ("xan pivot country 'sum(age)' people.csv", Query),
        ("xan pivot-wider people.csv", Query),
        ("xan plot age height people.csv", Query),
        ("xan progress people.csv", Query),
        ("xan range 10", Print),
        ("xan rename id,name people.csv", Query),
        ("xan reverse people.csv", Query),
        ("xan run 'head | count' people.csv", RunCode),
        ("xan sample 5 people.csv", Query),
        ("xan scrape head page.html", Query),
        ("xan search ann people.csv", Query),
        ("xan select name people.csv", Query),
        ("xan separate name ' ' people.csv", Query),
        ("xan shuffle people.csv", Query),
        ("xan slice -l 5 people.csv", Query),
        ("xan sort -s age people.csv", Query),
        ("xan spark age people.csv", Query),
        ("xan split -S 100 people.csv", Write),
        ("xan stats people.csv", Query),
        ("xan tail people.csv", Query),
        ("xan to md people.csv", Query),
        ("xan tokenize words text docs.csv", Query),
        ("xan top age people.csv", Query),
        ("xan transform name 'upper(name)' people.csv", Query),
        ("xan transpose people.csv", Query),
        ("xan t people.csv", Query),
        ("xan unpivot age,height people.csv", Query),
        ("xan pivot-longer age,height people.csv", Query),
        ("xan view people.csv", Query),
        ("xan v people.csv", Query),
        ("xan vocab token tokens.csv", Query),
        ("xan window 'cumsum(age) as total' people.csv", Query),
        ("xan help functions --open", Other),
    ];
    for (cmd, cat) in cases {
        let s = step(cmd);
        assert_eq!(
            s.op.as_ref().map(|o| o.category),
            Some(*cat),
            "{cmd}: {}",
            s.phrase
        );
    }
    // Left unknown: the completion helper, and the pictures and letters of
    // `heatmap --green-hills` and `spark debate`.
    unknown("xan compgen xan c xan");
    unknown("xan heatmap --green-hills");
    unknown("xan spark debate");
}
