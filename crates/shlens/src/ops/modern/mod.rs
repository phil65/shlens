//! The modern replacements of classic Unix tools (most of them written in Rust): `fd`,
//! `eza`, `bat`, `dust`, `sd`, `jaq`, `delta`, `hyperfine`, `just`, `zoxide`, … Each is
//! described like its classic counterpart ("find `.rs` files under src", "show
//! src/main.rs"), so a reader doesn't have to know the tool.
//!
//! Nearly all of them read their arguments with clap: [`clap`] reads them the same way
//! from a table per tool, checked against the binaries (see each module). An option or a
//! subcommand not in a table leaves the command unknown; so does a configuration a prefix
//! assignment (or `env`) points the tool to, when it can add options or commands.

mod csv;
mod data;
mod extra;
mod files;
mod fnm;
mod nu;
mod run;
mod search;
mod skim;
mod trash;

pub(crate) use files::{fd_each, fd_runs};
pub(crate) use nu::nu_embedded;
pub(crate) use run::{JustDir, RunShell, direct_words, hyperfine_runs, just_runs, watchexec_runs};
pub(crate) use trash::{Jump, z_jump, zoxide_cmd};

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
        "hyperfine" => run::hyperfine(cx),
        "watchexec" => run::watchexec(cx),
        "just" => run::just(cx),
        "zoxide" => trash::zoxide(cx),
        "z" | "zi" => trash::z(cx),
        "trash" | "trash-put" => trash::trash(cx),
        "rip" => trash::rip(cx),
        "ouch" => trash::ouch(cx),
        "fzf" => extra::fzf(cx),
        "typos" => extra::typos(cx),
        "taplo" => extra::taplo(cx),
        "dprint" => extra::dprint(cx),
        "git-cliff" => extra::git_cliff(cx),
        "htmlq" => extra::htmlq(cx),
        "tldr" => extra::tldr(cx),
        "glow" => extra::glow(cx),
        "mdcat" => extra::mdcat(cx),
        "btm" => extra::btm(cx),
        "sk" => skim::sk(cx),
        "jless" => skim::jless(cx),
        "xsv" => csv::xsv(cx),
        "qsv" => csv::qsv(cx),
        "nu" => nu::nu(cx),
        "fnm" => fnm::fnm(cx),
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
    /// Exactly this many words (`hyperfine -P VAR MIN MAX`): one entry per word.
    Count(usize),
    /// One or more words up to the next option (clap's `num_args(1..)`): one entry per word.
    Many,
    /// Any number of words up to the next option (`num_args(0..)`); none: one entry
    /// without a value.
    AnyMany,
    /// All the words that follow, options too (`just -c CMD…`), joined.
    Rest,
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
/// to a `;`, `=2` / `=3` that many words, `=+` one or more, `=%` any number, `=!` all
/// the rest.
pub(super) fn lookup(table: &'static str, name: &str) -> Option<Opt> {
    table.split_ascii_whitespace().find_map(|word| {
        let (names, takes) = if let Some(n) = word.strip_suffix("=?") {
            (n, Takes::Attached)
        } else if let Some(n) = word.strip_suffix("=2") {
            (n, Takes::Count(2))
        } else if let Some(n) = word.strip_suffix("=3") {
            (n, Takes::Count(3))
        } else if let Some(n) = word.strip_suffix("=+") {
            (n, Takes::Many)
        } else if let Some(n) = word.strip_suffix("=%") {
            (n, Takes::AnyMany)
        } else if let Some(n) = word.strip_suffix("=!") {
            (n, Takes::Rest)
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
    /// Where the words of the `=;` and `=!` options stand among the words read (their
    /// values are these words joined): the command `fd -x` and `just -c` run.
    pub runs: Vec<(&'static str, std::ops::Range<usize>)>,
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
/// shell may split ([`may_split`](super::may_split)).
pub(super) fn clap<'a>(words: &'a [Word], table: &'static str) -> Option<Parsed<'a>> {
    clap_with(words, table, false)
}

/// [`clap`]; with `trailing`, the first operand ends the options: it and every word
/// after it are operands (clap's `trailing_var_arg`).
pub(super) fn clap_with<'a>(
    words: &'a [Word],
    table: &'static str,
    trailing: bool,
) -> Option<Parsed<'a>> {
    let mut flags: Vec<(&'static str, Option<Word>)> = Vec::new();
    let mut runs = Vec::new();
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
            if trailing {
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
            let o = lookup(table, &format!("--{name}"))?;
            match (o.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing | Takes::Attached, None) => flags.push((o.canonical, None)),
                (Takes::Until | Takes::Count(_) | Takes::Rest, Some(_)) => return None,
                (_, Some(v)) => flags.push((o.canonical, Some(attached_value(w, v)?))),
                (takes, None) => {
                    take_values(words, &mut i, o.canonical, takes, &mut flags, &mut runs)?
                }
            }
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            let o = lookup(table, &format!("-{c}"))?;
            let rest = &cluster[pos + c.len_utf8()..];
            match o.takes {
                Takes::Nothing => {
                    flags.push((o.canonical, None));
                    continue;
                }
                Takes::Attached => match rest.strip_prefix('=') {
                    Some(v) => flags.push((o.canonical, Some(attached_value(w, v)?))),
                    None if rest.is_empty() => flags.push((o.canonical, None)),
                    None => return None,
                },
                Takes::Until | Takes::Count(_) | Takes::Rest if !rest.is_empty() => return None,
                _ if !rest.is_empty() => {
                    let v = attached_value(w, rest.strip_prefix('=').unwrap_or(rest))?;
                    flags.push((o.canonical, Some(v)));
                }
                takes => take_values(words, &mut i, o.canonical, takes, &mut flags, &mut runs)?,
            }
            break;
        }
    }
    Some(Parsed {
        flags,
        operands,
        runs,
    })
}

/// The values of an option from the words after it, as [`Takes`] says.
fn take_values(
    words: &[Word],
    i: &mut usize,
    name: &'static str,
    takes: Takes,
    flags: &mut Vec<(&'static str, Option<Word>)>,
    runs: &mut Vec<(&'static str, std::ops::Range<usize>)>,
) -> Option<()> {
    let option = |w: &Word| w.text.len() > 1 && w.text.starts_with('-');
    // A word of its own: no option, and one word when the shell expands it.
    let value = |i: &mut usize| -> Option<Word> {
        let w = words.get(*i)?;
        if option(w) {
            return None;
        }
        next_value(words, i).cloned()
    };
    match takes {
        Takes::Nothing | Takes::Attached => flags.push((name, None)),
        Takes::Value => flags.push((name, Some(value(i)?))),
        Takes::Optional => match words.get(*i) {
            Some(w) if !option(w) => flags.push((name, Some(value(i)?))),
            _ => flags.push((name, None)),
        },
        Takes::Until => {
            let start = *i;
            flags.push((name, Some(until(words, i)?)));
            // The `;` that ends them is no word of the command.
            let end = if words
                .get(*i - 1)
                .is_some_and(|w| w.text == ";" && !w.dynamic)
            {
                *i - 1
            } else {
                *i
            };
            runs.push((name, start..end));
        }
        Takes::Count(n) => {
            for _ in 0..n {
                flags.push((name, Some(value(i)?)));
            }
        }
        Takes::Many | Takes::AnyMany => {
            let mut n = 0;
            while words.get(*i).is_some_and(|w| !option(w) && w.text != "--") {
                flags.push((name, Some(value(i)?)));
                n += 1;
            }
            if n == 0 {
                if takes == Takes::Many {
                    return None;
                }
                flags.push((name, None));
            }
        }
        Takes::Rest => {
            let rest = joined(words.get(*i..).unwrap_or_default())?;
            runs.push((name, *i..words.len()));
            *i = words.len();
            flags.push((name, Some(rest)));
        }
    }
    Some(())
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
    w.braces = words.iter().any(|w| w.braces);
    w.quoted = words.iter().any(|w| w.quoted);
    Some(w)
}

/// Where the tools find their configuration files (`~/.config/…`): set for the command,
/// they point it to a configuration shlens can't see.
pub(super) const CONFIG_HOME: &[&str] = &["HOME", "XDG_CONFIG_HOME"];

/// Whether a word stands for what `find -exec` / `xargs -I` put in (`{}`): a different
/// word each time, where the handler needs to know which word it is.
pub(super) fn has_placeholder(cx: &Cx, w: &Word) -> bool {
    cx.io
        .placeholder
        .as_ref()
        .is_some_and(|(token, _)| w.text.contains(token.as_str()))
}

/// Whether a prefix assignment (or `env`) sets one of `names` for the command: a
/// configuration shlens can't see.
pub(super) fn env_set(cx: &Cx, names: &[&str]) -> bool {
    cx.cmd.env.iter().any(|a| names.contains(&a.name.as_str()))
}

/// Where the first operand stands (`words.len()` when there is none, or only after `--`:
/// clap takes no subcommand there), reading the options before it with `table` as
/// [`clap`] does: where a subcommand would be. `None` for an option not in the table or a
/// missing value.
pub(super) fn first_operand(words: &[Word], table: &'static str) -> Option<usize> {
    let mut i = 0;
    let mut flags = Vec::new();
    let mut runs = Vec::new();
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            return Some(words.len());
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
                (_, Some(_)) => {}
                (takes, None) => {
                    take_values(words, &mut i, o.canonical, takes, &mut flags, &mut runs)?
                }
            }
            continue;
        }
        for (pos, c) in t[1..].char_indices() {
            let o = lookup(table, &format!("-{c}"))?;
            if o.takes == Takes::Nothing {
                continue;
            }
            if t[1 + pos + c.len_utf8()..].is_empty() && o.takes != Takes::Attached {
                take_values(words, &mut i, o.canonical, o.takes, &mut flags, &mut runs)?;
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
        runs: Vec::new(),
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
