//! The option readers of the Python tools: argparse (pytest, mypy, pre-commit, pdm, …),
//! click (hatch, black, marimo, uvicorn, …), optparse (pip, coverage) and clap (uv, ruff,
//! ty, prek, maturin, pixi, pyrefly; the Rust tools of the Python stack). Each reads a
//! tool's complete option table (written as those of `ops::strict` and the modern tools:
//! names joined with `|`, `=` a value, `=?` a value only after `=`, `=*` an optional
//! value (argparse's `nargs='?'`, clap's `num_args(0..=1)`), `=+` one or more words,
//! `=%` any number, `=2` two words). An option not in the table, a value given to a
//! switch, a missing value, a value the shell may split or an option word only known
//! at runtime: `None` (the command stays unknown).

use super::super::modern::{Takes, lookup};
use super::super::search::{attached_value, next_value};
use super::super::{Args, long_option, shell_changes};
use crate::ir::Word;

/// How a tool's parser reads its options. All of them take options after operands.
#[derive(Clone, Copy)]
pub(super) struct Style {
    /// A long option may be shortened to a prefix of one option (argparse's
    /// `allow_abbrev`, optparse).
    pub abbreviate: bool,
    /// A value of its own word may start with `-` (click, optparse); argparse and clap
    /// refuse it (the tool fails).
    pub dash_values: bool,
    /// `-k=v` gives the value `v` (argparse, clap); click and optparse keep the `=`.
    pub short_equals: bool,
}

/// argparse with `allow_abbrev` (its default).
pub(super) const ARGPARSE: Style = Style {
    abbreviate: true,
    dash_values: false,
    short_equals: true,
};

/// argparse with `allow_abbrev=False` (pytest).
pub(super) const ARGPARSE_EXACT: Style = Style {
    abbreviate: false,
    ..ARGPARSE
};

/// click: exact names, the next word is the value whatever it looks like.
pub(super) const CLICK: Style = Style {
    abbreviate: false,
    dash_values: true,
    short_equals: false,
};

/// optparse: abbreviations, the next word is the value whatever it looks like.
pub(super) const OPTPARSE: Style = Style {
    abbreviate: true,
    dash_values: true,
    short_equals: false,
};

/// cleo (poetry): exact names, no option as a value, `-G=dev` keeps the `=`.
pub(super) const CLEO: Style = Style {
    abbreviate: false,
    dash_values: false,
    short_equals: false,
};

/// clap (without `infer_long_args`).
pub(super) const CLAP: Style = Style {
    abbreviate: false,
    dash_values: false,
    short_equals: true,
};

/// The options and operands of `words` read with `table` (see the module docs).
pub(super) fn read<'a>(words: &'a [Word], table: &'static str, style: Style) -> Option<Args<'a>> {
    scan(words, table, style, false).map(|(a, _)| a)
}

/// The options before the first operand (a subcommand) read with `table`, and where that
/// operand stands (`words.len()` when there is none; after `--` there is none either).
pub(super) fn before_operand<'a>(
    words: &'a [Word],
    table: &'static str,
    style: Style,
) -> Option<(Args<'a>, usize)> {
    scan(words, table, style, true)
}

fn scan<'a>(
    words: &'a [Word],
    table: &'static str,
    style: Style,
    stop: bool,
) -> Option<(Args<'a>, usize)> {
    let mut flags: Vec<(String, Option<Word>)> = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            if stop {
                return Some((Args { flags, operands }, words.len()));
            }
            operands.extend(&words[i + 1..]);
            i = words.len();
            break;
        }
        if t == "-" || !t.starts_with('-') || negative_number(t) {
            if stop {
                return Some((Args { flags, operands }, i));
            }
            operands.push(w);
            i += 1;
            continue;
        }
        i += 1;
        // An option word with a blank in it reads differently in each parser.
        if t.chars().any(char::is_whitespace) {
            return None;
        }
        let (name, attached) = match t.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (t, None),
        };
        // `--name`, and a single-dash option of several letters (`-ignore`) the table
        // names as a whole.
        let whole = if let Some(long) = name.strip_prefix("--") {
            if shell_changes(w, long) {
                return None;
            }
            Some(long_option(table, long, style.abbreviate)?)
        } else {
            lookup(table, name).filter(|_| name.chars().count() > 2)
        };
        if let Some(o) = whole {
            if attached.is_some() && shell_changes(w, name) {
                return None;
            }
            let name = o.canonical.to_string();
            match (o.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing | Takes::Attached, None) => flags.push((name, None)),
                (Takes::Count(_), Some(_)) => return None,
                // `--output=`: an empty value (argparse and clap take it as one, the
                // tools then fail or use no file).
                (_, Some("")) => return None,
                (_, Some(v)) => flags.push((name, Some(attached_value(w, v)?))),
                (takes, None) => take(words, &mut i, name, takes, style, &mut flags)?,
            }
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            if shell_changes(w, &c.to_string()) {
                return None;
            }
            let o = lookup(table, &format!("-{c}"))?;
            let name = o.canonical.to_string();
            let rest = &cluster[pos + c.len_utf8()..];
            // `-k=v`: the value after `=` for argparse and clap (only right after the
            // dash), with the `=` for click and optparse.
            let rest = match rest.strip_prefix('=') {
                // `-o=`: an empty value, not the next word.
                Some("") if style.short_equals => return None,
                Some(v) if style.short_equals && pos == 0 => v,
                Some(_) if style.short_equals => return None,
                _ => rest,
            };
            match o.takes {
                Takes::Nothing => {
                    if rest.starts_with('=') {
                        return None;
                    }
                    flags.push((name, None));
                    continue;
                }
                Takes::Attached if rest.is_empty() => flags.push((name, None)),
                Takes::Count(_) if !rest.is_empty() => return None,
                _ if !rest.is_empty() => flags.push((name, Some(attached_value(w, rest)?))),
                takes => take(words, &mut i, name, takes, style, &mut flags)?,
            }
            break;
        }
    }
    Some((Args { flags, operands }, i))
}

/// `-1`, `-2.5`: argparse reads them as operands (none of these tools has such options).
fn negative_number(t: &str) -> bool {
    let digits = &t[1..];
    !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.starts_with(|c: char| c.is_ascii_digit())
}

/// The values of an option from the words after it, as [`Takes`] says.
fn take(
    words: &[Word],
    i: &mut usize,
    name: String,
    takes: Takes,
    style: Style,
    flags: &mut Vec<(String, Option<Word>)>,
) -> Option<()> {
    let option =
        |w: &Word| w.text.len() > 1 && w.text.starts_with('-') && !negative_number(&w.text);
    let value = |i: &mut usize| -> Option<Word> {
        let w = words.get(*i)?;
        if option(w) && !style.dash_values {
            return None;
        }
        next_value(words, i).cloned()
    };
    match takes {
        Takes::Nothing | Takes::Attached => flags.push((name, None)),
        Takes::Value => flags.push((name, Some(value(i)?))),
        Takes::Optional => match words.get(*i) {
            Some(w) if !option(w) && w.text != "--" => flags.push((name, Some(value(i)?))),
            _ => flags.push((name, None)),
        },
        Takes::Count(n) => {
            for _ in 0..n {
                flags.push((name.clone(), Some(value(i)?)));
            }
        }
        Takes::Many | Takes::AnyMany => {
            let mut n = 0;
            while words.get(*i).is_some_and(|w| !option(w) && w.text != "--") {
                flags.push((name.clone(), Some(value(i)?)));
                n += 1;
            }
            if n == 0 {
                if takes == Takes::Many {
                    return None;
                }
                flags.push((name, None));
            }
        }
        Takes::Until | Takes::Rest => return None,
    }
    Some(())
}
