//! Strict option parser for `git` subcommands (`parse-options.c`, `setup_revisions` and
//! `diff_opt_parse`, verified against git 2.53.0).
//!
//! Table syntax (space-separated option specs, multiple tables searched in order):
//! - Names joined by `|`: `-v|--[no-]verbose`, `-m|--[no-]message=`, `--no-index`
//! - `--[no-]name` accepts both `--name` (with the spec's value mode) and `--no-name`
//!   (always a switch, canonicalized to `--no-name`; a value like `--no-name=x` fails)
//! - Value suffix after the names:
//!   - (none): switch (`Takes::Nothing`)
//!   - `=`: required value, attached or next word (`Takes::Required`)
//!   - `=?`: optional attached-only value (`PARSE_OPT_OPTARG`, never takes next word)
//!   - `==`: required attached-only value (`--format=%H`, never takes next word)
//!   - `=+`: optional next-word value (`PARSE_OPT_LASTARG_DEFAULT`: attached, or next word
//!     if present and not `--`, else `None`)
//!   - `=^`: required next-word-only value (`rev-parse --git-path PATH`: `=` is not valid)

use crate::ir::Word;
use crate::ops::search::{attached_value, next_value};
use crate::ops::{Args, may_split, shell_changes};

pub(super) type Table = &'static str;

/// How a git subcommand reads its options.
#[derive(Clone, Copy)]
pub(super) struct GitSyntax {
    /// Long options may be shortened to a unique unambiguous prefix (`parse-options.c`).
    pub abbreviate: bool,
    /// Options may follow non-option operands.
    pub permute: bool,
    /// Bare `-<N>` (all ASCII digits) is accepted as `("-#", Some(N))` unless an explicit
    /// digit option (e.g. `-2`, `-3`) matches in the tables.
    pub number: bool,
}

/// Standard `parse-options.c`: abbreviated long names, options anywhere.
pub(super) const PARSE_OPT: GitSyntax = GitSyntax {
    abbreviate: true,
    permute: true,
    number: false,
};

/// `parse-options.c` with bare `-<N>` count/context (`grep`, `stash list`).
pub(super) const PARSE_OPT_NUM: GitSyntax = GitSyntax {
    abbreviate: true,
    permute: true,
    number: true,
};

/// `setup_revisions` / `diff_opt_parse`: exact long names, options anywhere, `-<N>`.
pub(super) const REV_DIFF: GitSyntax = GitSyntax {
    abbreviate: false,
    permute: true,
    number: true,
};

/// Exact long names only, options anywhere, no `-<N>` (`rev-parse`).
pub(super) const EXACT_GIT: GitSyntax = GitSyntax {
    abbreviate: false,
    permute: true,
    number: false,
};

/// Exact long names, stop at first non-option operand (`bisect`, `submodule` pre-action).
pub(super) const STOP_AT_OPERAND: GitSyntax = GitSyntax {
    abbreviate: false,
    permute: false,
    number: false,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Takes {
    Nothing,
    Required,
    OptionalAttached,
    RequiredAttached,
    LastArgDefault,
    RequiredSeparate,
}

#[derive(Clone, Debug)]
struct Match {
    canonical: String,
    takes: Takes,
}

/// Result of parsing a git subcommand's arguments.
pub(super) enum Parsed<'a> {
    /// `--help` (or `-h` when not an option of the subcommand, or `-h` alone) was passed.
    Help,
    /// Valid options and operands, preserving the `--` boundary.
    Args {
        args: Args<'a>,
        after: Option<&'a [Word]>,
    },
}

/// Parse `words` strictly against `tables` (checked in order: an earlier table's exact
/// name shadows a later table's). Returns `None` on any unknown option, ambiguous
/// abbreviation, missing/unexpected value, shell-changeable option name, or splittable
/// option value.
pub(super) fn parse<'a>(
    words: &'a [Word],
    tables: &[Table],
    syntax: GitSyntax,
) -> Option<Parsed<'a>> {
    // `git SUB -h` alone always prints usage, even when `-h` is a real flag (`grep`, `ls-remote`).
    if matches!(words, [w] if w.text == "-h" && !w.dynamic && !may_split(w)) {
        return Some(Parsed::Help);
    }

    let mut flags: Vec<(String, Option<Word>)> = Vec::new();
    let mut operands: Vec<&'a Word> = Vec::new();
    let mut after: Option<&'a [Word]> = None;
    let mut saw_help = false;
    let mut i = 0;

    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" {
            after = Some(&words[i..]);
            break;
        }
        if t == "-" || !t.starts_with('-') {
            operands.push(w);
            if !syntax.permute {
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
            if shell_changes(w, name) {
                return None;
            }
            if name == "help" {
                if attached.is_some() {
                    return None;
                }
                saw_help = true;
                continue;
            }
            let m = lookup_long(tables, name, syntax.abbreviate)?;
            match (m.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing | Takes::OptionalAttached, None) => {
                    flags.push((m.canonical, None));
                }
                (
                    Takes::Required
                    | Takes::OptionalAttached
                    | Takes::RequiredAttached
                    | Takes::LastArgDefault,
                    Some(v),
                ) => {
                    flags.push((m.canonical, Some(attached_value(w, v)?)));
                }
                (Takes::Required | Takes::RequiredSeparate, None) => {
                    flags.push((m.canonical, Some(next_value(words, &mut i)?.clone())));
                }
                (Takes::RequiredAttached, None) | (Takes::RequiredSeparate, Some(_)) => {
                    return None;
                }
                (Takes::LastArgDefault, None) => {
                    if let Some(next) = words.get(i) {
                        if next.text == "--" || may_split(next) {
                            return None;
                        }
                        i += 1;
                        flags.push((m.canonical, Some(next.clone())));
                    } else {
                        flags.push((m.canonical, None));
                    }
                }
            }
            continue;
        }

        // Short option or cluster (`-sb`, `-am msg`, `-uno`, `-U3`, `-5`).
        let cluster = &t[1..];
        if cluster.is_empty() {
            return None;
        }
        if cluster.starts_with(|c: char| c.is_ascii_digit()) {
            // Check explicit digit option first (e.g. `-2`, `-3`, `-0`..`-9`).
            if cluster.len() == 1
                && let Some(m) = lookup_short(tables, cluster.chars().next().unwrap())
                && m.takes == Takes::Nothing
            {
                flags.push((m.canonical, None));
                continue;
            }
            if syntax.number && cluster.chars().all(|c| c.is_ascii_digit()) {
                if shell_changes(w, cluster) {
                    return None;
                }
                flags.push(("-#".into(), Some(attached_value(w, cluster)?)));
                continue;
            }
            return None;
        }

        for (pos, c) in cluster.char_indices() {
            if shell_changes(w, &c.to_string()) {
                return None;
            }
            let Some(m) = lookup_short(tables, c) else {
                if c == 'h' && pos == 0 && cluster.len() == 1 {
                    saw_help = true;
                    break;
                }
                return None;
            };
            let rest = &cluster[pos + c.len_utf8()..];
            match m.takes {
                Takes::Nothing => {
                    flags.push((m.canonical, None));
                    continue;
                }
                Takes::OptionalAttached if rest.is_empty() => {
                    flags.push((m.canonical, None));
                }
                Takes::Required | Takes::OptionalAttached | Takes::RequiredAttached
                    if !rest.is_empty() =>
                {
                    flags.push((m.canonical, Some(attached_value(w, rest)?)));
                }
                Takes::Required | Takes::RequiredSeparate if rest.is_empty() => {
                    flags.push((m.canonical, Some(next_value(words, &mut i)?.clone())));
                }
                Takes::LastArgDefault => {
                    if !rest.is_empty() {
                        flags.push((m.canonical, Some(attached_value(w, rest)?)));
                    } else if let Some(next) = words.get(i) {
                        if next.text == "--" || may_split(next) {
                            return None;
                        }
                        i += 1;
                        flags.push((m.canonical, Some(next.clone())));
                    } else {
                        flags.push((m.canonical, None));
                    }
                }
                _ => return None,
            }
            break;
        }
    }

    if saw_help {
        return Some(Parsed::Help);
    }
    Some(Parsed::Args {
        args: Args { flags, operands },
        after,
    })
}

/// Split a spec token into `(names_part, takes)`.
fn parse_spec(word: &str) -> (&str, Takes) {
    if let Some(names) = word.strip_suffix("=?") {
        (names, Takes::OptionalAttached)
    } else if let Some(names) = word.strip_suffix("==") {
        (names, Takes::RequiredAttached)
    } else if let Some(names) = word.strip_suffix("=+") {
        (names, Takes::LastArgDefault)
    } else if let Some(names) = word.strip_suffix("=^") {
        (names, Takes::RequiredSeparate)
    } else if let Some(names) = word.strip_suffix('=') {
        (names, Takes::Required)
    } else {
        (word, Takes::Nothing)
    }
}

/// Canonical positive long name (or short if no long name) for a spec's `names` part.
fn canonical_positive(names: &str) -> String {
    for part in names.split('|') {
        if let Some(rest) = part.strip_prefix("--[no-]") {
            return format!("--{rest}");
        }
        if part.starts_with("--") {
            return part.to_string();
        }
    }
    names.split('|').next().unwrap_or(names).to_string()
}

/// Canonical negative name for a `--[no-]...` spec.
fn canonical_negative(names: &str) -> String {
    for part in names.split('|') {
        if let Some(rest) = part.strip_prefix("--[no-]") {
            return format!("--no-{rest}");
        }
    }
    String::new()
}

fn lookup_short(tables: &[Table], c: char) -> Option<Match> {
    let mut needle = [b'-', 0, 0, 0, 0];
    let len = c.encode_utf8(&mut needle[1..]).len();
    let target = std::str::from_utf8(&needle[..1 + len]).ok()?;
    for table in tables {
        for word in table.split_ascii_whitespace() {
            let (names, takes) = parse_spec(word);
            if names.split('|').any(|p| p == target) {
                return Some(Match {
                    canonical: canonical_positive(names),
                    takes,
                });
            }
        }
    }
    None
}

fn lookup_long(tables: &[Table], name: &str, abbreviate: bool) -> Option<Match> {
    if name.is_empty() {
        return None;
    }
    let full = format!("--{name}");
    // 1. Exact match (earlier table wins).
    for table in tables {
        for word in table.split_ascii_whitespace() {
            let (names, takes) = parse_spec(word);
            for part in names.split('|') {
                if let Some(base) = part.strip_prefix("--[no-]") {
                    if name == base {
                        return Some(Match {
                            canonical: canonical_positive(names),
                            takes,
                        });
                    }
                    if name.strip_prefix("no-") == Some(base) {
                        return Some(Match {
                            canonical: canonical_negative(names),
                            takes: Takes::Nothing,
                        });
                    }
                } else if part == full {
                    return Some(Match {
                        canonical: canonical_positive(names),
                        takes,
                    });
                }
            }
        }
    }
    if !abbreviate {
        return None;
    }

    // 2. Unique prefix match across all tables (including `--help`!).
    let mut matched: Option<Match> = None;
    if "help".starts_with(name) {
        // An abbreviation that could also mean `--help` is ambiguous unless nothing else matches.
        // We don't auto-abbreviate to `--help` here (git requires `--hel`? Actually git treats
        // `--hel` as `--help` when unique; returning `None` if ambiguous is safe).
        return None;
    }
    for table in tables {
        for word in table.split_ascii_whitespace() {
            let (names, takes) = parse_spec(word);
            for part in names.split('|') {
                if let Some(base) = part.strip_prefix("--[no-]") {
                    if base.starts_with(name) {
                        let cand = Match {
                            canonical: canonical_positive(names),
                            takes,
                        };
                        if let Some(prev) = &matched {
                            if prev.canonical != cand.canonical {
                                return None;
                            }
                        } else {
                            matched = Some(cand);
                        }
                    }
                    let neg = format!("no-{base}");
                    if neg.starts_with(name) {
                        let cand = Match {
                            canonical: canonical_negative(names),
                            takes: Takes::Nothing,
                        };
                        if let Some(prev) = &matched {
                            if prev.canonical != cand.canonical {
                                return None;
                            }
                        } else {
                            matched = Some(cand);
                        }
                    }
                } else if let Some(base) = part.strip_prefix("--")
                    && base.starts_with(name)
                {
                    let cand = Match {
                        canonical: canonical_positive(names),
                        takes,
                    };
                    if let Some(prev) = &matched {
                        if prev.canonical != cand.canonical {
                            return None;
                        }
                    } else {
                        matched = Some(cand);
                    }
                }
            }
        }
    }
    matched
}

/// The operands before and after `--`.
pub(super) fn all_operands<'a>(a: &Args<'a>, after: Option<&'a [Word]>) -> Vec<&'a Word> {
    a.operands
        .iter()
        .copied()
        .chain(after.unwrap_or_default())
        .collect()
}
