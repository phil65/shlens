//! mbx's own commands (mbx 1.32.0, a build cache and cargo shim; `mbx SUB --help`, read
//! with clap). Its cargo commands (`mbx test`), `mbx exec`, `mbx reserve` and `mbx
//! explain CARGO_SUB` are runners (`crate::runner`): what is left here are the commands
//! that work on mbx's cache, settings and setup.

use super::rust::dry;
use super::*;
use crate::ops::may_split;
use crate::ops::modern::clap;
use crate::ops::system::{help_op, version_op};

pub(super) fn mbx(cx: &Cx) -> Option<Operation> {
    let toolchain = cx.args.first().is_some_and(|w| w.text.starts_with('+'));
    let args = cx.args.get(usize::from(toolchain)..)?;
    let first = args.first()?;
    match first.text.as_str() {
        "-h" | "--help" => return Some(help_op("mbx")),
        "-V" | "--version" if !toolchain => return Some(version_op("mbx")),
        _ => {}
    }
    if first.dynamic || may_split(first) {
        return None;
    }
    let sub = first.text.as_str();
    // Only these take a toolchain (`mbx --help`).
    if toolchain && !matches!(sub, "doctor" | "explain" | "prefetch") {
        return None;
    }
    let words = args.get(1..).unwrap_or_default();
    // `cache` and `settings` have subcommands of their own.
    let (name, table, words) = match sub {
        "cache" | "settings" => {
            let inner = words.first()?;
            if matches!(inner.text.as_str(), "-h" | "--help") {
                return Some(help_op(&format!("mbx {sub}")));
            }
            let table = table(&format!("{sub} {}", inner.text))?;
            (
                format!("{sub} {}", inner.text),
                table,
                words.get(1..).unwrap_or_default(),
            )
        }
        _ => (sub.to_string(), table(sub)?, words),
    };
    // `mbx prefetch` passes everything to the cargo command it predicts for.
    if name == "prefetch" {
        if matches!(
            words.first().map(|w| w.text.as_str()),
            Some("-h" | "--help")
        ) {
            return Some(help_op("mbx prefetch"));
        }
        words.first()?;
        return Some(op(
            Category::Fetch,
            "download the predicted build results from the remote cache",
            "prefetch",
        ));
    }
    let a = clap(words, table)?;
    if a.has(&["--help"]) {
        return Some(help_op(&format!("mbx {name}")));
    }
    let ops = &a.operands;
    if ops.iter().any(|w| may_split(w)) {
        return None;
    }
    let printed = |phrase: &str| op(Category::Print, phrase, "print").outputs(vec![Target::Stdout]);
    let workspace = |w: Option<&&Word>| match w {
        Some(w) => cx.show(w),
        None => "the current workspace".to_string(),
    };
    Some(match (name.as_str(), ops.as_slice()) {
        ("adopt", paths) => {
            let what = if paths.is_empty() {
                cx.here()
            } else {
                place(cx, paths)
            };
            let what = if a.has(&["--recursive"]) {
                format!("the target folders of the Cargo checkouts under {what}")
            } else {
                format!("the target folder of {what}")
            };
            let o = op(
                Category::Move,
                &format!("move {what} under mbx management"),
                "adopt",
            )
            .inputs(paths.iter().map(|p| cx.target(p)).collect());
            if a.has(&["--dry-run"]) { dry(o) } else { o }
        }
        ("analyze", []) => printed("rank the uncached compile time of the last build"),
        ("clean", [] | [_]) => {
            let what = match a.value("--under") {
                Some(_) if !ops.is_empty() => return None,
                Some(root) => format!("every workspace under {}", cx.show(root)),
                None => workspace(ops.first()),
            };
            op(
                Category::Delete,
                &format!("delete the managed build output of {what}"),
                "clean",
            )
        }
        ("completion", [shell]) => printed(&format!(
            "print the mbx completion script for {}",
            q(&shell.text)
        )),
        ("doctor", []) => op(
            Category::Other,
            "check the mbx installation, cache and toolchain",
            "doctor",
        )
        .outputs(vec![Target::Stdout]),
        ("edit", []) => op(
            Category::Edit,
            "open the mbx configuration in an editor",
            "edit settings",
        ),
        ("explain", []) if a.has(&["--last"]) => {
            printed("explain the cache misses of the last build")
        }
        ("gc", []) => {
            let o = match a.value("--rustc-version") {
                Some(v) => op(
                    Category::Delete,
                    &format!("delete the cached results of rustc {}", q(&v.text)),
                    "gc",
                ),
                None => op(
                    Category::Delete,
                    "delete old build state and cache objects",
                    "gc",
                ),
            };
            if a.has(&["--dry-run"]) { dry(o) } else { o }
        }
        ("setup", []) => {
            if a.has(&["--status"]) {
                op(Category::Other, "check the mbx setup", "setup status")
            } else if a.has(&["--uninstall"]) {
                op(Category::Edit, "undo the mbx setup", "setup")
            } else {
                op(
                    Category::Edit,
                    "make plain cargo commands run through mbx",
                    "setup",
                )
            }
        }
        ("stats", []) => printed("show the build time mbx saved"),
        ("tui", []) => {
            if a.has(&["--once"]) {
                printed("show the mbx cache activity")
            } else {
                printed("watch the mbx cache activity")
            }
        }
        ("help", []) => help_op("mbx"),
        ("help", [sub]) => help_op(&format!("mbx {}", sub.text)),
        ("cache dir", []) => printed("print the mbx cache folder"),
        ("cache export", [archive]) => {
            let what = match a.value("--group") {
                Some(g) => format!("the CI group {}", q(&g.text)),
                None => "the last build".to_string(),
            };
            op(
                Category::Archive,
                &format!("export the cache entries of {what} to {}", cx.show(archive)),
                "export cache",
            )
            .outputs(vec![cx.target(archive)])
        }
        ("cache import", [archive]) => op(
            Category::Archive,
            &format!(
                "import the cache export {} into the mbx store",
                cx.show(archive)
            ),
            "import cache",
        )
        .inputs(vec![cx.target(archive)]),
        ("cache largest", []) => printed("list the largest objects in the mbx cache"),
        ("cache projects", []) => printed("show the cache use of each workspace"),
        ("cache remove", [] | [_]) => {
            let what = if a.has(&["--interactive"]) {
                if !ops.is_empty() {
                    return None;
                }
                "a workspace chosen from a list".to_string()
            } else {
                workspace(ops.first())
            };
            op(
                Category::Delete,
                &format!("delete the managed build output and cache claims of {what}"),
                "remove cache",
            )
        }
        ("cache stats", []) => printed("show the mbx cache statistics"),
        ("cache trace", [session]) => printed(&format!(
            "print the timings of the session {} as a trace",
            cx.show(session)
        ))
        .inputs(vec![cx.target(session)]),
        ("cache verify", []) => op(
            Category::Other,
            "verify the objects in the mbx cache",
            "verify cache",
        ),
        ("settings get", [key]) => printed(&format!("print the mbx setting {}", q(&key.text))),
        ("settings ls", []) => printed("list the mbx settings"),
        ("settings ls", [key]) => printed(&format!("list the mbx settings {}", q(&key.text))),
        ("settings set", [key, value]) => op(
            Category::Edit,
            &format!("set the mbx setting {} to {}", q(&key.text), q(&value.text)),
            "set setting",
        ),
        ("settings unset", [key]) => op(
            Category::Edit,
            &format!("remove the mbx setting {}", q(&key.text)),
            "unset setting",
        ),
        _ => return None,
    })
}

/// The option table of each command (`mbx SUB --help`).
fn table(name: &str) -> Option<&'static str> {
    Some(match name {
        "adopt" => "-r|--recursive --dry-run -h|--help",
        "analyze" | "edit" | "cache projects" | "cache verify" | "cache import" | "cache trace"
        | "settings get" | "settings ls" | "settings set" | "settings unset" | "help" => {
            "-h|--help"
        }
        "clean" => "--under= -h|--help",
        "completion" => "-h|--help",
        "doctor" | "cache dir" | "cache stats" => "--json -h|--help",
        "explain" => "--last -h|--help",
        "gc" => "--max-size= --json --dry-run --rustc-version= -h|--help",
        "prefetch" => "-h|--help",
        "setup" => "--yes --global --local --status --uninstall -h|--help",
        "stats" => "--json --scheduler -h|--help",
        "tui" => "--once -h|--help",
        "cache export" => "--group= --format= -h|--help",
        "cache largest" => "--limit= -h|--help",
        "cache remove" => "--interactive -h|--help",
        _ => return None,
    })
}
