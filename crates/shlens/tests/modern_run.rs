//! Tools that run other commands: `hyperfine` (benchmarks shell command strings),
//! `watchexec` (runs a command on file changes) and `just` (runs recipes from a
//! justfile). The commands they run are named in the phrase (`run_code`); the files they
//! read and write through options are targets.

use shlens::{Category, Step, Target};

/// The last step that is not inside an inner flow (the commands `fd -x`,
/// `hyperfine`, `watchexec`, `just -c` run are steps of their own).
fn step(cmd: &str) -> Step {
    let mut s = shlens::parse_with(cmd, Some("/home/me/proj")).steps();
    s.retain(|s| {
        !s.blocks
            .iter()
            .any(|b| matches!(b, shlens::Block::Inner { .. }))
    });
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

// ------------------------------------------------------------------ hyperfine

#[test]
fn hyperfine_benchmarks_commands() {
    assert_eq!(phrase("hyperfine 'cargo build'"), "benchmark `cargo build`");
    assert_eq!(category("hyperfine 'cargo build'"), Some(Category::RunCode));
    assert_eq!(
        phrase("hyperfine -w 3 -r 10 'rg foo' 'grep -r foo .'"),
        "benchmark `rg foo` and `grep -r foo .` (10 runs, 3 warmup runs)"
    );
    assert_eq!(
        phrase("hyperfine -p 'make clean' 'make'"),
        "benchmark `make`, running `make clean` before each run"
    );
    assert_eq!(
        phrase("hyperfine --setup 'cargo build' --cleanup 'rm -f x' './target/debug/app'"),
        "benchmark `./target/debug/app`, running `cargo build` before each benchmark and `rm -f x` after it"
    );
    assert_eq!(
        phrase("hyperfine -P t 1 5 'sleep {t}'"),
        "benchmark `sleep {t}` for `t` from 1 to 5"
    );
    assert_eq!(
        phrase("hyperfine -L v a,b -N 'echo {v}'"),
        "benchmark `echo {v}` for `v` in `a,b`"
    );
    assert_eq!(
        phrase("hyperfine --reference 'old' 'new'"),
        "benchmark `new` against `old`"
    );
    // Results written to files.
    assert_eq!(
        phrase("hyperfine --export-json r.json --export-markdown r.md 'ls'"),
        "benchmark `ls`, write the results to r.json and r.md"
    );
    assert_eq!(
        outputs("hyperfine --export-json r.json 'ls'"),
        ["<stdout>", "/home/me/proj/r.json"]
    );
    // The output of the commands to a file, their input from one.
    assert_eq!(
        outputs("hyperfine --output=./out.log ls"),
        ["<stdout>", "/home/me/proj/out.log"]
    );
    assert_eq!(outputs("hyperfine --output=null ls"), ["<stdout>"]);
    assert_eq!(
        inputs("hyperfine --input data.txt 'wc -l'"),
        ["/home/me/proj/data.txt"]
    );
    unknown("hyperfine --output=out.log ls");
    unknown("hyperfine");
    unknown("hyperfine --bogus ls");
    unknown("hyperfine -P t 1 ls");
    unknown("hyperfine *.sh");
    assert_eq!(phrase("hyperfine --version"), "print the hyperfine version");
}

// ------------------------------------------------------------------ watchexec

#[test]
fn watchexec_runs_on_changes() {
    assert_eq!(
        phrase("watchexec cargo test"),
        "run `cargo test` each time a file under the current folder changes"
    );
    assert_eq!(category("watchexec cargo test"), Some(Category::RunCode));
    assert_eq!(
        phrase("watchexec -w src -e rs,toml -r cargo run"),
        "run `cargo run` each time a `.rs` or `.toml` file under src changes (restarting it)"
    );
    assert_eq!(
        inputs("watchexec -w src -w tests make"),
        ["/home/me/proj/src", "/home/me/proj/tests"]
    );
    assert_eq!(inputs("watchexec make"), ["/home/me/proj"]);
    // Everything after the first operand is the command, options too.
    assert_eq!(
        phrase("watchexec -r ls -la"),
        "run `ls -la` each time a file under the current folder changes (restarting it)"
    );
    assert_eq!(
        phrase("watchexec -- npm test -- --watch=false"),
        "run `npm test -- --watch=false` each time a file under the current folder changes"
    );
    assert_eq!(
        phrase("watchexec 'cargo test && echo ok'"),
        "run `cargo test && echo ok` each time a file under the current folder changes"
    );
    // An optional value takes the next word when it is no option (and must fit).
    assert_eq!(
        phrase("watchexec -c clear make"),
        "run `make` each time a file under the current folder changes"
    );
    // `-c make` is an invalid mode for `--clear`.
    unknown("watchexec -c make");
    unknown("watchexec -c ls -la");
    assert_eq!(
        outputs("watchexec --log-file wx.log make"),
        ["/home/me/proj/wx.log"]
    );
    assert_eq!(
        phrase("watchexec --workdir sub make"),
        "run `make` in sub each time a file under the current folder changes"
    );
    assert_eq!(phrase("watchexec -1 make"), "run `make` once, then stop");
    assert_eq!(
        inputs("watchexec --ignore-file .wxignore make"),
        ["/home/me/proj/.wxignore", "/home/me/proj"]
    );
    unknown("watchexec");
    unknown("watchexec --bogus make");
    unknown("WATCHEXEC_FILTER_FILES=f watchexec make");
}

// ------------------------------------------------------------------ just

#[test]
fn just_runs_recipes() {
    assert_eq!(phrase("just"), "run the default recipe of the justfile");
    assert_eq!(
        phrase("just build"),
        "run the recipe `build` of the justfile"
    );
    assert_eq!(
        phrase("just test unit -v"),
        "run `test unit -v` from the justfile"
    );
    assert_eq!(category("just build"), Some(Category::RunCode));
    assert_eq!(
        phrase("just --justfile ci.just lint"),
        "run the recipe `lint` of ci.just"
    );
    assert_eq!(inputs("just -f ci.just lint"), ["/home/me/proj/ci.just"]);
    assert_eq!(
        phrase("just -d sub build"),
        "run the recipe `build` of the justfile, in sub"
    );
    assert_eq!(
        phrase("just mode=release build"),
        "run the recipe `build` of the justfile with `mode=release`"
    );
    assert_eq!(
        phrase("just --set mode release build"),
        "run the recipe `build` of the justfile with `mode=release`"
    );
    assert_eq!(
        phrase("just -n build"),
        "show what the recipe `build` of the justfile would run"
    );
    assert_eq!(category("just -n build"), Some(Category::Other));
    assert_eq!(
        phrase("just -c 'cargo test'"),
        "run `cargo test` with the environment of the justfile"
    );
    assert_eq!(
        phrase("just --choose"),
        "choose recipes of the justfile to run"
    );
    // Options after the first recipe are the recipe's arguments.
    assert_eq!(
        phrase("just build --bogus"),
        "run `build --bogus` from the justfile"
    );
    unknown("just --bogus");
    unknown("JUST_JUSTFILE=x.just just build");
}

#[test]
fn just_reads_and_writes_the_justfile() {
    assert_eq!(phrase("just --list"), "list the recipes of the justfile");
    assert_eq!(category("just --list"), Some(Category::Print));
    assert_eq!(
        phrase("just -l tools"),
        "list the recipes of the module `tools` of the justfile"
    );
    assert_eq!(
        phrase("just --summary"),
        "list the recipe names of the justfile"
    );
    assert_eq!(
        phrase("just -s build"),
        "show the recipe `build` of the justfile"
    );
    assert_eq!(phrase("just --dump"), "print the justfile");
    assert_eq!(
        phrase("just --variables"),
        "list the variables of the justfile"
    );
    // Evaluating runs the backticks of the justfile.
    assert_eq!(
        phrase("just --evaluate"),
        "evaluate the variables of the justfile (running its backticks)"
    );
    assert_eq!(
        phrase("just --evaluate version"),
        "evaluate the variable `version` of the justfile (running its backticks)"
    );
    assert_eq!(category("just --evaluate version"), Some(Category::RunCode));
    assert_eq!(phrase("just --fmt"), "format the justfile");
    assert_eq!(category("just --fmt"), Some(Category::Edit));
    assert_eq!(outputs("just --fmt -f ci.just"), ["/home/me/proj/ci.just"]);
    assert_eq!(
        phrase("just --fmt --check"),
        "check the formatting of the justfile"
    );
    assert_eq!(category("just --fmt --check"), Some(Category::Other));
    assert_eq!(phrase("just --init"), "create a justfile");
    assert_eq!(category("just --init"), Some(Category::Write));
    assert_eq!(phrase("just --edit"), "open the justfile in an editor");
    assert_eq!(category("just --edit"), Some(Category::Edit));
    assert_eq!(
        phrase("just --completions zsh"),
        "print the zsh completion script of `just`"
    );
    assert_eq!(phrase("just --version"), "print the just version");
    unknown("just --list --fmt");
}
