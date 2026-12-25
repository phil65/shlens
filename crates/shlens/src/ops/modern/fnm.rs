//! `fnm` (Fast Node Manager 1.39.0, verified from `Schniz/fnm` `src/cli.rs`,
//! `src/config.rs`, and `src/commands/*.rs`).
//!
//! `fnm exec [options] CMD…` is unwrapped as a runner in `crate::runner`; all other
//! subcommands (plus `fnm exec --help`) are described here.

use super::super::may_split;
use super::super::system::help_op;
use super::super::{Cx, OpExt, op, q};
use super::{clap, first_operand, has_placeholder};
use crate::ir::{Category, Operation, Target};

fn printed(phrase: String, short: &str) -> Operation {
    op(Category::Print, &phrase, short).outputs(vec![Target::Stdout])
}

/// Global options of `fnm` (`FnmConfig` in `src/config.rs`).
macro_rules! fnm_global {
    () => {
        "--node-dist-mirror= --fnm-dir= --multishell-path= --log-level= --arch= \
         --version-file-strategy= --corepack-enabled --resolve-engines=? -h|--help"
    };
}

const FNM_TOP: &str = concat!(fnm_global!(), " -V|--version");
const FNM_PLAIN: &str = fnm_global!();
const FNM_LS_REMOTE: &str = concat!(fnm_global!(), " --filter= --lts=? --sort= --latest");
const FNM_INSTALL: &str = concat!(fnm_global!(), " --lts --latest --progress= --use");
const FNM_USE: &str = concat!(fnm_global!(), " --install-if-missing --silent-if-unchanged");
const FNM_ENV: &str = concat!(fnm_global!(), " --shell= --json --multi --use-on-cd");
const FNM_COMPLETIONS: &str = concat!(fnm_global!(), " --shell=");
const FNM_EXEC: &str = concat!(fnm_global!(), " --using= --using-file");

fn canonical_sub(s: &str) -> Option<&'static str> {
    Some(match s {
        "list-remote" | "ls-remote" => "list-remote",
        "list" | "ls" => "list",
        "install" | "i" => "install",
        "use" => "use",
        "env" => "env",
        "completions" => "completions",
        "alias" => "alias",
        "unalias" => "unalias",
        "default" => "default",
        "current" => "current",
        "exec" => "exec",
        "uninstall" | "uni" => "uninstall",
        "help" => "help",
        _ => return None,
    })
}

pub(super) fn fnm(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let at = first_operand(cx.args, FNM_TOP)?;
    let before = &cx.args[..at];
    let top = clap(before, FNM_TOP)?;
    if let Some(o) = top.special("fnm") {
        return Some(o);
    }
    let Some(sub_word) = cx.args.get(at) else {
        return Some(help_op("fnm"));
    };
    if sub_word.dynamic || may_split(sub_word) || has_placeholder(cx, sub_word) {
        return None;
    }
    let sub = canonical_sub(&sub_word.text)?;
    let rest = &cx.args[at + 1..];

    if sub == "help" {
        return match rest {
            [] => Some(help_op("fnm")),
            [w] if !w.dynamic && canonical_sub(&w.text).is_some() => {
                Some(help_op(&format!("fnm {}", w.text)))
            }
            _ => None,
        };
    }

    let table = match sub {
        "list-remote" => FNM_LS_REMOTE,
        "install" => FNM_INSTALL,
        "use" => FNM_USE,
        "env" => FNM_ENV,
        "completions" => FNM_COMPLETIONS,
        "exec" => FNM_EXEC,
        _ => FNM_PLAIN,
    };
    let a = clap(rest, table)?;
    if a.has(&["--help"]) {
        return Some(help_op(&format!("fnm {sub}")));
    }

    // Validate `--resolve-engines` optional bool values (`true`/`false`) and placeholders.
    for (f, v) in top.flags.iter().chain(&a.flags) {
        if let Some(v) = v {
            if *f != "--fnm-dir" && *f != "--multishell-path" && has_placeholder(cx, v) {
                return None;
            }
            if *f == "--resolve-engines"
                && !v.dynamic
                && !matches!(v.text.as_str(), "true" | "false")
            {
                return None;
            }
        }
    }
    for w in &a.operands {
        if may_split(w) || has_placeholder(cx, w) {
            return None;
        }
    }

    let fnm_dir_word = a.value("--fnm-dir").or_else(|| top.value("--fnm-dir"));
    let fnm_dir = fnm_dir_word.map(|w| cx.target(w));
    let corepack = top.has(&["--corepack-enabled"]) || a.has(&["--corepack-enabled"]);

    Some(match sub {
        "list-remote" => {
            if !a.operands.is_empty() {
                return None;
            }
            let mut phrase = if a.has(&["--lts"]) {
                if let Some(codename) = a.value("--lts") {
                    format!(
                        "list available remote LTS Node.js versions ({})",
                        q(&codename.text)
                    )
                } else {
                    "list available remote LTS Node.js versions".to_string()
                }
            } else {
                "list available remote Node.js versions".to_string()
            };
            if let Some(f) = a.value("--filter") {
                phrase.push_str(&format!(" matching {}", q(&f.text)));
            }
            if a.has(&["--latest"]) {
                phrase.push_str(" (latest only)");
            }
            op(Category::Fetch, &phrase, "list remote Node.js").outputs(vec![Target::Stdout])
        }
        "list" => {
            if !a.operands.is_empty() {
                return None;
            }
            printed("list installed Node.js versions".into(), "list Node.js")
        }
        "install" => {
            let lts = a.has(&["--lts"]);
            let latest = a.has(&["--latest"]);
            if (lts && latest)
                || ((lts || latest) && !a.operands.is_empty())
                || a.operands.len() > 1
            {
                return None;
            }
            let mut phrase = if lts {
                "install the latest LTS Node.js version with fnm".to_string()
            } else if latest {
                "install the latest Node.js version with fnm".to_string()
            } else if let Some(ver) = a.operands.first() {
                format!("install Node.js {} with fnm", q(&ver.text))
            } else {
                "install the project's Node.js version with fnm".to_string()
            };
            if a.has(&["--use"]) {
                phrase.push_str(" and switch to it");
            }
            if corepack {
                phrase.push_str(" (enabling corepack)");
            }
            op(Category::Fetch, &phrase, "install Node.js").outputs(fnm_dir.into_iter().collect())
        }
        "use" => {
            if a.operands.len() > 1 {
                return None;
            }
            let install = a.has(&["--install-if-missing"]);
            let mut phrase = match a.operands.first() {
                Some(ver) => format!("switch to Node.js {} with fnm", q(&ver.text)),
                None => "switch to the project's Node.js version with fnm".to_string(),
            };
            if install {
                phrase.push_str(", installing it if missing");
            }
            let cat = if install {
                Category::Fetch
            } else {
                Category::Edit
            };
            let mut o = op(cat, &phrase, "switch Node.js");
            if install && let Some(dir) = fnm_dir {
                o = o.outputs(vec![dir]);
            }
            o
        }
        "env" => {
            if !a.operands.is_empty() || (a.has(&["--json"]) && a.has(&["--shell"])) {
                return None;
            }
            let mut phrase = if a.has(&["--json"]) {
                "print the fnm environment as JSON".to_string()
            } else if let Some(shell) = a.value("--shell") {
                format!("print the fnm shell environment for {}", shell.text)
            } else {
                "print the fnm shell environment".to_string()
            };
            if a.has(&["--use-on-cd"]) {
                phrase.push_str(" (switching on cd)");
            }
            printed(phrase, "fnm env")
        }
        "completions" => {
            if !a.operands.is_empty() {
                return None;
            }
            let phrase = match a.value("--shell") {
                Some(shell) => format!("print the {} completion script of `fnm`", shell.text),
                None => "print the shell completion script of `fnm`".to_string(),
            };
            printed(phrase, "completions")
        }
        "alias" => {
            let [ver, name] = a.operands.as_slice() else {
                return None;
            };
            op(
                Category::Edit,
                &format!("alias Node.js {} as {} in fnm", q(&ver.text), q(&name.text)),
                "fnm alias",
            )
            .outputs(fnm_dir.into_iter().collect())
        }
        "unalias" => {
            let [name] = a.operands.as_slice() else {
                return None;
            };
            op(
                Category::Delete,
                &format!("remove the fnm alias {}", q(&name.text)),
                "fnm unalias",
            )
            // The link of that name, not the folder.
            .outputs(
                fnm_dir_word
                    .map(|d| {
                        let base = d.text.trim_end_matches('/');
                        let mut link =
                            crate::ops::sub_word(d, &format!("{base}/aliases/{}", name.text));
                        link.dynamic |= name.dynamic;
                        cx.target(&link)
                    })
                    .into_iter()
                    .collect(),
            )
        }
        "default" => match a.operands.as_slice() {
            [] => printed(
                "print the default Node.js version in fnm".into(),
                "default Node.js",
            ),
            [ver] => op(
                Category::Edit,
                &format!("set Node.js {} as the default in fnm", q(&ver.text)),
                "set default Node.js",
            )
            .outputs(fnm_dir.into_iter().collect()),
            _ => return None,
        },
        "current" => {
            if !a.operands.is_empty() {
                return None;
            }
            printed(
                "print the current Node.js version in fnm".into(),
                "current Node.js",
            )
        }
        "uninstall" => {
            if a.operands.len() > 1 {
                return None;
            }
            let phrase = match a.operands.first() {
                Some(ver) => format!("uninstall Node.js {} with fnm", q(&ver.text)),
                None => "uninstall the project's Node.js version with fnm".to_string(),
            };
            let outputs = fnm_dir_word
                .and_then(|d| {
                    let base = d.text.trim_end_matches('/');
                    let versions = crate::ops::sub_word(d, &format!("{base}/node-versions"));
                    let Target::Path {
                        path,
                        resolved,
                        dynamic,
                        ..
                    } = cx.target(&versions)
                    else {
                        return None;
                    };
                    let (patterns, conditions) = match a.operands.first() {
                        // An alias or `lts/iron` says no number.
                        Some(ver)
                            if !ver.dynamic
                                && ver
                                    .text
                                    .strip_prefix('v')
                                    .unwrap_or(&ver.text)
                                    .starts_with(|c: char| c.is_ascii_digit()) =>
                        {
                            let v = ver.text.strip_prefix('v').unwrap_or(&ver.text);
                            (vec![format!("v{v}*")], Vec::new())
                        }
                        Some(ver) => (Vec::new(), vec![format!("version {}", q(&ver.text))]),
                        None => (Vec::new(), vec!["the project's version".into()]),
                    };
                    Some(Target::Matching(crate::ir::Matching {
                        path,
                        resolved,
                        dynamic,
                        patterns,
                        file_type: None,
                        recursive: true,
                        conditions,
                    }))
                })
                .into_iter()
                .collect();
            op(Category::Delete, &phrase, "uninstall Node.js").outputs(outputs)
        }
        // `fnm exec` without a command (non-empty `exec` is unwrapped in `crate::runner`).
        _ => return None,
    })
}
