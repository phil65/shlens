//! Cargo plugins not installed here, their option sets read from each tool's source (the
//! clap definitions of the released crate): cargo-nextest 0.9.154, cargo-insta 1.49.0,
//! cargo-audit 0.23.0, cargo-deny 0.22.3, cargo-udeps 0.1.61, cargo-expand 1.0.130,
//! cargo-machete 0.10.1 (argh) and bacon 3.27.0. Not taken: cargo-watch (clap 2 and its
//! own command forms) and cargo-hack (it passes unknown options on to cargo).

use super::rust::{Scope, asks_help, build_outputs, dry, parse, printed, uncertain};
use super::*;
use crate::ops::may_split;
use crate::ops::modern::{Parsed, first_operand};
use crate::ops::system::{help_op, version_op};

/// nextest's options of every subcommand (`nextest`'s globals, `CommonOpts`).
macro_rules! nextest_global {
    () => {
        "-h|--help --color= --no-pager --user-config-file= --manifest-path= -v|--verbose \
        --config-file= --tool-config-file= --override-version-check -P|--profile="
    };
}

/// nextest's cargo options (`cargo_cli.rs`) and test filters (`filter.rs`).
macro_rules! nextest_cargo {
    () => {
        " -p|--package= --workspace --exclude= --all --lib --bin= --bins --example= \
        --examples --test= --tests --bench= --benches --all-targets -F|--features= \
        --all-features --no-default-features --build-jobs= -r|--release --cargo-profile= \
        --target= --target-dir= --unit-graph --timings=? --frozen --locked --offline \
        --cargo-message-format= --cargo-quiet --cargo-verbose --ignore-rust-version \
        --future-incompat-report --config= -Z="
    };
}

macro_rules! nextest_filter {
    () => {
        " --run-ignored= --partition= --platform-filter= -E|--filterset|--filter-expr= \
        --ignore-default-filter"
    };
}

/// Reusing a build from an archive (`reuse_build.rs`).
macro_rules! nextest_reuse {
    () => {
        " --archive-file= --archive-format= --extract-to= --extract-overwrite \
        --persist-extract-tempdir --cargo-metadata= --workspace-remap= --binaries-metadata= \
        --target-dir-remap= --build-dir-remap="
    };
}

const NEXTEST_GLOBAL: &str = concat!(nextest_global!(), " -V|--version");
/// `cargo nextest run` (`run.rs`). Left out: `--debugger` and `--tracer` (run the tests
/// under another program).
const NEXTEST_RUN: &str = concat!(
    nextest_global!(),
    nextest_cargo!(),
    nextest_filter!(),
    nextest_reuse!(),
    " -R|--rerun|--run-id= --no-run -j|--test-threads|--jobs= --retries= --flaky-result= \
    --fail-fast|--ff --no-fail-fast|--nff --max-fail= --no-tests= --stress-count= \
    --stress-duration= --no-capture|--nocapture --failure-output= --success-output= \
    --status-level= --final-status-level= --no-output-indent --show-progress= \
    --hide-progress-bar --no-input-handler --max-progress-running= --message-format= \
    --message-format-version="
);
const NEXTEST_LIST: &str = concat!(
    nextest_global!(),
    nextest_cargo!(),
    nextest_filter!(),
    nextest_reuse!(),
    " -T|--message-format= --list-type= --show-progress="
);
const NEXTEST_ARCHIVE: &str = concat!(
    nextest_global!(),
    nextest_cargo!(),
    " --archive-file= --archive-format= -E|--filterset= --zstd-level= --zstd-long"
);

/// `cargo nextest SUB …`.
pub(super) fn nextest(cx: &Cx) -> Option<Operation> {
    let i = first_operand(cx.args, NEXTEST_GLOBAL)?;
    let global = parse(cx.args.get(..i)?, NEXTEST_GLOBAL)?;
    for (f, _) in &global.flags {
        match *f {
            "--help" => return Some(help_op("cargo nextest")),
            "--version" => return Some(version_op("cargo-nextest")),
            _ => {}
        }
    }
    let sub = cx.args.get(i)?.text.as_str();
    let (own, rest) = after_dashdash(cx.args.get(i + 1..)?);
    let (name, table) = match sub {
        "run" | "r" => ("run", NEXTEST_RUN),
        "list" => ("list", NEXTEST_LIST),
        "archive" => ("archive", NEXTEST_ARCHIVE),
        _ => return None,
    };
    let a = parse(own, table)?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo nextest {name}")));
    }
    if uncertain(&a.operands) || (name == "archive" && !a.operands.is_empty()) {
        return None;
    }
    let scope = Scope::of(&a);
    let of = scope.of_what(cx);
    let mut inputs = scope.inputs(cx);
    inputs.extend(
        a.values("--archive-file")
            .iter()
            .filter(|_| name != "archive")
            .map(|f| cx.target(f)),
    );
    // Configuration and metadata files it reads, folders it maps paths to.
    for read in [
        "--config-file",
        "--tool-config-file",
        "--user-config-file",
        "--cargo-metadata",
        "--binaries-metadata",
        "--workspace-remap",
        "--target-dir-remap",
        "--build-dir-remap",
    ] {
        inputs.extend(a.values(read).iter().map(|f| cx.target(f)));
    }
    let mut outputs = build_outputs(cx, &a);
    outputs.extend(a.values("--extract-to").iter().map(|d| cx.target(d)));
    if name == "archive" {
        let file = a.value("--archive-file")?;
        outputs.push(cx.target(file));
        return Some(
            op(
                Category::Archive,
                &format!(
                    "build the tests{of} and archive them into {}",
                    cx.show(file)
                ),
                "archive tests",
            )
            .inputs(inputs)
            .outputs(outputs),
        );
    }
    // After `--` nextest reads libtest's way of naming tests itself.
    let mut filters: Vec<&Word> = a.operands.clone();
    let mut skip: Vec<&Word> = Vec::new();
    let mut ignored = a.value("--run-ignored").map(|v| v.text.clone());
    let mut j = 0;
    while let Some(w) = rest.get(j) {
        j += 1;
        match w.text.as_str() {
            "--" => {
                filters.extend(rest.get(j..).unwrap_or_default());
                break;
            }
            "--ignored" => ignored = Some("only".into()),
            "--include-ignored" => ignored = Some("all".into()),
            "--exact" | "--nocapture" | "--no-capture" => {}
            "--skip" => skip.push(rest.get(j)?),
            t if t.starts_with('-') || may_split(w) => return None,
            _ => filters.push(w),
        }
        if rest.get(j - 1).is_some_and(|w| w.text == "--skip") {
            j += 1;
        }
    }
    let kind = match ignored.as_deref() {
        None | Some("default") => "the tests",
        Some("only" | "ignored-only") => "the ignored tests",
        Some("all") => "the tests including the ignored ones",
        Some(_) => return None,
    };
    let mut matching = String::new();
    if !filters.is_empty() {
        matching.push_str(&format!(" matching {}", list(quoted(&filters))));
    }
    let exprs = a.values("--filterset");
    if !exprs.is_empty() {
        matching.push_str(&format!(" matching the filter {}", list(quoted(&exprs))));
    }
    if !skip.is_empty() {
        matching.push_str(&format!(", skipping {}", list(quoted(&skip))));
    }
    let o = if name == "list" {
        op(
            Category::Other,
            &format!("list {kind}{of}{matching} with nextest"),
            "list tests",
        )
        .outputs(vec![Target::Stdout])
    } else if a.has(&["--no-run"]) {
        op(
            Category::Other,
            &format!("build {kind}{of} for nextest without running them"),
            "build tests",
        )
    } else {
        op(
            Category::RunCode,
            &format!("run {kind}{of}{matching} with nextest"),
            "run tests",
        )
    };
    let mut o = o.inputs(inputs);
    o.outputs.extend(outputs);
    Some(o)
}

/// cargo-insta's options of every subcommand (`TargetArgs`; `-e` takes every word up
/// to the next option).
macro_rules! insta_target {
    () => {
        "-h|--help --color= --manifest-path= --workspace-root= -e|--extensions=+ \
        --workspace --all --include-ignored|--no-ignore --include-hidden"
    };
}

const INSTA_GLOBAL: &str = "-h|--help -V|--version --color=";
/// `cargo insta review`; left out: `--diff-tool` (runs a program).
const INSTA_REVIEW: &str = concat!(insta_target!(), " --snapshot= -q|--quiet");
const INSTA_PENDING: &str = concat!(insta_target!(), " --snapshot= -q|--quiet");
const INSTA_LIST: &str = concat!(insta_target!(), " --as-json");
const INSTA_SHOW: &str = insta_target!();
/// `cargo insta test` (and the hidden `--accept-unseen`, `--keep-pending`,
/// `--delete-unreferenced-snapshots`, `--no-force-pass`).
const INSTA_TEST: &str = concat!(
    insta_target!(),
    " --accept --check --review --accept-unseen --keep-pending --force-update-snapshots \
    --unreferenced= --glob-filter= --require-full-match --fail-fast -Q|--no-quiet \
    --test-runner= --test-runner-fallback=* --no-test-runner-fallback \
    --delete-unreferenced-snapshots --no-force-pass --disable-nextest-doctest|--dnd --lib \
    --bin= --bins --example= --examples --test= --tests -p|--package= --exclude= \
    -F|--features= -j|--jobs= -r|--release --profile= --nextest-profile= --all-targets \
    --all-features --no-default-features --target="
);

/// `cargo insta SUB …`.
pub(super) fn insta(cx: &Cx) -> Option<Operation> {
    let i = first_operand(cx.args, INSTA_GLOBAL)?;
    let global = parse(cx.args.get(..i)?, INSTA_GLOBAL)?;
    for (f, _) in &global.flags {
        match *f {
            "--help" => return Some(help_op("cargo insta")),
            "--version" => return Some(version_op("cargo-insta")),
            _ => {}
        }
    }
    let sub = cx.args.get(i)?.text.as_str();
    let words = cx.args.get(i + 1..).unwrap_or_default();
    let (name, table) = match sub {
        "test" => ("test", INSTA_TEST),
        "review" | "verify" => ("review", INSTA_REVIEW),
        "accept" | "approve" => ("accept", INSTA_PENDING),
        "reject" => ("reject", INSTA_PENDING),
        "pending-snapshots" => ("pending-snapshots", INSTA_LIST),
        "show" => ("show", INSTA_SHOW),
        _ => return None,
    };
    // `cargo insta test -- ARGS`: options for cargo test / nextest.
    let (own, rest) = after_dashdash(words);
    if name != "test" && !rest.is_empty() {
        return None;
    }
    let a = parse(own, table)?;
    if asks_help(&a) {
        return Some(help_op(&format!("cargo insta {name}")));
    }
    let ops = &a.operands;
    if uncertain(ops) || (name != "show" && !ops.is_empty()) {
        return None;
    }
    let mut inputs: Vec<Target> = a
        .values("--manifest-path")
        .iter()
        .map(|m| cx.target(m))
        .collect();
    // The workspace whose snapshots it works on, and the snapshots named.
    let root = a.value("--workspace-root");
    let of_root = root
        .map(|r| format!(" of the workspace at {}", cx.show(r)))
        .unwrap_or_default();
    let named = a.values("--snapshot");
    let pending = match named.as_slice() {
        [] => "the pending snapshots".to_string(),
        many => format!(
            "the pending snapshots {}",
            list(many.iter().map(|w| cx.show(w)).collect())
        ),
    };
    let mut changed: Vec<Target> = named.iter().map(|w| cx.target(w)).collect();
    changed.extend(root.map(|r| cx.target(r)));
    let o = match name {
        "test" => {
            let mut o = test_with_snapshots(cx, &a, rest, &of_root)?;
            o.outputs.extend(changed);
            o
        }
        "review" => op(
            Category::Edit,
            &format!("review {pending}{of_root}"),
            "review",
        )
        .outputs(changed),
        "accept" => op(
            Category::Edit,
            &format!("accept {pending}{of_root}"),
            "accept",
        )
        .outputs(changed),
        "reject" => op(
            Category::Delete,
            &format!("reject {pending}{of_root}"),
            "reject",
        )
        .outputs(changed),
        "pending-snapshots" => {
            inputs.extend(root.map(|r| cx.target(r)));
            printed(format!("list the pending snapshots{of_root}"))
        }
        _ => {
            let [path] = ops.as_slice() else {
                return None;
            };
            inputs.extend(root.map(|r| cx.target(r)));
            op(
                Category::Read,
                &format!("show the snapshot {}", cx.show(path)),
                "show snapshot",
            )
            .inputs(vec![cx.target(path)])
            .outputs(vec![Target::Stdout])
        }
    };
    let mut o = o;
    o.inputs.extend(inputs);
    Some(o)
}

/// `cargo insta test`: runs the tests (cargo test or nextest), then accepts, reviews or
/// checks the snapshots.
fn test_with_snapshots(cx: &Cx, a: &Parsed, rest: &[Word], of_root: &str) -> Option<Operation> {
    let scope = Scope::of(a);
    let of = scope.of_what(cx);
    // The words after `--` go to the test harness (libtest, or nextest's runner).
    let harness = if rest.is_empty() {
        String::new()
    } else {
        with_args(rest)
    };
    let mut logs = Vec::new();
    if !rest.is_empty() {
        if rest.iter().any(|w| w.dynamic) {
            return None;
        }
        if let Some(h) = crate::ops::strict(rest, super::rust::LIBTEST, crate::ops::EXACT) {
            logs.extend(h.values(&["--logfile"]).into_iter().map(|f| cx.target(f)));
        }
    }
    let then = if a.has(&["--accept", "--accept-unseen"]) {
        " and accept the new snapshots"
    } else if a.has(&["--review"]) {
        ", then review the new snapshots"
    } else {
        " and check the snapshots"
    };
    let unreferenced = match a.value("--unreferenced").map(|v| v.text.as_str()) {
        _ if a.has(&["--delete-unreferenced-snapshots"]) => ", deleting unreferenced snapshots",
        Some("delete") => ", deleting unreferenced snapshots",
        Some("reject" | "warn" | "ignore" | "auto") | None => "",
        Some(_) => return None,
    };
    Some(
        op(
            Category::RunCode,
            &format!("run the tests{of}{harness}{then}{unreferenced}{of_root}"),
            "run tests",
        )
        .inputs(scope.inputs(cx))
        .outputs(logs),
    )
}

/// cargo-audit 0.23.0: `cargo audit [OPTIONS] [fix|update-db|bin …]` (its options before
/// the subcommand word).
const AUDIT: &str = "-h|--help -V|--version -c|--color= -d|--db= -D|--deny= -f|--file= \
    --ignore= --no-yanked -n|--no-fetch --stale --target-arch= --target-os= -u|--url= \
    -q|--quiet --format= --json";

pub(super) fn audit(cx: &Cx) -> Option<Operation> {
    let i = first_operand(cx.args, AUDIT)?;
    let a = parse(cx.args.get(..i)?, AUDIT)?;
    for (f, _) in &a.flags {
        match *f {
            "--help" => return Some(help_op("cargo audit")),
            "--version" => return Some(version_op("cargo-audit")),
            _ => {}
        }
    }
    let lockfile: Vec<Target> = a
        .values("--file")
        .iter()
        .filter(|f| f.text != "-")
        .map(|f| cx.target(f))
        .collect();
    let Some(sub) = cx.args.get(i) else {
        let file = a
            .value("--file")
            .map_or_else(|| "Cargo.lock".to_string(), |f| cx.show(f));
        let fetch = !a.has(&["--no-fetch"]);
        let category = if fetch {
            Category::Fetch
        } else {
            Category::Other
        };
        // `-d DIR`: the advisory database there (fetched into it); `-u URL`: from there.
        let db = a.value("--db");
        let mut inputs = lockfile;
        let mut outputs = vec![Target::Stdout];
        if let Some(d) = db {
            if fetch {
                outputs.push(cx.target(d));
            } else {
                inputs.push(cx.target(d));
            }
        }
        let source = a
            .value("--url")
            .map(|u| format!(" (the advisory database from {})", u.text))
            .unwrap_or_default();
        return Some(
            op(
                category,
                &format!("check {file} for crates with security advisories{source}"),
                "audit",
            )
            .inputs(inputs)
            .outputs(outputs),
        );
    };
    let words = cx.args.get(i + 1..).unwrap_or_default();
    match sub.text.as_str() {
        "update-db" => {
            let u = parse(words, "-h|--help -V|--version -d|--db= -u|--url=")?;
            if asks_help(&u) {
                return Some(help_op("cargo audit update-db"));
            }
            if !u.operands.is_empty() {
                return None;
            }
            let source = u
                .value("--url")
                .map(|v| format!(" from {}", v.text))
                .unwrap_or_default();
            Some(
                op(
                    Category::Fetch,
                    &format!("download the security advisory database{source}"),
                    "update db",
                )
                .outputs(u.values("--db").iter().map(|d| cx.target(d)).collect()),
            )
        }
        "fix" => {
            let f = parse(words, "-h|--help -V|--version -f|--file= --dry-run")?;
            if asks_help(&f) {
                return Some(help_op("cargo audit fix"));
            }
            if !f.operands.is_empty() {
                return None;
            }
            let o = op(
                Category::Edit,
                "update the crates with security advisories in Cargo.lock",
                "audit fix",
            )
            .outputs(f.values("--file").iter().map(|l| cx.target(l)).collect());
            Some(if f.has(&["--dry-run"]) { dry(o) } else { o })
        }
        _ => None,
    }
}

/// cargo-deny 0.22.3: its options before the subcommand word, then the subcommand's.
const DENY: &str = "-h|--help -V|--version -L|--log-level= -f|--format= -c|--color= \
    --manifest-path= --metadata-path= --config= --workspace --exclude= -t|--target= \
    --all-features --no-default-features --features= --frozen --offline --locked \
    --exclude-dev --exclude-unpublished";

pub(super) fn deny(cx: &Cx) -> Option<Operation> {
    let i = first_operand(cx.args, DENY)?;
    // Its `--config` is deny's own file (not cargo's).
    let a = crate::ops::modern::clap(cx.args.get(..i)?, DENY)?;
    for (f, _) in &a.flags {
        match *f {
            "--help" => return Some(help_op("cargo deny")),
            "--version" => return Some(version_op("cargo-deny")),
            _ => {}
        }
    }
    let config = a.value("--config");
    let config_name = config.map_or_else(|| "deny.toml".to_string(), |c| cx.show(c));
    let mut inputs: Vec<Target> = a
        .values("--manifest-path")
        .iter()
        .chain(a.values("--metadata-path").iter())
        .map(|m| cx.target(m))
        .collect();
    let sub = cx.args.get(i)?.text.as_str();
    if sub != "init" {
        inputs.extend(config.map(|c| cx.target(c)));
    }
    let words = cx.args.get(i + 1..).unwrap_or_default();
    let table = match sub {
        // Left out: `-g DIR` (rewrites the graphs in it).
        "check" => {
            "-h|--help --hide-inclusion-graph --audit-compatible-output -s|--show-stats \
            -W|--warn= -A|--allow= -D|--deny= --feature-depth="
        }
        "fetch" | "init" => "-h|--help",
        "list" => "-h|--help -t|--threshold= -f|--format= -l|--layout=",
        _ => return None,
    };
    let s = parse(words, table)?;
    if asks_help(&s) {
        return Some(help_op(&format!("cargo deny {sub}")));
    }
    let ops = &s.operands;
    if uncertain(ops) {
        return None;
    }
    Some(match sub {
        "check" => {
            if ops.iter().any(|w| {
                !matches!(
                    w.text.as_str(),
                    "advisories" | "bans" | "licenses" | "sources" | "all"
                )
            }) {
                return None;
            }
            let which = if ops.is_empty() {
                String::new()
            } else {
                format!(" ({})", list(quoted(ops)))
            };
            op(
                Category::Fetch,
                &format!("check the dependencies against {config_name}{which}"),
                "deny check",
            )
            .inputs(inputs)
        }
        "fetch"
            if ops
                .iter()
                .all(|w| matches!(w.text.as_str(), "db" | "index" | "std-replacement" | "all")) =>
        {
            op(
                Category::Fetch,
                "download the advisory databases and the crate index",
                "deny fetch",
            )
            .inputs(inputs)
        }
        "init" if ops.is_empty() => {
            let file = config.cloned().unwrap_or_else(|| Word {
                text: "deny.toml".into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: cx.cmd.span,
            });
            op(
                Category::Write,
                &format!("create {config_name}"),
                "deny init",
            )
            .outputs(vec![cx.target(&file)])
        }
        "list" if ops.is_empty() => {
            printed("list the licenses of the dependencies".into()).inputs(inputs)
        }
        _ => return None,
    })
}

/// cargo-udeps 0.1.61 (`--features` takes every word up to the next option).
const UDEPS: &str = "-h|--help -V|--version -q|--quiet -p|--package= --all --workspace \
    --exclude= -j|--jobs= --lib --bin= --bins --example= --examples --test= --tests \
    --bench= --benches --all-targets --release --profile= --features=% --all-features \
    --no-default-features --target= --target-dir= --manifest-path= --message-format= \
    -v|--verbose --color= --frozen --locked --offline --output= --backend= --keep-going";

pub(super) fn udeps(cx: &Cx) -> Option<Operation> {
    let a = parse(cx.args, UDEPS)?;
    if let Some(o) = special(&a, "udeps") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    let scope = Scope::of(&a);
    Some(
        op(
            Category::Other,
            &format!("find the unused dependencies of {}", scope.what(cx)),
            "udeps",
        )
        .inputs(scope.inputs(cx))
        .outputs(build_outputs(cx, &a)),
    )
}

/// cargo-expand 1.0.130 (`-p`, `--bin`, `--example`, `--test`, `--bench` take a value
/// only when the next word is no option; `--version` is a long switch only).
const EXPAND: &str = "-h|--help --ugly --theme= --themes --verbose -q|--quiet --color= \
    --config= -Z= --version -p|--package=* --lib --bin=* --example=* --test=* --tests \
    --bench=* -F|--features= --all-features --no-default-features -j|--jobs= --keep-going \
    --release --profile= --target= --target-dir= -m|--manifest-path= --ignore-rust-version \
    --locked --offline --frozen";

pub(super) fn expand(cx: &Cx) -> Option<Operation> {
    // `--config` can set runners and wrappers, as for cargo.
    let a = parse(cx.args, EXPAND)?;
    if let Some(o) = special(&a, "expand") {
        return Some(o);
    }
    if a.has(&["--themes"]) {
        return Some(printed("list the syntax themes of cargo-expand".into()));
    }
    let scope = Scope::of(&a);
    let what = match a.operands.as_slice() {
        [] => scope.what(cx),
        [item] if !may_split(item) => q(&item.text),
        _ => return None,
    };
    Some(
        op(
            Category::Other,
            &format!("show the macro-expanded code of {what}"),
            "expand",
        )
        .inputs(scope.inputs(cx))
        .outputs(
            std::iter::once(Target::Stdout)
                .chain(build_outputs(cx, &a))
                .collect(),
        ),
    )
}

fn special(a: &Parsed, name: &str) -> Option<Operation> {
    a.flags.iter().find_map(|(f, _)| match *f {
        "--help" => Some(help_op(&format!("cargo {name}"))),
        "--version" => Some(version_op(&format!("cargo-{name}"))),
        _ => None,
    })
}

/// cargo-machete 0.10.1 (argh: exact names, no `--opt=value`, an option takes the next
/// word whatever it is; from the first path on every word is a path, options too: such a
/// word leaves the command unknown here).
pub(super) fn machete(cx: &Cx) -> Option<Operation> {
    let mut fix = false;
    let mut paths: Vec<&Word> = Vec::new();
    let mut i = 0;
    while let Some(w) = cx.args.get(i) {
        i += 1;
        let t = w.text.as_str();
        if w.dynamic || may_split(w) {
            return None;
        }
        if !paths.is_empty() {
            if t.starts_with('-') {
                return None;
            }
            paths.push(w);
            continue;
        }
        match t {
            "--help" | "help" => return Some(help_op("cargo machete")),
            "--version" => return Some(version_op("cargo-machete")),
            "--fix" => fix = true,
            "--with-metadata" | "--skip-target-dir" | "--no-ignore" | "-q" | "--quiet"
            | "--json" => {}
            "--skip" | "--skip-patterns" => {
                cx.args.get(i)?;
                i += 1;
            }
            "--" => {
                paths.extend(cx.args.get(i..).unwrap_or_default());
                break;
            }
            _ if t.starts_with('-') => return None,
            _ => paths.push(w),
        }
    }
    let place = cx.files_phrase(&paths).unwrap_or_else(|| cx.here());
    let targets = super::paths(cx, &paths);
    Some(if fix {
        op(
            Category::Edit,
            &format!("remove the unused dependencies from the Cargo.toml files in {place}"),
            "machete fix",
        )
        .inputs(targets.clone())
        .outputs(targets)
    } else {
        op(
            Category::Other,
            &format!("find the unused dependencies in {place}"),
            "machete",
        )
        .inputs(targets)
    })
}

/// bacon 3.27.0 (`bacon [JOB] [PROJECT] [-- ARGS]`; `--help` and `--version` are long
/// only). Left out: `--send` (sends an action to a running bacon), `--prefs` (creates
/// the preferences file) and `--config-toml` (configuration whose jobs run commands).
const BACON: &str = "--help --version --headless -s|--summary -S|--no-summary -w|--wrap \
    -W|--no-wrap --reverse --no-reverse --help-line --no-help-line -l|--list-jobs \
    --completion-list-jobs --offline --init --listen --no-listen -j|--job= \
    --no-default-features --features= --all-features -e|--export-locations \
    -E|--no-export-locations --watch= --project= --generate-config-schema";

pub(super) fn bacon(cx: &Cx) -> Option<Operation> {
    let (own, rest) = after_dashdash(cx.args);
    let a = crate::ops::modern::clap(own, BACON)?;
    for (f, _) in &a.flags {
        match *f {
            "--help" => return Some(help_op("bacon")),
            "--version" => return Some(version_op("bacon")),
            _ => {}
        }
    }
    if uncertain(&a.operands) || a.operands.len() > 2 {
        return None;
    }
    // The first word is the project when it has `.` or `/` in it.
    let (mut job, mut project) = (a.value("--job"), a.value("--project"));
    for w in &a.operands {
        if project.is_none() && (w.text.contains('.') || w.text.contains('/')) {
            project = Some(w);
        } else if job.is_none() {
            job = Some(w);
        } else {
            return None;
        }
    }
    let inputs: Vec<Target> = project.iter().map(|p| cx.target(p)).collect();
    let of = project
        .map(|p| format!(" of {}", cx.show(p)))
        .unwrap_or_default();
    if a.has(&["--list-jobs", "--completion-list-jobs"]) {
        return Some(printed(format!("list the bacon jobs{of}")).inputs(inputs));
    }
    if a.has(&["--generate-config-schema"]) {
        return Some(printed(
            "print the schema of the bacon configuration".into(),
        ));
    }
    // A file in the project's folder (here without one).
    let in_project = |name: &str| -> Target {
        let text = match project {
            Some(p) => format!("{}/{name}", p.text.trim_end_matches('/')),
            None => name.to_string(),
        };
        cx.target(&Word {
            text,
            dynamic: project.is_some_and(|p| p.dynamic),
            glob: false,
            braces: false,
            quoted: false,
            span: cx.cmd.span,
        })
    };
    if a.has(&["--init"]) {
        return Some(
            op(
                Category::Write,
                &format!("create the bacon configuration{of}"),
                "bacon init",
            )
            .outputs(vec![in_project("bacon.toml")]),
        );
    }
    // `-e`: the locations of the problems are written to `.bacon-locations`.
    let outputs = if a.last_on(&["--export-locations"], &["--no-export-locations"]) {
        vec![in_project(".bacon-locations")]
    } else {
        Vec::new()
    };
    let what = match job {
        Some(j) => format!("the bacon job {}", q(&j.text)),
        None => "the default bacon job".to_string(),
    };
    Some(
        op(
            Category::RunCode,
            &format!("run {what}{of}{} each time a file changes", with_args(rest)),
            "bacon",
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}
