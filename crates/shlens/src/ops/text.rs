//! Reading, searching, transforming and querying text.

use super::{Cx, OpExt, Stdin, dash_files, line_count, list, op, plural, q, suffix};
use crate::ir::{Category, Details, Operation, Target, Word};
use crate::parse::awk_script;

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    Some(match cx.name {
        "cat" => cat(cx),
        "head" | "tail" => head_tail(cx),
        "tac" => simple_read(
            cx,
            &[],
            "show {} in reverse line order",
            "reverse the line order",
            "reverse lines",
        ),
        "nl" => simple_read(
            cx,
            &["-b", "-s", "-w", "-v", "-i", "-n"],
            "show {} with line numbers",
            "number the lines",
            "number lines",
        ),
        "xxd" => xxd(cx),
        "od" | "hexdump" => simple_read(
            cx,
            &["-t", "-N", "-j", "-A", "-w"],
            "dump the bytes of {}",
            "dump the bytes",
            "dump bytes",
        ),
        "strings" => simple_read(
            cx,
            &["-n", "-t"],
            "extract printable strings from {}",
            "extract printable strings",
            "extract strings",
        ),
        "zcat" => simple_read(cx, &[], "show {} decompressed", "decompress", "decompress"),
        "less" | "more" => {
            simple_read(cx, &[], "page through {}", "page through the input", "page")
        }
        "grep" | "egrep" | "fgrep" | "rg" => search(cx),
        "sed" => sed(cx),
        "awk" | "gawk" | "mawk" => awk(cx),
        "sort" => sort(cx),
        "uniq" => uniq(cx),
        "cut" => cut(cx),
        "tr" => tr(cx),
        "rev" => transform(cx, &[], "reverse each line", "reverse lines"),
        "fold" => {
            let a = cx.parse(&["-w", "--width"]);
            let w = a
                .value(&["-w", "--width"])
                .map_or("80".into(), |w| w.text.clone());
            let a2 = cx.parse(&["-w", "--width"]);
            let what = cx
                .files_phrase(&a2.operands)
                .map(|f| format!(" of {f}"))
                .unwrap_or_default();
            op(
                Category::Transform,
                &format!("wrap the lines{what} at {w} characters"),
                "wrap lines",
            )
            .inputs(cx.inputs(&a2.operands))
            .outputs(vec![Target::Stdout])
        }
        "expand" => transform(cx, &["-t"], "convert tabs to spaces", "tabs to spaces"),
        "unexpand" => transform(cx, &["-t"], "convert spaces to tabs", "spaces to tabs"),
        "paste" => {
            let a = cx.parse(&["-d", "--delimiters"]);
            let what = cx
                .files_phrase(&a.operands)
                .unwrap_or_else(|| "input lines".into());
            op(
                Category::Transform,
                &format!("merge lines of {what} side by side"),
                "merge lines",
            )
            .inputs(cx.inputs(&a.operands))
            .outputs(vec![Target::Stdout])
        }
        "column" => {
            let a = cx.parse(&["-s", "-o", "-c", "-N", "--separator", "--output-separator"]);
            let what = cx
                .files_phrase(&a.operands)
                .unwrap_or_else(|| "the input".into());
            let phrase = if a.has(&["-t", "--table"]) {
                format!("align {what} as a table")
            } else {
                format!("arrange {what} in columns")
            };
            op(Category::Transform, &phrase, "align columns")
                .inputs(cx.inputs(&a.operands))
                .outputs(vec![Target::Stdout])
        }
        "join" => {
            let a = cx.parse(&["-1", "-2", "-t", "-j", "-o", "-a", "-e", "-v"]);
            op(
                Category::Transform,
                &format!(
                    "join {} on a common field",
                    list(a.operands.iter().map(|w| cx.show(w)).collect())
                ),
                "join files",
            )
            .inputs(cx.inputs(&a.operands))
            .outputs(vec![Target::Stdout])
        }
        "wc" => wc(cx),
        "comm" => {
            let a = cx.parse(&[]);
            let what = list(a.operands.iter().map(|w| cx.show(w)).collect());
            // `-12` arrives as the numeric-shorthand flag `-#`: read the raw words.
            let digits: String = cx
                .args
                .iter()
                .filter(|w| {
                    w.text.starts_with('-') && w.text[1..].chars().all(|c| c.is_ascii_digit())
                })
                .flat_map(|w| w.text[1..].chars().collect::<Vec<_>>())
                .collect();
            let hide = |c: char| digits.contains(c);
            let mode = match (hide('1'), hide('2'), hide('3')) {
                (true, true, false) => "lines in both",
                (false, true, true) => "lines only in the first",
                (true, false, true) => "lines only in the second",
                _ => "common and unique lines",
            };
            op(
                Category::Compare,
                &format!("compare sorted {what}: {mode}"),
                &format!("compare {what}"),
            )
            .inputs(cx.inputs(&a.operands))
            .outputs(vec![Target::Stdout])
        }
        "diff" | "cmp" => {
            let a = cx.parse(&["-U", "-C", "-x", "--exclude", "-I", "--label"]);
            let what = list(a.operands.iter().map(|w| cx.show(w)).collect());
            let mut phrase = format!("compare {what}");
            if a.has(&["-r", "--recursive"]) {
                phrase.push_str(" (recursively)");
            }
            if a.has(&["-q", "--brief"]) || cx.name == "cmp" {
                phrase.push_str(", report only whether they differ");
            }
            op(Category::Compare, &phrase, &format!("compare {what}"))
                .inputs(cx.inputs(&a.operands))
                .outputs(vec![Target::Stdout])
        }
        "md5sum" | "sha1sum" | "sha256sum" | "sha512sum" | "cksum" | "b2sum" => {
            let a = cx.parse(&[]);
            let algo = cx.name.trim_end_matches("sum");
            let algo = if algo.is_empty() || algo == "ck" {
                "checksum"
            } else {
                algo
            };
            let what = cx
                .source_phrase(&a.operands)
                .unwrap_or_else(|| "the input".into());
            let phrase = if a.has(&["-c", "--check"]) {
                format!("verify {} checksums listed in {what}", algo.to_uppercase())
            } else {
                format!("compute {} checksum of {what}", algo.to_uppercase())
            };
            op(Category::Compare, &phrase, "checksum")
                .inputs(cx.inputs(&a.operands))
                .outputs(vec![Target::Stdout])
        }
        "jq" => jq(cx),
        "yq" => yq(cx),
        "xan" => xan(cx),
        "sqlite3" => sqlite(cx),
        "html-to-markdown" => {
            let a = cx.parse(&[]);
            op(
                Category::Transform,
                &format!(
                    "convert{} from HTML to Markdown",
                    suffix("", cx.files_phrase(&a.operands))
                ),
                "HTML to Markdown",
            )
            .inputs(cx.inputs(&a.operands))
            .outputs(vec![Target::Stdout])
        }
        _ => return None,
    })
}

fn cat(cx: &Cx) -> Operation {
    let a = cx.parse(&[]);
    if a.operands.is_empty() && !cx.io.args_from_stdin {
        return match &cx.io.stdin {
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
        };
    }
    let files = cx.files_phrase(&a.operands).unwrap_or_default();
    let (phrase, short) = if a.operands.len() > 1 && cx.io.stdout_to.is_some() {
        (format!("concatenate {files}"), "concatenate".to_string())
    } else if cx.io.piped_out {
        (format!("read {files}"), format!("read {files}"))
    } else {
        (format!("show {files}"), format!("read {files}"))
    };
    let phrase = if a.has(&["-n", "--number"]) {
        format!("{phrase} with line numbers")
    } else {
        phrase
    };
    op(Category::Read, &phrase, &short)
        .inputs(cx.inputs(&a.operands))
        .outputs(vec![Target::Stdout])
}

fn head_tail(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-n",
        "-c",
        "--lines",
        "--bytes",
        "-s",
        "--sleep-interval",
        "--pid",
    ]);
    let head = cx.name == "head";
    let follow = !head && a.has(&["-f", "-F", "--follow"]);
    let (count, unit) = if let Some(c) = a.value(&["-c", "--bytes"]) {
        (c.text.clone(), "bytes")
    } else {
        let n = a
            .value(&["-n", "--lines", "-#"])
            .map_or("10".into(), |w| w.text.clone());
        (n, "lines")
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
    op(Category::Read, &phrase, &short)
        .inputs(cx.inputs(&a.operands))
        .outputs(vec![Target::Stdout])
}

/// `with_source` has a `{}` for the file; `piped` is used without one.
fn simple_read(
    cx: &Cx,
    value_flags: &[&str],
    with_source: &str,
    piped: &str,
    short: &str,
) -> Operation {
    let a = cx.parse(value_flags);
    let phrase = match cx.source_phrase(&a.operands) {
        Some(src) => with_source.replace("{}", &src),
        None => piped.to_string(),
    };
    op(Category::Read, &phrase, short)
        .inputs(cx.inputs(&a.operands))
        .outputs(vec![Target::Stdout])
}

fn transform(cx: &Cx, value_flags: &[&str], phrase: &str, short: &str) -> Operation {
    let a = cx.parse(value_flags);
    let phrase = format!("{phrase}{}", suffix("of", cx.files_phrase(&a.operands)));
    op(Category::Transform, &phrase, short)
        .inputs(cx.inputs(&a.operands))
        .outputs(vec![Target::Stdout])
}

// ------------------------------------------------------------------ search

fn search(cx: &Cx) -> Operation {
    let rg = cx.name == "rg";
    let value_flags: &[&str] = if rg {
        &[
            "-e",
            "-f",
            "-g",
            "-t",
            "-T",
            "-A",
            "-B",
            "-C",
            "-m",
            "-M",
            "-j",
            "-r",
            "-E",
            "--regexp",
            "--file",
            "--glob",
            "--iglob",
            "--type",
            "--type-not",
            "--max-count",
            "--max-depth",
            "--max-columns",
            "--replace",
            "--context",
            "--after-context",
            "--before-context",
            "--sort",
            "--sortr",
            "--color",
            "--colors",
            "--encoding",
            "--threads",
            "--type-add",
            "--max-filesize",
            "--path-separator",
            "--field-match-separator",
        ]
    } else {
        &[
            "-e",
            "-f",
            "-A",
            "-B",
            "-C",
            "-m",
            "-d",
            "-D",
            "--regexp",
            "--file",
            "--include",
            "--exclude",
            "--exclude-dir",
            "--max-count",
            "--context",
            "--after-context",
            "--before-context",
            "--label",
            "--binary-files",
        ]
    };
    let a = cx.parse(value_flags);
    if rg && a.has(&["--files"]) {
        let dirs = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
        let mut phrase = format!("list files under {dirs}");
        let globs: Vec<String> = a
            .values(&["-g", "--glob", "--iglob"])
            .iter()
            .map(|g| q(&g.text))
            .collect();
        if !globs.is_empty() {
            phrase = format!("list {} files under {dirs}", list(globs));
        }
        return op(Category::Find, &phrase, "list files")
            .inputs(cx.targets(&a.operands))
            .outputs(vec![Target::Stdout]);
    }
    let mut operands = a.operands.clone();
    let explicit: Vec<&Word> = a.values(&["-e", "--regexp"]);
    let pattern_file = a.value(&["-f", "--file"]);
    let pattern: String = if !explicit.is_empty() {
        explicit
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join("` or `")
    } else if let Some(f) = pattern_file {
        format!("patterns from {}", f.text)
    } else if !operands.is_empty() {
        operands.remove(0).text.clone()
    } else {
        String::new()
    };
    let fixed = a.has(&["-F", "--fixed-strings"]) || cx.name == "fgrep";
    let ignore_case = a.has(&["-i", "--ignore-case", "-S", "--smart-case", "-y"]);
    let invert = a.has(&["-v", "--invert-match"]);
    let recursive = rg || a.has(&["-r", "-R", "--recursive", "--dereference-recursive"]);
    let shown_pattern = if pattern_file.is_some() && explicit.is_empty() {
        pattern.clone()
    } else {
        q(&pattern)
    };

    let mut where_ = cx.files_phrase(&operands);
    if where_.is_none() && recursive && !matches!(cx.io.stdin, Stdin::Pipe) {
        where_ = Some(cx.here());
    }
    let filter = where_.is_none() && matches!(cx.io.stdin, Stdin::Pipe | Stdin::Text(_));
    // `-s` (grep) only hides messages about unreadable files.
    let quiet = a.has(&["-q", "--quiet"]) || (!rg && a.has(&["--silent"]));
    let mut phrase = if quiet {
        format!(
            "check whether {} contains {shown_pattern}",
            where_.clone().unwrap_or_else(|| "the input".into())
        )
    } else if filter {
        let verb = if invert { "drop" } else { "keep" };
        format!("{verb} lines matching {shown_pattern}")
    } else if invert {
        let src = where_
            .clone()
            .or_else(|| cx.source_phrase(&[]))
            .unwrap_or_default();
        format!("show {src} without the lines matching {shown_pattern}")
    } else if pattern.is_empty() {
        format!(
            "search {}",
            where_
                .clone()
                .or_else(|| cx.source_phrase(&[]))
                .unwrap_or_default()
        )
    } else {
        format!(
            "search {} for {shown_pattern}",
            where_
                .clone()
                .or_else(|| cx.source_phrase(&[]))
                .unwrap_or_default()
        )
    };
    let mut notes = Vec::new();
    if ignore_case {
        notes.push("ignoring case".to_string());
    }
    if fixed {
        notes.push("plain text".to_string());
    }
    if a.has(&["-w", "--word-regexp"]) {
        notes.push("whole words".to_string());
    }
    let includes: Vec<String> = a
        .values(&["--include", "-g", "--glob", "--iglob"])
        .iter()
        .map(|g| q(&g.text))
        .collect();
    if !includes.is_empty() {
        notes.push(format!("only {} files", list(includes)));
    }
    let types: Vec<String> = a
        .values(&["-t", "--type"])
        .iter()
        .map(|t| t.text.clone())
        .collect();
    if !types.is_empty() {
        notes.push(format!("only {} files", list(types)));
    }
    if !notes.is_empty() {
        phrase = format!("{phrase} ({})", notes.join(", "));
    }
    if !quiet {
        if a.has(&["-l", "--files-with-matches"]) {
            phrase.push_str(", list matching files");
        } else if a.has(&["-L", "--files-without-match"]) {
            phrase.push_str(", list files without a match");
        } else if a.has(&["-c", "--count"]) {
            phrase.push_str(", count matches");
        } else if a.has(&["-o", "--only-matching"]) {
            phrase.push_str(", print only the matches");
        }
        if let Some(m) = a.value(&["-m", "--max-count"]) {
            phrase.push_str(&format!(
                ", stop after {} per file",
                plural_str(&m.text, "match", "matches")
            ));
        }
    }
    let short = if filter || invert {
        format!("{} {}", if invert { "drop" } else { "keep" }, q(&pattern))
    } else if quiet {
        format!("check for {}", q(&pattern))
    } else {
        format!("search for {}", q(&pattern))
    };
    let inputs = if operands.is_empty() && recursive && !matches!(cx.io.stdin, Stdin::Pipe) {
        let dot = Word {
            text: ".".into(),
            dynamic: false,
            glob: false,
            span: cx.cmd.span,
        };
        vec![cx.target(&dot)]
    } else {
        cx.inputs(&operands)
    };
    op(Category::Search, &phrase, &short)
        .inputs(inputs)
        .outputs(vec![Target::Stdout])
        .details(Details::Search {
            pattern,
            fixed,
            ignore_case,
            invert,
        })
}

fn plural_str(n: &str, one: &str, many: &str) -> String {
    if n == "1" {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

// ------------------------------------------------------------------ sed / awk

fn sed(cx: &Cx) -> Operation {
    // `-i[SUFFIX]` / `--in-place[=SUFFIX]` take an optional attached suffix (`-i.bak`), and
    // BSD sed an empty word (`-i ''`): take them out before the generic parsing, which
    // would read the suffix as clustered flags.
    let mut words: Vec<Word> = Vec::new();
    let mut in_place = false;
    let mut it = cx.args.iter().peekable();
    while let Some(w) = it.next() {
        let t = w.text.as_str();
        if t == "-i" || t == "--in-place" {
            in_place = true;
            if it.peek().is_some_and(|n| n.text.is_empty()) {
                it.next();
            }
        } else if t.starts_with("--in-place=") || (t.starts_with("-i") && !t.starts_with("--")) {
            in_place = true;
        } else if t.len() > 2
            && t.starts_with('-')
            && !t.starts_with("--")
            && t.ends_with('i')
            && t[1..].chars().all(|c| "nEsrzu".contains(c) || c == 'i')
        {
            // `-ni`, `-Ei`
            in_place = true;
            let mut rest = w.clone();
            rest.text = t.trim_end_matches('i').to_string();
            words.push(rest);
        } else {
            words.push(w.clone());
        }
    }
    let a = super::Args::parse(
        &words,
        &["-e", "-f", "-l", "--expression", "--file", "--line-length"],
    );
    let quiet = a.has(&["-n", "--quiet", "--silent"]);
    let mut operands = a.operands.clone();
    let scripts: Vec<&Word> = a.values(&["-e", "--expression"]);
    let script: Option<String> = if !scripts.is_empty() {
        Some(
            scripts
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    } else if a.value(&["-f", "--file"]).is_some() {
        None
    } else if !operands.is_empty() {
        Some(operands.remove(0).text.clone())
    } else {
        None
    };
    // `-` among the files is the standard input; nothing of it is edited in place.
    if in_place {
        operands.retain(|w| w.text != "-" || w.dynamic);
    } else {
        dash_files(&mut operands, 0);
    }
    let files = cx.files_phrase(&operands);
    let inputs = cx.inputs(&operands);
    let outputs = if in_place {
        cx.targets(&operands)
    } else {
        vec![Target::Stdout]
    };
    let mut category = if in_place {
        Category::Edit
    } else {
        Category::Transform
    };

    let Some(script) = script else {
        let f = a
            .value(&["-f", "--file"])
            .map_or(String::new(), |w| w.text.clone());
        let what = files.map(|f| format!(" {f}")).unwrap_or_default();
        return op(
            category,
            &format!("edit{what} with the sed script {f}"),
            "sed script",
        )
        .inputs(inputs)
        .outputs(outputs);
    };
    let cmds = sed_commands(&script);
    let subs: Vec<&SedCmd> = cmds
        .iter()
        .filter(|c| matches!(c, SedCmd::Substitute { .. }))
        .collect();
    let mut details = None;
    let (phrase, short) = if !cmds.is_empty() && subs.len() == cmds.len() {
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
        && quiet
    {
        if !in_place {
            category = Category::Read;
        }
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
        (
            format!("{what}{target} with sed: {}", q(&script)),
            format!("sed {}", q(&script)),
        )
    };
    let mut o = op(category, &phrase, &short)
        .inputs(inputs)
        .outputs(outputs);
    o.details = details;
    o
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

fn awk(cx: &Cx) -> Operation {
    let script = awk_script(cx.args).map(|w| w.text.clone());
    let script_pos =
        awk_script(cx.args).and_then(|s| cx.args.iter().position(|w| std::ptr::eq(w, s)));
    let mut operands: Vec<&Word> = match script_pos {
        Some(p) => cx.args[p + 1..]
            .iter()
            .filter(|w| !w.text.contains('=') || w.text.starts_with('/'))
            .collect(),
        None => Vec::new(),
    };
    // `-` among the files is the standard input.
    dash_files(&mut operands, 0);
    let sep = cx.args.iter().enumerate().find_map(|(i, w)| {
        if w.text == "-F" {
            cx.args.get(i + 1).map(|v| v.text.clone())
        } else {
            w.text.strip_prefix("-F").map(str::to_string)
        }
    });
    let files = cx.files_phrase(&operands);
    let sep_note = sep
        .map(|s| format!(" (split on {})", q(&s)))
        .unwrap_or_default();
    let (phrase, short) = match script.as_deref().map(str::trim) {
        Some(s) if is_print_columns(s).is_some() => {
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
        Some(s)
            if s.starts_with('/')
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
        Some(s) => (
            format!(
                "process{} with awk: {}{sep_note}",
                suffix("", files.clone()),
                q(s)
            ),
            "awk".into(),
        ),
        None => ("process with an awk script".into(), "awk".into()),
    };
    op(Category::Transform, &phrase, &short)
        .inputs(cx.inputs(&operands))
        .outputs(vec![Target::Stdout])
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

fn sort(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-k",
        "-t",
        "-o",
        "-S",
        "-T",
        "--key",
        "--field-separator",
        "--output",
        "--buffer-size",
        "--parallel",
    ]);
    let mut how = Vec::new();
    if a.has(&["-n", "--numeric-sort", "-g", "--general-numeric-sort"]) {
        how.push("numerically".to_string());
    }
    if a.has(&["-h", "--human-numeric-sort"]) {
        how.push("by size".to_string());
    }
    if a.has(&["-V", "--version-sort"]) {
        how.push("by version".to_string());
    }
    if let Some(k) = a.value(&["-k", "--key"]) {
        how.push(format!(
            "by field {}",
            k.text.split(',').next().unwrap_or(&k.text)
        ));
    }
    if a.has(&["-r", "--reverse"]) {
        how.push("in reverse".to_string());
    }
    let unique = a.has(&["-u", "--unique"]);
    let verb = if unique {
        "sort and deduplicate"
    } else {
        "sort"
    };
    let what = cx
        .files_phrase(&a.operands)
        .unwrap_or_else(|| "lines".into());
    let mut phrase = format!("{verb} {what}");
    if !how.is_empty() {
        phrase.push(' ');
        phrase.push_str(&how.join(", "));
    }
    let mut outputs = vec![Target::Stdout];
    if let Some(o) = a.value(&["-o", "--output"]) {
        phrase.push_str(&format!(", save to {}", o.text));
        outputs = vec![cx.target(o)];
    }
    op(Category::Transform, &phrase, verb)
        .inputs(cx.inputs(&a.operands))
        .outputs(outputs)
}

fn uniq(cx: &Cx) -> Operation {
    let a = cx.parse(&["-f", "-s", "-w"]);
    let (phrase, short) = if a.has(&["-c", "--count"]) {
        ("count repeated lines", "count repeats")
    } else if a.has(&["-d", "--repeated"]) {
        ("show only repeated lines", "repeated lines")
    } else if a.has(&["-u", "--unique"]) {
        ("show only lines that aren't repeated", "unique lines")
    } else {
        ("remove repeated lines", "deduplicate")
    };
    // `uniq [INPUT [OUTPUT]]`: the second operand is written.
    let mut input: Vec<&Word> = a.operands.iter().take(1).copied().collect();
    dash_files(&mut input, 0);
    let mut phrase = format!("{phrase}{}", suffix("of", cx.files_phrase(&input)));
    let mut outputs = vec![Target::Stdout];
    if let Some(o) = a.operands.get(1) {
        phrase.push_str(&format!(", save to {}", cx.show(o)));
        outputs = vec![cx.target(o)];
    }
    op(Category::Transform, &phrase, short)
        .inputs(cx.inputs(&input))
        .outputs(outputs)
}

/// `xxd [options] [infile [outfile]]`; its long options have one dash (`-len 16`).
fn xxd(cx: &Cx) -> Operation {
    const VALUE: &[&str] = &[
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
    let mut operands: Vec<&Word> = Vec::new();
    let mut revert = false;
    let mut words = cx.args.iter();
    while let Some(w) = words.next() {
        if w.text == "--" {
            operands.extend(words.by_ref());
        } else if w.text.len() > 1 && w.text.starts_with('-') {
            revert |= w.text.starts_with("-r");
            if VALUE.contains(&w.text.as_str()) {
                words.next();
            }
        } else {
            operands.push(w);
        }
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
    op(category, &phrase, short)
        .inputs(cx.inputs(&input))
        .outputs(outputs)
}

fn cut(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-d",
        "-f",
        "-c",
        "-b",
        "--delimiter",
        "--fields",
        "--characters",
        "--bytes",
        "--output-delimiter",
    ]);
    let (what, short) = if let Some(f) = a.value(&["-f", "--fields"]) {
        let plural = f.text.contains([',', '-']);
        (
            format!("field{} {}", if plural { "s" } else { "" }, f.text),
            "extract fields",
        )
    } else if let Some(c) = a.value(&["-c", "--characters", "-b", "--bytes"]) {
        (format!("characters {}", c.text), "extract characters")
    } else {
        ("parts".into(), "cut")
    };
    let sep = a
        .value(&["-d", "--delimiter"])
        .map(|d| format!(" (split on {})", q(&d.text)))
        .unwrap_or_default();
    op(
        Category::Transform,
        &format!(
            "extract {what}{}{sep}",
            suffix("of", cx.files_phrase(&a.operands))
        ),
        short,
    )
    .inputs(cx.inputs(&a.operands))
    .outputs(vec![Target::Stdout])
}

fn tr(cx: &Cx) -> Operation {
    let a = cx.parse(&[]);
    let sets: Vec<&str> = a.operands.iter().map(|w| w.text.as_str()).collect();
    let delete = a.has(&["-d", "--delete"]);
    let squeeze = a.has(&["-s", "--squeeze-repeats"]);
    let complement = if a.has(&["-c", "-C", "--complement"]) {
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
    op(Category::Transform, &phrase, &short)
        .inputs(cx.inputs(&[]))
        .outputs(vec![Target::Stdout])
}

fn is_case(a: &str, b: &str) -> bool {
    let set = |s: &str| {
        s.contains("a-z") || s.contains("A-Z") || s.contains("[:lower:]") || s.contains("[:upper:]")
    };
    set(a) && set(b)
}

fn wc(cx: &Cx) -> Operation {
    let a = cx.parse(&["--files0-from"]);
    let mut what = Vec::new();
    if a.has(&["-l", "--lines"]) {
        what.push("lines");
    }
    if a.has(&["-w", "--words"]) {
        what.push("words");
    }
    if a.has(&["-c", "--bytes"]) {
        what.push("bytes");
    }
    if a.has(&["-m", "--chars"]) {
        what.push("characters");
    }
    if a.has(&["-L", "--max-line-length"]) {
        what.push("the longest line");
    }
    if what.is_empty() {
        what = vec!["lines", "words", "bytes"];
    }
    let what = list(what.into_iter().map(str::to_string).collect());
    op(
        Category::Transform,
        &format!("count {what}{}", suffix("in", cx.files_phrase(&a.operands))),
        &format!("count {what}"),
    )
    .inputs(cx.inputs(&a.operands))
    .outputs(vec![Target::Stdout])
}

// ------------------------------------------------------------------ structured data

fn jq(cx: &Cx) -> Operation {
    // `--arg name value` and friends take two values.
    let mut args: Vec<Word> = Vec::new();
    let mut i = 0;
    let mut filter_file = None;
    while i < cx.args.len() {
        let t = cx.args[i].text.as_str();
        match t {
            "--arg" | "--argjson" | "--slurpfile" | "--rawfile" => i += 3,
            "--indent" | "--tab" if t == "--indent" => i += 2,
            "-f" | "--from-file" => {
                filter_file = cx.args.get(i + 1).cloned();
                i += 2;
            }
            "-L" => i += 2,
            _ => {
                args.push(cx.args[i].clone());
                i += 1;
            }
        }
    }
    let a = super::Args::parse(&args, &[]);
    let mut operands = a.operands.clone();
    let null_input = a.has(&["-n", "--null-input"]);
    let filter = match filter_file {
        Some(f) => format!("filter from {}", f.text),
        None if !operands.is_empty() => operands.remove(0).text.clone(),
        None => ".".into(),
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
    if a.has(&["-r", "--raw-output", "-j", "--join-output"]) && filter.trim() != "." {
        phrase.push_str(" (as plain text)");
    }
    let short = if null_input {
        "build JSON".to_string()
    } else if filter.trim() == "." {
        "pretty-print JSON".to_string()
    } else {
        format!("query JSON {}", q(&filter))
    };
    op(Category::Query, &phrase, &short)
        .inputs(cx.inputs(&operands))
        .outputs(vec![Target::Stdout])
        .details(Details::Query {
            language: "jq".into(),
            expression: filter,
        })
}

fn yq(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-p",
        "-o",
        "--input-format",
        "--output-format",
        "-I",
        "--indent",
        "--from-file",
    ]);
    let mut operands = a.operands.clone();
    if operands
        .first()
        .is_some_and(|w| matches!(w.text.as_str(), "e" | "eval" | "ea" | "eval-all"))
    {
        operands.remove(0);
    }
    let expr = if operands.len() > 1 || (operands.len() == 1 && !looks_like_file(&operands[0].text))
    {
        operands.remove(0).text.clone()
    } else {
        ".".into()
    };
    let in_place = a.has(&["-i", "--inplace"]);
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
    op(category, &phrase, &short)
        .inputs(cx.inputs(&operands))
        .outputs(outputs)
        .details(Details::Query {
            language: "yq".into(),
            expression: expr,
        })
}

fn looks_like_file(s: &str) -> bool {
    !s.starts_with('.')
        || s.ends_with(".yaml")
        || s.ends_with(".yml")
        || s.ends_with(".json")
        || s.ends_with(".toml")
        || s.ends_with(".xml")
}

fn xan(cx: &Cx) -> Operation {
    let Some(sub) = cx.args.first() else {
        return op(Category::Query, "process CSV", "process CSV");
    };
    let rest = &cx.args[1..];
    let a = super::Args::parse(
        rest,
        &[
            "-d",
            "--delimiter",
            "-o",
            "--output",
            "-s",
            "--select",
            "-l",
            "--limit",
        ],
    );
    let files: Vec<&Word> = a
        .operands
        .iter()
        .copied()
        .filter(|w| looks_like_table(&w.text))
        .collect();
    let others: Vec<&str> = a
        .operands
        .iter()
        .filter(|w| !looks_like_table(&w.text))
        .map(|w| w.text.as_str())
        .collect();
    let target = suffix("in", cx.files_phrase(&files));
    let arg = others.first().map(|s| q(s)).unwrap_or_default();
    let phrase = match sub.text.as_str() {
        "headers" | "h" => format!("show the column names{target}"),
        "count" => format!("count rows{target}"),
        "select" => format!("select columns {arg}{target}"),
        "search" => format!("search rows{target} for {arg}"),
        "filter" => format!("filter rows{target}: {arg}"),
        "sort" => format!("sort rows{target}"),
        "frequency" | "freq" => format!("count values{target}"),
        "stats" => format!("compute column statistics{target}"),
        "view" | "v" | "flatten" | "f" => match cx.files_phrase(&files) {
            Some(f) => format!("show {f} as a table"),
            None => "show the table".into(),
        },
        "slice" => format!("take a slice of rows{target}"),
        "map" => format!("add computed columns{target}: {arg}"),
        "groupby" | "agg" => format!("aggregate rows{target}: {arg}"),
        "join" => format!(
            "join {}",
            list(files.iter().map(|w| w.text.clone()).collect())
        ),
        s => format!("run xan {s}{target}"),
    };
    op(Category::Query, &phrase, &format!("CSV {}", sub.text))
        .inputs(cx.inputs(&files))
        .outputs(vec![Target::Stdout])
        .details(Details::Query {
            language: "xan".into(),
            expression: rest
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        })
}

fn looks_like_table(s: &str) -> bool {
    [".csv", ".tsv", ".tab", ".psv", ".gz"]
        .iter()
        .any(|e| s.ends_with(e))
        || s == "-"
}

fn sqlite(cx: &Cx) -> Operation {
    let a = cx.parse(&["-cmd", "-separator", "-newline", "-nullvalue", "-init"]);
    let db = a.operands.first().copied();
    let sql = a
        .operands
        .get(1)
        .map(|w| w.text.clone())
        .or_else(|| cx.cmd.embedded.as_ref().map(|e| e.source.clone()));
    let db_name = db.map_or("an in-memory database".to_string(), |d| d.text.clone());
    let phrase = match &sql {
        Some(s) => {
            let upper = s.trim_start().to_uppercase();
            let verb = if upper.starts_with("SELECT")
                || upper.starts_with("WITH")
                || upper.starts_with('.')
            {
                "query"
            } else {
                "run SQL on"
            };
            format!("{verb} SQLite {db_name}: {}", q(s))
        }
        None => format!("open SQLite {db_name}"),
    };
    op(Category::Query, &phrase, "query SQLite")
        .inputs(db.map(|d| vec![cx.target(d)]).unwrap_or_default())
        .outputs(vec![Target::Stdout])
        .details(Details::Query {
            language: "sql".into(),
            expression: sql.unwrap_or_default(),
        })
}
