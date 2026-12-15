//! grep (GNU grep 3.12; `egrep` and `fgrep` are grep with `-E` / `-F`) and ripgrep (`rg`,
//! 15.1.0). Each tool reads its options its own way (getopt with abbreviated long options,
//! lexopt with exact names only); an option not in its table leaves the command unknown.
//! Options that run programs (`rg --pre`, `--hostname-bin`) say so, modes that don't search
//! (`--files`, `--type-list`, `--version`, `--help`, …) are described as what they do, and
//! the files options read (`-f`, `--ignore-file`, `--exclude-from`) are inputs.

use shlens::{Category, Details, Files, Step, Target};

fn step(cmd: &str) -> Step {
    let mut s = shlens::parse_with(cmd, Some("/home/me/proj")).steps();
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

fn inputs(cmd: &str) -> Vec<Target> {
    step(cmd).op.expect(cmd).inputs
}

fn paths(cmd: &str) -> Vec<String> {
    inputs(cmd)
        .into_iter()
        .map(|t| match t {
            Target::Path { path, .. } => path,
            Target::Stdin => "<stdin>".into(),
            other => format!("{other:?}"),
        })
        .collect()
}

fn files(cmd: &str) -> Files {
    shlens::parse_with(cmd, Some("/home/me/proj")).files()
}

fn read(p: &[&str]) -> Files {
    let mut f = Files::default();
    f.read = p.iter().map(|p| format!("/home/me/proj/{p}")).collect();
    f
}

fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

fn search_details(cmd: &str) -> (String, bool, bool, bool) {
    match step(cmd).op.expect(cmd).details {
        Some(Details::Search {
            pattern,
            fixed,
            ignore_case,
            invert,
            ..
        }) => (pattern, fixed, ignore_case, invert),
        other => panic!("{cmd}: {other:?}"),
    }
}

// ------------------------------------------------------------------ what stays

#[test]
fn common_forms_keep_their_phrases() {
    assert_eq!(phrase("rg -n TODO src"), "search src for `TODO`");
    assert_eq!(
        phrase("rg -tpy -ie TODO src"),
        "search src for `TODO` (ignoring case, only py files)"
    );
    assert_eq!(
        phrase("grep -rn --include='*.py' 'def main' ."),
        "search the current folder for `def main` (only `*.py` files)"
    );
    assert_eq!(
        phrase("grep -lnF TODO a.txt b.txt"),
        "search a.txt and b.txt for `TODO` (plain text), list matching files"
    );
    assert_eq!(
        phrase("cat log | grep -v DEBUG"),
        "drop lines matching `DEBUG`"
    );
    assert_eq!(
        phrase("grep -q needle notes.txt"),
        "check whether notes.txt contains `needle`"
    );
    assert_eq!(
        phrase("rg --files -g '*.rs' src"),
        "list `*.rs` files under src"
    );
    assert_eq!(phrase("rg -A45 TODO src"), "search src for `TODO`");
    assert_eq!(
        phrase("grep -E 'a|b' -e c notes.txt"),
        "search a|b and notes.txt for `c`"
    );
    assert_eq!(
        phrase("rg -e TODO -e FIXME src"),
        "search src for `TODO` or `FIXME`"
    );
    assert_eq!(
        phrase("grep --color TODO notes.txt"),
        "search notes.txt for `TODO`"
    );
}

// ------------------------------------------------------------------ option tables

#[test]
fn options_outside_the_table_leave_the_command_unknown() {
    unknown("rg --bogus-flag 5 TODO src");
    unknown("grep -rn --bogus 5 TODO src");
    unknown("rg -y TODO src");
    unknown("grep -u TODO src");
    unknown("grep --include-from=list.txt TODO src");
    // ripgrep takes no abbreviations.
    unknown("rg --line-num TODO src");
    // Repeated more than three times.
    unknown("rg -uuuu TODO src");
}

#[test]
fn ripgrep_options_with_values() {
    assert_eq!(phrase("rg -d 2 TODO src"), "search src for `TODO`");
    for cmd in [
        "rg --max-depth 2 TODO src",
        "rg --maxdepth 2 TODO src",
        "rg --ignore-file skip.txt TODO src",
        "rg --engine auto TODO src",
        "rg --context-separator x TODO src",
        "rg --dfa-size-limit 1G TODO src",
        "rg --regex-size-limit 1G TODO src",
        "rg --type-clear py TODO src",
        "rg --field-context-separator x TODO src",
        "rg --field-match-separator x TODO src",
        "rg --hyperlink-format default TODO src",
        "rg -E utf-8 TODO src",
        "rg -M 200 TODO src",
        "rg -j 4 TODO src",
        "rg --sort path TODO src",
        "rg -A=3 TODO src",
        "rg --context=3 TODO src",
    ] {
        assert_eq!(phrase(cmd), "search src for `TODO`", "{cmd}");
    }
}

#[test]
fn grep_options_with_values() {
    for cmd in [
        "grep -A 3 TODO src",
        "grep -A3 TODO src",
        "grep --after-context 3 TODO src",
        "grep --after-context=3 TODO src",
        "grep -5 TODO src",
        "grep -n5 TODO src",
        "grep -C 5 TODO src",
        "grep -D skip TODO src",
        "grep --label=x TODO src",
        "grep --binary-files=text TODO src",
        "grep --group-separator=-- -A1 TODO src",
        "grep --no-group-separator -A1 TODO src",
        "grep TODO src -n",
        "grep -m 1 -Z TODO src",
        "grep -X grep TODO src",
    ] {
        assert!(phrase(cmd).starts_with("search src for `TODO`"), "{cmd}");
    }
}

#[test]
fn grep_long_options_may_be_abbreviated() {
    assert_eq!(phrase("grep --col=never TODO src"), "search src for `TODO`");
    assert_eq!(
        phrase("grep -r --inc='*.py' TODO ."),
        "search the current folder for `TODO` (only `*.py` files)"
    );
    assert_eq!(
        phrase("grep --line-num --ignore TODO src"),
        "search src for `TODO` (ignoring case)"
    );
    // `--fixed-regexp` and `--fixed-strings` are the same option.
    assert_eq!(
        phrase("grep --fixed TODO src"),
        "search src for `TODO` (plain text)"
    );
    // Several options start like this.
    unknown("grep --fi TODO src");
    unknown("grep --c TODO src");
    unknown("grep --no TODO src");
}

#[test]
fn grep_color_takes_a_value_only_after_an_equals_sign() {
    // `never` is the pattern, `TODO` the file.
    assert_eq!(phrase("grep --color never TODO"), "search TODO for `never`");
    assert_eq!(
        phrase("grep --colour=always TODO src"),
        "search src for `TODO`"
    );
}

#[test]
fn attached_values_differ_between_the_tools() {
    // lexopt drops the `=` after a short option, getopt keeps it.
    assert_eq!(search_details("rg -e=TODO src").0, "TODO");
    assert_eq!(search_details("grep -e=TODO src").0, "=TODO");
    // A value may start with `-`.
    assert_eq!(phrase("rg -e -foo src"), "search src for `-foo`");
    assert_eq!(phrase("grep -e -foo src"), "search src for `-foo`");
    assert_eq!(phrase("grep --regexp -foo src"), "search src for `-foo`");
}

#[test]
fn options_after_operands_and_double_dash() {
    assert_eq!(phrase("rg TODO src -n"), "search src for `TODO`");
    assert_eq!(
        phrase("grep -e TODO -- -x src"),
        "search -x and src for `TODO`"
    );
    assert_eq!(phrase("rg -- -n src"), "search src for `-n`");
    // POSIXLY_CORRECT stops grep's options at the first operand.
    assert_eq!(
        phrase("POSIXLY_CORRECT=1 grep TODO src -n"),
        "search src and -n for `TODO`"
    );
}

#[test]
fn conflicting_matchers_fail() {
    unknown("grep -E -F TODO src");
    unknown("egrep -F TODO src");
    unknown("fgrep -P TODO src");
    unknown("grep -X nosuch TODO src");
    assert!(search_details("fgrep -F TODO src").1);
    assert!(!search_details("egrep -E TODO src").1);
}

#[test]
fn short_letters_mean_different_things() {
    // rg `-L` follows links, `-r` replaces, `-s` is case sensitive, `-d` is the depth.
    assert_eq!(phrase("rg -L TODO src"), "search src for `TODO`");
    assert_eq!(
        phrase("rg --files-without-match TODO src"),
        "search src for `TODO`, list files without a match"
    );
    assert_eq!(
        phrase("grep -L TODO src"),
        "search src for `TODO`, list files without a match"
    );
    assert_eq!(phrase("rg -i -s TODO src"), "search src for `TODO`");
    // grep `-r` recurses, `-s` hides messages.
    assert_eq!(phrase("grep -rs TODO src"), "search src for `TODO`");
}

#[test]
fn ripgrep_switches_have_negations_and_the_last_one_counts() {
    assert_eq!(
        phrase("rg -F --no-fixed-strings TODO src"),
        "search src for `TODO`"
    );
    assert_eq!(
        phrase("rg --no-fixed-strings -F TODO src"),
        "search src for `TODO` (plain text)"
    );
    assert!(!search_details("rg -v --no-invert-match TODO src").3);
    assert_eq!(
        phrase("rg -s -i TODO src"),
        "search src for `TODO` (ignoring case)"
    );
    assert_eq!(
        phrase("grep -i --no-ignore-case TODO src"),
        "search src for `TODO`"
    );
}

#[test]
fn smart_case_ignores_case_only_without_capitals() {
    assert_eq!(
        phrase("rg -S todo src"),
        "search src for `todo` (ignoring case)"
    );
    assert_eq!(phrase("rg -S TODO src"), "search src for `TODO`");
    assert!(!search_details("rg -S TODO src").2);
    assert_eq!(
        phrase("rg -S '[a-z]+_id' src"),
        "search src for `[a-z]+_id` (ignoring case)"
    );
    assert_eq!(
        phrase("rg -S '\\w+\\.Foo' src"),
        "search src for `\\w+\\.Foo`"
    );
    // No literal character: case-sensitive.
    assert!(!search_details("rg -S '\\d{2,}' src").2);
    // What shlens can't read leaves it unknown.
    unknown("rg -S -f patterns.txt src");
    unknown("rg -S '\\p{Lu}x' src");
    unknown("rg -S \"$P\" src");
}

// ------------------------------------------------------------------ modes

#[test]
fn modes_that_do_not_search() {
    for (cmd, p) in [
        ("rg --version", "print the rg version"),
        ("rg -V", "print the rg version"),
        ("rg --pcre2-version", "print the PCRE2 version of rg"),
        ("rg -h", "show the help of `rg`"),
        ("rg --help TODO src", "show the help of `rg`"),
        ("grep --version", "print the grep version"),
        ("grep -V TODO src", "print the grep version"),
        ("grep --help", "show the help of `grep`"),
        ("rg --type-list", "list the file types of `rg`"),
        ("rg --generate man", "print the man page of `rg`"),
        (
            "rg --generate complete-zsh",
            "print the zsh completion script of `rg`",
        ),
    ] {
        assert_eq!(phrase(cmd), p, "{cmd}");
        assert_eq!(category(cmd), Some(Category::Print), "{cmd}");
        assert!(files(cmd).read.is_empty(), "{cmd}");
    }
    unknown("rg --generate nosuch");
    // An unknown option fails before the help is shown.
    unknown("grep --help --bogus");
}

#[test]
fn the_last_mode_counts_in_ripgrep() {
    assert_eq!(phrase("rg --files src"), "list files under src");
    assert_eq!(
        phrase("rg --files -l TODO"),
        "search the current folder for `TODO`, list matching files"
    );
    assert_eq!(
        phrase("rg -l --files"),
        "list files under the current folder"
    );
    assert_eq!(phrase("rg -c --type-list"), "list the file types of `rg`");
    // `--files` takes no pattern: every operand is a folder.
    assert_eq!(
        phrase("rg --files src docs"),
        "list files under src and docs"
    );
}

// ------------------------------------------------------------------ programs

#[test]
fn a_preprocessor_runs_a_program_on_every_file() {
    let cmd = "rg --pre ./convert.sh TODO docs";
    assert_eq!(
        phrase(cmd),
        "search docs for `TODO`, each file run through `./convert.sh` first"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(paths(cmd), ["docs"]);
    let cmd = "rg --pre ./convert.sh --pre-glob '*.pdf' TODO docs";
    assert_eq!(
        phrase(cmd),
        "search docs for `TODO`, each `*.pdf` file run through `./convert.sh` first"
    );
    // Turned off again.
    assert_eq!(
        category("rg --pre ./convert.sh --no-pre TODO docs"),
        Some(Category::Search)
    );
    assert_eq!(category("rg --pre '' TODO docs"), Some(Category::Search));
    assert_eq!(
        category("rg --pre ./convert.sh -z TODO docs"),
        Some(Category::Search)
    );
    // Not run for the standard input, nor when only listing files.
    assert_eq!(
        category("cat notes.txt | rg --pre ./convert.sh TODO"),
        Some(Category::Search)
    );
    assert_eq!(
        category("rg --pre ./convert.sh --files docs"),
        Some(Category::Find)
    );
}

#[test]
fn a_hostname_program_runs_in_every_mode_but_help_and_version() {
    let cmd = "rg --hostname-bin ./h --hyperlink-format default TODO";
    assert_eq!(
        phrase(cmd),
        "search the current folder for `TODO`, running `./h` for the host name"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(
        category("rg --hostname-bin ./h --files"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("rg --hostname-bin ./h --version"),
        Some(Category::Print)
    );
}

#[test]
fn compressed_files_are_searched_too() {
    assert_eq!(
        phrase("rg -z TODO logs"),
        "search logs for `TODO` (also in compressed files)"
    );
    assert_eq!(category("rg -z TODO logs"), Some(Category::Search));
}

#[test]
fn a_config_file_may_add_any_option() {
    unknown("RIPGREP_CONFIG_PATH=rg.conf rg TODO src");
    assert_eq!(
        phrase("RIPGREP_CONFIG_PATH=rg.conf rg --no-config TODO src"),
        "search src for `TODO`"
    );
    assert_eq!(
        phrase("RIPGREP_CONFIG_PATH= rg TODO src"),
        "search src for `TODO`"
    );
    assert_eq!(
        phrase("RIPGREP_CONFIG_PATH=rg.conf rg --version"),
        "print the rg version"
    );
    // grep 3.12 ignores GREP_OPTIONS.
    assert_eq!(
        phrase("GREP_OPTIONS=-v grep TODO src"),
        "search src for `TODO`"
    );
}

#[test]
fn replace_only_changes_the_output() {
    let cmd = "rg -r DONE TODO src";
    assert_eq!(
        phrase(cmd),
        "search src for `TODO`, showing `DONE` in place of each match"
    );
    assert_eq!(category(cmd), Some(Category::Search));
    assert!(files(cmd).written.is_empty());
    // grep's `-r` recurses.
    assert_eq!(phrase("grep -r TODO src"), "search src for `TODO`");
}

// ------------------------------------------------------------------ files

#[test]
fn pattern_files_are_read() {
    let cmd = "rg -f patterns.txt src";
    assert_eq!(phrase(cmd), "search src for patterns from patterns.txt");
    assert_eq!(paths(cmd), ["patterns.txt", "src"]);
    assert_eq!(files(cmd), read(&["patterns.txt", "src"]));
    assert_eq!(paths("grep -f patterns.txt src"), ["patterns.txt", "src"]);
    assert_eq!(paths("grep --file=patterns.txt -r"), ["patterns.txt", "."]);
    assert_eq!(
        phrase("rg -e TODO -f patterns.txt src"),
        "search src for `TODO` or patterns from patterns.txt"
    );
    assert_eq!(paths("cat list | grep -f - src"), ["<stdin>", "src"]);
}

#[test]
fn ignore_and_exclude_files_are_read() {
    assert_eq!(
        paths("rg --ignore-file skip.txt TODO src"),
        ["skip.txt", "src"]
    );
    assert_eq!(
        paths("grep -r --exclude-from=skip.txt TODO src"),
        ["skip.txt", "src"]
    );
}

#[test]
fn where_grep_reads_without_files() {
    // Recursive: the current folder, also when stdin is a pipe.
    let cmd = "echo x | grep -r TODO";
    assert_eq!(phrase(cmd), "search the current folder for `TODO`");
    assert_eq!(paths(cmd), ["."]);
    assert_eq!(
        phrase("grep -d recurse TODO"),
        "search the current folder for `TODO`"
    );
    // `-d read` after `-r` turns recursion off again: stdin.
    assert_eq!(
        phrase("echo x | grep -r -d read TODO"),
        "keep lines matching `TODO`"
    );
    // `-` is the standard input, also with `-r`.
    assert_eq!(
        phrase("echo x | grep -r TODO -"),
        "keep lines matching `TODO`"
    );
    assert_eq!(paths("grep TODO < notes.txt"), ["notes.txt"]);
}

#[test]
fn where_ripgrep_reads_without_paths() {
    assert_eq!(phrase("rg TODO"), "search the current folder for `TODO`");
    assert_eq!(paths("rg TODO"), ["."]);
    // A file or text on stdin is searched instead.
    let cmd = "rg TODO < notes.txt";
    assert_eq!(phrase(cmd), "search notes.txt for `TODO`");
    assert_eq!(paths(cmd), ["notes.txt"]);
    assert_eq!(phrase("echo x | rg TODO"), "keep lines matching `TODO`");
    assert_eq!(phrase("echo x | rg TODO -"), "keep lines matching `TODO`");
    // Unless the patterns were read from it.
    let cmd = "echo x | rg -f -";
    assert_eq!(
        phrase(cmd),
        "search the current folder for patterns from the input"
    );
    assert_eq!(paths(cmd), ["<stdin>", "."]);
}

// ------------------------------------------------------------------ words the shell splits

#[test]
fn a_glob_in_the_pattern_position_is_unknown() {
    unknown("rg *.txt");
    unknown("grep -n foo* src");
    unknown("grep a{b,c} src");
    // As a file it is fine.
    assert_eq!(phrase("rg TODO *.txt"), "search *.txt for `TODO`");
    assert_eq!(phrase("grep -e TODO *.txt"), "search *.txt for `TODO`");
    // Quoted, it is one word.
    assert_eq!(
        phrase("grep -E '[0-9]{2,}' src"),
        "search src for `[0-9]{2,}`"
    );
    assert_eq!(phrase("rg 'a{b,c}' src"), "search src for `a{b,c}`");
}

#[test]
fn a_glob_as_a_separate_option_value_is_unknown() {
    unknown("rg -g *.rs TODO");
    unknown("grep -r --include *.py TODO .");
    unknown("rg -e *.txt src");
    // Attached, the shell leaves it alone (no file is named like that).
    assert_eq!(
        phrase("rg --glob=*.rs TODO src"),
        "search src for `TODO` (only `*.rs` files)"
    );
    assert_eq!(
        phrase("grep -r --include=*.py TODO src"),
        "search src for `TODO` (only `*.py` files)"
    );
}

#[test]
fn option_words_with_expansions() {
    assert_eq!(
        phrase("grep -r --include=\"$EXT\" TODO src"),
        "search src for `TODO` (only `$EXT` files)"
    );
    assert_eq!(phrase("rg -e\"$P\" src"), "search src for `$P`");
    unknown("grep -$FLAGS TODO src");
    unknown("rg --$OPT TODO src");
}

#[test]
fn appended_words_must_not_become_the_pattern() {
    unknown("find . -name '*.py' | xargs grep -l");
    assert_eq!(
        phrase("find . -name '*.py' | xargs grep -l TODO"),
        "search each listed file for `TODO`, list matching files"
    );
}

// ------------------------------------------------------------------ notes

#[test]
fn notes_for_hidden_ignored_and_excluded_files() {
    assert_eq!(
        phrase("rg -uu TODO src"),
        "search src for `TODO` (including hidden and ignored files)"
    );
    assert_eq!(
        phrase("rg --hidden TODO src"),
        "search src for `TODO` (including hidden files)"
    );
    assert_eq!(
        phrase("rg --no-ignore TODO src"),
        "search src for `TODO` (including ignored files)"
    );
    assert_eq!(
        phrase("rg --hidden --no-hidden TODO src"),
        "search src for `TODO`"
    );
    assert_eq!(
        phrase("rg -g '!*.min.js' TODO src"),
        "search src for `TODO` (skipping `*.min.js` files)"
    );
    assert_eq!(
        phrase("grep -x TODO src"),
        "search src for `TODO` (whole lines)"
    );
    assert_eq!(
        phrase("rg --json TODO src"),
        "search src for `TODO`, as JSON"
    );
}
