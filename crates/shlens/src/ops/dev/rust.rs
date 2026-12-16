//! Rust tools: cargo.

use super::*;

pub(super) fn cargo(cx: &Cx) -> Option<Operation> {
    let i = subcommand(cx.args, CARGO_GLOBAL_VALUE)?;
    let sub = cx.args.get(i)?.text.as_str();
    let (own, program) = after_dashdash(cx.args.get(i + 1..).unwrap_or_default());
    let a = Args::parse_optional(own, CARGO_VALUE, CARGO_OPTIONAL);
    let crates = a.values(&["-p", "--package"]);
    let workspace = a.has(&["--workspace", "--all"]);
    let release = if a.has(&["--release", "-r"]) {
        " in release mode"
    } else {
        ""
    };
    // "the crate `core`", "the workspace", "the project"
    let what = || match crates.as_slice() {
        [] if workspace => "the workspace".to_string(),
        [] => "the project".to_string(),
        [one] => format!("the crate {}", q(&one.text)),
        many => format!("the crates {}", list(quoted(many))),
    };
    // " of `core`", " of the workspace", ""
    let of = || match crates.as_slice() {
        [] if workspace => " of the workspace".to_string(),
        [] => String::new(),
        many => format!(" of {}", list(quoted(many))),
    };
    Some(match sub {
        "build" | "b" => op(
            Category::Other,
            &format!("build {}{release}", what()),
            "build",
        ),
        "check" | "c" => op(
            Category::Other,
            &format!("check {} for errors", what()),
            "check",
        ),
        "clippy" => {
            if a.has(&["--fix"]) {
                op(
                    Category::Edit,
                    &format!("lint and fix {} with clippy", what()),
                    "lint and fix",
                )
            } else {
                op(
                    Category::Other,
                    &format!("lint {} with clippy", what()),
                    "lint",
                )
            }
        }
        "fmt" => {
            // `cargo fmt -- --check`: an option of rustfmt.
            if a.has(&["--check"]) || program.iter().any(|w| w.text == "--check") {
                op(
                    Category::Other,
                    &format!("check the formatting of {} with rustfmt", what()),
                    "check formatting",
                )
            } else {
                op(
                    Category::Edit,
                    &format!("format {} with rustfmt", what()),
                    "format",
                )
            }
        }
        "test" | "t" | "bench" => {
            let tests = a.values(&["--test", "--bench"]);
            let kind = if sub == "bench" {
                "the benchmarks"
            } else {
                "the tests"
            };
            let mut phrase = format!("run {kind}{}", of());
            if !tests.is_empty() {
                phrase.push_str(&format!(" in {}", list(quoted(&tests))));
            }
            if let Some(filter) = a.operands.first() {
                phrase.push_str(&format!(" matching {}", q(&filter.text)));
            }
            op(Category::RunCode, &phrase, "run tests")
        }
        "run" | "r" => {
            let target = if let Some(bin) = a.value(&["--bin"]) {
                q(&bin.text)
            } else if let Some(example) = a.value(&["--example"]) {
                format!("the example {}", q(&example.text))
            } else {
                what()
            };
            let mut args: Vec<Word> = a.operands.iter().map(|w| (*w).clone()).collect();
            args.extend(program.iter().cloned());
            op(
                Category::RunCode,
                &format!("build and run {target}{release}{}", with_args(&args)),
                "run",
            )
        }
        "doc" | "d" => op(
            Category::Other,
            &format!("build the docs of {}", what()),
            "build docs",
        ),
        "add" | "remove" | "rm" => {
            if a.operands.is_empty() {
                return None;
            }
            let kind = if a.has(&["--dev", "-D"]) {
                "dev dependencies"
            } else if a.has(&["--build", "-B"]) {
                "build dependencies"
            } else {
                "dependencies"
            };
            let names = list(quoted(&a.operands));
            let (phrase, short) = if sub == "add" {
                (
                    format!("add {names} to the {kind}{}", of()),
                    "add dependency",
                )
            } else {
                (
                    format!("remove {names} from the {kind}{}", of()),
                    "remove dependency",
                )
            };
            op(Category::Edit, &phrase, short)
        }
        "update" => {
            let phrase = if crates.is_empty() {
                "update the dependencies in Cargo.lock".to_string()
            } else {
                format!("update {} in Cargo.lock", list(quoted(&crates)))
            };
            op(Category::Edit, &phrase, "update dependencies")
        }
        "install" => {
            let what = if !a.operands.is_empty() {
                list(quoted(&a.operands))
            } else {
                format!("the crate in {}", cx.show(a.value(&["--path"])?))
            };
            op(Category::Fetch, &format!("install {what}"), "install")
        }
        "clean" => op(Category::Delete, "delete the build output", "clean"),
        "tree" => op(
            Category::Print,
            "show the dependency tree",
            "dependency tree",
        )
        .outputs(vec![Target::Stdout]),
        "publish" => publish(&a, &["--dry-run", "-n"], &what()),
        "fetch" | "generate-lockfile" | "metadata" | "search" | "info" | "init" | "new" | "fix"
        | "package" => return cargo_more(cx, sub, own),
        _ => return None,
    })
}

/// Options every cargo subcommand takes (`cargo SUB --help`).
pub(super) const CARGO_COMMON_VALUE: &[&str] =
    &["--color", "--config", "-Z", "-m", "--manifest-path"];

pub(super) const CARGO_COMMON_SWITCHES: &[&str] = &[
    "-v",
    "--verbose",
    "-q",
    "--quiet",
    "--locked",
    "--offline",
    "--frozen",
];

/// Options when all of them are known: the common ones and `values` / `switches` /
/// `optional` (a value only when attached or followed by no option).
pub(super) fn strict<'a>(
    words: &'a [Word],
    values: &[&str],
    switches: &[&str],
    optional: &[&str],
) -> Option<Args<'a>> {
    let all: Vec<&str> = CARGO_COMMON_VALUE.iter().chain(values).copied().collect();
    let a = Args::parse_optional(words, &all, optional);
    a.flags
        .iter()
        .all(|(f, v)| {
            let f = f.as_str();
            all.contains(&f) && v.is_some()
                || optional.contains(&f)
                || (CARGO_COMMON_SWITCHES.contains(&f) || switches.contains(&f)) && v.is_none()
        })
        .then_some(a)
}

/// The cargo subcommands described with their own option tables.
pub(super) fn cargo_more(cx: &Cx, sub: &str, own: &[Word]) -> Option<Operation> {
    const BUILD_VALUE: &[&str] = &[
        "--exclude",
        "-F",
        "--features",
        "-j",
        "--jobs",
        "--target-dir",
        "--message-format",
    ];
    const PACKAGES: &[&str] = &["-p", "--package", "--target"];
    let none: &[&str] = &[];
    let (values, switches, optional): (Vec<&str>, Vec<&str>, &[&str]) = match sub {
        "fetch" => (vec![], vec![], &["--target"]),
        "generate-lockfile" => (vec!["--publish-time"], vec!["--ignore-rust-version"], none),
        "metadata" => (
            vec!["--filter-platform", "--format-version", "-F", "--features"],
            vec!["--no-deps", "--all-features", "--no-default-features"],
            none,
        ),
        "search" => (vec!["--limit", "--index", "--registry"], vec![], none),
        "info" => (vec!["--index", "--registry"], vec![], none),
        "init" | "new" => (
            vec!["--vcs", "--edition", "--name", "--registry"],
            vec!["--bin", "--lib"],
            none,
        ),
        "fix" => (
            BUILD_VALUE.iter().copied().chain(["--profile"]).collect(),
            vec![
                "--edition",
                "--edition-idioms",
                "--broken-code",
                "--allow-no-vcs",
                "--allow-dirty",
                "--allow-staged",
                "--workspace",
                "--all",
                "--lib",
                "--bins",
                "--examples",
                "--tests",
                "--benches",
                "--all-targets",
                "--all-features",
                "--no-default-features",
                "--keep-going",
                "-r",
                "--release",
                "--timings",
                "--ignore-rust-version",
            ],
            &[
                "-p",
                "--package",
                "--bin",
                "--example",
                "--test",
                "--bench",
                "--target",
            ],
        ),
        _ => (
            BUILD_VALUE
                .iter()
                .copied()
                .chain(["--index", "--registry"])
                .collect(),
            vec![
                "-l",
                "--list",
                "--no-verify",
                "--no-metadata",
                "--allow-dirty",
                "--exclude-lockfile",
                "--workspace",
                "--all-features",
                "--no-default-features",
                "--keep-going",
            ],
            PACKAGES,
        ),
    };
    let a = strict(own, &values, &switches, optional)?;
    let ops = &a.operands;
    let crates = a.values(&["-p", "--package"]);
    let what = match crates.as_slice() {
        [] if a.has(&["--workspace", "--all"]) => "the workspace".to_string(),
        [] => "the project".to_string(),
        [one] => format!("the crate {}", q(&one.text)),
        many => format!("the crates {}", list(quoted(many))),
    };
    let no_operands = ops.is_empty();
    Some(match sub {
        "fetch" if no_operands => op(Category::Fetch, "download the dependencies", "fetch"),
        "generate-lockfile" if no_operands => {
            op(Category::Edit, "generate Cargo.lock", "generate lock file")
        }
        "metadata" if no_operands => {
            let notes = if a.has(&["--no-deps"]) {
                " (without dependencies)"
            } else {
                ""
            };
            op(
                Category::Print,
                &format!("print the package metadata as JSON{notes}"),
                "metadata",
            )
            .outputs(vec![Target::Stdout])
        }
        "search" if !no_operands => {
            let place = match a.value(&["--registry", "--index"]) {
                Some(r) => format!("the registry {}", r.text),
                None => "crates.io".to_string(),
            };
            op(
                Category::Fetch,
                &format!("search {place} for {}", q(&texts(ops).join(" "))),
                "search crates",
            )
            .outputs(vec![Target::Stdout])
        }
        "info" if ops.len() == 1 => op(
            Category::Fetch,
            &format!("show information about the crate {}", q(&ops[0].text)),
            "crate info",
        )
        .outputs(vec![Target::Stdout]),
        "init" | "new" if ops.len() <= 1 && (sub == "init" || ops.len() == 1) => {
            let kind = if a.has(&["--lib"]) { " (library)" } else { "" };
            match ops.first() {
                Some(dir) if sub == "new" => op(
                    Category::Write,
                    &format!("create the Cargo package {}{kind}", cx.show(dir)),
                    "create package",
                )
                .outputs(vec![cx.target(dir)]),
                Some(dir) => op(
                    Category::Write,
                    &format!("create a Cargo package in {}{kind}", cx.show(dir)),
                    "create package",
                )
                .outputs(vec![cx.target(dir)]),
                None => op(
                    Category::Write,
                    &format!("create a Cargo package in {}{kind}", cx.here()),
                    "create package",
                ),
            }
        }
        "fix" if no_operands => {
            let phrase = if a.has(&["--edition"]) {
                format!("migrate {what} to the next edition")
            } else if a.has(&["--edition-idioms"]) {
                format!("apply the edition idioms to {what}")
            } else {
                format!("apply the compiler's fix suggestions to {what}")
            };
            op(Category::Edit, &phrase, "fix")
        }
        "package" if no_operands => {
            if a.has(&["-l", "--list"]) {
                op(
                    Category::Find,
                    "list the files that would be packaged",
                    "list package files",
                )
                .outputs(vec![Target::Stdout])
            } else {
                op(
                    Category::Archive,
                    &format!("package {what} into a .crate file"),
                    "package",
                )
            }
        }
        _ => return None,
    })
}

/// Global options of cargo before the subcommand.
pub(super) const CARGO_GLOBAL_VALUE: &[&str] = &["-C", "--config", "-Z", "--color", "--explain"];

pub(super) const CARGO_VALUE: &[&str] = &[
    "-F",
    "--features",
    "--exclude",
    "--target-dir",
    "--artifact-dir",
    "--manifest-path",
    "--lockfile-path",
    "-j",
    "--jobs",
    "--profile",
    "--message-format",
    "--color",
    "--config",
    "-Z",
    "--registry",
    "--token",
    "--index",
    "--git",
    "--branch",
    "--tag",
    "--rev",
    "--path",
    "--rename",
    "--version",
    "--vers",
    "--root",
    "--precise",
    "--base",
];

/// `cargo build|test|run --help`: `[<value>]` (`cargo run --bin` lists the binaries).
pub(super) const CARGO_OPTIONAL: &[&str] = &[
    "-p",
    "--package",
    "--bin",
    "--example",
    "--test",
    "--bench",
    "--target",
];
