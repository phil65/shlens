//! `nu` (Nushell 0.117.1, verified from `nushell/nushell` `src/command.rs`).
//!
//! Nushell parses CLI flags with `lexopt`: short clusters, `--opt=v` / `--opt v`, `--`,
//! and stops parsing flags immediately after `-c`/`--commands <CODE>` or the first
//! positional `<script>` operand (remaining words become arguments to the command/script).
//!
//! Because Nushell is not a POSIX/bash shell, `-c` / `-e` / heredoc code is recorded in
//! `Command::embedded` with `language: "nushell"` rather than parsed recursively as bash.
//!
//! Deliberately left unknown: `--plugins` and `--plugin-config` (load external plugin
//! binaries) and unknown flags.

use super::super::search::{attached_value, next_value};
use super::super::system::{help_op, version_op};
use super::super::{Cx, OpExt, Stdin, line_count, may_split, op, plural, q};
use super::has_placeholder;
use crate::ir::{Category, Details, Embedded, Operation, Target, Word};

#[derive(Default)]
struct NuParsed<'a> {
    help: bool,
    version: bool,
    login: bool,
    stdin: bool,
    lsp: bool,
    dap: bool,
    mcp: bool,
    mcp_transport: Option<Word>,
    mcp_host: Option<Word>,
    mcp_port: Option<Word>,
    ide_check: bool,
    ide_ast: bool,
    ide_other: bool,
    commands: Option<Word>,
    execute: Option<Word>,
    script: Option<&'a Word>,
    rest: &'a [Word],
    config_files: Vec<Word>,
    log_file: Option<Word>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NuOpt {
    Switch(&'static str),
    Value(&'static str),
    /// Consumes 1 value if attached (`=`), or 1+ non-option words up to the next `-` flag.
    List(&'static str),
    /// `--experimental-options`: 1 word, or through `]` if it starts with `[`.
    Experimental,
}

fn nu_long(name: &str) -> Option<NuOpt> {
    use NuOpt::*;
    Some(match name {
        "help" => Switch("help"),
        "version" => Switch("version"),
        "interactive" => Switch("interactive"),
        "login" => Switch("login"),
        "no-newline" => Switch("no-newline"),
        "no-config-file" => Switch("no-config-file"),
        "no-history" => Switch("no-history"),
        "no-std-lib" => Switch("no-std-lib"),
        "stdin" => Switch("stdin"),
        "lsp" => Switch("lsp"),
        "dap" => Switch("dap"),
        "ide-ast" => Switch("ide-ast"),
        "mcp" => Switch("mcp"),
        "commands" => Value("commands"),
        "execute" => Value("execute"),
        "include-path" => Value("include-path"),
        "table-mode" => Value("table-mode"),
        "error-style" => Value("error-style"),
        "config" => Value("config"),
        "env-config" => Value("env-config"),
        "config-home" => Value("config-home"),
        "log-level" => Value("log-level"),
        "log-target" => Value("log-target"),
        "log-file" => Value("log-file"),
        "ide-goto-def" => Value("ide-goto-def"),
        "ide-hover" => Value("ide-hover"),
        "ide-complete" => Value("ide-complete"),
        "ide-check" => Value("ide-check"),
        "mcp-transport" => Value("mcp-transport"),
        "mcp-port" => Value("mcp-port"),
        "mcp-host" => Value("mcp-host"),
        "log-include" => List("log-include"),
        "log-exclude" => List("log-exclude"),
        "mcp-allowed-hosts" => List("mcp-allowed-hosts"),
        "mcp-allowed-origins" => List("mcp-allowed-origins"),
        "experimental-options" => Experimental,
        // Deliberately omitted: `--plugins`, `--plugin-config`.
        _ => return None,
    })
}

fn nu_short(c: char) -> Option<NuOpt> {
    use NuOpt::*;
    Some(match c {
        'h' => Switch("help"),
        'v' => Switch("version"),
        'i' => Switch("interactive"),
        'l' => Switch("login"),
        'n' => Switch("no-config-file"),
        'c' => Value("commands"),
        'e' => Value("execute"),
        'I' => Value("include-path"),
        'm' => Value("table-mode"),
        _ => return None,
    })
}

fn apply_switch(out: &mut NuParsed<'_>, name: &'static str) -> bool {
    match name {
        "help" => {
            out.help = true;
            return true;
        }
        "version" => {
            out.version = true;
            return true;
        }
        "login" => out.login = true,
        "stdin" => out.stdin = true,
        "lsp" => out.lsp = true,
        "dap" => out.dap = true,
        "mcp" => out.mcp = true,
        "ide-ast" => out.ide_ast = true,
        _ => {}
    }
    false
}

fn apply_value(out: &mut NuParsed<'_>, name: &'static str, v: Word) -> Option<bool> {
    match name {
        "commands" => {
            if may_split(&v) {
                return None;
            }
            out.commands = Some(v);
            return Some(true); // stops parsing remaining args
        }
        "execute" => {
            if may_split(&v) {
                return None;
            }
            out.execute = Some(v);
        }
        "config" | "env-config" | "config-home" => out.config_files.push(v),
        "log-file" => out.log_file = Some(v),
        "mcp-transport" => out.mcp_transport = Some(v),
        "mcp-host" => out.mcp_host = Some(v),
        "mcp-port" => out.mcp_port = Some(v),
        "ide-check" => out.ide_check = true,
        "ide-goto-def" | "ide-hover" | "ide-complete" => out.ide_other = true,
        _ => {}
    }
    Some(false)
}

fn parse_nu(words: &[Word]) -> Option<NuParsed<'_>> {
    let mut out = NuParsed::default();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" {
            if let Some(script) = words.get(i) {
                if may_split(script) {
                    return None;
                }
                out.script = Some(script);
                out.rest = &words[i + 1..];
            }
            break;
        }
        if t == "-" || !t.starts_with('-') {
            if may_split(w) {
                return None;
            }
            out.script = Some(w);
            out.rest = &words[i..];
            break;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            match (nu_long(name)?, attached) {
                (NuOpt::Switch(_), Some(_)) => return None,
                (NuOpt::Switch(canon), None) => {
                    if apply_switch(&mut out, canon) {
                        return Some(out);
                    }
                }
                (NuOpt::Value(canon), Some(v)) => {
                    let val = attached_value(w, v)?;
                    if apply_value(&mut out, canon, val)? {
                        out.rest = &words[i..];
                        break;
                    }
                }
                (NuOpt::Value(canon), None) => {
                    let val = next_value(words, &mut i)?.clone();
                    if apply_value(&mut out, canon, val)? {
                        out.rest = &words[i..];
                        break;
                    }
                }
                (NuOpt::List(_), Some(v)) => {
                    let _ = attached_value(w, v)?;
                }
                (NuOpt::List(_), None) => {
                    let mut count = 0;
                    while let Some(next) = words.get(i) {
                        if next.text.starts_with('-') && next.text != "-" {
                            break;
                        }
                        let _ = next_value(words, &mut i)?;
                        count += 1;
                    }
                    if count == 0 {
                        return None;
                    }
                }
                (NuOpt::Experimental, Some(v)) => {
                    let _ = attached_value(w, v)?;
                }
                (NuOpt::Experimental, None) => {
                    let first = next_value(words, &mut i)?;
                    if first.text.trim_start().starts_with('[')
                        && !first.text.trim_end().ends_with(']')
                    {
                        loop {
                            let next = next_value(words, &mut i)?;
                            if next.text.trim_end().ends_with(']') {
                                break;
                            }
                        }
                    }
                }
            }
            continue;
        }
        // Short option or cluster (`-nc 'print 1'`, `-nl`).
        let cluster = &t[1..];
        let mut stop = false;
        for (pos, c) in cluster.char_indices() {
            let opt = nu_short(c)?;
            let rest = &cluster[pos + c.len_utf8()..];
            match opt {
                NuOpt::Switch(canon) => {
                    if apply_switch(&mut out, canon) {
                        return Some(out);
                    }
                }
                NuOpt::Value(canon) => {
                    let val = if !rest.is_empty() {
                        attached_value(w, rest)?
                    } else {
                        next_value(words, &mut i)?.clone()
                    };
                    if apply_value(&mut out, canon, val)? {
                        out.rest = &words[i..];
                        stop = true;
                    }
                    break;
                }
                NuOpt::List(_) | NuOpt::Experimental => return None,
            }
        }
        if stop {
            break;
        }
    }
    Some(out)
}

/// Extract embedded Nushell code from `nu -c`, `nu -e`, or a heredoc (for `parse.rs`).
///
/// Nushell is not bash, so its code is stored in `Command::embedded` (`language: "nushell"`)
/// rather than recursively parsed into `Command::inner`.
pub(crate) fn nu_embedded(args: &[Word], heredoc: Option<Word>) -> Option<Embedded> {
    let p = parse_nu(args)?;
    if p.help || p.version || p.mcp || p.lsp || p.dap || p.ide_check || p.ide_ast || p.ide_other {
        return None;
    }
    let code = match (p.commands, p.execute, p.script) {
        (Some(c), _, _) => Some(c),
        (None, Some(e), None) => Some(e),
        (None, None, None) => heredoc,
        _ => None,
    }?;
    if may_split(&code) {
        return None;
    }
    Some(Embedded {
        language: "nushell".into(),
        source: code.text,
        span: code.span,
    })
}

fn code_phrase(source: &str, suffix: &str) -> String {
    let n = line_count(source);
    if n == 1 && source.trim().chars().count() <= 60 {
        format!("run Nushell: {}{suffix}", q(source))
    } else {
        format!("run Nushell code ({}){suffix}", plural(n, "line", "lines"))
    }
}

pub(super) fn nu(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let p = parse_nu(cx.args)?;
    if p.help {
        return Some(help_op("nu"));
    }
    if p.version {
        return Some(version_op("nu"));
    }
    if p.commands.as_ref().is_some_and(|w| has_placeholder(cx, w))
        || p.execute.as_ref().is_some_and(|w| has_placeholder(cx, w))
    {
        return None;
    }

    let mut inputs: Vec<Target> = p.config_files.iter().map(|w| cx.target(w)).collect();
    let mut outputs: Vec<Target> = p.log_file.iter().map(|w| cx.target(w)).collect();

    // Server modes take precedence in `ParsedCli::run_mode()`.
    if p.mcp {
        let mut phrase = "start the Nushell MCP server".to_string();
        if let Some(t) = &p.mcp_transport
            && !t.dynamic
            && t.text == "http"
        {
            let host = p.mcp_host.as_ref().map_or("127.0.0.1", |w| w.text.as_str());
            let port = p.mcp_port.as_ref().map_or("8080", |w| w.text.as_str());
            phrase.push_str(&format!(" on {host}:{port}"));
        }
        return Some(
            op(Category::RunCode, &phrase, "nu mcp")
                .inputs(inputs)
                .outputs(outputs),
        );
    }
    if p.lsp {
        return Some(
            op(
                Category::RunCode,
                "start the Nushell language server",
                "nu lsp",
            )
            .inputs(inputs)
            .outputs(outputs),
        );
    }
    if p.dap {
        return Some(
            op(
                Category::RunCode,
                "start the Nushell debug adapter",
                "nu dap",
            )
            .inputs(inputs)
            .outputs(outputs),
        );
    }

    // IDE inspection modes (only without `-c`, `-e`, or custom config files that run code).
    if p.ide_check || p.ide_ast || p.ide_other {
        if p.commands.is_some() || p.execute.is_some() || !p.config_files.is_empty() {
            return None;
        }
        let script = p.script?;
        inputs.push(cx.target(script));
        outputs.push(Target::Stdout);
        let (cat, phrase, short) = if p.ide_check {
            (
                Category::Other,
                format!("check {} with Nushell", cx.show(script)),
                "check Nushell",
            )
        } else if p.ide_ast {
            (
                Category::Print,
                format!("print the AST of {} with Nushell", cx.show(script)),
                "Nushell AST",
            )
        } else {
            (
                Category::Print,
                format!("inspect {} with Nushell", cx.show(script)),
                "inspect Nushell",
            )
        };
        return Some(op(cat, &phrase, short).inputs(inputs).outputs(outputs));
    }

    // `-c` / `--commands CODE`
    if let Some(code) = p.commands {
        if p.stdin || matches!(cx.io.stdin, Stdin::File(_) | Stdin::Pipe) {
            inputs.push(cx.stdin_target());
        }
        let phrase = code_phrase(&code.text, "");
        return Some(
            op(Category::RunCode, &phrase, "run Nushell")
                .inputs(inputs)
                .outputs(outputs)
                .details(Details::Code {
                    language: "nushell".into(),
                    source: Some(code.text),
                }),
        );
    }

    // `nu script.nu [ARGS...]`
    if let Some(script) = p.script {
        inputs.push(cx.target(script));
        if p.stdin || matches!(cx.io.stdin, Stdin::File(_) | Stdin::Pipe) {
            inputs.push(cx.stdin_target());
        }
        let with = if p.rest.is_empty() {
            String::new()
        } else {
            let joined = p
                .rest
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            format!(" with {}", q(&joined))
        };
        return Some(
            op(
                Category::RunCode,
                &format!("run the Nushell script {}{with}", cx.show(script)),
                &format!("run {}", script.text),
            )
            .inputs(inputs)
            .outputs(outputs)
            .details(Details::Code {
                language: "nushell".into(),
                source: None,
            }),
        );
    }

    // `-e` / `--execute CODE` (runs code then starts interactive REPL)
    if let Some(code) = p.execute {
        let phrase = code_phrase(&code.text, " and start an interactive shell");
        return Some(
            op(Category::RunCode, &phrase, "run Nushell")
                .inputs(inputs)
                .outputs(outputs)
                .details(Details::Code {
                    language: "nushell".into(),
                    source: Some(code.text),
                }),
        );
    }

    // Heredoc / herestring embedded code
    if let Some(e) = &cx.cmd.embedded {
        let phrase = code_phrase(&e.source, "");
        return Some(
            op(Category::RunCode, &phrase, "run Nushell")
                .inputs(inputs)
                .outputs(outputs)
                .details(Details::Code {
                    language: "nushell".into(),
                    source: Some(e.source.clone()),
                }),
        );
    }

    let phrase = match &cx.io.stdin {
        Stdin::Pipe => {
            inputs.push(Target::Stdin);
            "run Nushell code from the input".to_string()
        }
        Stdin::File(f) => {
            inputs.push(cx.redirect_target(f));
            format!("run Nushell code from {}", cx.show(f))
        }
        _ if p.login => "start a Nushell login shell".to_string(),
        _ => "start Nushell".to_string(),
    };
    Some(
        op(Category::RunCode, &phrase, "run Nushell")
            .inputs(inputs)
            .outputs(outputs)
            .details(Details::Code {
                language: "nushell".into(),
                source: None,
            }),
    )
}
