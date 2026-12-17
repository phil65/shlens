//! Search and network: `rga` (ripgrep-all), `ast-grep` (`sg`) and `xh` (`xhs`).
//!
//! rga (0.10.10) reads its own options (`--rga-…`, all with `=` for a value, anywhere on
//! the line) and hands every other word to ripgrep, with `--pre rga-preproc`: its adapters
//! run fixed converters (pdftotext, pandoc, ffmpeg, decompressors) on the files searched,
//! as `rg -z` runs decompressors, so the search stays a search. A configuration file
//! (`--rga-config-file`, `RGA_CONFIG`) can define adapters that run any program: unknown.
//! ripgrep's own preprocessing options would compete with rga's: unknown too.
//!
//! ast-grep (0.51.4) runs `run` when the first word is an option; `-U` and `-i` rewrite
//! files, `--custom-languages allow` / `trust` load native libraries. `sg` is its old name
//! and shadow's `sg GROUP [-c] CMD` (run a command as a group): as `sg`, only the forms
//! starting with an option are read (shadow's take a group or `-` first).
//!
//! xh (0.26.3) reads the standard input as the request body when it is no terminal and
//! `-I` is not given: a POST then, whatever it looked like.

use super::super::may_split;
use super::super::search::{here_word, lexopt};
use super::super::{Cx, OpExt, Stdin, list, op, q, sub_word, trunc};
use super::{Parsed, clap, has_placeholder};
use crate::ir::{Category, Details, Operation, Target, Word};

// ------------------------------------------------------------------ rga

/// rga's own options: `=` after a name: a value, attached with `=` only.
const RGA: &str = "--rga-accurate --rga-no-cache --rga-list-adapters --rga-no-prefix-filenames \
    --rga-print-config-schema --rg-help --rg-version --rga-adapters= \
    --rga-cache-compression-level= --rga-config-file= --rga-max-archive-recursion= \
    --rga-cache-max-blob-len= --rga-cache-path= --rga-fzf-path=";

pub(super) fn rga(cx: &Cx) -> Option<Operation> {
    if super::env_set(cx, &["RGA_CONFIG", "HOME", "XDG_CONFIG_HOME"]) {
        return None;
    }
    let mut own: Vec<(&str, Option<&str>)> = Vec::new();
    let mut rest: Vec<Word> = Vec::new();
    let mut after_dashes = false;
    for w in cx.args {
        let t = w.text.as_str();
        if t == "--" {
            after_dashes = true;
        }
        let is_own = t.starts_with("--rga-")
            || matches!(
                t,
                "--rg-help" | "--rg-version" | "-h" | "--help" | "-V" | "--version"
            );
        if !is_own || after_dashes {
            if after_dashes && t.starts_with("--rga-") {
                return None;
            }
            rest.push(w.clone());
            continue;
        }
        if w.dynamic {
            return None;
        }
        let (name, value) = match t.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (t, None),
        };
        let known = RGA.split_ascii_whitespace().find_map(|e| {
            let (n, takes) = match e.strip_suffix('=') {
                Some(n) => (n, true),
                None => (e, false),
            };
            (n == name).then_some(takes)
        });
        match (known, value, name) {
            (_, None, "-h" | "--help" | "-V" | "--version") => own.push((name, None)),
            (Some(false), None, _) | (Some(true), Some(_), _) => own.push((name, value)),
            _ => return None,
        }
    }
    let has = |n: &str| own.iter().any(|(o, _)| *o == n);
    for (name, phrase) in [
        ("-h", "show the help of `rga`"),
        ("--help", "show the help of `rga`"),
        ("-V", "print the rga version"),
        ("--version", "print the rga version"),
        ("--rg-help", "show the help of `rg`"),
        ("--rg-version", "print the rg version"),
        ("--rga-list-adapters", "list the adapters of `rga`"),
        (
            "--rga-print-config-schema",
            "print the config schema of `rga`",
        ),
    ] {
        if has(name) {
            return Some(op(Category::Print, phrase, "print").outputs(vec![Target::Stdout]));
        }
    }
    if has("--rga-config-file") {
        return None;
    }
    // rga sets ripgrep's preprocessor itself.
    let (flags, _) = lexopt(&rest)?;
    if flags.iter().any(|(f, _)| {
        matches!(
            *f,
            "--pre" | "--no-pre" | "--pre-glob" | "--search-zip" | "--no-search-zip"
        )
    }) {
        return None;
    }
    let mut cmd = cx.cmd.clone();
    let mut argv = vec![sub_word(&cx.cmd.argv[0], "rg")];
    argv.extend(rest);
    cmd.argv = argv;
    let rg = super::super::Cx {
        cmd: &cmd,
        io: cx.io,
        name: "rg",
        args: &cmd.argv[1..],
    };
    let mut o = super::super::search::describe(&rg)?;
    if o.category == Category::Search {
        o.phrase.push_str(", also inside documents and archives");
    }
    let cache = own
        .iter()
        .rev()
        .find(|(n, _)| *n == "--rga-cache-path")
        .and_then(|(_, v)| *v);
    if let Some(path) = cache.filter(|_| !has("--rga-no-cache")) {
        let w = cx
            .args
            .iter()
            .find(|w| w.text.starts_with("--rga-cache-path="))?;
        o.outputs.push(cx.target(&sub_word(w, path)));
    }
    Some(o)
}

// ------------------------------------------------------------------ ast-grep

const SG_RUN: &str = "-A|--after= -B|--before= --color= -c|--config= -C|--context= \
    --custom-languages= --debug-query=? --files-with-matches --follow --globs= --heading= \
    --inspect= -i|--interactive --json=? -k|--kind= -l|--lang= --no-ignore= -p|--pattern= \
    -r|--rewrite= --selector= --stdin --strictness= -j|--threads= -U|--update-all -h|--help";

const SG_SCAN: &str = "-A|--after= -B|--before= --color= -c|--config= -C|--context= \
    --custom-languages= --error=? --files-with-matches --filter= --follow --format= --globs= \
    --hint=? --include-metadata --info=? --inline-rules= --inspect= -i|--interactive --json=? \
    --max-results= --min-severity= --no-ignore= --off=? --report-style= -r|--rule= --stdin \
    -j|--threads= -U|--update-all --warning=? -h|--help";

const SG_TEST: &str = "--color= -c|--config= --custom-languages= -f|--filter= --follow \
    --include-off -i|--interactive --skip-snapshot-tests --snapshot-dir= -t|--test-dir= \
    -U|--update-all -h|--help";

const SG_NEW: &str = "-c|--config= --custom-languages= -l|--lang= -y|--yes -h|--help";

const SG_PLAIN: &str = "-c|--config= --custom-languages= -h|--help";

const SG_OUTLINE: &str = "--color= -c|--config= --custom-languages= --follow --globs= --items= \
    --json=? -l|--lang= --match= --no-default-outline-rules --no-ignore= --outline-rules= \
    --pub-members --stdin -j|--threads= --type= --view= -h|--help";

pub(super) fn ast_grep(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let first = cx.args.first()?;
    if first.dynamic {
        return None;
    }
    let (sub, words) = match first.text.as_str() {
        "-h" | "--help" if cx.args.len() == 1 => {
            return Some(super::super::system::help_op("ast-grep"));
        }
        "-V" | "--version" if cx.args.len() == 1 => {
            return Some(super::super::system::version_op("ast-grep"));
        }
        // The default command.
        t if t.starts_with('-') => ("run", cx.args),
        // `sg GROUP [-c] CMD` is also shadow's command that runs CMD as GROUP: only
        // `ast-grep` names its subcommands for sure.
        _ if cx.name == "sg" => return None,
        s @ ("run" | "scan" | "test" | "new" | "lsp" | "outline" | "completions") => {
            (s, &cx.args[1..])
        }
        _ => return None,
    };
    let table = match sub {
        "run" => SG_RUN,
        "scan" => SG_SCAN,
        "test" => SG_TEST,
        "new" => SG_NEW,
        "outline" => SG_OUTLINE,
        _ => SG_PLAIN,
    };
    let a = clap(words, table)?;
    if a.has(&["--help"]) {
        let name = if words.len() == cx.args.len() {
            "ast-grep".to_string()
        } else {
            format!("ast-grep {sub}")
        };
        return Some(super::super::system::help_op(&name));
    }
    // Native libraries for custom languages are code.
    let native = match a.value("--custom-languages") {
        None => false,
        Some(v) if v.dynamic => return None,
        Some(v) => match v.text.as_str() {
            "ignore" => false,
            "allow" | "trust" => true,
            _ => return None,
        },
    };
    let mut o = match sub {
        "run" => sg_run(cx, &a)?,
        "scan" => sg_scan(cx, &a)?,
        "test" => {
            let update = a.has(&["--update-all", "--interactive"]);
            let mut o = op(
                if update {
                    Category::Write
                } else {
                    Category::Other
                },
                if update {
                    "test the ast-grep rules, updating the snapshots"
                } else {
                    "test the ast-grep rules"
                },
                "test rules",
            );
            o.inputs = config_inputs(cx, &a);
            o
        }
        "new" => {
            let (what, name) = match a.operands.as_slice() {
                [] => ("project", None),
                [k] if k.text == "project" => ("project", None),
                [k, n] if matches!(k.text.as_str(), "rule" | "test" | "util") && !n.dynamic => {
                    (k.text.as_str(), Some(n))
                }
                _ => return None,
            };
            let phrase = match (what, name) {
                ("project", _) => "create an ast-grep project in the current folder".to_string(),
                ("rule", Some(n)) => format!("create the ast-grep rule {}", q(&n.text)),
                ("test", Some(n)) => {
                    format!("create a test case for the ast-grep rule {}", q(&n.text))
                }
                (_, Some(n)) => format!("create the ast-grep utility rule {}", q(&n.text)),
                _ => return None,
            };
            let outputs = if what == "project" {
                vec![cx.target(&super::super::search::here_word(cx))]
            } else {
                Vec::new()
            };
            op(Category::Write, &phrase, "create").outputs(outputs)
        }
        "lsp" => {
            if !a.operands.is_empty() {
                return None;
            }
            op(Category::Other, "start the ast-grep language server", "lsp")
                .inputs(config_inputs(cx, &a))
        }
        "outline" => {
            let mut inputs = config_inputs(cx, &a);
            let what = if a.has(&["--stdin"]) {
                if !a.operands.is_empty() {
                    return None;
                }
                inputs.push(cx.stdin_target());
                "the input".to_string()
            } else {
                inputs.extend(super::files_or_here(cx, &a.operands));
                cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here())
            };
            op(
                Category::Read,
                &format!("show the outline of {what}"),
                "outline",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout])
        }
        _ => {
            // completions [SHELL]
            let shell = match a.operands.as_slice() {
                [] => "shell".to_string(),
                [s] if !s.dynamic => s.text.clone(),
                _ => return None,
            };
            op(
                Category::Print,
                &format!("print the {shell} completion script of `ast-grep`"),
                "print",
            )
            .outputs(vec![Target::Stdout])
        }
    };
    if native {
        o.phrase.push_str(", loading native language libraries");
        o.category = Category::RunCode;
    }
    Some(o)
}

/// The config file `-c` names.
fn config_inputs(cx: &Cx, a: &Parsed) -> Vec<Target> {
    a.values("--config").iter().map(|w| cx.target(w)).collect()
}

fn sg_run(cx: &Cx, a: &Parsed) -> Option<Operation> {
    let stdin = a.has(&["--stdin"]);
    if stdin && !a.operands.is_empty() {
        return None;
    }
    let mut inputs = config_inputs(cx, a);
    let paths = if stdin {
        inputs.push(cx.stdin_target());
        "the input".to_string()
    } else {
        inputs.extend(super::files_or_here(cx, &a.operands));
        cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here())
    };
    let (what, pattern) = match (a.value("--pattern"), a.value("--kind")) {
        (Some(p), _) if !cx.holds_placeholder(p) => {
            (format!("the code pattern {}", q(&p.text)), p.text.clone())
        }
        (None, Some(k)) if !cx.holds_placeholder(k) => {
            (format!("{} nodes", q(&k.text)), k.text.clone())
        }
        _ => return None,
    };
    let lang_word = a.value("--lang");
    if lang_word.is_some_and(|l| cx.holds_placeholder(l)) {
        return None;
    }
    let lang = lang_word
        .map(|l| format!(" (language {})", q(&l.text)))
        .unwrap_or_default();
    let rewrite = a.value("--rewrite");
    if rewrite.is_some_and(|r| cx.holds_placeholder(r)) {
        return None;
    }
    let update = a.has(&["--update-all"]);
    let interactive = a.has(&["--interactive"]);
    if stdin && (update || interactive) {
        return None;
    }
    // The interactive session can open the editor the environment names.
    if interactive && super::env_set(cx, &["VISUAL", "EDITOR"]) {
        return None;
    }
    let edits = (update && rewrite.is_some()) || interactive;
    if edits {
        let outputs: Vec<Target> = super::files_or_here(cx, &a.operands);
        let how = if interactive { " interactively" } else { "" };
        let phrase = match rewrite {
            Some(r) => format!("rewrite {what} to {} in {paths}{lang}{how}", q(&r.text)),
            None => format!(
                "review the matches of {what} in {paths}{lang} interactively (it can edit them)"
            ),
        };
        let mut o = op(Category::Edit, &phrase, &format!("rewrite {}", q(&pattern)))
            .inputs(inputs)
            .outputs(outputs);
        if let Some(r) = rewrite {
            o = o.details(Details::Replace {
                pattern,
                replacement: r.text.clone(),
                global: true,
            });
        }
        return Some(o);
    }
    let mut phrase = format!("search {paths} for {what}{lang}");
    if a.has(&["--files-with-matches"]) {
        phrase.push_str(", list matching files");
    }
    if let Some(r) = rewrite {
        phrase.push_str(&format!(", showing {} in place of each match", q(&r.text)));
    }
    if a.has(&["--json"]) {
        phrase.push_str(", as JSON");
    }
    Some(
        op(
            Category::Search,
            &phrase,
            &format!("search for {}", q(&pattern)),
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout])
        .details(Details::Search {
            pattern,
            fixed: false,
            ignore_case: false,
            invert: false,
        }),
    )
}

fn sg_scan(cx: &Cx, a: &Parsed) -> Option<Operation> {
    let stdin = a.has(&["--stdin"]);
    if stdin && !a.operands.is_empty() {
        return None;
    }
    let mut inputs = config_inputs(cx, a);
    let rules = if let Some(r) = a.value("--rule") {
        inputs.push(cx.target(r));
        format!("the ast-grep rules in {}", cx.show(r))
    } else if a.has(&["--inline-rules"]) {
        "the given ast-grep rules".to_string()
    } else {
        "the ast-grep rules".to_string()
    };
    let paths = if stdin {
        inputs.push(cx.stdin_target());
        "the input".to_string()
    } else {
        inputs.extend(super::files_or_here(cx, &a.operands));
        cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here())
    };
    let update = a.has(&["--update-all"]);
    let interactive = a.has(&["--interactive"]);
    if stdin && (update || interactive) {
        return None;
    }
    if interactive && super::env_set(cx, &["VISUAL", "EDITOR"]) {
        return None;
    }
    if update || interactive {
        let how = if interactive { " interactively" } else { "" };
        return Some(
            op(
                Category::Edit,
                &format!("check and fix {paths} with {rules}{how}"),
                "scan and fix",
            )
            .inputs(inputs)
            .outputs(super::files_or_here(cx, &a.operands)),
        );
    }
    Some(
        op(
            Category::Other,
            &format!("check {paths} with {rules}"),
            "scan",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ xh

/// The options of xh 0.26.3 (`xh help`, the hidden ones the probe found, and the
/// `--no-OPTION` form every option has). `-h` is `--headers`; the help is `--help` only.
const XH: &str = "--all -a|--auth= -A|--auth-type= --bearer= -b|--body --cert= --cert-key= \
    --check-status -x|--compress -c|--continue --curl --curl-long --debug --default-scheme= \
    -d|--download -F|--follow -f|--form --format-options= --generate= -h|--headers --help \
    -P|--history-print= --http-version= --https --ignore-netrc -I|--ignore-stdin --interface= \
    -4|--ipv4 -6|--ipv6 -j|--json --max-redirects= -m|--meta --multipart --native-tls \
    --no-all --no-auth --no-auth-type --no-bearer --no-body --no-cert --no-cert-key \
    --no-check-status --no-compress --no-continue --no-curl --no-curl-long --no-debug \
    --no-default-scheme --no-download --no-follow --no-form --no-format-options --no-generate \
    --no-headers --no-history-print --no-http-version --no-https --no-ignore-netrc \
    --no-ignore-stdin --no-interface --no-ipv4 --no-ipv6 --no-json --no-max-redirects --no-meta \
    --no-multipart --no-native-tls --no-offline --no-output --no-pretty --no-print --no-proxy \
    --no-quiet --no-raw --no-resolve --no-response-charset --no-response-mime --no-session \
    --no-session-read-only --no-ssl --no-stream --no-style --no-timeout --no-unix-socket \
    --no-verbose --no-verify --offline -o|--output= --pretty= -p|--print= --proxy= -q|--quiet \
    --raw= --resolve= --response-charset= --response-mime= --session= --session-read-only= \
    --ssl= -S|--stream -s|--style= --timeout= --unix-socket= -v|--verbose --verify= \
    -V|--version";

/// The last value of `name`, unless a `--no-…` given later reset it.
fn xh_value<'a>(a: &'a Parsed, name: &str) -> Option<&'a Word> {
    let off = format!("--no-{}", name.trim_start_matches("--"));
    let (f, v) = a
        .flags
        .iter()
        .rev()
        .find(|(f, _)| *f == name || *f == off)?;
    if *f == name { v.as_ref() } else { None }
}

fn xh_on(a: &Parsed, name: &str) -> bool {
    let off = format!("--no-{}", name.trim_start_matches("--"));
    a.last_on(&[name], &[off.as_str()])
}

pub(super) fn xh(cx: &Cx) -> Option<Operation> {
    // The config file there can add default options.
    if super::env_set(
        cx,
        &[
            "XH_CONFIG_DIR",
            "XH_HTTPIE_COMPAT_MODE",
            "HOME",
            "XDG_CONFIG_HOME",
        ],
    ) || cx.io.args_from_stdin
    {
        return None;
    }
    // `xh help` prints the full documentation.
    if cx.args.len() == 1 && cx.args[0].text == "help" && !cx.args[0].dynamic {
        return Some(super::super::system::help_op("xh"));
    }
    let a = clap(cx.args, XH)?;
    if let Some(o) = a.special("xh") {
        return Some(o);
    }
    if let Some(g) = xh_value(&a, "--generate") {
        return Some(
            op(
                Category::Print,
                &format!("print the {} of `xh`", q(&g.text)),
                "print",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    // `[METHOD] URL [ITEM…]`: a first word of letters before another is the method.
    let ops = &a.operands;
    // A first word only known at runtime before another may be the method.
    if ops.len() >= 2 && (ops[0].dynamic || has_placeholder(cx, ops[0])) {
        return None;
    }
    let (method_word, url, items) = match ops.as_slice() {
        [m, u, rest @ ..] if !m.dynamic && m.text.chars().all(|c| c.is_ascii_alphabetic()) => {
            (Some(*m), *u, rest)
        }
        [u, rest @ ..] => (None, *u, rest),
        [] => return None,
    };
    if may_split(url) || has_placeholder(cx, url) || method_word.is_some_and(|m| m.text.is_empty())
    {
        return None;
    }
    let mut inputs = Vec::new();
    let mut body_files: Vec<String> = Vec::new();
    let mut body = false;
    for item in items {
        if may_split(item) {
            return None;
        }
        let (kind, value) = request_item(&item.text)?;
        let file = |v: &str| sub_word(item, v);
        match kind {
            Item::Query | Item::Header => {
                if let Some(f) = value.strip_prefix('@') {
                    inputs.push(cx.target(&file(f)));
                }
            }
            Item::Data | Item::Json => {
                body = true;
                if let Some(f) = value.strip_prefix('@') {
                    inputs.push(cx.target(&file(f)));
                }
            }
            Item::Upload => {
                body = true;
                let f = value.split(';').next().unwrap_or(value);
                inputs.push(cx.target(&file(f)));
            }
            Item::Body => {
                body = true;
                body_files.push(value.to_string());
                inputs.push(cx.target(&file(value)));
            }
        }
    }
    if xh_value(&a, "--raw").is_some() || xh_on(&a, "--multipart") {
        body = true;
    }
    // The standard input is the body unless it is ignored; on a terminal it is not read.
    let ignore_stdin = xh_on(&a, "--ignore-stdin");
    let stdin_body = !ignore_stdin
        && match &cx.io.stdin {
            Stdin::Pipe | Stdin::Text(_) => Some(true),
            Stdin::File(f) => {
                inputs.push(cx.redirect_target(f));
                body_files.push(f.text.clone());
                Some(true)
            }
            Stdin::Terminal => None,
        }
        .unwrap_or(false);
    let unsure = !ignore_stdin && matches!(cx.io.stdin, Stdin::Terminal);
    if stdin_body {
        body = true;
    }
    let method = match method_word {
        Some(m) => m.text.to_uppercase(),
        None if body => "POST".to_string(),
        None => "GET".to_string(),
    };
    let https = cx.name == "xhs" || xh_on(&a, "--https");
    let shown_url = if https && !url.text.contains("://") && !url.text.starts_with(':') {
        format!("https://{}", url.text)
    } else {
        url.text.clone()
    };
    let short_url = trunc(&shown_url, 60);
    inputs.insert(
        0,
        Target::Url {
            url: shown_url.clone(),
        },
    );
    let with = if !body_files.is_empty() {
        format!(" with the contents of {}", list(body_files))
    } else if stdin_body {
        " with the input".to_string()
    } else {
        String::new()
    };
    let request = format!("the {method} request to {short_url}");
    if xh_on(&a, "--offline") {
        // `-o` writes the request there (checked); nothing is downloaded.
        return Some(match xh_value(&a, "--output") {
            Some(o) => op(
                Category::Write,
                &format!("write {request} to {} without sending it", cx.show(o)),
                "write request",
            )
            .inputs(inputs)
            .outputs(vec![cx.target(o)]),
            None => op(
                Category::Print,
                &format!("show {request} without sending it"),
                "show request",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        });
    }
    if xh_on(&a, "--curl") || xh_on(&a, "--curl-long") {
        return Some(
            op(
                Category::Print,
                &format!("print the curl command for {request}"),
                "print",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    // Files: the output, the download, the session (read, and written unless read-only),
    // certificates.
    let mut outputs = vec![Target::Stdout];
    let out = xh_value(&a, "--output");
    let download = xh_on(&a, "--download");
    for name in ["--cert", "--cert-key"] {
        if let Some(f) = xh_value(&a, name) {
            inputs.push(cx.target(f));
        }
    }
    if let Some(v) = xh_value(&a, "--verify")
        && !matches!(
            v.text.to_lowercase().as_str(),
            "yes" | "no" | "true" | "false"
        )
    {
        inputs.push(cx.target(v));
    }
    let session_target = |s: &Word| -> Target {
        if s.dynamic || s.text.contains('/') {
            return cx.target(s);
        }
        let authority = shown_url
            .split_once("://")
            .map_or(shown_url.as_str(), |(_, rest)| rest)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let session_host = if let Some(port) = host_port.strip_prefix(':') {
            format!("localhost_{port}")
        } else if host_port.is_empty() {
            "localhost".to_string()
        } else {
            host_port.replace(':', "_")
        };
        cx.target(&Word {
            text: format!("~/.config/xh/sessions/{session_host}/{}.json", s.text),
            dynamic: url.dynamic,
            glob: false,
            braces: false,
            quoted: false,
            span: s.span,
        })
    };
    if let Some(s) = xh_value(&a, "--session") {
        let t = session_target(s);
        inputs.push(t.clone());
        outputs.push(t);
    } else if let Some(s) = xh_value(&a, "--session-read-only") {
        inputs.push(session_target(s));
    }
    let reads = matches!(method.as_str(), "GET" | "HEAD") && !body && !unsure;
    let host = shown_url
        .split("://")
        .nth(1)
        .unwrap_or(&shown_url)
        .split('/')
        .next()
        .unwrap_or("")
        .to_string();
    let (mut phrase, short) = if unsure && method_word.is_none() && !body {
        (
            format!("send a request to {short_url} (a POST of the input, unless it is a terminal)"),
            format!("request {host}"),
        )
    } else if reads && method == "HEAD" {
        (
            format!("fetch the headers of {short_url}"),
            format!("fetch {host}"),
        )
    } else if reads {
        (format!("fetch {short_url}"), format!("fetch {host}"))
    } else {
        (
            format!("send a {method} request to {short_url}{with}"),
            format!("{method} {host}"),
        )
    };
    if reads && (download || out.is_some()) {
        phrase = match out {
            Some(o) => format!("download {short_url} to {}", cx.show(o)),
            None => format!("download {short_url} to a file in the current folder"),
        };
    } else if let Some(o) = out {
        phrase.push_str(&format!(", save the response to {}", cx.show(o)));
    } else if download {
        phrase.push_str(", save the body to a file in the current folder");
    }
    // `-d` without `-o`: a file named after the URL or the response, in the current folder.
    let written = out.cloned().or_else(|| download.then(|| here_word(cx)));
    if let Some(o) = written {
        outputs.retain(|t| *t != Target::Stdout);
        outputs.insert(0, cx.target(&o));
    }
    if unsure && !(method_word.is_none() && !body) {
        phrase.push_str(" (and the input as body, unless it is a terminal)");
    }
    let category = if reads {
        Category::Fetch
    } else {
        Category::Send
    };
    let mut o = op(category, &phrase, &short)
        .inputs(inputs)
        .outputs(outputs);
    if !(unsure && method_word.is_none()) {
        o = o.details(Details::Fetch {
            url: shown_url,
            method,
        });
    }
    Some(o)
}

/// What a request item of xh adds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    /// `key==value`
    Query,
    /// `header:value`, `header:`, `header;`
    Header,
    /// `key=value`
    Data,
    /// `key:=json`
    Json,
    /// `key@file`
    Upload,
    /// `@file`
    Body,
}

/// A request item: its kind and the value (after the separator). The first separator
/// counts (a backslash escapes the next character); `None` for a word with none.
fn request_item(t: &str) -> Option<(Item, &str)> {
    let bytes = t.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'=' if bytes.get(i + 1) == Some(&b'=') => return Some((Item::Query, &t[i + 2..])),
            b'=' => return Some((Item::Data, &t[i + 1..])),
            b':' if bytes.get(i + 1) == Some(&b'=') => return Some((Item::Json, &t[i + 2..])),
            b':' => return Some((Item::Header, &t[i + 1..])),
            b';' => return Some((Item::Header, &t[i + 1..])),
            b'@' if i == 0 => return Some((Item::Body, &t[1..])),
            b'@' => return Some((Item::Upload, &t[i + 1..])),
            _ => {}
        }
        i += 1;
    }
    None
}
