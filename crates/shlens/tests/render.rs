//! The text tree: blocks that are a stage of a pipeline.

fn render(cmd: &str) -> String {
    shlens::parse(cmd).render()
}

#[test]
fn loop_reading_a_pipe() {
    assert_eq!(
        render("cat list.txt | while read f; do rm \"$f\"; done; echo done"),
        "\
① read list.txt
  → repeat while:
       ② read a line from the input into f
    do:
       ③ delete $f
④ print `done`
"
    );
}

#[test]
fn subshell_in_the_middle_of_a_pipeline() {
    assert_eq!(
        render("a | (b; c) | d"),
        "\
① run `a`
  → in a subshell:
       ② run `b`
       ③ run `c`
  → run `d`
"
    );
}

#[test]
fn branches_reading_a_pipe() {
    assert_eq!(
        render("a | if x; then b; else c; fi"),
        "\
① run `a`
  → if:
       ② run `x`
    then:
       ③ run `b`
    else:
       ④ run `c`
"
    );
}

#[test]
fn pipelines_inside_a_piped_block() {
    assert_eq!(
        render("a | while read l; do b | c; done | (d | (e; f)) || g"),
        "\
① run `a`
  → repeat while:
       ② read a line from the input into l
    do:
       ③ run `b`
         → run `c`
  → in a subshell:
       ④ run `d`
         → in a subshell:
              ⑤ run `e`
              ⑥ run `f`
⑦ if ① fails: run `g`
"
    );
}

#[test]
fn numbers_follow_the_order_shown() {
    // The stages of a pipeline share a number; no number is skipped.
    assert_eq!(
        render("a | b | c && d | e; f"),
        "\
① run `a`
  → run `b`
  → run `c`
② then run `d`
  → run `e`
③ run `f`
"
    );
}
