//! Parser gaps: redirects of blocks, nested code and quoted words (each checked against
//! bash 5.3).

use shlens::Files;

fn files(cmd: &str) -> Files {
    shlens::parse(cmd).files()
}

fn files_in(cmd: &str, cwd: &str) -> Files {
    shlens::parse_with(cmd, Some(cwd)).files()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

// ------------------------------------------------ a block with several redirects

#[test]
fn a_block_with_two_output_redirects_creates_both_files() {
    // bash opens (and empties) f, then g, and the block writes to g.
    for cmd in [
        "{ a; } > f > g",
        "( a ) > f > g",
        "for i in 1 2; do a; done > f > g",
        "while read l; do a; done > f > g",
        "if a; then b; fi > f >> g",
        "case x in x) a;; esac > f > g",
        "{ a; b; } > f > g",
    ] {
        let f = files(cmd);
        assert_eq!(sorted(f.written), ["f", "g"], "{cmd}");
        assert!(f.read.is_empty(), "{cmd}");
    }
}

#[test]
fn a_block_with_input_output_and_errors_lists_each() {
    let f = files("{ a; } < notes.txt > out.txt 2> err.txt");
    assert_eq!(f.read, ["notes.txt"]);
    assert_eq!(sorted(f.written), ["err.txt", "out.txt"]);
    let f = files("{ a; } > out.txt 2> err.txt 2> err2.txt");
    assert_eq!(sorted(f.written), ["err.txt", "err2.txt", "out.txt"]);
}

#[test]
fn a_block_whose_output_goes_nowhere_still_creates_its_files() {
    let f = files("{ a; } > f > /dev/null");
    assert_eq!(f.written, ["f"]);
    let steps = shlens::parse("{ a; } > f > /dev/null").steps();
    assert!(steps[0].op.is_some());
}

#[test]
fn a_block_that_deletes_keeps_what_it_deletes_apart() {
    let f = files("{ rm old.txt; } > f > g");
    assert_eq!(f.deleted, ["old.txt"]);
    assert_eq!(sorted(f.written), ["f", "g"]);
}

#[test]
fn the_steps_of_a_block_say_where_the_output_goes() {
    let steps = shlens::parse("{ a; b; } > f > g").steps();
    let phrases: Vec<&str> = steps.iter().map(|s| s.phrase.as_str()).collect();
    assert_eq!(phrases, ["run `a`, save to g", "run `b`, save to g"]);
}

#[test]
fn nested_blocks_with_several_redirects() {
    let f = files("{ { a; } > f > g; } > h > i");
    assert_eq!(sorted(f.written), ["f", "g", "h", "i"]);
}

// ------------------------------------------------ outer redirects and an inner `cd`

#[test]
fn the_redirect_of_a_nested_shell_is_opened_before_its_cd() {
    for cmd in [
        "sh -c 'cd /x && ls' > out.txt",
        "bash -c 'cd /x && ls' > out.txt",
        "( cd /x && ls ) > out.txt",
        "{ cd /x; ls; } > out.txt",
        "{ cd /x && ls; } > out.txt",
        "if cd /x; then ls; fi > out.txt",
        "while cd /x; do ls; done > out.txt",
        "for d in a; do cd /x; ls; done > out.txt",
        "xargs sh -c 'cd /x && ls' > out.txt",
        "timeout 5 sh -c 'cd /x && ls' > out.txt",
        "eval 'cd /x && ls' > out.txt",
        "find . -exec sh -c 'cd /x && ls' \\; > out.txt",
        "ssh web1 'cd /x && ls' > out.txt",
    ] {
        let f = files_in(cmd, "/w");
        assert_eq!(f.written, ["/w/out.txt"], "{cmd}");
    }
}

#[test]
fn the_redirect_of_a_block_is_opened_where_the_block_starts() {
    let f = files_in("cd build && { cd /x; ls; } > out.txt", "/w");
    assert_eq!(f.written, ["/w/build/out.txt"]);
    let f = files_in("{ cd /x; ls; } > out.txt; cat out.txt", "/w");
    assert_eq!(f.written, ["/w/out.txt"]);
    assert_eq!(f.read, ["/x/out.txt"]);
}

#[test]
fn errors_and_input_of_a_block_are_opened_where_it_starts() {
    let f = files_in("{ cd /x; cat; } < notes.txt", "/w");
    assert_eq!(f.read, ["/w/notes.txt"]);
    let f = files_in("{ cd /x; a; } 2> err.txt", "/w");
    assert_eq!(f.written, ["/w/err.txt"]);
    let f = files_in("sh -c 'cd /x; cat' < notes.txt", "/w");
    assert_eq!(f.read, ["/w/notes.txt"]);
}

#[test]
fn an_inner_redirect_still_follows_the_inner_cd() {
    let f = files_in("{ cd /x; ls > list.txt; } > out.txt", "/w");
    assert_eq!(sorted(f.written), ["/w/out.txt", "/x/list.txt"]);
    let f = files_in("sh -c 'cd /x && cat < notes.txt' > out.txt", "/w");
    assert_eq!(f.read, ["/x/notes.txt"]);
    assert_eq!(f.written, ["/w/out.txt"]);
}

// ------------------------------------------------ assignments with a redirect only

fn complete(cmd: &str) -> bool {
    shlens::parse(cmd).complete
}

#[test]
fn an_assignment_with_a_redirect_in_nested_code_is_complete() {
    // bash sets P and creates f.
    for cmd in [
        "sh -c 'P=new > f'",
        "bash -c 'P=new > f; echo $P'",
        "sh -c 'a && P=new > f'",
        "sh -c 'a | P=new > f'",
        "sh -c 'P=new > f\necho done'",
        "ssh web1 'P=new > f'",
        "cat <<EOF; P=new > f\nx\nEOF",
    ] {
        assert!(complete(cmd), "{cmd}");
        let flow = shlens::parse(cmd);
        let steps = flow.steps();
        assert!(
            steps
                .iter()
                .any(|s| s.phrase.starts_with("set P, save to f")),
            "{cmd}: {:?}",
            steps.iter().map(|s| &s.phrase).collect::<Vec<_>>()
        );
    }
    assert_eq!(files("sh -c 'P=new > f'").written, ["f"]);
}

// ------------------------------------------------ `0<` in nested code

fn phrases(cmd: &str) -> Vec<String> {
    shlens::parse(cmd)
        .steps()
        .iter()
        .map(|s| s.phrase.clone())
        .collect()
}

#[test]
fn a_descriptor_before_a_redirect_in_nested_code() {
    // Each nested code reads as the same code at the top level.
    for (nested, plain) in [
        (r#"sh -c "cat 0< \"notes.txt\"""#, "cat 0< notes.txt"),
        (r#"sh -c "cat 0<<<\"x\"""#, "cat 0<<<x"),
        (r#"sh -c "cat 0<&3 \"-\"""#, "cat 0<&3 -"),
        (
            r#"sh -c "wc -l 0< \"notes.txt\" | sort""#,
            "wc -l 0< notes.txt | sort",
        ),
        (
            r#"sh -c "a && cat 0< \"notes.txt\"""#,
            "a && cat 0< notes.txt",
        ),
        ("sh -c \"cat 0<<\\\"E\\\"\nx\nE\"", "cat 0<<\"E\"\nx\nE"),
    ] {
        let inner = phrases(nested);
        assert_eq!(inner[1..], phrases(plain), "{nested}");
    }
    assert_eq!(files(r#"sh -c "cat 0< \"notes.txt\"""#).read, ["notes.txt"]);
}

#[test]
fn a_descriptor_before_a_redirect_in_the_words_ssh_joins() {
    // The remote shell reads `cat 0< notes.txt`: notes.txt there is the input.
    assert_eq!(
        phrases(r"ssh web1 cat 0\< notes.txt"),
        ["run on `web1`:", "show notes.txt, on `web1`"]
    );
}

#[test]
fn digits_apart_from_a_redirect_stay_arguments_in_nested_code() {
    for (nested, plain) in [
        (r#"sh -c "echo 0 < \"notes.txt\"""#, "echo 0 < notes.txt"),
        (r#"sh -c "head -n 5 \"notes.txt\"""#, "head -n 5 notes.txt"),
        (r#"sh -c "echo a0< \"notes.txt\"""#, "echo a0< notes.txt"),
        (
            r#"sh -c "echo \"a\"0< \"notes.txt\"""#,
            r#"echo "a"0< notes.txt"#,
        ),
        (r#"sh -c "X=0< \"notes.txt\" cat""#, "X=0< notes.txt cat"),
    ] {
        let inner = phrases(nested);
        assert_eq!(inner[1..], phrases(plain), "{nested}");
    }
}
