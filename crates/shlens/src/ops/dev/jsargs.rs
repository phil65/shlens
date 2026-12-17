//! How the JavaScript command-line tools read their options: each parser family
//! (cac / mri, yargs, commander, clap-like Rust parsers, TypeScript's own) as a
//! [`Style`] over an option table in the format of [`ops::strict`](super::super::strict).
//!
//! The rule: an option not in the table, a value missing, a value of its own word that
//! starts with `-` (most of these parsers then take no value, some take the word: either
//! way shlens can't be sure) or that the shell may split leaves the command unknown.

use super::super::modern::{Takes, lookup};
use super::super::search::{attached_value, next_value};
use super::super::system::{help_op, version_op};
use super::super::{Args, shell_changes};
use crate::ir::{Operation, Word};

/// The help or the version the options ask for (the first of them; a switch turned off
/// again later is gone, [`last_wins`]): "show the help of `vite build`".
pub(super) fn special(a: &Args, what: &str, name: &str) -> Option<Operation> {
    a.flags.iter().find_map(|(f, _)| match f.as_str() {
        "--help" => Some(help_op(what)),
        "--version" => Some(version_op(name)),
        _ => None,
    })
}

/// How a parser family reads options.
#[derive(Clone, Copy)]
pub(super) struct Style {
    /// `--test-name-pattern` names `--testNamePattern` (cac and yargs camel-case the
    /// names they read).
    pub camel: bool,
    /// Which `--no-NAME` it accepts.
    pub negate: Negate,
    /// A short option's value may be attached to it (`-ofile`); otherwise the letters
    /// after it are more options (mri and yargs read `-ta` as `-t -a`).
    pub short_attached: bool,
    /// Options may follow operands.
    pub permute: bool,
    /// A switch may be followed by `true` or `false` (nopt, yargs).
    pub bool_word: bool,
    /// Names of several letters after one dash (npm's `-ws`, `-dd`): the table lists them.
    pub long_short: bool,
}

/// The `--no-NAME` forms a parser accepts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Negate {
    /// For every option of the table (cac).
    Any,
    /// For the switches of the table (yargs).
    Switches,
    /// Only those the table lists itself (commander, clap).
    Listed,
}

/// cac (vitest, vite, tsup, tsdown): mri underneath.
pub(super) const CAC: Style = Style {
    camel: true,
    negate: Negate::Any,
    short_attached: false,
    permute: true,
    bool_word: false,
    long_short: false,
};

/// yargs (jest, c8, nyc, wrangler, drizzle-kit, concurrently).
pub(super) const YARGS: Style = Style {
    camel: true,
    negate: Negate::Switches,
    short_attached: false,
    permute: true,
    bool_word: true,
    long_short: false,
};

/// commander (playwright, next, eslint's optionator is close enough) and the Rust
/// parsers (biome's bpaf, oxlint's bpaf, bun's zig-clap).
pub(super) const COMMANDER: Style = Style {
    camel: false,
    negate: Negate::Listed,
    short_attached: true,
    permute: true,
    bool_word: false,
    long_short: false,
};

/// nopt (npm, pnpm): `--no-NAME` for switches, a switch may be followed by `true` or
/// `false`, several letters after one dash may be one name (`-ws`). Abbreviated names
/// (`--save-d`), which nopt also takes, are not: the command stays unknown.
pub(super) const NOPT: Style = Style {
    camel: false,
    negate: Negate::Switches,
    short_attached: false,
    permute: true,
    bool_word: true,
    long_short: true,
};

/// The options of a command read with `table` the way `style` says; `None` when one is
/// not in it (see the module docs).
pub(super) fn read<'a>(words: &'a [Word], table: &'static str, style: Style) -> Option<Args<'a>> {
    let mut flags: Vec<(String, Option<Word>)> = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" {
            operands.extend(&words[i..]);
            break;
        }
        if t == "-" || !t.starts_with('-') {
            operands.push(w);
            if !style.permute {
                operands.extend(&words[i..]);
                break;
            }
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            if name.is_empty() || shell_changes(w, name) || (w.dynamic && name.contains('$')) {
                return None;
            }
            let Some((canonical, takes)) = find(table, name, style) else {
                let (canonical, takes) = negated(table, name, style)?;
                if attached.is_some() || (takes != Takes::Nothing && style.negate != Negate::Any) {
                    return None;
                }
                flags.push((canonical, None));
                continue;
            };
            match (takes, attached) {
                // `--ci=false` (cac and yargs read a boolean's value).
                (Takes::Nothing, Some(v)) if style.camel || style.bool_word => match v {
                    "true" => flags.push((canonical, None)),
                    "false" => flags.push((format!("--no-{}", &canonical[2..]), None)),
                    _ => return None,
                },
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing, None) => {
                    let on = bool_word(words, &mut i, style);
                    flags.push(switch(canonical, on));
                }
                (Takes::Attached, None) => flags.push((canonical, None)),
                (_, Some(v)) => flags.push((canonical, Some(attached_value(w, v)?))),
                (takes, None) => take(words, &mut i, canonical, takes, &mut flags)?,
            }
            continue;
        }
        if style.long_short
            && t.chars().count() > 2
            && let Some(o) = lookup(table, t)
        {
            match o.takes {
                Takes::Nothing => {
                    let on = bool_word(words, &mut i, style);
                    flags.push(switch(o.canonical.to_string(), on));
                }
                takes => take(words, &mut i, o.canonical.to_string(), takes, &mut flags)?,
            }
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            if shell_changes(w, &c.to_string()) || (w.dynamic && c == '$') {
                return None;
            }
            let o = lookup(table, &format!("-{c}"))?;
            let canonical = o.canonical.to_string();
            let rest = &cluster[pos + c.len_utf8()..];
            match o.takes {
                // `-h false` (yargs, nopt): the last letter of a cluster takes the word.
                Takes::Nothing if rest.is_empty() => {
                    let on = bool_word(words, &mut i, style);
                    flags.push(switch(canonical, on));
                }
                Takes::Nothing => {
                    flags.push((canonical, None));
                    continue;
                }
                _ if rest.is_empty() => take(words, &mut i, canonical, o.takes, &mut flags)?,
                _ => {
                    let v = match rest.strip_prefix('=') {
                        Some(v) if style.camel => v,
                        _ if style.short_attached && !rest.starts_with('=') => rest,
                        _ => return None,
                    };
                    flags.push((canonical, Some(attached_value(w, v)?)));
                }
            }
            break;
        }
    }
    Some(Args {
        flags: last_wins(flags),
        operands,
    })
}

/// The flags as the tool ends up with them: of a switch and its negation (`--dry-run`,
/// `--no-dry-run`, `--dry-run=false`) only the last given stays, as every one of these
/// parsers reads them; values of an option given several times all stay.
fn last_wins(flags: Vec<(String, Option<Word>)>) -> Vec<(String, Option<Word>)> {
    let base = |n: &str| match n.strip_prefix("--no-") {
        Some(b) => format!("--{b}"),
        None => n.trim_start_matches('!').to_string(),
    };
    let mut out: Vec<(String, Option<Word>)> = Vec::with_capacity(flags.len());
    for (name, value) in flags {
        let b = base(&name);
        if value.is_none() {
            out.retain(|(m, _)| base(m) != b);
        } else {
            out.retain(|(m, v)| !(v.is_none() && base(m) == b && *m != name));
        }
        out.push((name, value));
    }
    out
}

/// A switch's following `true` / `false` (with [`Style::bool_word`]): whether it is on.
fn bool_word(words: &[Word], i: &mut usize, style: Style) -> bool {
    if !style.bool_word {
        return true;
    }
    match words
        .get(*i)
        .filter(|w| !w.dynamic)
        .map(|w| w.text.as_str())
    {
        Some("true") => {
            *i += 1;
            true
        }
        Some("false") => {
            *i += 1;
            false
        }
        _ => true,
    }
}

/// A switch as listed: its name, or `--no-` and its name when turned off.
fn switch(canonical: String, on: bool) -> (String, Option<Word>) {
    if on {
        return (canonical, None);
    }
    // A short switch without a long name, turned off: `!-x` (no name a handler asks for).
    match canonical.strip_prefix("--") {
        Some(name) => (format!("--no-{name}"), None),
        None => (format!("!{canonical}"), None),
    }
}

/// The values of an option from the words after it.
fn take(
    words: &[Word],
    i: &mut usize,
    name: String,
    takes: Takes,
    flags: &mut Vec<(String, Option<Word>)>,
) -> Option<()> {
    let option = |w: &Word| w.text.len() > 1 && w.text.starts_with('-');
    match takes {
        Takes::Nothing | Takes::Attached => flags.push((name, None)),
        Takes::Value => {
            if option(words.get(*i)?) {
                return None;
            }
            flags.push((name, Some(next_value(words, i)?.clone())));
        }
        Takes::Optional => match words.get(*i) {
            Some(w) if !option(w) => flags.push((name, Some(next_value(words, i)?.clone()))),
            _ => flags.push((name, None)),
        },
        Takes::Many | Takes::AnyMany => {
            let mut n = 0;
            while words.get(*i).is_some_and(|w| !option(w) && w.text != "--") {
                flags.push((name.clone(), Some(next_value(words, i)?.clone())));
                n += 1;
            }
            if n == 0 {
                if takes == Takes::Many {
                    return None;
                }
                flags.push((name, None));
            }
        }
        Takes::Count(n) => {
            for _ in 0..n {
                if option(words.get(*i)?) {
                    return None;
                }
                flags.push((name.clone(), Some(next_value(words, i)?.clone())));
            }
        }
        Takes::Until | Takes::Rest => return None,
    }
    Some(())
}

/// The option `--name` of the table (its first long name) and what it takes; with
/// `camel`, also by its camel-cased name (`test-name-pattern`).
fn find(table: &'static str, name: &str, style: Style) -> Option<(String, Takes)> {
    if let Some(o) = lookup(table, &format!("--{name}")) {
        return Some((o.canonical.to_string(), o.takes));
    }
    if style.camel
        && name.contains('-')
        && let Some(o) = lookup(table, &format!("--{}", camel(name)))
    {
        return Some((o.canonical.to_string(), o.takes));
    }
    // cac's dot notation: `--define.NAME` of a table's `--define.*`.
    let (head, _) = name.split_once('.')?;
    let o = lookup(table, &format!("--{head}.*"))?;
    Some((o.canonical.to_string(), o.takes))
}

/// `--no-NAME` of an option of the table: `--no-` and its first long name, and what the
/// option takes.
fn negated(table: &'static str, name: &str, style: Style) -> Option<(String, Takes)> {
    let base = name.strip_prefix("no-").filter(|b| !b.starts_with("no-"))?;
    if style.negate == Negate::Listed {
        return None;
    }
    let (canonical, takes) = find(table, base, style)?;
    Some((format!("--no-{}", &canonical[2..]), takes))
}

/// `test-name-pattern` → `testNamePattern` (as cac and yargs read it).
fn camel(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut upper = false;
    for c in name.chars() {
        if c == '-' && !out.is_empty() {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// TypeScript's reader (`tsc`, `tsgo`, `vue-tsc`): `-name` and `--name` alike, names in
/// any case (`--outdir`), a boolean may be followed by `true` or `false`, every other
/// option takes the next word, options and files in any order. `None` for an option not
/// in `table` (written as the others; names are matched without case), a response file
/// (`@args.txt`: options shlens can't see), a value that starts with `-` or may split.
pub(super) fn typescript<'a>(words: &'a [Word], table: &'static str) -> Option<Args<'a>> {
    let mut flags: Vec<(String, Option<Word>)> = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t.starts_with('@') {
            return None;
        }
        if !t.starts_with('-') || t == "-" {
            operands.push(w);
            continue;
        }
        let name = t.trim_start_matches('-');
        if name.is_empty() || shell_changes(w, name) || name.contains(['$', '`', '=']) {
            return None;
        }
        let (canonical, takes) = table.split_ascii_whitespace().find_map(|entry| {
            let (names, takes) = match entry.strip_suffix('=') {
                Some(n) => (n, Takes::Value),
                None => (entry, Takes::Nothing),
            };
            names
                .split('|')
                .any(|n| n.trim_start_matches('-').eq_ignore_ascii_case(name))
                .then(|| {
                    let first = names.split('|').find(|n| n.starts_with("--"));
                    (first.unwrap_or(names).to_string(), takes)
                })
        })?;
        if takes == Takes::Nothing {
            match words.get(i).map(|v| v.text.as_str()) {
                Some("false") => {
                    i += 1;
                    flags.push((format!("--no-{}", &canonical[2..]), None));
                }
                Some("true") => {
                    i += 1;
                    flags.push((canonical, None));
                }
                _ => flags.push((canonical, None)),
            }
            continue;
        }
        let v = words.get(i)?;
        if v.text.starts_with('-') {
            return None;
        }
        flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
    }
    Some(Args {
        flags: last_wins(flags),
        operands,
    })
}
