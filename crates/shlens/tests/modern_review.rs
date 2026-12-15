//! Review findings for the modern tools, each checked against the binaries: configuration
//! that can name a pager or program, info modes that page, editors from the environment,
//! words only known at runtime where a subcommand or the method stands, words `xargs`
//! appends, files written without a name on the command line, options given once per
//! command.

use shlens::{Category, Step, Target};

fn step(cmd: &str) -> Step {
    let mut s = shlens::parse_with(cmd, Some("/home/me/proj")).steps();
    s.pop().expect(cmd)
}

/// The first step: the tool itself, before the commands it runs (`hyperfine`,
/// `watchexec`), which are steps of their own.
fn tool(cmd: &str) -> Step {
    shlens::parse_with(cmd, Some("/home/me/proj"))
        .steps()
        .remove(0)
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

// 1, 2: configuration that can name a pager (checked with a marker pager).

#[test]
fn configs_that_can_name_a_pager() {
    // `delta --config FILE`: a gitconfig whose `[delta] pager` runs.
    unknown("delta --config my.gitconfig a b");
    // The config folders bat, delta, procs, rga and xh read theirs from.
    for tool in [
        "bat a.txt",
        "delta a b",
        "procs",
        "rga foo .",
        "xh -I example.com",
    ] {
        unknown(&format!("XDG_CONFIG_HOME=cfg {tool}"));
        unknown(&format!("HOME=/tmp/h {tool}"));
    }
    // git-delta does not read `GIT_PAGER` (checked: the marker never ran).
    assert_eq!(category("GIT_PAGER=x delta a b"), Some(Category::Compare));
    // procs: a config file has `[pager] command`.
    unknown("procs --load-config p.toml");
}

// 3: bat's language and theme lists and `--diagnostic` page; delta's modes don't.

#[test]
fn info_modes_that_page() {
    assert_eq!(
        category("bat --list-themes --pager 'less -R'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        phrase("bat --list-languages --pager 'less -R'"),
        "list the languages of `bat`, paged with `less -R`"
    );
    assert_eq!(
        category("bat --diagnostic --pager 'less -R'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("bat --list-themes --pager 'less -R' --paging=never"),
        Some(Category::Print)
    );
    assert_eq!(
        category("bat --config-file --pager 'less -R'"),
        Some(Category::Print)
    );
    assert_eq!(
        category("delta --show-themes --pager 'less -R'"),
        Some(Category::Print)
    );
}

// 4: an editor from the environment; just's dry run evaluates nothing (checked).

#[test]
fn editors_from_the_environment() {
    unknown("VISUAL=vim just --edit");
    unknown("EDITOR='code -w' just --edit");
    unknown("EDITOR=vim ast-grep -p a -i src");
    assert_eq!(category("just --edit"), Some(Category::Edit));
    assert_eq!(category("just -n build"), Some(Category::Other));
}

// 5: xh's method.

#[test]
fn xh_method_only_known_at_runtime() {
    unknown("xh -I \"$method\" https://api.example.com/users/1");
    unknown("xh -I $M api.example.com a=1");
    // One word only known at runtime is the URL.
    assert_eq!(phrase("xh -I \"$URL\""), "fetch $URL");
    // xh's own rule: a first word of letters before another is the method.
    assert_eq!(
        phrase("xh -I localhost a=1"),
        "send a LOCALHOST request to a=1"
    );
}

// 6: subcommands only known at runtime, and `--` before them.

#[test]
fn subcommand_words() {
    unknown("dua \"$mode\"");
    unknown("dua {i,src}");
    unknown("dua -A $m src");
    assert_eq!(
        phrase("dua -- interactive"),
        "show the disk usage of interactive"
    );
    unknown("ouch -- compress a out.zip");
    // `bat cache --acknowledgements` builds a file.
    unknown("bat \"$F\" --acknowledgements");
    unknown("delta {blame,a} b");
}

// 7: words xargs appends, and the placeholder of `find -exec` / `xargs -I`.

#[test]
fn appended_words() {
    assert_eq!(
        phrase("ls | xargs fd main"),
        "find files matching `main` under each listed file"
    );
    assert_eq!(inputs("ls | xargs fd main"), ["<stdin>"]);
    unknown("ls | xargs fd main -x rm");
    unknown("find . -exec fd {} src \\;");
    unknown("find . -name '*.txt' -exec sd {} x a.txt \\;");
    unknown("ls | xargs procs");
    unknown("ls | xargs delta");
    unknown("ls | xargs zoxide query");
    unknown("ls | xargs rip -u");
    assert_eq!(inputs("ls | xargs eza -l"), ["<stdin>"]);
    assert_eq!(inputs("ls | xargs lsd"), ["<stdin>"]);
}

// 8: xh's download.

#[test]
fn xh_writes() {
    assert_eq!(
        phrase("xh -d example.com/f.zip"),
        "send a request to example.com/f.zip (a POST of the input, unless it is a terminal), save the body to a file in the current folder"
    );
    assert_eq!(outputs("xh -d example.com/f.zip"), ["/home/me/proj"]);
    assert_eq!(outputs("xh -I -d example.com/f.zip"), ["/home/me/proj"]);
    assert_eq!(
        outputs("xh --offline -o req.txt example.com"),
        ["/home/me/proj/req.txt"]
    );
    assert_eq!(
        phrase("xh --offline -o req.txt example.com"),
        "write the GET request to example.com to req.txt without sending it"
    );
}

// 9: watchexec's log file.

#[test]
fn watchexec_log_files() {
    assert_eq!(
        outputs("watchexec --only-emit-events --log-file=ev.log"),
        ["<stdout>", "/home/me/proj/ev.log"]
    );
    // Without a path: a file in the current folder.
    assert_eq!(
        names(tool("watchexec --log-file -- make").op.unwrap().outputs),
        ["/home/me/proj"]
    );
}

// 10: options given once per command.

#[test]
fn hyperfine_per_command_options() {
    assert_eq!(
        tool("hyperfine -p 'make clean' -p 'true' a b").phrase,
        "benchmark `a` and `b`, running `make clean` and `true` before each run"
    );
    assert_eq!(
        tool("hyperfine -C 'rm x' -C 'rm y' a b").phrase,
        "benchmark `a` and `b`, running `rm x` and `rm y` after each run"
    );
    assert_eq!(
        names(
            tool("hyperfine --output ./a.log --output null a b")
                .op
                .unwrap()
                .outputs
        ),
        ["<stdout>", "/home/me/proj/a.log"]
    );
    unknown("hyperfine --output ./a.log --output bad a b");
}
