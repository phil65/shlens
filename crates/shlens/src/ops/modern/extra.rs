//! Extra modern CLI tools: `fzf` (fuzzy finder), `typos` (source-code spell checker),
//! `taplo` (TOML toolkit), `dprint` (code formatter), `git-cliff` (changelog generator),
//! `htmlq` (HTML CSS-selector query), `tldr` (`tealdeer` / `tlrc`), `glow` and `mdcat`
//! (markdown viewers), and `btm` (bottom system monitor).
//!
//! Option tables were verified against the local `/usr/bin/fzf` 0.67.0 binary (`--help`
//! and direct option probes) and the upstream CLI definitions of `crate-ci/typos`,
//! `tamasfe/taplo`, `dprint/dprint`, `orhun/git-cliff`, `mgdm/htmlq`, `tealdeer-rs/tealdeer`,
//! `tldr-pages/tlrc`, `charmbracelet/glow`, `swsnr/mdcat`, and `ClementTsang/bottom`.

use super::super::may_split;
use super::super::search::{attached_value, here_word, next_value};
use super::super::system::{help_op, version_op};
use super::super::{Cx, OpExt, Stdin, list, op, q, sub_word};
use super::{CONFIG_HOME, Parsed, clap, env_set, files_or_here, first_operand, has_placeholder};
use crate::ir::{Category, Details, Operation, Target, Word};

fn sub_word_of(cx: &Cx, text: &str) -> Word {
    Word {
        text: text.into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    }
}

fn printed(phrase: String, short: &str) -> Operation {
    op(Category::Print, &phrase, short).outputs(vec![Target::Stdout])
}

/// Whether `w` starts with an HTTP(S) URL scheme.
fn is_http_url(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

// ------------------------------------------------------------------ fzf

/// `fzf` 0.67.0 environment variables that can inject options, commands, or a shell.
const FZF_ENV: &[&str] = &[
    "FZF_DEFAULT_OPTS",
    "FZF_DEFAULT_OPTS_FILE",
    "FZF_DEFAULT_COMMAND",
    "SHELL",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum FzfTakes {
    Nothing,
    /// Required string or integer argument (`--opt=v` or `--opt v`, next word may start with `-`).
    Value,
    /// Optional string argument (`--opt=v`, or next word if it doesn't start with `-` or `+`).
    OptString,
    /// Optional numeric argument (`--opt=N`, `-mN`, or next word if it starts with `0..=9`).
    OptNumeric,
    /// `--walker-root`: attached value (if `=`) plus any following non-option directory words.
    Dirs,
}

fn fzf_lookup(name: &str) -> Option<(&'static str, FzfTakes)> {
    use FzfTakes::*;
    let entry = match name {
        // Exiting modes (last one wins).
        "-h" | "--help" => ("--help", Nothing),
        "--version" => ("--version", Nothing),
        "--man" => ("--man", Nothing),
        "--bash" => ("--bash", Nothing),
        "--zsh" => ("--zsh", Nothing),
        "--fish" => ("--fish", Nothing),
        "--nushell" => ("--nushell", Nothing),
        // Switches (including `+` negations and `--no-…` resets).
        "--no-winpty" => ("--no-winpty", Nothing),
        "--no-tmux" | "--no-popup" => ("--no-tmux", Nothing),
        "--no-tty-default" => ("--no-tty-default", Nothing),
        "--force-tty-in" => ("--force-tty-in", Nothing),
        "--no-force-tty-in" => ("--no-force-tty-in", Nothing),
        "-x" | "--extended" => ("--extended", Nothing),
        "-e" | "--exact" => ("--exact", Nothing),
        "--extended-exact" => ("--extended-exact", Nothing),
        "+x" | "--no-extended" => ("--no-extended", Nothing),
        "+e" | "--no-exact" => ("--no-exact", Nothing),
        "--literal" => ("--literal", Nothing),
        "--no-literal" => ("--no-literal", Nothing),
        "--no-expect" => ("--no-expect", Nothing),
        "--enabled" | "--no-phony" => ("--enabled", Nothing),
        "--disabled" | "--phony" => ("--disabled", Nothing),
        "--no-input" => ("--no-input", Nothing),
        "+s" | "--no-sort" => ("--no-sort", Nothing),
        "--raw" => ("--raw", Nothing),
        "--no-raw" => ("--no-raw", Nothing),
        "--track" => ("--track", Nothing),
        "--no-track" => ("--no-track", Nothing),
        "--no-id-nth" => ("--no-id-nth", Nothing),
        "--tac" => ("--tac", Nothing),
        "--no-tac" => ("--no-tac", Nothing),
        "--no-tail" => ("--no-tail", Nothing),
        "--smart-case" => ("--smart-case", Nothing),
        "-i" | "--ignore-case" => ("--ignore-case", Nothing),
        "+i" | "--no-ignore-case" => ("--no-ignore-case", Nothing),
        "+m" | "--no-multi" => ("--no-multi", Nothing),
        "--ansi" => ("--ansi", Nothing),
        "--no-ansi" => ("--no-ansi", Nothing),
        "--no-mouse" => ("--no-mouse", Nothing),
        "+c" | "--no-color" => ("--no-color", Nothing),
        "+2" | "--no-256" => ("--no-256", Nothing),
        "--black" => ("--black", Nothing),
        "--no-black" => ("--no-black", Nothing),
        "--bold" => ("--bold", Nothing),
        "--no-bold" => ("--no-bold", Nothing),
        "--reverse" => ("--reverse", Nothing),
        "--no-reverse" => ("--no-reverse", Nothing),
        "--cycle" => ("--cycle", Nothing),
        "--no-cycle" => ("--no-cycle", Nothing),
        "--highlight-line" => ("--highlight-line", Nothing),
        "--no-highlight-line" => ("--no-highlight-line", Nothing),
        "--no-wrap" => ("--no-wrap", Nothing),
        "--wrap-word" => ("--wrap-word", Nothing),
        "--no-wrap-word" => ("--no-wrap-word", Nothing),
        "--multi-line" => ("--multi-line", Nothing),
        "--no-multi-line" => ("--no-multi-line", Nothing),
        "--keep-right" => ("--keep-right", Nothing),
        "--no-keep-right" => ("--no-keep-right", Nothing),
        "--hscroll" => ("--hscroll", Nothing),
        "--no-hscroll" => ("--no-hscroll", Nothing),
        "--filepath-word" => ("--filepath-word", Nothing),
        "--no-filepath-word" => ("--no-filepath-word", Nothing),
        "--no-info-command" => ("--no-info-command", Nothing),
        "--no-info" => ("--no-info", Nothing),
        "--no-spinner" => ("--no-spinner", Nothing),
        "--inline-info" => ("--inline-info", Nothing),
        "--no-inline-info" => ("--no-inline-info", Nothing),
        "--no-separator" => ("--no-separator", Nothing),
        "--no-scrollbar" => ("--no-scrollbar", Nothing),
        "-1" | "--select-1" => ("--select-1", Nothing),
        "+1" | "--no-select-1" => ("--no-select-1", Nothing),
        "-0" | "--exit-0" => ("--exit-0", Nothing),
        "+0" | "--no-exit-0" => ("--no-exit-0", Nothing),
        "--read0" => ("--read0", Nothing),
        "--no-read0" => ("--no-read0", Nothing),
        "--print0" => ("--print0", Nothing),
        "--no-print0" => ("--no-print0", Nothing),
        "--print-query" => ("--print-query", Nothing),
        "--no-print-query" => ("--no-print-query", Nothing),
        "--sync" => ("--sync", Nothing),
        "--no-sync" | "--async" => ("--no-sync", Nothing),
        "--no-history" => ("--no-history", Nothing),
        "--no-header" => ("--no-header", Nothing),
        "--no-header-lines" => ("--no-header-lines", Nothing),
        "--no-footer" => ("--no-footer", Nothing),
        "--header-first" => ("--header-first", Nothing),
        "--no-header-first" => ("--no-header-first", Nothing),
        "--no-gap" => ("--no-gap", Nothing),
        "--no-gap-line" => ("--no-gap-line", Nothing),
        "--no-preview" => ("--no-preview", Nothing),
        "--no-preview-border" => ("--no-preview-border", Nothing),
        "--no-height" => ("--no-height", Nothing),
        "--no-margin" => ("--no-margin", Nothing),
        "--no-padding" => ("--no-padding", Nothing),
        "--no-border" => ("--no-border", Nothing),
        "--no-list-border" => ("--no-list-border", Nothing),
        "--no-list-label" => ("--no-list-label", Nothing),
        "--no-header-border" => ("--no-header-border", Nothing),
        "--no-header-lines-border" => ("--no-header-lines-border", Nothing),
        "--no-header-label" => ("--no-header-label", Nothing),
        "--no-footer-border" => ("--no-footer-border", Nothing),
        "--no-footer-label" => ("--no-footer-label", Nothing),
        "--no-input-border" => ("--no-input-border", Nothing),
        "--no-input-label" => ("--no-input-label", Nothing),
        "--no-border-label" => ("--no-border-label", Nothing),
        "--no-preview-label" => ("--no-preview-label", Nothing),
        "--unicode" => ("--unicode", Nothing),
        "--no-unicode" => ("--no-unicode", Nothing),
        "--ambidouble" => ("--ambidouble", Nothing),
        "--no-ambidouble" => ("--no-ambidouble", Nothing),
        "--no-listen" | "--no-listen-unsafe" => ("--no-listen", Nothing),
        "--clear" => ("--clear", Nothing),
        "--no-clear" => ("--no-clear", Nothing),
        // Optional string arguments.
        "--tmux" | "--popup" => ("--tmux", OptString),
        "--color" => ("--color", OptString),
        "--wrap" => ("--wrap", OptString),
        "--scrollbar" => ("--scrollbar", OptString),
        "--gap-line" => ("--gap-line", OptString),
        "--preview-border" => ("--preview-border", OptString),
        "--border" => ("--border", OptString),
        "--list-border" => ("--list-border", OptString),
        "--header-border" => ("--header-border", OptString),
        "--header-lines-border" => ("--header-lines-border", OptString),
        "--footer-border" => ("--footer-border", OptString),
        "--input-border" => ("--input-border", OptString),
        "--listen" => ("--listen", OptString),
        "--listen-unsafe" => ("--listen-unsafe", OptString),
        // Optional numeric arguments.
        "-s" | "--sort" => ("--sort", OptNumeric),
        "-m" | "--multi" => ("--multi", OptNumeric),
        "--gap" => ("--gap", OptNumeric),
        // Walker roots (one or more dirs).
        "--walker-root" => ("--walker-root", Dirs),
        // Required value arguments (left out: `--proxy-script` and `--profile-*`).
        "-q" | "--query" => ("--query", Value),
        "-f" | "--filter" => ("--filter", Value),
        "--tty-default" => ("--tty-default", Value),
        "--algo" => ("--algo", Value),
        "--scheme" => ("--scheme", Value),
        "--expect" => ("--expect", Value),
        "--tiebreak" => ("--tiebreak", Value),
        "--bind" => ("--bind", Value),
        "--toggle-sort" => ("--toggle-sort", Value),
        "-d" | "--delimiter" => ("--delimiter", Value),
        "-n" | "--nth" => ("--nth", Value),
        "--freeze-left" => ("--freeze-left", Value),
        "--freeze-right" => ("--freeze-right", Value),
        "--with-nth" => ("--with-nth", Value),
        "--accept-nth" => ("--accept-nth", Value),
        "--id-nth" => ("--id-nth", Value),
        "--tail" => ("--tail", Value),
        "--wrap-sign" => ("--wrap-sign", Value),
        "--hscroll-off" => ("--hscroll-off", Value),
        "--scroll-off" => ("--scroll-off", Value),
        "--info" => ("--info", Value),
        "--info-command" => ("--info-command", Value),
        "--spinner" => ("--spinner", Value),
        "--separator" => ("--separator", Value),
        "--ghost" => ("--ghost", Value),
        "--jump-labels" => ("--jump-labels", Value),
        "--prompt" => ("--prompt", Value),
        "--gutter" => ("--gutter", Value),
        "--gutter-raw" => ("--gutter-raw", Value),
        "--pointer" => ("--pointer", Value),
        "--marker" => ("--marker", Value),
        "--marker-multi-line" => ("--marker-multi-line", Value),
        "--history" => ("--history", Value),
        "--history-size" => ("--history-size", Value),
        "--header" => ("--header", Value),
        "--header-lines" => ("--header-lines", Value),
        "--footer" => ("--footer", Value),
        "--ellipsis" => ("--ellipsis", Value),
        "--preview" => ("--preview", Value),
        "--preview-window" => ("--preview-window", Value),
        "--preview-wrap-sign" => ("--preview-wrap-sign", Value),
        "--layout" => ("--layout", Value),
        "--height" => ("--height", Value),
        "--min-height" => ("--min-height", Value),
        "--list-label" => ("--list-label", Value),
        "--list-label-pos" => ("--list-label-pos", Value),
        "--header-label" => ("--header-label", Value),
        "--header-label-pos" => ("--header-label-pos", Value),
        "--footer-label" => ("--footer-label", Value),
        "--footer-label-pos" => ("--footer-label-pos", Value),
        "--input-label" => ("--input-label", Value),
        "--input-label-pos" => ("--input-label-pos", Value),
        "--border-label" => ("--border-label", Value),
        "--border-label-pos" => ("--border-label-pos", Value),
        "--preview-label" => ("--preview-label", Value),
        "--preview-label-pos" => ("--preview-label-pos", Value),
        "--style" => ("--style", Value),
        "--margin" => ("--margin", Value),
        "--padding" => ("--padding", Value),
        "--tabstop" => ("--tabstop", Value),
        "--with-shell" => ("--with-shell", Value),
        "--walker" => ("--walker", Value),
        "--walker-skip" => ("--walker-skip", Value),
        "--threads" => ("--threads", Value),
        "--bench" => ("--bench", Value),
        _ => return None,
    };
    Some(entry)
}

struct FzfParsed {
    flags: Vec<(&'static str, Option<Word>)>,
    walker_roots: Vec<Word>,
}

/// Parse `fzf` arguments the way `fzf` 0.67.0 does (`src/options.go`): no short clusters,
/// `--` is ignored (no positional operands), `--opt=v` / `--opt v`, attached short values
/// only for `-q`, `-f`, `-d`, `-n`, `-s`, `-m`, and `+` negations.
fn parse_fzf(words: &[Word]) -> Option<FzfParsed> {
    let mut flags: Vec<(&'static str, Option<Word>)> = Vec::new();
    let mut walker_roots: Vec<Word> = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        i += 1;
        let t = w.text.as_str();
        if t == "--" {
            // `fzf` ignores `--` and keeps parsing subsequent words as options.
            continue;
        }
        if t.starts_with("--") {
            let (name, attached) = match t.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (t, None),
            };
            let (canonical, takes) = fzf_lookup(name)?;
            match (takes, attached) {
                (FzfTakes::Nothing, Some(_)) => return None,
                (FzfTakes::Nothing, None) => flags.push((canonical, None)),
                (FzfTakes::Value, Some(v)) => {
                    flags.push((canonical, Some(attached_value(w, v)?)));
                }
                (FzfTakes::Value, None) => {
                    flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                }
                (FzfTakes::OptString, Some(v)) => {
                    flags.push((canonical, Some(attached_value(w, v)?)));
                }
                (FzfTakes::OptString, None) => {
                    if let Some(next) = words.get(i) {
                        if next.dynamic {
                            // Can't tell whether the runtime value starts with `-`/`+`.
                            return None;
                        }
                        if !next.text.starts_with(['-', '+']) {
                            flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                        } else {
                            flags.push((canonical, None));
                        }
                    } else {
                        flags.push((canonical, None));
                    }
                }
                (FzfTakes::OptNumeric, Some(v)) => {
                    let av = attached_value(w, v)?;
                    if canonical != "--sort"
                        && !av.dynamic
                        && (av.text.is_empty() || !av.text.bytes().all(|b| b.is_ascii_digit()))
                    {
                        return None;
                    }
                    flags.push((canonical, Some(av)));
                }
                (FzfTakes::OptNumeric, None) => {
                    if let Some(next) = words.get(i) {
                        if next.dynamic {
                            return None;
                        }
                        if next.text.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                            flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                        } else {
                            flags.push((canonical, None));
                        }
                    } else {
                        flags.push((canonical, None));
                    }
                }
                (FzfTakes::Dirs, attached) => {
                    walker_roots.clear();
                    if let Some(v) = attached {
                        walker_roots.push(attached_value(w, v)?);
                    }
                    while let Some(next) = words.get(i) {
                        if next.text.starts_with(['-', '+']) {
                            break;
                        }
                        walker_roots.push(next.clone());
                        i += 1;
                    }
                    if walker_roots.is_empty() {
                        return None;
                    }
                    flags.push((canonical, None));
                }
            }
            continue;
        }
        // Short option (exact match) or attached short value (`-qfoo`, `-m5`, `-d:`).
        if let Some((canonical, takes)) = fzf_lookup(t) {
            match takes {
                FzfTakes::Nothing => flags.push((canonical, None)),
                FzfTakes::Value => {
                    flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                }
                FzfTakes::OptNumeric => {
                    if let Some(next) = words.get(i) {
                        if next.dynamic {
                            return None;
                        }
                        if next.text.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                            flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                        } else {
                            flags.push((canonical, None));
                        }
                    } else {
                        flags.push((canonical, None));
                    }
                }
                FzfTakes::OptString | FzfTakes::Dirs => return None,
            }
            continue;
        }
        // Attached short value: `fzf`'s `default:` case only accepts `-q`, `-f`, `-d`, `-n`, `-s`, `-m`.
        let attached_short = [
            ("-q", "--query"),
            ("-f", "--filter"),
            ("-d", "--delimiter"),
            ("-n", "--nth"),
            ("-s", "--sort"),
            ("-m", "--multi"),
        ]
        .into_iter()
        .find_map(|(pfx, canon)| {
            t.strip_prefix(pfx)
                .filter(|rest| !rest.is_empty())
                .map(|rest| (canon, rest))
        });
        let (canonical, rest) = attached_short?;
        let av = attached_value(w, rest)?;
        if canonical == "--multi" && !av.dynamic && !av.text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        flags.push((canonical, Some(av)));
    }
    Some(FzfParsed {
        flags,
        walker_roots,
    })
}

/// Last value of `on` in `flags`, unless one of `off` appears after it.
fn fzf_last_value<'a>(
    flags: &'a [(&'static str, Option<Word>)],
    on: &str,
    off: &[&str],
) -> Option<&'a Word> {
    let (f, v) = flags
        .iter()
        .rev()
        .find(|(f, _)| *f == on || off.contains(f))?;
    if *f == on { v.as_ref() } else { None }
}

fn fzf_last_on(flags: &[(&'static str, Option<Word>)], on: &[&str], off: &[&str]) -> bool {
    flags
        .iter()
        .rev()
        .find(|(f, _)| on.contains(f) || off.contains(f))
        .is_some_and(|(f, _)| on.contains(f))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BindKind {
    Safe,
    RunsCode,
    Unknown,
}

fn fzf_exec_action(name: &str) -> bool {
    matches!(
        name,
        "execute"
            | "execute-silent"
            | "execute-multi"
            | "become"
            | "reload"
            | "reload-sync"
            | "preview"
            | "change-preview"
            | "change-info-command"
            | "transform"
            | "bg-transform"
    ) || name.starts_with("transform-")
        || name.starts_with("bg-transform-")
}

fn fzf_safe_arg_action(name: &str) -> bool {
    matches!(
        name,
        "unbind"
            | "rebind"
            | "toggle-bind"
            | "change-header"
            | "change-header-lines"
            | "change-footer"
            | "change-list-label"
            | "change-border-label"
            | "change-preview-label"
            | "change-input-label"
            | "change-header-label"
            | "change-footer-label"
            | "change-ghost"
            | "change-pointer"
            | "change-preview-window"
            | "change-prompt"
            | "change-query"
            | "change-multi"
            | "change-nth"
            | "change-with-nth"
            | "pos"
            | "print"
            | "put"
            | "trigger"
            | "search"
    )
}

fn fzf_safe_plain_action(name: &str) -> bool {
    matches!(
        name,
        "ignore"
            | "beginning-of-line"
            | "abort"
            | "accept"
            | "accept-non-empty"
            | "accept-or-print-query"
            | "print-query"
            | "refresh-preview"
            | "replace-query"
            | "backward-char"
            | "backward-delete-char"
            | "backward-delete-char/eof"
            | "backward-word"
            | "backward-subword"
            | "clear-screen"
            | "delete-char"
            | "delete-char/eof"
            | "deselect"
            | "end-of-line"
            | "cancel"
            | "clear-query"
            | "clear-multi"
            | "clear-selection"
            | "forward-char"
            | "forward-word"
            | "forward-subword"
            | "jump"
            | "jump-accept"
            | "kill-line"
            | "kill-word"
            | "kill-subword"
            | "unix-line-discard"
            | "line-discard"
            | "unix-word-rubout"
            | "word-rubout"
            | "yank"
            | "backward-kill-word"
            | "backward-kill-subword"
            | "toggle-down"
            | "toggle-up"
            | "toggle-in"
            | "toggle-out"
            | "toggle-all"
            | "toggle-search"
            | "toggle-track"
            | "toggle-track-current"
            | "toggle-input"
            | "hide-input"
            | "show-input"
            | "toggle-header"
            | "toggle-wrap"
            | "toggle-wrap-word"
            | "toggle-zoom"
            | "toggle-multi-line"
            | "toggle-hscroll"
            | "toggle-raw"
            | "enable-raw"
            | "disable-raw"
            | "show-header"
            | "hide-header"
            | "track"
            | "track-current"
            | "untrack-current"
            | "select"
            | "select-all"
            | "deselect-all"
            | "close"
            | "toggle"
            | "down"
            | "down-match"
            | "up"
            | "up-match"
            | "first"
            | "top"
            | "last"
            | "best"
            | "page-up"
            | "page-down"
            | "half-page-up"
            | "half-page-down"
            | "prev-history"
            | "previous-history"
            | "next-history"
            | "up-selected"
            | "prev-selected"
            | "down-selected"
            | "next-selected"
            | "show-preview"
            | "hide-preview"
            | "toggle-preview"
            | "toggle-preview-wrap"
            | "toggle-preview-wrap-word"
            | "toggle-sort"
            | "offset-up"
            | "offset-down"
            | "offset-middle"
            | "preview-top"
            | "preview-bottom"
            | "preview-up"
            | "preview-down"
            | "preview-page-up"
            | "preview-page-down"
            | "preview-half-page-up"
            | "preview-half-page-down"
            | "enable-search"
            | "disable-search"
            | "put"
            | "wait"
            | "bell"
            | "exclude"
            | "exclude-multi"
            | "bg-cancel"
            | "change-multi"
    )
}

/// Classify a `--bind` specification string into pure UI (`Safe`), command-running
/// (`RunsCode`), or unparseable/unrecognized (`Unknown`).
fn classify_fzf_bind(spec: &str) -> BindKind {
    let bytes = spec.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut runs_code = false;
    let mut saw_binding = false;
    while i < len {
        // Parse key name(s) separated by `,` until `:`.
        // Handle literal `,`, `:`, `+` as key names (`::`, `,:`, `+:`).
        let key_start = i;
        while i < len {
            if bytes[i] == b':' {
                if i == key_start && bytes.get(i + 1) == Some(&b':') {
                    // Key is `:` followed by separator `:`.
                    i += 1;
                }
                break;
            }
            if bytes[i] == b',' {
                if i == key_start && matches!(bytes.get(i + 1), Some(b':') | Some(b',')) {
                    // Key is `,`.
                    i += 1;
                    continue;
                }
                // Multiple keys sharing the same action list (`k1,k2:action`).
                i += 1;
                continue;
            }
            i += 1;
        }
        if i >= len || i == key_start || bytes[i] != b':' {
            return BindKind::Unknown;
        }
        i += 1; // skip ':'
        saw_binding = true;

        // Parse `+`-separated actions up to `,` or end of string.
        let mut first_action = true;
        loop {
            let name_start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'/' | b'_'))
            {
                i += 1;
            }
            let raw_name = &spec[name_start..i];
            let name = raw_name.to_ascii_lowercase();
            // Leading empty action (`ctrl-a:+down`) preserves previous actions.
            if name.is_empty() && first_action && bytes.get(i) == Some(&b'+') {
                first_action = false;
                i += 1;
                continue;
            }
            first_action = false;
            if name.is_empty() {
                return BindKind::Unknown;
            }
            let has_delim = i < len && !matches!(bytes[i], b'+' | b',');
            if has_delim {
                let open = bytes[i];
                let close = match open {
                    b':' => {
                        // Colon syntax takes the entire remainder of the `--bind` string.
                        if fzf_exec_action(&name) {
                            runs_code = true;
                        } else if !fzf_safe_arg_action(&name) {
                            return BindKind::Unknown;
                        }
                        return if runs_code {
                            BindKind::RunsCode
                        } else {
                            BindKind::Safe
                        };
                    }
                    b'(' => b')',
                    b'[' => b']',
                    b'{' => b'}',
                    b'<' => b'>',
                    b'~' | b'!' | b'@' | b'#' | b'$' | b'%' | b'^' | b'&' | b'*' | b';' | b'/'
                    | b'|' => open,
                    _ => return BindKind::Unknown,
                };
                if fzf_exec_action(&name) {
                    runs_code = true;
                } else if !fzf_safe_arg_action(&name) {
                    return BindKind::Unknown;
                }
                i += 1; // skip opening delimiter
                // Match `fzf`'s `maskActionContents`: closing delimiter followed by `+`, `,`, or end.
                let mut found = false;
                while i < len {
                    if bytes[i] == close
                        && matches!(bytes.get(i + 1), None | Some(b'+') | Some(b','))
                    {
                        i += 1; // consume closing delimiter
                        found = true;
                        break;
                    }
                    i += 1;
                }
                if !found {
                    return BindKind::Unknown;
                }
            } else if !fzf_safe_plain_action(&name) {
                return BindKind::Unknown;
            }
            match bytes.get(i) {
                Some(b'+') => i += 1,
                Some(b',') => {
                    i += 1;
                    break;
                }
                None => break,
                _ => return BindKind::Unknown,
            }
        }
    }
    if !saw_binding {
        return BindKind::Unknown;
    }
    if runs_code {
        BindKind::RunsCode
    } else {
        BindKind::Safe
    }
}

pub(super) fn fzf(cx: &Cx) -> Option<Operation> {
    if env_set(cx, FZF_ENV) || cx.io.args_from_stdin {
        return None;
    }
    let a = parse_fzf(cx.args)?;

    // Reject placeholders in non-path option values.
    for (f, v) in &a.flags {
        if let Some(v) = v
            && *f != "--history"
            && has_placeholder(cx, v)
        {
            return None;
        }
    }

    // Exiting modes (last one wins, validated after all options).
    if let Some((mode, _)) = a.flags.iter().rev().find(|(f, _)| {
        matches!(
            *f,
            "--help" | "--version" | "--man" | "--bash" | "--zsh" | "--fish" | "--nushell"
        )
    }) {
        return Some(match *mode {
            "--help" => help_op("fzf"),
            "--version" => version_op("fzf"),
            "--man" => printed("show the man page of `fzf`".into(), "man"),
            "--bash" => printed("print the bash integration script of `fzf`".into(), "print"),
            "--zsh" => printed("print the zsh integration script of `fzf`".into(), "print"),
            "--fish" => printed("print the fish integration script of `fzf`".into(), "print"),
            _ => printed(
                "print the nushell integration script of `fzf`".into(),
                "print",
            ),
        });
    }

    // Active HTTP/Unix-socket server (and `--listen-unsafe` allows remote execution): unknown.
    if fzf_last_on(&a.flags, &["--listen", "--listen-unsafe"], &["--no-listen"]) {
        return None;
    }

    // Check command-running options: `--preview`, `--info-command`, `--bind`.
    let preview = fzf_last_value(&a.flags, "--preview", &["--no-preview"]);
    let info_cmd = fzf_last_value(&a.flags, "--info-command", &["--no-info-command"]);
    let mut bind_runs_code = false;
    for (f, v) in &a.flags {
        if *f != "--bind" {
            continue;
        }
        let v = v.as_ref()?;
        if v.dynamic {
            bind_runs_code = true;
            continue;
        }
        match classify_fzf_bind(&v.text) {
            BindKind::Safe => {}
            BindKind::RunsCode => bind_runs_code = true,
            BindKind::Unknown => return None,
        }
    }
    let runs_code = preview.is_some() || info_cmd.is_some() || bind_runs_code;

    let filter = fzf_last_value(&a.flags, "--filter", &[]);
    let query = fzf_last_value(&a.flags, "--query", &[]);
    let history = fzf_last_value(&a.flags, "--history", &["--no-history"]);
    let multi = fzf_last_on(&a.flags, &["--multi"], &["--no-multi"]);
    let force_tty = fzf_last_on(&a.flags, &["--force-tty-in"], &["--no-force-tty-in"]);

    // Inputs: stdin when piped/redirected (unless `--force-tty-in`), otherwise walker roots
    // or the current folder; plus `--history` (both read and written).
    let reads_stdin = !force_tty && !matches!(cx.io.stdin, Stdin::Terminal);
    let mut inputs = Vec::new();
    let mut outputs = vec![Target::Stdout];
    if reads_stdin {
        inputs.push(cx.stdin_target());
    }
    if !a.walker_roots.is_empty() {
        for r in &a.walker_roots {
            inputs.push(cx.target(r));
        }
    } else if !reads_stdin {
        inputs.push(cx.target(&here_word(cx)));
    }
    if let Some(h) = history {
        let t = cx.target(h);
        inputs.push(t.clone());
        outputs.push(t);
    }

    let where_walk = if !a.walker_roots.is_empty() {
        list(a.walker_roots.iter().map(|w| cx.show(w)).collect())
    } else {
        cx.here()
    };

    let mut phrase = if let Some(f) = filter {
        if reads_stdin {
            format!("fuzzy-filter input for {}", q(&f.text))
        } else {
            format!("fuzzy-filter files under {where_walk} for {}", q(&f.text))
        }
    } else if reads_stdin {
        match &cx.io.stdin {
            Stdin::File(f) => format!("fuzzy-filter {} interactively", f.text),
            _ => "fuzzy-filter input interactively".to_string(),
        }
    } else {
        format!("fuzzy-find files under {where_walk} interactively")
    };

    let mut notes = Vec::new();
    if filter.is_none()
        && let Some(q_word) = query
    {
        notes.push(format!("initial query {}", q(&q_word.text)));
    }
    if multi {
        notes.push("multi-select".into());
    }
    if fzf_last_on(&a.flags, &["--exact"], &["--no-exact"]) {
        notes.push("exact match".into());
    }
    if bind_runs_code {
        notes.push("with bindings that run commands".into());
    }
    if !notes.is_empty() {
        phrase.push_str(&format!(" ({})", notes.join(", ")));
    }
    if let Some(p) = preview {
        phrase.push_str(&format!(", previewing with {}", q(&p.text)));
    }
    if let Some(ic) = info_cmd {
        phrase.push_str(&format!(", running {} for info", q(&ic.text)));
    }

    let category = if runs_code {
        Category::RunCode
    } else if reads_stdin || filter.is_some() {
        Category::Transform
    } else {
        Category::Find
    };
    let short = if runs_code {
        "fzf (runs commands)"
    } else if filter.is_some() {
        "fuzzy-filter"
    } else {
        "fzf"
    };
    Some(op(category, &phrase, short).inputs(inputs).outputs(outputs))
}

// ------------------------------------------------------------------ typos

/// Options of `typos` (`crate-ci/typos` `crates/typos-cli/src/bin/typos-cli/args.rs`).
const TYPOS: &str = "--file-list= -j|--threads= --sort --force-exclude -c|--config= --isolated \
    --exclude= --hidden --no-hidden --no-ignore --ignore --no-ignore-dot --ignore-dot \
    --no-ignore-global --ignore-global --no-ignore-parent --ignore-parent --no-ignore-vcs \
    --ignore-vcs --binary --no-binary --no-check-filenames --check-filenames --no-check-files \
    --check-files --unicode --no-unicode --locale= --diff -w|--write-changes --files \
    --file-types --highlight-identifiers --identifiers --highlight-words --words --dump-config= \
    --type-list --format= --color= -v|--verbose -q|--quiet -h|--help -V|--version";

const TYPOS_MODES: &[&str] = &[
    "--diff",
    "--write-changes",
    "--files",
    "--file-types",
    "--highlight-identifiers",
    "--identifiers",
    "--highlight-words",
    "--words",
    "--dump-config",
    "--type-list",
];

pub(super) fn typos(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, TYPOS)?;
    if let Some(o) = a.special("typos") {
        return Some(o);
    }
    // Mutually exclusive mode group in clap.
    let mode_count = a
        .flags
        .iter()
        .filter(|(f, _)| TYPOS_MODES.contains(f))
        .count();
    if mode_count > 1 {
        return None;
    }
    // Validate static `--format` and `--color` values and reject placeholders in non-path options.
    if let Some(fmt) = a.value("--format") {
        if has_placeholder(cx, fmt) {
            return None;
        }
        if !fmt.dynamic
            && !matches!(
                fmt.text.to_ascii_lowercase().as_str(),
                "silent" | "brief" | "long" | "json" | "sarif"
            )
        {
            return None;
        }
    }
    if let Some(c) = a.value("--color") {
        if has_placeholder(cx, c) {
            return None;
        }
        if !c.dynamic && !matches!(c.text.as_str(), "auto" | "always" | "never") {
            return None;
        }
    }
    for name in ["--threads", "--locale", "--exclude"] {
        if a.values(name).iter().any(|w| has_placeholder(cx, w)) {
            return None;
        }
    }

    let file_list = a.value("--file-list");
    // `--file-list` conflicts with positional paths and xargs-appended paths.
    if file_list.is_some() && (!a.operands.is_empty() || cx.io.args_from_stdin) {
        return None;
    }

    let mut inputs: Vec<Target> = a.values("--config").iter().map(|w| cx.target(w)).collect();

    if a.has(&["--type-list"]) {
        if cx.io.args_from_stdin {
            return None;
        }
        return Some(
            printed("list the file types supported by `typos`".into(), "print").inputs(inputs),
        );
    }
    if let Some(dump) = a.value("--dump-config") {
        if cx.io.args_from_stdin {
            return None;
        }
        if !dump.dynamic && dump.text == "-" {
            return Some(
                printed("print the resolved `typos` config".into(), "print").inputs(inputs),
            );
        }
        return Some(
            op(
                Category::Write,
                &format!("write the resolved `typos` config to {}", cx.show(dump)),
                "dump config",
            )
            .inputs(inputs)
            .outputs(vec![cx.target(dump)]),
        );
    }

    let is_stdin = file_list.is_none()
        && !cx.io.args_from_stdin
        && a.operands.len() == 1
        && !a.operands[0].dynamic
        && a.operands[0].text == "-";
    let has_mixed_dash = file_list.is_none()
        && a.operands.len() > 1
        && a.operands.iter().any(|w| !w.dynamic && w.text == "-");

    let (what, source_targets) = if let Some(fl) = file_list {
        if !fl.dynamic && fl.text == "-" {
            (
                "the files listed in the input".to_string(),
                vec![cx.stdin_target()],
            )
        } else {
            (
                format!("the files listed in {}", cx.show(fl)),
                vec![cx.target(fl)],
            )
        }
    } else if is_stdin {
        ("the input".to_string(), vec![cx.stdin_target()])
    } else {
        let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
        (what, files_or_here(cx, &a.operands))
    };
    inputs.extend(source_targets.iter().cloned());

    if a.has(&["--write-changes"]) {
        if is_stdin {
            return Some(
                op(Category::Transform, "fix typos in the input", "fix typos")
                    .inputs(inputs)
                    .outputs(vec![Target::Stdout]),
            );
        }
        if has_mixed_dash {
            return None;
        }
        let outputs = if file_list.is_some() {
            // File paths come from inside the list file at runtime.
            Vec::new()
        } else {
            source_targets
        };
        return Some(
            op(Category::Edit, &format!("fix typos in {what}"), "fix typos")
                .inputs(inputs)
                .outputs(outputs),
        );
    }
    if a.has(&["--diff"]) {
        return Some(
            op(
                Category::Other,
                &format!("show a diff of typo fixes in {what}"),
                "check typos",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&["--files"]) {
        return Some(
            op(
                Category::Find,
                &format!("list files `typos` would check in {what}"),
                "list files",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&["--file-types"]) {
        return Some(
            op(
                Category::Find,
                &format!("list file types `typos` detects in {what}"),
                "list file types",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&[
        "--identifiers",
        "--words",
        "--highlight-identifiers",
        "--highlight-words",
    ]) {
        return Some(
            op(
                Category::Read,
                &format!("inspect tokens checked by `typos` in {what}"),
                "inspect tokens",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }

    Some(
        op(
            Category::Other,
            &format!("check {what} for typos"),
            "check typos",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ taplo

/// Global options of `taplo` (`tamasfe/taplo` `crates/taplo-cli/src/args.rs`).
const TAPLO_GLOBAL: &str = "--colors= --verbose --log-spans -h|--help -V|--version";
const TAPLO_FMT: &str = "--colors= --verbose --log-spans -c|--config= --cache-path= \
    --no-auto-config -o|--option= -f|--force --check --diff --stdin-filepath= -h|--help";
const TAPLO_LINT: &str = "--colors= --verbose --log-spans -c|--config= --cache-path= \
    --no-auto-config --schema= --schema-catalog= --default-schema-catalogs --no-schema -h|--help";
const TAPLO_GET: &str = "--colors= --verbose --log-spans -o|--output-format= -s|--strip-newline \
    -f|--file-path= --separator= -h|--help";
const TAPLO_PLAIN: &str = "--colors= --verbose --log-spans -h|--help";
const TAPLO_LSP_TCP: &str = "--colors= --verbose --log-spans -c|--config= --cache-path= \
    --no-auto-config --address= -h|--help";
const TAPLO_LSP_STDIO: &str =
    "--colors= --verbose --log-spans -c|--config= --cache-path= --no-auto-config -h|--help";

pub(super) fn taplo(cx: &Cx) -> Option<Operation> {
    if env_set(cx, &["TAPLO_CONFIG"]) {
        return None;
    }
    let i = first_operand(cx.args, TAPLO_GLOBAL)?;
    let global = clap(cx.args.get(..i)?, TAPLO_GLOBAL)?;
    if let Some(o) = global.special("taplo") {
        return Some(o);
    }
    if let Some(c) = global.value("--colors")
        && (has_placeholder(cx, c)
            || (!c.dynamic && !matches!(c.text.as_str(), "auto" | "always" | "never")))
    {
        return None;
    }
    let sub = cx.args.get(i)?;
    if sub.dynamic || may_split(sub) || has_placeholder(cx, sub) {
        return None;
    }
    let rest = cx.args.get(i + 1..).unwrap_or_default();
    match sub.text.as_str() {
        "fmt" | "format" => taplo_fmt(cx, rest),
        "lint" | "check" | "validate" => taplo_lint(cx, rest),
        "get" => taplo_get(cx, rest),
        "config" | "cfg" => taplo_config(cx, rest),
        "completions" => {
            if cx.io.args_from_stdin {
                return None;
            }
            let a = clap(rest, TAPLO_PLAIN)?;
            if a.has(&["--help"]) {
                return Some(help_op("taplo completions"));
            }
            let [shell] = a.operands.as_slice() else {
                return None;
            };
            if shell.dynamic || may_split(shell) || has_placeholder(cx, shell) {
                return None;
            }
            Some(printed(
                format!("print the {} completion script of `taplo`", shell.text),
                "print",
            ))
        }
        "lsp" => taplo_lsp(cx, rest),
        _ => None,
    }
}

fn taplo_colors_ok(cx: &Cx, a: &Parsed) -> bool {
    a.value("--colors").is_none_or(|c| {
        !has_placeholder(cx, c)
            && (c.dynamic || matches!(c.text.as_str(), "auto" | "always" | "never"))
    })
}

fn taplo_fmt(cx: &Cx, words: &[Word]) -> Option<Operation> {
    let a = clap(words, TAPLO_FMT)?;
    if a.has(&["--help"]) {
        return Some(help_op("taplo fmt"));
    }
    if !taplo_colors_ok(cx, &a)
        || a.values("--option").iter().any(|w| has_placeholder(cx, w))
        || a.value("--stdin-filepath")
            .is_some_and(|w| has_placeholder(cx, w))
    {
        return None;
    }
    let mut inputs: Vec<Target> = a.values("--config").iter().map(|w| cx.target(w)).collect();
    let stdin = !cx.io.args_from_stdin
        && a.operands.len() == 1
        && !a.operands[0].dynamic
        && a.operands[0].text == "-";
    let check = a.has(&["--check"]);
    let diff = a.has(&["--diff"]);

    if stdin {
        inputs.push(cx.stdin_target());
        return Some(if check {
            op(
                Category::Other,
                "check formatting of TOML from the input",
                "check TOML",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout])
        } else {
            op(
                Category::Transform,
                "format TOML from the input",
                "format TOML",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout])
        });
    }

    let targets = files_or_here(cx, &a.operands);
    inputs.extend(targets.iter().cloned());
    let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
    if check {
        let phrase = if diff {
            format!("check TOML formatting in {what} (showing diff)")
        } else {
            format!("check TOML formatting in {what}")
        };
        return Some(
            op(Category::Other, &phrase, "check TOML")
                .inputs(inputs)
                .outputs(vec![Target::Stdout]),
        );
    }
    Some(
        op(
            Category::Edit,
            &format!("format TOML in {what}"),
            "format TOML",
        )
        .inputs(inputs)
        .outputs(targets),
    )
}

fn taplo_lint(cx: &Cx, words: &[Word]) -> Option<Operation> {
    let a = clap(words, TAPLO_LINT)?;
    if a.has(&["--help"]) {
        return Some(help_op("taplo lint"));
    }
    if !taplo_colors_ok(cx, &a) {
        return None;
    }
    let mut inputs: Vec<Target> = a.values("--config").iter().map(|w| cx.target(w)).collect();
    for s in a.values("--schema") {
        if has_placeholder(cx, s) {
            return None;
        }
        if is_http_url(&s.text) {
            inputs.push(Target::Url {
                url: s.text.clone(),
            });
        }
    }
    let stdin = !cx.io.args_from_stdin
        && a.operands.len() == 1
        && !a.operands[0].dynamic
        && a.operands[0].text == "-";
    if stdin {
        inputs.push(cx.stdin_target());
        return Some(
            op(Category::Other, "lint TOML from the input", "lint TOML")
                .inputs(inputs)
                .outputs(vec![Target::Stdout]),
        );
    }
    inputs.extend(files_or_here(cx, &a.operands));
    let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
    Some(
        op(
            Category::Other,
            &format!("lint TOML in {what}"),
            "lint TOML",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

fn taplo_get(cx: &Cx, words: &[Word]) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = clap(words, TAPLO_GET)?;
    if a.has(&["--help"]) {
        return Some(help_op("taplo get"));
    }
    if !taplo_colors_ok(cx, &a) || a.operands.len() > 1 {
        return None;
    }
    let fmt = a.value("--output-format");
    if let Some(f) = fmt {
        if has_placeholder(cx, f) {
            return None;
        }
        if !f.dynamic && !matches!(f.text.as_str(), "value" | "json" | "toml") {
            return None;
        }
    }
    if a.value("--separator")
        .is_some_and(|s| has_placeholder(cx, s))
    {
        return None;
    }
    let pattern = a.operands.first().copied();
    if pattern.is_some_and(|p| may_split(p) || has_placeholder(cx, p)) {
        return None;
    }
    let file = a.value("--file-path");
    let inputs = match file {
        Some(f) => vec![cx.target(f)],
        None => vec![cx.stdin_target()],
    };
    let note = match fmt.map(|f| f.text.as_str()) {
        Some("json") => " (as JSON)",
        Some("toml") => " (as TOML)",
        _ => "",
    };
    let (phrase, short) = match (file, pattern) {
        (Some(f), Some(p)) => (
            format!("query TOML in {}: {}{note}", cx.show(f), q(&p.text)),
            format!("query {}", q(&p.text)),
        ),
        (None, Some(p)) => (
            format!("query TOML: {}{note}", q(&p.text)),
            format!("query {}", q(&p.text)),
        ),
        (Some(f), None) => (
            format!("read TOML from {}{note}", cx.show(f)),
            "read TOML".to_string(),
        ),
        (None, None) => (
            format!("read TOML from the input{note}"),
            "read TOML".to_string(),
        ),
    };
    let mut o = op(Category::Query, &phrase, &short)
        .inputs(inputs)
        .outputs(vec![Target::Stdout]);
    if let Some(p) = pattern {
        o = o.details(Details::Query {
            language: "toml".into(),
            expression: p.text.clone(),
        });
    }
    Some(o)
}

fn taplo_config(cx: &Cx, words: &[Word]) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = clap(words, TAPLO_PLAIN)?;
    if a.has(&["--help"]) {
        return Some(help_op("taplo config"));
    }
    let [sub] = a.operands.as_slice() else {
        return None;
    };
    if sub.dynamic || may_split(sub) || has_placeholder(cx, sub) {
        return None;
    }
    match sub.text.as_str() {
        "default" => Some(printed(
            "print the default `taplo` config".into(),
            "print config",
        )),
        "schema" => Some(printed(
            "print the JSON schema of the `taplo` config".into(),
            "print schema",
        )),
        _ => None,
    }
}

fn taplo_lsp(cx: &Cx, words: &[Word]) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let i = first_operand(words, TAPLO_LSP_STDIO)?;
    let before = clap(words.get(..i)?, TAPLO_LSP_STDIO)?;
    if before.has(&["--help"]) {
        return Some(help_op("taplo lsp"));
    }
    let mode = words.get(i)?;
    if mode.dynamic || may_split(mode) || has_placeholder(cx, mode) {
        return None;
    }
    let tail = words.get(i + 1..).unwrap_or_default();
    let a = match mode.text.as_str() {
        "stdio" => clap(tail, TAPLO_LSP_STDIO)?,
        "tcp" => clap(tail, TAPLO_LSP_TCP)?,
        _ => return None,
    };
    if a.has(&["--help"]) {
        return Some(help_op(&format!("taplo lsp {}", mode.text)));
    }
    if !a.operands.is_empty() {
        return None;
    }
    let mut inputs: Vec<Target> = before
        .values("--config")
        .into_iter()
        .chain(a.values("--config"))
        .map(|w| cx.target(w))
        .collect();
    inputs.dedup();
    Some(op(Category::Other, "start the `taplo` language server", "lsp").inputs(inputs))
}

// ------------------------------------------------------------------ dprint

/// Environment variables that alter `dprint` config discovery or run an editor.
const DPRINT_CONFIG_ENV: &[&str] = &["DPRINT_CONFIG_DIR", "DPRINT_CONFIG_DISCOVERY"];

const DPRINT_GLOBAL: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help -v|-V|--version";

const DPRINT_FMT: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help --stdin-files --includes-override=+ --excludes=+ \
    --excludes-override=+ --allow-node-modules --no-gitignore --incremental=? --stdin= --diff \
    --diff-format= --lines= --staged --dirty --allow-no-files --skip-stable-format \
    --fail-on-change";

const DPRINT_CHECK: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help --stdin-files --includes-override=+ --excludes=+ \
    --excludes-override=+ --allow-node-modules --no-gitignore --incremental=? --allow-no-files \
    --staged --dirty --list-different --json --diff-format= --fail-fast=?";

const DPRINT_INIT: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help -g|--global -y|--yes --preferences \
    --minimum-dependency-age|--minimum-release-age=";

const DPRINT_FILE_PATHS: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help --stdin-files --includes-override=+ --excludes=+ \
    --excludes-override=+ --allow-node-modules --no-gitignore --staged --dirty";

const DPRINT_RESOLVED_CONFIG: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help --file=";

const DPRINT_FORMAT_TIMES: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help --stdin-files --includes-override=+ --excludes=+ \
    --excludes-override=+ --allow-node-modules --no-gitignore --allow-no-files --staged --dirty";

const DPRINT_ADD: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help -g|--global --no-version --package-json --checksum \
    --minimum-dependency-age|--minimum-release-age=";

const DPRINT_INSTALL: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help -g|--global -r|--recursive --no-version --package-json \
    --checksum --minimum-dependency-age|--minimum-release-age=";

const DPRINT_UPDATE: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help -y|--yes --dry-run -g|--global -r|--recursive \
    --minimum-dependency-age|--minimum-release-age=";

const DPRINT_EDIT: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help -g|--global";

const DPRINT_PLAIN: &str = "-c|--config= --config-discovery=? --plugins=+ --reload=? \
    -L|--log-level= --verbose -h|--help";

pub(super) fn dprint(cx: &Cx) -> Option<Operation> {
    if env_set(cx, DPRINT_CONFIG_ENV) {
        return None;
    }
    // `dprint` with no arguments prints help.
    if cx.args.is_empty() && !cx.io.args_from_stdin {
        return Some(help_op("dprint"));
    }
    let i = first_operand(cx.args, DPRINT_GLOBAL)?;
    let global = clap(cx.args.get(..i)?, DPRINT_GLOBAL)?;
    if let Some(o) = global.special("dprint") {
        return Some(o);
    }
    // `--plugins` can run arbitrary process-plugin executables: leave unknown.
    if global.has(&["--plugins"]) {
        return None;
    }
    let sub = cx.args.get(i)?;
    if sub.dynamic || may_split(sub) || has_placeholder(cx, sub) {
        return None;
    }
    let rest = cx.args.get(i + 1..).unwrap_or_default();
    let global_cfgs: Vec<&Word> = global.values("--config");
    match sub.text.as_str() {
        "help" if !cx.io.args_from_stdin => Some(help_op("dprint")),
        "version" if rest.is_empty() && !cx.io.args_from_stdin => Some(version_op("dprint")),
        "fmt" => dprint_fmt(cx, &global_cfgs, rest),
        "check" => dprint_check(cx, &global_cfgs, rest),
        "init" => dprint_init(cx, &global_cfgs, rest),
        "output-file-paths" | "file-paths" => dprint_file_paths(cx, &global_cfgs, rest),
        "output-resolved-config" | "resolved-config" => {
            dprint_resolved_config(cx, &global_cfgs, rest)
        }
        "output-format-times" | "format-times" => dprint_format_times(cx, &global_cfgs, rest),
        "config" => dprint_config(cx, &global_cfgs, rest),
        "add" => dprint_add(cx, &global_cfgs, rest, false),
        "install" => dprint_add(cx, &global_cfgs, rest, true),
        "clear-cache" => {
            if cx.io.args_from_stdin {
                return None;
            }
            let a = clap(rest, DPRINT_PLAIN)?;
            if a.has(&["--help"]) {
                return Some(help_op("dprint clear-cache"));
            }
            if !a.operands.is_empty() || a.has(&["--plugins"]) {
                return None;
            }
            Some(op(
                Category::Delete,
                "clear the `dprint` plugin cache",
                "clear cache",
            ))
        }
        "license" => {
            if cx.io.args_from_stdin {
                return None;
            }
            let a = clap(rest, DPRINT_PLAIN)?;
            if a.has(&["--help"]) {
                return Some(help_op("dprint license"));
            }
            if !a.operands.is_empty() || a.has(&["--plugins"]) {
                return None;
            }
            Some(printed("print the license of `dprint`".into(), "print"))
        }
        "incremental-state" => {
            if cx.io.args_from_stdin {
                return None;
            }
            let a = clap(rest, DPRINT_PLAIN)?;
            if a.has(&["--help"]) {
                return Some(help_op("dprint incremental-state"));
            }
            if !a.operands.is_empty() || a.has(&["--plugins"]) {
                return None;
            }
            Some(
                printed("print the `dprint` incremental cache state".into(), "print")
                    .inputs(dprint_config_inputs(cx, &global_cfgs, &a)),
            )
        }
        "completions" => {
            if cx.io.args_from_stdin {
                return None;
            }
            let a = clap(rest, DPRINT_PLAIN)?;
            if a.has(&["--help"]) {
                return Some(help_op("dprint completions"));
            }
            let [shell] = a.operands.as_slice() else {
                return None;
            };
            if shell.dynamic || may_split(shell) || has_placeholder(cx, shell) {
                return None;
            }
            Some(printed(
                format!("print the {} completion script of `dprint`", shell.text),
                "print",
            ))
        }
        "lsp" => {
            if cx.io.args_from_stdin {
                return None;
            }
            let a = clap(rest, DPRINT_PLAIN)?;
            if a.has(&["--help"]) {
                return Some(help_op("dprint lsp"));
            }
            if !a.operands.is_empty() || a.has(&["--plugins"]) {
                return None;
            }
            Some(
                op(Category::Other, "start the `dprint` language server", "lsp")
                    .inputs(dprint_config_inputs(cx, &global_cfgs, &a)),
            )
        }
        _ => None,
    }
}

fn dprint_config_inputs(cx: &Cx, global_cfgs: &[&Word], a: &Parsed) -> Vec<Target> {
    global_cfgs
        .iter()
        .copied()
        .chain(a.values("--config"))
        .map(|w| {
            if is_http_url(&w.text) {
                Target::Url {
                    url: w.text.clone(),
                }
            } else {
                cx.target(w)
            }
        })
        .collect()
}

fn dprint_common_ok(cx: &Cx, a: &Parsed) -> bool {
    if a.has(&["--plugins"]) {
        return false;
    }
    if let Some(l) = a.value("--log-level")
        && (has_placeholder(cx, l)
            || (!l.dynamic
                && !matches!(
                    l.text.as_str(),
                    "debug" | "info" | "warn" | "error" | "silent"
                )))
    {
        return false;
    }
    if let Some(d) = a.value("--diff-format")
        && (has_placeholder(cx, d)
            || (!d.dynamic && !matches!(d.text.as_str(), "pretty" | "unified")))
    {
        return false;
    }
    if let Some(cd) = a.value("--config-discovery")
        && (has_placeholder(cx, cd)
            || (!cd.dynamic
                && !matches!(
                    cd.text.to_ascii_lowercase().as_str(),
                    "default" | "true" | "1" | "false" | "0" | "global" | "ignore-descendants"
                )))
    {
        return false;
    }
    if let Some(r) = a.value("--reload")
        && (has_placeholder(cx, r)
            || (!r.dynamic
                && !matches!(
                    r.text.to_ascii_lowercase().as_str(),
                    "all" | "config" | "plugins"
                )))
    {
        return false;
    }
    true
}

/// Extract an explicit file path prefix from `dprint fmt --lines [PATH:]RANGE[,RANGE…]`.
fn dprint_lines_path(w: &Word) -> Option<Word> {
    let s = w.text.as_str();
    let is_ranges = |t: &str| {
        !t.is_empty()
            && t.split(',').all(|part| {
                let (a, b) = part.split_once('-').unwrap_or((part, part));
                !a.is_empty()
                    && !b.is_empty()
                    && a.bytes().all(|c| c.is_ascii_digit())
                    && b.bytes().all(|c| c.is_ascii_digit())
            })
    };
    if is_ranges(s) {
        return None;
    }
    for (idx, _) in s.match_indices(':') {
        if idx > 0 && is_ranges(&s[idx + 1..]) {
            return Some(sub_word(w, &s[..idx]));
        }
    }
    None
}

fn dprint_fmt(cx: &Cx, global_cfgs: &[&Word], words: &[Word]) -> Option<Operation> {
    let a = clap(words, DPRINT_FMT)?;
    if a.has(&["--help"]) {
        return Some(help_op("dprint fmt"));
    }
    if !dprint_common_ok(cx, &a) {
        return None;
    }
    if a.has(&["--staged"]) && a.has(&["--dirty"]) {
        return None;
    }
    let stdin_ext = a.value("--stdin");
    let stdin_files = a.has(&["--stdin-files"]);
    if stdin_ext.is_some() && stdin_files {
        return None;
    }
    if (stdin_ext.is_some() || stdin_files) && cx.io.args_from_stdin {
        return None;
    }
    if stdin_files && (!a.operands.is_empty() || a.has(&["--staged", "--dirty"])) {
        return None;
    }
    let mut inputs = dprint_config_inputs(cx, global_cfgs, &a);

    if let Some(ext) = stdin_ext {
        if has_placeholder(cx, ext) {
            return None;
        }
        inputs.push(cx.stdin_target());
        return Some(
            op(
                Category::Transform,
                &format!("format input as {} with `dprint`", q(&ext.text)),
                "format",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    if stdin_files {
        inputs.push(cx.stdin_target());
        return Some(
            op(
                Category::Edit,
                "format the files listed in the input with `dprint`",
                "format",
            )
            .inputs(inputs),
        );
    }

    let mut line_paths: Vec<Word> = Vec::new();
    for l in a.values("--lines") {
        if has_placeholder(cx, l) || l.dynamic {
            return None;
        }
        if let Some(p) = dprint_lines_path(l) {
            line_paths.push(p);
        }
    }
    let mut all_operands: Vec<&Word> = a.operands.clone();
    for p in &line_paths {
        all_operands.push(p);
    }
    let targets = files_or_here(cx, &all_operands);
    inputs.extend(targets.iter().cloned());
    let what = cx.files_phrase(&all_operands).unwrap_or_else(|| cx.here());
    let mut phrase = format!("format {what} with `dprint`");
    if a.has(&["--staged"]) {
        phrase.push_str(" (staged files)");
    } else if a.has(&["--dirty"]) {
        phrase.push_str(" (dirty files)");
    }
    if a.has(&["--diff"]) {
        phrase.push_str(", showing diff");
    }
    Some(
        op(Category::Edit, &phrase, "format")
            .inputs(inputs)
            .outputs(targets),
    )
}

fn dprint_check(cx: &Cx, global_cfgs: &[&Word], words: &[Word]) -> Option<Operation> {
    let a = clap(words, DPRINT_CHECK)?;
    if a.has(&["--help"]) {
        return Some(help_op("dprint check"));
    }
    if !dprint_common_ok(cx, &a) {
        return None;
    }
    if a.has(&["--staged"]) && a.has(&["--dirty"]) {
        return None;
    }
    if a.has(&["--json"]) && a.has(&["--list-different"]) {
        return None;
    }
    let stdin_files = a.has(&["--stdin-files"]);
    if stdin_files && (!a.operands.is_empty() || cx.io.args_from_stdin) {
        return None;
    }
    let mut inputs = dprint_config_inputs(cx, global_cfgs, &a);
    let what = if stdin_files {
        inputs.push(cx.stdin_target());
        "the files listed in the input".to_string()
    } else {
        inputs.extend(files_or_here(cx, &a.operands));
        cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here())
    };
    Some(
        op(
            Category::Other,
            &format!("check formatting of {what} with `dprint`"),
            "check formatting",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

fn dprint_init(cx: &Cx, global_cfgs: &[&Word], words: &[Word]) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = clap(words, DPRINT_INIT)?;
    if a.has(&["--help"]) {
        return Some(help_op("dprint init"));
    }
    if !dprint_common_ok(cx, &a) || !a.operands.is_empty() {
        return None;
    }
    if a.has(&["--preferences"]) {
        if a.has(&["--global", "--yes"]) {
            return None;
        }
        return Some(op(
            Category::Write,
            "configure `dprint` plugin preferences",
            "configure dprint",
        ));
    }
    if a.has(&["--global"]) {
        return Some(op(
            Category::Write,
            "initialize the global `dprint` config",
            "init dprint",
        ));
    }
    let cfg = a.value("--config").or_else(|| global_cfgs.last().copied());
    let (target, shown) = match cfg {
        Some(c) if !is_http_url(&c.text) => (cx.target(c), cx.show(c)),
        Some(_) => return None,
        None => (
            cx.target(&sub_word_of(cx, "dprint.json")),
            "dprint.json".to_string(),
        ),
    };
    Some(
        op(
            Category::Write,
            &format!("initialize `dprint` config in {shown}"),
            "init dprint",
        )
        .outputs(vec![target]),
    )
}

fn dprint_file_paths(cx: &Cx, global_cfgs: &[&Word], words: &[Word]) -> Option<Operation> {
    let a = clap(words, DPRINT_FILE_PATHS)?;
    if a.has(&["--help"]) {
        return Some(help_op("dprint output-file-paths"));
    }
    if !dprint_common_ok(cx, &a) {
        return None;
    }
    let stdin_files = a.has(&["--stdin-files"]);
    if stdin_files && (!a.operands.is_empty() || cx.io.args_from_stdin) {
        return None;
    }
    let mut inputs = dprint_config_inputs(cx, global_cfgs, &a);
    let what = if stdin_files {
        inputs.push(cx.stdin_target());
        "the files listed in the input".to_string()
    } else {
        inputs.extend(files_or_here(cx, &a.operands));
        cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here())
    };
    Some(
        printed(
            format!("list the files `dprint` would format in {what}"),
            "list files",
        )
        .inputs(inputs),
    )
}

fn dprint_resolved_config(cx: &Cx, global_cfgs: &[&Word], words: &[Word]) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = clap(words, DPRINT_RESOLVED_CONFIG)?;
    if a.has(&["--help"]) {
        return Some(help_op("dprint output-resolved-config"));
    }
    if !dprint_common_ok(cx, &a) || !a.operands.is_empty() {
        return None;
    }
    let mut inputs = dprint_config_inputs(cx, global_cfgs, &a);
    let phrase = match a.value("--file") {
        Some(f) => {
            inputs.push(cx.target(f));
            format!("print the resolved `dprint` config for {}", cx.show(f))
        }
        None => "print the resolved `dprint` config".to_string(),
    };
    Some(printed(phrase, "print config").inputs(inputs))
}

fn dprint_format_times(cx: &Cx, global_cfgs: &[&Word], words: &[Word]) -> Option<Operation> {
    let a = clap(words, DPRINT_FORMAT_TIMES)?;
    if a.has(&["--help"]) {
        return Some(help_op("dprint output-format-times"));
    }
    if !dprint_common_ok(cx, &a) {
        return None;
    }
    let mut inputs = dprint_config_inputs(cx, global_cfgs, &a);
    let what = if a.has(&["--stdin-files"]) {
        if !a.operands.is_empty() || cx.io.args_from_stdin {
            return None;
        }
        inputs.push(cx.stdin_target());
        "the files listed in the input".to_string()
    } else {
        inputs.extend(files_or_here(cx, &a.operands));
        cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here())
    };
    Some(
        printed(
            format!("print `dprint` formatting times for {what}"),
            "format times",
        )
        .inputs(inputs),
    )
}

fn dprint_config(cx: &Cx, global_cfgs: &[&Word], words: &[Word]) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let i = first_operand(words, DPRINT_PLAIN)?;
    let before = clap(words.get(..i)?, DPRINT_PLAIN)?;
    if before.has(&["--help"]) {
        return Some(help_op("dprint config"));
    }
    if !dprint_common_ok(cx, &before) {
        return None;
    }
    let mut cfgs = global_cfgs.to_vec();
    cfgs.extend(before.values("--config"));
    let sub = words.get(i)?;
    if sub.dynamic || may_split(sub) || has_placeholder(cx, sub) {
        return None;
    }
    let rest = words.get(i + 1..).unwrap_or_default();
    match sub.text.as_str() {
        "init" => dprint_init(cx, &cfgs, rest),
        "add" => dprint_add(cx, &cfgs, rest, false),
        "install" => dprint_add(cx, &cfgs, rest, true),
        "update" | "upgrade" => dprint_config_update(cx, &cfgs, rest),
        "edit" => {
            if env_set(cx, &["DPRINT_EDITOR", "VISUAL", "EDITOR"]) {
                return None;
            }
            let a = clap(rest, DPRINT_EDIT)?;
            if a.has(&["--help"]) {
                return Some(help_op("dprint config edit"));
            }
            if !dprint_common_ok(cx, &a) || !a.operands.is_empty() {
                return None;
            }
            let mut outputs = Vec::new();
            if !a.has(&["--global"]) {
                let cfg = a.value("--config").or_else(|| cfgs.last().copied());
                if let Some(c) = cfg
                    && !is_http_url(&c.text)
                {
                    outputs.push(cx.target(c));
                }
            }
            Some(
                op(
                    Category::Edit,
                    "edit the `dprint` config in an editor",
                    "edit config",
                )
                .outputs(outputs),
            )
        }
        _ => None,
    }
}

fn dprint_add(
    cx: &Cx,
    global_cfgs: &[&Word],
    words: &[Word],
    is_install: bool,
) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let table = if is_install {
        DPRINT_INSTALL
    } else {
        DPRINT_ADD
    };
    let a = clap(words, table)?;
    if a.has(&["--help"]) {
        return Some(help_op(if is_install {
            "dprint install"
        } else {
            "dprint config add"
        }));
    }
    if !dprint_common_ok(cx, &a) {
        return None;
    }
    if a.operands
        .iter()
        .any(|w| may_split(w) || has_placeholder(cx, w))
    {
        return None;
    }
    let inputs = dprint_config_inputs(cx, global_cfgs, &a);
    if is_install && a.operands.is_empty() {
        return Some(
            op(
                Category::Fetch,
                "install the plugins in the `dprint` config",
                "install plugins",
            )
            .inputs(inputs),
        );
    }
    let mut outputs = Vec::new();
    if !a.has(&["--global"]) {
        let cfg = a.value("--config").or_else(|| global_cfgs.last().copied());
        match cfg {
            Some(c) if !is_http_url(&c.text) => outputs.push(cx.target(c)),
            None => outputs.push(cx.target(&sub_word_of(cx, "dprint.json"))),
            _ => {}
        }
    }
    if a.has(&["--package-json"]) {
        outputs.push(cx.target(&sub_word_of(cx, "package.json")));
    }
    let plugins = if a.operands.is_empty() {
        "plugins".to_string()
    } else {
        list(a.operands.iter().map(|w| q(&w.text)).collect())
    };
    let phrase = if is_install {
        format!("add and install {plugins} in the `dprint` config")
    } else {
        format!("add {plugins} to the `dprint` config")
    };
    Some(
        op(Category::Write, &phrase, "add plugins")
            .inputs(inputs)
            .outputs(outputs),
    )
}

fn dprint_config_update(cx: &Cx, global_cfgs: &[&Word], words: &[Word]) -> Option<Operation> {
    let a = clap(words, DPRINT_UPDATE)?;
    if a.has(&["--help"]) {
        return Some(help_op("dprint config update"));
    }
    if !dprint_common_ok(cx, &a) || !a.operands.is_empty() {
        return None;
    }
    let inputs = dprint_config_inputs(cx, global_cfgs, &a);
    if a.has(&["--dry-run"]) {
        return Some(
            op(
                Category::Fetch,
                "check for `dprint` plugin updates without modifying files",
                "check updates",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    let mut outputs = Vec::new();
    if !a.has(&["--global"]) {
        let cfg = a.value("--config").or_else(|| global_cfgs.last().copied());
        match cfg {
            Some(c) if !is_http_url(&c.text) => outputs.push(cx.target(c)),
            None => outputs.push(cx.target(&sub_word_of(cx, "dprint.json"))),
            _ => {}
        }
    }
    Some(
        op(
            Category::Edit,
            "update plugins in the `dprint` config",
            "update config",
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

// ------------------------------------------------------------------ git-cliff

/// Environment variables that redirect `git-cliff` inputs or outputs.
const GIT_CLIFF_ENV: &[&str] = &[
    "GIT_CLIFF_OUTPUT",
    "GIT_CLIFF_PREPEND",
    "GIT_CLIFF_CONFIG",
    "GIT_CLIFF_CONFIG_URL",
    "GIT_CLIFF_WORKDIR",
    "GIT_CLIFF_REPOSITORY",
    "GIT_CLIFF_CONTEXT",
];

/// Options of `git-cliff` (`orhun/git-cliff` `git-cliff/src/args.rs`).
const GIT_CLIFF: &str = "-h|--help -V|--version -v|--verbose|--debug -i|--init=* \
    --templates-dir= --list-templates -c|--config= --config-url= --style= -w|--workdir= \
    -r|--repository=+ --include-path= --exclude-path= --tag-pattern= --with-commit= \
    --with-tag-message=* --skip-tags= --ignore-tags= --count-tags= --limit-tags= --skip-commit= \
    -p|--prepend=* -o|--output=* -t|--tag= --bump=* --bumped-version -b|--body= --body-file= \
    -l|--latest --current -u|--unreleased --topo-order --use-branch-tags --no-exec -x|--context \
    --from-context= -s|--strip= --sort= --github-token= --github-repo= --gitlab-token= \
    --gitlab-repo= --gitea-token= --gitea-repo= --bitbucket-token= --bitbucket-repo= \
    --azure-devops-token= --azure-devops-repo= --http-timeout= --use-native-tls --offline";

pub(super) fn git_cliff(cx: &Cx) -> Option<Operation> {
    if env_set(cx, GIT_CLIFF_ENV) || cx.io.args_from_stdin {
        return None;
    }
    let a = clap(cx.args, GIT_CLIFF)?;
    if let Some(o) = a.special("git-cliff") {
        return Some(o);
    }
    if a.operands.len() > 1 {
        return None;
    }
    let range = a.operands.first().copied();
    if range.is_some_and(|r| may_split(r) || has_placeholder(cx, r)) {
        return None;
    }
    // Validate static enum values and reject placeholders in non-path options.
    if let Some(b) = a.value("--bump")
        && (has_placeholder(cx, b)
            || (!b.dynamic && !matches!(b.text.as_str(), "auto" | "major" | "minor" | "patch")))
    {
        return None;
    }
    if let Some(s) = a.value("--strip")
        && (has_placeholder(cx, s)
            || (!s.dynamic && !matches!(s.text.as_str(), "header" | "footer" | "all")))
    {
        return None;
    }
    if let Some(s) = a.value("--sort")
        && (has_placeholder(cx, s)
            || (!s.dynamic && !matches!(s.text.as_str(), "oldest" | "newest")))
    {
        return None;
    }
    for name in [
        "--init",
        "--style",
        "--tag",
        "--tag-pattern",
        "--include-path",
        "--exclude-path",
        "--body",
    ] {
        if a.values(name).iter().any(|w| has_placeholder(cx, w)) {
            return None;
        }
    }

    if a.has(&["--list-templates"]) {
        return Some(printed(
            "list available `git-cliff` templates".into(),
            "list templates",
        ));
    }

    if a.has(&["--init"]) {
        let target = cx.target(&sub_word_of(cx, "cliff.toml"));
        let phrase = match a.value("--init") {
            Some(t) => format!("write the {} `git-cliff` config to cliff.toml", q(&t.text)),
            None => "write a default `git-cliff` config to cliff.toml".to_string(),
        };
        return Some(op(Category::Write, &phrase, "init git-cliff").outputs(vec![target]));
    }

    let mut inputs = Vec::new();
    for f in a
        .values("--config")
        .into_iter()
        .chain(a.values("--body-file"))
        .chain(a.values("--from-context"))
        .chain(a.values("--repository"))
        .chain(a.values("--workdir"))
    {
        inputs.push(cx.target(f));
    }
    if let Some(u) = a.value("--config-url") {
        inputs.push(Target::Url {
            url: u.text.clone(),
        });
    }

    let has_out = a.has(&["--output"]);
    let out_word = has_out.then(|| {
        a.value("--output")
            .cloned()
            .unwrap_or_else(|| sub_word_of(cx, "CHANGELOG.md"))
    });
    let writes_out = out_word.as_ref().filter(|w| w.dynamic || w.text != "-");

    let has_prepend = a.has(&["--prepend"]);
    let prep_word = has_prepend.then(|| {
        a.value("--prepend")
            .cloned()
            .unwrap_or_else(|| sub_word_of(cx, "CHANGELOG.md"))
    });
    let writes_prep = prep_word.as_ref().filter(|w| w.dynamic || w.text != "-");

    if a.has(&["--bumped-version"]) {
        return Some(match writes_out {
            Some(o) => op(
                Category::Write,
                &format!("write the next bumped version to {}", cx.show(o)),
                "write version",
            )
            .inputs(inputs)
            .outputs(vec![cx.target(o)]),
            None => printed(
                "print the next bumped version with `git-cliff`".into(),
                "bumped version",
            )
            .inputs(inputs),
        });
    }

    let mut scope = String::new();
    if let Some(r) = range {
        scope.push_str(&format!(" for {}", q(&r.text)));
    } else if a.has(&["--unreleased"]) {
        scope.push_str(" for unreleased commits");
    } else if a.has(&["--latest"]) {
        scope.push_str(" for the latest tag");
    } else if a.has(&["--current"]) {
        scope.push_str(" for the current tag");
    }
    if let Some(t) = a.value("--tag") {
        scope.push_str(&format!(" (tagged {})", q(&t.text)));
    }
    let kind = if a.has(&["--context"]) {
        "changelog JSON context"
    } else {
        "changelog"
    };

    match (writes_out, writes_prep) {
        (Some(o), Some(p)) => {
            inputs.push(cx.target(p));
            Some(
                op(
                    Category::Write,
                    &format!(
                        "generate a {kind}{scope} prepended to {} and write it to {}",
                        cx.show(p),
                        cx.show(o)
                    ),
                    "write changelog",
                )
                .inputs(inputs)
                .outputs(vec![cx.target(o)]),
            )
        }
        (Some(o), None) => Some(
            op(
                Category::Write,
                &format!("generate a {kind}{scope} and write it to {}", cx.show(o)),
                "write changelog",
            )
            .inputs(inputs)
            .outputs(vec![cx.target(o)]),
        ),
        (None, Some(p)) => {
            let t = cx.target(p);
            inputs.push(t.clone());
            Some(
                op(
                    Category::Edit,
                    &format!("prepend {kind} entries{scope} to {}", cx.show(p)),
                    "update changelog",
                )
                .inputs(inputs)
                .outputs(vec![t]),
            )
        }
        (None, None) => {
            Some(printed(format!("generate a {kind}{scope}"), "changelog").inputs(inputs))
        }
    }
}

// ------------------------------------------------------------------ htmlq

/// Options of `htmlq` (`mgdm/htmlq` v0.4.0 and main: `-w` / `-i`, `--attribute` / `--attributes`).
const HTMLQ: &str = "-f|--filename= -o|--output= -p|--pretty -t|--text \
    -w|-i|--ignore-whitespace -a|--attribute|--attributes= -b|--base= -B|--detect-base \
    -r|--remove-nodes= -h|--help -V|--version";

pub(super) fn htmlq(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = clap(cx.args, HTMLQ)?;
    if let Some(o) = a.special("htmlq") {
        return Some(o);
    }
    if a.operands
        .iter()
        .any(|w| may_split(w) || has_placeholder(cx, w))
    {
        return None;
    }
    for name in ["--attribute", "--base", "--remove-nodes"] {
        if a.values(name).iter().any(|w| has_placeholder(cx, w)) {
            return None;
        }
    }

    let selector = if a.operands.is_empty() {
        None
    } else {
        Some(
            a.operands
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    let in_file = a.value("--filename").filter(|f| f.dynamic || f.text != "-");
    let out_file = a.value("--output").filter(|f| f.dynamic || f.text != "-");

    let inputs = match in_file {
        Some(f) => vec![cx.target(f)],
        None => vec![cx.stdin_target()],
    };
    let (category, outputs) = match out_file {
        Some(o) => (Category::Write, vec![cx.target(o)]),
        None => (Category::Query, vec![Target::Stdout]),
    };

    let mut notes = Vec::new();
    let attrs = a.values("--attribute");
    if !attrs.is_empty() {
        let label = if attrs.len() == 1 {
            "attribute"
        } else {
            "attributes"
        };
        notes.push(format!(
            "{label} {}",
            list(attrs.iter().map(|w| q(&w.text)).collect())
        ));
    } else if a.has(&["--text"]) {
        notes.push("text only".into());
    } else if a.has(&["--pretty"]) && selector.is_some() {
        notes.push("pretty-printed".into());
    }
    let note = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };

    let expr = selector.as_deref().unwrap_or("html");
    let mut phrase = match (&selector, in_file) {
        (None, Some(f)) if a.has(&["--pretty"]) => {
            format!("pretty-print HTML from {}", cx.show(f))
        }
        (None, None) if a.has(&["--pretty"]) => "pretty-print HTML".to_string(),
        (_, Some(f)) => format!("query HTML in {}: {}{note}", cx.show(f), q(expr)),
        (_, None) => format!("query HTML: {}{note}", q(expr)),
    };
    if let Some(o) = out_file {
        phrase.push_str(&format!(", write to {}", cx.show(o)));
    }
    let short = format!("query {}", q(expr));
    Some(
        op(category, &phrase, &short)
            .inputs(inputs)
            .outputs(outputs)
            .details(Details::Query {
                language: "css".into(),
                expression: expr.to_string(),
            }),
    )
}

// ------------------------------------------------------------------ tldr

/// Safe intersection/union of `tealdeer` (`src/cli.rs`) and `tlrc` (`src/args.rs`).
/// Conflicting short/long names across the two clients (`-c`, `-r`, `--config-path`) are
/// intentionally omitted so ambiguous commands stay unknown.
const TLDR: &str = "-l|--list -a|--list-all -s|--search= --list-platforms --list-languages \
    -i|--info -f|--render= -p|--platform= -L|--language= -u|--update --no-auto-update \
    -o|--offline --clear-cache --clean-cache --compact --no-compact -R|--raw --no-raw \
    -q|--quiet --verbose --color= --config= --override-config= --pager --show-paths \
    --seed-config --gen-config -S|--short-options -E|--long-options --edit-page --edit-patch \
    --edit -h|--help -v|--version";

const TLDR_ENV: &[&str] = &[
    "TEALDEER_CONFIG_DIR",
    "TEALDEER_CACHE_DIR",
    "TLRC_CONFIG",
    "TLDR_CACHE_DIR",
];

pub(super) fn tldr(cx: &Cx) -> Option<Operation> {
    if env_set(cx, TLDR_ENV) || cx.io.args_from_stdin {
        return None;
    }
    let a = clap(cx.args, TLDR)?;
    if let Some(o) = a.special("tldr") {
        return Some(o);
    }
    if a.has(&["--pager"]) && env_set(cx, &["PAGER"]) {
        return None;
    }
    if a.operands
        .iter()
        .any(|w| may_split(w) || has_placeholder(cx, w))
    {
        return None;
    }
    for name in ["--search", "--platform", "--language", "--color"] {
        if a.values(name).iter().any(|w| has_placeholder(cx, w)) {
            return None;
        }
    }

    let mut inputs: Vec<Target> = a.values("--config").iter().map(|w| cx.target(w)).collect();

    if a.has(&["--edit-page", "--edit-patch"]) {
        if env_set(cx, &["EDITOR", "VISUAL"]) || a.operands.is_empty() {
            return None;
        }
        let page = a
            .operands
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let kind = if a.has(&["--edit-patch"]) {
            "patch"
        } else {
            "page"
        };
        return Some(
            op(
                Category::Edit,
                &format!("edit custom tldr {kind} for {}", q(&page)),
                "edit tldr",
            )
            .inputs(inputs),
        );
    }

    if a.has(&["--update"]) {
        return Some(
            op(Category::Fetch, "update the tldr page cache", "update tldr").inputs(inputs),
        );
    }
    if a.has(&["--clear-cache", "--clean-cache"]) {
        return Some(
            op(Category::Delete, "clear the tldr page cache", "clear cache").inputs(inputs),
        );
    }
    if a.has(&["--seed-config"]) {
        return Some(op(
            Category::Write,
            "write a default config file for `tldr`",
            "write config",
        ));
    }
    if a.has(&["--gen-config"]) {
        return Some(printed(
            "print the default config of `tldr`".into(),
            "print",
        ));
    }
    if a.has(&["--show-paths"]) {
        return Some(printed("show the paths used by `tldr`".into(), "print").inputs(inputs));
    }
    if a.has(&["--info"]) {
        return Some(printed("show tldr cache information".into(), "print").inputs(inputs));
    }
    if a.has(&["--list-platforms"]) {
        return Some(printed("list available tldr platforms".into(), "list").inputs(inputs));
    }
    if a.has(&["--list-languages"]) {
        return Some(printed("list installed tldr languages".into(), "list").inputs(inputs));
    }
    if a.has(&["--list", "--list-all"]) {
        return Some(printed("list available tldr pages".into(), "list").inputs(inputs));
    }
    if let Some(kw) = a.value("--search") {
        return Some(
            op(
                Category::Search,
                &format!("search tldr pages for {}", q(&kw.text)),
                "search tldr",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    if let Some(file) = a.value("--render") {
        if !a.operands.is_empty() {
            return None;
        }
        inputs.push(cx.target(file));
        return Some(
            op(
                Category::Read,
                &format!("render the tldr page {}", cx.show(file)),
                "render tldr",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.operands.is_empty() {
        return None;
    }
    let page = a
        .operands
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    Some(
        op(
            Category::Read,
            &format!("show the tldr page for {}", q(&page)),
            &format!("tldr {page}"),
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ glow

/// Options of `glow` (`charmbracelet/glow` `main.go`).
const GLOW: &str = "--config= -p|--pager -t|--tui -s|--style= -w|--width= -a|--all \
    -l|--line-numbers -n|--preserve-new-lines --images=? --image-max-rows= -m|--mouse \
    -h|--help -v|--version";

const GLOW_PLAIN: &str = "--config= -h|--help";

const GLOW_ENV: &[&str] = &["PAGER", "GLOW_PAGER", "GLOW_CONFIG_HOME"];

const GLOW_BUILTIN_STYLES: &[&str] = &[
    "auto",
    "dark",
    "light",
    "dracula",
    "tokyo-night",
    "pink",
    "notty",
    "ascii",
];

pub(super) fn glow(cx: &Cx) -> Option<Operation> {
    if env_set(cx, GLOW_ENV) || env_set(cx, CONFIG_HOME) || cx.io.args_from_stdin {
        return None;
    }
    // Check subcommands: `config`, `man`, `completion`, `help`.
    if let Some(first) = cx.args.first()
        && !first.dynamic
        && matches!(
            first.text.as_str(),
            "config" | "man" | "completion" | "help"
        )
    {
        return glow_subcommand(cx, first.text.as_str(), &cx.args[1..]);
    }
    let a = clap(cx.args, GLOW)?;
    if let Some(o) = a.special("glow") {
        return Some(o);
    }
    if let Some(img) = a.value("--images")
        && (has_placeholder(cx, img)
            || (!img.dynamic && !matches!(img.text.as_str(), "true" | "false")))
    {
        return None;
    }
    if a.has(&["--pager"]) && a.has(&["--tui"]) {
        return None;
    }
    if a.operands.len() > 1 {
        return None;
    }
    for name in ["--width", "--image-max-rows"] {
        if a.values(name).iter().any(|w| has_placeholder(cx, w)) {
            return None;
        }
    }

    let mut inputs: Vec<Target> = a.values("--config").iter().map(|w| cx.target(w)).collect();
    if let Some(style) = a.value("--style") {
        if has_placeholder(cx, style) {
            return None;
        }
        if !style.dynamic && !GLOW_BUILTIN_STYLES.contains(&style.text.as_str()) {
            inputs.push(cx.target(style));
        }
    }

    // Stdin pipe/redirect takes precedence in `glow`.
    if !matches!(cx.io.stdin, Stdin::Terminal) && a.operands.is_empty() {
        inputs.push(cx.stdin_target());
        return Some(
            op(
                Category::Read,
                "render markdown from the input",
                "render markdown",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }

    let Some(src) = a.operands.first().copied() else {
        inputs.push(cx.target(&here_word(cx)));
        return Some(
            op(
                Category::Read,
                &format!("browse markdown files in {}", cx.here()),
                "browse markdown",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    };

    if !src.dynamic && src.text == "-" {
        inputs.push(cx.stdin_target());
        return Some(
            op(
                Category::Read,
                "render markdown from the input",
                "render markdown",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }

    // `glow` fetches HTTP(S) URLs and `github.com/...` / `gitlab.com/...` READMEs.
    let remote_url = if is_http_url(&src.text) {
        Some(src.text.clone())
    } else if src.text.starts_with("github.com/") || src.text.starts_with("gitlab.com/") {
        Some(format!("https://{}", src.text))
    } else {
        None
    };
    if let Some(url) = remote_url {
        inputs.push(Target::Url { url: url.clone() });
        return Some(
            op(
                Category::Fetch,
                &format!("fetch and render markdown from {url}"),
                "fetch markdown",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }

    inputs.push(cx.target(src));
    Some(
        op(
            Category::Read,
            &format!("render markdown from {}", cx.show(src)),
            "render markdown",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

fn glow_subcommand(cx: &Cx, sub: &str, words: &[Word]) -> Option<Operation> {
    let a = clap(words, GLOW_PLAIN)?;
    if a.has(&["--help"]) {
        return Some(help_op(&format!("glow {sub}")));
    }
    match sub {
        "help" => Some(help_op("glow")),
        "man" if a.operands.is_empty() => {
            Some(printed("print the man page of `glow`".into(), "man"))
        }
        "config" if a.operands.is_empty() => {
            if env_set(cx, &["EDITOR", "VISUAL"]) {
                return None;
            }
            let outputs: Vec<Target> = a.values("--config").iter().map(|w| cx.target(w)).collect();
            Some(op(Category::Edit, "edit the `glow` config file", "edit config").outputs(outputs))
        }
        "completion" => {
            let [shell] = a.operands.as_slice() else {
                return None;
            };
            if shell.dynamic || may_split(shell) || has_placeholder(cx, shell) {
                return None;
            }
            Some(printed(
                format!("print the {} completion script of `glow`", shell.text),
                "print",
            ))
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ mdcat

/// Options of `mdcat` (`swsnr/mdcat` `src/args.rs`).
const MDCAT: &str = "-p|--paginate -P|--no-pager \
    -c|--no-colour|--nocolour|--no-color|--nocolor --columns= -l|--local --fail \
    --detect-terminal --ansi --completions= -h|--help -V|--version";

pub(super) fn mdcat(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, MDCAT)?;
    if let Some(o) = a.special("mdcat") {
        return Some(o);
    }
    if a.has(&["--ansi"]) && a.has(&["--no-colour"]) {
        return None;
    }
    if a.value("--columns").is_some_and(|w| has_placeholder(cx, w)) {
        return None;
    }
    let paginate = a.last_on(&["--paginate"], &["--no-pager"]);
    if paginate && env_set(cx, &["PAGER"]) {
        return None;
    }
    if a.has(&["--detect-terminal"]) {
        if cx.io.args_from_stdin {
            return None;
        }
        return Some(printed(
            "detect and print the terminal type for `mdcat`".into(),
            "print",
        ));
    }
    if let Some(shell) = a.value("--completions") {
        if cx.io.args_from_stdin || shell.dynamic || has_placeholder(cx, shell) {
            return None;
        }
        return Some(printed(
            format!("print the {} completion script of `mdcat`", shell.text),
            "print",
        ));
    }

    let mut operands = a.operands.clone();
    super::super::dash_files(&mut operands, 0);
    let inputs = cx.inputs(&operands);
    let what = match cx.files_phrase(&operands) {
        Some(f) => f,
        None => match &cx.io.stdin {
            Stdin::File(f) => f.text.clone(),
            _ => "the input".to_string(),
        },
    };
    Some(
        op(
            Category::Read,
            &format!("render markdown from {what}"),
            "render markdown",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

// ------------------------------------------------------------------ btm

/// Options of `btm` (`ClementTsang/bottom` `src/options/args.rs`, both `_` and `-` aliases).
const BTM: &str = "--autohide_time|--autohide-time -b|--basic \
    -C|--config|--config-location|--config_location= \
    -t|--default_time_value|--default-time-value= \
    --default_widget_count|--default-widget-count= \
    --default_widget_type|--default-widget-type= \
    --disable_click|--disable-click --disable_keys|--disable-keys \
    -m|--dot_marker|--dot-marker -e|--expanded --hide_time|--hide-time -r|--rate= --retention= \
    --show_table_scroll_position|--show-table-scroll-position \
    -d|--time_delta|--time-delta= --terminal_title|--terminal-title= \
    -S|--case_sensitive|--case-sensitive -u|--current_usage|--current-usage \
    --disable_advanced_kill|--disable-advanced-kill --read_only|--read-only \
    --hide_k_threads|--hide-k-threads --get_threads|--get-threads \
    --process_default_sort|--process-default-sort= -g|--group_processes|--group-processes \
    --process_memory_as_value|--process-memory-as-value --process_command|--process-command \
    -R|--regex -T|--tree --tree_collapse|--tree-collapse \
    -n|--unnormalized_cpu|--unnormalized-cpu -W|--whole_word|--whole-word \
    -c|--celsius -f|--fahrenheit -k|--kelvin \
    -l|--cpu_left_legend|--cpu-left-legend --default_cpu_entry|--default-cpu-entry= \
    -a|--hide_avg_cpu|--hide-avg-cpu --memory_legend|--memory-legend= \
    --enable_cache_memory|--enable-cache-memory --free_arc|--free-arc \
    --short_gpu_names|--short-gpu-names --disk_use_binary_prefix|--disk-use-binary-prefix \
    --network_legend|--network-legend= --network_use_bytes|--network-use-bytes \
    --network_use_binary_prefix|--network-use-binary-prefix \
    --network_use_log|--network-use-log --use_old_network_legend|--use-old-network-legend \
    --show_packets|--show-packets --network_start_zeroed|--network-start-zeroed \
    --battery --disable_gpu|--disable-gpu --theme= --theme_dark|--theme-dark= \
    --theme_light|--theme-light= -h|--help -V|--version";

pub(super) fn btm(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = clap(cx.args, BTM)?;
    if let Some(o) = a.special("btm") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    // Mutually exclusive temperature unit flags.
    let temp_units = a
        .flags
        .iter()
        .filter(|(f, _)| matches!(*f, "--celsius" | "--fahrenheit" | "--kelvin"))
        .count();
    if temp_units > 1 {
        return None;
    }
    for (f, v) in &a.flags {
        if let Some(v) = v
            && *f != "--config"
            && has_placeholder(cx, v)
        {
            return None;
        }
    }

    let inputs: Vec<Target> = a.values("--config").iter().map(|w| cx.target(w)).collect();
    let mut notes = Vec::new();
    if a.has(&["--basic"]) {
        notes.push("basic mode".to_string());
    }
    if a.has(&["--tree"]) {
        notes.push("process tree".to_string());
    }
    if a.has(&["--read_only"]) {
        notes.push("read-only".to_string());
    }
    if let Some(r) = a.value("--rate") {
        notes.push(format!("refresh every {}", r.text));
    }
    let mut phrase = "monitor system resources with `btm`".to_string();
    if !notes.is_empty() {
        phrase.push_str(&format!(" ({})", notes.join(", ")));
    }
    Some(
        op(Category::Read, &phrase, "monitor system")
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
    )
}
