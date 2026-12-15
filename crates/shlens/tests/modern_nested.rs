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

// ------------------------------------------------------------------ watchexec

#[test]
fn watchexec_runs_its_command() {
    assert_eq!(
        phrases("watchexec -w src -- rm -rf build"),
        [
            "run `rm -rf build` each time a file under src changes",
            "delete build (with everything inside)"
        ]
    );
    assert_eq!(
        files("watchexec -w src -- rm -rf build").deleted,
        ["/home/me/proj/build"]
    );
    // The words are joined with blanks and the shell reads the text.
    assert_eq!(
        phrases("watchexec 'cargo test && rm x'"),
        [
            "run `cargo test && rm x` each time a file under the current folder changes",
            "run the tests",
            "delete x"
        ]
    );
    assert_eq!(phrases("watchexec -- printf '%s|' wc").len(), 3);
    // Without a shell the words run as they are.
    assert_eq!(
        files("watchexec -n -- rm -rf 'a b'").deleted,
        ["/home/me/proj/a b"]
    );
    assert_eq!(
        files("watchexec --workdir sub rm x").deleted,
        ["/home/me/proj/sub/x"]
    );
    assert_eq!(phrases("watchexec --shell bash rm x")[1], "delete x");
    // `-n` with one word: the program's name, blanks and all.
    alone("watchexec -n 'rm x'");
    // A `$SHELL` set for it may be any shell.
    alone("SHELL=/usr/bin/fish watchexec rm x");
    alone("watchexec --shell fish rm x");
    alone("watchexec -- rm *.log");
    alone("watchexec $CMD");
}

// ------------------------------------------------------------------ just -c

#[test]
fn just_command_runs_directly() {
    assert_eq!(
        phrases("just -c rm -rf build"),
        [
            "run `rm -rf build` with the environment of the justfile",
            "delete build (with everything inside)"
        ]
    );
    // In the justfile's folder: `-d`, the folder of `-f`, else not known.
    assert_eq!(
        files("just -d sub -c rm x").deleted,
        ["/home/me/proj/sub/x"]
    );
    assert_eq!(
        files("just -f ci/justfile -c rm x").deleted,
        ["/home/me/proj/ci/x"]
    );
    assert_eq!(files("just -c rm x").deleted, ["$PWD/x"]);
    // One word is one program name.
    alone("just -c 'rm -rf build'");
    // With the justfile's shell, which the justfile names.
    alone("just --shell-command -c 'rm x'");
}

// ------------------------------------------------------------------ z, zi

#[test]
fn z_leaves_the_directory_unknown() {
    assert_eq!(files("z proj && rm -rf build").deleted, ["$PWD/build"]);
    assert_eq!(files("zi && rm -rf build").deleted, ["$PWD/build"]);
    assert_eq!(files("z foo bar && rm x").deleted, ["$PWD/x"]);
    // What zoxide's function does without asking the database: a plain `cd`.
    assert_eq!(files("z && rm x").deleted, ["~/x"]);
    assert_eq!(files("z .. && rm x").deleted, ["/home/me/x"]);
    assert_eq!(files("z -- sub && rm x").deleted, ["/home/me/proj/sub/x"]);
    assert_eq!(files("cd a && z - && rm x").deleted, ["/home/me/proj/x"]);
    assert_eq!(phrases("z -- sub")[0], "go to sub");
    assert_eq!(phrases("z ..")[0], "go to ..");
    // `zoxide` itself changes nothing; a subshell keeps its directory.
    assert_eq!(
        files("zoxide query proj && rm x").deleted,
        ["/home/me/proj/x"]
    );
    assert_eq!(files("(z proj); rm x").deleted, ["/home/me/proj/x"]);
    // Behind a wrapper it is a program of that name, not the function.
    assert_eq!(files("sudo z proj && rm x").deleted, ["/home/me/proj/x"]);
    assert_eq!(files("command z proj && rm x").deleted, ["/home/me/proj/x"]);
    // `cd -- -` goes back too: not to a folder named `-`.
    assert_eq!(files("z -- - && rm x").deleted, ["$PWD/x"]);
    // The names of `--cmd`, once the flow sets them up.
    assert_eq!(
        files("eval \"$(zoxide init --cmd j bash)\" && j proj && rm x").deleted,
        ["$PWD/x"]
    );
    assert_eq!(
        files("eval \"$(zoxide init --cmd j bash)\" && ji && rm x").deleted,
        ["$PWD/x"]
    );
    assert_eq!(files("j proj && rm x").deleted, ["/home/me/proj/x"]);
}
