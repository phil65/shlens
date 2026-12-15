//! Text and data: `sd` (like sed; edits the files it is given in place), `choose` (like
//! cut), `jaq` (like jq), `hexyl` (like xxd), `delta` and `difft` (diffs).
//!
//! The tables follow `--help` of sd 1.0.0, choose 1.3.7, jaq 3.2.0, hexyl 0.17.0, git-delta
//! 0.23.0 and difftastic 0.72.0, with the hidden options the probe of each binary found
//! (see the module docs of [`super`]).

use super::super::may_split;
use super::super::{Cx, OpExt, Stdin, dash_files, list, op, q};
use super::{Parsed, clap, has_placeholder, lookup};
use crate::ir::{Category, Details, Operation, Target, Word};

// ------------------------------------------------------------------ sd

/// `-s` is the hidden old name of `-F`.
const SD: &str = "-p|--preview -F|-s|--fixed-strings -n|--max-replacements= -f|--flags= \
    -h|--help -V|--version";

pub(super) fn sd(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, SD)?;
    if let Some(o) = a.special("sd") {
        return Some(o);
    }
    let [find, replace, files @ ..] = a.operands.as_slice() else {
        return None;
    };
    // The two words decide where the files start.
    if may_split(find)
        || may_split(replace)
        || has_placeholder(cx, find)
        || has_placeholder(cx, replace)
    {
        return None;
    }
    let mut notes = Vec::new();
    if a.has(&["--fixed-strings"]) {
        notes.push("plain text".to_string());
    }
    if let Some(f) = a.value("--flags") {
        if f.dynamic || !f.text.chars().all(|c| "cimesw".contains(c)) {
            return None;
        }
        if f.text.contains('i') && !f.text.contains('c') {
            notes.push("ignoring case".into());
        }
        if f.text.contains('w') {
            notes.push("whole words".into());
        }
    }
    let limit = a
        .value("--max-replacements")
        .filter(|n| n.dynamic || n.text != "0");
    if let Some(n) = limit {
        notes.push(format!("at most {} per file", n.text));
    }
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let details = Details::Replace {
        pattern: find.text.clone(),
        replacement: replace.text.clone(),
        global: limit.is_none(),
    };
    let body = if replace.text.is_empty() && !replace.dynamic {
        format!("delete {}", q(&find.text))
    } else {
        format!("replace {} with {}", q(&find.text), q(&replace.text))
    };
    let short = format!("replace {}", q(&find.text));
    // sd opens `-` as a file of that name: no file is the standard input.
    let Some(where_) = cx.files_phrase(files) else {
        return Some(
            op(Category::Transform, &format!("{body}{notes}"), &short)
                .inputs(vec![cx.stdin_target()])
                .outputs(vec![Target::Stdout])
                .details(details),
        );
    };
    let inputs = if files.is_empty() {
        vec![Target::Stdin]
    } else {
        cx.targets(files)
    };
    if a.has(&["--preview"]) {
        let shown = if replace.text.is_empty() && !replace.dynamic {
            format!("show {where_} without {}", q(&find.text))
        } else {
            format!(
                "show {where_} with {} replaced by {}",
                q(&find.text),
                q(&replace.text)
            )
        };
        return Some(
            op(Category::Transform, &format!("{shown}{notes}"), &short)
                .inputs(inputs)
                .outputs(vec![Target::Stdout])
                .details(details),
        );
    }
    let outputs = inputs.clone();
    Some(
        op(
            Category::Edit,
            &format!("{body} in {where_}{notes}"),
            &short,
        )
        .inputs(inputs)
        .outputs(outputs)
        .details(details),
    )
}

// ------------------------------------------------------------------ choose

/// The options of choose 1.3.7 (structopt): a word that is none of them is a choice, also
/// one that starts with `-` (`-1` is the last field); a value is never attached to a short
/// option (`-f,` is a choice), only to a long one (`--field-separator=,`).
const CHOOSE: &str = "-c|--character-wise -d|--debug -x|--exclusive -n|--non-greedy \
    --one-indexed -f|--field-separator= -i|--input= -o|--output-field-separator= -h|--help \
    -V|--version";

pub(super) fn choose(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let mut flags: Vec<(&'static str, Option<Word>)> = Vec::new();
    let mut choices: Vec<&Word> = Vec::new();
    let mut i = 0;
    let mut only_choices = false;
    while let Some(w) = cx.args.get(i) {
        i += 1;
        let t = w.text.as_str();
        // A word only known at runtime may be an option or a choice.
        if w.dynamic || may_split(w) || has_placeholder(cx, w) {
            return None;
        }
        if only_choices || !t.starts_with('-') || t == "-" {
            choices.push(w);
            continue;
        }
        if t == "--" {
            only_choices = true;
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            match lookup(CHOOSE, &format!("--{name}")) {
                Some(o) if o.takes == super::Takes::Nothing && attached.is_none() => {
                    flags.push((o.canonical, None));
                }
                Some(o) if o.takes == super::Takes::Value => {
                    let v = match attached {
                        Some(v) => super::super::sub_word(w, v),
                        None => {
                            let v = cx.args.get(i)?;
                            i += 1;
                            if v.dynamic || may_split(v) {
                                return None;
                            }
                            v.clone()
                        }
                    };
                    flags.push((o.canonical, Some(v)));
                }
                _ => choices.push(w),
            }
            continue;
        }
        // A cluster of options (each value option takes a following word), else a choice.
        let cluster: Option<Vec<super::Opt>> = t[1..]
            .chars()
            .map(|c| lookup(CHOOSE, &format!("-{c}")))
            .collect();
        let Some(cluster) = cluster else {
            choices.push(w);
            continue;
        };
        let values = cluster
            .iter()
            .filter(|o| o.takes == super::Takes::Value)
            .count();
        if values > 1 || cluster.last()?.takes == super::Takes::Nothing && values == 1 {
            return None;
        }
        for o in cluster {
            let v = if o.takes == super::Takes::Value {
                let v = cx.args.get(i)?;
                i += 1;
                if v.dynamic || may_split(v) {
                    return None;
                }
                Some(v.clone())
            } else {
                None
            };
            flags.push((o.canonical, v));
        }
    }
    let a = Parsed {
        flags,
        operands: Vec::new(),
        runs: Vec::new(),
    };
    if let Some(o) = a.special("choose") {
        return Some(o);
    }
    if choices.is_empty() || !choices.iter().all(|c| is_choice(&c.text)) {
        return None;
    }
    let chars = a.has(&["--character-wise"]);
    let noun = match (chars, choices.len()) {
        (true, 1) => "character",
        (true, _) => "characters",
        (false, 1) => "field",
        (false, _) => "fields",
    };
    let noun = if choices.len() == 1 && choices[0].text.contains([':', '.']) {
        if chars { "characters" } else { "fields" }
    } else {
        noun
    };
    let input = a.value("--input");
    let mut notes = Vec::new();
    if !a.has(&["--one-indexed"]) {
        notes.push("counting from 0".to_string());
    }
    if a.has(&["--exclusive"]) {
        notes.push("end excluded".into());
    }
    if let Some(f) = a.value("--field-separator") {
        notes.push(format!("split on {}", q(&f.text)));
    }
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let of = match input {
        Some(f) => format!(" of {}", cx.show(f)),
        None => match &cx.io.stdin {
            Stdin::File(f) => format!(" of {}", f.text),
            _ => String::new(),
        },
    };
    let shown = list(choices.iter().map(|c| q(&c.text)).collect());
    Some(
        op(
            Category::Transform,
            &format!("extract {noun} {shown}{of}{notes}"),
            &format!("extract {noun}"),
        )
        .inputs(vec![match input {
            Some(f) => cx.target(f),
            None => cx.stdin_target(),
        }])
        .outputs(vec![Target::Stdout]),
    )
}

/// A choice of choose: `a`, `a:b`, `a..b`, `a..=b`, either end left out, ends integers.
fn is_choice(t: &str) -> bool {
    let int = |s: &str| {
        let d = s.strip_prefix(['-', '+']).unwrap_or(s);
        !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())
    };
    let end = |s: &str| s.is_empty() || int(s);
    if int(t) {
        return true;
    }
    for sep in ["..=", "..", ":"] {
        if let Some((a, b)) = t.split_once(sep) {
            return end(a) && end(b);
        }
    }
    false
}

// ------------------------------------------------------------------ jaq

/// The options of jaq 3.2.0 (`jaq --help`; its own parser: clusters, options after
/// operands, `--`, no `--opt=v`, no value attached to a short option; a value option in a
/// cluster takes the next word). `=2` takes two words.
const JAQ: &str = "-n|--null-input -R|--raw-input --raw-input0 -s|--slurp --from= \
    -c|--compact-output -r|--raw-output --raw-output0 -j|--join-output -i|--in-place \
    -S|--sort-keys -C|--color-output -M|--monochrome-output --tab --indent= --to= \
    -o|--output= -f|--from-file -L|--library-path= --arg=2 --argjson=2 --slurpfile=2 \
    --rawfile=2 --args -e|--exit-status -V|--version -h|--help";

/// A jaq option: the name the code uses and how many words it takes.
fn jaq_option(name: &str) -> Option<(&'static str, usize)> {
    JAQ.split_ascii_whitespace().find_map(|word| {
        let (names, n) = match word.split_once('=') {
            Some((names, "2")) => (names, 2),
            Some((names, _)) => (names, 1),
            None => (word, 0),
        };
        names.split('|').any(|n| n == name).then(|| {
            let canonical = names
                .split('|')
                .find(|n| n.starts_with("--"))
                .unwrap_or(names);
            (canonical, n)
        })
    })
}

pub(super) fn jaq(cx: &Cx) -> Option<Operation> {
    let mut flags: Vec<(&'static str, Vec<&Word>)> = Vec::new();
    let mut operands: Vec<&Word> = Vec::new();
    let mut i = 0;
    let mut only_operands = false;
    while let Some(w) = cx.args.get(i) {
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
        let names: Vec<String> = match t.strip_prefix("--") {
            Some(long) => vec![format!("--{long}")],
            None => t[1..].chars().map(|c| format!("-{c}")).collect(),
        };
        for name in names {
            let (canonical, n) = jaq_option(&name)?;
            let mut values = Vec::new();
            for _ in 0..n {
                let v = cx.args.get(i)?;
                i += 1;
                if may_split(v) {
                    return None;
                }
                values.push(v);
            }
            flags.push((canonical, values));
        }
    }
    let has = |n: &str| flags.iter().any(|(f, _)| *f == n);
    let value = |n: &str| {
        flags
            .iter()
            .rev()
            .find(|(f, _)| *f == n)
            .and_then(|(_, v)| v.first().copied())
    };
    if let Some((f, _)) = flags
        .iter()
        .find(|(f, _)| matches!(*f, "--help" | "--version"))
    {
        return Some(if *f == "--help" {
            super::super::system::help_op("jaq")
        } else {
            super::super::system::version_op("jaq")
        });
    }
    // The filter is the first operand; words xargs appends would be files (or args).
    let filter = match operands.first() {
        Some(f) if may_split(f) || has_placeholder(cx, f) => return None,
        Some(_) => Some(operands.remove(0)),
        None if cx.io.args_from_stdin => return None,
        None => None,
    };
    let from_file = has("--from-file");
    let mut inputs: Vec<Target> = Vec::new();
    let expression = match filter {
        Some(f) if from_file => {
            inputs.push(if f.text == "-" && !f.dynamic {
                cx.stdin_target()
            } else {
                cx.target(f)
            });
            None
        }
        Some(f) => Some(f.text.clone()),
        None if from_file => return None,
        None => Some(".".to_string()),
    };
    for (f, v) in &flags {
        if matches!(*f, "--slurpfile" | "--rawfile")
            && let Some(file) = v.get(1)
        {
            inputs.push(cx.target(file));
        }
        if *f == "--library-path"
            && let Some(dir) = v.first()
        {
            inputs.push(cx.target(dir));
        }
    }
    // `--args`: the remaining operands are values for `$ARGS`.
    let files: Vec<&Word> = if has("--args") {
        Vec::new()
    } else {
        let mut files = operands.clone();
        dash_files(&mut files, 0);
        files
    };
    let null_input = has("--null-input");
    let in_place = has("--in-place");
    if in_place && (files.is_empty() && !cx.io.args_from_stdin || null_input) {
        return None;
    }
    if !null_input {
        if files.is_empty() && !cx.io.args_from_stdin {
            inputs.push(cx.stdin_target());
        } else {
            inputs.extend(cx.inputs(&files));
        }
    }
    let lang = match value("--from") {
        None => "JSON".to_string(),
        Some(f) if f.dynamic => return None,
        Some(f) => match f.text.as_str() {
            "json" => "JSON".to_string(),
            "yaml" => "YAML".to_string(),
            "toml" => "TOML".to_string(),
            "cbor" => "CBOR".to_string(),
            "xml" => "XML".to_string(),
            "raw" => "text".to_string(),
            other => q(other),
        },
    };
    let shown_filter = match (&expression, filter) {
        (Some(e), _) => q(e),
        (None, Some(f)) => format!("filter from {}", cx.show(f)),
        (None, None) => String::new(),
    };
    let source = cx.files_phrase(&files).or_else(|| {
        if null_input || cx.in_pipe() {
            None
        } else {
            cx.source_phrase(&[])
        }
    });
    let pretty = expression.as_deref().is_some_and(|e| e.trim() == ".");
    let mut phrase = if in_place {
        format!(
            "edit {lang} in {}: {shown_filter}",
            source.clone().unwrap_or_default()
        )
    } else if null_input {
        format!("build JSON: {shown_filter}")
    } else if pretty {
        format!(
            "pretty-print {lang}{}",
            super::super::suffix("from", source.clone())
        )
    } else {
        format!(
            "query {lang}{}: {shown_filter}",
            super::super::suffix("in", source.clone())
        )
    };
    if !pretty && (has("--raw-output") || has("--join-output") || has("--raw-output0")) {
        phrase.push_str(" (as plain text)");
    }
    let mut category = if in_place {
        Category::Edit
    } else {
        Category::Query
    };
    let mut outputs = if in_place {
        cx.targets(&files)
    } else {
        vec![Target::Stdout]
    };
    if let Some(o) = value("--output") {
        phrase.push_str(&format!(", write to {}", cx.show(o)));
        outputs = vec![cx.target(o)];
        if !in_place {
            category = Category::Write;
        }
    }
    let short = if in_place {
        format!("edit {lang}")
    } else if null_input {
        "build JSON".to_string()
    } else if pretty {
        format!("pretty-print {lang}")
    } else {
        format!("query {lang} {shown_filter}")
    };
    let mut o = op(category, &phrase, &short)
        .inputs(inputs)
        .outputs(outputs);
    if let Some(e) = expression {
        o = o.details(Details::Query {
            language: "jq".into(),
            expression: e,
        });
    }
    Some(o)
}

// ------------------------------------------------------------------ hexyl

/// The options of hexyl 0.17.0 (`hexyl --help`, and the hidden `-e` for
/// `--endianness=little`; `-l`, `-c` and `--bytes` are aliases of `-n`).
const HEXYL: &str = "-n|-c|-l|--length|--bytes= -s|--skip= --block-size= -v|--no-squeezing \
    --color= --border= -p|--plain --no-characters -C|--characters --character-table= \
    --color-scheme= -P|--no-position -o|--display-offset= --panels= -g|--group-size|--groupsize= \
    --endianness= -e -b|--base= --terminal-width= -i|--include --completion= \
    --print-color-table -h|--help -V|--version";

pub(super) fn hexyl(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, HEXYL)?;
    if let Some(o) = a.special("hexyl") {
        return Some(o);
    }
    if a.has(&["--print-color-table"]) {
        return Some(
            op(Category::Print, "print the color table of `hexyl`", "print")
                .outputs(vec![Target::Stdout]),
        );
    }
    if let Some(sh) = a.value("--completion") {
        return Some(
            op(
                Category::Print,
                &format!("print the {} completion script of `hexyl`", sh.text),
                "print",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    let mut operands = a.operands.clone();
    if operands.len() > 1 || cx.io.args_from_stdin && !operands.is_empty() {
        return None;
    }
    // `-` is the standard input.
    dash_files(&mut operands, 0);
    let what = cx
        .files_phrase(&operands)
        .or_else(|| match &cx.io.stdin {
            Stdin::File(f) => Some(f.text.clone()),
            Stdin::Text(_) => Some("the given text".into()),
            Stdin::Pipe | Stdin::Terminal => None,
        })
        .unwrap_or_else(|| "the input".into());
    let first = a
        .value("--length")
        .map(|n| format!("the first {} bytes of ", n.text))
        .unwrap_or_else(|| "the bytes of ".into());
    let from = a
        .value("--skip")
        .map(|s| format!(" from byte {}", s.text))
        .unwrap_or_default();
    let inputs = if operands.is_empty() {
        vec![cx.stdin_target()]
    } else {
        cx.inputs(&operands)
    };
    Some(
        op(
            Category::Read,
            &format!("dump {first}{what}{from}"),
            "dump bytes",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ delta

/// The options of git-delta 0.23.0 (`delta --help` and the hidden `--24-bit-color`). Left
/// out: `--tui` / `--gitu` (interactive), `--diff-args` (handed to the diff it runs),
/// `--agent-instructions`.
const DELTA: &str = "--24-bit-color= --blame-code-style= --blame-format= --blame-palette= \
    --blame-separator-format= --blame-separator-style= --blame-timestamp-format= \
    --blame-timestamp-output-format= --color-only --commit-decoration-style= --commit-regex= \
    --commit-style= --config= --dark --default-language= --detect-dark-light= \
    --diff-highlight=? --diff-so-fancy=? --diff-stat-align-width= --features= \
    --file-added-label= --file-copied-label= --file-decoration-style= --file-modified-label= \
    --file-removed-label= --file-renamed-label= --file-style= --file-transformation= \
    --generate-completion= --grep-context-line-style= --grep-file-style= \
    --grep-header-decoration-style= --grep-header-file-style= --grep-line-number-style= \
    --grep-match-line-style= --grep-match-word-style= --grep-output-type= \
    --grep-separator-symbol= --hunk-header-decoration-style= --hunk-header-file-style= \
    --hunk-header-line-number-style= --hunk-header-style= --hunk-label= --hyperlinks=? \
    --hyperlinks-commit-link-format= --hyperlinks-file-link-format= --inline-hint-style= \
    --inspect-raw-lines= --keep-plus-minus-markers=? --light --line-buffer-size= \
    --line-fill-method= -n|--line-numbers=? --line-numbers-left-format= \
    --line-numbers-left-style= --line-numbers-minus-style= --line-numbers-plus-style= \
    --line-numbers-right-format= --line-numbers-right-style= --line-numbers-zero-style= \
    --list-languages --list-syntax-themes --map-styles= --max-line-distance= \
    --max-line-length= --max-syntax-highlighting-length= --merge-conflict-begin-symbol= \
    --merge-conflict-end-symbol= --merge-conflict-ours-diff-header-decoration-style= \
    --merge-conflict-ours-diff-header-style= \
    --merge-conflict-theirs-diff-header-decoration-style= \
    --merge-conflict-theirs-diff-header-style= --minus-emph-style= \
    --minus-empty-line-marker-style= --minus-non-emph-style= --minus-style= --navigate=? \
    --navigate-regex= --no-gitconfig --pager= --paging= --parse-ansi --plus-emph-style= \
    --plus-empty-line-marker-style= --plus-non-emph-style= --plus-style= --raw \
    --relative-paths --right-arrow= --show-colors --show-config --show-syntax-themes \
    --show-themes -s|--side-by-side=? --syntax-theme= --tabs= --true-color= \
    --whitespace-error-style= -w|--width= --word-diff-regex= --wrap-left-symbol= \
    --wrap-max-lines= --wrap-right-percent= --wrap-right-prefix-symbol= --wrap-right-symbol= \
    --zero-style= -h|--help -V|--version";

/// The subcommands of another program named `delta` (a "Delta CLI"): as a first operand
/// they make the command ambiguous.
const OTHER_DELTA: &[&str] = &[
    "blame",
    "note",
    "commit",
    "update",
    "auth",
    "org",
    "mcp",
    "integration",
    "runner",
    "thread",
    "worktree",
    "add",
    "open",
    "help",
    "tui",
];

pub(super) fn delta(cx: &Cx) -> Option<Operation> {
    // The pager and features from the environment, and git's configuration (delta reads
    // its own section of it).
    if cx.cmd.env.iter().any(|a| {
        a.name.starts_with("DELTA_")
            || a.name.starts_with("GIT_CONFIG")
            || matches!(a.name.as_str(), "BAT_PAGER" | "PAGER")
            || super::CONFIG_HOME.contains(&a.name.as_str())
    }) {
        return None;
    }
    let a = clap(cx.args, DELTA)?;
    if let Some(o) = a.special("delta") {
        return Some(o);
    }
    // `--config FILE` is a gitconfig: its `[delta] pager` runs (checked with a marker).
    if a.has(&["--config"]) || cx.io.args_from_stdin {
        return None;
    }
    if a.operands.first().is_some_and(|w| {
        w.dynamic
            || may_split(w)
            || has_placeholder(cx, w)
            || OTHER_DELTA.contains(&w.text.as_str())
    }) {
        return None;
    }
    let modes: Vec<String> = a
        .flags
        .iter()
        .filter_map(|(f, v)| {
            Some(match *f {
                "--show-config" => "show the configuration of `delta`".to_string(),
                "--list-languages" => "list the languages of `delta`".to_string(),
                "--list-syntax-themes" | "--show-syntax-themes" => {
                    "list the syntax themes of `delta`".to_string()
                }
                "--show-themes" => "show the themes of `delta`".to_string(),
                "--show-colors" => "show the colors of `delta`".to_string(),
                "--generate-completion" => format!(
                    "print the {} completion script of `delta`",
                    v.as_ref()?.text
                ),
                _ => return None,
            })
        })
        .collect();
    match modes.as_slice() {
        [] => {}
        [one] if a.operands.is_empty() => {
            return Some(op(Category::Print, one, "print").outputs(vec![Target::Stdout]));
        }
        _ => return None,
    }
    let side = a
        .flags
        .iter()
        .rev()
        .find(|(f, _)| *f == "--side-by-side")
        .is_some_and(|(_, v)| {
            v.as_ref()
                .is_none_or(|v| v.dynamic || !matches!(v.text.as_str(), "false" | "never"))
        });
    let note = if side { " (side by side)" } else { "" };
    let mut inputs: Vec<Target> = Vec::new();
    let (mut phrase, short, mut category) = match a.operands.as_slice() {
        [] => {
            inputs.push(cx.stdin_target());
            let phrase = match &cx.io.stdin {
                Stdin::File(f) => format!("show the diff in {}", f.text),
                _ => "show the diff".to_string(),
            };
            (
                format!("{phrase}{note}"),
                "show diff".to_string(),
                Category::Read,
            )
        }
        [old, new] if !cx.io.args_from_stdin => {
            inputs.extend(cx.inputs(&[old, new]));
            (
                format!("compare {} and {}{note}", cx.show(old), cx.show(new)),
                format!("compare {}", cx.show(old)),
                Category::Compare,
            )
        }
        _ => return None,
    };
    if let Some(p) = a.value("--pager") {
        let mut mode = "auto";
        for (f, v) in &a.flags {
            if let ("--paging", Some(v)) = (*f, v) {
                mode = if v.dynamic { "always" } else { v.text.as_str() };
            }
        }
        let pages = match mode {
            "never" => false,
            "always" => true,
            _ => !cx.io.piped_out && cx.io.stdout_to.is_none(),
        };
        if pages {
            phrase.push_str(&format!(", paged with {}", q(&p.text)));
            category = Category::RunCode;
        }
    }
    Some(
        op(category, &phrase, &short)
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ difft

/// The options of difftastic 0.72.0. Left out: the hidden `--dump-syntax`,
/// `--dump-syntax-dot` and `--dump-ts` (debugging). `DFT_*` variables only change how the
/// diff looks.
const DIFFT: &str = "--background= --byte-limit= -c|--context= --check-only --color= \
    --display= --exit-code --graph-limit= --ignore-comments --list-languages --override= \
    --override-binary= --parse-error-limit= --skip-unchanged --sort-paths --strip-cr= \
    --syntax-highlight= --tab-width= --width= -h|--help -V|--version";

pub(super) fn difft(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, DIFFT)?;
    if let Some(o) = a.special("difft") {
        return Some(o);
    }
    if a.has(&["--list-languages"]) {
        return Some(
            op(Category::Print, "list the languages of `difft`", "print")
                .outputs(vec![Target::Stdout]),
        );
    }
    if cx.io.args_from_stdin {
        return None;
    }
    let shown = |w: &Word| {
        if w.text == "-" && !w.dynamic {
            "the input".to_string()
        } else {
            cx.show(w)
        }
    };
    let target = |w: &Word| {
        if w.text == "-" && !w.dynamic {
            cx.stdin_target()
        } else {
            cx.target(w)
        }
    };
    let (phrase, short, inputs) = match a.operands.as_slice() {
        [one] => (
            format!("show the merge conflicts in {}", shown(one)),
            "show conflicts".to_string(),
            vec![target(one)],
        ),
        [old, new] if a.has(&["--check-only"]) => (
            format!("check whether {} and {} differ", shown(old), shown(new)),
            "check for changes".to_string(),
            vec![target(old), target(new)],
        ),
        [old, new] => (
            format!("compare {} and {}", shown(old), shown(new)),
            format!("compare {}", shown(old)),
            vec![target(old), target(new)],
        ),
        // Seven or nine operands: called as git's external diff.
        _ => return None,
    };
    Some(
        op(Category::Compare, &phrase, &short)
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
    )
}
