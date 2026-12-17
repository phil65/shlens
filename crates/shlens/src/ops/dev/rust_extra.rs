//! Additional Rust toolchain and Cargo plugin handlers:
//! - `rustdoc` (probed from local rustdoc 1.100.1)
//! - `cargo semver-checks` (`obi1kenobi/cargo-semver-checks` 0.52.0)
//! - `cargo bloat` (`RazrFalcon/cargo-bloat` 0.12.1)
//! - `cargo release` (`crate-ci/cargo-release` 1.1.7)
//! - `cargo msrv` (`foresterre/cargo-msrv` 0.20.0-beta.6)
//! - `cargo mutants` (`sourcefrog/cargo-mutants` 27.1.0)
//! - `cargo flamegraph` and standalone `flamegraph` (`flamegraph-rs/flamegraph` 0.6.15)
//! - `wasm-pack` (`wasm-bindgen/wasm-pack` 0.15.2)
//! - `cross` (`cross-rs/cross` 0.2.5)

use super::rust::{
    CARGO_BUILD, CARGO_GLOBAL, CARGO_TEST, Scope, asks_help, build_outputs, cargo_subcommand, dry,
    in_dir, mode, parse, printed, split_dashdash, uncertain,
};
use super::rustup::codegen_known;
use super::*;
use crate::ops::modern::{Parsed, clap, first_operand};
use crate::ops::system::{help_op, version_op};
use crate::ops::{EXACT, may_split};
use crate::path;

/// Top-level Rust tools and direct `cargo-*` plugin binaries handled here.
pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "rustdoc" => rustdoc(cx),
        "flamegraph" => flamegraph(cx),
        "wasm-pack" => wasm_pack(cx),
        "cross" => cross(cx),
        "cargo-semver-checks" => semver_checks(&strip_sub(cx, "semver-checks", true)?),
        "cargo-msrv" => msrv(&strip_sub(cx, "msrv", true)?),
        "cargo-bloat" => bloat(&strip_sub(cx, "bloat", false)?),
        "cargo-release" => release(&strip_sub(cx, "release", false)?),
        "cargo-mutants" => mutants(&strip_sub(cx, "mutants", false)?),
        "cargo-flamegraph" => cargo_flamegraph(&strip_sub(cx, "flamegraph", false)?),
        _ => None,
    }
}

/// `cargo SUB …` for plugins handled here.
pub(super) fn cargo_plugin(cx: &Cx, sub: &str) -> Option<Operation> {
    match sub {
        "semver-checks" => semver_checks(cx),
        "bloat" => bloat(cx),
        "release" => release(cx),
        "msrv" => msrv(cx),
        "mutants" => mutants(cx),
        "flamegraph" => cargo_flamegraph(cx),
        _ => None,
    }
}

/// Strip the repeated subcommand word when a `cargo-NAME` plugin is invoked directly
/// (`cargo-bloat bloat …`); `optional` is true for binaries that accept invocation without
/// repeating it (`cargo-semver-checks`, `cargo-msrv`).
fn strip_sub<'a>(cx: &Cx<'a>, sub: &str, optional: bool) -> Option<Cx<'a>> {
    match cx.args.first() {
        Some(w) if w.text == sub => Some(Cx {
            args: cx.args.get(1..)?,
            ..*cx
        }),
        _ if optional => Some(Cx {
            args: cx.args,
            ..*cx
        }),
        _ => None,
    }
}

fn special(a: &Parsed, help_name: &str, version_name: &str) -> Option<Operation> {
    a.flags.iter().find_map(|(f, _)| match *f {
        "--help" => Some(help_op(help_name)),
        "--version" => Some(version_op(version_name)),
        _ => None,
    })
}

fn literal_word(cx: &Cx, text: &str) -> Word {
    Word {
        text: text.into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    }
}

/// Join `rel` onto `base` when `base` is given and `rel` is not absolute.
fn relative_to(base: Option<&Word>, rel: &Word) -> Word {
    match base {
        Some(b) if !rel.text.starts_with('/') => Word {
            text: format!("{}/{}", b.text.trim_end_matches('/'), rel.text),
            dynamic: b.dynamic || rel.dynamic,
            glob: b.glob || rel.glob,
            braces: b.braces || rel.braces,
            quoted: b.quoted || rel.quoted,
            span: rel.span,
        },
        _ => rel.clone(),
    }
}

// ------------------------------------------------------------------ rustdoc

/// rustdoc 1.100.1 (`rustdoc --help`, getopts: exact names, a value is the next word
/// whatever it is). Left out: `-Z` (unstable options), `--test-runtool`,
/// `--test-runtool-arg`, `--test-builder`, `--test-builder-wrapper`, `--doctest-build-arg`
/// (run external tools or pass arbitrary rustc flags), `--emit`, `--print`, and unstable
/// flags requiring `-Z unstable-options`.
const RUSTDOC: &str = "-h|--help -V|--version -v|--verbose -w|--output-format= \
    -o|--out-dir|--output= --crate-name= --crate-type= -L|--library-path= --cfg= \
    --check-cfg= --extern= --extern-html-root-url= --extern-html-root-takes-precedence \
    -C|--codegen= --document-private-items --document-hidden-items --test --test-args= \
    --test-run-directory= --target= --markdown-css= --html-in-header= \
    --html-before-content= --html-after-content= --markdown-before-content= \
    --markdown-after-content= --markdown-playground-url= --markdown-no-toc \
    -e|--extend-css= --sysroot= --playground-url= --display-doctest-warnings \
    --crate-version= --sort-modules-by-appearance --default-theme= --default-setting= \
    --theme= --check-theme= --resource-suffix= --edition= --color= --error-format= \
    --diagnostic-width= --json= -A|--allow= -W|--warn= --force-warn= -D|--deny= \
    -F|--forbid= --cap-lints= --remap-path-prefix= --remap-path-scope= \
    --static-root-path=";

const RUSTDOC_INPUT_OPTS: &[&str] = &[
    "--html-in-header",
    "--html-before-content",
    "--html-after-content",
    "--markdown-before-content",
    "--markdown-after-content",
    "--markdown-css",
    "--extend-css",
    "--theme",
];

fn rustdoc(cx: &Cx) -> Option<Operation> {
    let a = cx.strict_words(cx.args, RUSTDOC, EXACT)?;
    for (f, v) in &a.flags {
        match (f.as_str(), v.as_ref().map(|v| v.text.as_str())) {
            ("--help", _) | ("--codegen" | "--warn", Some("help")) => {
                return Some(help_op("rustdoc"));
            }
            ("--version", _) => return Some(version_op("rustdoc")),
            _ => {}
        }
    }
    if !codegen_known(&a) {
        return None;
    }
    if let Some(fmt) = a.value(&["--output-format"])
        && fmt.text != "html"
    {
        return None;
    }
    // `--check-theme FILE` runs theme validation and ignores all other arguments.
    let check_themes = a.values(&["--check-theme"]);
    if !check_themes.is_empty() {
        if uncertain(&check_themes) {
            return None;
        }
        let what = cx.files_phrase(&check_themes)?;
        return Some(
            op(
                Category::Other,
                &format!("check the rustdoc theme {what}"),
                "check theme",
            )
            .inputs(cx.targets(&check_themes)),
        );
    }
    let ops = &a.operands;
    if ops
        .iter()
        .any(|w| may_split(w) || w.text == "-" || w.text.starts_with('@'))
    {
        return None;
    }
    let [input] = ops.as_slice() else {
        return None;
    };
    let mut inputs = vec![cx.target(input)];
    inputs.extend(
        a.values(RUSTDOC_INPUT_OPTS)
            .into_iter()
            .map(|f| cx.target(f)),
    );
    let source = cx.show(input);
    if a.has(&["--test"]) {
        // `--test-args` passes libtest options; `--logfile` writes a file.
        for ta in a.values(&["--test-args"]) {
            if ta.dynamic || ta.text.contains("--logfile") {
                return None;
            }
        }
        return Some(
            op(
                Category::RunCode,
                &format!("run the doc tests of {source}"),
                "run doctests",
            )
            .inputs(inputs),
        );
    }
    let out_word = a
        .value(&["--out-dir"])
        .cloned()
        .unwrap_or_else(|| literal_word(cx, "doc"));
    let out_show = cx.show(&out_word);
    Some(
        op(
            Category::Write,
            &format!("build the docs of {source} into {out_show}"),
            "build docs",
        )
        .inputs(inputs)
        .outputs(vec![cx.target(&out_word)]),
    )
}

// ------------------------------------------------------------------ cargo semver-checks

/// cargo-semver-checks 0.52.0 global options (`src/main.rs`).
const SEMVER_GLOBAL: &str = "-h|--help -V|--version --bugreport --explain= --list \
    --color= -v|--verbose -q|--quiet -Z=";

/// cargo-semver-checks 0.52.0 `check-release` / top-level options.
const SEMVER_CHECK: &str = "-h|--help -V|--version --bugreport --explain= --list \
    --color= -v|--verbose -q|--quiet -Z= --manifest-path= -p|--package= --workspace \
    --exclude= --all -c|--current-rustdoc|--current= --baseline-version= --baseline-rev= \
    --baseline-root= -b|--baseline-rustdoc|--baseline= --release-type= --default-features \
    --only-explicit-features --features= --baseline-features= --current-features= \
    --all-features --target=";

fn semver_checks(cx: &Cx) -> Option<Operation> {
    // Either `cargo semver-checks [GLOBAL] check-release|diff-files [OPTS]` or
    // `cargo semver-checks [OPTS]`.
    if let Some(i) = first_operand(cx.args, SEMVER_GLOBAL)
        && let Some(sub) = cx.args.get(i)
        && matches!(sub.text.as_str(), "check-release" | "diff-files")
    {
        let g = clap(&cx.args[..i], SEMVER_GLOBAL)?;
        let s = clap(&cx.args[i + 1..], SEMVER_CHECK)?;
        return semver_checks_from(cx, Some(&g), &s, Some(sub.text.as_str()));
    }
    let s = clap(cx.args, SEMVER_CHECK)?;
    semver_checks_from(cx, None, &s, None)
}

fn semver_checks_from(
    cx: &Cx,
    global: Option<&Parsed>,
    a: &Parsed,
    sub: Option<&str>,
) -> Option<Operation> {
    let help_name = match sub {
        Some(s) => format!("cargo semver-checks {s}"),
        None => "cargo semver-checks".to_string(),
    };
    for p in global.into_iter().chain(std::iter::once(a)) {
        if let Some(o) = special(p, &help_name, "cargo-semver-checks") {
            return Some(o);
        }
        let zs = p.values("-Z");
        if !zs.is_empty() {
            if zs.iter().all(|z| !z.dynamic && z.text == "help") {
                return Some(help_op("cargo semver-checks"));
            }
            return None;
        }
        if p.has(&["--bugreport"]) {
            return Some(printed(
                "print system and cargo information for a cargo-semver-checks bug report".into(),
            ));
        }
        if p.has(&["--list"]) {
            return Some(printed("list the cargo-semver-checks lints".into()));
        }
        if let Some(id) = p.value("--explain") {
            return Some(printed(format!("explain the semver lint {}", q(&id.text))));
        }
    }
    if !a.operands.is_empty() {
        return None;
    }
    let current_doc = a.value("--current-rustdoc");
    let baseline_doc = a.value("--baseline-rustdoc");
    let baseline_root = a.value("--baseline-root");
    let baseline_rev = a.value("--baseline-rev");
    let baseline_ver = a.value("--baseline-version");
    // `--current-rustdoc` requires `--baseline-rustdoc` in clap, and baselines conflict.
    if current_doc.is_some() && baseline_doc.is_none() {
        return None;
    }
    let baseline_count = [baseline_ver, baseline_rev, baseline_root, baseline_doc]
        .into_iter()
        .flatten()
        .count();
    if baseline_count > 1 {
        return None;
    }
    let scope = Scope::of(a);
    let mut inputs = scope.inputs(cx);
    inputs.extend(current_doc.map(|f| cx.target(f)));
    inputs.extend(baseline_doc.map(|f| cx.target(f)));
    inputs.extend(baseline_root.map(|d| cx.target(d)));

    let local_baseline =
        baseline_doc.is_some() || baseline_root.is_some() || baseline_rev.is_some();
    let category = if local_baseline {
        Category::Other
    } else {
        Category::Fetch
    };
    let phrase = if let (Some(curr), Some(base)) = (current_doc, baseline_doc) {
        format!(
            "check {} against {} for semver violations",
            cx.show(curr),
            cx.show(base)
        )
    } else {
        let what = scope.what(cx);
        let against = if let Some(v) = baseline_ver {
            format!(" against version {}", q(&v.text))
        } else if let Some(r) = baseline_rev {
            format!(" against revision {}", q(&r.text))
        } else if let Some(d) = baseline_root {
            format!(" against {}", cx.show(d))
        } else if let Some(f) = baseline_doc {
            format!(" against {}", cx.show(f))
        } else {
            String::new()
        };
        format!("check {what}{against} for semver violations")
    };
    Some(op(category, &phrase, "semver check").inputs(inputs))
}

// ------------------------------------------------------------------ cargo bloat

/// cargo-bloat 0.12.1 (`src/main.rs`, pico-args). `--config` is rejected by `parse()`.
const BLOAT: &str = "-h|--help -V|--version --lib --bin= --example= --test= \
    -p|--package= --release -j|--jobs= --features= --all-features --no-default-features \
    --profile= --config= --target= --target-dir= --frozen --locked -Z= --crates \
    --filter= --split-std --symbols-section= --no-relative-size --full-fn -n= \
    -w|--wide -v|--verbose --manifest-path= --message-format=";

fn bloat(cx: &Cx) -> Option<Operation> {
    let a = parse(cx.args, BLOAT)?;
    if let Some(o) = special(&a, "cargo bloat", "cargo-bloat") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    if let Some(fmt) = a.value("--message-format")
        && !matches!(fmt.text.as_str(), "table" | "json")
    {
        return None;
    }
    let scope = Scope::of(&a);
    let what = if let Some(bin) = a.value("--bin") {
        format!("the binary {}", q(&bin.text))
    } else if let Some(ex) = a.value("--example") {
        format!("the example {}", q(&ex.text))
    } else if let Some(t) = a.value("--test") {
        format!("the test {}", q(&t.text))
    } else if a.has(&["--lib"]) {
        format!("the library{}", scope.of_what(cx))
    } else {
        scope.what(cx)
    };
    let by_crate = if a.has(&["--crates"]) {
        " by crate"
    } else {
        ""
    };
    let mut outputs = vec![Target::Stdout];
    outputs.extend(build_outputs(cx, &a));
    Some(
        op(
            Category::Other,
            &format!("analyze the binary size of {what}{by_crate}{}", mode(&a)),
            "bloat",
        )
        .inputs(scope.inputs(cx))
        .outputs(outputs),
    )
}

// ------------------------------------------------------------------ cargo release

/// cargo-release 1.1.7 global verbosity/help flags (`src/bin/cargo-release.rs`).
const RELEASE_GLOBAL: &str = "-h|--help -V|--version -q|--quiet -v|--verbose";

/// Common manifest/workspace/config/execution options shared across cargo-release steps.
macro_rules! release_common {
    () => {
        "-h|--help -V|--version -q|--quiet -v|--verbose --manifest-path= -c|--config= \
        --isolated -Z= --allow-branch="
    };
}

macro_rules! release_workspace {
    () => {
        " -p|--package= --workspace --exclude= --all"
    };
}

macro_rules! release_exec {
    () => {
        " -x|--execute -n|--dry-run --no-confirm"
    };
}

macro_rules! release_commit_args {
    () => {
        " --sign-commit --no-sign-commit"
    };
}

macro_rules! release_publish_args {
    () => {
        " --publish --no-publish --registry= --verify --no-verify --features= \
        --all-features --target="
    };
}

macro_rules! release_tag_args {
    () => {
        " --tag --no-tag --sign-tag --no-sign-tag --tag-prefix= --tag-name="
    };
}

macro_rules! release_push_args {
    () => {
        " --push --no-push --push-remote="
    };
}

macro_rules! release_config_args {
    () => {
        concat!(
            " --sign --no-sign --dependent-version= --certs-source=",
            release_commit_args!(),
            release_publish_args!(),
            release_tag_args!(),
            release_push_args!(),
        )
    };
}

const RELEASE_MAIN: &str = concat!(
    release_common!(),
    release_workspace!(),
    release_exec!(),
    release_config_args!(),
    " --unpublished -m|--metadata= --prev-tag-name="
);
const RELEASE_CHANGES: &str = concat!(release_common!(), " --prev-tag-name=");
const RELEASE_VERSION: &str = concat!(
    release_common!(),
    release_workspace!(),
    release_exec!(),
    " -m|--metadata= --prev-tag-name="
);
const RELEASE_REPLACE: &str = concat!(
    release_common!(),
    release_workspace!(),
    release_exec!(),
    " --unpublished"
);
const RELEASE_HOOK: &str = RELEASE_REPLACE;
const RELEASE_COMMIT: &str = concat!(release_common!(), release_exec!(), release_commit_args!());
const RELEASE_PUBLISH: &str = concat!(
    release_common!(),
    release_workspace!(),
    release_exec!(),
    release_publish_args!()
);
const RELEASE_OWNER: &str = concat!(release_common!(), release_workspace!(), release_exec!());
const RELEASE_TAG: &str = concat!(
    release_common!(),
    release_workspace!(),
    release_exec!(),
    release_tag_args!()
);
const RELEASE_PUSH: &str = concat!(
    release_common!(),
    release_workspace!(),
    release_exec!(),
    release_tag_args!(),
    release_push_args!()
);
const RELEASE_CONFIG: &str = concat!(release_common!(), release_config_args!(), " -o|--output=");

const RELEASE_SUBS: &[&str] = &[
    "changes", "version", "replace", "hook", "commit", "publish", "owner", "tag", "push", "config",
];

fn release(cx: &Cx) -> Option<Operation> {
    if let Some(i) = first_operand(cx.args, RELEASE_GLOBAL)
        && let Some(sub) = cx.args.get(i)
        && RELEASE_SUBS.contains(&sub.text.as_str())
    {
        let g = clap(&cx.args[..i], RELEASE_GLOBAL)?;
        if let Some(o) = special(&g, "cargo release", "cargo-release") {
            return Some(o);
        }
        return release_sub(cx, sub.text.as_str(), &cx.args[i + 1..]);
    }
    let a = clap(cx.args, RELEASE_MAIN)?;
    if let Some(o) = special(&a, "cargo release", "cargo-release") {
        return Some(o);
    }
    if !release_z_known(&a) {
        return None;
    }
    let execute = release_execute(&a)?;
    if a.operands.len() > 1 || uncertain(&a.operands) {
        return None;
    }
    if a.has(&["--unpublished"]) && !a.operands.is_empty() {
        return None;
    }
    let scope = Scope::of(&a);
    let what = scope.what(cx);
    let level = a
        .operands
        .first()
        .map(|v| format!(" ({})", q(&v.text)))
        .unwrap_or_default();
    let inputs = release_inputs(cx, &a);
    let no_publish = a.last_on(&["--no-publish"], &["--publish"]);
    let no_push = a.last_on(&["--no-push"], &["--push"]);
    let (cat, suffix) = match (no_publish, no_push) {
        (true, true) => (Category::Edit, " without publishing or pushing"),
        (true, false) => (Category::Send, " without publishing"),
        (false, true) => (Category::Send, " without pushing"),
        (false, false) => (Category::Send, ""),
    };
    let o = op(cat, &format!("release {what}{level}{suffix}"), "release");
    let o = if execute { o } else { dry(o) };
    Some(o.inputs(inputs))
}

fn release_sub(cx: &Cx, sub: &str, words: &[Word]) -> Option<Operation> {
    let table = match sub {
        "changes" => RELEASE_CHANGES,
        "version" => RELEASE_VERSION,
        "replace" => RELEASE_REPLACE,
        "hook" => RELEASE_HOOK,
        "commit" => RELEASE_COMMIT,
        "publish" => RELEASE_PUBLISH,
        "owner" => RELEASE_OWNER,
        "tag" => RELEASE_TAG,
        "push" => RELEASE_PUSH,
        "config" => RELEASE_CONFIG,
        _ => return None,
    };
    let a = clap(words, table)?;
    if let Some(o) = special(&a, &format!("cargo release {sub}"), "cargo-release") {
        return Some(o);
    }
    if !release_z_known(&a) || uncertain(&a.operands) {
        return None;
    }
    let inputs = release_inputs(cx, &a);
    let scope = Scope::of(&a);
    let what = scope.what(cx);
    match sub {
        "changes" => {
            if !a.operands.is_empty() {
                return None;
            }
            Some(printed(format!("list the unreleased changes of {what}")).inputs(inputs))
        }
        "config" => {
            if !a.operands.is_empty() {
                return None;
            }
            match a.value("--output") {
                Some(out) if out.text != "-" => Some(
                    op(
                        Category::Write,
                        &format!("write the cargo-release configuration to {}", cx.show(out)),
                        "release config",
                    )
                    .inputs(inputs)
                    .outputs(vec![cx.target(out)]),
                ),
                _ => Some(printed("print the cargo-release configuration".into()).inputs(inputs)),
            }
        }
        "version" => {
            let [level] = a.operands.as_slice() else {
                return None;
            };
            let execute = release_execute(&a)?;
            let o = op(
                Category::Edit,
                &format!("bump the version of {what} ({})", q(&level.text)),
                "release version",
            );
            let o = if execute { o } else { dry(o) };
            Some(o.inputs(inputs))
        }
        "hook" => {
            if !a.operands.is_empty() {
                return None;
            }
            let execute = release_execute(&a)?;
            // `cargo release hook` runs the hook even in dry-run mode (with `DRY_RUN=true`).
            let suffix = if execute { "" } else { " (dry run)" };
            Some(
                op(
                    Category::RunCode,
                    &format!("run the pre-release hook of {what}{suffix}"),
                    "release hook",
                )
                .inputs(inputs),
            )
        }
        _ => {
            if !a.operands.is_empty() {
                return None;
            }
            let execute = release_execute(&a)?;
            let o = match sub {
                "replace" => op(
                    Category::Edit,
                    &format!("apply the pre-release replacements to {what}"),
                    "release replace",
                ),
                "commit" => op(
                    Category::Edit,
                    &format!("create a release commit for {what}"),
                    "release commit",
                ),
                "publish" => op(
                    Category::Send,
                    &format!("publish {what}"),
                    "release publish",
                ),
                "owner" => op(
                    Category::Send,
                    &format!("ensure the crate owners of {what}"),
                    "release owner",
                ),
                "tag" => op(
                    Category::Edit,
                    &format!("create the release git tag for {what}"),
                    "release tag",
                ),
                "push" => op(
                    Category::Send,
                    &format!("push the release commits and tags of {what}"),
                    "release push",
                ),
                _ => return None,
            };
            let o = if execute { o } else { dry(o) };
            Some(o.inputs(inputs))
        }
    }
}

fn release_execute(a: &Parsed) -> Option<bool> {
    let exec = a.has(&["--execute"]);
    if exec && a.has(&["--dry-run"]) {
        return None;
    }
    Some(exec)
}

fn release_z_known(a: &Parsed) -> bool {
    a.values("-Z").iter().all(|z| {
        let name = z.text.split_once('=').map_or(z.text.as_str(), |(n, _)| n);
        !z.dynamic && name == "workspace-publish"
    })
}

fn release_inputs(cx: &Cx, a: &Parsed) -> Vec<Target> {
    let mut inputs = Scope::of(a).inputs(cx);
    inputs.extend(a.values("--config").into_iter().map(|c| cx.target(c)));
    inputs
}

// ------------------------------------------------------------------ cargo msrv

/// cargo-msrv 0.20.0-beta.6 shared options (`SharedOpts` + `ToolchainOpts` global flags).
macro_rules! msrv_shared {
    () => {
        "-h|--help -V|--version --path= --manifest-path= --output-format= \
        --no-user-output --no-log --log-target= --log-level="
    };
}

macro_rules! msrv_workspace {
    () => {
        " -p|--package= --workspace --exclude= --all"
    };
}

macro_rules! msrv_releases {
    () => {
        " --min|--minimum= --max|--maximum= --include-all-patch-releases --release-source= \
        --bundled-max-age= --bundled-fallback-source="
    };
}

macro_rules! msrv_toolchain {
    () => {
        " --target= --component="
    };
}

macro_rules! msrv_custom_check {
    () => {
        " --features= --all-features --no-default-features"
    };
}

const MSRV_GLOBAL: &str = concat!(msrv_shared!(), msrv_toolchain!());
const MSRV_FIND: &str = concat!(
    msrv_shared!(),
    msrv_workspace!(),
    msrv_releases!(),
    msrv_toolchain!(),
    msrv_custom_check!(),
    " --bisect --linear --write-toolchain-file|--toolchain-file --ignore-lockfile \
    --skip-unavailable-toolchains --no-check-feedback --write-msrv|--set"
);
const MSRV_VERIFY: &str = concat!(
    msrv_shared!(),
    msrv_workspace!(),
    msrv_releases!(),
    msrv_toolchain!(),
    msrv_custom_check!(),
    " --ignore-lockfile --no-check-feedback --rust-version="
);
const MSRV_LIST: &str = concat!(
    msrv_shared!(),
    msrv_workspace!(),
    " --variant= --highlight="
);
const MSRV_SHOW: &str = concat!(msrv_shared!(), msrv_workspace!());
const MSRV_SET: &str = concat!(
    msrv_shared!(),
    msrv_workspace!(),
    msrv_releases!(),
    " --workspace-msrv"
);
const MSRV_COMPLETIONS: &str = msrv_shared!();

fn msrv(cx: &Cx) -> Option<Operation> {
    let i = first_operand(cx.args, MSRV_GLOBAL)?;
    let global = clap(cx.args.get(..i)?, MSRV_GLOBAL)?;
    if let Some(o) = special(&global, "cargo msrv", "cargo-msrv") {
        return Some(o);
    }
    let sub = cx.args.get(i)?;
    if sub.dynamic || may_split(sub) {
        return None;
    }
    let sub = sub.text.as_str();
    let tail = cx.args.get(i + 1..).unwrap_or_default();
    let takes_custom = matches!(sub, "find" | "verify");
    let (own, rest) = split_dashdash(tail, takes_custom)?;
    if rest.iter().any(|w| w.dynamic) {
        return None;
    }
    let table = match sub {
        "find" => MSRV_FIND,
        "verify" => MSRV_VERIFY,
        "list" => MSRV_LIST,
        "show" => MSRV_SHOW,
        "set" => MSRV_SET,
        "completions" => MSRV_COMPLETIONS,
        _ => return None,
    };
    let a = clap(own, table)?;
    if let Some(o) = special(&a, &format!("cargo msrv {sub}"), "cargo-msrv") {
        return Some(o);
    }
    if uncertain(&a.operands) {
        return None;
    }
    let manifest = a
        .value("--manifest-path")
        .or_else(|| global.value("--manifest-path"));
    let dir = a.value("--path").or_else(|| global.value("--path"));
    if manifest.is_some() && dir.is_some() {
        return None;
    }
    let scope = Scope {
        crates: a.values("--package"),
        workspace: a.has(&["--workspace", "--all"]),
        manifest,
    };
    let what = match (scope.crates.as_slice(), scope.workspace, manifest, dir) {
        ([], false, None, Some(d)) => format!("the project at {}", cx.show(d)),
        _ => scope.what(cx),
    };
    let of = match (scope.crates.as_slice(), scope.workspace, manifest, dir) {
        ([], false, None, Some(d)) => format!(" of the project at {}", cx.show(d)),
        _ => scope.of_what(cx),
    };
    let mut inputs = scope.inputs(cx);
    inputs.extend(dir.map(|d| cx.target(d)));

    match sub {
        "find" => {
            if !a.operands.is_empty() {
                return None;
            }
            let write_msrv = a.has(&["--write-msrv"]);
            let write_tc = a.has(&["--write-toolchain-file"]);
            let mut outputs = Vec::new();
            if write_tc {
                let tc = relative_to(dir, &literal_word(cx, "rust-toolchain"));
                outputs.push(cx.target(&tc));
            }
            if write_msrv && let Some(m) = manifest {
                outputs.push(cx.target(m));
            }
            let mut extra = String::new();
            if !rest.is_empty() {
                let joined: Vec<&str> = rest.iter().map(|w| w.text.as_str()).collect();
                extra.push_str(&format!(" by running {}", q(&joined.join(" "))));
            }
            if write_msrv && write_tc {
                extra.push_str(" and write it to Cargo.toml and rust-toolchain");
            } else if write_msrv {
                extra.push_str(" and write it to Cargo.toml");
            } else if write_tc {
                extra.push_str(" and write rust-toolchain");
            }
            let cat = if !rest.is_empty() {
                Category::RunCode
            } else if write_msrv || write_tc {
                Category::Edit
            } else {
                Category::Fetch
            };
            Some(
                op(cat, &format!("find the MSRV of {what}{extra}"), "find msrv")
                    .inputs(inputs)
                    .outputs(outputs),
            )
        }
        "verify" => {
            if !a.operands.is_empty() {
                return None;
            }
            let ver = a
                .value("--rust-version")
                .map(|v| format!(" {}", q(&v.text)))
                .unwrap_or_default();
            let by = if rest.is_empty() {
                String::new()
            } else {
                let joined: Vec<&str> = rest.iter().map(|w| w.text.as_str()).collect();
                format!(" by running {}", q(&joined.join(" ")))
            };
            let cat = if rest.is_empty() {
                Category::Fetch
            } else {
                Category::RunCode
            };
            Some(
                op(
                    cat,
                    &format!("verify the MSRV{ver} of {what}{by}"),
                    "verify msrv",
                )
                .inputs(inputs),
            )
        }
        "list" => {
            if !a.operands.is_empty() {
                return None;
            }
            Some(printed(format!("list the MSRVs of the dependencies{of}")).inputs(inputs))
        }
        "show" => {
            if !a.operands.is_empty() {
                return None;
            }
            Some(printed(format!("show the MSRV{of}")).inputs(inputs))
        }
        "set" => {
            let [ver] = a.operands.as_slice() else {
                return None;
            };
            let outputs: Vec<Target> = manifest.iter().map(|m| cx.target(m)).collect();
            let phrase = if a.has(&["--workspace-msrv"]) {
                format!("set the workspace MSRV to {}", q(&ver.text))
            } else {
                format!("set the MSRV of {what} to {}", q(&ver.text))
            };
            Some(
                op(Category::Edit, &phrase, "set msrv")
                    .inputs(inputs)
                    .outputs(outputs),
            )
        }
        "completions" => {
            let [shell] = a.operands.as_slice() else {
                return None;
            };
            Some(printed(format!(
                "print the cargo-msrv completion script for {}",
                q(&shell.text)
            )))
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ cargo mutants

/// cargo-mutants 27.1.0 (`src/main.rs` + `src/options.rs`).
/// Note: `--version` is long-only; `-V` is `--unviable`.
/// Left out: `-C|--cargo-arg` and `--cargo-test-arg` (pass arbitrary cargo flags).
const MUTANTS: &str = "-h|--help --version --cap-lints= --profile= --config= --no-config \
    --copy-target= --copy-vcs|--copy_git= --gitignore= --in-place --no-copy-target \
    --leak-dirs -L|--level= --Zmutate-file= --baseline= --build-timeout-multiplier= \
    --build-timeout= --check -j|--jobs= --jobserver= --jobserver-tasks= --list \
    --list-files --minimum-test-timeout= --no-shuffle --shard= --shuffle -t|--timeout= \
    --timeout-multiplier= --features= --no-default-features --all-features \
    -F|--re|--regex|--examine-regex|--examine-re= -e|--exclude= \
    -E|--exclude-re|--exclude-regex= -f|--file= -D|--in-diff= --iterate -p|--package= \
    --skip-calls= --skip-calls-defaults= --workspace --error= -d|--dir= \
    --manifest-path= --completions= --all-logs --annotations= -v|--caught --colors= \
    --json --line-col= --no-times -o|--output= -V|--unviable --test-package= \
    --test-workspace= --emit-schema= --emit-diffs|--diff --test-tool= --sharding=";

fn mutants(cx: &Cx) -> Option<Operation> {
    let (own, rest) = after_dashdash(cx.args);
    if rest.iter().any(|w| w.dynamic) {
        return None;
    }
    let a = clap(own, MUTANTS)?;
    if let Some(o) = special(&a, "cargo mutants", "cargo-mutants") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    if let Some(shell) = a.value("--completions") {
        return Some(printed(format!(
            "print the cargo-mutants completion script for {}",
            q(&shell.text)
        )));
    }
    if a.has(&["--emit-schema"]) {
        return Some(printed(
            "print the schema of the cargo-mutants configuration".into(),
        ));
    }
    let manifest = a.value("--manifest-path");
    let dir = a.value("--dir");
    if manifest.is_some() && dir.is_some() {
        return None;
    }
    let scope = Scope::of(&a);
    let of = match (scope.crates.as_slice(), scope.workspace, manifest, dir) {
        ([], false, None, Some(d)) => format!(" of {}", cx.show(d)),
        _ => scope.of_what(cx),
    };
    let mut inputs = scope.inputs(cx);
    for opt in ["--dir", "--config", "--in-diff"] {
        inputs.extend(a.values(opt).into_iter().map(|f| cx.target(f)));
    }
    if let Some(file) = a.value("--Zmutate-file") {
        inputs.push(cx.target(file));
        return Some(
            op(
                Category::Find,
                &format!("list the possible mutants in {}", cx.show(file)),
                "list mutants",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&["--list-files"]) {
        return Some(
            op(
                Category::Find,
                &format!("list the source files to mutate{of}"),
                "list files",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&["--list"]) {
        return Some(
            op(
                Category::Find,
                &format!("list the possible mutants{of}"),
                "list mutants",
            )
            .inputs(inputs)
            .outputs(vec![Target::Stdout]),
        );
    }
    let out_word = match a.value("--output") {
        Some(o) => o.clone(),
        None => relative_to(dir, &literal_word(cx, "mutants.out")),
    };
    let outputs = vec![cx.target(&out_word)];
    if a.has(&["--check"]) {
        return Some(
            op(
                Category::Other,
                &format!("check the generated mutants{of} without running tests"),
                "check mutants",
            )
            .inputs(inputs)
            .outputs(outputs),
        );
    }
    let in_place = if a.has(&["--in-place"]) {
        " in place"
    } else {
        ""
    };
    let with = with_args(rest);
    Some(
        op(
            Category::RunCode,
            &format!("run mutation tests{of}{in_place}{with}"),
            "mutation test",
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

// ------------------------------------------------------------------ flamegraph

/// Shared `flamegraph::Options` + `FlamegraphOptions` (flamegraph 0.6.15, `src/lib.rs`).
/// Left out: `-c|--cmd` (custom perf/dtrace command) and `--post-process` (runs an
/// arbitrary command on folded stacks).
macro_rules! flamegraph_opts {
    () => {
        "-h|--help -V|--version -v|--verbose -o|--output= --open --root=* -F|--freq= \
        -z|--compression-level=* --ignore-status --no-inline --title= --subtitle= \
        --deterministic -i|--inverted --reverse --notes= --min-width= --image-width= \
        --palette= --skip-after= --flamechart"
    };
}

/// `cargo flamegraph` (`src/bin/cargo-flamegraph.rs`).
const CARGO_FLAMEGRAPH: &str = concat!(
    flamegraph_opts!(),
    " --dev --profile= -p|--package= -b|--bin= --target= --example= --test= \
    --unit-test=* --unit-test-kind= --unit-bench=* --bench= --manifest-path= \
    -f|--features= --no-default-features -r|--release"
);

/// Standalone `flamegraph` (`src/bin/flamegraph.rs`).
const FLAMEGRAPH: &str = concat!(flamegraph_opts!(), " -p|--pid= --completions= --perfdata=");

fn flamegraph_root(a: &Parsed) -> Option<&'static str> {
    if !a.has(&["--root"]) {
        return Some("");
    }
    // `--root=<SUDO FLAGS>` passes arbitrary flags to sudo: leave unknown.
    if a.value("--root").is_some() {
        return None;
    }
    Some(" as root")
}

fn flamegraph_out(cx: &Cx, a: &Parsed) -> Word {
    a.value("--output")
        .cloned()
        .unwrap_or_else(|| literal_word(cx, "flamegraph.svg"))
}

fn cargo_flamegraph(cx: &Cx) -> Option<Operation> {
    let (own, rest) = after_dashdash(cx.args);
    if rest.iter().any(|w| w.dynamic) {
        return None;
    }
    let a = clap(own, CARGO_FLAMEGRAPH)?;
    if let Some(o) = special(&a, "cargo flamegraph", "cargo-flamegraph") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    let root = flamegraph_root(&a)?;
    let scope = Scope::of(&a);
    let target = if let Some(b) = a.value("--bin") {
        q(&b.text)
    } else if let Some(e) = a.value("--example") {
        format!("the example {}", q(&e.text))
    } else if let Some(t) = a.value("--test") {
        format!("the test {}", q(&t.text))
    } else if let Some(b) = a.value("--bench") {
        format!("the benchmark {}", q(&b.text))
    } else if a.has(&["--unit-test"]) {
        match a.value("--unit-test") {
            Some(u) => format!("the unit tests of {}", q(&u.text)),
            None => "the unit tests".to_string(),
        }
    } else if a.has(&["--unit-bench"]) {
        match a.value("--unit-bench") {
            Some(u) => format!("the unit benchmarks of {}", q(&u.text)),
            None => "the unit benchmarks".to_string(),
        }
    } else {
        scope.what(cx)
    };
    let out = flamegraph_out(cx, &a);
    let open = if a.has(&["--open"]) {
        " and open it"
    } else {
        ""
    };
    Some(
        op(
            Category::RunCode,
            &format!(
                "profile {target}{} and write the flamegraph to {}{root}{open}",
                with_args(rest),
                cx.show(&out)
            ),
            "flamegraph",
        )
        .inputs(scope.inputs(cx))
        .outputs(vec![cx.target(&out)]),
    )
}

fn flamegraph(cx: &Cx) -> Option<Operation> {
    let (own, rest) = after_dashdash(cx.args);
    if rest.iter().any(|w| w.dynamic) {
        return None;
    }
    let a = clap(own, FLAMEGRAPH)?;
    if let Some(o) = special(&a, "flamegraph", "flamegraph") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    if let Some(shell) = a.value("--completions") {
        return Some(printed(format!(
            "print the flamegraph completion script for {}",
            q(&shell.text)
        )));
    }
    let root = flamegraph_root(&a)?;
    let out = flamegraph_out(cx, &a);
    let open = if a.has(&["--open"]) {
        " and open it"
    } else {
        ""
    };
    let perf = a.value("--perfdata");
    let pids = a.values("--pid");
    match (perf, pids.as_slice(), rest.is_empty()) {
        (Some(p), [], true) => Some(
            op(
                Category::Write,
                &format!(
                    "generate a flamegraph from {} into {}{open}",
                    cx.show(p),
                    cx.show(&out)
                ),
                "flamegraph",
            )
            .inputs(vec![cx.target(p)])
            .outputs(vec![cx.target(&out)]),
        ),
        (None, [_, ..], true) => {
            let pid_list = list(quoted(&pids));
            Some(
                op(
                    Category::RunCode,
                    &format!(
                        "profile process {pid_list} and write the flamegraph to {}{root}{open}",
                        cx.show(&out)
                    ),
                    "flamegraph",
                )
                .outputs(vec![cx.target(&out)]),
            )
        }
        (None, [], false) => {
            let joined: Vec<&str> = rest.iter().map(|w| w.text.as_str()).collect();
            Some(
                op(
                    Category::RunCode,
                    &format!(
                        "profile {} and write the flamegraph to {}{root}{open}",
                        q(&joined.join(" ")),
                        cx.show(&out)
                    ),
                    "flamegraph",
                )
                .outputs(vec![cx.target(&out)]),
            )
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ wasm-pack

/// wasm-pack 0.15.2 global options (`src/lib.rs`).
const WASM_PACK_GLOBAL: &str = "-h|--help -V|--version -v|--verbose -q|--quiet --log-level=";
const WASM_PACK_BUILD: &str = "-h|--help -s|--scope= -m|--mode= --no-typescript \
    --no-gitignore --weak-refs --reference-types -t|--target= --debug --dev --release \
    --profiling --profile= -d|--out-dir= --out-name= --no-pack|--no-package \
    --no-opt|--no-optimization --panic-unwind";
const WASM_PACK_TEST: &str = "-h|--help --node --firefox --geckodriver= --chrome \
    --chromedriver= --safari --safaridriver= --headless -m|--mode= -r|--release \
    --panic-unwind";
const WASM_PACK_PACK: &str = "-h|--help -d|--pkg-dir=";
const WASM_PACK_PUBLISH: &str = "-h|--help -t|--target= -a|--access= --tag= -d|--pkg-dir=";
const WASM_PACK_NEW: &str = "-h|--help --template= -m|--mode=";
const WASM_PACK_LOGIN: &str = "-h|--help -r|--registry= -s|--scope= -t|--auth-type=";

fn wasm_pack(cx: &Cx) -> Option<Operation> {
    let i = first_operand(cx.args, WASM_PACK_GLOBAL)?;
    let global = clap(cx.args.get(..i)?, WASM_PACK_GLOBAL)?;
    if let Some(o) = special(&global, "wasm-pack", "wasm-pack") {
        return Some(o);
    }
    let sub = cx.args.get(i)?;
    if sub.dynamic || may_split(sub) {
        return None;
    }
    let tail = cx.args.get(i + 1..).unwrap_or_default();
    let sub = match sub.text.as_str() {
        "init" => "build",
        "adduser" | "add-user" => "login",
        s => s,
    };
    match sub {
        "build" => wasm_pack_build(cx, tail),
        "test" => wasm_pack_test(cx, tail),
        "pack" => wasm_pack_pack(cx, tail),
        "publish" => wasm_pack_publish(cx, tail),
        "new" => wasm_pack_new(cx, tail),
        "login" => wasm_pack_login(tail),
        _ => None,
    }
}

fn wasm_pack_build(cx: &Cx, words: &[Word]) -> Option<Operation> {
    let (own, rest) = after_dashdash(words);
    let a = clap(own, WASM_PACK_BUILD)?;
    if asks_help(&a) {
        return Some(help_op("wasm-pack build"));
    }
    if a.operands.len() > 1 || uncertain(&a.operands) {
        return None;
    }
    let mut outputs = Vec::new();
    let mut inputs = Vec::new();
    if !rest.is_empty() {
        let extra = parse(rest, CARGO_BUILD)?;
        if asks_help(&extra) || !extra.operands.is_empty() {
            return None;
        }
        inputs.extend(Scope::of(&extra).inputs(cx));
        outputs.extend(build_outputs(cx, &extra));
    }
    let path = a.operands.first().copied();
    if let Some(p) = path {
        inputs.push(cx.target(p));
    }
    let out_raw = a
        .value("--out-dir")
        .cloned()
        .unwrap_or_else(|| literal_word(cx, "pkg"));
    let out_resolved = relative_to(path, &out_raw);
    outputs.push(cx.target(&out_resolved));

    let what = path.map_or_else(|| "the project".to_string(), |p| cx.show(p));
    let target = a
        .value("--target")
        .map(|t| format!(" for {}", q(&t.text)))
        .unwrap_or_default();
    Some(
        op(
            Category::Write,
            &format!(
                "build the WebAssembly package of {what}{target} into {}",
                cx.show(&out_raw)
            ),
            "build wasm",
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

fn wasm_pack_test(cx: &Cx, words: &[Word]) -> Option<Operation> {
    let (own, rest) = after_dashdash(words);
    let a = clap(own, WASM_PACK_TEST)?;
    if asks_help(&a) {
        return Some(help_op("wasm-pack test"));
    }
    if a.operands.len() > 1 || uncertain(&a.operands) {
        return None;
    }
    let node = a.has(&["--node"]);
    let chrome = a.has(&["--chrome", "--chromedriver"]);
    let firefox = a.has(&["--firefox", "--geckodriver"]);
    let safari = a.has(&["--safari", "--safaridriver"]);
    let any_browser = chrome || firefox || safari;
    if !node && !any_browser {
        return None;
    }
    if a.has(&["--headless"]) && !any_browser {
        return None;
    }
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    if !rest.is_empty() {
        let (cargo_part, harness_part) = after_dashdash(rest);
        if harness_part.iter().any(|w| w.dynamic) {
            return None;
        }
        let extra = parse(cargo_part, CARGO_TEST)?;
        if asks_help(&extra) || extra.operands.len() > 1 || uncertain(&extra.operands) {
            return None;
        }
        inputs.extend(Scope::of(&extra).inputs(cx));
        outputs.extend(build_outputs(cx, &extra));
    }
    let path = a.operands.first().copied();
    if let Some(p) = path {
        inputs.push(cx.target(p));
    }
    for drv in ["--chromedriver", "--geckodriver", "--safaridriver"] {
        inputs.extend(a.values(drv).into_iter().map(|d| cx.target(d)));
    }
    let headless = if a.has(&["--headless"]) {
        "headless "
    } else {
        ""
    };
    let mut envs = Vec::new();
    if node {
        envs.push("Node.js".to_string());
    }
    if chrome {
        envs.push(format!("{headless}Chrome"));
    }
    if firefox {
        envs.push(format!("{headless}Firefox"));
    }
    if safari {
        envs.push(format!("{headless}Safari"));
    }
    let what = path.map_or_else(|| "the project".to_string(), |p| cx.show(p));
    Some(
        op(
            Category::RunCode,
            &format!("run the WebAssembly tests of {what} in {}", list(envs)),
            "test wasm",
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

fn wasm_pack_pack(cx: &Cx, words: &[Word]) -> Option<Operation> {
    let a = clap(words, WASM_PACK_PACK)?;
    if asks_help(&a) {
        return Some(help_op("wasm-pack pack"));
    }
    if a.operands.len() > 1 || uncertain(&a.operands) {
        return None;
    }
    let path = a.operands.first().copied();
    let pkg_raw = a
        .value("--pkg-dir")
        .cloned()
        .unwrap_or_else(|| literal_word(cx, "pkg"));
    let pkg_resolved = relative_to(path, &pkg_raw);
    let mut inputs = vec![cx.target(&pkg_resolved)];
    if let Some(p) = path {
        inputs.push(cx.target(p));
    }
    Some(
        op(
            Category::Archive,
            &format!(
                "pack the WebAssembly package in {} into a tarball",
                cx.show(&pkg_resolved)
            ),
            "pack wasm",
        )
        .inputs(inputs),
    )
}

fn wasm_pack_publish(cx: &Cx, words: &[Word]) -> Option<Operation> {
    let a = clap(words, WASM_PACK_PUBLISH)?;
    if asks_help(&a) {
        return Some(help_op("wasm-pack publish"));
    }
    if a.operands.len() > 1 || uncertain(&a.operands) {
        return None;
    }
    let path = a.operands.first().copied();
    let pkg_raw = a
        .value("--pkg-dir")
        .cloned()
        .unwrap_or_else(|| literal_word(cx, "pkg"));
    let pkg_resolved = relative_to(path, &pkg_raw);
    let mut inputs = vec![cx.target(&pkg_resolved)];
    if let Some(p) = path {
        inputs.push(cx.target(p));
    }
    Some(
        op(
            Category::Send,
            &format!(
                "publish the WebAssembly package in {} to npm",
                cx.show(&pkg_resolved)
            ),
            "publish wasm",
        )
        .inputs(inputs),
    )
}

fn wasm_pack_new(cx: &Cx, words: &[Word]) -> Option<Operation> {
    let a = clap(words, WASM_PACK_NEW)?;
    if asks_help(&a) {
        return Some(help_op("wasm-pack new"));
    }
    let [name] = a.operands.as_slice() else {
        return None;
    };
    if may_split(name) {
        return None;
    }
    let from = a
        .value("--template")
        .map(|t| format!(" from {}", t.text))
        .unwrap_or_default();
    Some(
        op(
            Category::Write,
            &format!("create the WebAssembly project {}{from}", cx.show(name)),
            "create wasm project",
        )
        .outputs(vec![cx.target(name)]),
    )
}

fn wasm_pack_login(words: &[Word]) -> Option<Operation> {
    let a = clap(words, WASM_PACK_LOGIN)?;
    if asks_help(&a) {
        return Some(help_op("wasm-pack login"));
    }
    if !a.operands.is_empty() {
        return None;
    }
    let reg = a
        .value("--registry")
        .map(|r| format!(" {}", r.text))
        .unwrap_or_default();
    Some(op(
        Category::Other,
        &format!("log in to the npm registry{reg}"),
        "login",
    ))
}

// ------------------------------------------------------------------ cross

/// `cross` 0.2.5 (`cross-rs/cross`): drop-in Cargo wrapper for cross-compilation.
fn cross(cx: &Cx) -> Option<Operation> {
    let args = match cx.args.first() {
        Some(w) if w.text.starts_with('+') => {
            if w.dynamic || may_split(w) {
                return None;
            }
            cx.args.get(1..)?
        }
        _ => cx.args,
    };
    let i = first_operand(args, CARGO_GLOBAL)?;
    let global = parse(args.get(..i)?, CARGO_GLOBAL)?;
    if let Some(o) = special(&global, "cross", "cross") {
        return Some(o);
    }
    if global.has(&["--list"]) {
        return Some(printed("list the installed cross commands".into()));
    }
    let sub = args.get(i)?;
    if sub.dynamic || may_split(sub) {
        return None;
    }
    let own = args.get(i + 1..).unwrap_or_default();
    let run_sub = |inner: &Cx, sub_name: &str| -> Option<Operation> {
        let canonical = match sub_name {
            "b" => "build",
            "c" => "check",
            "d" => "doc",
            "r" => "run",
            "t" => "test",
            s => s,
        };
        if !matches!(
            canonical,
            "build"
                | "check"
                | "test"
                | "run"
                | "clippy"
                | "bench"
                | "doc"
                | "rustc"
                | "rustdoc"
                | "clean"
                | "metadata"
                | "help"
                | "version"
        ) {
            return None;
        }
        if canonical == "version" {
            return own.is_empty().then(|| version_op("cross"));
        }
        if canonical == "help" {
            let h = parse(own, "-h|--help")?;
            if uncertain(&h.operands) {
                return None;
            }
            return match h.operands.as_slice() {
                [] => Some(help_op("cross")),
                [one] => Some(help_op(&format!("cross {}", one.text))),
                _ => None,
            };
        }
        let mut o = cargo_subcommand(inner, canonical)?;
        if o.short == "help" {
            o.phrase = o.phrase.replacen("of `cargo ", "of `cross ", 1);
        } else {
            o.phrase.push_str(", via cross");
        }
        Some(o)
    };
    let Some(dir) = global.value("-C") else {
        return run_sub(&Cx { args: own, ..*cx }, &sub.text);
    };
    if dir.dynamic || dir.text.is_empty() {
        return None;
    }
    let moved = in_dir(cx.cmd, path::join(cx.cmd.cwd.as_deref(), &dir.text));
    let inner = Cx {
        cmd: &moved,
        args: own,
        ..*cx
    };
    let mut o = run_sub(&inner, &sub.text)?;
    if o.short != "help" {
        o.phrase = format!("{}, in {}", o.phrase, dir.text);
    }
    Some(o)
}
