//! `rsync`: copies files to or from another machine (`host:path` over a remote shell,
//! `host::module` and `rsync://host/module` from an rsync daemon) or between local paths.
//!
//! As with `scp`, remote paths are no files of this machine. The option table follows
//! `rsync --help` and `man rsync` (3.5.2, plus the hidden aliases it accepts); an option
//! not in it, one that runs a program shlens can't vouch for (`-e` other than ssh with
//! options the ssh handler knows to be harmless, `RSYNC_CONNECT_PROG`), one sent to the
//! other side only (`-M`), batch reading and daemon or server modes leave the command
//! unknown.

use super::remote::{SshMode, plain, runtime_words, ssh_args};
use super::system::{help_op, version_op};
use super::{Cx, OpExt, list, op, q, sub_word};
use crate::ir::{Category, Matching, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    (cx.name == "rsync").then(|| rsync(cx)).flatten()
}

/// The options of rsync: each word names one option, its names joined with `|`
/// (`-n|--dry-run`); `=` after it: it takes a value. Left out: `-M` / `--remote-option`,
/// `--only-write-batch` (the destination is not changed), `--read-batch` (the source is
/// the batch), and the daemon and server options (`--daemon`, `--detach`, `--config`,
/// `--dparam`, `--server`, `--sender`).
const OPTIONS: &str = "-v|--verbose --info= --debug= --stderr= -q|--quiet --no-motd \
    -c|--checksum -a|--archive -r|--recursive --i-r|--inc-recursive --no-i-r|--no-inc-recursive \
    -R|--relative --i-d|--implied-dirs --no-i-d|--no-implied-dirs -b|--backup --backup-dir= \
    --suffix= -u|--update --inplace --append --append-verify -d|--dirs --old-d|--old-dirs \
    --mkpath -l|--links -L|--copy-links --copy-unsafe-links --safe-links --insecure-links \
    --confine-root= --munge-links -k|--copy-dirlinks -K|--keep-dirlinks -H|--hard-links \
    -p|--perms -E|--executability --chmod= -A|--acls -X|--xattrs -o|--owner -g|--group \
    --devices --copy-devices --write-devices --specials --drop-D -D -t|--times -U|--atimes \
    --open-noatime -N|--crtimes -O|--omit-dir-times -J|--omit-link-times --super --fake-super \
    -S|--sparse --preallocate -n|--dry-run -W|--whole-file --no-W|--no-whole-file \
    --cc|--checksum-choice= -x|--one-file-system -B|--block-size= -e|--rsh= --rsync-path= \
    --ignore-non-existing|--existing --ignore-existing \
    --remove-sent-files|--remove-source-files --del --delete --delete-before --delete-during \
    --delete-delay --delete-after --delete-excluded --ignore-missing-args --delete-missing-args \
    --ignore-errors --force --max-delete= --max-size= --min-size= --max-alloc= --partial \
    --partial-dir= --delay-updates --delay-symlinks -m|--prune-empty-dirs --numeric-ids \
    --usermap= --groupmap= --chown= --timeout= --contimeout= -I|--ignore-times --size-only \
    -@|--modify-window= -T|--temp-dir= -y|--fuzzy --compare-dest= --copy-dest= --link-dest= \
    -z|--compress --old-compress --new-compress --zc|--compress-choice= \
    --zl|--compress-level= --zt|--compress-threads= --skip-compress= -C|--cvs-exclude \
    -f|--filter= -F --exclude= --exclude-from= --include= --include-from= --files-from= \
    -0|--from0 --old-args -s|--protect-args|--secluded-args --trust-sender --copy-as= \
    --address= --port= --sockopts= --blocking-io --outbuf= --stats -8|--8-bit-output \
    -h|--human-readable --progress -P -i|--itemize-changes --log-format|--out-format= \
    --log-file= --log-file-format= --password-file= --early-input= --list-only --bwlimit= \
    --time-limit|--stop-after= --stop-at= --fsync --write-batch= --protocol= --iconv= \
    --checksum-seed= -4|--ipv4 -6|--ipv6 --nice= --no-nice -V|--version --help --qsort \
    --msgs2stderr \
    --no-8|--no-8-bit-output --no-A|--no-acls --no-append --no-atimes|--no-U --no-backup \
    --no-blocking-io --no-bwlimit --no-c|--no-checksum --no-compress|--no-z --no-contimeout \
    --no-crtimes|--no-N --no-d|--no-dirs --no-D --no-delay-symlinks --no-delay-updates \
    --no-devices --no-force --no-from0 --no-fuzzy|--no-y --no-g|--no-group \
    --no-h|--no-human-readable --no-H|--no-hard-links --no-i|--no-itemize-changes --no-iconv \
    --no-ignore-errors --no-inplace --no-insecure-links --no-J|--no-omit-link-times \
    --no-l|--no-links --no-m|--no-prune-empty-dirs --no-mkpath --no-msgs2stderr \
    --no-munge-links --no-numeric-ids --no-o|--no-owner --no-O|--no-omit-dir-times \
    --no-old-args --no-one-file-system|--no-x --no-open-noatime --no-p|--no-perms \
    --no-partial --no-progress --no-s|--no-protect-args|--no-secluded-args --no-r|--no-recursive \
    --no-R|--no-relative --no-S|--no-sparse --no-specials --no-super --no-t|--no-times \
    --no-timeout --no-v|--no-verbose --no-write-devices --no-X|--no-xattrs";

/// The options given, by canonical name, with their values.
type Flags = Vec<(&'static str, Option<Word>)>;

/// An option of [`OPTIONS`]: its canonical (last) name and whether it takes a value.
fn lookup(name: &str) -> Option<(&'static str, bool)> {
    OPTIONS.split_ascii_whitespace().find_map(|entry| {
        let (names, value) = match entry.strip_suffix('=') {
            Some(n) => (n, true),
            None => (entry, false),
        };
        let canonical = names.rsplit('|').next().unwrap_or(names);
        names
            .split('|')
            .any(|n| n == name)
            .then_some((canonical, value))
    })
}

/// The options (by canonical name) and operands, read as rsync's parser (popt) does:
/// `-avz` clusters, `-essh` / `-e=ssh` / `-e ssh`, `--rsh=ssh` / `--rsh ssh` (the next
/// word even when it starts with `-`), options after operands, `--`. `None` for an option
/// not in the table, a missing value, a value given to a switch, an option word only known
/// at runtime, and a value of its own word that may become several words (an unquoted
/// glob, a variable, a brace list).
fn popt(words: &[Word]) -> Option<(Flags, Vec<&Word>)> {
    let mut flags = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    // A value of its own word: one word when the shell expands it.
    let next = |i: &mut usize| -> Option<Word> {
        let v = words.get(*i)?;
        *i += 1;
        plain(v).then(|| v.clone())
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
        // An option word only known at runtime may be several, or none. (An unquoted
        // glob attached to an option, `--exclude=*.log`, only matches files named like
        // the option.)
        if w.dynamic || t.contains('\\') || super::may_expand_braces(w) {
            return None;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            let (canonical, value) = lookup(&format!("--{name}"))?;
            let v = match (value, attached) {
                (false, Some(_)) => return None,
                (false, None) => None,
                (true, Some(v)) => Some(sub_word(w, v)),
                (true, None) => Some(next(&mut i)?),
            };
            flags.push((canonical, v));
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            let (canonical, value) = lookup(&format!("-{c}"))?;
            if !value {
                flags.push((canonical, None));
                continue;
            }
            let rest = &cluster[pos + c.len_utf8()..];
            // popt drops an `=` between a short option and its value; `-e=` is an empty
            // value, not the next word.
            let v = match rest.strip_prefix('=') {
                Some(v) => sub_word(w, v),
                None if rest.is_empty() => next(&mut i)?,
                None => sub_word(w, rest),
            };
            flags.push((canonical, Some(v)));
            break;
        }
    }
    Some((flags, operands))
}

/// A remote operand as rsync reads it: `rsync://…`, or a colon before any slash
/// (`host:path`, `host::module`, `:path` for the host of the operand before).
fn is_remote(t: &str) -> bool {
    if t.starts_with("rsync://") {
        return true;
    }
    match (t.find(':'), t.find('/')) {
        (Some(colon), Some(slash)) => colon < slash,
        (Some(_), None) => true,
        _ => false,
    }
}

/// The host of a remote operand: "`web1`" for `deploy@web1:/x` → "`deploy@web1`", the
/// URL's host for `rsync://`; empty for `:path`.
fn host(t: &str) -> &str {
    let uri = t.strip_prefix("rsync://");
    let rest = uri.unwrap_or(t);
    // An IPv6 address is in brackets: `[::1]:/x`, `user@[2001:db8::1]:/x`.
    let from = match rest.find('[') {
        Some(b) if b == 0 || rest[..b].ends_with('@') => rest[b..].find(']').map_or(b, |e| b + e),
        _ => 0,
    };
    let stops: &[char] = if uri.is_some() { &['/', ':'] } else { &[':'] };
    let end = rest[from..].find(stops).map_or(rest.len(), |e| from + e);
    &rest[..end]
}

/// What the remote shell (`-e`, `RSYNC_RSH`) reads and writes here: `ssh` with options
/// that change nothing about what runs where; `None` for anything else.
fn remote_shell(w: &Word) -> Option<(Vec<Word>, Vec<Word>)> {
    // rsync splits the command at spaces and honours quotes (not read here). A tab or a
    // line break stays inside a word (checked with rsync 3.5.2); ssh may read such a
    // word differently than shlens does, so the command stays unknown.
    if w.dynamic || w.text.contains(['\'', '"', '\\', '\t', '\n', '\r']) {
        return None;
    }
    let mut parts = w.text.split(' ').filter(|p| !p.is_empty());
    let program = parts.next()?;
    if program.rsplit('/').next() != Some("ssh") {
        return None;
    }
    let mut args: Vec<Word> = parts.map(|p| sub_word(w, p)).collect();
    // rsync adds the host (and the rsync command to run there).
    args.push(sub_word(w, "host"));
    let s = ssh_args(&args)?;
    let harmless = s.mode == SshMode::Connect
        && s.destination.is_some_and(|d| d.text == "host")
        && s.command.is_empty()
        && !s.no_command
        && !s.background
        && s.forwards.is_empty()
        && !s.other_forwards;
    if !harmless {
        return None;
    }
    let reads = s.keys.iter().chain(&s.config_file).cloned().collect();
    Some((reads, s.log.into_iter().collect()))
}

/// Folders of the receiving side, and whether they are written (else read).
const RECEIVER_DIRS: &[(&str, bool)] = &[
    ("--backup-dir", true),
    ("--temp-dir", true),
    ("--partial-dir", true),
    ("--compare-dest", false),
    ("--copy-dest", false),
    ("--link-dest", false),
];

/// A `--filter` rule that reads a file here: `merge FILE`, `. FILE` (with modifiers);
/// `None` for a rule shlens can't read.
fn filter_file(rule: &Word) -> Option<Option<Word>> {
    if rule.dynamic {
        return None;
    }
    let t = rule.text.trim_start();
    let (head, tail) = t.split_once([' ', '_']).unwrap_or((t, ""));
    let keyword = head.split(',').next().unwrap_or(head);
    let merges = keyword == "merge" || keyword.starts_with('.');
    let per_dir = keyword == "dir-merge" || keyword.starts_with(':');
    if !merges {
        // `dir-merge` / `:` read files of the tree being sent.
        return (!per_dir || !tail.is_empty()).then_some(None);
    }
    let file = tail.trim();
    (!file.is_empty()).then(|| Some(sub_word(rule, file)))
}

fn rsync(cx: &Cx) -> Option<Operation> {
    if runtime_words(cx) {
        return None;
    }
    let (flags, operands) = popt(cx.args)?;
    let has = |name: &str| flags.iter().any(|(f, _)| *f == name);
    let value = |name: &str| {
        flags
            .iter()
            .rev()
            .find(|(f, _)| *f == name)
            .and_then(|(_, v)| v.as_ref())
    };
    if has("--help") || (cx.args.len() == 1 && cx.args[0].text == "-h") {
        return Some(help_op("rsync"));
    }
    if has("--version") {
        return Some(version_op("rsync"));
    }
    if cx.cmd.env.iter().any(|a| a.name == "RSYNC_CONNECT_PROG") {
        return None;
    }
    // Every operand must be one word whose side is known; the destination can't be a glob
    // (it may be several words), nor can a single operand (`rsync dir/*` copies one match
    // into the last) unless it is listed anyway.
    let (last, _) = operands.split_last()?;
    let list_only = has("--list-only");
    if operands
        .iter()
        .any(|w| w.dynamic || w.text.contains('\\') || super::may_expand_braces(w))
        || (last.glob && !list_only)
    {
        return None;
    }
    let listing = operands.len() == 1 || list_only;
    let (sources, dst): (&[&Word], Option<&Word>) = match operands.split_last() {
        Some((d, s)) if operands.len() > 1 => (s, Some(*d)),
        _ => (&operands[..], None),
    };
    // All sources on one side (remote ones from one host), and not both sides remote.
    let remote_src = sources.first().is_some_and(|w| is_remote(&w.text));
    let first_host = sources.first().map_or("", |w| host(&w.text));
    if sources.iter().any(|w| {
        is_remote(&w.text) != remote_src
            || (remote_src && !host(&w.text).is_empty() && host(&w.text) != first_host)
    }) {
        return None;
    }
    let remote_dst = dst.is_some_and(|d| is_remote(&d.text));
    if remote_src && remote_dst {
        return None;
    }
    let remote = remote_src || remote_dst;
    let dry_run = has("--dry-run");
    let delete = [
        "--del",
        "--delete",
        "--delete-before",
        "--delete-during",
        "--delete-delay",
        "--delete-after",
        "--delete-excluded",
        "--delete-missing-args",
    ]
    .iter()
    .any(|f| has(f));
    let remove_sources = has("--remove-source-files");
    let recursive = flags
        .iter()
        .rev()
        .find_map(|(f, _)| match *f {
            "--recursive" | "--archive" => Some(true),
            "--no-recursive" => Some(false),
            _ => None,
        })
        .unwrap_or(false);
    let rsync_path = value("--rsync-path");
    // A local destination: the receiving side is this machine.
    let local_dst = dst.filter(|_| !remote_dst && !listing);
    // Files the options read and write here, in the order given.
    let mut reads: Vec<Target> = Vec::new();
    let mut writes: Vec<Target> = Vec::new();
    let mut rsh_given = false;
    for (f, v) in &flags {
        let Some(v) = v else { continue };
        let stdin_or = |v: &Word| {
            if v.text == "-" {
                Target::Stdin
            } else {
                cx.target(v)
            }
        };
        match *f {
            "--rsh" => {
                rsh_given = true;
                let (r, w) = remote_shell(v)?;
                reads.extend(r.iter().map(|w| cx.target(w)));
                writes.extend(w.iter().map(|w| cx.target(w)));
            }
            "--exclude-from" | "--include-from" | "--password-file" => reads.push(stdin_or(v)),
            "--files-from" if is_remote(&v.text) => {}
            "--files-from" => reads.push(stdin_or(v)),
            "--early-input" => reads.push(cx.target(v)),
            "--filter" => reads.extend(filter_file(v)?.map(|w| stdin_or(&w))),
            "--log-file" => writes.push(cx.target(v)),
            "--write-batch" if dry_run => return None,
            "--write-batch" => {
                writes.push(cx.target(v));
                writes.push(cx.target(&sub_word(v, &format!("{}.sh", v.text))));
            }
            name => {
                let Some(&(_, written)) = RECEIVER_DIRS.iter().find(|(n, _)| *n == name) else {
                    continue;
                };
                if local_dst.is_none() || (dry_run && written) {
                    continue;
                }
                if !v.text.starts_with(['/', '~']) {
                    // Relative to the destination folder, or (`--partial-dir`, without
                    // `..`) inside it.
                    if name == "--partial-dir" && !v.text.split('/').any(|s| s == "..") {
                        continue;
                    }
                    return None;
                }
                if written {
                    writes.push(cx.target(v));
                } else {
                    reads.push(cx.target(v));
                }
            }
        }
    }
    if !rsh_given && let Some(a) = cx.cmd.env.iter().rev().find(|a| a.name == "RSYNC_RSH") {
        let (r, w) = remote_shell(a.value.as_ref()?)?;
        reads.extend(r.iter().map(|w| cx.target(w)));
        writes.extend(w.iter().map(|w| cx.target(w)));
    }
    let show = |w: &Word| {
        if is_remote(&w.text) {
            q(&w.text)
        } else {
            cx.show(w)
        }
    };
    let local_sources: Vec<&Word> = sources.iter().copied().filter(|_| !remote_src).collect();
    let rec = if recursive {
        " (with everything inside)"
    } else {
        ""
    };
    let mut src = list(sources.iter().map(|w| show(w)).collect());
    if let Some(l) = value("--files-from") {
        let from = if l.text == "-" {
            "the input".to_string()
        } else if is_remote(&l.text) {
            q(&l.text)
        } else {
            cx.show(l)
        };
        src = format!("the files listed in {from} from {src}");
    }
    let remote_host = if remote_src {
        first_host
    } else {
        dst.map_or("", |d| host(&d.text))
    };
    // A command run there (`--rsync-path`) changes what may happen there.
    let runs_there = remote && rsync_path.is_some();
    let asked = if runs_there {
        Category::Send
    } else {
        Category::Fetch
    };
    if listing {
        let category = if remote { asked } else { Category::Find };
        let short = if remote {
            format!("list {}", q(remote_host))
        } else {
            format!("list {src}")
        };
        reads.extend(cx.targets(&local_sources));
        writes.insert(0, Target::Stdout);
        return Some(
            op(category, &format!("list {src}{rec}"), &short)
                .inputs(reads)
                .outputs(writes),
        );
    }
    let dst = dst?;
    if dry_run {
        let typed: Vec<&str> = std::iter::once("rsync")
            .chain(cx.args.iter().map(|w| w.text.as_str()))
            .collect();
        let category = if remote { asked } else { Category::Other };
        reads.extend(cx.targets(&local_sources));
        reads.extend(local_dst.map(|d| cx.target(d)));
        return Some(
            op(
                category,
                &format!("show what {} would do", q(&typed.join(" "))),
                "rsync dry run",
            )
            .inputs(reads)
            .outputs(writes),
        );
    }
    let verb = match (remove_sources, remote_src, remote_dst) {
        (true, _, _) => "move",
        (false, false, true) => "upload",
        (false, true, false) => "download",
        _ => "copy",
    };
    let mut phrase = format!("{verb} {src} to {}{rec}", show(dst));
    if delete {
        if remote_dst {
            phrase.push_str(", deleting the files there that are not in the source");
        } else {
            phrase.push_str(&format!(
                ", deleting the files in {} that are not in the source",
                show(dst)
            ));
        }
    }
    if let Some(p) = rsync_path.filter(|_| remote) {
        phrase.push_str(&format!(", running {} on {}", q(&p.text), q(remote_host)));
    }
    let short = match (remote_src, remote_dst) {
        (false, true) => format!("{verb} to {}", q(remote_host)),
        (true, false) => format!("{verb} from {}", q(remote_host)),
        _ => format!("{verb} {src}"),
    };
    let deleted_here = delete && !remote_dst;
    let category = if deleted_here {
        Category::Delete
    } else if remove_sources && !remote_src {
        Category::Move
    } else if remote_dst || runs_there || (remove_sources && remote_src) {
        Category::Send
    } else if remote_src {
        Category::Fetch
    } else {
        Category::Write
    };
    let sources_here = cx.targets(&local_sources);
    let (inputs, outputs) = match category {
        // Its outputs are what it deletes: files it writes besides can't be named.
        Category::Delete => {
            if !writes.is_empty() {
                return None;
            }
            let Target::Path {
                path,
                resolved,
                dynamic,
                ..
            } = cx.target(dst)
            else {
                return None;
            };
            let mut outputs = vec![Target::Matching(Matching {
                path,
                resolved,
                dynamic,
                patterns: Vec::new(),
                file_type: None,
                recursive: true,
                conditions: vec!["not in the source".into()],
            })];
            if remove_sources {
                outputs.extend(sources_here);
            } else {
                reads.extend(sources_here);
            }
            (reads, outputs)
        }
        // Its inputs are what it deletes: files it reads besides can't be named.
        Category::Move => {
            if reads.iter().any(|t| matches!(t, Target::Path { .. })) {
                return None;
            }
            // The standard input stays an input.
            reads.extend(sources_here);
            writes.extend(local_dst.map(|d| cx.target(d)));
            (reads, writes)
        }
        _ => {
            reads.extend(sources_here);
            writes.extend(local_dst.map(|d| cx.target(d)));
            (reads, writes)
        }
    };
    Some(
        op(category, &phrase, &short)
            .inputs(inputs)
            .outputs(outputs),
    )
}
