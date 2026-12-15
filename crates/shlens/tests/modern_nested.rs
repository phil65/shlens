//! The commands the modern tools run, as steps of their own: `fd -x` / `-X` (for each
//! found file, as `find -exec`), `hyperfine` (each command and hook in a shell of its
//! own), `watchexec` (its command, by a shell or directly), `just -c` (directly, in the
//! justfile's folder); and `z` / `zi`, after which the directory is not known.

use shlens::{Category, Files};

fn flow(cmd: &str) -> shlens::Flow {
    shlens::parse_with(cmd, Some("/home/me/proj"))
}

fn phrases(cmd: &str) -> Vec<String> {
    flow(cmd).steps().into_iter().map(|s| s.phrase).collect()
}

fn categories(cmd: &str) -> Vec<Option<Category>> {
    flow(cmd)
        .steps()
        .into_iter()
        .map(|s| s.op.map(|o| o.category))
        .collect()
}

fn files(cmd: &str) -> Files {
    flow(cmd).files()
}

/// The `deleted_matching` folders and patterns.
fn deleted_matching(cmd: &str) -> Vec<(String, Vec<String>)> {
    files(cmd)
        .deleted_matching
        .into_iter()
        .map(|m| (m.resolved, m.patterns))
        .collect()
}

/// Only the outer step: no inner flow.
fn alone(cmd: &str) {
    let steps = flow(cmd).steps();
    assert_eq!(steps.len(), 1, "{cmd}: {:?}", phrases(cmd));
}

// ------------------------------------------------------------------ fd

#[test]
fn fd_exec_runs_for_each_found_file() {
    assert_eq!(
        phrases("fd -e log -x rm {}"),
        [
            "find `.log` files under the current folder",
            "delete each found file"
        ]
    );
    assert_eq!(categories("fd -e log -x rm {}")[0], Some(Category::Find));
    // As `find -exec`: what it deletes are the found files.
    assert_eq!(
        deleted_matching("fd -e log -x rm {}"),
        [("/home/me/proj".to_string(), vec!["*.log".to_string()])]
    );
    assert_eq!(
        deleted_matching("find . -name '*.log' -exec rm {} \\;"),
        deleted_matching("fd -e log -x rm {}")
    );
    assert!(files("fd -e log -x rm {}").deleted.is_empty());
    // Without a placeholder the path is added at the end.
    assert_eq!(phrases("fd -e log -x rm")[1], "delete each found file");
    assert_eq!(phrases("fd -e log -X rm")[1], "delete each found file");
    // The views say it runs per found file.
    let f = flow("fd -e log -x rm {}");
    assert!(f.render().contains("for each found file"), "{}", f.render());
    assert!(
        f.mermaid().contains("for each found file"),
        "{}",
        f.mermaid()
    );
    // Several commands, each ended by `;`.
    assert_eq!(
        phrases("fd -e tmp -x touch {} \\; -x rm {} \\; ."),
        [
            "find `.tmp` files under the current folder",
            "create each found file or update its timestamp",
            "delete each found file"
        ]
    );
    // `sh -c` gets the paths as find's does.
    assert_eq!(
        phrases("fd -e log -x sh -c 'rm \"$1\"' _ {}")[1],
        "run in a new shell:"
    );
    // Where it runs: `-C`.
    assert_eq!(
        deleted_matching("fd -C sub -e log -x rm"),
        [("/home/me/proj/sub".to_string(), vec!["*.log".to_string()])]
    );
}

#[test]
fn fd_exec_left_as_text() {
    // The other placeholders name parts of the path: no file shlens can name.
    alone("fd -e jpg -x convert {} {.}.png");
    alone("fd -x mv {} {//}/old");
    // A program only known at runtime, words the shell may split.
    alone("fd -x $CMD");
    alone("fd -x rm *.bak");
    // xargs adds words: the `ls` and the `fd`, nothing inside.
    assert_eq!(phrases("ls | xargs fd x -x rm").len(), 2);
    // `-X` with `-x`: fd refuses it.
    alone("fd -x rm \\; -X rm");
}

// ------------------------------------------------------------------ hyperfine

#[test]
fn hyperfine_commands_are_shell_code() {
    assert_eq!(
        phrases("hyperfine 'make a' 'rm -rf out'"),
        [
            "benchmark `make a` and `rm -rf out`",
            "run `make a`",
            "delete out (with everything inside)"
        ]
    );
    assert_eq!(
        files("hyperfine 'make a' 'rm -rf out'").deleted,
        ["/home/me/proj/out"]
    );
    // Each runs in a shell of its own: the `cd` of one doesn't reach the next.
    assert_eq!(
        files("hyperfine -p 'cd sub' 'rm x'").deleted,
        ["/home/me/proj/x"]
    );
    // Hooks and the reference command.
    assert_eq!(
        phrases("hyperfine --setup 'mkdir -p out' --reference 'cp a b' -p 'rm -f c' 'cp a c'")
            .len(),
        5
    );
    // `-N`: split into words and run directly, the same words when no shell syntax.
    assert_eq!(
        phrases("hyperfine -N 'rm -rf out'")[1],
        "delete out (with everything inside)"
    );
    alone("hyperfine -N 'rm $X'");
    alone("hyperfine -N 'A=1 env'");
    // Parameters stand in the text: it is not the command.
    alone("hyperfine -L f a,b 'rm {f}'");
    // Other shells.
    alone("hyperfine -S fish 'rm x'");
    assert_eq!(phrases("hyperfine -S bash 'rm x'")[1], "delete x");
    alone("hyperfine \"$CMD\"");
}

