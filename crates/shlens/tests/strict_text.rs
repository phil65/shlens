//! The handlers of `ops/text.rs` read options from the tools' complete option tables: a
//! value option's value is never a file, an option they don't know leaves the command
//! unknown, and options that change which files a command touches are read.

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

#[track_caller]
fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

fn read(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().read
}

fn written(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().written
}

// ------------------------------------------------------------------ reading

#[test]
fn cat_options() {
    assert_eq!(
        phrase("cat -n notes.txt"),
        "show notes.txt with line numbers"
    );
    assert_eq!(phrase("cat notes.txt -A"), "show notes.txt");
    assert_eq!(
        phrase("cat --number notes.txt"),
        "show notes.txt with line numbers"
    );
    unknown("cat -y notes.txt");
    unknown("cat --frobnicate notes.txt");
    assert_eq!(phrase("cat --help"), "show the help of `cat`");
}

#[test]
fn head_and_tail_options() {
    assert_eq!(
        phrase("head -n 5 notes.txt"),
        "show the first 5 lines of notes.txt"
    );
    assert_eq!(
        phrase("head -20 notes.txt"),
        "show the first 20 lines of notes.txt"
    );
    assert_eq!(
        phrase("head -c 100 notes.txt"),
        "show the first 100 bytes of notes.txt"
    );
    assert_eq!(
        phrase("head -5c notes.txt"),
        "show the first 5 bytes of notes.txt"
    );
    assert_eq!(
        phrase("head notes.txt -n 3"),
        "show the first 3 lines of notes.txt"
    );
    assert_eq!(
        phrase("head --lines=-2 notes.txt"),
        "all but the last 2 lines of notes.txt"
    );
    assert_eq!(
        phrase("tail -n +3 notes.txt"),
        "show notes.txt from line 3 on"
    );
    assert_eq!(phrase("tail +3 notes.txt"), "show notes.txt from line 3 on");
    assert_eq!(phrase("tail -5f app.log"), "follow app.log as it grows");
    // `-s` takes a value: it is no file.
    assert_eq!(read("tail -s 2 -f app.log"), ["app.log"]);
    assert_eq!(read("tail --pid 42 -f app.log"), ["app.log"]);
    assert_eq!(phrase("tail -F app.log"), "follow app.log as it grows");
    assert_eq!(
        phrase("tail --follow=name app.log"),
        "follow app.log as it grows"
    );
    assert_eq!(read("tail -f a.log b.log"), ["a.log", "b.log"]);
    // The old form only stands alone.
    unknown("tail -3 -v notes.txt");
    unknown("head -3x notes.txt");
    unknown("head -y notes.txt");
    unknown("tail --frobnicate notes.txt");
}

#[test]
fn dump_and_page_options() {
    assert_eq!(read("od -A x -t x1z notes.bin"), ["notes.bin"]);
    assert_eq!(read("od -N 16 -j 4 notes.bin"), ["notes.bin"]);
    assert_eq!(read("od -w16 notes.bin"), ["notes.bin"]);
    // `-w 16`: the width for uutils, a file for GNU.
    unknown("od -w 16 notes.bin");
    unknown("od notes.bin +16");
    assert_eq!(read("hexdump -C -n 64 notes.bin"), ["notes.bin"]);
    assert_eq!(
        read("hexdump -f fmt.txt notes.bin"),
        ["notes.bin", "fmt.txt"]
    );
    assert_eq!(read("strings -n 8 notes.bin"), ["notes.bin"]);
    assert_eq!(read("strings -8 notes.bin"), ["notes.bin"]);
    unknown("strings @opts.txt notes.bin");
    assert_eq!(read("nl -b a notes.txt"), ["notes.txt"]);
    assert_eq!(read("tac -s , notes.txt"), ["notes.txt"]);
    assert_eq!(phrase("zcat notes.gz"), "show notes.gz decompressed");
    unknown("zcat -l notes.gz");
    assert_eq!(phrase("less -R notes.txt"), "page through notes.txt");
    assert_eq!(phrase("less -x 4 notes.txt"), "page through notes.txt");
    unknown("less -o log.txt notes.txt");
    unknown("less +F notes.txt");
    unknown("LESSOPEN='|cat %s' less notes.txt");
    assert_eq!(phrase("more +10 notes.txt"), "page through notes.txt");
    assert_eq!(phrase("xxd -l 64 notes.bin"), "dump the bytes of notes.bin");
    assert_eq!(
        phrase("xxd -c16 -s 32 notes.bin"),
        "dump the bytes of notes.bin"
    );
    assert_eq!(
        phrase("xxd -r -p dump.hex out.bin"),
        "turn the hex dump dump.hex back into bytes, save to out.bin"
    );
    unknown("xxd -rp dump.hex");
    unknown("xxd -k notes.bin");
}

// ------------------------------------------------------------------ sed

#[test]
fn sed_options() {
    assert_eq!(phrase("sed -n '2p' notes.txt"), "show line 2 of notes.txt");
    assert_eq!(
        phrase("sed -E 's/a+/b/g' notes.txt"),
        "show notes.txt with `a+` replaced by `b`"
    );
    assert_eq!(
        phrase("sed -i 's/a/b/g' notes.txt"),
        "replace `a` with `b` in notes.txt"
    );
    assert_eq!(
        phrase("sed 's/a/b/g' -i notes.txt"),
        "replace `a` with `b` in notes.txt"
    );
    assert_eq!(
        phrase("sed --in-place -e 's/a/b/g' notes.txt"),
        "replace `a` with `b` in notes.txt"
    );
    // BSD sed's `-i ''`.
    assert_eq!(
        phrase("sed -i '' 's/a/b/g' notes.txt"),
        "replace `a` with `b` in notes.txt"
    );
    // `-l N` takes a value.
    assert_eq!(read("sed -l 80 -n l notes.txt"), ["notes.txt"]);
    assert_eq!(read("sed -f edit.sed notes.txt"), ["notes.txt", "edit.sed"]);
    assert_eq!(
        phrase("sed -f edit.sed notes.txt"),
        "edit notes.txt with the sed script edit.sed"
    );
    unknown("sed -y 's/a/b/' notes.txt");
    unknown("sed --frobnicate 's/a/b/' notes.txt");
}

#[test]
fn sed_backups() {
    // `-i.bak`, and `-in` (the suffix `n`, not `-n`).
    assert_eq!(
        phrase("sed -i.bak 's/a/b/g' notes.txt"),
        "replace `a` with `b` in notes.txt, keeping backups with the suffix `.bak`"
    );
    assert_eq!(
        written("sed -i.bak 's/a/b/g' notes.txt"),
        ["notes.txt", "notes.txt.bak"]
    );
    assert_eq!(
        written("sed -in 's/a/b/g' notes.txt"),
        ["notes.txt", "notes.txtn"]
    );
    assert_eq!(
        written("sed --in-place=.orig 's/a/b/' notes.txt"),
        ["notes.txt", "notes.txt.orig"]
    );
}

#[test]
fn sed_scripts_that_touch_files() {
    unknown("sed -n 'w out.txt' notes.txt");
    unknown("sed 's/a/b/w out.txt' notes.txt");
    unknown("sed '/x/r extra.txt' notes.txt");
    unknown("sed -e '1e date' notes.txt");
    unknown("sed 's/.*/ls/e' notes.txt");
    unknown("sed '/x/{w out.txt\n}' notes.txt");
    unknown("sed -n '/a/,/b/W out.txt' notes.txt");
    unknown("sed '\\%x%w out.txt' notes.txt");
    // Words that only look like them.
    assert_eq!(
        phrase("sed -n \"${n}p\" notes.txt"),
        "transform notes.txt with sed: `${n}p`"
    );
    assert_eq!(
        phrase("sed '\\%/tmp%d' notes.txt"),
        "transform notes.txt with sed: `\\%/tmp%d`"
    );
    assert_eq!(
        phrase("sed '\\|x|a more' notes.txt"),
        "transform notes.txt with sed: `\\|x|a more`"
    );
    assert_eq!(
        phrase("sed '1~2d;$!N' notes.txt"),
        "transform notes.txt with sed: `1~2d;$!N`"
    );
    assert_eq!(
        phrase("sed 's/w/e/g' notes.txt"),
        "show notes.txt with `w` replaced by `e`"
    );
    assert_eq!(
        phrase("sed -n '/err/p' notes.txt"),
        "show the lines matching `err` of notes.txt"
    );
}

// ------------------------------------------------------------------ sort & co

#[test]
fn sort_options() {
    // Values are no files.
    assert_eq!(read("sort -S 1G -T /tmp notes.txt"), ["notes.txt"]);
    assert_eq!(read("sort --parallel 4 notes.txt"), ["notes.txt"]);
    assert_eq!(read("sort -t , -k 2 notes.txt"), ["notes.txt"]);
    assert_eq!(
        phrase("sort -k2 -n notes.txt"),
        "sort notes.txt numerically, by field 2"
    );
    assert_eq!(
        phrase("sort -o out.txt notes.txt"),
        "sort notes.txt, save to out.txt"
    );
    assert_eq!(written("sort notes.txt -o out.txt"), ["out.txt"]);
    assert_eq!(
        phrase("sort -c notes.txt"),
        "check whether notes.txt is sorted"
    );
    assert_eq!(read("sort --files0-from=list.txt"), ["list.txt"]);
    assert_eq!(
        read("sort --random-source=seed.bin -R notes.txt"),
        ["notes.txt", "seed.bin"]
    );
    assert_eq!(
        phrase("sort --numeric notes.txt"),
        "sort notes.txt numerically"
    );
    unknown("sort --compress-program=gzip notes.txt");
    unknown("sort -y notes.txt");
    unknown("sort --ra notes.txt"); // --random-sort, --random-source
}

#[test]
fn uniq_options() {
    assert_eq!(
        phrase("uniq -c notes.txt"),
        "count repeated lines of notes.txt"
    );
    assert_eq!(read("uniq -f 1 notes.txt"), ["notes.txt"]);
    assert_eq!(read("uniq -2 notes.txt"), ["notes.txt"]);
    assert_eq!(written("uniq notes.txt out.txt"), ["out.txt"]);
    assert_eq!(read("uniq -s 3 -w 5 notes.txt out.txt"), ["notes.txt"]);
    // GNU skips characters, uutils reads the file `+1` and writes notes.txt.
    unknown("uniq +1 notes.txt");
    unknown("uniq a.txt b.txt c.txt");
    unknown("uniq -y notes.txt");
}

#[test]
fn cut_tr_wc_options() {
    assert_eq!(
        phrase("cut -d , -f 2 notes.csv"),
        "extract field 2 of notes.csv (split on `,`)"
    );
    assert_eq!(
        read("cut -f1 --output-delimiter , notes.csv"),
        ["notes.csv"]
    );
    unknown("cut -y notes.csv");
    // tr reads the standard input only: its operands are sets.
    assert!(read("tr -d '\\r' < notes.txt").contains(&"notes.txt".to_string()));
    assert_eq!(phrase("tr a-z A-Z"), "convert to upper case");
    assert_eq!(phrase("tr -s x"), "squeeze repeated `x`");
    unknown("tr -y a b");
    assert_eq!(phrase("wc -l notes.txt"), "count lines in notes.txt");
    assert_eq!(
        phrase("wc -l --files0-from=list.txt"),
        "count lines in the files listed in list.txt"
    );
    assert_eq!(read("wc --files0-from list.txt"), ["list.txt"]);
    unknown("wc -y notes.txt");
}

#[test]
fn other_text_tools() {
    assert_eq!(
        phrase("fold -w 40 notes.txt"),
        "wrap the lines of notes.txt at 40 characters"
    );
    assert_eq!(
        phrase("fold -40 notes.txt"),
        "wrap the lines of notes.txt at 40 characters"
    );
    assert_eq!(read("expand -t 4 notes.txt"), ["notes.txt"]);
    assert_eq!(read("paste -d , a.txt b.txt"), ["a.txt", "b.txt"]);
    assert_eq!(read("column -t -s , notes.csv"), ["notes.csv"]);
    unknown("column -n name notes.csv");
    assert_eq!(read("join -t , -1 2 a.csv b.csv"), ["a.csv", "b.csv"]);
    assert_eq!(
        phrase("comm -12 a.txt b.txt"),
        "compare sorted a.txt and b.txt: lines in both"
    );
    assert_eq!(read("diff -U 5 a.txt b.txt"), ["a.txt", "b.txt"]);
    assert_eq!(read("diff -x '*.o' -r a b"), ["a", "b"]);
    assert_eq!(read("diff --label old a.txt b.txt"), ["a.txt", "b.txt"]);
    assert_eq!(
        read("diff --from-file=a.txt b.txt c.txt"),
        ["b.txt", "c.txt", "a.txt"]
    );
    assert_eq!(read("cmp a.bin b.bin 10 20"), ["a.bin", "b.bin"]);
    assert_eq!(read("cmp -n 100 a.bin b.bin"), ["a.bin", "b.bin"]);
    unknown("diff -l a.txt b.txt");
    unknown("diff --frobnicate a.txt b.txt");
    assert_eq!(read("sha256sum -c sums.txt"), ["sums.txt"]);
    assert_eq!(read("b2sum -l 256 notes.txt"), ["notes.txt"]);
    assert_eq!(read("cksum -a sha256 notes.txt"), ["notes.txt"]);
    unknown("md5sum -y notes.txt");
    unknown("rev -y notes.txt");
    unknown("html-to-markdown --frobnicate page.html");
}

// ------------------------------------------------------------------ structured data

#[test]
fn jq_options() {
    assert_eq!(
        phrase("jq -r .name data.json"),
        "query JSON in data.json: `.name` (as plain text)"
    );
    assert_eq!(
        phrase("jq .name data.json -r"),
        "query JSON in data.json: `.name` (as plain text)"
    );
    // `--arg NAME VALUE` takes two words.
    assert_eq!(read("jq --arg k v '.[$k]' data.json"), ["data.json"]);
    assert_eq!(read("jq --indent 4 . data.json"), ["data.json"]);
    assert_eq!(read("jq -L lib '.x' data.json"), ["data.json"]);
    // `--slurpfile NAME FILE` and `--rawfile NAME FILE` read their file.
    assert_eq!(
        read("jq --slurpfile s more.json '.x' data.json"),
        ["data.json", "more.json"]
    );
    assert_eq!(read("jq -n --rawfile t notes.txt '$t'"), ["notes.txt"]);
    // `-f` is a switch: the first operand holds the filter.
    assert_eq!(read("jq -f query.jq data.json"), ["data.json", "query.jq"]);
    assert_eq!(
        phrase("jq -rf query.jq data.json"),
        "query JSON in data.json: `filter from query.jq` (as plain text)"
    );
    // After `--args` the operands are values.
    assert!(read("jq -n '$ARGS' --args a.json b.json").is_empty());
    assert_eq!(read("jq '$ARGS' data.json --args x"), ["data.json"]);
    unknown("jq --raw .x data.json");
    unknown("jq -y .x data.json");
    unknown("jq --run-tests cases.txt");
}

#[test]
fn yq_options() {
    assert_eq!(
        phrase("yq -o json '.a' conf.yaml"),
        "query YAML in conf.yaml: `.a`"
    );
    assert_eq!(read("yq -p xml -o yaml '.a' conf.xml"), ["conf.xml"]);
    assert_eq!(written("yq -i '.a = 1' conf.yaml"), ["conf.yaml"]);
    assert_eq!(written("yq --inplace '.a = 1' conf.yaml"), ["conf.yaml"]);
    // Writes the documents into files (Go yq); slurps (Python yq).
    unknown("yq -s '.name' all.yaml");
    unknown("yq --frobnicate '.a' conf.yaml");
}

#[test]
fn sqlite_options() {
    assert_eq!(
        phrase("sqlite3 -json app.db 'SELECT 1'"),
        "query SQLite app.db: `SELECT 1`"
    );
    assert_eq!(
        phrase("sqlite3 app.db -separator , 'SELECT 1'"),
        "query SQLite app.db: `SELECT 1`"
    );
    assert_eq!(
        phrase("sqlite3 --readonly app.db .tables"),
        "query SQLite app.db: `.tables`"
    );
    assert_eq!(
        read("sqlite3 -nullvalue NULL app.db 'SELECT 1'"),
        ["app.db"]
    );
    // Dot-commands that write files or run programs.
    unknown("sqlite3 app.db '.output out.txt'");
    unknown("sqlite3 app.db '.shell ls'");
    unknown("sqlite3 app.db \".import data.csv t\"");
    unknown("sqlite3 -cmd '.once out.txt' app.db 'SELECT 1'");
    unknown("sqlite3 -init setup.sql app.db");
    unknown("sqlite3 -frobnicate app.db");
}

// ------------------------------------------------------------------ review findings

#[test]
fn short_switches_of_optional_long_values() {
    assert_eq!(read("tail -fn 20 app.log"), ["app.log"]);
    assert_eq!(phrase("tail -fn 20 app.log"), "follow app.log as it grows");
    assert_eq!(read("sort -ck 2 data.txt"), ["data.txt"]);
    // `-S` takes a value in both ods.
    assert_eq!(read("od -S 4 notes.bin"), ["notes.bin"]);
}

/// The sed script reader fails closed: what it can't read by the rules it knows leaves
/// the command unknown.
#[test]
fn sed_scripts_it_cannot_read() {
    unknown("sed '1, 2w out.txt' notes.txt");
    unknown("sed 's/[/]/x/e' notes.txt");
    unknown("sed $'s/a/b\\\\\\nc/e' notes.txt");
    unknown("sed 's/a/b/q' notes.txt");
    unknown("sed '/a/{p' notes.txt");
    unknown("sed 'k' notes.txt");
    // `i` after an address is the insert command: its text is no command.
    assert_eq!(
        phrase("sed '/foo/ie id' notes.txt"),
        "transform notes.txt with sed: `/foo/ie id`"
    );
    assert_eq!(
        phrase("sed '1,3{s/a/b/;p}' notes.txt"),
        "transform notes.txt with sed: `1,3{s/a/b/;p}`"
    );
    assert_eq!(
        phrase("sed -n '0,/re/p' notes.txt"),
        "show notes.txt from line 0 to the line matching `re`"
    );
}

#[test]
fn sed_dynamic_scripts() {
    unknown("sed \"$CMD\" notes.txt");
    unknown("sed \"s/a/b/$F\" notes.txt");
    unknown("sed \"1$X\" notes.txt");
    unknown("sed \"$A\"p notes.txt");
    // Expansions as addresses, numbers, patterns and replacements.
    assert_eq!(read("sed -n \"${A},${B}p\" notes.txt"), ["notes.txt"]);
    assert_eq!(read("sed \"s/$OLD/$NEW/g\" notes.txt"), ["notes.txt"]);
    assert_eq!(read("sed -n \"/$PAT/p\" notes.txt"), ["notes.txt"]);
    // Common shapes: the escaped last line (`\$p` reads `$p`), a line number from
    // `$(…)` with quoted parentheses in it, escaped backticks in a pattern, what
    // `xargs -I` puts in.
    assert_eq!(read("sed -n \"$((n+1)),\\$p\" notes.txt"), ["notes.txt"]);
    assert!(
        shlens::parse("sed -n \"$(grep -n 'f(' notes.txt | cut -d: -f1),+6p\" notes.txt")
            .steps()
            .iter()
            .all(|s| s.op.is_some())
    );
    assert_eq!(
        read("sed -i \"s/\\`\\`\\`a/\\`\\`\\`$lang/\" notes.md"),
        ["notes.md"]
    );
    assert!(
        shlens::parse("seq 3 | xargs -I{} sed -n '{}p' notes.txt").steps()[1]
            .op
            .is_some()
    );
}

#[test]
fn sqlite_dynamic_commands() {
    unknown("sqlite3 -$MODE app.db 'SELECT 1'");
    unknown("xxd -$o notes.bin");
    unknown("less -? notes.txt");
    unknown("sqlite3 app.db \"$CMD\"");
    unknown("sqlite3 -cmd \"$CMD\" app.db 'SELECT 1'");
    unknown("sqlite3 app.db \"SELECT 1;\n$MORE\"");
    assert_eq!(
        phrase("sqlite3 app.db \"SELECT * FROM t WHERE id = $ID\""),
        "query SQLite app.db: `SELECT * FROM t WHERE id = $ID`"
    );
}
