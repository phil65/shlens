//! Searching text: GNU grep (`egrep` and `fgrep` are grep with `-E` / `-F`) and ripgrep
//! (`rg`).
//!
//! The option tables follow `grep --help` and the `long_options` of grep 3.12, and the flag
//! definitions of ripgrep 15.1.0 (`rg --help`, with the hidden aliases and the `--no-*`
//! negations), both checked against the binaries. An option not in the table leaves the
//! command unknown. grep reads its options with getopt (clusters, attached values, long
//! options abbreviated to any unambiguous prefix, `--color` taking a value only after
//! `=`, `-NUM` for the context, options after operands unless `POSIXLY_CORRECT` is set);
//! ripgrep with lexopt (exact names only, `-A=3` drops the `=`, the last of a switch and
//! its `--no-*` form counts, the last mode wins).
//!
//! What changes what the command is: ripgrep's `--pre` runs a program on every file it
//! searches and `--hostname-bin` runs one for the host name (both run code), a config file
//! from `RIPGREP_CONFIG_PATH` adds options shlens can't see (unknown, unless `--no-config`),
//! and the modes that don't search (`--files`, `--type-list`, `--generate`, `--version`,
//! `--pcre2-version`, `--help`). The files options name are read: pattern files (`-f`;
//! `-` is the standard input), ripgrep's `--ignore-file`, grep's `--exclude-from`.
//!
//! Values the tools reject while reading options (`-A x`, `--sort bogus`) leave the command
//! unknown. Without files ripgrep searches the standard input only when it is a pipe or a
//! regular file (not `< /dev/null`, see [`readable_stdin`]).
//!
//! A word the shell may turn into several (an unquoted glob or brace list) is a file like
//! any other where files stand, but not where it would move the pattern (the first operand
//! without `-e` / `-f`) or be an option's value (a brace list also when attached:
//! `-e{a,b}` is two options): those leave the command unknown. An option word only known at runtime is read up to its expansion
//! (`--include=$EXT` has a value only known at runtime, `-$FLAGS` is no option shlens
//! knows).

use super::system::{help_op, version_op};
use super::{Cx, OpExt, Stdin, list, op, q, sub_word};
use crate::ir::{Category, Details, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "grep" | "egrep" | "fgrep" => grep(cx),
        "rg" => rg(cx),
        _ => None,
    }
}

// ------------------------------------------------------------------ tables

/// The options of GNU grep 3.12: each word names one option, its names joined with `|`
/// (the first long name is the one the code uses); `=` after it: it takes a value, `=?`:
/// a value only when attached (`--color=never`). Left out: `-u` (in getopt's list, but
/// grep 3.12 rejects it).
const GREP: &str = "-G|--basic-regexp -E|--extended-regexp -F|--fixed-strings|--fixed-regexp \
    -P|--perl-regexp -X= -A|--after-context= -B|--before-context= --binary-files= \
    -b|--byte-offset -C|--context= --color|--colour=? -c|--count -D|--devices= \
    -d|--directories= --exclude= --exclude-from= --exclude-dir= -f|--file= \
    -l|--files-with-matches -L|--files-without-match --group-separator= \
    --no-group-separator --help --include= -i|-y|--ignore-case --no-ignore-case \
    -T|--initial-tab --label= --line-buffered -n|--line-number -x|--line-regexp \
    -m|--max-count= -h|--no-filename -s|--no-messages -Z|--null -z|--null-data \
    -o|--only-matching -q|--quiet|--silent -r|--recursive -R|--dereference-recursive \
    -e|--regexp= -v|--invert-match -a|--text -I -U|--binary -V|--version \
    -H|--with-filename -w|--word-regexp";

/// The options of ripgrep 15.1.0, written as [`GREP`]'s (the `--no-*` negations are
/// options of their own).
const RG: &str = "-A|--after-context= --auto-hybrid-regex --no-auto-hybrid-regex \
    -B|--before-context= --binary --no-binary --block-buffered --no-block-buffered \
    -b|--byte-offset --no-byte-offset -s|--case-sensitive --color= --colors= --column \
    --no-column -C|--context= --context-separator= --no-context-separator -c|--count \
    --count-matches --crlf --no-crlf --debug --dfa-size-limit= -E|--encoding= --no-encoding \
    --engine= --field-context-separator= --field-match-separator= -f|--file= --files \
    -l|--files-with-matches --files-without-match -F|--fixed-strings --no-fixed-strings \
    -L|--follow --no-follow --generate= -g|--glob= --glob-case-insensitive \
    --no-glob-case-insensitive --heading --no-heading -h|--help -.|--hidden --no-hidden \
    --hostname-bin= --hyperlink-format= --iglob= -i|--ignore-case --ignore-file= \
    --ignore-file-case-insensitive --no-ignore-file-case-insensitive --include-zero \
    --no-include-zero -v|--invert-match --no-invert-match --json --no-json --line-buffered \
    --no-line-buffered -n|--line-number -N|--no-line-number -x|--line-regexp \
    -M|--max-columns= --max-columns-preview --no-max-columns-preview -m|--max-count= \
    -d|--max-depth|--maxdepth= --max-filesize= --mmap --no-mmap -U|--multiline \
    --no-multiline --multiline-dotall --no-multiline-dotall --no-config --no-ignore --ignore \
    --no-ignore-dot --ignore-dot --no-ignore-exclude --ignore-exclude --no-ignore-files \
    --ignore-files --no-ignore-global --ignore-global --no-ignore-messages --ignore-messages \
    --no-ignore-parent --ignore-parent --no-ignore-vcs --ignore-vcs --no-messages --messages \
    --no-pcre2-unicode --pcre2-unicode --no-require-git --require-git --no-unicode --unicode \
    -0|--null --null-data --one-file-system --no-one-file-system -o|--only-matching \
    --path-separator= --passthru|--passthrough -P|--pcre2 --no-pcre2 --pcre2-version --pre= \
    --no-pre --pre-glob= -p|--pretty -q|--quiet --regex-size-limit= -e|--regexp= \
    -r|--replace= -z|--search-zip --no-search-zip -S|--smart-case --sort-files \
    --no-sort-files --sort= --sortr= --stats --no-stats --stop-on-nonmatch -a|--text \
    --no-text -j|--threads= --trace --trim --no-trim -t|--type= --type-add= --type-clear= \
    -T|--type-not= --type-list -u|--unrestricted -V|--version --vimgrep -H|--with-filename \
    -I|--no-filename -w|--word-regexp";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    Nothing,
    Value,
    /// Only when attached with `=`.
    Attached,
}

/// One option of a table: the name the code uses, its names, what it takes.
struct Entry {
    canonical: &'static str,
    names: &'static str,
    takes: Takes,
}

fn entries(table: &'static str) -> impl Iterator<Item = Entry> {
    table.split_ascii_whitespace().map(|word| {
        let (names, takes) = if let Some(n) = word.strip_suffix("=?") {
            (n, Takes::Attached)
        } else if let Some(n) = word.strip_suffix('=') {
            (n, Takes::Value)
        } else {
            (word, Takes::Nothing)
        };
        let canonical = names
            .split('|')
            .find(|n| n.starts_with("--"))
            .unwrap_or_else(|| names.split('|').next().unwrap_or(names));
        Entry {
            canonical,
            names,
            takes,
        }
    })
}

/// The option of `table` named exactly `name` (`-n`, `--line-number`).
fn lookup(table: &'static str, name: &str) -> Option<Entry> {
    entries(table).find(|e| e.names.split('|').any(|n| n == name))
}

/// A long option as getopt finds it: its exact name, else the one option whose long names
/// `name` starts (several names of one option count once). `None` when no option or
/// several start so.
fn lookup_abbreviated(table: &'static str, name: &str) -> Option<Entry> {
    if let Some(e) = lookup(table, name) {
        return Some(e);
    }
    let mut found = entries(table).filter(|e| {
        e.names
            .split('|')
            .any(|n| n.starts_with("--") && n.starts_with(name))
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// The options given (by the name the code uses) with their values, in order.
pub(super) type Flags = Vec<(&'static str, Option<Word>)>;

/// A word the shell may turn into several: an unquoted glob, or a brace list it expands
/// ([`braces_may_expand`]). A variable is one word, as everywhere in shlens.
pub(super) fn may_split(w: &Word) -> bool {
    w.glob || braces_may_expand(w)
}

/// Whether a brace list in the word (`{a,b}`, `{1..3}`) may be expanded by the shell into
/// several words. A word's text has its quotes removed, and nothing says which part was
/// quoted: a word whose source is as long as its text had no quotes or escapes, so its
/// brace lists expand. In a word with quotes or escapes a list counts as quoted only
/// where it reads as a regex: an escaped brace (`\{0,80\}`) or a repetition (`{2,}`,
/// `{1,3}`) after a punctuation character (`]`, `)`, `.`, `#`, …) or a class like `\w`.
/// Every other list may expand (`'foo'{a,b}` and `foo\ {1,2}` are two words, and so may
/// `'*.{rs,toml}'` or `'a{2,}'` be as far as shlens can see).
pub(super) fn braces_may_expand(w: &Word) -> bool {
    let quoted = w.span.end.saturating_sub(w.span.start) != w.text.len();
    brace_lists(&w.text)
        .into_iter()
        .any(|(start, inside)| !quoted || !regex_braces(&w.text[..start], inside))
}

/// The brace lists of a text: where each `{` stands, and what is inside (with a `,` or
/// `..`). `${…}` is a parameter, no list.
fn brace_lists(s: &str) -> Vec<(usize, &str)> {
    let mut lists = Vec::new();
    let mut opens = Vec::new();
    for (i, c) in s.char_indices() {
        match c {
            '{' => opens.push(i),
            '}' => {
                if let Some(start) = opens.pop() {
                    let inside = &s[start + 1..i];
                    let parameter = s[..start].ends_with('$');
                    if !parameter && (inside.contains(',') || inside.contains("..")) {
                        lists.push((start, inside));
                    }
                }
            }
            _ => {}
        }
    }
    lists
}

/// A brace list after `before` that reads as part of a regex (see [`braces_may_expand`]).
fn regex_braces(before: &str, inside: &str) -> bool {
    let mut prev = before.chars().rev();
    let repetition = inside.chars().filter(|&c| c == ',').count() == 1
        && inside.chars().any(|c| c.is_ascii_digit())
        && inside.chars().all(|c| c.is_ascii_digit() || c == ',');
    match prev.next() {
        Some('\\') => true,
        Some(c) if c.is_ascii_punctuation() => repetition,
        Some(c) if c.is_ascii_alphabetic() => repetition && prev.next() == Some('\\'),
        _ => false,
    }
}

/// The value of an option in the next word: `None` when there is none or the shell may
/// make it several words (the others would become operands, the value another one).
pub(super) fn next_value<'a>(words: &'a [Word], i: &mut usize) -> Option<&'a Word> {
    let v = words.get(*i)?;
    *i += 1;
    (!may_split(v)).then_some(v)
}

/// A value attached to its option (`--glob=*.rs`, `-e{a,b}`): `None` when the shell
/// may expand a brace list in the word (each value would be an option of its own). A
/// glob stays: the shell would only expand it to files named like the option.
pub(super) fn attached_value(w: &Word, value: &str) -> Option<Word> {
    (!braces_may_expand(w)).then(|| sub_word(w, value))
}

/// grep's options and operands, read as getopt_long does (see the module docs). `None` for
/// an option not in the table (also an ambiguous abbreviation), a value given to a switch,
/// a missing value.
fn getopt(words: &[Word], posix: bool) -> Option<(Flags, Vec<&Word>)> {
    let mut flags = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" {
            operands.extend(&words[i..]);
            break;
        }
        if t == "-" || !t.starts_with('-') {
            operands.push(w);
            if posix {
                operands.extend(&words[i..]);
                break;
            }
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            let e = lookup_abbreviated(GREP, &format!("--{name}"))?;
            let v = match (e.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (_, Some(v)) => Some(attached_value(w, v)?),
                (Takes::Value, None) => Some(next_value(words, &mut i)?.clone()),
                (_, None) => None,
            };
            flags.push((e.canonical, v));
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            // `-5`, `-15`: lines of context.
            if c.is_ascii_digit() {
                flags.push(("-NUM", None));
                continue;
            }
            let e = lookup(GREP, &format!("-{c}"))?;
            if e.takes == Takes::Nothing {
                flags.push((e.canonical, None));
                continue;
            }
            let rest = &cluster[pos + c.len_utf8()..];
            let v = if rest.is_empty() {
                next_value(words, &mut i)?.clone()
            } else {
                attached_value(w, rest)?
            };
            flags.push((e.canonical, Some(v)));
            break;
        }
    }
    Some((flags, operands))
}

/// ripgrep's options and operands, read as lexopt does (see the module docs). `None` as
/// for [`getopt`].
pub(super) fn lexopt(words: &[Word]) -> Option<(Flags, Vec<&Word>)> {
    let mut flags = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" {
            operands.extend(&words[i..]);
            break;
        }
        if t == "-" || !t.starts_with('-') {
            operands.push(w);
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            let e = lookup(RG, &format!("--{name}"))?;
            let v = match (e.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing, None) => None,
                (_, Some(v)) => Some(attached_value(w, v)?),
                (_, None) => Some(next_value(words, &mut i)?.clone()),
            };
            flags.push((e.canonical, v));
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            let e = lookup(RG, &format!("-{c}"))?;
            if e.takes == Takes::Nothing {
                flags.push((e.canonical, None));
                continue;
            }
            let rest = &cluster[pos + c.len_utf8()..];
            let v = match rest.strip_prefix('=').unwrap_or(rest) {
                "" if rest.is_empty() => next_value(words, &mut i)?.clone(),
                v => attached_value(w, v)?,
            };
            flags.push((e.canonical, Some(v)));
            break;
        }
    }
    Some((flags, operands))
}

fn has(flags: &Flags, names: &[&str]) -> bool {
    flags.iter().any(|(f, _)| names.contains(f))
}

/// The last value given for `name`.
fn value<'f>(flags: &'f Flags, name: &str) -> Option<&'f Word> {
    flags
        .iter()
        .rev()
        .find(|(f, _)| *f == name)
        .and_then(|(_, v)| v.as_ref())
}

fn values<'f>(flags: &'f Flags, name: &str) -> Vec<&'f Word> {
    flags
        .iter()
        .filter(|(f, _)| *f == name)
        .filter_map(|(_, v)| v.as_ref())
        .collect()
}

/// Whether the last of `on` and `off` given is one of `on`.
fn last_on(flags: &Flags, on: &[&str], off: &[&str]) -> bool {
    flags
        .iter()
        .rev()
        .find(|(f, _)| on.contains(f) || off.contains(f))
        .is_some_and(|(f, _)| on.contains(f))
}

// ------------------------------------------------------------------ grep

fn grep(cx: &Cx) -> Option<Operation> {
    let posix = cx.cmd.env.iter().any(|a| a.name == "POSIXLY_CORRECT");
    let (flags, operands) = getopt(cx.args, posix)?;
    // egrep and fgrep run `grep -E` / `grep -F`; two different matchers fail.
    let mut matcher = match cx.name {
        "egrep" => Some("egrep"),
        "fgrep" => Some("fgrep"),
        _ => None,
    };
    for (f, v) in &flags {
        let m = match (*f, v) {
            ("--basic-regexp", _) => "grep",
            ("--extended-regexp", _) => "egrep",
            ("--fixed-strings", _) => "fgrep",
            ("--perl-regexp", _) => "perl",
            ("-X", Some(v)) if !v.dynamic => match v.text.as_str() {
                m @ ("grep" | "egrep" | "fgrep" | "awk" | "gawk" | "posixawk" | "perl") => m,
                _ => return None,
            },
            ("-X", _) => return None,
            _ => continue,
        };
        if matcher.is_some_and(|x| x != m) {
            return None;
        }
        matcher = Some(m);
    }
    // Values grep rejects while reading its options; `-d` takes a prefix (argmatch).
    let mut recursive = false;
    let mut bad_color = false;
    for (f, v) in &flags {
        let Some(v) = v.as_ref() else {
            if matches!(*f, "--recursive" | "--dereference-recursive") {
                recursive = true;
            }
            continue;
        };
        let t = v.text.as_str();
        match *f {
            "--directories" if v.dynamic => return None,
            "--directories" => {
                let choices = ["read", "recurse", "skip"];
                let found: Vec<&str> = match choices.iter().find(|c| **c == t) {
                    Some(c) => vec![*c],
                    None => choices
                        .iter()
                        .copied()
                        .filter(|c| !t.is_empty() && c.starts_with(t))
                        .collect(),
                };
                match found[..] {
                    ["recurse"] => recursive = true,
                    [_] => recursive = false,
                    _ => return None,
                }
            }
            _ if v.dynamic => {}
            "--after-context" | "--before-context" | "--context" if !count(t, false) => {
                return None;
            }
            "--max-count" if !count(t, true) => return None,
            "--devices" if !matches!(t, "read" | "skip") => return None,
            "--binary-files" if !matches!(t, "binary" | "text" | "without-match") => {
                return None;
            }
            // An unknown `--color` value shows the help (after the options are read).
            "--color" => {
                let known = [
                    "always", "yes", "force", "never", "no", "none", "auto", "tty", "if-tty",
                ];
                bad_color |= !known.iter().any(|k| k.eq_ignore_ascii_case(t));
            }
            _ => {}
        }
    }
    if flags
        .iter()
        .any(|(f, v)| *f == "--color" && v.as_ref().is_some_and(|v| v.dynamic))
    {
        return None;
    }
    // `--version` wins over `--help`.
    if has(&flags, &["--version"]) {
        return Some(version_op(cx.name));
    }
    if has(&flags, &["--help"]) || bad_color {
        return Some(help_op(cx.name));
    }
    let output = if has(&flags, &["--quiet"]) {
        Output::Quiet
    } else {
        match flags.iter().rev().find_map(|(f, _)| match *f {
            "--files-with-matches" => Some(Output::Matching),
            "--files-without-match" => Some(Output::NotMatching),
            _ => None,
        }) {
            Some(o) => o,
            None if has(&flags, &["--count"]) => Output::Count,
            None if has(&flags, &["--only-matching"]) => Output::Only,
            None => Output::Lines,
        }
    };
    let mut notes = Notes {
        ignore_case: last_on(&flags, &["--ignore-case"], &["--no-ignore-case"]),
        fixed: matcher == Some("fgrep"),
        list: Vec::new(),
    };
    if has(&flags, &["--line-regexp"]) {
        notes.list.push("whole lines".into());
    } else if has(&flags, &["--word-regexp"]) {
        notes.list.push("whole words".into());
    }
    notes.only(values(&flags, "--include"));
    let mut reads: Vec<Target> = Vec::new();
    for (f, v) in &flags {
        match (*f, v) {
            ("--file" | "--exclude-from", Some(v)) if v.text == "-" && !v.dynamic => {
                reads.push(cx.stdin_target());
            }
            ("--file" | "--exclude-from", Some(v)) => reads.push(cx.target(v)),
            _ => {}
        }
    }
    let s = Search {
        cx,
        invert: has(&flags, &["--invert-match"]),
        regexps: values(&flags, "--regexp"),
        pattern_files: values(&flags, "--file"),
        operands,
        output,
        notes,
        max_count: value(&flags, "--max-count"),
        reads,
        no_files: if recursive {
            NoFiles::Here
        } else {
            NoFiles::Stdin
        },
        stdin_patterns: false,
    };
    s.describe().map(|(o, _)| o)
}

// ------------------------------------------------------------------ ripgrep

/// A count as the tools take it: digits after an optional `+` (and `-` for grep's `-m`).
fn count(t: &str, negative: bool) -> bool {
    let digits = t
        .strip_prefix('+')
        .or_else(|| t.strip_prefix('-').filter(|_| negative))
        .unwrap_or(t);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// What ripgrep does; the last of the options choosing one wins.
#[derive(Clone, PartialEq)]
enum Mode {
    Search(Output),
    Files,
    Types,
    Generate(Word),
}

fn rg(cx: &Cx) -> Option<Operation> {
    let (flags, operands) = lexopt(cx.args)?;
    // Values ripgrep rejects while reading its options.
    for (f, v) in &flags {
        let Some(v) = v.as_ref().filter(|v| !v.dynamic) else {
            continue;
        };
        let t = v.text.as_str();
        let ok = match *f {
            "--after-context" | "--before-context" | "--context" | "--max-count"
            | "--max-depth" | "--max-columns" | "--threads" => count(t, false),
            "--color" => matches!(t, "never" | "auto" | "always" | "ansi"),
            "--sort" | "--sortr" => {
                matches!(t, "none" | "path" | "modified" | "accessed" | "created")
            }
            "--engine" => matches!(t, "default" | "pcre2" | "auto"),
            _ => true,
        };
        if !ok {
            return None;
        }
    }
    // `-u` three times at most.
    if flags.iter().filter(|(f, _)| *f == "--unrestricted").count() > 3 {
        return None;
    }
    // Help and version come before everything else (also the config file).
    if let Some(special) = flags.iter().rev().find_map(|(f, _)| match *f {
        "--help" | "--version" | "--pcre2-version" => Some(*f),
        _ => None,
    }) {
        return Some(match special {
            "--help" => help_op("rg"),
            "--version" => version_op("rg"),
            _ => op(Category::Print, "print the PCRE2 version of rg", "version")
                .outputs(vec![Target::Stdout]),
        });
    }
    let config = cx
        .cmd
        .env
        .iter()
        .rev()
        .find(|a| a.name == "RIPGREP_CONFIG_PATH")
        .is_some_and(|a| {
            a.value
                .as_ref()
                .is_some_and(|v| v.dynamic || !v.text.is_empty())
        });
    if config && !has(&flags, &["--no-config"]) {
        return None;
    }
    let mut mode = Mode::Search(Output::Lines);
    for (f, v) in &flags {
        mode = match *f {
            "--files" => Mode::Files,
            "--type-list" => Mode::Types,
            "--generate" => Mode::Generate(v.clone()?),
            "--files-with-matches" => Mode::Search(Output::Matching),
            "--files-without-match" => Mode::Search(Output::NotMatching),
            "--count" => Mode::Search(Output::Count),
            "--count-matches" => Mode::Search(Output::Count),
            "--json" => Mode::Search(Output::Json),
            "--no-json" if mode == Mode::Search(Output::Json) => Mode::Search(Output::Lines),
            _ => continue,
        };
    }
    // The program giving the host name runs in every mode.
    let hostname = value(&flags, "--hostname-bin").filter(|h| h.dynamic || !h.text.is_empty());
    let mut o = match mode {
        Mode::Search(output) => {
            let output = if has(&flags, &["--quiet"]) {
                Output::Quiet
            } else if output == Output::Lines && has(&flags, &["--only-matching"]) {
                Output::Only
            } else {
                output
            };
            rg_search(cx, &flags, operands, output)?
        }
        Mode::Files => rg_files(cx, &flags, &operands),
        Mode::Types => op(Category::Print, "list the file types of `rg`", "file types")
            .outputs(vec![Target::Stdout]),
        Mode::Generate(kind) => {
            let what = match kind.text.as_str() {
                _ if kind.dynamic => return None,
                "man" => "the man page".to_string(),
                k => format!(
                    "the {} completion script",
                    k.strip_prefix("complete-").filter(|s| [
                        "bash",
                        "zsh",
                        "fish",
                        "powershell"
                    ]
                    .contains(s))?
                ),
            };
            op(
                Category::Print,
                &format!("print {what} of `rg`"),
                "generate",
            )
            .outputs(vec![Target::Stdout])
        }
    };
    if let Some(h) = hostname {
        o.phrase
            .push_str(&format!(", running {} for the host name", q(&h.text)));
        o.category = Category::RunCode;
    }
    Some(o)
}

fn rg_search(cx: &Cx, flags: &Flags, operands: Vec<&Word>, output: Output) -> Option<Operation> {
    let mut notes = Notes {
        fixed: last_on(flags, &["--fixed-strings"], &["--no-fixed-strings"]),
        ..Notes::default()
    };
    // The last of `-i`, `-s` and `-S` counts; smart case is decided below.
    let case = flags.iter().rev().find_map(|(f, _)| match *f {
        "--ignore-case" => Some(Some(true)),
        "--case-sensitive" => Some(Some(false)),
        "--smart-case" => Some(None),
        _ => None,
    });
    let regexps = values(flags, "--regexp");
    let pattern_files = values(flags, "--file");
    if let Some(b) = flags.iter().rev().find_map(|(f, _)| match *f {
        "--line-regexp" => Some("whole lines"),
        "--word-regexp" => Some("whole words"),
        _ => None,
    }) {
        notes.list.push(b.into());
    }
    let (mut only, mut skip) = (Vec::new(), Vec::new());
    for (f, v) in flags {
        if let ("--glob" | "--iglob", Some(g)) = (*f, v) {
            match g.text.strip_prefix('!') {
                Some(s) => skip.push(sub_word(g, s)),
                None => only.push(g.clone()),
            }
        }
    }
    notes.only(only.iter().collect());
    let types: Vec<String> = values(flags, "--type")
        .iter()
        .map(|t| t.text.clone())
        .collect();
    if !types.is_empty() {
        notes.list.push(format!("only {} files", list(types)));
    }
    if !skip.is_empty() {
        notes.list.push(format!(
            "skipping {} files",
            list(skip.iter().map(|g| q(&g.text)).collect())
        ));
    }
    // `-u` once: ignored files, twice: hidden ones too (three times: binary files).
    let (mut hidden, mut ignored, mut u) = (false, false, 0);
    for (f, _) in flags {
        match *f {
            "--hidden" => hidden = true,
            "--no-hidden" => hidden = false,
            "--no-ignore" => ignored = true,
            "--ignore" => ignored = false,
            "--unrestricted" => {
                u += 1;
                match u {
                    1 => ignored = true,
                    2 => hidden = true,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    match (hidden, ignored) {
        (true, true) => notes.list.push("including hidden and ignored files".into()),
        (true, false) => notes.list.push("including hidden files".into()),
        (false, true) => notes.list.push("including ignored files".into()),
        (false, false) => {}
    }
    // `--pre` and `-z` turn each other off; an empty `--pre` is none.
    let mut pre: Option<&Word> = None;
    let mut zip = false;
    for (f, v) in flags {
        match (*f, v) {
            ("--pre", Some(p)) => {
                pre = Some(p).filter(|p| p.dynamic || !p.text.is_empty());
                if pre.is_some() {
                    zip = false;
                }
            }
            ("--no-pre", _) => pre = None,
            ("--search-zip", _) => {
                zip = true;
                pre = None;
            }
            ("--no-search-zip", _) => zip = false,
            _ => {}
        }
    }
    if zip {
        notes.list.push("also in compressed files".into());
    }
    let mut reads: Vec<Target> = Vec::new();
    let mut stdin_patterns = false;
    for (f, v) in flags {
        match (*f, v) {
            ("--file", Some(v)) if v.text == "-" && !v.dynamic => {
                stdin_patterns = true;
                reads.push(cx.stdin_target());
            }
            ("--file" | "--ignore-file", Some(v)) => reads.push(cx.target(v)),
            _ => {}
        }
    }
    match case {
        Some(Some(ignore)) => notes.case(ignore),
        // Smart case: ripgrep looks at the patterns; patterns from a file can't be seen.
        Some(None) => {
            if !pattern_files.is_empty() {
                return None;
            }
            let texts: Vec<&Word> = if regexps.is_empty() {
                operands.first().copied().into_iter().collect()
            } else {
                regexps.clone()
            };
            notes.case(smart_case(&texts, notes.fixed)?);
        }
        None => {}
    }
    let s = Search {
        cx,
        invert: last_on(flags, &["--invert-match"], &["--no-invert-match"]),
        regexps,
        pattern_files,
        operands,
        output,
        notes,
        max_count: value(flags, "--max-count"),
        reads,
        no_files: NoFiles::StdinOrHere,
        stdin_patterns,
    };
    let (mut o, searched_files) = s.describe()?;
    if let Some(r) = value(flags, "--replace") {
        o.phrase
            .push_str(&format!(", showing {} in place of each match", q(&r.text)));
    }
    if output == Output::Json {
        o.phrase.push_str(", as JSON");
    }
    // The preprocessor runs for files, not for the standard input.
    if let Some(p) = pre.filter(|_| searched_files) {
        let globs = values(flags, "--pre-glob");
        let which = if globs.is_empty() {
            "each file".to_string()
        } else {
            format!(
                "each {} file",
                list(globs.iter().map(|g| q(&g.text)).collect())
            )
        };
        o.phrase
            .push_str(&format!(", {which} run through {} first", q(&p.text)));
        o.category = Category::RunCode;
    }
    Some(o)
}

/// Whether smart case (`-S`) ignores case for these patterns: when they have a literal
/// character and no capital among them (ripgrep's rule, also for the literals of a
/// bracketed class). `None` for a pattern shlens doesn't read well enough to tell (an
/// expansion, `(?…)`, `\p{…}`, `\x41`, `[:alpha:]`, …).
fn smart_case(patterns: &[&Word], fixed: bool) -> Option<bool> {
    let (mut literal, mut capital) = (false, false);
    let mut see = |c: char| {
        literal = true;
        capital |= c.is_uppercase();
    };
    for w in patterns {
        if w.dynamic {
            return None;
        }
        if fixed {
            w.text.chars().for_each(&mut see);
            continue;
        }
        let mut chars = w.text.chars().peekable();
        let mut class = false;
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next()? {
                    e if e.is_ascii_punctuation() => see(e),
                    'n' | 't' | 'r' | 'f' | 'v' | 'a' => see(' '),
                    'd' | 'D' | 'w' | 'W' | 's' | 'S' | 'b' | 'B' | 'A' | 'z' => {}
                    _ => return None,
                },
                '[' if class && chars.peek() == Some(&':') => return None,
                '[' => class = true,
                ']' if class => class = false,
                '^' | '-' if class => {}
                _ if class => see(c),
                '(' if chars.peek() == Some(&'?') => return None,
                '{' => {
                    // A repetition: `{2}`, `{2,5}`.
                    for d in chars.by_ref() {
                        match d {
                            '}' => break,
                            '0'..='9' | ',' => {}
                            _ => return None,
                        }
                    }
                }
                '.' | '^' | '$' | '|' | '(' | ')' | '*' | '+' | '?' => {}
                _ => see(c),
            }
        }
    }
    Some(literal && !capital)
}

/// `rg --files`: the files it would search, listed.
fn rg_files(cx: &Cx, flags: &Flags, operands: &[&Word]) -> Operation {
    let dirs = cx.files_phrase(operands).unwrap_or_else(|| cx.here());
    let globs: Vec<String> = flags
        .iter()
        .filter_map(|(f, v)| match (*f, v) {
            ("--glob" | "--iglob", Some(g)) if !g.text.starts_with('!') => Some(q(&g.text)),
            _ => None,
        })
        .collect();
    let phrase = if globs.is_empty() {
        format!("list files under {dirs}")
    } else {
        format!("list {} files under {dirs}", list(globs))
    };
    // `--ignore-file` is read while walking; patterns are not read when nothing is searched.
    let mut inputs: Vec<Target> = values(flags, "--ignore-file")
        .iter()
        .map(|w| cx.target(w))
        .collect();
    if !operands.is_empty() || cx.io.args_from_stdin {
        inputs.extend(cx.inputs(operands));
    } else {
        inputs.push(cx.target(&here_word(cx)));
    }
    op(Category::Find, &phrase, "list files")
        .inputs(inputs)
        .outputs(vec![Target::Stdout])
}

/// `.`, the folder a tool searches when given none.
pub(super) fn here_word(cx: &Cx) -> Word {
    Word {
        text: ".".into(),
        dynamic: false,
        glob: false,
        span: cx.cmd.span,
    }
}

/// Whether ripgrep reads a `< file` as its standard input: only a regular file (or a pipe
/// or socket) is one; for a device (`/dev/null`, `/dev/tty`) or a folder it searches the
/// current folder. `None` when that is not known: an expansion, `/dev/stdin`, `/dev/fd/N`.
/// Any other path is taken as a file (a folder named without a trailing `/` is not seen).
pub(super) fn readable_stdin(f: &Word) -> Option<bool> {
    let t = f.text.as_str();
    if f.dynamic
        || matches!(t, "/dev/stdin" | "/dev/stdout" | "/dev/stderr")
        || t.starts_with("/dev/fd/")
        || t.starts_with("/proc/")
    {
        return None;
    }
    let device = t
        .strip_prefix("/dev/")
        .is_some_and(|name| !name.is_empty() && !name.contains('/'));
    let last = t.rsplit('/').next().unwrap_or(t);
    let folder = t.ends_with('/') || matches!(last, "." | "..") || t == "~";
    Some(!device && !folder)
}

// ------------------------------------------------------------------ the search

/// What a search prints.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Lines,
    Matching,
    NotMatching,
    Count,
    Only,
    Json,
    Quiet,
}

/// Where a search reads when no file is named.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NoFiles {
    /// grep: the standard input.
    Stdin,
    /// grep `-r`: the current folder.
    Here,
    /// ripgrep: the standard input when it is a pipe, a file or text, unless the patterns
    /// came from it; else the current folder.
    StdinOrHere,
}

#[derive(Default)]
struct Notes {
    ignore_case: bool,
    fixed: bool,
    /// Notes after "ignoring case" and "plain text".
    list: Vec<String>,
}

impl Notes {
    fn case(&mut self, ignore: bool) {
        self.ignore_case = ignore;
    }

    fn only(&mut self, globs: Vec<&Word>) {
        if !globs.is_empty() {
            self.list.push(format!(
                "only {} files",
                list(globs.iter().map(|g| q(&g.text)).collect())
            ));
        }
    }

    fn all(&self) -> Vec<String> {
        let mut all = Vec::new();
        if self.ignore_case {
            all.push("ignoring case".to_string());
        }
        if self.fixed {
            all.push("plain text".to_string());
        }
        all.extend(self.list.iter().cloned());
        all
    }
}

struct Search<'a> {
    cx: &'a Cx<'a>,
    invert: bool,
    /// `-e` values and `-f` files, in order.
    regexps: Vec<&'a Word>,
    pattern_files: Vec<&'a Word>,
    /// The operands: the pattern first unless `-e` or `-f` gave one, then the files.
    operands: Vec<&'a Word>,
    output: Output,
    notes: Notes,
    max_count: Option<&'a Word>,
    /// Files options name (pattern files, ignore and exclude lists), read first.
    reads: Vec<Target>,
    no_files: NoFiles,
    /// `-f -`: the standard input holds the patterns.
    stdin_patterns: bool,
}

impl Search<'_> {
    /// The operation, and whether it reads files (not only the standard input).
    fn describe(self) -> Option<(Operation, bool)> {
        let cx = self.cx;
        let mut operands = self.operands;
        let from_options = !self.regexps.is_empty() || !self.pattern_files.is_empty();
        // The first operand is the pattern; words appended at runtime would be.
        let pattern_word = if from_options {
            None
        } else {
            if operands.is_empty() {
                return None;
            }
            let p = operands.remove(0);
            if may_split(p) {
                return None;
            }
            Some(p)
        };
        let mut parts: Vec<String> = self.regexps.iter().map(|w| w.text.clone()).collect();
        let mut shown: Vec<String> = parts.iter().map(|p| q(p)).collect();
        for f in &self.pattern_files {
            let from = if f.text == "-" && !f.dynamic {
                "the input".to_string()
            } else {
                f.text.clone()
            };
            shown.push(format!("patterns from {from}"));
        }
        if let Some(p) = pattern_word {
            parts.push(p.text.clone());
            shown.push(q(&p.text));
        }
        let pattern = if parts.is_empty() {
            shown.join(" or ")
        } else {
            parts.join("` or `")
        };
        let shown_pattern = shown.join(" or ");
        let short_pattern = q(&pattern);
        // `-` on its own is the standard input.
        let only_dash =
            !operands.is_empty() && operands.iter().all(|w| w.text == "-" && !w.dynamic);
        let reads_stdin = match self.no_files {
            _ if only_dash => true,
            _ if !operands.is_empty() || cx.io.args_from_stdin => false,
            NoFiles::Stdin => true,
            NoFiles::Here => false,
            _ if self.stdin_patterns => false,
            NoFiles::StdinOrHere => match &cx.io.stdin {
                Stdin::Pipe | Stdin::Text(_) => true,
                Stdin::File(f) => readable_stdin(f)?,
                Stdin::Terminal => false,
            },
        };
        // ripgrep refuses to search the standard input it read the patterns from.
        if self.stdin_patterns && operands.iter().any(|w| w.text == "-" && !w.dynamic) {
            return None;
        }
        let here = !reads_stdin && operands.is_empty() && !cx.io.args_from_stdin;
        let where_ = if reads_stdin {
            match &cx.io.stdin {
                Stdin::Pipe | Stdin::Text(_) => None,
                Stdin::File(f) => Some(f.text.clone()),
                Stdin::Terminal => Some("stdin".into()),
            }
        } else if here {
            Some(cx.here())
        } else {
            cx.files_phrase(&operands)
        };
        let filter = reads_stdin && matches!(cx.io.stdin, Stdin::Pipe | Stdin::Text(_));
        let quiet = self.output == Output::Quiet;
        let invert = self.invert;
        let mut phrase = if quiet {
            format!(
                "check whether {} contains {shown_pattern}",
                where_.clone().unwrap_or_else(|| "the input".into())
            )
        } else if filter {
            let verb = if invert { "drop" } else { "keep" };
            format!("{verb} lines matching {shown_pattern}")
        } else if invert {
            format!(
                "show {} without the lines matching {shown_pattern}",
                where_.clone().unwrap_or_default()
            )
        } else if pattern.is_empty() {
            // An empty pattern matches every line.
            format!("search {}", where_.clone().unwrap_or_default())
        } else {
            format!(
                "search {} for {shown_pattern}",
                where_.clone().unwrap_or_default()
            )
        };
        let notes = self.notes.all();
        if !notes.is_empty() {
            phrase = format!("{phrase} ({})", notes.join(", "));
        }
        match self.output {
            Output::Matching => phrase.push_str(", list matching files"),
            Output::NotMatching => phrase.push_str(", list files without a match"),
            Output::Count => phrase.push_str(", count matches"),
            Output::Only => phrase.push_str(", print only the matches"),
            Output::Lines | Output::Json | Output::Quiet => {}
        }
        // A negative count (grep) is no limit.
        if !quiet && let Some(m) = self.max_count.filter(|m| !m.text.starts_with('-')) {
            phrase.push_str(&format!(
                ", stop after {} per file",
                if m.text == "1" {
                    "1 match".to_string()
                } else {
                    format!("{} matches", m.text)
                }
            ));
        }
        let short = if filter || invert {
            format!("{} {short_pattern}", if invert { "drop" } else { "keep" })
        } else if quiet {
            format!("check for {short_pattern}")
        } else {
            format!("search for {short_pattern}")
        };
        let mut inputs = self.reads;
        let searched = if reads_stdin {
            vec![cx.stdin_target()]
        } else if here {
            vec![cx.target(&here_word(cx))]
        } else {
            cx.inputs(&operands)
        };
        let files = !reads_stdin;
        for t in searched {
            if !inputs.contains(&t) {
                inputs.push(t);
            }
        }
        let o = op(Category::Search, &phrase, &short)
            .inputs(inputs)
            .outputs(vec![Target::Stdout])
            .details(Details::Search {
                pattern,
                fixed: self.notes.fixed,
                ignore_case: self.notes.ignore_case,
                invert,
            });
        Some((o, files))
    }
}
