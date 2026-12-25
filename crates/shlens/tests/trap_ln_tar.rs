//! Regression tests for `trap` (remaining part of #14), single-operand `ln`,
//! and `tar --one-top-level` (remaining parts of #15).

use shlens::{Category, Files, parse_with};

fn step(cmd: &str) -> shlens::Step {
    let steps = parse_with(cmd, Some("/w")).steps();
    assert_eq!(steps.len(), 1, "expected one step for {cmd:?}");
    steps.into_iter().next().unwrap()
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn files(cmd: &str) -> Files {
    parse_with(cmd, Some("/w")).files()
}

fn unknown(cmd: &str) {
    assert!(
        category(cmd).is_none(),
        "expected {cmd:?} to be unknown, got {:?} ({})",
        category(cmd),
        phrase(cmd)
    );
}

#[test]
fn trap_describes_action_reset_ignore_and_listing() {
    assert_eq!(
        phrase("trap 'rm -rf build' EXIT"),
        "run `rm -rf build` on EXIT"
    );
    assert_eq!(
        category("trap 'rm -rf build' EXIT"),
        Some(Category::RunCode)
    );

    assert_eq!(
        phrase("trap 'cleanup' INT TERM"),
        "run `cleanup` on INT and TERM"
    );

    assert_eq!(phrase("trap - EXIT"), "reset the handler of EXIT");
    assert_eq!(
        phrase("trap - INT TERM"),
        "reset the handlers of INT and TERM"
    );
    assert_eq!(phrase("trap EXIT"), "reset the handler of EXIT");
    assert_eq!(phrase("trap 2 15"), "reset the handlers of 2 and 15");

    assert_eq!(phrase("trap '' INT"), "ignore INT");
    assert_eq!(phrase("trap '' INT TERM"), "ignore INT and TERM");

    assert_eq!(phrase("trap -p"), "list the signal handlers");
    assert_eq!(category("trap -p"), Some(Category::Print));
    assert_eq!(phrase("trap"), "list the signal handlers");
    assert_eq!(category("trap"), Some(Category::Print));
    assert_eq!(phrase("trap -p EXIT"), "list the signal handler of EXIT");
    assert_eq!(phrase("trap -l"), "list the signal names");
    assert_eq!(category("trap -l"), Some(Category::Print));

    unknown("trap -z EXIT");
}

#[test]
fn ln_single_operand_lists_created_link_as_written() {
    assert_eq!(files("ln -s ../a").written, ["/w/a"]);
    assert_eq!(files("ln ../a").written, ["/w/a"]);
    assert_eq!(files("ln -s /usr/local/bin/tool").written, ["/w/tool"]);
    assert_eq!(files("ln -s ../dir/").written, ["/w/dir"]);
}

#[test]
fn tar_one_top_level_names_destination_dir() {
    assert_eq!(
        phrase("tar xf a.tar --one-top-level=d"),
        "unpack a.tar into d"
    );
    assert_eq!(files("tar xf a.tar --one-top-level=d").written, ["/w/d"]);

    assert_eq!(
        phrase("tar xf a.tar -C out --one-top-level=d"),
        "unpack a.tar into out/d"
    );
    assert_eq!(
        files("tar xf a.tar -C out --one-top-level=d").written,
        ["/w/out/d"]
    );

    assert_eq!(
        phrase("tar xzf release.tar.gz --one-top-level"),
        "unpack release.tar.gz into release"
    );
    assert_eq!(
        files("tar xzf release.tar.gz --one-top-level").written,
        ["/w/release"]
    );
}

// ------------------------------------------------------------------ review

/// A wrong name is worse than none.
#[test]
fn ln_names_no_link_it_does_not_know() {
    for cmd in ["ln -s \"$X\"", "ln -s ~", "ln -s \"$D/$N\""] {
        assert!(files(cmd).written.is_empty(), "{cmd}: {:?}", files(cmd));
    }
    assert_eq!(files("ln -s \"$D/a\"").written, ["/w/a"]);
    let listed = shlens::parse("ls | xargs ln -s x").files();
    assert!(listed.written.is_empty(), "{listed:?}");
}

#[test]
fn tar_deduces_the_folder_from_a_suffix_only() {
    assert_eq!(files("tar xf a.taz --one-top-level").written, ["/w/a"]);
    assert_eq!(files("tar xf a.gz --one-top-level").written, ["/w/a"]);
    assert!(
        !files("tar xf a --one-top-level")
            .written
            .contains(&"/w/a".to_string())
    );
}
