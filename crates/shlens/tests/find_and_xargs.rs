//! Which files `find` hands to an action when its expression has `-o` or `-prune`, and
//! what the words `xargs` adds do to a command.

use shlens::Matching;

fn phrases(cmd: &str) -> Vec<String> {
    shlens::parse(cmd)
        .steps()
        .into_iter()
        .map(|s| s.phrase)
        .collect()
}

fn matching(cmd: &str) -> Matching {
    let files = shlens::parse(cmd).files();
    let [m] = files.deleted_matching.as_slice() else {
        panic!("{cmd}: {files:?}");
    };
    m.clone()
}

/// The patterns and conditions of what `cmd` deletes.
#[track_caller]
fn deletes(cmd: &str, patterns: &[&str], conditions: &[&str]) {
    let m = matching(cmd);
    assert_eq!(m.patterns, patterns, "{cmd}");
    assert_eq!(m.conditions, conditions, "{cmd}");
}

#[test]
fn a_pruned_branch_is_skipped() {
    for action in ["-exec rm {} +", "-print0 | xargs -0 rm", "| xargs rm"] {
        for (test, skipped) in [
            ("-name node_modules", "skipping `node_modules`"),
            ("-type d -name node_modules", "skipping `node_modules`"),
            ("-path ./a", "skipping `./a`"),
            ("\\( -name a -o -name b \\)", "skipping `a` and `b`"),
        ] {
            let cmd = format!("find . {test} -prune -o -type f {action}");
            deletes(&cmd, &[], &[skipped]);
        }
    }
    deletes(
        "find . -name a -prune -o -name b -prune -o -name '*.o' -exec rm {} +",
        &["*.o"],
        &["skipping `a` and `b`"],
    );
    assert_eq!(
        phrases("find . -name node_modules -prune -o -type f -print"),
        ["find files under the current folder (skipping `node_modules`)"]
    );
    // With `-depth` nothing is skipped.
    deletes(
        "find . -depth -name a -prune -o -name '*.o' -exec rm {} +",
        &["*.o"],
        &[],
    );
    // Pruned and handed on.
    deletes(
        "find . -name node_modules -prune -exec rm -rf {} +",
        &["node_modules"],
        &[],
    );
    deletes("find . -path ./a -prune -exec rm -rf {} +", &["./a"], &[]);
}

#[test]
fn the_action_gets_the_files_of_its_branch() {
    deletes(
        "find . -name '*.py' -o -name '*.js' -delete",
        &["*.js"],
        &["skipping `*.py`"],
    );
    deletes(
        "find . -name '*.log' -o -type f -delete",
        &[],
        &["skipping `*.log`"],
    );
    deletes(
        "find . -name '*.log' -o -type f -exec rm {} +",
        &[],
        &["skipping `*.log`"],
    );
    // What the other branch leaves is not said: more may match than is deleted.
    deletes("find . -mtime +7 -o -size +1M -delete", &[], &["size +1M"]);
    deletes("find . -name b -delete -o -name c", &["b"], &[]);
    // Each branch with the action.
    deletes(
        "find . -name a -delete -o -name b -delete",
        &["a", "b"],
        &[],
    );
    deletes("find . -name a -delete -o -size +1M -delete", &[], &[]);
    // One name of a list, as before.
    deletes(
        "find . \\( -name a -o -name b \\) -delete",
        &["a", "b"],
        &[],
    );
    deletes(
        "find . ! \\( -name a -o -name b \\) -delete",
        &[],
        &["skipping `a` and `b`"],
    );
}

#[test]
fn an_expression_that_does_not_map_has_no_filter() {
    for cmd in [
        "find . ! \\( -name a -delete \\)",
        "find . \\( -name a -o -size +1M \\) -delete",
        "find . ! \\( -name a -size +1M \\) -delete",
        "find . -name a , -name b -delete",
    ] {
        deletes(cmd, &[], &[]);
        assert_eq!(
            phrases(cmd),
            ["delete files under the current folder"],
            "{cmd}"
        );
    }
    assert_eq!(
        phrases("find . -mtime +7 -o -size +1M"),
        ["find files under the current folder"]
    );
    assert_eq!(
        phrases("find . -name a -o -name b"),
        ["find `a` and `b` files under the current folder"]
    );
}

// ------------------------------------------------------------------ xargs

#[test]
fn a_command_the_added_words_change_has_no_description() {
    for cmd in [
        "git checkout --",
        "git checkout HEAD --",
        "git reset --hard",
        "git tag",
        "git branch",
        "git branch -D",
        "git config --global user.name",
        "git stash drop",
        "git push --force origin",
        "gh repo delete --yes",
        "gh pr merge",
        "docker compose stop",
        "npm install -g",
        "npm run",
        "bash",
        "sh",
        "python3",
        "node",
        "curl -X DELETE",
        "curl -sO",
        "mv a b",
        "cp a b",
        "tar tf o.tgz",
    ] {
        let flow = shlens::parse(&format!("list | xargs {cmd}"));
        let step = &flow.steps()[1];
        assert!(step.op.is_none(), "{cmd}: {}", step.phrase);
        assert_eq!(step.phrase, format!("run `{cmd}`"));
        let files = flow.files();
        assert!(files.read.is_empty() && files.written.is_empty(), "{cmd}");
        // Without xargs, and with a placeholder, it is described.
        assert!(shlens::parse(cmd).steps()[0].op.is_some(), "{cmd}");
    }
    assert_eq!(phrases("ls | xargs git add")[1], "stage each listed file");
    assert_eq!(
        phrases("ls | xargs git rm a")[1],
        "delete a and each listed file and stop tracking them"
    );
    assert_eq!(
        phrases("ls | xargs mv -t d")[1],
        "move each listed file to d"
    );
    assert_eq!(
        phrases("ls | xargs sh -c 'rm \"$@\"' _")[1..],
        ["run in a new shell:", "delete $@"]
    );
    assert_eq!(
        phrases("ls | xargs python3 fix.py")[1],
        "run the Python script fix.py"
    );
}

#[test]
fn a_named_output_file_is_written_whatever_the_added_words_are() {
    for (cmd, read, written) in [
        ("tar czf a.tgz", &[][..], &["a.tgz"][..]),
        ("tar czf a.tgz src", &["src"], &["a.tgz"]),
        ("tar xzf a.tgz -C out", &["a.tgz"], &["out"]),
        ("curl -o out", &[], &["out"]),
        ("curl -o out > log", &[], &["out", "log"]),
        ("wget -O out", &[], &["out"]),
        ("git archive -o a.zip HEAD", &[], &["a.zip"]),
    ] {
        let flow = shlens::parse(&format!("list | xargs {cmd}"));
        let files = flow.files();
        assert_eq!(files.read, read, "{cmd}");
        assert_eq!(files.written, written, "{cmd}");
        let name = cmd.split(" > ").next().unwrap();
        let phrase = &flow.steps()[1].phrase;
        assert!(phrase.starts_with(&format!("run `{name}`")), "{phrase}");
    }
}

#[test]
fn the_added_words_come_after_the_written_ones() {
    assert_eq!(
        phrases("ls | xargs rm -rf a")[1],
        "delete a and each listed file (with everything inside)"
    );
    assert_eq!(
        phrases("ls | xargs cat a")[1],
        "show a and each listed file"
    );
    assert_eq!(
        phrases("xargs -a l rm a"),
        ["delete a and each file listed in l"]
    );
    let files = shlens::parse("find . -name '*.o' | xargs rm a").files();
    assert_eq!(files.deleted, ["a"]);
    assert_eq!(files.deleted_matching[0].patterns, ["*.o"]);
}
