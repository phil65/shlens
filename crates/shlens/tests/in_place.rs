//! Commands that change the files they are given: `sed -n -i`, perl and ruby with `-i`,
//! SQL for sqlite3.

use shlens::Category;

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn read(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().read
}

fn written(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().written
}

// ------------------------------------------------------------------ sed

#[test]
fn quiet_sed_in_place_keeps_only_what_it_prints() {
    for (cmd, expected) in [
        (
            "sed -n -i '1,5p' app.log",
            "keep only lines 1–5 of app.log (deleting the rest)",
        ),
        (
            "sed -ni '/keep/p' f",
            "keep only the lines matching `keep` of f (deleting the rest)",
        ),
        (
            "sed -n -i.bak '1p' f",
            "keep only line 1 of f (deleting the rest), keeping backups with the suffix `.bak`",
        ),
        (
            "sed -n -i '/a/,/b/p' f",
            "keep only the lines from the line matching `a` to the line matching `b` of f (deleting the rest)",
        ),
        (
            "sed -n -i 's/a/b/p' f",
            "replace `a` with `b` in f (first match per line), keeping only the changed lines",
        ),
        ("sed -n -i s/a/b/ f", "empty f with sed: `s/a/b/`"),
        ("sed -n -i /a/d f", "empty f with sed: `/a/d`"),
        (
            "sed -n -i -e 1p -e 3p f",
            "edit f with sed: `1p …`, keeping only the lines it prints",
        ),
        // Without one of the two.
        ("sed -n 1,5p f", "show lines 1–5 of f"),
        (
            "sed -i s/a/b/ f",
            "replace `a` with `b` in f (first match per line)",
        ),
    ] {
        assert_eq!(phrase(cmd), expected);
    }
    let cmd = "sed -n -i '1,5p' app.log";
    assert_eq!(step(cmd).short, "keep only lines 1–5");
    assert_eq!(step(cmd).op.unwrap().category, Category::Edit);
    assert_eq!(written(cmd), ["app.log"]);
    let flow = shlens::parse("find . -name '*.log' -exec sed -n -i 1,5p {} \\;");
    let phrases: Vec<String> = flow.steps().into_iter().map(|s| s.phrase).collect();
    assert!(
        phrases
            .iter()
            .any(|p| p.contains("keep only lines 1–5 of each found file")),
        "{phrases:?}"
    );
}

// ------------------------------------------------------------------ perl and ruby

#[test]
fn perl_and_ruby_name_the_files_they_edit() {
    let cmd = "perl -pi -e 's/a/b/' f g";
    assert_eq!(phrase(cmd), "edit f and g in place with Perl: `s/a/b/`");
    assert_eq!(read(cmd), ["f", "g"]);
    assert_eq!(written(cmd), ["f", "g"]);
    let cmd = "perl -i.bak -ne 'print if /x/' f";
    assert_eq!(
        phrase(cmd),
        "edit f in place with Perl: `print if /x/`, keeping backups with the suffix `.bak`"
    );
    assert_eq!(written(cmd), ["f", "f.bak"]);
    for cmd in [
        "ruby -i -pe '$_.upcase!' f",
        "ruby -i -p -e '$_.upcase!' -- f",
        "ruby -rjson -I lib -i -pe'$_.upcase!' f",
    ] {
        assert_eq!(
            phrase(cmd),
            "edit f in place with Ruby: `$_.upcase!`",
            "{cmd}"
        );
        assert_eq!(written(cmd), ["f"], "{cmd}");
    }
    let cmd = "perl -i -p fix.pl f";
    assert_eq!(phrase(cmd), "edit f in place with the Perl script fix.pl");
    assert_eq!(read(cmd), ["fix.pl", "f"]);
    assert_eq!(written(cmd), ["f"]);
    let steps = shlens::parse("find . -name '*.py' | xargs perl -pi -e 's/a/b/'").steps();
    assert_eq!(
        steps[1].phrase,
        "edit each listed file in place with Perl: `s/a/b/`"
    );
}

#[test]
fn code_over_lines_reads_its_files() {
    let cmd = "perl -pe 's/a/b/' f";
    assert_eq!(phrase(cmd), "run Perl on f: `s/a/b/`");
    assert_eq!(read(cmd), ["f"]);
    assert!(written(cmd).is_empty());
    assert_eq!(phrase("ls | perl -ne 'print'"), "list the current folder");
    // Without -n, -p or -i the words are arguments.
    let cmd = "perl -e 'print 1' f";
    assert_eq!(phrase(cmd), "run Perl: `print 1`");
    assert!(read(cmd).is_empty());
}

// ------------------------------------------------------------------ sqlite3

#[test]
fn sql_that_changes_the_database_writes_it() {
    for sql in [
        "delete from users",
        "select 1; delete from t",
        "with x as (select 1) delete from t",
        " -- select\ndrop table t",
        "/* select */ update t set a = 1",
        "pragma user_version = 3",
        "pragma user_version(3)",
        "vacuum",
        "select writefile('f', 'x')",
        ".tables\ndrop table t;",
    ] {
        let cmd = format!("sqlite3 app.db \"{sql}\"");
        let s = step(&cmd);
        assert!(
            s.phrase.starts_with("run SQL on SQLite app.db: "),
            "{}",
            s.phrase
        );
        assert_eq!(s.op.unwrap().category, Category::Edit, "{sql}");
        assert_eq!(written(&cmd), ["app.db"], "{sql}");
        let cmd = format!("sqlite3 -readonly app.db \"{sql}\"");
        assert!(written(&cmd).is_empty(), "{sql}");
    }
    for sql in [
        "select 1; select 2;",
        "select ';delete from t', \"drop\" from t",
        "with x as (select replace(a, 'b', 'c') from t) select * from x",
        "explain delete from t",
        "values (1)",
        "pragma table_info(t)",
        "pragma main.user_version",
        ".schema t",
        ".mode csv\nselect 1; -- delete from t",
    ] {
        let cmd = format!("sqlite3 app.db \"{sql}\"").replace("\"drop\"", "[drop]");
        let s = step(&cmd);
        assert!(
            s.phrase.starts_with("query SQLite app.db: "),
            "{}",
            s.phrase
        );
        assert_eq!(s.op.unwrap().category, Category::Query, "{sql}");
        assert!(written(&cmd).is_empty(), "{sql}");
    }
    assert!(written("sqlite3 :memory: 'create table t(x)'").is_empty());
}

#[test]
fn all_sql_is_shown() {
    assert_eq!(
        phrase("sqlite3 app.db 'select 1' 'drop table t'"),
        "run SQL on SQLite app.db: `select 1` and `drop table t`"
    );
    assert_eq!(
        phrase("sqlite3 -cmd 'delete from t' app.db 'select 1'"),
        "run SQL on SQLite app.db: `delete from t` and `select 1`"
    );
    let cmd = "sqlite3 app.db < f.sql";
    assert_eq!(phrase(cmd), "run the SQL from f.sql on SQLite app.db");
    assert_eq!(read(cmd), ["app.db", "f.sql"]);
    assert_eq!(written(cmd), ["app.db"]);
    assert_eq!(
        shlens::parse("cat f.sql | sqlite3 -cmd .bail app.db").steps()[1].phrase,
        "run `.bail` and the SQL from the input on SQLite app.db"
    );
    assert_eq!(phrase("sqlite3 app.db"), "open SQLite app.db");
    assert!(
        shlens::parse("cat f.sql | xargs sqlite3 app.db").steps()[1]
            .op
            .is_none()
    );
}
