//! `sk` (skim fuzzy finder) and `jless` (command-line JSON/YAML viewer).
//!
//! Option tables were verified from upstream source:
//! - `skim-rs/skim` 5.9.0 (`src/options.rs`, `src/bin/main.rs`, `src/tui/actions.rs`)
//! - `PaulJuliusMartinez/jless` 0.9.0 (`src/options.rs`, `src/main.rs`)

use super::super::search::here_word;
use super::super::{Cx, OpExt, Stdin, op, q};
use super::{clap, env_set, has_placeholder};
use crate::ir::{Category, Operation, Target};

fn printed(phrase: String, short: &str) -> Operation {
    op(Category::Print, &phrase, short).outputs(vec![Target::Stdout])
}

// ------------------------------------------------------------------ sk (skim)

/// `sk` environment variables that can inject options, commands, a log file, or a shell.
const SK_ENV: &[&str] = &[
    "SKIM_DEFAULT_OPTIONS",
    "SKIM_OPTIONS_FILE",
    "SKIM_DEFAULT_COMMAND",
    "SKIM_LOG_FILE",
    "SHELL",
];

/// Options of `sk` (`skim-rs/skim` 5.9.0 `src/options.rs`).
///
/// Deliberately omitted (left unknown): `--listen`, `--remote` (IPC socket server/client
/// that can execute remote actions), `--info-command`, and `--with-shell`.
const SK: &str = "\
    -h|--help -V|--version \
    --tac --min-query-length= --no-sort -t|--tiebreak= -n|--nth= --with-nth= --hide-nth= \
    -d|--delimiter= -e|--exact --regex --algo= --case= --ignore-case --no-ignore-case \
    --smart-case --typos=* --no-typos --normalize --literal --split-match=% --last-match \
    --scheme= \
    -b|--bind=% -m|--multi --no-multi --no-mouse -c|--cmd= -i|--interactive -I= --color= \
    --highlight-line --no-hscroll --keep-right --skip-to-pattern= --no-clear-if-empty \
    --no-clear-start --no-clear --show-cmd-error --cycle --disabled|--phony --scroll-off= \
    --disable-pattern= \
    --layout= --reverse --height= --no-height --min-height= --margin= -p|--prompt= \
    --cmd-prompt= --selector|--pointer= --multi-selector|--marker= \
    --ansi --tabstop= --ellipsis= --info= --no-info --inline-info --spinner= --no-spinner \
    --ghost= --no-color --header= --header-lines= --separator= --no-separator --border=% \
    --border-no-collapse --no-border --wrap --multiline=* --no-multi-line --scrollbar= \
    --no-scrollbar --popup|--tmux=% --popup-name|--border-label= \
    --history= --history-size= --cmd-history= --cmd-history-size= \
    --preview= --preview-window= --preview-label= --image=% \
    -q|--query= --cmd-query= --read0 --print0 --print-query --print-cmd --print-score \
    --print-header --print-current --output-format= --no-strip-ansi -1|--select-1 \
    -0|--exit-0 --sync --pre-select-n= --pre-select-pat= --pre-select-items= \
    --pre-select-file= -f|--filter= --shell= --shell-bindings --man --log-level= \
    --log-file= --flags= --threads= \
    -x|--extended --hscroll-off= --filepath-word --jump-labels= --no-bold --tail= --style= \
    --padding= --border-label-pos= --wrap-sign= --raw --track --gap= --gap-line= \
    --freeze-left= --freeze-right= --gutter= --gutter-raw= --marker-multi-line= \
    --list-border= --list-label= --list-label-pos= --no-input --input-border= \
    --input-label= --input-label-pos= --preview-label-pos= --header-first --header-border= \
    --header-lines-border= --footer= --footer-border= --footer-label= --footer-label-pos= \
    --expect=";

#[derive(Clone, Copy, PartialEq, Eq)]
enum SkBindKind {
    Safe,
    RunsCode,
    Unknown,
}

fn sk_exec_action(name: &str) -> bool {
    matches!(
        name,
        "execute"
            | "execute-silent"
            | "reload"
            | "set-cmd"
            | "set-preview-cmd"
            | "refresh-cmd"
            | "refresh-preview"
            | "toggle-interactive"
            | "bind"
            | "if-query-empty"
            | "if-query-not-empty"
            | "if-non-matched"
    )
}

fn sk_safe_arg_action(name: &str) -> bool {
    matches!(
        name,
        "accept"
            | "add-char"
            | "down"
            | "up"
            | "half-page-down"
            | "half-page-up"
            | "page-down"
            | "page-up"
            | "preview-up"
            | "preview-down"
            | "preview-left"
            | "preview-right"
            | "preview-page-up"
            | "preview-page-down"
            | "scroll-left"
            | "scroll-right"
            | "select-row"
            | "set-header"
            | "set-query"
            | "unbind"
    )
}

fn sk_safe_plain_action(name: &str) -> bool {
    matches!(
        name,
        "abort"
            | "accept"
            | "append-and-select"
            | "backward-char"
            | "backward-delete-char"
            | "backward-kill-word"
            | "backward-word"
            | "beginning-of-line"
            | "cancel"
            | "clear-screen"
            | "delete-char"
            | "deselect-all"
            | "down"
            | "end-of-line"
            | "first"
            | "forward-char"
            | "forward-word"
            | "ignore"
            | "kill-line"
            | "kill-word"
            | "last"
            | "next-history"
            | "half-page-down"
            | "half-page-up"
            | "page-down"
            | "page-up"
            | "preview-up"
            | "preview-down"
            | "preview-left"
            | "preview-right"
            | "preview-page-up"
            | "preview-page-down"
            | "previous-history"
            | "redraw"
            | "restart-matcher"
            | "rotate-mode"
            | "scroll-left"
            | "scroll-right"
            | "select-all"
            | "select"
            | "suppress"
            | "toggle"
            | "toggle-all"
            | "toggle-in"
            | "toggle-out"
            | "toggle-preview"
            | "toggle-preview-wrap"
            | "toggle-sort"
            | "toggle-zoom"
            | "top"
            | "unix-line-discard"
            | "unix-word-rubout"
            | "up"
            | "yank"
    )
}

/// Classify a `sk --bind` specification string into pure UI (`Safe`), command-running
/// (`RunsCode`), or unparseable/unrecognized (`Unknown`).
fn classify_sk_bind(spec: &str) -> SkBindKind {
    if spec.is_empty() {
        return SkBindKind::Safe;
    }
    let bytes = spec.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut runs_code = false;
    let mut saw_binding = false;
    while i < len {
        let key_start = i;
        while i < len && bytes[i] != b':' {
            i += 1;
        }
        if i >= len || i == key_start {
            return SkBindKind::Unknown;
        }
        i += 1; // skip ':'
        saw_binding = true;
        loop {
            let name_start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
            if i == name_start {
                return SkBindKind::Unknown;
            }
            let name = spec[name_start..i].to_ascii_lowercase();
            // Action with argument: `name(arg)` or `name:arg` (legacy skim syntax) or paired delimiters.
            if let Some(delim) = bytes.get(i).copied()
                && matches!(
                    delim,
                    b'(' | b'['
                        | b'{'
                        | b'<'
                        | b'~'
                        | b'!'
                        | b'@'
                        | b'#'
                        | b'$'
                        | b'%'
                        | b'^'
                        | b'&'
                        | b'*'
                        | b';'
                        | b'/'
                        | b'|'
                )
            {
                let close = match delim {
                    b'(' => b')',
                    b'[' => b']',
                    b'{' => b'}',
                    b'<' => b'>',
                    other => other,
                };
                if sk_exec_action(&name) {
                    runs_code = true;
                } else if !sk_safe_arg_action(&name) {
                    return SkBindKind::Unknown;
                }
                i += 1;
                let mut found = false;
                while i < len {
                    if bytes[i] == close
                        && matches!(bytes.get(i + 1), None | Some(b'+') | Some(b','))
                    {
                        i += 1;
                        found = true;
                        break;
                    }
                    i += 1;
                }
                if !found {
                    return SkBindKind::Unknown;
                }
            } else if sk_exec_action(&name) {
                runs_code = true;
            } else if !sk_safe_plain_action(&name) {
                return SkBindKind::Unknown;
            }
            match bytes.get(i) {
                Some(b'+') => i += 1,
                Some(b',') => {
                    i += 1;
                    break;
                }
                None => break,
                _ => return SkBindKind::Unknown,
            }
        }
    }
    if !saw_binding {
        return SkBindKind::Unknown;
    }
    if runs_code {
        SkBindKind::RunsCode
    } else {
        SkBindKind::Safe
    }
}

pub(super) fn sk(cx: &Cx) -> Option<Operation> {
    if env_set(cx, SK_ENV) || cx.io.args_from_stdin {
        return None;
    }
    let a = clap(cx.args, SK)?;
    if let Some(o) = a.special("sk") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    // Enforce clap `requires` constraints.
    if a.has(&["--no-strip-ansi"]) && !a.has(&["--ansi"]) {
        return None;
    }
    if a.has(&["--shell-bindings"]) && !a.has(&["--shell"]) {
        return None;
    }
    // Reject placeholders in non-path option values.
    for (f, v) in &a.flags {
        if let Some(v) = v
            && !matches!(
                *f,
                "--history" | "--cmd-history" | "--pre-select-file" | "--log-file"
            )
            && has_placeholder(cx, v)
        {
            return None;
        }
    }
    // Exiting modes: `--man` and `--shell`.
    if a.has(&["--man"]) {
        return Some(printed("show the man page of `sk`".into(), "man"));
    }
    if let Some(shell) = a.value("--shell") {
        if shell.dynamic {
            return None;
        }
        let what = if a.has(&["--shell-bindings"]) {
            format!(
                "print the {} completion and key-binding script of `sk`",
                shell.text
            )
        } else {
            format!("print the {} completion script of `sk`", shell.text)
        };
        return Some(printed(what, "print"));
    }

    let preview = a.value("--preview");
    let cmd_opt = a.value("--cmd");
    let interactive = a.has(&["--interactive"]);
    let mut bind_runs_code = false;
    for v in a.values("--bind") {
        if v.dynamic {
            bind_runs_code = true;
            continue;
        }
        match classify_sk_bind(&v.text) {
            SkBindKind::Safe => {}
            SkBindKind::RunsCode => bind_runs_code = true,
            SkBindKind::Unknown => return None,
        }
    }
    let runs_code = preview.is_some() || cmd_opt.is_some() || interactive || bind_runs_code;

    let filter = a.value("--filter");
    let query = a.value("--query");
    let multi = a.last_on(&["--multi"], &["--no-multi"]);
    let exact = a.has(&["--exact"]);

    let reads_stdin = !interactive && cmd_opt.is_none() && !matches!(cx.io.stdin, Stdin::Terminal);
    let mut inputs = Vec::new();
    let mut outputs = vec![Target::Stdout];
    if reads_stdin {
        inputs.push(cx.stdin_target());
    } else if cmd_opt.is_none() {
        // Without stdin or `--cmd`, skim runs its default file-finding command in cwd.
        inputs.push(cx.target(&here_word(cx)));
    }
    if let Some(h) = a.value("--history") {
        let t = cx.target(h);
        inputs.push(t.clone());
        outputs.push(t);
    }
    if let Some(h) = a.value("--cmd-history") {
        let t = cx.target(h);
        inputs.push(t.clone());
        outputs.push(t);
    }
    if let Some(f) = a.value("--pre-select-file") {
        inputs.push(cx.target(f));
    }
    if let Some(f) = a.value("--log-file") {
        outputs.push(cx.target(f));
    }

    let mut phrase = if let Some(f) = filter {
        if reads_stdin {
            format!("fuzzy-filter input for {}", q(&f.text))
        } else if cmd_opt.is_some() {
            format!("fuzzy-filter command output for {}", q(&f.text))
        } else {
            format!("fuzzy-filter files under {} for {}", cx.here(), q(&f.text))
        }
    } else if reads_stdin {
        match &cx.io.stdin {
            Stdin::File(f) => format!("fuzzy-filter {} interactively", f.text),
            _ => "fuzzy-filter input interactively".to_string(),
        }
    } else if cmd_opt.is_some() {
        "fuzzy-find interactively".to_string()
    } else {
        format!("fuzzy-find files under {} interactively", cx.here())
    };

    let mut notes = Vec::new();
    if interactive {
        notes.push("interactive command mode".to_string());
    }
    if filter.is_none()
        && let Some(q_word) = query
    {
        notes.push(format!("initial query {}", q(&q_word.text)));
    }
    if multi {
        notes.push("multi-select".into());
    }
    if exact {
        notes.push("exact match".into());
    }
    if bind_runs_code {
        notes.push("with bindings that run commands".into());
    }
    if !notes.is_empty() {
        phrase.push_str(&format!(" ({})", notes.join(", ")));
    }
    if let Some(c) = cmd_opt {
        phrase.push_str(&format!(", running {} for items", q(&c.text)));
    }
    if let Some(p) = preview {
        phrase.push_str(&format!(", previewing with {}", q(&p.text)));
    }

    let category = if runs_code {
        Category::RunCode
    } else if reads_stdin || filter.is_some() {
        Category::Transform
    } else {
        Category::Find
    };
    let short = if runs_code {
        "sk (runs commands)"
    } else if filter.is_some() {
        "fuzzy-filter"
    } else {
        "sk"
    };
    Some(op(category, &phrase, short).inputs(inputs).outputs(outputs))
}

// ------------------------------------------------------------------ jless

/// Options of `jless` (`PaulJuliusMartinez/jless` 0.9.0 `src/options.rs`).
const JLESS: &str = "\
    -m|--mode= -N|--no-line-numbers -n|--line-numbers \
    -r|--relative-line-numbers -R|--no-relative-line-numbers \
    --scrolloff= --json --yaml -h|--help -V|--version";

pub(super) fn jless(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let a = clap(cx.args, JLESS)?;
    if let Some(o) = a.special("jless") {
        return Some(o);
    }
    // `--json` and `--yaml` are mutually exclusive (`group = "data-format"`).
    if a.has(&["--json"]) && a.has(&["--yaml"]) {
        return None;
    }
    if a.operands.len() > 1 {
        return None;
    }
    if let Some(mode) = a.value("--mode")
        && (has_placeholder(cx, mode)
            || (!mode.dynamic && !matches!(mode.text.as_str(), "data" | "line")))
    {
        return None;
    }
    if let Some(so) = a.value("--scrolloff")
        && (has_placeholder(cx, so) || (!so.dynamic && so.text.parse::<u16>().is_err()))
    {
        return None;
    }

    let file = a
        .operands
        .first()
        .copied()
        .filter(|w| w.dynamic || w.text != "-");
    let is_yaml = if a.has(&["--yaml"]) {
        true
    } else if a.has(&["--json"]) {
        false
    } else {
        file.is_some_and(|w| {
            let lower = w.text.to_ascii_lowercase();
            lower.ends_with(".yaml") || lower.ends_with(".yml")
        })
    };
    let fmt = if is_yaml { "YAML" } else { "JSON" };
    let short = if is_yaml { "view YAML" } else { "view JSON" };

    let (phrase, inputs) = match file {
        Some(f) => (format!("view {fmt} in {}", cx.show(f)), vec![cx.target(f)]),
        None => {
            let from = match &cx.io.stdin {
                Stdin::File(f) => format!("view {fmt} from {}", f.text),
                _ => format!("view {fmt} from the input"),
            };
            (from, vec![cx.stdin_target()])
        }
    };
    Some(
        op(Category::Read, &phrase, short)
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
    )
}
