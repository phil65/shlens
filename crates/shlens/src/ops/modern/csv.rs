//! `xsv` and `qsv`, the CSV toolkits.
//!
//! Option tables and usage lines were verified from upstream source:
//! - `BurntSushi/xsv` 0.13.0 (`src/main.rs` and all 21 subcommands in `src/cmd/*.rs`)
//! - `dathere/qsv` 30.0.0 (`src/main.rs`, `src/config.rs`, and `src/cmd/*.rs`)
//!
//! Both tools parse arguments with docopt (just like `xan`): options may stand anywhere,
//! `--` ends them, long options are never abbreviated, and the first usage line that fits
//! the operands decides what each one is. Any unknown option or subcommand, or a glob /
//! brace list whose extra words could fill another slot, leaves the command unknown.
//!
//! For `qsv`, subcommands and options that run arbitrary code, call external APIs/LLMs,
//! access the clipboard/GUI, or write sidecar files with complex naming are deliberately
//! left unknown (`foreach`, `luau`, `py`, `apply`, `sqlp`, `scoresql`, `fetch`,
//! `fetchpost`, `describegpt`, `geocode`, `geoconvert`, `get`, `pro`, `prompt`,
//! `clipboard`, `to`, `viz`, `template`, `extsort`, `extdedup`, `split --filter`,
//! `frequency --stats-filter`, `stats --stats-jsonl`, `QSV_AUTOINDEX_SIZE`, …).

use super::super::system::{help_op, version_op};
use super::super::{Cx, OpExt, Stdin, list, may_split, op, q, suffix};
use super::{env_set, has_placeholder};
use crate::ir::{Category, Details, Operation, Span, Target, Word};

fn printed(phrase: String, short: &str) -> Operation {
    op(Category::Print, &phrase, short).outputs(vec![Target::Stdout])
}

fn is_dash(w: &Word) -> bool {
    w.text == "-" && !w.dynamic
}

fn is_http_url(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

// ------------------------------------------------------------------ shared docopt engine

#[derive(Clone, Copy)]
enum Common {
    /// `-o`, `-d`, `-n`, `-h`.
    All,
    /// `-o`, `-d`, `-h`.
    NoHeaders,
    /// `-d`, `-n`, `-h`: writes no table.
    NoOutput,
    /// `-o`, `-h`.
    OutputOnly,
    /// `-d`, `-h`.
    DelimOnly,
    /// `-h`.
    HelpOnly,
}

struct Spec {
    values: &'static str,
    switches: &'static str,
    common: Common,
    usage: &'static [&'static str],
}

impl Spec {
    fn takes_value(&self, name: &str) -> Option<bool> {
        let (cv, cs): (&[&str], &[&str]) = match self.common {
            Common::All => (
                &["-o", "--output", "-d", "--delimiter"],
                &["-n", "--no-headers"],
            ),
            Common::NoHeaders => (&["-o", "--output", "-d", "--delimiter"], &[]),
            Common::NoOutput => (&["-d", "--delimiter"], &["-n", "--no-headers"]),
            Common::OutputOnly => (&["-o", "--output"], &[]),
            Common::DelimOnly => (&["-d", "--delimiter"], &[]),
            Common::HelpOnly => (&[], &[]),
        };
        if cv.contains(&name) || self.values.split_whitespace().any(|v| v == name) {
            Some(true)
        } else if matches!(name, "-h" | "--help")
            || cs.contains(&name)
            || self.switches.split_whitespace().any(|s| s == name)
        {
            Some(false)
        } else {
            None
        }
    }
}

const fn s(
    values: &'static str,
    switches: &'static str,
    common: Common,
    usage: &'static [&'static str],
) -> Spec {
    Spec {
        values,
        switches,
        common,
        usage,
    }
}

const INPUT: &[&str] = &["[<input>]"];
const INPUTS: &[&str] = &["[<input>...]"];

type Flags = Vec<(String, Option<Word>)>;

fn part(w: &Word, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: w.dynamic,
        glob: w.glob,
        braces: w.braces,
        quoted: w.quoted,
        span: w.span,
    }
}

fn parse_docopt<'a>(words: &'a [Word], spec: &Spec) -> Option<(Flags, Vec<&'a Word>, Vec<usize>)> {
    let mut flags: Flags = Vec::new();
    let mut split_values = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    let mut only_operands = false;
    while let Some(w) = words.get(i) {
        i += 1;
        let t = w.text.as_str();
        if only_operands || t == "-" || !t.starts_with('-') {
            operands.push(w);
            continue;
        }
        if t == "--" {
            only_operands = true;
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (format!("--{n}"), Some(part(w, v))),
                None => (t.to_string(), None),
            };
            match (spec.takes_value(&name)?, attached) {
                (true, Some(v)) => {
                    if may_split(&v) {
                        split_values.push(operands.len());
                    }
                    flags.push((name, Some(v)));
                }
                (true, None) => {
                    let v = words.get(i)?;
                    if may_split(v) {
                        split_values.push(operands.len());
                    }
                    flags.push((name, Some(v.clone())));
                    i += 1;
                }
                (false, Some(_)) => return None,
                (false, None) => flags.push((name, None)),
            }
            continue;
        }
        let rest = &t[1..];
        for (at, c) in rest.char_indices() {
            let name = format!("-{c}");
            if spec.takes_value(&name)? {
                let attached = &rest[at + c.len_utf8()..];
                let v = if attached.is_empty() {
                    i += 1;
                    words.get(i - 1)?.clone()
                } else {
                    part(w, attached)
                };
                if may_split(&v) {
                    split_values.push(operands.len());
                }
                flags.push((name, Some(v)));
                break;
            }
            flags.push((name, None));
        }
    }
    Some((flags, operands, split_values))
}

const EXTRA: &str = "\0";

type Fit<'a> = (usize, Vec<(&'static str, &'a Word)>, Option<usize>);

fn fit<'a>(usage: &[&'static str], operands: &[&'a Word], flags: &Flags) -> Option<Fit<'a>> {
    'lines: for (index, line) in usage.iter().enumerate() {
        let mut out = Vec::new();
        let mut rest = operands.iter().copied();
        let mut many_from = None;
        for el in line.split_whitespace() {
            if el.starts_with('-') {
                let names: Vec<&str> = el.split('|').collect();
                if !flags.iter().any(|(f, _)| names.contains(&f.as_str())) {
                    continue 'lines;
                }
            } else if let Some(name) = el.strip_prefix("[<").and_then(|e| e.strip_suffix(">...]")) {
                many_from = Some(out.len());
                out.extend(rest.by_ref().map(|w| (name, w)));
            } else if let Some(name) = el.strip_prefix("[<").and_then(|e| e.strip_suffix(">]")) {
                if let Some(w) = rest.next() {
                    out.push((name, w));
                }
            } else if let Some(name) = el.strip_prefix('<').and_then(|e| e.strip_suffix('>')) {
                let Some(w) = rest.next() else {
                    continue 'lines;
                };
                out.push((name, w));
            } else {
                let alts = el.trim_start_matches('(').trim_end_matches(')');
                match rest.next() {
                    Some(w)
                        if w.text == EXTRA
                            || (!w.dynamic && alts.split('|').any(|a| a == w.text)) =>
                    {
                        out.push(("", w));
                    }
                    _ => continue 'lines,
                }
            }
        }
        if rest.next().is_some() {
            continue;
        }
        return Some((index, out, many_from));
    }
    None
}

fn assign<'a>(
    usage: &[&'static str],
    operands: &[&'a Word],
    flags: &Flags,
    split_values: &[usize],
    span: Span,
) -> Option<Vec<(&'static str, &'a Word)>> {
    let (line, out, many_from) = fit(usage, operands, flags)?;
    let extra = Word {
        text: EXTRA.into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span,
    };
    let mut splits: Vec<(usize, bool)> = operands
        .iter()
        .enumerate()
        .filter(|(_, w)| may_split(w))
        .map(|(i, _)| (i + 1, many_from.is_some_and(|m| i >= m)))
        .collect();
    splits.extend(split_values.iter().map(|&at| (at, false)));
    for (at, in_many) in splits {
        for n in 1..=5 {
            let mut more: Vec<&Word> = operands.to_vec();
            more.splice(at..at, std::iter::repeat_n(&extra, n));
            if let Some((other, _, _)) = fit(usage, &more, flags)
                && !(in_many && other == line)
            {
                return None;
            }
        }
    }
    Some(out)
}

// ------------------------------------------------------------------ shared helpers

struct C<'a> {
    cx: &'a Cx<'a>,
    tool: &'static str,
    sub: &'a str,
    flags: Flags,
    pos: Vec<(&'static str, &'a Word)>,
    args: &'a [Word],
}

impl C<'_> {
    fn has(&self, names: &[&str]) -> bool {
        self.flags.iter().any(|(f, _)| names.contains(&f.as_str()))
    }

    fn value(&self, names: &[&str]) -> Option<Word> {
        self.flags
            .iter()
            .rev()
            .find(|(f, _)| names.contains(&f.as_str()))
            .and_then(|(_, w)| w.clone())
    }

    fn one(&self, name: &str) -> Option<&Word> {
        self.pos.iter().find(|(n, _)| *n == name).map(|(_, w)| *w)
    }

    fn all(&self, name: &str) -> Vec<&Word> {
        self.pos
            .iter()
            .filter(|(n, _)| *n == name)
            .map(|(_, w)| *w)
            .collect()
    }

    fn literal(&self) -> Option<&str> {
        self.one("").map(|w| w.text.as_str())
    }

    fn q(&self, name: &str) -> String {
        self.one(name)
            .map(|w| {
                if w.text.trim().is_empty() {
                    format!("`{}`", w.text)
                } else {
                    q(&w.text)
                }
            })
            .unwrap_or_default()
    }

    fn shown(&self, w: &Word) -> String {
        if is_dash(w) {
            return match &self.cx.io.stdin {
                Stdin::File(f) => f.text.clone(),
                Stdin::Text(_) => "the given text".into(),
                Stdin::Pipe | Stdin::Terminal => "the input".into(),
            };
        }
        self.cx.show(w)
    }

    fn read(&self, w: &Word) -> Target {
        if is_dash(w) {
            self.cx.stdin_target()
        } else {
            self.cx.target(w)
        }
    }

    fn tables(&self) -> Vec<&Word> {
        self.all("input")
    }

    fn source(&self, tables: &[&Word]) -> Option<String> {
        if tables.is_empty() {
            return match &self.cx.io.stdin {
                Stdin::Pipe | Stdin::Terminal => None,
                Stdin::File(f) => Some(f.text.clone()),
                Stdin::Text(_) => Some("the given text".into()),
            };
        }
        Some(list(tables.iter().map(|w| self.shown(w)).collect()))
    }

    fn table_inputs(&self, tables: &[&Word]) -> Vec<Target> {
        if tables.is_empty() {
            return vec![self.cx.stdin_target()];
        }
        tables.iter().map(|w| self.read(w)).collect()
    }

    /// Reject placeholders (`{}` from `find -exec` / `xargs -I`) in non-file slots.
    fn bad_placeholder(&self) -> bool {
        for (slot, w) in &self.pos {
            if !matches!(
                *slot,
                "input" | "input1" | "input2" | "outdir" | "schema" | "regexset"
            ) && has_placeholder(self.cx, w)
            {
                return true;
            }
        }
        false
    }
}

struct D {
    category: Category,
    phrase: String,
    inputs: Vec<Target>,
    outputs: Vec<Target>,
    stdout: bool,
}

impl D {
    fn new(category: Category, phrase: String, inputs: Vec<Target>) -> Self {
        Self {
            category,
            phrase,
            inputs,
            outputs: Vec::new(),
            stdout: true,
        }
    }
}

fn tab(c: &C, phrase: impl FnOnce(Option<String>) -> String) -> D {
    let tables = c.tables();
    D::new(
        Category::Query,
        phrase(c.source(&tables)),
        c.table_inputs(&tables),
    )
}

fn of(prep: &str, source: Option<String>) -> String {
    suffix(prep, source)
}

fn obj(source: Option<String>) -> String {
    source.unwrap_or_else(|| "the input".into())
}

fn selected(c: &C) -> String {
    c.value(&["-s", "--select"])
        .map(|s| format!(" in {}", q(&s.text)))
        .unwrap_or_default()
}

fn join_phrase(c: &C, i1: &Word, i2: &Word) -> String {
    let kind = if c.has(&["--cross"]) {
        "cross-join"
    } else if c.has(&["--full"]) {
        "full-join"
    } else if c.has(&["--left-anti"]) {
        "left-anti-join"
    } else if c.has(&["--left-semi"]) {
        "left-semi-join"
    } else if c.has(&["--left"]) {
        "left-join"
    } else if c.has(&["--right-anti"]) {
        "right-anti-join"
    } else if c.has(&["--right-semi"]) {
        "right-semi-join"
    } else if c.has(&["--right"]) {
        "right-join"
    } else {
        "join"
    };
    let (c1, c2) = (c.q("columns1"), c.q("columns2"));
    let on = if c1 == c2 {
        format!(" on {c1}")
    } else {
        format!(" on {c1} = {c2}")
    };
    format!("{kind} {} and {}{on}", c.shown(i1), c.shown(i2))
}

fn finish(c: &C, d: D) -> Operation {
    let mut phrase = d.phrase;
    let mut category = d.category;
    let mut outputs = d.outputs;
    match c.value(&["-o", "--output"]).filter(|o| !is_dash(o)) {
        Some(o) => {
            let target = c.cx.target(&o);
            if !outputs.contains(&target) {
                phrase.push_str(&format!(", save to {}", c.cx.show(&o)));
                outputs.push(target);
            }
            if matches!(
                category,
                Category::Query | Category::Print | Category::Compare
            ) {
                category = Category::Write;
            }
        }
        None if d.stdout => outputs.push(Target::Stdout),
        None => {}
    }
    let short = format!("CSV {}", c.sub);
    let details = Details::Query {
        language: c.tool.into(),
        expression: c
            .args
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    };
    op(category, &phrase, &short)
        .inputs(d.inputs)
        .outputs(outputs)
        .details(details)
}

// ------------------------------------------------------------------ xsv

fn xsv_spec(sub: &str) -> Option<Spec> {
    use Common::*;
    Some(match sub {
        "cat" => s("", "-p --pad", All, &["(rows|columns) [<input>...]"]),
        "count" => s("", "", NoOutput, INPUT),
        "fixlengths" => s("-l --length", "", NoHeaders, INPUT),
        "flatten" => s("-c --condense -s --separator", "", NoOutput, INPUT),
        "fmt" => s(
            "-t --out-delimiter --quote --escape",
            "--crlf --ascii --quote-always",
            NoHeaders,
            INPUT,
        ),
        "frequency" => s(
            "-s --select -l --limit -j --jobs",
            "-a --asc --no-nulls",
            All,
            INPUT,
        ),
        "headers" => s("", "-j --just-names --intersect", DelimOnly, INPUTS),
        "index" => s("", "", NoHeaders, &["<input>"]),
        "input" => s("--quote --escape", "--no-quoting", NoHeaders, INPUT),
        "join" => s(
            "",
            "--no-case --left --right --full --cross --nulls",
            All,
            &["<columns1> <input1> <columns2> <input2>"],
        ),
        "partition" => s(
            "--filename -p --prefix-length",
            "--drop",
            NoOutput,
            &["<column> <outdir> [<input>]"],
        ),
        "reverse" => s("", "", All, INPUT),
        "sample" => s("--seed", "", All, &["<sample-size> [<input>]"]),
        "search" => s(
            "-s --select",
            "-i --ignore-case -v --invert-match",
            All,
            &["<regex> [<input>]"],
        ),
        "select" => s("", "", All, &["<selection> [<input>]"]),
        "slice" => s("-s --start -e --end -l --len -i --index", "", All, INPUT),
        "sort" => s("-s --select", "-N --numeric -R --reverse", All, INPUT),
        "split" => s(
            "-s --size -j --jobs --filename",
            "",
            NoOutput,
            &["<outdir> [<input>]"],
        ),
        "stats" => s(
            "-s --select -j --jobs",
            "--everything --mode --cardinality --median --nulls",
            All,
            INPUT,
        ),
        "table" => s("-w --width -p --pad -c --condense", "", NoHeaders, INPUT),
        _ => return None,
    })
}

pub(super) fn xsv(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let Some(first) = cx.args.first() else {
        return Some(help_op("xsv"));
    };
    if first.dynamic || may_split(first) || has_placeholder(cx, first) {
        return None;
    }
    match first.text.as_str() {
        "-h" | "--help" => return Some(help_op("xsv")),
        "--version" => return Some(version_op("xsv")),
        "--list" if cx.args.len() == 1 => {
            return Some(printed("list the available `xsv` commands".into(), "list"));
        }
        "help" => {
            return match cx.args.get(1) {
                None => Some(help_op("xsv")),
                Some(sub)
                    if cx.args.len() == 2 && !sub.dynamic && xsv_spec(&sub.text).is_some() =>
                {
                    Some(help_op(&format!("xsv {}", sub.text)))
                }
                _ => None,
            };
        }
        _ => {}
    }
    let sub = first.text.as_str();
    let spec = xsv_spec(sub)?;
    let rest = &cx.args[1..];
    let (flags, operands, split_values) = parse_docopt(rest, &spec)?;
    if flags.iter().any(|(f, _)| f == "-h" || f == "--help") {
        return Some(help_op(&format!("xsv {sub}")));
    }
    let pos = assign(spec.usage, &operands, &flags, &split_values, cx.cmd.span)?;
    let c = C {
        cx,
        tool: "xsv",
        sub,
        flags,
        pos,
        args: rest,
    };
    if c.bad_placeholder() {
        return None;
    }
    let d = describe_common(&c, sub)?;
    Some(finish(&c, d))
}

/// Shared descriptions for subcommands common to `xsv` and `qsv`.
fn describe_common(c: &C, sub: &str) -> Option<D> {
    Some(match sub {
        "cat" => {
            let how = match c.literal()? {
                "rows" => "by row",
                "rowskey" => "by row (matching headers)",
                _ => "by column",
            };
            tab(c, |s| format!("concatenate {} {how}", obj(s)))
        }
        "count" => tab(c, |s| format!("count rows{}", of("in", s))),
        "fixlengths" => tab(c, |s| format!("normalize row lengths{}", of("in", s))),
        "flatten" => tab(c, |s| {
            format!("show each row{} field by field", of("of", s))
        }),
        "fmt" => tab(c, |s| {
            let delim = c
                .value(&["-t", "--out-delimiter"])
                .map(|d| format!(" with delimiter {}", q(&d.text)))
                .unwrap_or_default();
            format!("format CSV{}{delim}", of("from", s))
        }),
        "frequency" => tab(c, |s| format!("count values{}{}", selected(c), of("in", s))),
        "headers" => tab(c, |s| format!("show the column names{}", of("in", s))),
        "index" => {
            let input = c.one("input")?;
            if is_dash(input) {
                return None;
            }
            let mut d = D::new(
                Category::Write,
                format!("create a CSV index for {}", c.shown(input)),
                vec![c.read(input)],
            );
            d.stdout = false;
            if c.value(&["-o", "--output"]).is_none() && !input.dynamic && !may_split(input) {
                let idx = Word {
                    text: format!("{}.idx", input.text),
                    dynamic: false,
                    glob: false,
                    braces: false,
                    quoted: false,
                    span: input.span,
                };
                d.outputs.push(c.cx.target(&idx));
            }
            d
        }
        "input" => tab(c, |s| format!("normalize CSV quoting{}", of("in", s))),
        "join" => {
            let (i1, i2) = (c.one("input1")?, c.one("input2")?);
            let mut d = D::new(
                Category::Query,
                join_phrase(c, i1, i2),
                vec![c.read(i1), c.read(i2)],
            );
            if let Some(ko) = c.value(&["--keys-output"]).filter(|o| !is_dash(o)) {
                d.outputs.push(c.cx.target(&ko));
                d.category = Category::Write;
            }
            d
        }
        "partition" => {
            let outdir = c.one("outdir")?;
            let tables = c.tables();
            let mut d = D::new(
                Category::Write,
                format!(
                    "partition {} by {} into {}",
                    obj(c.source(&tables)),
                    c.q("column"),
                    c.cx.show(outdir)
                ),
                c.table_inputs(&tables),
            );
            d.outputs.push(c.cx.target(outdir));
            d.stdout = false;
            d
        }
        "reverse" => tab(c, |s| format!("reverse the rows{}", of("of", s))),
        "sample" => {
            let size = c.one("sample-size")?;
            let tables = c.tables();
            if c.tool == "qsv"
                && let Some(inp) = tables.first().copied()
                && is_http_url(&inp.text)
            {
                return Some(D::new(
                    Category::Fetch,
                    format!("fetch and sample {} rows from {}", size.text, inp.text),
                    vec![Target::Url {
                        url: inp.text.clone(),
                    }],
                ));
            }
            let mut d = tab(c, |s| format!("sample {} rows{}", size.text, of("of", s)));
            if let Some(sk_in) = c.value(&["--sketch-in"]) {
                if sk_in.dynamic || sk_in.text.contains(',') {
                    return None;
                }
                d.inputs.push(c.cx.target(&sk_in));
            }
            if let Some(sk_out) = c.value(&["--sketch-out"]).filter(|o| !is_dash(o)) {
                d.outputs.push(c.cx.target(&sk_out));
                d.category = Category::Write;
            }
            d
        }
        "search" => {
            let pat = c.q("regex");
            let verb = if c.has(&["-v", "--invert-match"]) {
                "keep rows not matching"
            } else {
                "search for"
            };
            tab(c, |s| format!("{verb} {pat}{}{}", selected(c), of("in", s)))
        }
        "select" => {
            let cols = c.q("selection");
            tab(c, |s| format!("select columns {cols}{}", of("from", s)))
        }
        "slice" => tab(c, |s| format!("take a slice of rows{}", of("of", s))),
        "sort" => {
            let by = c
                .value(&["-s", "--select"])
                .map(|s| format!(" by {}", q(&s.text)))
                .unwrap_or_default();
            tab(c, |s| format!("sort rows{}{by}", of("of", s)))
        }
        "split" => {
            let outdir = c.one("outdir")?;
            let tables = c.tables();
            let mut d = D::new(
                Category::Write,
                format!(
                    "split {} into chunks in {}",
                    obj(c.source(&tables)),
                    c.cx.show(outdir)
                ),
                c.table_inputs(&tables),
            );
            d.outputs.push(c.cx.target(outdir));
            d.stdout = false;
            d
        }
        "stats" => tab(c, |s| {
            format!("compute column statistics{}{}", selected(c), of("of", s))
        }),
        "table" => tab(c, |s| match s {
            Some(f) => format!("show {f} as an aligned table"),
            None => "show the table aligned".into(),
        }),
        _ => return None,
    })
}

// ------------------------------------------------------------------ qsv

/// Environment variables that alter `qsv` side effects (`QSV_AUTOINDEX_SIZE` writes `.idx` files).
const QSV_ENV: &[&str] = &["QSV_AUTOINDEX_SIZE"];

fn qsv_spec(sub: &str) -> Option<Spec> {
    use Common::*;
    Some(match sub {
        "behead" => s("", "-f --flexible", OutputOnly, INPUT),
        "cat" => s(
            "-g --group -N --group-name",
            "-p --pad --flexible",
            All,
            &["(rows|rowskey|columns) [<input>...]"],
        ),
        "clean" => s(
            "",
            "--stale -r --recursive -n --dry-run -f --force --index --stats --frequency \
             --schema --validate --moarstats --all -q --quiet",
            HelpOnly,
            INPUT,
        ),
        "count" => s(
            "",
            "-H --human-readable --width --width-no-delims --json --no-polars -f --flexible",
            NoOutput,
            INPUT,
        ),
        "datefmt" => s(
            "--formatstr -c --new-column -r --rename --input-tz --output-tz --default-tz \
             -R --ts-resolution -j --jobs -b --batch",
            "--prefer-dmy --keep-zero-time --utc --zulu -p --progressbar",
            All,
            &["<column> [<input>]"],
        ),
        "dedup" => s(
            "-s --select -D --dupes-output -j --jobs",
            "-N --numeric -i --ignore-case --sorted -H --human-readable -q --quiet --memcheck",
            All,
            INPUT,
        ),
        "diff" => s(
            "--delimiter-left --delimiter-right --delimiter-output -k --key --sort-columns \
             -j --jobs",
            "--no-headers-left --no-headers-right --no-headers-output --drop-equal-fields \
             --drop-equal-columns",
            NoHeaders,
            &["<input1> <input2>", "<input1>", ""],
        ),
        "edit" => s(
            "-o --output",
            "-i --in-place -n --no-headers",
            HelpOnly,
            &["<input> <column> <row> <value>"],
        ),
        "enum" => s(
            "-c --new-column --start --increment --constant --copy --hash",
            "--uuid4 --uuid7",
            All,
            INPUT,
        ),
        "excel" => s(
            "-s --sheet --header-row --metadata --table --range --cell --error-format \
             --date-format -j --jobs",
            "--flexible --trim --fill-merged --keep-zero-time -q --quiet",
            NoHeaders,
            INPUT,
        ),
        "exclude" => s(
            "",
            "-i --ignore-case -v --invert --memcheck",
            All,
            &["<columns1> <input1> <columns2> <input2>"],
        ),
        "explode" => s("-r --rename", "", All, &["<column> <separator> [<input>]"]),
        "fill" => s(
            "-g --groupby -v --default",
            "-f --first -b --backfill",
            All,
            &["<selection> [<input>]"],
        ),
        "fixlengths" => s(
            "-l --length -i --insert --quote --escape",
            "-r --remove-empty -q --quiet",
            NoHeaders,
            INPUT,
        ),
        "flatten" => s(
            "-c --condense -f --field-separator -s --separator",
            "",
            NoOutput,
            INPUT,
        ),
        "fmt" => s(
            "-t --out-delimiter --quote --escape",
            "--crlf --ascii --quote-always --quote-never --no-final-newline",
            NoHeaders,
            INPUT,
        ),
        // Deliberately omitted: `--stats-filter` (runs a Luau expression) and
        // `--frequency-jsonl` (writes a sidecar cache file).
        "frequency" => s(
            "-s --select -l --limit --sketch-method --sketch-map-size -u --unq-limit \
             --lmt-threshold --pct-dec-places --other-text --null-text --no-float -j --jobs \
             --high-card-threshold --high-card-pct --weight",
            "--other-sorted --no-other --null-sorted -a --asc --no-trim --no-nulls --pct-nulls \
             -i --ignore-case --vis-whitespace --force --json --pretty-json --toon --no-stats \
             --flexible --memcheck",
            All,
            INPUT,
        ),
        "headers" => s(
            "",
            "-j --just-names -J --just-count --union --trim",
            DelimOnly,
            INPUTS,
        ),
        "implode" => s(
            "-k --keys -v --value -r --rename",
            "--sorted --skip-empty",
            All,
            &["-k|--keys -v|--value <separator> [<input>]"],
        ),
        "index" => s("", "", OutputOnly, &["<input>"]),
        "input" => s(
            "--quote --escape --quote-style --skip-lines --skip-lastlines --comment \
             --encoding-errors",
            "--no-quoting --auto-skip --trim-headers --trim-fields",
            NoHeaders,
            INPUT,
        ),
        "join" => s(
            "--keys-output",
            "--left --left-anti --left-semi --right --right-anti --right-semi --full --cross \
             --nulls",
            All,
            &["<columns1> <input1> <columns2> <input2>"],
        ),
        "json" => s("--jaq -s --select", "", OutputOnly, INPUT),
        "jsonl" => s("-j --jobs -b --batch", "--ignore-errors", NoHeaders, INPUT),
        "lens" => s(
            "--columns --filter --find -f --freeze-columns -W --wrap-mode -P --prompt \
             --echo-column",
            "-t --tab-separated --no-headers -i --ignore-case -m --monochrome -A --auto-reload \
             -S --streaming-stdin --debug",
            DelimOnly,
            INPUT,
        ),
        "partition" => s(
            "--filename -p --prefix-length --limit",
            "--drop",
            NoOutput,
            &["<column> <outdir> [<input>]"],
        ),
        "rename" => s("", "--pairwise", All, &["<headers> [<input>]"]),
        "replace" => s(
            "-s --select --size-limit --dfa-size-limit -j --jobs",
            "-i --ignore-case --literal --exact -u --unicode --not-one -p --progressbar -q --quiet",
            All,
            &["<pattern> <replacement> [<input>]"],
        ),
        "reverse" => s("", "--memcheck", All, INPUT),
        "safenames" => s(
            "--mode --reserved --prefix",
            "--collapse --unicode",
            NoHeaders,
            INPUT,
        ),
        "sample" => s(
            "--seed --rng --systematic --stratified --weighted --varopt --cluster --timeseries \
             --ts-interval --ts-start --ts-adaptive --ts-aggregate --ts-input-tz --sketch-out \
             --sketch-in --user-agent --timeout --max-size",
            "--bernoulli --mergeable-reservoir --ts-prefer-dmy --force",
            All,
            &["<sample-size> [<input>]"],
        ),
        "schema" => s(
            "--enum-threshold --pattern-columns --dates-whitelist -j --jobs",
            "-i --ignore-case --strict-dates --strict-formats --prefer-dmy --force --stdout \
             --polars --memcheck",
            All,
            INPUT,
        ),
        "search" => s(
            "-s --select -f --flag --preview-match --size-limit --dfa-size-limit -j --jobs",
            "-i --ignore-case --literal --exact -v --invert-match -u --unicode -Q --quick \
             -c --count --json --not-one -p --progressbar -q --quiet",
            All,
            &["<regex> [<input>]"],
        ),
        "searchset" => s(
            "-s --select -f --flag --unmatched-output --size-limit --dfa-size-limit --jobs",
            "-i --ignore-case --literal --exact -v --invert-match -u --unicode \
             --flag-matches-only -Q --quick -c --count -j --json --not-one -p --progressbar \
             -q --quiet",
            All,
            &["<regexset> [<input>]"],
        ),
        "select" => s(
            "--seed",
            "-R --random -S --sort",
            All,
            &["<selection> [<input>]"],
        ),
        "slice" => s(
            "-s --start -e --end -l --len -i --index",
            "--json --invert",
            All,
            INPUT,
        ),
        "sniff" => s(
            "--sample -d --delimiter --quote --save-urlsample --timeout --user-agent",
            "--prefer-dmy --json --pretty-json --stats-types --no-infer --just-mime -Q --quick \
             --harvest-mode -p --progressbar",
            HelpOnly,
            INPUT,
        ),
        "sort" => s(
            "-s --select --seed --rng -j --jobs",
            "-N --numeric --natural -R --reverse -i --ignore-case -u --unique --random --faster \
             --memcheck",
            All,
            INPUT,
        ),
        "sortcheck" => s(
            "-s --select",
            "-N --numeric --natural -i --ignore-case --all --json --pretty-json -p --progressbar",
            NoOutput,
            INPUT,
        ),
        // Deliberately omitted: `--filter`, `--filter-cleanup`, `--filter-ignore-errors`
        // (runs an external shell command on each split chunk).
        "split" => s(
            "-s --size -c --chunks -k --kb-size -j --jobs --filename --pad",
            "-q --quiet",
            NoOutput,
            &["-s|--size|-c|--chunks|-k|--kb-size <outdir> [<input>]"],
        ),
        // Deliberately omitted: `--stats-jsonl` and `-c`/`--cache-threshold` (explicit
        // sidecar cache file creation).
        "stats" => s(
            "-s --select --boolean-patterns --percentile-list --quantile-method \
             --cardinality-method --mode-cardinality-cap --round --weight --dates-whitelist \
             -j --jobs --quote --escape",
            "-E --everything --typesonly --infer-boolean --mode --cardinality \
             --zero-padded-numeric --median --mad --quartiles --percentiles --nulls \
             --infer-dates --prefer-dmy --force --jsonl --pretty-json --vis-whitespace \
             --flexible --no-quoting --memcheck",
            All,
            INPUT,
        ),
        "table" => s(
            "-w --width -p --pad -a --align -c --condense",
            "--memcheck",
            NoHeaders,
            INPUT,
        ),
        "tojsonl" => s(
            "-j --jobs -b --batch",
            "--trim --no-boolean --memcheck -q --quiet",
            NoHeaders,
            INPUT,
        ),
        "transpose" => s(
            "-s --select --long",
            "-m --multipass --memcheck",
            NoHeaders,
            INPUT,
        ),
        // Deliberately omitted: `--valid`, `--invalid`, `--split-ragged` (suffix-named output
        // files), `--ckan-api`, `--ckan-token`, `--cache-dir` (network/cache).
        "validate" => s(
            "--valid-output --sarif --sarif-max-results -j --jobs -b --batch --backtrack-limit \
             --size-limit --dfa-size-limit --timeout --email-min-subdomains --quote --escape",
            "--trim --no-format-validation --fail-fast --mask-values --json --pretty-json \
             --fancy-regex --offline --email-required-tld --email-display-text \
             --email-domain-literal --no-quoting -p --progressbar -q --quiet",
            NoOutput,
            &["schema [<schema>]", "<input> <schema>", "[<input>]"],
        ),
        _ => return None,
    })
}

pub(super) fn qsv(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin || env_set(cx, QSV_ENV) {
        return None;
    }
    let Some(first) = cx.args.first() else {
        return Some(help_op("qsv"));
    };
    if first.dynamic || may_split(first) || has_placeholder(cx, first) {
        return None;
    }
    match first.text.as_str() {
        "-h" | "--help" => return Some(help_op("qsv")),
        "-v" | "--version" => return Some(version_op("qsv")),
        "--list" if cx.args.len() == 1 => {
            return Some(printed("list the available `qsv` commands".into(), "list"));
        }
        "--envlist" if cx.args.len() == 1 => {
            return Some(printed(
                "list `qsv` environment variables".into(),
                "envlist",
            ));
        }
        "--capabilities" if cx.args.len() == 1 => {
            return Some(printed(
                "print `qsv` capabilities as JSON".into(),
                "capabilities",
            ));
        }
        "help" => {
            return match cx.args.get(1) {
                None => Some(help_op("qsv")),
                Some(sub)
                    if cx.args.len() == 2 && !sub.dynamic && qsv_spec(&sub.text).is_some() =>
                {
                    Some(help_op(&format!("qsv {}", sub.text)))
                }
                _ => None,
            };
        }
        _ => {}
    }
    let sub = first.text.as_str();
    let spec = qsv_spec(sub)?;
    let rest = &cx.args[1..];
    let (flags, operands, split_values) = parse_docopt(rest, &spec)?;
    if flags.iter().any(|(f, _)| f == "-h" || f == "--help") {
        return Some(help_op(&format!("qsv {sub}")));
    }
    let pos = assign(spec.usage, &operands, &flags, &split_values, cx.cmd.span)?;
    let c = C {
        cx,
        tool: "qsv",
        sub,
        flags,
        pos,
        args: rest,
    };
    if c.bad_placeholder() {
        return None;
    }
    let d = describe_qsv(&c, sub)?;
    Some(finish(&c, d))
}

fn describe_qsv(c: &C, sub: &str) -> Option<D> {
    if let Some(d) = describe_common(c, sub) {
        return Some(d);
    }
    Some(match sub {
        "behead" => tab(c, |s| format!("drop the header row{}", of("from", s))),
        "clean" => {
            let dry = c.has(&["-n", "--dry-run"]);
            let cat = if dry {
                Category::Other
            } else {
                Category::Delete
            };
            let what = c
                .one("input")
                .map(|w| format!(" for {}", c.cx.show(w)))
                .unwrap_or_default();
            let prefix = if dry {
                "preview removing `qsv` cache files"
            } else {
                "remove `qsv` cache files"
            };
            let inputs = c
                .one("input")
                .map(|w| vec![c.cx.target(w)])
                .unwrap_or_default();
            let mut d = D::new(cat, format!("{prefix}{what}"), inputs);
            d.stdout = dry;
            d
        }
        "datefmt" => {
            let col = c.q("column");
            tab(c, |s| format!("format dates in {col}{}", of("of", s)))
        }
        "dedup" => {
            let mut d = tab(c, |s| {
                format!("remove duplicate rows{}{}", selected(c), of("from", s))
            });
            if let Some(dupes) = c.value(&["-D", "--dupes-output"]).filter(|o| !is_dash(o)) {
                d.outputs.push(c.cx.target(&dupes));
                d.category = Category::Write;
            }
            d
        }
        "diff" => {
            let (i1, i2) = (c.one("input1"), c.one("input2"));
            let (phrase, inputs) = match (i1, i2) {
                (Some(a), Some(b)) => (
                    format!("compare CSV {} and {}", c.shown(a), c.shown(b)),
                    vec![c.read(a), c.read(b)],
                ),
                (Some(a), None) => (
                    format!("compare CSV {} with the input", c.shown(a)),
                    vec![c.read(a), c.cx.stdin_target()],
                ),
                _ => return None,
            };
            D::new(Category::Compare, phrase, inputs)
        }
        "edit" => {
            let input = c.one("input")?;
            let col = c.q("column");
            let row = c.q("row");
            let val = c.q("value");
            let in_place = c.has(&["-i", "--in-place"]);
            if in_place && (is_dash(input) || c.value(&["-o", "--output"]).is_some()) {
                return None;
            }
            let where_ = if in_place {
                format!("{} in place", c.shown(input))
            } else {
                c.shown(input)
            };
            let mut d = D::new(
                if in_place {
                    Category::Edit
                } else {
                    Category::Query
                },
                format!("set cell ({row}, {col}) to {val} in {where_}"),
                vec![c.read(input)],
            );
            if in_place {
                d.outputs.push(c.cx.target(input));
                d.stdout = false;
            }
            d
        }
        "enum" => tab(c, |s| format!("add a row-number column{}", of("to", s))),
        "excel" => {
            let sheet = c
                .value(&["-s", "--sheet"])
                .map(|s| format!(" (sheet {})", q(&s.text)))
                .unwrap_or_default();
            tab(c, |s| {
                format!("export spreadsheet{} to CSV{sheet}", of("from", s))
            })
        }
        "exclude" => {
            let (i1, i2) = (c.one("input1")?, c.one("input2")?);
            let verb = if c.has(&["-v", "--invert"]) {
                "keep rows of"
            } else {
                "exclude rows of"
            };
            let prep = if c.has(&["-v", "--invert"]) {
                "matching"
            } else {
                "present in"
            };
            D::new(
                Category::Query,
                format!("{verb} {} {prep} {}", c.shown(i1), c.shown(i2)),
                vec![c.read(i1), c.read(i2)],
            )
        }
        "explode" => {
            let col = c.q("column");
            let sep = c.q("separator");
            tab(c, |s| {
                format!("split {col} on {sep} into rows{}", of("in", s))
            })
        }
        "fill" => {
            let cols = c.q("selection");
            tab(c, |s| format!("fill empty values in {cols}{}", of("of", s)))
        }
        "implode" => {
            let col = c
                .value(&["-v", "--value"])
                .map(|w| q(&w.text))
                .unwrap_or_default();
            let sep = c.q("separator");
            tab(c, |s| {
                format!("group rows and join {col} with {sep}{}", of("in", s))
            })
        }
        "json" => {
            let filter = c
                .value(&["--jaq"])
                .map(|f| format!(" (jaq {})", q(&f.text)))
                .unwrap_or_default();
            tab(c, |s| format!("convert JSON{} to CSV{filter}", of("in", s)))
        }
        "jsonl" => tab(c, |s| format!("convert JSONL{} to CSV", of("in", s))),
        "lens" => {
            let mut inputs = c.table_inputs(&c.tables());
            if let Some(prompt) = c.value(&["-P", "--prompt"]) {
                if prompt.dynamic {
                    return None;
                }
                if let Some(path) = prompt.text.strip_prefix("file:") {
                    inputs.push(c.cx.target(&part(&prompt, path)));
                }
            }
            let phrase = match c.source(&c.tables()) {
                Some(s) => format!("view {s} interactively"),
                None => "view CSV interactively".into(),
            };
            D::new(Category::Read, phrase, inputs)
        }
        "rename" => {
            let headers = c.q("headers");
            tab(c, |s| format!("rename columns{} to {headers}", of("of", s)))
        }
        "replace" => {
            let pat = c.q("pattern");
            let rep = c.q("replacement");
            tab(c, |s| {
                format!("replace {pat} with {rep}{}{}", selected(c), of("in", s))
            })
        }
        "safenames" => tab(c, |s| format!("normalize column names{}", of("of", s))),
        "schema" => {
            let to_stdout = c.has(&["--stdout"]);
            let polars = c.has(&["--polars"]);
            let explicit_out = c.value(&["-o", "--output"]);
            if to_stdout && (polars || explicit_out.is_some()) {
                return None;
            }
            let tables = c.tables();
            let input = tables.first().copied();
            let mut d = D::new(
                if to_stdout {
                    Category::Query
                } else {
                    Category::Write
                },
                format!("infer a JSON Schema{}", of("from", c.source(&tables))),
                c.table_inputs(&tables),
            );
            d.stdout = to_stdout;
            if !to_stdout && explicit_out.is_none() {
                let ext = if polars {
                    ".pschema.json"
                } else {
                    ".schema.json"
                };
                match input {
                    Some(w) if !w.dynamic && !may_split(w) && !is_dash(w) => {
                        let out = Word {
                            text: format!("{}{ext}", w.text),
                            dynamic: false,
                            glob: false,
                            braces: false,
                            quoted: false,
                            span: w.span,
                        };
                        d.phrase.push_str(&format!(", save to {}", out.text));
                        d.outputs.push(c.cx.target(&out));
                    }
                    None | Some(_) if input.is_none_or(is_dash) => {
                        let out = Word {
                            text: format!("stdin.csv{ext}"),
                            dynamic: false,
                            glob: false,
                            braces: false,
                            quoted: false,
                            span: c.cx.cmd.span,
                        };
                        d.phrase.push_str(&format!(", save to {}", out.text));
                        d.outputs.push(c.cx.target(&out));
                    }
                    _ => {}
                }
            }
            d
        }
        "searchset" => {
            let regexset = c.one("regexset")?;
            let tables = c.tables();
            let mut inputs = vec![c.read(regexset)];
            inputs.extend(c.table_inputs(&tables));
            let mut d = D::new(
                Category::Query,
                format!(
                    "search{} using patterns from {}",
                    of("in", c.source(&tables)),
                    c.shown(regexset)
                ),
                inputs,
            );
            if let Some(u) = c.value(&["--unmatched-output"]).filter(|o| !is_dash(o)) {
                d.outputs.push(c.cx.target(&u));
                d.category = Category::Write;
            }
            d
        }
        "sniff" => {
            let tables = c.tables();
            let (mut d, is_url) = match tables.first().copied() {
                Some(w) if is_http_url(&w.text) => (
                    D::new(
                        Category::Fetch,
                        format!("fetch and inspect CSV metadata from {}", w.text),
                        vec![Target::Url {
                            url: w.text.clone(),
                        }],
                    ),
                    true,
                ),
                _ => (
                    tab(c, |s| format!("inspect CSV metadata{}", of("of", s))),
                    false,
                ),
            };
            if let Some(save) = c.value(&["--save-urlsample"]).filter(|o| !is_dash(o)) {
                d.phrase
                    .push_str(&format!(", save sample to {}", c.cx.show(&save)));
                d.outputs.push(c.cx.target(&save));
                if !is_url {
                    d.category = Category::Write;
                }
            }
            d
        }
        "sortcheck" => tab(c, |s| format!("check whether {} is sorted", obj(s))),
        "tojsonl" => tab(c, |s| format!("convert CSV{} to JSONL", of("in", s))),
        "transpose" => tab(c, |s| format!("transpose rows and columns{}", of("of", s))),
        "validate" => {
            if c.literal() == Some("schema") {
                let schema = c.one("schema");
                let (phrase, inputs) = match schema {
                    Some(w) => (
                        format!("validate JSON Schema {}", c.shown(w)),
                        vec![c.read(w)],
                    ),
                    None => (
                        "validate JSON Schema from the input".into(),
                        vec![c.cx.stdin_target()],
                    ),
                };
                return Some(D::new(Category::Query, phrase, inputs));
            }
            let input = c.one("input");
            let schema = c.one("schema");
            if input.is_some_and(|w| w.text.ends_with(".infile-list")) {
                return None;
            }
            let mut inputs = match input {
                Some(w) => vec![c.read(w)],
                None => vec![c.cx.stdin_target()],
            };
            let mut outputs = Vec::new();
            let mut category = Category::Query;
            let phrase = match (input, schema) {
                (Some(i), Some(sc)) => {
                    inputs.push(c.read(sc));
                    if !is_dash(i) {
                        category = Category::Write;
                        if c.value(&["--valid-output"]).is_none() {
                            outputs.push(
                                c.cx.target(&crate::ops::sub_word(i, &format!("{}.valid", i.text))),
                            );
                        }
                        outputs.push(
                            c.cx.target(&crate::ops::sub_word(i, &format!("{}.invalid", i.text))),
                        );
                        outputs.push(c.cx.target(&crate::ops::sub_word(
                            i,
                            &format!("{}.validation-errors.tsv", i.text),
                        )));
                        format!(
                            "validate {} against {}, writing {}.valid, {}.invalid and {}.validation-errors.tsv if rows fail",
                            c.shown(i),
                            c.shown(sc),
                            i.text,
                            i.text,
                            i.text,
                        )
                    } else {
                        format!("validate {} against {}", c.shown(i), c.shown(sc))
                    }
                }
                (Some(i), None) => format!("validate CSV {}", c.shown(i)),
                (None, None) => "validate CSV from the input".into(),
                (None, Some(_)) => return None,
            };
            let mut d = D::new(category, phrase, inputs);
            d.outputs.extend(outputs);
            for flag in ["--valid-output", "--sarif"] {
                if let Some(out) = c.value(&[flag]).filter(|o| !is_dash(o)) {
                    d.outputs.push(c.cx.target(&out));
                    d.category = Category::Write;
                }
            }
            d
        }
        _ => return None,
    })
}
