//! Cargo plugins (`cargo-NAME` on PATH, run as `cargo NAME`). Each has its own option
//! table: from the binary's `--help` where it is installed here (cargo-binstall 1.17.5,
//! cargo-outdated 0.17.0, cargo-edit 0.13.8's `upgrade` / `set-version`,
//! cargo-update 18.0.0's `install-update`, cargo-about 0.8.4), else from the tool's
//! source (cargo-llvm-cov 0.9.4, `src/cli.rs`; cargo-miri, which takes cargo's own
//! options). More, read from their source only, in [`super::cargo_plugins_src`]. A
//! plugin without a table is unknown.

use super::rust::{Scope, asks_help, dry, parse, printed, split_dashdash, test, uncertain};
use super::*;
use crate::ops::modern::Parsed;
use crate::ops::system::{help_op, version_op};

/// `cargo SUB …` for a subcommand cargo doesn't have built in.
pub(super) fn plugin(cx: &Cx, sub: &str) -> Option<Operation> {
    match sub {
        "binstall" => binstall(cx),
        "outdated" => outdated(cx),
        "upgrade" => upgrade(cx),
        "set-version" => set_version(cx),
        "install-update" => install_update(cx),
        "about" => about(cx),
        "miri" => miri(cx),
        "llvm-cov" => llvm_cov(cx),
        "nextest" => super::cargo_plugins_src::nextest(cx),
        "insta" => super::cargo_plugins_src::insta(cx),
        "audit" => super::cargo_plugins_src::audit(cx),
        "deny" => super::cargo_plugins_src::deny(cx),
        "udeps" => super::cargo_plugins_src::udeps(cx),
        "expand" => super::cargo_plugins_src::expand(cx),
        "machete" => super::cargo_plugins_src::machete(cx),
        _ => None,
    }
}

/// The help or the version, when the first of them asks for it.
fn special(a: &Parsed, name: &str) -> Option<Operation> {
    a.flags.iter().find_map(|(f, _)| match *f {
        "--help" => Some(help_op(&format!("cargo {name}"))),
        "--version" => Some(version_op(&format!("cargo-{name}"))),
        _ => None,
    })
}

/// cargo-binstall 1.17.5: `--version` takes a version (`-V` prints binstall's).
const BINSTALL: &str = "-h|--help --version= --targets= --bin=+ --manifest-path= --git= \
    --bin-dir= --pkg-fmt= --pkg-url= --rate-limit= --strategies= --disable-strategies= \
    --no-discover-github-token --maximum-resolution-timeout= --no-symlinks --dry-run \
    -y|--no-confirm --no-cleanup --continue-on-failure --no-track --disable-telemetry \
    --install-path= --root= --index= --registry= --locked --force --min-tls-version= \
    --root-certificates= --json-output --github-token= --only-signed --skip-signatures \
    --settings= -V --log-level= -v|--verbose -q|--quiet";

fn binstall(cx: &Cx) -> Option<Operation> {
    let a = parse(cx.args, BINSTALL)?;
    if let Some((f, _)) = a.flags.iter().find(|(f, _)| matches!(*f, "--help" | "-V")) {
        return Some(if *f == "--help" {
            help_op("cargo binstall")
        } else {
            version_op("cargo-binstall")
        });
    }
    let ops = &a.operands;
    if ops.is_empty() || uncertain(ops) {
        return None;
    }
    let version = a
        .value("--version")
        .map(|v| format!(" version {}", q(&v.text)))
        .unwrap_or_default();
    let mut outputs: Vec<Target> = Vec::new();
    let mut into = String::new();
    for dir in ["--root", "--install-path", "--bin-dir"] {
        if let Some(d) = a.value(dir) {
            into = format!(", into {}", cx.show(d));
            outputs.push(cx.target(d));
        }
    }
    // Where it comes from: a URL template, a git repository, another registry.
    let source = match (a.value("--git"), a.value("--pkg-url")) {
        (Some(_), Some(_)) => return None,
        (Some(g), None) => format!(" from {}", g.text),
        (None, Some(u)) => format!(" from a prebuilt binary at {}", u.text),
        (None, None) => match a.value("--registry").or(a.value("--index")) {
            Some(r) => format!(" from a prebuilt binary or the registry {}", q(&r.text)),
            None => " from a prebuilt binary".to_string(),
        },
    };
    let inputs: Vec<Target> = ["--manifest-path", "--root-certificates", "--settings"]
        .iter()
        .flat_map(|o| a.values(o))
        .map(|f| cx.target(f))
        .collect();
    let o = op(
        Category::Fetch,
        &format!("install {}{version}{source}{into}", list(quoted(ops))),
        "install",
    )
    .inputs(inputs)
    .outputs(outputs);
    Some(if a.has(&["--dry-run"]) { dry(o) } else { o })
}

/// cargo-outdated 0.17.0.
const OUTDATED: &str = "--format= --color= --features= -i|--ignore= -x|--exclude= \
    -m|--manifest-path= -q|--quiet -v|--verbose --exit-code= -p|--packages= -r|--root= \
    -d|--depth= -R|--root-deps-only -w|--workspace -a|--aggressive \
    -e|--ignore-external-rel -o|--offline -h|--help -V|--version";

fn outdated(cx: &Cx) -> Option<Operation> {
    let a = parse(cx.args, OUTDATED)?;
    if let Some(o) = special(&a, "outdated") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    let of = if a.has(&["--workspace"]) {
        " of the workspace"
    } else {
        ""
    };
    Some(
        op(
            Category::Fetch,
            &format!("check the dependencies{of} for newer versions"),
            "outdated",
        )
        .inputs(manifest(cx, &a))
        .outputs(vec![Target::Stdout]),
    )
}

fn manifest(cx: &Cx, a: &Parsed) -> Vec<Target> {
    a.value("--manifest-path")
        .iter()
        .map(|m| cx.target(m))
        .collect()
}

/// cargo-edit 0.13.8, `cargo upgrade --help`.
const UPGRADE: &str = "-n|--dry-run --manifest-path= --rust-version= --ignore-rust-version \
    --locked -v|--verbose -q|--quiet -Z= -h|--help -V|--version --compatible=* \
    -i|--incompatible=* --pinned=* -p|--package= --exclude= --recursive=*";

fn upgrade(cx: &Cx) -> Option<Operation> {
    let a = parse(cx.args, UPGRADE)?;
    if let Some(o) = special(&a, "upgrade") {
        return Some(o);
    }
    if !a.operands.is_empty() {
        return None;
    }
    let crates = a.values("--package");
    let what = match crates.as_slice() {
        [] => "the dependency requirements".to_string(),
        many => list(quoted(many)),
    };
    let incompatible = a
        .flags
        .iter()
        .rev()
        .find(|(f, _)| *f == "--incompatible")
        .is_some_and(|(_, v)| v.as_ref().is_none_or(|v| v.text == "allow"));
    let also = if incompatible {
        ", to incompatible versions too"
    } else {
        ""
    };
    let o = op(
        Category::Edit,
        &format!("upgrade {what} in Cargo.toml{also}"),
        "upgrade",
    )
    .inputs(manifest(cx, &a));
    Some(if a.has(&["--dry-run"]) { dry(o) } else { o })
}

/// cargo-edit 0.13.8, `cargo set-version --help`.
const SET_VERSION: &str = "--bump= -m|--metadata= --manifest-path= -p|--package= --all \
    --workspace -n|--dry-run --exclude= --offline --locked -v|--verbose -q|--quiet -Z= \
    -h|--help -V|--version";

fn set_version(cx: &Cx) -> Option<Operation> {
    let a = parse(cx.args, SET_VERSION)?;
    if let Some(o) = special(&a, "set-version") {
        return Some(o);
    }
    if uncertain(&a.operands) {
        return None;
    }
    let what = Scope::of(&a).what(cx);
    let phrase = match (a.operands.as_slice(), a.value("--bump")) {
        ([v], None) => format!("set the version of {what} to {}", q(&v.text)),
        ([], Some(b)) => format!("bump the version of {what} ({})", b.text),
        _ => return None,
    };
    let o = op(Category::Edit, &phrase, "set version").inputs(manifest(cx, &a));
    Some(if a.has(&["--dry-run"]) { dry(o) } else { o })
}

/// cargo-update 18.0.0, `cargo install-update --help` (`--root` is an alias of
/// `--cargo-dir`).
const INSTALL_UPDATE: &str = "-a|--all -c|--cargo-dir|--root= -d|--downdate -f|--force \
    -g|--git -h|--help -i|--allow-no-update -j|--jobs= -l|--list --locked -q|--quiet \
    -r|--install-cargo= -s|--filter= -t|--temp-dir= -V|--version";

fn install_update(cx: &Cx) -> Option<Operation> {
    let (own, rest) = after_dashdash(cx.args);
    let a = parse(own, INSTALL_UPDATE)?;
    if let Some(o) = special(&a, "install-update") {
        return Some(o);
    }
    // `-r CARGO` installs with another program.
    if a.has(&["--install-cargo"]) {
        return None;
    }
    let mut names: Vec<&Word> = a.operands.clone();
    names.extend(rest.iter());
    if uncertain(&names) {
        return None;
    }
    let which = match names.as_slice() {
        [] => "the installed cargo binaries".to_string(),
        many => format!("the installed cargo binaries {}", list(quoted(many))),
    };
    // `-c DIR`: the cargo home whose binaries it works on.
    let home = a.value("--cargo-dir");
    let in_home = home
        .map(|h| format!(", in {}", cx.show(h)))
        .unwrap_or_default();
    let homes: Vec<Target> = home.iter().map(|h| cx.target(h)).collect();
    if a.has(&["--list"]) {
        return Some(
            op(
                Category::Fetch,
                &format!("list {which} and their updates{in_home}"),
                "list updates",
            )
            .inputs(homes)
            .outputs(vec![Target::Stdout]),
        );
    }
    if names.is_empty() && !a.has(&["--all"]) {
        return None;
    }
    let mut outputs = homes;
    outputs.extend(a.values("--temp-dir").iter().map(|t| cx.target(t)));
    Some(
        op(
            Category::Fetch,
            &format!("update {which}{in_home}"),
            "update",
        )
        .outputs(outputs),
    )
}

/// cargo-about 0.8.4, `cargo about generate --help` (the global options before it).
const ABOUT_GLOBAL: &str = "-L= -c|--color= -h|--help -V|--version";
const ABOUT_GENERATE: &str = "-c|--config= --threshold= -n|--name= -o|--output-file= \
    --features= --all-features --no-default-features --target= --offline --locked \
    --frozen -m|--manifest-path= --workspace --fail --format= -h|--help";

fn about(cx: &Cx) -> Option<Operation> {
    let i = crate::ops::modern::first_operand(cx.args, ABOUT_GLOBAL)?;
    let global = parse(cx.args.get(..i)?, ABOUT_GLOBAL)?;
    if let Some(o) = special(&global, "about") {
        return Some(o);
    }
    if cx.args.get(i)?.text != "generate" {
        return None;
    }
    // Its `--config` is cargo-about's own file (not cargo's).
    let a = crate::ops::modern::clap(cx.args.get(i + 1..)?, ABOUT_GENERATE)?;
    if asks_help(&a) {
        return Some(help_op("cargo about generate"));
    }
    let templates = &a.operands;
    if templates.len() > 1 || uncertain(templates) {
        return None;
    }
    let mut inputs: Vec<Target> = templates.iter().map(|t| cx.target(t)).collect();
    inputs.extend(a.value("--config").map(|c| cx.target(c)));
    inputs.extend(manifest(cx, &a));
    Some(match a.value("--output-file") {
        Some(out) => op(
            Category::Write,
            &format!("write the licenses of the dependencies to {}", cx.show(out)),
            "licenses",
        )
        .inputs(inputs)
        .outputs(vec![cx.target(out)]),
        None => printed("print the licenses of the dependencies".into()).inputs(inputs),
    })
}

/// `cargo miri test|run|setup|clean` (Miri's README: `test` and `run` take cargo's own
/// options).
fn miri(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?;
    let rest = Cx {
        args: cx.args.get(1..)?,
        ..*cx
    };
    let mut o = match sub.text.as_str() {
        "test" | "t" => test(&rest, "test")?,
        "run" | "r" => super::rust::run(&rest)?,
        "setup" if rest.args.is_empty() => {
            return Some(op(
                Category::Fetch,
                "prepare the Miri sysroot",
                "miri setup",
            ));
        }
        "clean" if rest.args.is_empty() => {
            return Some(op(
                Category::Delete,
                "delete the Miri sysroot",
                "miri clean",
            ));
        }
        _ => return None,
    };
    if o.short != "help" {
        o.phrase.push_str(" in the Miri interpreter");
    }
    Some(o)
}

/// cargo-llvm-cov 0.9.4 (`src/cli.rs`, a lexopt reader: a value is the next word
/// whatever it is). Options it passes on to cargo unread are not taken.
const LLVM_COV: &str = "--color= -m|--manifest-path= --frozen --locked --offline --doctests \
    --ignore-run-fail --no-run --no-fail-fast --lib --bin= --bins --example= --examples \
    --test= --tests --bench= --benches --all-targets --doc -p|--package= --workspace|--all \
    --exclude= --exclude-from-test= --exclude-from-report= --no-cfg-coverage \
    --no-cfg-coverage-nightly --dep-coverage= -r|--release --profile= --cargo-profile= \
    --target= --coverage-target-only --coverage-host-only --remap-path-prefix \
    --include-ffi --no-clean --no-rustc-wrapper --profraw-only --no-report --json --lcov \
    --cobertura --codecov --text --html --open --summary-only --skip-functions \
    --continuous-mode --branch --mcdc --output-path= --output-dir= --failure-mode= \
    --ignore-filename-regex= --object= --no-default-ignore-filename-regex \
    --disable-default-ignore-filename-regex --show-instantiations --include-examples \
    --coverage-watermark= --hide-instantiations --fail-under-functions= \
    --fail-under-lines= --fail-under-file-lines= --fail-under-regions= \
    --fail-uncovered-lines= --fail-uncovered-regions= --fail-uncovered-functions= \
    --show-missing-lines --include-build-script --sh --export-prefix --pwsh \
    --with-pwsh-env-prefix --cmd --csh --fish --nu --xonsh -v|--verbose -h|--help \
    -V|--version -Z= -F|--features= -j|--jobs= -q|--quiet --all-features \
    --no-default-features --keep-going --ignore-rust-version";

fn llvm_cov(cx: &Cx) -> Option<Operation> {
    let (own, rest) = split_dashdash(cx.args, true)?;
    let a = crate::ops::strict(own, LLVM_COV, crate::ops::EXACT)?;
    for (f, _) in &a.flags {
        match f.as_str() {
            "--help" => return Some(help_op("cargo llvm-cov")),
            "--version" => return Some(version_op("cargo-llvm-cov")),
            _ => {}
        }
    }
    let (sub, ops) = match a.operands.split_first() {
        Some((s, ops)) => (s.text.as_str(), ops),
        None => ("test", &[][..]),
    };
    if !ops.is_empty() {
        return None;
    }
    let crates = a.values(&["--package"]);
    let of = match crates.as_slice() {
        [] if a.has(&["--workspace"]) => " of the workspace".to_string(),
        [] => String::new(),
        many => format!(" of {}", list(quoted(many))),
    };
    let out_path = a.value(&["--output-path"]);
    let out_dir = a.value(&["--output-dir"]);
    let mut outputs: Vec<Target> = out_path
        .iter()
        .chain(out_dir.iter())
        .map(|o| cx.target(o))
        .collect();
    let report = match (out_path, out_dir) {
        (Some(p), _) => format!(", writing the report to {}", cx.show(p)),
        (None, Some(d)) => format!(", writing the report to {}", cx.show(d)),
        (None, None) if a.has(&["--open"]) => ", then open the report".to_string(),
        _ => String::new(),
    };
    let report = if a.has(&["--no-report"]) {
        String::new()
    } else {
        report
    };
    let with = if rest.is_empty() {
        String::new()
    } else {
        with_args(rest)
    };
    Some(
        match sub {
            "test" => op(
                Category::RunCode,
                &format!("run the tests{of} and measure their code coverage{with}{report}"),
                "coverage",
            ),
            "nextest" => op(
                Category::RunCode,
                &format!("run the tests{of} with nextest and measure their code coverage{report}"),
                "coverage",
            ),
            "run" => {
                let target = match (a.value(&["--bin"]), a.value(&["--example"])) {
                    (Some(b), _) => q(&b.text),
                    (None, Some(e)) => format!("the example {}", q(&e.text)),
                    (None, None) => "the project".to_string(),
                };
                op(
                    Category::RunCode,
                    &format!("build and run {target} and measure its code coverage{with}{report}"),
                    "coverage",
                )
            }
            "report" if rest.is_empty() => {
                let place = out_path.or(out_dir);
                match place {
                    Some(p) => op(
                        Category::Write,
                        &format!("write the code coverage report to {}", cx.show(p)),
                        "coverage report",
                    ),
                    None if a.has(&["--html", "--open"]) => {
                        let open = if a.has(&["--open"]) {
                            " and open it"
                        } else {
                            ""
                        };
                        op(
                            Category::Write,
                            &format!("write the code coverage report as HTML{open}"),
                            "coverage report",
                        )
                    }
                    None => {
                        outputs.push(Target::Stdout);
                        op(
                            Category::Print,
                            "print the code coverage report",
                            "coverage report",
                        )
                    }
                }
            }
            "clean" if rest.is_empty() => op(
                Category::Delete,
                "delete the code coverage data",
                "clean coverage",
            ),
            "show-env" if rest.is_empty() => {
                printed("print the environment variables for measuring code coverage".into())
            }
            _ => return None,
        }
        .inputs(
            // The manifest, archives of an earlier build, more binaries for the report.
            a.values(&[
                "--manifest-path",
                "--archive-file",
                "--nextest-archive-file",
                "--object",
            ])
            .iter()
            .map(|m| cx.target(m))
            .collect(),
        )
        .outputs(outputs),
    )
}
