//! Reading, searching, transforming and querying text.
//!
//! The option tables follow `--help` of GNU coreutils 9.7 and uutils coreutils 0.10.0
//! (`cat`, `head`, `sort`, …), checked against both binaries, as in `files.rs`; the
//! other tools name their implementation and version at their table. An option not in
//! a table leaves the command unknown, and so do options and scripts that run programs
//! or write files shlens doesn't describe (`sort --compress-program`, sed's `w` and `e`
//! commands).

use super::{
    Cx, EXACT, GNU, OpExt, Stdin, Syntax, dash_files, line_count, list, op, plural, q, strict,
    sub_word, suffix,
};
use crate::ir::{Category, Details, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "cat" => cat(cx),
        "head" | "tail" => head_tail(cx),
        "tac" => simple_read(
            cx,
            TAC,
            "show {} in reverse line order",
            "reverse the line order",
            "reverse lines",
        ),
        "nl" => simple_read(
            cx,
            NL,
            "show {} with line numbers",
            "number the lines",
            "number lines",
        ),
        "xxd" => xxd(cx),
        "od" => od(cx),
        "hexdump" => hexdump(cx),
        "strings" => strings(cx),
        "zcat" => zcat(cx),
        "less" | "more" => pager(cx),
        "sed" => sed(cx),
        "awk" | "gawk" | "mawk" | "nawk" => awk(cx),
        "sort" => sort(cx),
        "uniq" => uniq(cx),
        "cut" => cut(cx),
        "tr" => tr(cx),
        "rev" => transform(cx, REV, EXACT, "reverse each line", "reverse lines"),
        "fold" => fold(cx),
        "expand" | "unexpand" => expand(cx),
        "paste" => {
            let a = args!(cx, PASTE, GNU);
            let what = cx
                .files_phrase(&a.operands)
                .unwrap_or_else(|| "input lines".into());
            Some(
                op(
                    Category::Transform,
                    &format!("merge lines of {what} side by side"),
                    "merge lines",
                )
                .inputs(cx.inputs(&a.operands))
                .outputs(vec![Target::Stdout]),
            )
        }
        "column" => {
            let a = args!(cx, COLUMN, GNU);
            let what = cx
                .files_phrase(&a.operands)
                .unwrap_or_else(|| "the input".into());
            let phrase = if a.has(&["--table"]) {
                format!("align {what} as a table")
            } else {
                format!("arrange {what} in columns")
            };
            Some(
                op(Category::Transform, &phrase, "align columns")
                    .inputs(cx.inputs(&a.operands))
                    .outputs(vec![Target::Stdout]),
            )
        }
        "join" => {
            let a = args!(cx, JOIN, GNU);
            if a.operands.len() != 2 {
                return None;
            }
            Some(
                op(
                    Category::Transform,
                    &format!(
                        "join {} on a common field",
                        list(a.operands.iter().map(|w| cx.show(w)).collect())
                    ),
                    "join files",
                )
                .inputs(cx.inputs(&a.operands))
                .outputs(vec![Target::Stdout]),
            )
        }
        "wc" => wc(cx),
        "comm" => comm(cx),
        "diff" | "cmp" => diff(cx),
        "md5sum" | "sha1sum" | "sha256sum" | "sha512sum" | "cksum" | "b2sum" => checksum(cx),
        "jq" => jq(cx),
        "yq" => yq(cx),
        "sqlite3" => sqlite(cx),
        "html-to-markdown" => {
            // No implementation is known well enough to read options: none are taken.
            let a = args!(cx, "", EXACT);
            Some(
                op(
                    Category::Transform,
                    &format!(
                        "convert{} from HTML to Markdown",
                        suffix("", cx.files_phrase(&a.operands))
                    ),
                    "HTML to Markdown",
                )
                .inputs(cx.inputs(&a.operands))
                .outputs(vec![Target::Stdout]),
            )
        }
        _ => None,
    }
}

/// `-NUM` (and `+NUM` where `plus`) as the first word, followed by letters of `letters`:
/// the obsolete count of head, tail, fold, expand and strings. The digits and the
/// letters, and the other words.
fn obsolete_count<'w>(
    words: &'w [Word],
    plus: bool,
    letters: &str,
) -> Option<(String, String, &'w [Word])> {
    let first = words.first()?;
    if first.dynamic {
        return None;
    }
    let rest = first
        .text
        .strip_prefix('-')
        .or_else(|| first.text.strip_prefix('+').filter(|_| plus))?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let after = &rest[digits.len()..];
    if digits.is_empty() || !after.chars().all(|c| letters.contains(c)) {
        return None;
    }
    let sign = if first.text.starts_with('+') { "+" } else { "" };
    Some((format!("{sign}{digits}"), after.to_string(), &words[1..]))
}

// ------------------------------------------------------------------ reading

/// `cat` of GNU coreutils 9.7 and uutils 0.10.0.
const CAT: &str = "-A|--show-all -b|--number-nonblank -e -E|--show-ends -n|--number \
    -s|--squeeze-blank -t -T|--show-tabs -u -v|--show-nonprinting --help --version";

fn cat(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, CAT, GNU);
    if a.operands.is_empty() && !cx.io.args_from_stdin {
        return Some(match &cx.io.stdin {
            Stdin::Text(t) => {
                let n = line_count(&t.text);
                op(
                    Category::Print,
                    &format!("print {} of text", plural(n, "line", "lines")),
                    "print text",
                )
                .outputs(vec![Target::Stdout])
            }
            Stdin::File(f) => op(
                Category::Read,
                &format!("show {}", f.text),
                &format!("read {}", f.text),
            )
            .inputs(vec![cx.redirect_target(f)])
            .outputs(vec![Target::Stdout]),
            _ => op(Category::Read, "pass the input through", "pass through")
                .inputs(vec![Target::Stdin])
                .outputs(vec![Target::Stdout]),
        });
    }
    let files = cx.files_phrase(&a.operands).unwrap_or_default();
    let (phrase, short) = if a.operands.len() > 1 && cx.io.stdout_to.is_some() {
        (format!("concatenate {files}"), "concatenate".to_string())
    } else if cx.io.piped_out {
        (format!("read {files}"), format!("read {files}"))
    } else {
        (format!("show {files}"), format!("read {files}"))
    };
    let phrase = if a.has(&["--number", "--number-nonblank"]) {
        format!("{phrase} with line numbers")
    } else {
        phrase
    };
    Some(
        op(Category::Read, &phrase, &short)
            .inputs(cx.inputs(&a.operands))
            .outputs(vec![Target::Stdout]),
    )
}

/// `head` / `tail` of GNU coreutils 9.7 and uutils 0.10.0 (`--debug` and `--use-polling`
/// are uutils'; `-f` is a switch, only `--follow` takes a value), and their obsolete
/// first word (`head -20`, `tail -5f`, `tail +3`).
const HEAD: &str = "-c|--bytes= -n|--lines= -q|--quiet|--silent -v|--verbose \
    -z|--zero-terminated --help --version";
const TAIL: &str = "-c|--bytes= -f --follow=? -F -n|--lines= --max-unchanged-stats= \
    --pid= -q|--quiet|--silent --retry -s|--sleep-interval= -v|--verbose \
    -z|--zero-terminated --debug --use-polling --help --version";

fn head_tail(cx: &Cx) -> Option<Operation> {
    let head = cx.name == "head";
    let (table, letters) = if head {
        (HEAD, "bkmclqvz")
    } else {
        (TAIL, "bclf")
    };
    let mut obsolete: Option<(String, String)> = None;
    let a = match obsolete_count(cx.args, !head, letters) {
        Some((count, after, rest)) => {
            obsolete = Some((count, after));
            let a = args!(cx, rest, table, GNU);
            // tail takes the old form only alone with one file.
            if !head && (!a.flags.is_empty() || a.operands.len() > 1) {
                return None;
            }
            a
        }
        None => args!(cx, table, GNU),
    };
    let (obsolete_count, obsolete_letters) = obsolete.unwrap_or_default();
    let follow = !head && (a.has(&["-f", "--follow", "-F"]) || obsolete_letters.contains('f'));
    let bytes_obsolete = obsolete_letters.contains(['c', 'b', 'k', 'm']) && !head
        || head && obsolete_letters.contains('c');
    let (count, unit) = if let Some(c) = a.value(&["--bytes"]) {
        (c.text.clone(), "bytes")
    } else if let Some(n) = a.value(&["--lines"]) {
        (n.text.clone(), "lines")
    } else if !obsolete_count.is_empty() {
        let unit = if bytes_obsolete { "bytes" } else { "lines" };
        let multiplier: String = obsolete_letters
            .chars()
            .filter(|c| head && "bkm".contains(*c))
            .collect();
        (format!("{obsolete_count}{multiplier}"), unit)
    } else {
        ("10".into(), "lines")
    };
    let src = cx.source_phrase(&a.operands);
    let (phrase, short) = if follow {
        let s = src.clone().unwrap_or_else(|| "the input".into());
        (format!("follow {s} as it grows"), format!("follow {s}"))
    } else if let Some(from) = count.strip_prefix('+').filter(|_| !head) {
        let one = &unit[..unit.len() - 1];
        match src.clone() {
            Some(s) => (
                format!("show {s} from {one} {from} on"),
                format!("from {one} {from}"),
            ),
            None => (
                format!("skip to {one} {from}"),
                format!("from {one} {from}"),
            ),
        }
    } else if let Some(n) = count.strip_prefix('-').filter(|_| head) {
        (
            format!("all but the last {n} {unit}{}", suffix("of", src.clone())),
            format!("all but last {n} {unit}"),
        )
    } else {
        let which = if head { "first" } else { "last" };
        let s = count.trim_start_matches('-');
        let amount = if s == "1" {
            format!("{which} {}", &unit[..unit.len() - 1])
        } else {
            format!("{which} {s} {unit}")
        };
        if cx.in_pipe() && a.operands.is_empty() {
            (format!("keep the {amount}"), amount)
        } else {
            (format!("show the {amount}{}", suffix("of", src)), amount)
        }
    };
    Some(
        op(Category::Read, &phrase, &short)
            .inputs(cx.inputs(&a.operands))
            .outputs(vec![Target::Stdout]),
    )
}

/// `tac` and `nl` of GNU coreutils 9.7 and uutils 0.10.0.
const TAC: &str = "-b|--before -r|--regex -s|--separator= --help --version";
const NL: &str = "-b|--body-numbering= -d|--section-delimiter= -f|--footer-numbering= \
    -h|--header-numbering= -i|--line-increment= -l|--join-blank-lines= \
    -n|--number-format= -p|--no-renumber -s|--number-separator= \
    -v|--starting-line-number= -w|--number-width= --help --version";

/// `with_source` has a `{}` for the file; `piped` is used without one.
fn simple_read(
    cx: &Cx,
    table: &'static str,
    with_source: &str,
    piped: &str,
    short: &str,
) -> Option<Operation> {
    let a = args!(cx, table, GNU);
    Some(read_op(cx, &a.operands, with_source, piped, short))
}

fn read_op(cx: &Cx, operands: &[&Word], with_source: &str, piped: &str, short: &str) -> Operation {
    let phrase = match cx.source_phrase(operands) {
        Some(src) => with_source.replace("{}", &src),
        None => piped.to_string(),
    };
    op(Category::Read, &phrase, short)
        .inputs(cx.inputs(operands))
        .outputs(vec![Target::Stdout])
}

/// `od` of GNU coreutils 9.7 and uutils 0.10.0 (`-D`, `-F`, `-H`, `-I`, `-L`, `-O`, `-X`,
/// `-e`, `-h` are uutils'). `-S` takes a value in both; `-w` and `--strings` take one
/// only attached in GNU od, also the next word in uutils': taken only attached.
const OD: &str = "-A|--address-radix= --endian= -j|--skip-bytes= -N|--read-bytes= \
    -S= --strings=? -t|--format= -v|--output-duplicates -w|--width=? --traditional --help \
    --version -a -b -c -d -f -i -l -o -s -x -D -F -H -I -L -O -X -e -h";

fn od(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, OD, GNU);
    if a.detached(&["--strings", "--width"]) && !a.operands.is_empty() {
        return None;
    }
    // `od [FILE] [[+]OFFSET[.][b]]`: an operand after the first that may be an offset.
    if a.operands.iter().skip(1).any(|w| {
        w.text.starts_with('+') || w.text.chars().next().is_some_and(|c| c.is_ascii_digit())
    }) || a.has(&["--traditional"])
    {
        return None;
    }
    Some(read_op(
        cx,
        &a.operands,
        "dump the bytes of {}",
        "dump the bytes",
        "dump bytes",
    ))
}

/// `hexdump` of util-linux 2.42.
const HEXDUMP: &str = "-b|--one-byte-octal -X|--one-byte-hex -c|--one-byte-char \
    -C|--canonical -d|--two-bytes-decimal -o|--two-bytes-octal -x|--two-bytes-hex \
    -L|--color=? -e|--format= -f|--format-file= -n|--length= -s|--skip= \
    -v|--no-squeezing -h|--help -V|--version";

fn hexdump(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, HEXDUMP, GNU);
    let mut o = read_op(
        cx,
        &a.operands,
        "dump the bytes of {}",
        "dump the bytes",
        "dump bytes",
    );
    if let Some(f) = a.value(&["--format-file"]) {
        o.inputs.push(cx.target(f));
    }
    Some(o)
}

/// `strings` of GNU binutils 2.46 (getopt_long; `-NUM` is `-n NUM`). Left out: `@FILE`
/// (options read from a file) and `-` (an option there, `--all`).
const STRINGS: &str = "-a|--all -d|--data -f|--print-file-name -n|--bytes= -t|--radix= \
    -w|--include-all-whitespace -o -T|--target= -e|--encoding= --unicode= -U= \
    -s|--output-separator= -h|--help -v|-V|--version";

fn strings(cx: &Cx) -> Option<Operation> {
    let a = match obsolete_count(cx.args, false, "") {
        Some((_, _, rest)) => args!(cx, rest, STRINGS, GNU),
        None => args!(cx, STRINGS, GNU),
    };
    if a.operands
        .iter()
        .any(|w| w.text.starts_with('@') || w.text == "-")
    {
        return None;
    }
    Some(read_op(
        cx,
        &a.operands,
        "extract printable strings from {}",
        "extract printable strings",
        "extract strings",
    ))
}

fn zcat(cx: &Cx) -> Option<Operation> {
    if super::modern::env_set(cx, &["GZIP"]) {
        return None;
    }
    let a = args!(cx, super::files::GZIP, GNU);
    // They make zcat list, test or compress instead.
    if a.has(&["--list", "--test", "--license", "--recursive", "--force"]) {
        return None;
    }
    Some(read_op(
        cx,
        &a.operands,
        "show {} decompressed",
        "decompress",
        "decompress",
    ))
}

/// The options of less 668 that only change how it shows the text (`less --help`; long
/// names abbreviated). Others leave the command unknown: `-o` / `-O` write a log file,
/// `-k` reads key bindings, `-t` / `-T` tags, `+CMD` runs commands, and a `LESS`,
/// `LESSOPEN` or `LESSKEYIN` from the command's environment adds options or runs a
/// program. `more` of util-linux 2.42 (`-NUM`, `+NUM` and `+/PATTERN` say where it
/// starts).
const LESS: &str = "-R|--RAW-CONTROL-CHARS -r|--raw-control-chars -S|--chop-long-lines \
    -N|--LINE-NUMBERS -n|--line-numbers -F|--quit-if-one-screen -X|--no-init \
    -i|--ignore-case -I|--IGNORE-CASE -M|--LONG-PROMPT -m|--long-prompt -E|--QUIT-AT-EOF \
    -e|--quit-at-eof -K|--quit-on-intr -Q|--QUIET|--SILENT -q|--quiet|--silent \
    -s|--squeeze-blank-lines -w|--hilite-unread -W|--HILITE-UNREAD -x|--tabs= \
    -j|--jump-target= -z|--window= -y|--max-forw-scroll= -h|--max-back-scroll= \
    -b|--buffers= -p|--pattern= -P|--prompt= -#|--shift= -?|--help -V|--version";
const MORE: &str = "-d|--silent -f|--logical -l|--no-pause -c|--print-over \
    -p|--clean-print -e|--exit-on-eof -s|--squeeze -u|--plain -n|--lines= -h|--help \
    -V|--version";

fn pager(cx: &Cx) -> Option<Operation> {
    if super::modern::env_set(cx, &["LESS", "LESSOPEN", "LESSKEYIN", "MORE"]) {
        return None;
    }
    let a = if cx.name == "less" {
        args!(cx, LESS, GNU)
    } else {
        let words = obsolete_count(cx.args, false, "").map_or(cx.args, |(_, _, rest)| rest);
        args!(cx, words, MORE, GNU)
    };
    // `more +NUM` / `+/PATTERN`: where it starts.
    let operands: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .filter(|w| cx.name == "less" || !w.text.starts_with('+'))
        .collect();
    if operands.iter().any(|w| w.text.starts_with('+')) {
        return None;
    }
    Some(read_op(
        cx,
        &operands,
        "page through {}",
        "page through the input",
        "page",
    ))
}

/// `rev` of util-linux 2.42.
const REV: &str = "-0|--zero -h|--help -V|--version";

fn transform(
    cx: &Cx,
    table: &'static str,
    syntax: Syntax,
    phrase: &str,
    short: &str,
) -> Option<Operation> {
    let a = args!(cx, table, syntax);
    Some(transform_op(cx, &a.operands, phrase, short))
}

fn transform_op(cx: &Cx, operands: &[&Word], phrase: &str, short: &str) -> Operation {
    let phrase = format!("{phrase}{}", suffix("of", cx.files_phrase(operands)));
    op(Category::Transform, &phrase, short)
        .inputs(cx.inputs(operands))
        .outputs(vec![Target::Stdout])
}

/// `fold` of GNU coreutils 9.7 and uutils 0.10.0 (`-c` is uutils'; `-NUM` is the width).
const FOLD: &str = "-b|--bytes -c|--characters -s|--spaces -w|--width= --help --version";

fn fold(cx: &Cx) -> Option<Operation> {
    let (width, a) = match obsolete_count(cx.args, false, "") {
        Some((n, _, rest)) => (Some(n), args!(cx, rest, FOLD, GNU)),
        None => (None, args!(cx, FOLD, GNU)),
    };
    let w = a
        .value(&["--width"])
        .map(|w| w.text.clone())
        .or(width)
        .unwrap_or_else(|| "80".into());
    let what = cx
        .files_phrase(&a.operands)
        .map(|f| format!(" of {f}"))
        .unwrap_or_default();
    Some(
        op(
            Category::Transform,
            &format!("wrap the lines{what} at {w} characters"),
            "wrap lines",
        )
        .inputs(cx.inputs(&a.operands))
        .outputs(vec![Target::Stdout]),
    )
}

/// `expand` / `unexpand` of GNU coreutils 9.7 and uutils 0.10.0 (`-U` and unexpand's
/// `-f` are uutils'; `-NUM` is the tab size).
const EXPAND: &str = "-i|--initial -t|--tabs= -U|--no-utf8 --help --version";
const UNEXPAND: &str = "-a|--all -f|--first-only -t|--tabs= -U|--no-utf8 --help --version";

fn expand(cx: &Cx) -> Option<Operation> {
    let (table, phrase, short) = if cx.name == "expand" {
        (EXPAND, "convert tabs to spaces", "tabs to spaces")
    } else {
        (UNEXPAND, "convert spaces to tabs", "spaces to tabs")
    };
    let words = obsolete_count(cx.args, false, "").map_or(cx.args, |(_, _, rest)| rest);
    let a = args!(cx, words, table, GNU);
    Some(transform_op(cx, &a.operands, phrase, short))
}

/// `paste` and `join` of GNU coreutils 9.7 and uutils 0.10.0.
const PASTE: &str = "-d|--delimiters= -s|--serial -z|--zero-terminated --help --version";
const JOIN: &str = "-a= -e= -i|--ignore-case -j= -o= -t= -v= -1= -2= --check-order \
    --nocheck-order --header -z|--zero-terminated --help --version";

/// `column` of util-linux 2.42. Left out: `-n` (a value here, a switch in BSD `column`).
const COLUMN: &str = "-t|--table --table-name= -O|--table-order= --table-colorscheme= \
    -C|--table-column= -N|--table-columns= -l|--table-columns-limit= \
    -E|--table-noextreme= -d|--table-noheadings -m|--table-maxout \
    -e|--table-header-repeat -K|--table-header-as-columns -H|--table-hide= \
    -R|--table-right= -T|--table-truncate= -W|--table-wrap= --wrap-separator= \
    -L|--keep-empty-lines -J|--json -r|--tree= -i|--tree-id= -p|--tree-parent= \
    -c|--output-width= -o|--output-separator= -s|--input-separator|--separator= \
    -x|--fillrows -S|--use-spaces= --color=? -h|--help -V|--version";

/// `comm` of GNU coreutils 9.7 and uutils 0.10.0.
const COMM: &str = "-1 -2 -3 --check-order --nocheck-order --output-delimiter= --total \
    -z|--zero-terminated --help --version";

fn comm(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, COMM, GNU);
    if a.operands.len() != 2 {
        return None;
    }
    let what = list(a.operands.iter().map(|w| cx.show(w)).collect());
    let hide = |c: &str| a.has(&[c]);
    let mode = match (hide("-1"), hide("-2"), hide("-3")) {
        (true, true, false) => "lines in both",
        (false, true, true) => "lines only in the first",
        (true, false, true) => "lines only in the second",
        _ => "common and unique lines",
    };
    Some(
        op(
            Category::Compare,
            &format!("compare sorted {what}: {mode}"),
            &format!("compare {what}"),
        )
        .inputs(cx.inputs(&a.operands))
        .outputs(vec![Target::Stdout]),
    )
}

/// `diff` of GNU diffutils 3.12 (`-NUM` is no longer an option there). Left out: `-l` /
/// `--paginate` (runs `pr`).
const DIFF: &str = "--normal -q|--brief -s|--report-identical-files -c -C= --context=? \
    -u -U= --unified=? -e|--ed -n|--rcs -y|--side-by-side -W|--width= --left-column \
    --suppress-common-lines -p|--show-c-function -F|--show-function-line= --label= \
    -t|--expand-tabs -T|--initial-tab --tabsize= --suppress-blank-empty -r|--recursive \
    --no-dereference -N|--new-file --unidirectional-new-file --ignore-file-name-case \
    --no-ignore-file-name-case -x|--exclude= -X|--exclude-from= -S|--starting-file= \
    --from-file= --to-file= -i|--ignore-case -E|--ignore-tab-expansion \
    -Z|--ignore-trailing-space -b|--ignore-space-change -w|--ignore-all-space \
    -B|--ignore-blank-lines -I|--ignore-matching-lines= -a|--text --strip-trailing-cr \
    -D|--ifdef= --old-group-format= --new-group-format= --unchanged-group-format= \
    --changed-group-format= --line-format= --old-line-format= --new-line-format= \
    --unchanged-line-format= -d|--minimal --horizon-lines= --speed-large-files --color=? \
    --palette= --help -v|--version";

/// `cmp` of GNU diffutils 3.12.
const CMP: &str = "-b|--print-bytes -i|--ignore-initial= -l|--verbose -n|--bytes= \
    -s|--quiet|--silent --help -v|--version";

fn diff(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, if cx.name == "diff" { DIFF } else { CMP }, GNU);
    // `cmp FILE1 [FILE2 [SKIP1 [SKIP2]]]`
    let files: Vec<&Word> = if cx.name == "cmp" {
        if a.operands.len() > 4 {
            return None;
        }
        a.operands.iter().take(2).copied().collect()
    } else {
        a.operands.clone()
    };
    let mut inputs = cx.inputs(&files);
    let mut what = list(files.iter().map(|w| cx.show(w)).collect());
    for f in a.values(&["--from-file", "--to-file"]) {
        inputs.push(cx.target(f));
        what = if what.is_empty() {
            cx.show(f)
        } else {
            format!("{what} with {}", cx.show(f))
        };
    }
    if let Some(f) = a.value(&["--exclude-from"]) {
        inputs.push(cx.target(f));
    }
    let mut phrase = format!("compare {what}");
    if a.has(&["--recursive"]) {
        phrase.push_str(" (recursively)");
    }
    if a.has(&["--brief", "--quiet"]) || cx.name == "cmp" {
        phrase.push_str(", report only whether they differ");
    }
    Some(
        op(Category::Compare, &phrase, &format!("compare {what}"))
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
    )
}

/// `md5sum`, `sha1sum`, `sha256sum`, `sha512sum`, `b2sum` (`-l`) and `cksum` of GNU
/// coreutils 9.7 and uutils 0.10.0 (`-b` is GNU's).
const SUM: &str = "-b|--binary -c|--check --tag -t|--text -z|--zero --ignore-missing \
    --quiet --status --strict -w|--warn --help --version";
const B2SUM: &str = "-b|--binary -c|--check -l|--length= --tag -t|--text -z|--zero \
    --ignore-missing --quiet --status --strict -w|--warn --help --version";
const CKSUM: &str = "-a|--algorithm= --base64 -c|--check -l|--length= --raw --tag \
    --untagged -z|--zero --ignore-missing --quiet --status --strict -w|--warn --debug \
    --help --version";

fn checksum(cx: &Cx) -> Option<Operation> {
    let table = match cx.name {
        "cksum" => CKSUM,
        "b2sum" => B2SUM,
        _ => SUM,
    };
    let a = args!(cx, table, GNU);
    let algo = cx.name.trim_end_matches("sum");
    let algo = if algo.is_empty() || algo == "ck" {
        "checksum"
    } else {
        algo
    };
    let what = cx
        .source_phrase(&a.operands)
        .unwrap_or_else(|| "the input".into());
    let phrase = if a.has(&["--check"]) {
        format!("verify {} checksums listed in {what}", algo.to_uppercase())
    } else {
        format!("compute {} checksum of {what}", algo.to_uppercase())
    };
    Some(
        op(Category::Compare, &phrase, "checksum")
            .inputs(cx.inputs(&a.operands))
            .outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ sed / awk

/// GNU sed 4.9 (getopt_long; `-i[SUFFIX]` / `--in-place[=SUFFIX]` take the suffix only
/// attached). BSD sed's `-i ''` (no backup, the empty word is no script) is read too.
const SED: &str = "-n|--quiet|--silent --debug -e|--expression= -f|--file= \
    --follow-symlinks -i|--in-place=? -l|--line-length= --posix -E|-r|--regexp-extended \
    -s|--separate --sandbox -u|--unbuffered -z|--null-data --help --version";

fn sed(cx: &Cx) -> Option<Operation> {
    // BSD sed's `-i ''`: drop the empty word after an `-i` that ends its word.
    let mut words: Vec<Word> = Vec::new();
    let mut it = cx.args.iter().peekable();
    while let Some(w) = it.next() {
        let t = w.text.as_str();
        let ends_in_place = t == "--in-place"
            || (t.len() > 1 && t.starts_with('-') && !t.starts_with("--") && t.ends_with('i'));
        words.push(w.clone());
        if ends_in_place && it.peek().is_some_and(|n| n.text.is_empty() && !n.dynamic) {
            it.next();
        }
    }
    let a = args!(cx, &words, SED, GNU);
    let in_place = a.has(&["--in-place"]);
    let quiet = a.has(&["--quiet"]);
    let mut operands = a.operands.clone();
    let scripts: Vec<&Word> = a.values(&["--expression"]);
    let script_files: Vec<&Word> = a.values(&["--file"]);
    let mut script_word: Option<&Word> = None;
    let script: Option<String> = if !script_files.is_empty() {
        None
    } else if !scripts.is_empty() {
        Some(
            scripts
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    } else if !operands.is_empty() {
        let w = operands.remove(0);
        script_word = Some(w);
        Some(w.text.clone())
    } else {
        return None;
    };
    // Only scripts read to the end by sed's rules, that neither read nor write files
    // nor run commands.
    let script_words: Vec<&Word> = scripts.iter().copied().chain(script_word).collect();
    let placeholder = cx.io.placeholder.as_ref().map(|(token, _)| token.as_str());
    if !script_words.is_empty() && !sed_script_is_plain(&script_words, placeholder) {
        return None;
    }
    // `-` among the files is the standard input; nothing of it is edited in place.
    if in_place {
        operands.retain(|w| w.text != "-" || w.dynamic);
    } else {
        dash_files(&mut operands, 0);
    }
    let files = cx.files_phrase(&operands);
    let mut inputs = cx.inputs(&operands);
    inputs.extend(script_files.iter().map(|f| cx.target(f)));
    let mut outputs = if in_place {
        cx.targets(&operands)
    } else {
        vec![Target::Stdout]
    };
    // `-i.bak`: the files as they were are kept next to them.
    let backup = match a.value(&["--in-place"]) {
        Some(s) if in_place => {
            if !s.dynamic && !s.text.contains(['*', '/']) {
                for w in &operands {
                    outputs.push(cx.target(&sub_word(w, &format!("{}{}", w.text, s.text))));
                }
            }
            format!(", keeping backups with the suffix {}", q(&s.text))
        }
        _ => String::new(),
    };
    let mut category = if in_place {
        Category::Edit
    } else {
        Category::Transform
    };

    let Some(script) = script else {
        let f = list(script_files.iter().map(|w| cx.show(w)).collect());
        let what = files.map(|f| format!(" {f}")).unwrap_or_default();
        return Some(
            op(
                category,
                &format!("edit{what} with the sed script {f}{backup}"),
                "sed script",
            )
            .inputs(inputs)
            .outputs(outputs),
        );
    };
    let cmds = sed_commands(&script);
    let subs: Vec<&SedCmd> = cmds
        .iter()
        .filter(|c| matches!(c, SedCmd::Substitute { .. }))
        .collect();
    let mut details = None;
    // `-n -i`: only what the script prints stays in the file.
    let cut = quiet && in_place;
    let prints = |c: &SedCmd| match c {
        SedCmd::Substitute { print_only, .. } => *print_only,
        SedCmd::Delete(_) => false,
        SedCmd::Print(_) | SedCmd::Other => true,
    };
    let (phrase, short) = if cut && !cmds.iter().any(prints) {
        let f = files.unwrap_or_default();
        (
            format!("empty {f} with sed: {}", q(&script)),
            "empty files".into(),
        )
    } else if !cmds.is_empty() && subs.len() == cmds.len() {
        // Only substitutions.
        let parts: Vec<String> = subs.iter().map(|c| c.describe()).collect();
        let body = if parts.len() == 1 {
            parts[0].clone()
        } else {
            format!(
                "replace {}",
                list(
                    parts
                        .iter()
                        .map(|p| p.trim_start_matches("replace ").to_string())
                        .collect()
                )
            )
        };
        let once = subs
            .iter()
            .any(|c| matches!(c, SedCmd::Substitute { global: false, .. }));
        let once = if once { " (first match per line)" } else { "" };
        if let SedCmd::Substitute {
            pattern,
            replacement,
            global,
            ..
        } = subs[0]
        {
            details = Some(Details::Replace {
                pattern: pattern.clone(),
                replacement: replacement.clone(),
                global: *global,
            });
        }
        let first = match subs[0] {
            SedCmd::Substitute { pattern, .. } => pattern.clone(),
            _ => String::new(),
        };
        let short = format!("replace {}", q(&first));
        let print_only = subs.iter().any(|c| {
            matches!(
                c,
                SedCmd::Substitute {
                    print_only: true,
                    ..
                }
            )
        });
        let phrase = match (&files, in_place) {
            (Some(f), true) if cut => {
                format!("{body} in {f}{once}, keeping only the changed lines")
            }
            (Some(f), true) => format!("{body} in {f}{once}"),
            (Some(f), false) if quiet && print_only => {
                format!(
                    "show the lines of {f} where {}{once}",
                    body.replacen("replace", "it replaces", 1)
                )
            }
            (Some(f), false) => {
                format!(
                    "show {f} with {}{once}",
                    body.replacen("replace ", "", 1)
                        .replace(" with ", " replaced by ")
                )
            }
            (None, _) => format!("{body}{once}"),
        };
        (phrase, short)
    } else if let [SedCmd::Print(range)] = cmds.as_slice()
        && cut
    {
        let kept = range_phrase("keep only", range, files.as_deref(), "of");
        (
            format!("{kept} (deleting the rest)"),
            format!("keep only {}", range.short()),
        )
    } else if let [SedCmd::Print(range)] = cmds.as_slice()
        && quiet
    {
        category = Category::Read;
        (
            range_phrase("show", range, files.as_deref(), "of"),
            format!("show {}", range.short()),
        )
    } else if let [SedCmd::Delete(range)] = cmds.as_slice() {
        let verb = if in_place { "delete" } else { "drop" };
        (
            range_phrase(
                verb,
                range,
                files.as_deref(),
                if in_place { "in" } else { "of" },
            ),
            format!("{verb} {}", range.short()),
        )
    } else {
        let what = if in_place { "edit" } else { "transform" };
        let target = files.map(|f| format!(" {f}")).unwrap_or_default();
        let kept = if cut {
            ", keeping only the lines it prints"
        } else {
            ""
        };
        (
            format!("{what}{target} with sed: {}{kept}", q(&script)),
            format!("sed {}", q(&script)),
        )
    };
    let mut o = op(category, &format!("{phrase}{backup}"), &short)
        .inputs(inputs)
        .outputs(outputs);
    o.details = details;
    Some(o)
}

/// Stands for a shell expansion in a script the shell expands (`"${n}p"`).
const EXPANSION: char = '\u{0}';

/// Whether the sed script of `words` (`-e` pieces are joined with line breaks, as sed
/// does) reads by GNU sed 4.9's rules to the end and only works on the text: no `r`, `R`,
/// `w`, `W`, `e`, nor an `s` with the flag `w` or `e`. A script it can't read fully is no
/// plain one (fails closed). An expansion may stand for an address or a number, or be
/// part of a pattern, a replacement or a text; anywhere else (a command, `s` flags, a
/// delimiter) the script is no plain one. What `find -exec` / `xargs -I` put in
/// (`placeholder`) is such a value too.
fn sed_script_is_plain(words: &[&Word], placeholder: Option<&str>) -> bool {
    let text: Vec<String> = words
        .iter()
        .map(|w| {
            let t = if w.dynamic {
                expansions_marked(&w.text)
            } else {
                w.text.clone()
            };
            match placeholder {
                Some(p) if !p.is_empty() => t.replace(p, &EXPANSION.to_string()),
                _ => t,
            }
        })
        .collect();
    let chars: Vec<char> = text.join("\n").chars().collect();
    SedReader { s: &chars, i: 0 }.plain().unwrap_or(false)
}

struct SedReader<'a> {
    s: &'a [char],
    i: usize,
}

impl SedReader<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }

    fn skip_blanks(&mut self) {
        while self.peek().is_some_and(|c| c == ' ' || c == '\t') {
            self.i += 1;
        }
    }

    /// `Some(true)`: a plain script; `Some(false)`: one that touches files or runs
    /// commands; `None`: not read to the end.
    fn plain(&mut self) -> Option<bool> {
        let mut depth = 0usize;
        loop {
            while self.peek().is_some_and(|c| c.is_whitespace() || c == ';') {
                self.i += 1;
            }
            let Some(c) = self.peek() else {
                return (depth == 0).then_some(true);
            };
            if c == '#' {
                while self.next().is_some_and(|c| c != '\n') {}
                continue;
            }
            let addressed = self.address(false)?;
            if addressed {
                self.skip_blanks();
                if self.peek() == Some(',') {
                    self.i += 1;
                    self.skip_blanks();
                    if !self.address(true)? {
                        return None;
                    }
                }
            }
            self.skip_blanks();
            while self.peek() == Some('!') {
                self.i += 1;
                self.skip_blanks();
            }
            match self.next()? {
                '{' => {
                    depth += 1;
                    continue;
                }
                '}' if !addressed && depth > 0 => depth -= 1,
                '=' | 'd' | 'D' | 'g' | 'G' | 'h' | 'H' | 'n' | 'N' | 'p' | 'P' | 'x' | 'z'
                | 'F' => {}
                'l' | 'L' | 'q' | 'Q' => {
                    self.skip_blanks();
                    while self
                        .peek()
                        .is_some_and(|c| c.is_ascii_digit() || c == EXPANSION)
                    {
                        self.i += 1;
                    }
                }
                ':' if !addressed => {
                    self.skip_blanks();
                    let start = self.i;
                    while self.peek().is_some_and(|c| c != '\n' && c != ';') {
                        self.i += 1;
                    }
                    if self.i == start {
                        return None;
                    }
                }
                'b' | 't' | 'T' | 'v' => {
                    while self
                        .peek()
                        .is_some_and(|c| c != '\n' && c != ';' && c != '}')
                    {
                        self.i += 1;
                    }
                }
                'a' | 'i' | 'c' => {
                    self.text();
                    continue;
                }
                'r' | 'R' | 'w' | 'W' | 'e' => return Some(false),
                's' => {
                    let delim = self.delimiter()?;
                    self.part(delim, true)?;
                    self.part(delim, false)?;
                    loop {
                        match self.peek() {
                            Some('g' | 'p' | 'i' | 'I' | 'm' | 'M') => self.i += 1,
                            Some(c) if c.is_ascii_digit() => self.i += 1,
                            Some('e' | 'w') => return Some(false),
                            _ => break,
                        }
                    }
                }
                'y' => {
                    let delim = self.delimiter()?;
                    self.part(delim, false)?;
                    self.part(delim, false)?;
                }
                _ => return None,
            }
            // The end of a command: a `;`, a line break, a `}` or a comment.
            self.skip_blanks();
            match self.peek() {
                None | Some(';' | '\n' | '}' | '#') => {}
                _ => return None,
            }
        }
    }

    /// An address (`3`, `$`, `/re/I`, `\%re%`, `1~2`; as the second also `+3`, `~4`).
    /// `Some(false)`: none.
    fn address(&mut self, second: bool) -> Option<bool> {
        let numbers = |r: &mut Self| {
            while r
                .peek()
                .is_some_and(|c| c.is_ascii_digit() || c == EXPANSION)
            {
                r.i += 1;
            }
        };
        match self.peek() {
            Some(c) if c.is_ascii_digit() || c == EXPANSION => {
                numbers(self);
                if self.peek() == Some('~') {
                    self.i += 1;
                    numbers(self);
                }
            }
            Some('$') => self.i += 1,
            Some('+' | '~') if second => {
                self.i += 1;
                numbers(self);
            }
            Some('/') => {
                self.i += 1;
                self.part('/', true)?;
                self.address_flags();
            }
            Some('\\') => {
                self.i += 1;
                let delim = self.delimiter()?;
                self.part(delim, true)?;
                self.address_flags();
            }
            _ => return Some(false),
        }
        Some(true)
    }

    fn address_flags(&mut self) {
        while self.peek().is_some_and(|c| c == 'I' || c == 'M') {
            self.i += 1;
        }
    }

    /// The delimiter of `s`, `y` or `\cREc`: no line break, backslash or expansion.
    fn delimiter(&mut self) -> Option<char> {
        self.next()
            .filter(|c| !matches!(*c, '\n' | '\\' | EXPANSION))
    }

    /// A pattern, replacement or set up to the unescaped `delim`; a pattern's bracket
    /// expressions (`[/]`) don't end it. A line break must be escaped.
    fn part(&mut self, delim: char, pattern: bool) -> Option<()> {
        loop {
            match self.next()? {
                '\\' => {
                    self.next()?;
                }
                '\n' => return None,
                '[' if pattern => {
                    // `[^]…]`, `[]…]`, classes `[:alpha:]`.
                    if self.peek() == Some('^') {
                        self.i += 1;
                    }
                    if self.peek() == Some(']') {
                        self.i += 1;
                    }
                    loop {
                        match self.next()? {
                            '\n' => return None,
                            ']' => break,
                            '[' if matches!(self.peek(), Some(':' | '.' | '=')) => {
                                let kind = self.next()?;
                                while !(self.next()? == kind && self.peek() == Some(']')) {}
                                self.i += 1;
                            }
                            _ => {}
                        }
                    }
                }
                c if c == delim => return Some(()),
                _ => {}
            }
        }
    }

    /// The text of `a`, `i` or `c`: to the end of the line, a line ending in a backslash
    /// going on.
    fn text(&mut self) {
        self.skip_blanks();
        if self.peek() == Some('\\') {
            self.i += 1;
            if self.peek() == Some('\n') {
                self.i += 1;
            }
        }
        while let Some(c) = self.next() {
            match c {
                '\\' => {
                    self.next();
                }
                '\n' => break,
                _ => {}
            }
        }
    }
}

/// A script with every shell expansion in it (`$n`, `${n}`, `$(…)`, `$((…))`) as
/// [`EXPANSION`]. The word's text has lost its escapes (`"\$p"` reads `$p`): a `$` and
/// one of sed's commands that end there (`$p`, `$d`, …) count as the last line and a
/// command, a backtick as itself (where it can stand for a command or flags, sed's
/// reader refuses it).
fn expansions_marked(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        i += 1;
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.get(i) {
            Some(&open @ ('{' | '(')) => {
                let close = if open == '{' { '}' } else { ')' };
                i = after_closing(&chars, i + 1, open, close);
                out.push(EXPANSION);
            }
            Some(n) if n.is_ascii_alphabetic() || *n == '_' => {
                let single = !chars
                    .get(i + 1)
                    .is_some_and(|m| m.is_ascii_alphanumeric() || *m == '_');
                let ends = chars
                    .get(i + 1)
                    .is_none_or(|m| matches!(m, ';' | '}' | '\n' | ' ' | '\t'));
                if single && ends && "pdDgGhHnNxzFlqQ=".contains(*n) {
                    out.push('$');
                    continue;
                }
                while chars
                    .get(i)
                    .is_some_and(|m| m.is_ascii_alphanumeric() || *m == '_')
                {
                    i += 1;
                }
                out.push(EXPANSION);
            }
            Some(n) if n.is_ascii_digit() || "?#@*!-$".contains(*n) => {
                i += 1;
                out.push(EXPANSION);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Where the `close` that ends an expansion opened at `start - 1` stands, plus one:
/// nested pairs and quoted text (`$(grep 'f(' x)`) skipped.
fn after_closing(chars: &[char], start: usize, open: char, close: char) -> usize {
    let mut depth = 1;
    let mut i = start;
    while let Some(&c) = chars.get(i) {
        i += 1;
        match c {
            '\\' => i += 1,
            '\'' => {
                while chars.get(i).is_some_and(|&q| q != '\'') {
                    i += 1;
                }
                i += 1;
            }
            '"' => {
                while let Some(&q) = chars.get(i) {
                    i += 1;
                    if q == '\\' {
                        i += 1;
                    } else if q == '"' {
                        break;
                    }
                }
            }
            _ if c == open => depth += 1,
            _ if c == close => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    chars.len()
}

/// "show lines 10–40 of f", "show f from the line matching `a` to the line matching `b`".
fn range_phrase(verb: &str, range: &SedRange, files: Option<&str>, prep: &str) -> String {
    match (range, files) {
        (SedRange::Lines(r), Some(f)) => format!("{verb} {r} {prep} {f}"),
        (SedRange::Lines(r), None) => format!("{verb} {r}"),
        (SedRange::Span(r), Some(f)) if verb == "show" => format!("show {f} {r}"),
        (SedRange::Span(r), Some(f)) => format!("{verb} the lines {r} {prep} {f}"),
        (SedRange::Span(r), None) if verb == "show" => format!("show the part {r}"),
        (SedRange::Span(r), None) => format!("{verb} the lines {r}"),
    }
}

enum SedRange {
    /// "lines 1–20", "line 3", "lines matching `x`", "the last line".
    Lines(String),
    /// "from the line matching `a` to the line matching `b`".
    Span(String),
}

impl SedRange {
    fn short(&self) -> String {
        match self {
            SedRange::Lines(r) => r.clone(),
            SedRange::Span(_) => "a range of lines".into(),
        }
    }
}

enum SedCmd {
    Substitute {
        address: Option<String>,
        pattern: String,
        replacement: String,
        global: bool,
        print_only: bool,
    },
    Print(SedRange),
    Delete(SedRange),
    Other,
}

impl SedCmd {
    fn describe(&self) -> String {
        let SedCmd::Substitute {
            address,
            pattern,
            replacement,
            ..
        } = self
        else {
            return String::new();
        };
        let scope = address
            .as_ref()
            .map(|a| format!(" on {a}"))
            .unwrap_or_default();
        if replacement.is_empty() {
            format!("delete {}{scope}", q(pattern))
        } else {
            format!("replace {} with {}{scope}", q(pattern), q(replacement))
        }
    }
}

/// Splits a sed script into commands (newlines and `;`) and recognises each.
fn sed_commands(script: &str) -> Vec<SedCmd> {
    let mut out = Vec::new();
    for line in script.lines() {
        for part in split_sed(line) {
            let p = part.trim();
            if p.is_empty() || p.starts_with('#') {
                continue;
            }
            out.push(sed_command(p));
        }
    }
    out
}

/// Splits on `;` outside of `s` command arguments and regex addresses.
fn split_sed(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ';' => parts.push(std::mem::take(&mut cur)),
            '/' => {
                // A regex address: copy up to the closing slash.
                cur.push(c);
                while let Some(n) = chars.next() {
                    cur.push(n);
                    if n == '\\' {
                        if let Some(e) = chars.next() {
                            cur.push(e);
                        }
                    } else if n == '/' {
                        break;
                    }
                }
            }
            's' if cur
                .trim()
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == ',' || ch == '$')
                || cur.trim_end().ends_with('/') =>
            {
                cur.push(c);
                // `s<d>…<d>…<d>flags`: copy three delimited parts.
                let Some(&d) = chars.peek() else { continue };
                if d.is_alphanumeric() || d.is_whitespace() || d == '\\' {
                    continue;
                }
                cur.push(chars.next().unwrap());
                let mut seen = 0;
                while let Some(n) = chars.next() {
                    cur.push(n);
                    if n == '\\' {
                        if let Some(e) = chars.next() {
                            cur.push(e);
                        }
                    } else if n == d {
                        seen += 1;
                        if seen == 2 {
                            break;
                        }
                    }
                }
            }
            _ => cur.push(c),
        }
    }
    parts.push(cur);
    parts
}

fn sed_command(s: &str) -> SedCmd {
    let (address, rest) = sed_address(s);
    let rest = rest.trim_start();
    if let Some(body) = rest.strip_prefix('s') {
        let mut chars = body.chars();
        let Some(delim) = chars.next() else {
            return SedCmd::Other;
        };
        if delim.is_alphanumeric() || delim == '\\' || delim.is_whitespace() {
            return SedCmd::Other;
        }
        let parts = split_unescaped(&body[delim.len_utf8()..], delim);
        if parts.len() != 3 {
            return SedCmd::Other;
        }
        let flags = parts[2].as_str();
        let unescape = |p: &str| p.replace(&format!("\\{delim}"), &delim.to_string());
        return SedCmd::Substitute {
            address: address.map(|a| range_text(&describe_address(a))),
            pattern: unescape(&parts[0]),
            replacement: unescape(&parts[1]),
            global: flags.contains('g'),
            print_only: flags.contains('p'),
        };
    }
    match (rest, address) {
        ("p", Some(a)) => SedCmd::Print(describe_address(a)),
        ("d", Some(a)) => SedCmd::Delete(describe_address(a)),
        _ => SedCmd::Other,
    }
}

fn range_text(r: &SedRange) -> String {
    match r {
        SedRange::Lines(t) | SedRange::Span(t) => t.clone(),
    }
}

fn sed_address(s: &str) -> (Option<&str>, &str) {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut parts = 0;
    while i < bytes.len() && parts < 2 {
        match bytes[i] {
            b'0'..=b'9' | b'$' => {
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'$') {
                    i += 1;
                }
            }
            b'/' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'/' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            _ => break,
        }
        parts += 1;
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        } else {
            break;
        }
    }
    let i = i.min(s.len());
    if i == 0 || !s.is_char_boundary(i) {
        (None, s)
    } else {
        (Some(&s[..i]), &s[i..])
    }
}

fn describe_address(a: &str) -> SedRange {
    let part = |p: &str| -> String {
        if p == "$" {
            "the last line".into()
        } else if let Some(re) = p.strip_prefix('/').and_then(|p| p.strip_suffix('/')) {
            format!("the line matching {}", q(re))
        } else {
            format!("line {p}")
        }
    };
    let numeric = |p: &str| p.chars().all(|c| c.is_ascii_digit());
    match a.split_once(',') {
        Some((x, y)) if numeric(x) && (numeric(y) || y == "$") => {
            let y = if y == "$" {
                "the end".to_string()
            } else {
                y.to_string()
            };
            SedRange::Lines(format!("lines {x}–{y}"))
        }
        Some((x, y)) => SedRange::Span(format!("from {} to {}", part(x), part(y))),
        None => {
            if let Some(re) = a.strip_prefix('/').and_then(|p| p.strip_suffix('/')) {
                SedRange::Lines(format!("the lines matching {}", q(re)))
            } else {
                SedRange::Lines(part(a))
            }
        }
    }
}

fn split_unescaped(s: &str, delim: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            out.last_mut().unwrap().push('\\');
            out.last_mut().unwrap().push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == delim {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    if escaped {
        out.last_mut().unwrap().push('\\');
    }
    out
}

/// POSIX awk, GNU awk 5.3.2, mawk 1.3.4 and nawk. Left out: `-i` / `--include` (loads
/// library code, including `-i inplace` which edits files in place), `-l` / `--load`
/// (loads dynamic extensions), `-E` / `--exec`, `-d` / `--dump-variables`,
/// `-o` / `--pretty-print`, `-p` / `--profile` (write files), `-D` / `--debug`, and `-W`
/// (mawk/gawk extension options such as `-W exec`).
const AWK: &str = "-F|--field-separator= -v|--assign= -f|--file= -e|--source= \
    -b|--characters-as-bytes -c|--traditional -C|--copyright -h|--help -I|--trace \
    -k|--csv -L|--lint=? -M|--bignum -N|--use-lc-numeric -n|--non-decimal-data \
    -O|--optimise|--optimize -P|--posix -r|--re-interval -s|--no-optimize -S|--sandbox \
    -t|--lint-old -V|--version";

/// Options stop at the first operand (the program, or the first file with `-f`/`-e`).
const AWK_SYNTAX: Syntax = Syntax {
    abbreviate: true,
    permute: false,
    negate: false,
};

/// The inline awk program (the first operand when neither `-f` nor `-e` is given), for
/// `parse.rs` embedded code highlighting. `None` when options are unknown or the script
/// comes from `-f` / `-e`.
pub(crate) fn awk_script(args: &[Word]) -> Option<&Word> {
    let a = strict(args, AWK, AWK_SYNTAX)?;
    if a.has(&["--help", "--version", "--copyright", "--file", "--source"]) {
        return None;
    }
    a.operands.first().copied()
}

/// Whether an awk operand is a variable assignment (`NAME=VALUE`), not a file name.
fn is_awk_assign(w: &Word) -> bool {
    let Some((name, _)) = w.text.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn awk(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, AWK, AWK_SYNTAX);
    if a.has(&["--copyright"]) {
        return Some(
            op(
                Category::Print,
                &format!("print the {} copyright", cx.name),
                &format!("{} copyright", cx.name),
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    let script_files = a.values(&["--file"]);
    let sources = a.values(&["--source"]);
    let mut operands = a.operands.clone();
    let mut positional_script: Option<&Word> = None;
    if script_files.is_empty() && sources.is_empty() {
        if operands.is_empty() {
            return None;
        }
        positional_script = Some(operands.remove(0));
    }
    operands.retain(|w| !is_awk_assign(w));
    // `-` among the files is the standard input.
    dash_files(&mut operands, 0);
    let sep = a.value(&["--field-separator"]).map(|w| w.text.clone());
    let files = cx.files_phrase(&operands);
    let sep_note = sep
        .map(|s| format!(" (split on {})", q(&s)))
        .unwrap_or_default();

    // `-f FILE`: script lives on disk and is not inspected, so it may run `system()` or
    // write files — describe as running code.
    if !script_files.is_empty() {
        let mut inputs: Vec<Target> = script_files
            .iter()
            .map(|f| {
                if f.text == "-" && !f.dynamic {
                    cx.stdin_target()
                } else {
                    cx.target(f)
                }
            })
            .collect();
        inputs.extend(cx.inputs(&operands));
        let f_names = list(
            script_files
                .iter()
                .map(|w| {
                    if w.text == "-" && !w.dynamic {
                        "stdin".to_string()
                    } else {
                        cx.show(w)
                    }
                })
                .collect(),
        );
        let on = files.map(|f| format!(" on {f}")).unwrap_or_default();
        return Some(
            op(
                Category::RunCode,
                &format!("run the awk script {f_names}{on}{sep_note}"),
                "awk script",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout])
            .details(Details::Code {
                language: "awk".into(),
                source: None,
            }),
        );
    }

    let script_words: Vec<&Word> = sources.iter().copied().chain(positional_script).collect();
    if script_words.is_empty() {
        return None;
    }
    // Dynamic or splittable script words could hide `system(...)` or file redirections.
    if script_words
        .iter()
        .any(|w| w.dynamic || super::may_split(w) || cx.holds_placeholder(w))
    {
        return None;
    }
    let script = script_words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if !awk_script_is_plain(&script) {
        return None;
    }

    let (phrase, short) = match script.trim() {
        s if is_print_columns(s).is_some() => {
            let cols = is_print_columns(s).unwrap();
            let what = if cols.len() == 1 {
                format!("column {}", cols[0])
            } else {
                format!("columns {}", list(cols.clone()))
            };
            (
                format!("extract {what}{}{sep_note}", suffix("of", files.clone())),
                format!("extract {what}"),
            )
        }
        s if s.starts_with('/')
            && (s.ends_with('/') || s.ends_with("/{print}") || s.ends_with("/ {print}")) =>
        {
            let re = s[1..].split('/').next().unwrap_or("");
            match files.clone() {
                Some(f) => (
                    format!("show the lines of {f} matching {}", q(re)),
                    format!("keep {}", q(re)),
                ),
                None => (
                    format!("keep lines matching {}", q(re)),
                    format!("keep {}", q(re)),
                ),
            }
        }
        s => (
            format!(
                "process{} with awk: {}{sep_note}",
                suffix("", files.clone()),
                q(s)
            ),
            "awk".into(),
        ),
    };
    Some(
        op(Category::Transform, &phrase, &short)
            .inputs(cx.inputs(&operands))
            .outputs(vec![Target::Stdout]),
    )
}

/// Whether an inline awk program only transforms its input without running commands,
/// loading modules, or reading/writing other files: rejects `system`, `@` directives or
/// indirect calls (`@include`, `@load`, `@fn(...)`), pipes (`|`, `|&`), append redirects
/// (`>>`), output redirects (`>` inside `print` / `printf` at statement paren depth),
/// `getline < file`, and unclosed strings/regexes or unbalanced delimiters.
fn awk_script_is_plain(script: &str) -> bool {
    let chars: Vec<char> = script.chars().collect();
    let mut i = 0;
    let mut paren_depth: usize = 0;
    let mut brace_depth: usize = 0;
    let mut bracket_depth: usize = 0;
    let mut in_print: Option<usize> = None;
    let mut in_getline: Option<usize> = None;
    let mut can_start_regex = true;

    while let Some(&c) = chars.get(i) {
        match c {
            ' ' | '\t' | '\r' => i += 1,
            '\\' => {
                // Backslash-newline continues a statement (`print $1 \\\n > "f"`).
                if chars.get(i + 1) == Some(&'\n') {
                    i += 2;
                } else {
                    return false;
                }
            }
            '\n' | ';' => {
                if in_print == Some(paren_depth) {
                    in_print = None;
                }
                if in_getline == Some(paren_depth) {
                    in_getline = None;
                }
                can_start_regex = true;
                i += 1;
            }
            '#' => {
                while chars.get(i).is_some_and(|&ch| ch != '\n') {
                    i += 1;
                }
            }
            '"' => {
                i += 1;
                let mut closed = false;
                while let Some(&ch) = chars.get(i) {
                    i += 1;
                    match ch {
                        '\\' => {
                            if i >= chars.len() {
                                return false;
                            }
                            i += 1;
                        }
                        '\n' => return false,
                        '"' => {
                            closed = true;
                            break;
                        }
                        _ => {}
                    }
                }
                if !closed {
                    return false;
                }
                can_start_regex = false;
            }
            '/' if can_start_regex => {
                // Regex literal `/.../` (with `[...]` classes).
                i += 1;
                let mut closed = false;
                while let Some(&ch) = chars.get(i) {
                    i += 1;
                    match ch {
                        '\\' => {
                            if i >= chars.len() {
                                return false;
                            }
                            i += 1;
                        }
                        '\n' => return false,
                        '[' => {
                            if chars.get(i) == Some(&'^') {
                                i += 1;
                            }
                            if chars.get(i) == Some(&']') {
                                i += 1;
                            }
                            let mut class_closed = false;
                            while let Some(&b) = chars.get(i) {
                                i += 1;
                                match b {
                                    '\n' => return false,
                                    '\\' => {
                                        if i >= chars.len() {
                                            return false;
                                        }
                                        i += 1;
                                    }
                                    ']' => {
                                        class_closed = true;
                                        break;
                                    }
                                    '[' if matches!(chars.get(i), Some(':' | '.' | '=')) => {
                                        let kind = chars[i];
                                        i += 1;
                                        let mut sub_closed = false;
                                        while let Some(&sc) = chars.get(i) {
                                            i += 1;
                                            if sc == '\n' {
                                                return false;
                                            }
                                            if sc == kind && chars.get(i) == Some(&']') {
                                                i += 1;
                                                sub_closed = true;
                                                break;
                                            }
                                        }
                                        if !sub_closed {
                                            return false;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if !class_closed {
                                return false;
                            }
                        }
                        '/' => {
                            closed = true;
                            break;
                        }
                        _ => {}
                    }
                }
                if !closed {
                    return false;
                }
                can_start_regex = false;
            }
            '/' => {
                i += 1;
                if chars.get(i) == Some(&'=') {
                    i += 1;
                }
                can_start_regex = true;
            }
            '@' => return false,
            '|' => {
                if chars.get(i + 1) == Some(&'|') {
                    i += 2;
                    can_start_regex = true;
                } else {
                    // Single `|` or `|&`: pipe to/from external command.
                    return false;
                }
            }
            '>' => {
                if chars.get(i + 1) == Some(&'>') {
                    // `>>`: file append redirection.
                    return false;
                }
                if chars.get(i + 1) == Some(&'=') {
                    i += 2;
                    can_start_regex = true;
                } else {
                    if in_print == Some(paren_depth) {
                        return false;
                    }
                    i += 1;
                    can_start_regex = true;
                }
            }
            '<' => {
                if chars.get(i + 1) == Some(&'=') {
                    i += 2;
                    can_start_regex = true;
                } else {
                    if in_getline == Some(paren_depth) {
                        return false;
                    }
                    i += 1;
                    can_start_regex = true;
                }
            }
            '(' => {
                paren_depth += 1;
                can_start_regex = true;
                i += 1;
            }
            ')' => {
                if paren_depth == 0 {
                    return false;
                }
                if in_print == Some(paren_depth) {
                    in_print = None;
                }
                if in_getline == Some(paren_depth) {
                    in_getline = None;
                }
                paren_depth -= 1;
                can_start_regex = false;
                i += 1;
            }
            '{' => {
                brace_depth += 1;
                if in_print == Some(paren_depth) {
                    in_print = None;
                }
                if in_getline == Some(paren_depth) {
                    in_getline = None;
                }
                can_start_regex = true;
                i += 1;
            }
            '}' => {
                if brace_depth == 0 {
                    return false;
                }
                brace_depth -= 1;
                in_print = None;
                in_getline = None;
                can_start_regex = true;
                i += 1;
            }
            '[' => {
                bracket_depth += 1;
                can_start_regex = true;
                i += 1;
            }
            ']' => {
                if bracket_depth == 0 {
                    return false;
                }
                bracket_depth -= 1;
                can_start_regex = false;
                i += 1;
            }
            '+' | '-' if chars.get(i + 1) == Some(&c) => {
                i += 2;
                can_start_regex = false;
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while chars
                    .get(i)
                    .is_some_and(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                {
                    i += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                match ident.as_str() {
                    "system" => return false,
                    "print" | "printf" => {
                        in_print = Some(paren_depth);
                        can_start_regex = true;
                    }
                    "getline" => {
                        in_getline = Some(paren_depth);
                        can_start_regex = false;
                    }
                    "else" => {
                        if in_print == Some(paren_depth) {
                            in_print = None;
                        }
                        if in_getline == Some(paren_depth) {
                            in_getline = None;
                        }
                        can_start_regex = true;
                    }
                    "return" | "in" | "do" | "delete" | "exit" => {
                        can_start_regex = true;
                    }
                    _ => {
                        can_start_regex = false;
                    }
                }
            }
            c if c.is_ascii_digit() || c == '.' => {
                while chars
                    .get(i)
                    .is_some_and(|ch| ch.is_ascii_alphanumeric() || *ch == '.')
                {
                    i += 1;
                }
                can_start_regex = false;
            }
            _ => {
                can_start_regex = true;
                i += 1;
            }
        }
    }
    paren_depth == 0 && brace_depth == 0 && bracket_depth == 0
}

/// `{print $1}`, `{print $1, $3}`, `{ print $NF }` → the column names.
fn is_print_columns(s: &str) -> Option<Vec<String>> {
    let body = s.strip_prefix('{')?.strip_suffix('}')?.trim();
    let args = body.strip_prefix("print")?.trim();
    if args.is_empty() {
        return None;
    }
    let cols: Vec<String> = args
        .split([',', ' '])
        .filter(|p| !p.is_empty())
        .map(|p| match p.strip_prefix('$') {
            Some("NF") => Some("last".to_string()),
            Some(n) if n.chars().all(|c| c.is_ascii_digit()) => Some(n.to_string()),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some(cols)
}

// ------------------------------------------------------------------ sort & co

/// `sort` of GNU coreutils 9.7 and uutils 0.10.0 (`--check-silent` is uutils'; `-c` is a
/// switch, only `--check` takes a value). Left out: `--compress-program` (runs a program
/// on the temporary files).
const SORT: &str = "-b|--ignore-leading-blanks -d|--dictionary-order -f|--ignore-case \
    -g|--general-numeric-sort -i|--ignore-nonprinting -M|--month-sort \
    -h|--human-numeric-sort -n|--numeric-sort -R|--random-sort --random-source= \
    -r|--reverse --sort= -V|--version-sort --batch-size= -c --check=? -C|--check-silent \
    --debug --files0-from= -k|--key= -m|--merge -o|--output= -s|--stable \
    -S|--buffer-size= -t|--field-separator= -T|--temporary-directory= --parallel= \
    -u|--unique -z|--zero-terminated --help --version";

fn sort(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, SORT, GNU);
    let mut how = Vec::new();
    if a.has(&["--numeric-sort", "--general-numeric-sort"]) {
        how.push("numerically".to_string());
    }
    if a.has(&["--human-numeric-sort"]) {
        how.push("by size".to_string());
    }
    if a.has(&["--version-sort"]) {
        how.push("by version".to_string());
    }
    if let Some(k) = a.value(&["--key"]) {
        how.push(format!(
            "by field {}",
            k.text.split(',').next().unwrap_or(&k.text)
        ));
    }
    if a.has(&["--reverse"]) {
        how.push("in reverse".to_string());
    }
    let unique = a.has(&["--unique"]);
    let verb = if unique {
        "sort and deduplicate"
    } else {
        "sort"
    };
    let (what, mut inputs) = match a.value(&["--files0-from"]) {
        Some(l) if a.operands.is_empty() => (
            listed_phrase(cx, l),
            vec![if l.text == "-" && !l.dynamic {
                cx.stdin_target()
            } else {
                cx.target(l)
            }],
        ),
        Some(_) => return None,
        None => (
            cx.files_phrase(&a.operands)
                .unwrap_or_else(|| "lines".into()),
            cx.inputs(&a.operands),
        ),
    };
    if let Some(r) = a.value(&["--random-source"]) {
        inputs.push(cx.target(r));
    }
    if a.has(&["-c", "--check", "--check-silent"]) {
        return Some(
            op(
                Category::Compare,
                &format!("check whether {what} is sorted"),
                "check sorted",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    let mut phrase = format!("{verb} {what}");
    if !how.is_empty() {
        phrase.push(' ');
        phrase.push_str(&how.join(", "));
    }
    let mut outputs = vec![Target::Stdout];
    if let Some(o) = a.value(&["--output"]) {
        phrase.push_str(&format!(", save to {}", o.text));
        outputs = vec![cx.target(o)];
    }
    Some(
        op(Category::Transform, &phrase, verb)
            .inputs(inputs)
            .outputs(outputs),
    )
}

/// "the files listed in F" (`-`: the input).
fn listed_phrase(cx: &Cx, w: &Word) -> String {
    if w.text == "-" && !w.dynamic {
        "the files listed in the input".into()
    } else {
        format!("the files listed in {}", cx.show(w))
    }
}

/// `uniq` of GNU coreutils 9.7 and uutils 0.10.0; `-NUM` skips fields in both (GNU's
/// `+NUM` is a file for uutils, and its second operand is written).
const UNIQ: &str = "-c|--count -d|--repeated -D --all-repeated=? -f|--skip-fields= \
    --group=? -i|--ignore-case -s|--skip-chars= -u|--unique -z|--zero-terminated \
    -w|--check-chars= --help --version";

fn uniq(cx: &Cx) -> Option<Operation> {
    let words = obsolete_count(cx.args, false, "").map_or(cx.args, |(_, _, rest)| rest);
    let a = args!(cx, words, UNIQ, GNU);
    if a.operands.len() > 2 || a.operands.iter().any(|w| w.text.starts_with('+')) {
        return None;
    }
    let (phrase, short) = if a.has(&["--count"]) {
        ("count repeated lines", "count repeats")
    } else if a.has(&["--repeated", "-D", "--all-repeated"]) {
        ("show only repeated lines", "repeated lines")
    } else if a.has(&["--unique"]) {
        ("show only lines that aren't repeated", "unique lines")
    } else {
        ("remove repeated lines", "deduplicate")
    };
    // `uniq [INPUT [OUTPUT]]`: the second operand is written.
    let mut input: Vec<&Word> = a.operands.iter().take(1).copied().collect();
    dash_files(&mut input, 0);
    let mut phrase = format!("{phrase}{}", suffix("of", cx.files_phrase(&input)));
    let mut outputs = vec![Target::Stdout];
    if let Some(o) = a.operands.get(1).filter(|w| !(w.text == "-" && !w.dynamic)) {
        phrase.push_str(&format!(", save to {}", cx.show(o)));
        outputs = vec![cx.target(o)];
    }
    Some(
        op(Category::Transform, &phrase, short)
            .inputs(cx.inputs(&input))
            .outputs(outputs),
    )
}

/// The options of xxd 2025-11-26 (`xxd -h`), each a word of its own (xxd reads an
/// option by its first letters and ignores the rest of the word, so `-rp` is `-r`:
/// other words leave the command unknown); values follow, or are attached to the letter
/// (`-c16`). `xxd [options] [infile [outfile]]`: options before the files.
const XXD_SWITCHES: &[&str] = &[
    "-a",
    "-autoskip",
    "-b",
    "-bits",
    "-C",
    "-capitalize",
    "-E",
    "-EBCDIC",
    "-e",
    "-i",
    "-include",
    "-p",
    "-ps",
    "-postscript",
    "-plain",
    "-r",
    "-revert",
    "-d",
    "-u",
];
const XXD_VALUES: &[&str] = &[
    "-c",
    "-cols",
    "-g",
    "-groupsize",
    "-l",
    "-len",
    "-n",
    "-name",
    "-o",
    "-s",
    "-seek",
    "-R",
];

fn xxd(cx: &Cx) -> Option<Operation> {
    let mut operands: Vec<&Word> = Vec::new();
    let mut revert = false;
    let mut i = 0;
    while let Some(w) = cx.args.get(i) {
        i += 1;
        let t = w.text.as_str();
        if t == "--" {
            operands.extend(&cx.args[i..]);
            break;
        }
        if t == "-" || !t.starts_with('-') {
            operands.extend(&cx.args[i - 1..]);
            break;
        }
        if super::shell_changes(w, t) {
            return None;
        }
        match t {
            "-h" | "-help" => return Some(super::system::help_op(cx.name)),
            "-v" | "-version" => return Some(super::system::version_op(cx.name)),
            _ if XXD_SWITCHES.contains(&t) => revert |= matches!(t, "-r" | "-revert"),
            _ if XXD_VALUES.contains(&t) => {
                super::search::next_value(cx.args, &mut i)?;
            }
            // `-c16`, `-s+32`, `-l-1`
            _ if XXD_VALUES[..].iter().any(|v| {
                v.len() == 2
                    && t.strip_prefix(v).is_some_and(|r| {
                        r.trim_start_matches(['+', '-'])
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_digit())
                    })
            }) => {}
            _ => return None,
        }
    }
    if operands.len() > 2 {
        return None;
    }
    let mut input: Vec<&Word> = operands.iter().take(1).copied().collect();
    dash_files(&mut input, 0);
    let source = cx.source_phrase(&input);
    let (mut phrase, short) = if revert {
        (
            format!("turn the hex dump{} back into bytes", suffix("", source)),
            "undo a hex dump",
        )
    } else {
        (
            format!("dump the bytes{}", suffix("of", source)),
            "dump bytes",
        )
    };
    let mut outputs = vec![Target::Stdout];
    if let Some(o) = operands.get(1) {
        phrase.push_str(&format!(", save to {}", cx.show(o)));
        outputs = vec![cx.target(o)];
    }
    let category = if revert || operands.len() > 1 {
        Category::Transform
    } else {
        Category::Read
    };
    Some(
        op(category, &phrase, short)
            .inputs(cx.inputs(&input))
            .outputs(outputs),
    )
}

/// `cut` of GNU coreutils 9.7 and uutils 0.10.0 (`-w` and `-O` are uutils').
const CUT: &str = "-b|--bytes= -c|--characters= -d|--delimiter= -f|--fields= -n \
    --complement -s|--only-delimited -O|--output-delimiter= -z|--zero-terminated -w \
    --help --version";

fn cut(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, CUT, GNU);
    let (what, short) = if let Some(f) = a.value(&["--fields"]) {
        let plural = f.text.contains([',', '-']);
        (
            format!("field{} {}", if plural { "s" } else { "" }, f.text),
            "extract fields",
        )
    } else if let Some(c) = a.value(&["--characters", "--bytes"]) {
        (format!("characters {}", c.text), "extract characters")
    } else {
        ("parts".into(), "cut")
    };
    let sep = a
        .value(&["--delimiter"])
        .map(|d| format!(" (split on {})", q(&d.text)))
        .unwrap_or_default();
    Some(
        op(
            Category::Transform,
            &format!(
                "extract {what}{}{sep}",
                suffix("of", cx.files_phrase(&a.operands))
            ),
            short,
        )
        .inputs(cx.inputs(&a.operands))
        .outputs(vec![Target::Stdout]),
    )
}

/// `tr` of GNU coreutils 9.7 and uutils 0.10.0: it reads the standard input only, its
/// operands are sets of characters.
const TR: &str = "-c|-C|--complement -d|--delete -s|--squeeze-repeats -t|--truncate-set1 \
    --help --version";

fn tr(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, TR, GNU);
    let sets: Vec<&str> = a.operands.iter().map(|w| w.text.as_str()).collect();
    let delete = a.has(&["--delete"]);
    let squeeze = a.has(&["--squeeze-repeats"]);
    let complement = if a.has(&["--complement"]) {
        "all but "
    } else {
        ""
    };
    let phrase = match (delete, squeeze, sets.as_slice()) {
        (true, _, [s, ..]) => format!("delete {complement}characters {}", q(s)),
        (false, true, [s]) => format!("squeeze repeated {}", q(s)),
        (_, _, [a1, b]) if is_case(a1, b) => {
            if a1.contains("a-z") || a1.contains("lower") {
                "convert to upper case".into()
            } else {
                "convert to lower case".into()
            }
        }
        (_, _, [a1, b]) => format!("translate {complement}{} to {}", q(a1), q(b)),
        _ => "translate characters".into(),
    };
    let short = if phrase.starts_with("convert") {
        phrase.replace("convert to ", "")
    } else {
        "translate characters".into()
    };
    Some(
        op(Category::Transform, &phrase, &short)
            .inputs(cx.inputs(&[]))
            .outputs(vec![Target::Stdout]),
    )
}

fn is_case(a: &str, b: &str) -> bool {
    let set = |s: &str| {
        s.contains("a-z") || s.contains("A-Z") || s.contains("[:lower:]") || s.contains("[:upper:]")
    };
    set(a) && set(b)
}

/// `wc` of GNU coreutils 9.7 and uutils 0.10.0.
const WC: &str = "-c|--bytes -m|--chars -l|--lines --files0-from= -L|--max-line-length \
    -w|--words --total= --help --version";

fn wc(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, WC, GNU);
    let mut what = Vec::new();
    if a.has(&["--lines"]) {
        what.push("lines");
    }
    if a.has(&["--words"]) {
        what.push("words");
    }
    if a.has(&["--bytes"]) {
        what.push("bytes");
    }
    if a.has(&["--chars"]) {
        what.push("characters");
    }
    if a.has(&["--max-line-length"]) {
        what.push("the longest line");
    }
    if what.is_empty() {
        what = vec!["lines", "words", "bytes"];
    }
    let what = list(what.into_iter().map(str::to_string).collect());
    let (source, inputs) = match a.value(&["--files0-from"]) {
        Some(l) if a.operands.is_empty() => (
            Some(listed_phrase(cx, l)),
            vec![if l.text == "-" && !l.dynamic {
                cx.stdin_target()
            } else {
                cx.target(l)
            }],
        ),
        Some(_) => return None,
        None => (cx.files_phrase(&a.operands), cx.inputs(&a.operands)),
    };
    Some(
        op(
            Category::Transform,
            &format!("count {what}{}", suffix("in", source)),
            &format!("count {what}"),
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ structured data

/// jq 1.8.1 (`jq --help`; exact long names, short switches clustered, options anywhere,
/// `--` ends them). `-f` is a switch: the first operand is then the file with the
/// filter. Left out: the hidden debugging options (`--debug-dump-disasm`,
/// `--debug-trace`, `--run-tests`).
const JQ: &str = "-n|--null-input -R|--raw-input -s|--slurp -c|--compact-output \
    -r|--raw-output --raw-output0 -j|--join-output -a|--ascii-output -S|--sort-keys \
    -C|--color-output -M|--monochrome-output --tab --indent= --unbuffered --stream \
    --stream-errors --seq -f|--from-file -L|--library-path= --arg=2 --argjson=2 \
    --slurpfile=2 --rawfile=2 --args --jsonargs -e|--exit-status -V|--version \
    --build-configuration -h|--help";

fn jq(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, JQ, EXACT);
    if a.has(&["--build-configuration"]) {
        return Some(super::system::version_op(cx.name));
    }
    // After `--args` / `--jsonargs` the operands are values for `$ARGS`, not files.
    let values_from = cx
        .args
        .iter()
        .find(|w| !w.dynamic && matches!(w.text.as_str(), "--args" | "--jsonargs"))
        .map(|w| w.span.start);
    let mut operands = a.operands.clone();
    let from_file = a.has(&["--from-file"]);
    let null_input = a.has(&["--null-input"]);
    if operands.is_empty() && from_file {
        return None;
    }
    let first = (!operands.is_empty()).then(|| operands.remove(0));
    operands.retain(|w| values_from.is_none_or(|start| w.span.start < start));
    let (filter, filter_file) = match first {
        Some(f) if from_file => (format!("filter from {}", f.text), Some(f)),
        Some(f) => (f.text.clone(), None),
        None => (".".into(), None),
    };
    let files = cx.files_phrase(&operands);
    let phrase = if null_input {
        format!("build JSON with jq: {}", q(&filter))
    } else if filter.trim() == "." {
        format!(
            "pretty-print JSON{}",
            suffix(
                "from",
                files
                    .clone()
                    .or_else(|| cx.source_phrase(&[]).filter(|_| !cx.in_pipe()))
            )
        )
    } else {
        format!(
            "query JSON{}: {}",
            suffix(
                "in",
                files
                    .clone()
                    .or_else(|| cx.source_phrase(&[]).filter(|_| !cx.in_pipe()))
            ),
            q(&filter)
        )
    };
    let mut phrase = phrase;
    if a.has(&["--raw-output", "--join-output", "--raw-output0"]) && filter.trim() != "." {
        phrase.push_str(" (as plain text)");
    }
    let short = if null_input {
        "build JSON".to_string()
    } else if filter.trim() == "." {
        "pretty-print JSON".to_string()
    } else {
        format!("query JSON {}", q(&filter))
    };
    let mut inputs = cx.inputs(&operands);
    inputs.extend(filter_file.map(|f| cx.target(f)));
    // `--slurpfile NAME FILE`, `--rawfile NAME FILE`: every second value is a file.
    for name in ["--slurpfile", "--rawfile"] {
        inputs.extend(
            a.values(&[name])
                .iter()
                .skip(1)
                .step_by(2)
                .map(|f| cx.target(f)),
        );
    }
    Some(
        op(Category::Query, &phrase, &short)
            .inputs(inputs)
            .outputs(vec![Target::Stdout])
            .details(Details::Query {
                language: "jq".into(),
                expression: filter,
            }),
    )
}

/// yq: the options of mikefarah's yq 4 (Go; pflag: exact long names, switches clustered,
/// options anywhere) and of kislyuk's yq 3 (Python, a jq wrapper) where they mean the
/// same, read from their documentation (neither is installed here). Left out where the
/// two differ: `-s` (a split into files there, `--slurp` here), `-f` (front matter /
/// the filter from a file), `-j`, `-0`, `--from-file`; and `--split-exp` (writes files).
const YQ: &str = "-i|--inplace|--in-place -n|--null-input -e|--exit-status -C|--colors \
    -M|--no-colors -r|--raw-output --unwrapScalar=? -I|--indent= -p|--input-format= \
    -o|--output-format= -P|--prettyPrint -N|--no-doc --expression= -v|--verbose \
    -y|--yaml-output -Y|--yaml-roundtrip -w|--width= --indentless-lists \
    --explicit-start --explicit-end -c|--compact-output -h|--help -V|--version";

fn yq(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, YQ, EXACT);
    let mut operands = a.operands.clone();
    if operands
        .first()
        .is_some_and(|w| matches!(w.text.as_str(), "e" | "eval" | "ea" | "eval-all"))
    {
        operands.remove(0);
    }
    let expr = if let Some(e) = a.value(&["--expression"]) {
        e.text.clone()
    } else if operands.len() > 1 || (operands.len() == 1 && !looks_like_file(&operands[0].text)) {
        operands.remove(0).text.clone()
    } else {
        ".".into()
    };
    let in_place = a.has(&["--inplace"]);
    let files = cx.files_phrase(&operands);
    let (category, phrase) = if in_place {
        (
            Category::Edit,
            format!("edit YAML{}: {}", suffix("in", files.clone()), q(&expr)),
        )
    } else {
        (
            Category::Query,
            format!("query YAML{}: {}", suffix("in", files.clone()), q(&expr)),
        )
    };
    let outputs = if in_place {
        cx.targets(&operands)
    } else {
        vec![Target::Stdout]
    };
    let short = if in_place {
        format!("edit YAML {}", q(&expr))
    } else {
        format!("query YAML {}", q(&expr))
    };
    Some(
        op(category, &phrase, &short)
            .inputs(cx.inputs(&operands))
            .outputs(outputs)
            .details(Details::Query {
                language: "yq".into(),
                expression: expr,
            }),
    )
}

fn looks_like_file(s: &str) -> bool {
    !s.starts_with('.')
        || s.ends_with(".yaml")
        || s.ends_with(".yml")
        || s.ends_with(".json")
        || s.ends_with(".toml")
        || s.ends_with(".xml")
}

/// sqlite3 3.54.1 (`sqlite3 -help`; its own reader: names with one dash or two, exact,
/// options anywhere, `--` ends them). Left out: `-A` (archive commands), `-init` (runs
/// the commands of a file), `-unsafe-testing`.
const SQLITE: &str = "-append -ascii -bail -batch -box -cmd= -cmdline-edit= -column -csv \
    -deserialize -echo -escape= -header -noheader -help -html -ifexists -interactive -json \
    -line -list -lookaside=2 -markdown -maxsize= -memtrace -mmap= -newline= -nofollow \
    -noinit -nonce= -no-rowid-in-view -nullvalue= -pagecache=2 -pcachetrace -quote \
    -readonly -safe -screenwidth= -separator= -stats -table -tabs -version -vfs= \
    -vfstrace -zip";

/// The dot-commands of the sqlite3 shell that only show or set how it shows results;
/// others read or write files or run programs (`.output`, `.import`, `.shell`, …).
const SQLITE_DOT: &[&str] = &[
    "tables",
    "schema",
    "fullschema",
    "indexes",
    "indices",
    "headers",
    "header",
    "mode",
    "help",
    "databases",
    "dbinfo",
    "timer",
    "width",
    "show",
    "quit",
    "exit",
    "print",
    "stats",
    "eqp",
    "explain",
    "nullvalue",
    "separator",
    "changes",
    "bail",
    "echo",
    "dump",
    "limit",
    "timeout",
    "version",
];

fn sqlite(cx: &Cx) -> Option<Operation> {
    let mut flags: Vec<(&str, Option<&Word>)> = Vec::new();
    let mut operands: Vec<&Word> = Vec::new();
    let mut i = 0;
    while let Some(w) = cx.args.get(i) {
        i += 1;
        let t = w.text.as_str();
        if t == "--" {
            operands.extend(&cx.args[i..]);
            break;
        }
        if t == "-" || !t.starts_with('-') {
            operands.push(w);
            continue;
        }
        if super::shell_changes(w, t) {
            return None;
        }
        let name = t
            .strip_prefix('-')
            .filter(|n| n.starts_with('-'))
            .unwrap_or(t);
        let o = super::modern::lookup(SQLITE, name)?;
        match o.takes {
            super::modern::Takes::Nothing => flags.push((o.canonical, None)),
            super::modern::Takes::Value => {
                flags.push((
                    o.canonical,
                    Some(super::search::next_value(cx.args, &mut i)?),
                ));
            }
            super::modern::Takes::Count(n) => {
                for _ in 0..n {
                    flags.push((
                        o.canonical,
                        Some(super::search::next_value(cx.args, &mut i)?),
                    ));
                }
            }
            _ => return None,
        }
    }
    let has = |n: &str| flags.iter().any(|(f, _)| *f == n);
    if has("-help") {
        return Some(super::system::help_op(cx.name));
    }
    if has("-version") {
        return Some(super::system::version_op(cx.name));
    }
    if cx.io.args_from_stdin {
        // `xargs sqlite3 app.db`: the inputs are the SQL.
        return None;
    }
    let db = operands.first().copied();
    let commands: Vec<&Word> = operands.iter().skip(1).copied().collect();
    let cmd_options: Vec<&Word> = flags
        .iter()
        .filter(|(f, _)| *f == "-cmd")
        .filter_map(|(_, v)| *v)
        .collect();
    let embedded = cx.cmd.embedded.as_ref().map(|e| e.source.clone());
    // Dot-commands that touch files or run programs; an expansion at the start of the
    // text or of a line may be one.
    let texts = commands
        .iter()
        .chain(&cmd_options)
        .map(|w| w.text.clone())
        .chain(embedded.clone());
    for text in texts {
        for line in text.lines() {
            let line = line.trim_start();
            if line.starts_with(['$', '`']) {
                return None;
            }
            if let Some(dot) = line.strip_prefix('.') {
                let name = dot.split_whitespace().next().unwrap_or("");
                if !SQLITE_DOT.contains(&name) {
                    return None;
                }
            }
        }
    }
    // In the order sqlite3 runs them; it reads its input only without SQL arguments.
    let mut sql: Vec<String> = cmd_options
        .iter()
        .chain(&commands)
        .map(|w| w.text.clone())
        .collect();
    let mut inputs = db.map(|d| vec![cx.target(d)]).unwrap_or_default();
    let mut from = None;
    if commands.is_empty() {
        match &cx.io.stdin {
            _ if embedded.is_some() => sql.extend(embedded),
            Stdin::Pipe => from = Some("the input".to_string()),
            Stdin::File(f) if !super::is_device(f) => {
                inputs.push(cx.redirect_target(f));
                from = Some(f.text.clone());
            }
            _ => {}
        }
    }
    let reads = has("-readonly") || from.is_none() && sql.iter().all(|s| sql_only_reads(s));
    let db_name = db.map_or("an in-memory database".to_string(), |d| d.text.clone());
    let verb = if reads { "query" } else { "run SQL on" };
    let shown = list(sql.iter().map(|s| q(s)).collect());
    let phrase = match (&from, sql.is_empty()) {
        (Some(f), true) => format!("run the SQL from {f} on SQLite {db_name}"),
        (Some(f), false) => {
            format!("run {shown} and the SQL from {f} on SQLite {db_name}")
        }
        (None, false) => format!("{verb} SQLite {db_name}: {shown}"),
        (None, true) => format!("open SQLite {db_name}"),
    };
    let mut outputs = vec![Target::Stdout];
    if !reads {
        outputs.extend(
            db.filter(|d| d.text != ":memory:" && !d.text.is_empty())
                .map(|d| cx.target(d)),
        );
    }
    let (category, short) = if reads {
        (Category::Query, "query SQLite")
    } else {
        (Category::Edit, "run SQL on SQLite")
    };
    Some(
        op(category, &phrase, short)
            .inputs(inputs)
            .outputs(outputs)
            .details(Details::Query {
                language: "sql".into(),
                expression: sql.join("\n"),
            }),
    )
}

/// PRAGMAs that show something (without a value they change nothing).
const SQL_PRAGMAS: &[&str] = &[
    "APPLICATION_ID",
    "COMPILE_OPTIONS",
    "DATABASE_LIST",
    "ENCODING",
    "FOREIGN_KEY_CHECK",
    "FOREIGN_KEY_LIST",
    "FOREIGN_KEYS",
    "FREELIST_COUNT",
    "INDEX_INFO",
    "INDEX_LIST",
    "INDEX_XINFO",
    "INTEGRITY_CHECK",
    "JOURNAL_MODE",
    "PAGE_COUNT",
    "PAGE_SIZE",
    "QUICK_CHECK",
    "SCHEMA_VERSION",
    "TABLE_INFO",
    "TABLE_LIST",
    "TABLE_XINFO",
    "USER_VERSION",
];

/// Whether every statement of `sql` (as the sqlite3 shell reads it, with dot-commands)
/// only reads the database. What is not known to counts as a change.
fn sql_only_reads(sql: &str) -> bool {
    sql_statements(sql).iter().all(|words| {
        let after = |n: usize| words.get(n..).unwrap_or_default();
        match words.first().map(String::as_str) {
            None => true,
            // Functions of the shell that write a file, run code or open an editor.
            _ if ["WRITEFILE", "LOAD_EXTENSION", "EDIT"]
                .iter()
                .any(|f| words.iter().any(|w| w == f)) =>
            {
                false
            }
            Some("SELECT" | "VALUES" | "EXPLAIN") => true,
            // `WITH x AS (…) DELETE …`
            Some("WITH") => !after(1)
                .iter()
                .zip(after(2).iter().map(String::as_str).chain([""]))
                .any(|(w, next)| match w.as_str() {
                    "INSERT" | "UPDATE" | "DELETE" => true,
                    "REPLACE" => next == "INTO",
                    _ => false,
                }),
            Some("PRAGMA") => {
                let words = after(
                    1 + usize::from(
                        words
                            .get(1)
                            .is_some_and(|w| matches!(w.as_str(), "MAIN" | "TEMP")),
                    ),
                );
                words.split_first().is_some_and(|(name, value)| {
                    let about = ["_INFO", "_XINFO", "_LIST", "_CHECK"];
                    SQL_PRAGMAS.contains(&name.as_str())
                        && (value.is_empty()
                            || about.iter().any(|end| name.ends_with(end))
                                && value.iter().all(|w| w != "="))
                })
            }
            _ => false,
        }
    })
}

/// The statements of `sql`, each as its words in upper case and its `=` signs, without
/// what is quoted, comments and dot-commands.
fn sql_statements(sql: &str) -> Vec<Vec<String>> {
    let mut out = vec![Vec::new()];
    let mut chars = sql.chars().peekable();
    let mut word = String::new();
    let mut line_start = true;
    loop {
        let c = chars.next();
        if let Some(c) = c
            && (c.is_alphanumeric() || c == '_' || c == '$')
        {
            word.extend(c.to_uppercase());
            line_start = false;
            continue;
        }
        let statement = out.last_mut();
        if let Some(statement) = statement {
            if !word.is_empty() {
                statement.push(std::mem::take(&mut word));
            }
            // A dot-command takes the rest of the line, only between statements.
            if c == Some('.') && line_start && statement.is_empty() {
                while chars.next_if(|c| *c != '\n').is_some() {}
                continue;
            }
        }
        let Some(c) = c else {
            return out;
        };
        if !c.is_whitespace() || c == '\n' {
            line_start = c == '\n';
        }
        match c {
            ';' => out.push(Vec::new()),
            '=' => out
                .iter_mut()
                .last()
                .into_iter()
                .for_each(|s| s.push("=".into())),
            '\'' | '"' | '`' | '[' => {
                let end = if c == '[' { ']' } else { c };
                while chars.next().is_some_and(|c| c != end) {}
                // A quoted name or text: a word that is no keyword.
                out.iter_mut()
                    .last()
                    .into_iter()
                    .for_each(|s| s.push("''".into()));
            }
            '-' if chars.peek() == Some(&'-') => while chars.next_if(|c| *c != '\n').is_some() {},
            '/' if chars.next_if_eq(&'*').is_some() => {
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            _ => {}
        }
    }
}
