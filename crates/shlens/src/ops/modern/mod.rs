//! The modern replacements of classic Unix tools (most of them written in Rust): `fd`,
//! `eza`, `bat`, `dust`, `sd`, `jaq`, `delta`, `hyperfine`, `just`, `zoxide`, … Each is
//! described like its classic counterpart ("find `.rs` files under src", "show
//! src/main.rs"), so a reader doesn't have to know the tool.
//!
//! Nearly all of them read their arguments with clap: [`clap`] reads them the same way
//! from a table per tool, checked against the binaries (see each module). An option or a
//! subcommand not in a table leaves the command unknown; so does a configuration a prefix
//! assignment (or `env`) points the tool to, when it can add options or commands.

mod data;
mod files;
mod search;

use super::search::{attached_value, next_value};
use super::system::{help_op, version_op};
use super::{Cx, sub_word};
use crate::ir::{Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "fd" | "fdfind" => files::fd(cx),
        "eza" | "exa" => files::eza(cx),
        "lsd" => files::lsd(cx),
        "bat" | "batcat" => files::bat(cx),
        "dust" => files::dust(cx),
        "dua" => files::dua(cx),
        "duf" => files::duf(cx),
        "procs" => files::procs(cx),
        "tokei" => files::tokei(cx),
        "sd" => data::sd(cx),
        "choose" => data::choose(cx),
        "jaq" => data::jaq(cx),
        "hexyl" => data::hexyl(cx),
        "delta" => data::delta(cx),
        "difft" => data::difft(cx),
        "rga" => search::rga(cx),
        "ast-grep" | "sg" => search::ast_grep(cx),
        "xh" | "xhs" => search::xh(cx),
        _ => None,
    }
}

// ------------------------------------------------------------------ option tables

/// What an option takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Takes {
    Nothing,
    /// A value: attached (`--opt=v`, `-ov`, `-o=v`) or the next word.
    Value,
    /// A value only when attached with `=` (clap's `require_equals`: `--color=never`).
    Attached,
    /// A value when attached, or the next word when it is no option (clap's
    /// `num_args(0..=1)`).
    Optional,
    /// The words up to a `;` or the end, also those that start with `-` (`fd -x CMD… \;`).
    Until,
}

/// One option of a table: the name the code uses (the first long name), what it takes.
#[derive(Clone, Copy)]
pub(super) struct Opt {
    pub canonical: &'static str,
    pub takes: Takes,
}

/// The option of `table` named `name`. A table is written as the grep and ripgrep tables
/// (`search.rs`): each word names one option, its names joined with `|`; `=` after it: it
/// takes a value, `=?` one only when attached, `=*` an optional value, `=;` the words up
/// to a `;`.
pub(super) fn lookup(table: &'static str, name: &str) -> Option<Opt> {
    table.split_ascii_whitespace().find_map(|word| {
        let (names, takes) = if let Some(n) = word.strip_suffix("=?") {
            (n, Takes::Attached)
        } else if let Some(n) = word.strip_suffix("=*") {
            (n, Takes::Optional)
        } else if let Some(n) = word.strip_suffix("=;") {
            (n, Takes::Until)
        } else if let Some(n) = word.strip_suffix('=') {
            (n, Takes::Value)
        } else {
            (word, Takes::Nothing)
        };
        if !names.split('|').any(|n| n == name) {
            return None;
        }
        let canonical = names
            .split('|')
            .find(|n| n.starts_with("--"))
            .unwrap_or_else(|| names.split('|').next().unwrap_or(names));
        Some(Opt { canonical, takes })
    })
}

/// The options given (by the name the code uses) with their values, in order, and the
/// operands.
pub(super) struct Parsed<'a> {
    pub flags: Vec<(&'static str, Option<Word>)>,
    pub operands: Vec<&'a Word>,
}

impl Parsed<'_> {
    pub fn has(&self, names: &[&str]) -> bool {
        self.flags.iter().any(|(f, _)| names.contains(f))
    }

    /// The last value given for `name`.
    pub fn value(&self, name: &str) -> Option<&Word> {
        self.flags
            .iter()
            .rev()
            .find(|(f, _)| *f == name)
            .and_then(|(_, v)| v.as_ref())
    }

    pub fn values(&self, name: &str) -> Vec<&Word> {
        self.flags
            .iter()
            .filter(|(f, _)| *f == name)
            .filter_map(|(_, v)| v.as_ref())
            .collect()
    }

    /// Whether the last of `on` and `off` given is one of `on`.
    pub fn last_on(&self, on: &[&str], off: &[&str]) -> bool {
        self.flags
            .iter()
            .rev()
            .find(|(f, _)| on.contains(f) || off.contains(f))
            .is_some_and(|(f, _)| on.contains(f))
    }

    /// The help or the version, when asked for: clap answers the first one it reads.
    pub fn special(&self, name: &str) -> Option<Operation> {
        self.flags.iter().find_map(|(f, _)| match *f {
            "--help" => Some(help_op(name)),
            "--version" => Some(version_op(name)),
            _ => None,
        })
    }
}

/// The arguments as clap reads them: options anywhere (also after operands), exact long
/// names, `--opt=v` / `--opt v`, short clusters (`-Hi`), `-n5` / `-n=5` / `-n 5`, `--`
/// ends the options, `-` is an operand. `None` for an option not in the table (also one
/// only known at runtime), a value given to a switch, a missing value, a value of its own
/// word that starts with `-` (clap refuses it unless the option allows it) or that the
/// shell may split ([`may_split`]).
pub(super) fn clap<'a>(words: &'a [Word], table: &'static str) -> Option<Parsed<'a>> {
    let mut flags = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    let value_word = |i: &mut usize| -> Option<Word> {
        let w = words.get(*i)?;
        if w.text.len() > 1 && w.text.starts_with('-') {
            return None;
        }
        next_value(words, i).cloned()
    };
    // A value that is the next word only when it is no option.
    let optional_word = |i: &mut usize| -> Option<Option<Word>> {
        match words.get(*i) {
            Some(w) if !w.text.starts_with('-') || w.text == "-" => {
                next_value(words, i).map(|v| Some(v.clone()))
            }
            _ => Some(None),
        }
    };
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
            let o = lookup(table, &format!("--{name}"))?;
            let v = match (o.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing | Takes::Attached, None) => None,
                (Takes::Until, Some(_)) => return None,
                (Takes::Until, None) => Some(until(words, &mut i)?),
                (_, Some(v)) => Some(attached_value(w, v)?),
                (Takes::Value, None) => Some(value_word(&mut i)?),
                (Takes::Optional, None) => optional_word(&mut i)?,
            };
            flags.push((o.canonical, v));
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            let o = lookup(table, &format!("-{c}"))?;
            let rest = &cluster[pos + c.len_utf8()..];
            let v = match o.takes {
                Takes::Nothing => {
                    flags.push((o.canonical, None));
                    continue;
                }
                Takes::Until if rest.is_empty() => Some(until(words, &mut i)?),
                Takes::Until => return None,
                Takes::Attached => match rest.strip_prefix('=') {
                    Some(v) => Some(attached_value(w, v)?),
                    None if rest.is_empty() => None,
                    None => return None,
                },
                _ if !rest.is_empty() => {
                    Some(attached_value(w, rest.strip_prefix('=').unwrap_or(rest))?)
                }
                Takes::Optional => optional_word(&mut i)?,
                _ => Some(value_word(&mut i)?),
            };
            flags.push((o.canonical, v));
            break;
        }
    }
    Some(Parsed { flags, operands })
}

/// The words of a `=;` option, joined with blanks (as shown in phrases): up to a word `;`
/// (skipped) or the end. `None` when there is none.
fn until(words: &[Word], i: &mut usize) -> Option<Word> {
    let start = *i;
    while let Some(w) = words.get(*i) {
        *i += 1;
        if w.text == ";" && !w.dynamic {
            let taken = &words[start..*i - 1];
            return joined(taken);
        }
    }
    joined(&words[start..])
}

/// Words as one word (their texts joined with blanks): dynamic when one is. `None` for
/// no words.
pub(super) fn joined(words: &[Word]) -> Option<Word> {
    let first = words.first()?;
    let text = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let mut w = sub_word(first, &text);
    w.dynamic = words.iter().any(|w| w.dynamic);
    w.glob = words.iter().any(|w| w.glob);
    Some(w)
}

/// Whether a prefix assignment (or `env`) sets one of `names` for the command: a
/// configuration shlens can't see.
pub(super) fn env_set(cx: &Cx, names: &[&str]) -> bool {
    cx.cmd.env.iter().any(|a| names.contains(&a.name.as_str()))
}

/// Where the first operand stands (`words.len()` when there is none), reading the options
/// before it with `table` as [`clap`] does: where a subcommand would be. `None` for an
/// option not in the table or a missing value.
pub(super) fn first_operand(words: &[Word], table: &'static str) -> Option<usize> {
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            return Some(i + 1);
        }
        if t == "-" || !t.starts_with('-') {
            return Some(i);
        }
        i += 1;
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            let o = lookup(table, &format!("--{name}"))?;
            match (o.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Value, None) => i += 1,
                (Takes::Until, None) => {
                    while words.get(i).is_some_and(|n| !(n.text == ";" && !n.dynamic)) {
                        i += 1;
                    }
                    i += 1;
                }
                (Takes::Optional, None)
                    if words.get(i).is_some_and(|n| !n.text.starts_with('-')) =>
                {
                    i += 1;
                }
                _ => {}
            }
            continue;
        }
        for (pos, c) in t[1..].char_indices() {
            let o = lookup(table, &format!("-{c}"))?;
            if o.takes == Takes::Nothing {
                continue;
            }
            let attached = !t[1 + pos + c.len_utf8()..].is_empty();
            match o.takes {
                Takes::Until if !attached => {
                    while words.get(i).is_some_and(|n| !(n.text == ";" && !n.dynamic)) {
                        i += 1;
                    }
                    i += 1;
                }
                Takes::Value if !attached => i += 1,
                Takes::Optional
                    if !attached && words.get(i).is_some_and(|n| !n.text.starts_with('-')) =>
                {
                    i += 1;
                }
                _ => {}
            }
            break;
        }
    }
    Some(words.len())
}

/// The arguments as Go's `flag` package reads them (`duf`): `-name` or `--name`, a value
/// attached with `=` or in the next word (any word), a boolean switch only with `=`
/// (`-json=false`), no clusters; the options end at the first operand or `--`. The
/// table names options with one dash. `-h` / `-help` ask for the help when the tool has
/// no such option (as `--help`). `None` for an option not in the table, a bad boolean, a
/// missing value.
pub(super) fn goflag<'a>(words: &'a [Word], table: &'static str) -> Option<Parsed<'a>> {
    let mut flags = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            i += 1;
            break;
        }
        if t == "-" || !t.starts_with('-') {
            break;
        }
        i += 1;
        let body = t.strip_prefix("--").unwrap_or(&t[1..]);
        if body.is_empty() || body.starts_with(['-', '=']) {
            return None;
        }
        let (name, attached) = match body.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (body, None),
        };
        let Some(o) = lookup(table, &format!("-{name}")) else {
            if matches!(name, "h" | "help") {
                flags.push(("--help", None));
                continue;
            }
            return None;
        };
        let v = match (o.takes, attached) {
            (Takes::Nothing, Some(b)) => {
                const BOOLS: &[&str] = &[
                    "1", "0", "t", "f", "T", "F", "true", "false", "TRUE", "FALSE", "True", "False",
                ];
                if w.dynamic || !BOOLS.contains(&b) {
                    return None;
                }
                // `-json=false` turns it off: leave it out.
                if matches!(b, "0" | "f" | "F" | "false" | "FALSE" | "False") {
                    continue;
                }
                None
            }
            (Takes::Nothing, None) => None,
            (_, Some(v)) => Some(attached_value(w, v)?),
            (_, None) => Some(next_value(words, &mut i)?.clone()),
        };
        flags.push((o.canonical, v));
    }
    Some(Parsed {
        flags,
        operands: words[i..].iter().collect(),
    })
}

/// The operands as inputs, or the current folder when there are none (a tool that walks
/// the current folder then).
pub(super) fn files_or_here(cx: &Cx, operands: &[&Word]) -> Vec<Target> {
    if operands.is_empty() && !cx.io.args_from_stdin {
        vec![cx.target(&super::search::here_word(cx))]
    } else {
        cx.inputs(operands)
    }
}
