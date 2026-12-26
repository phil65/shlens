//! Runners of the Rust toolchain: `mbx` (a build cache in front of cargo, 1.32.0) runs
//! the cargo command of the same name (`mbx test` is `cargo test`), `mbx exec` and `mbx
//! reserve` run any command; `rustup run TOOLCHAIN CMD…` (rustup 1.29.3) runs one with
//! that toolchain.

use super::{Runner, Source};
use crate::ir::Word;

/// mbx's own commands (`mbx --help`): anything else is a cargo subcommand.
const MBX_OWN: &[&str] = &[
    "adopt",
    "analyze",
    "cache",
    "clean",
    "completion",
    "doctor",
    "edit",
    "exec",
    "explain",
    "gc",
    "prefetch",
    "reserve",
    "settings",
    "setup",
    "stats",
    "tui",
    "help",
];

/// `mbx [+TOOLCHAIN] SUB …`: a cargo subcommand runs as `cargo [+TOOLCHAIN] SUB …`;
/// `mbx exec CMD…`, `mbx reserve [FLAGS] CMD…` and `mbx explain CARGO_SUB …` run the
/// command. `None` for mbx's own commands and its flags.
pub(super) fn mbx(args: &[Word]) -> Option<Runner> {
    let toolchain = args.first().is_some_and(|w| w.text.starts_with('+'));
    if toolchain && args.first().is_some_and(|w| w.dynamic || w.may_split()) {
        return None;
    }
    let at = usize::from(toolchain);
    let sub = args.get(at)?;
    if sub.dynamic || sub.may_split() || sub.text.starts_with('-') {
        return None;
    }
    let runner = |skip: usize, prefix: &'static [&'static str], note: &str| {
        args.get(skip)?;
        Some(Runner {
            skip,
            prefix,
            dir: None,
            note: note.to_string(),
            source: Source::default(),
        })
    };
    match sub.text.as_str() {
        // Options before the command; everything from the command on is its own.
        "exec" if !toolchain => {
            let end = options(args, 1, &["--project-root"])?;
            runner(end, &[], "via mbx")
        }
        "reserve" if !toolchain => {
            let end = options(args, 1, &["--cpus", "--memory", "--priority"])?;
            runner(end, &[], "via mbx, holding build capacity")
        }
        // `mbx explain --last` reads the last build; `mbx explain build …` runs it.
        "explain" if !toolchain => {
            let next = args.get(1)?;
            if next.dynamic || next.may_split() || next.text.starts_with('-') {
                return None;
            }
            runner(1, &["cargo"], "via mbx explaining its cache misses")
        }
        own if MBX_OWN.contains(&own) => None,
        // `mbx test` is `cargo test`; mbx's name becomes cargo's.
        _ => Some(Runner {
            skip: 0,
            prefix: &["cargo"],
            dir: None,
            note: "via mbx".to_string(),
            source: Source::default(),
        }),
    }
}

/// Where the options of `mbx exec` / `mbx reserve` from `start` end (after a `--`):
/// each of `value` takes a value (`--cpus 4`, `--cpus=4`). `None` for another option.
fn options(args: &[Word], start: usize, value: &[&str]) -> Option<usize> {
    let mut i = start;
    while let Some(w) = args.get(i) {
        let t = w.text.as_str();
        if w.dynamic || w.may_split() {
            return None;
        }
        if t == "--" {
            return Some(i + 1);
        }
        if !t.starts_with('-') {
            return Some(i);
        }
        let name = t.split_once('=').map_or(t, |(n, _)| n);
        if !value.contains(&name) {
            return None;
        }
        i += if t.contains('=') { 1 } else { 2 };
        // A value the shell may split moves the command.
        let v = args.get(i - 1)?;
        if v.may_split() || v.dynamic {
            return None;
        }
    }
    None
}

/// `rustup [+TOOLCHAIN] [-v|-q] run [--install] TOOLCHAIN CMD…`.
pub(super) fn rustup(args: &[Word]) -> Option<Runner> {
    let mut i = 0;
    while let Some(w) = args.get(i) {
        match w.text.as_str() {
            t if t.starts_with('+') && i == 0 && !w.dynamic && !w.may_split() => {}
            "-v" | "--verbose" | "-q" | "--quiet" => {}
            _ => break,
        }
        i += 1;
    }
    if args.get(i)?.text != "run" {
        return None;
    }
    i += 1;
    let install = args.get(i)?.text == "--install";
    if install {
        i += 1;
    }
    let toolchain = args.get(i)?;
    if toolchain.dynamic || toolchain.may_split() || toolchain.text.starts_with('-') {
        return None;
    }
    let first = args.get(i + 1)?;
    if first.text.starts_with('-') && first.text != "--" {
        return None;
    }
    let skip = if first.text == "--" { i + 2 } else { i + 1 };
    args.get(skip)?;
    Some(Runner {
        skip,
        prefix: &[],
        dir: None,
        note: format!(
            "via rustup with the toolchain {}{}",
            crate::ops::q(&toolchain.text),
            if install {
                ", installing it when missing"
            } else {
                ""
            }
        ),
        source: Source::default(),
    })
}
