//! The toolchain: rustup (1.29.3, clap; `rustup run` is a runner in `crate::runner`) and
//! rustc (1.100.1, getopts: exact names, a value is the next word whatever it is).

use super::*;
use crate::ops::modern::clap;
use crate::ops::system::{help_op, version_op};
use crate::ops::{EXACT, may_split};

/// rustup's own options, before the subcommand (`rustup --help`).
const RUSTUP_GLOBAL: &str = "-v|--verbose -q|--quiet -h|--help -V|--version";

/// `rustup … install|update` (`rustup toolchain install --help`).
const RUSTUP_INSTALL: &str = "--profile= -c|--component= -t|--target= --no-self-update \
    --no-update --force --allow-downgrade --force-non-host --override --default -h|--help";

/// The option table of a subcommand (`rustup SUB [SUB] --help`).
fn table(name: &str) -> Option<&'static str> {
    Some(match name {
        "install" | "toolchain install" => RUSTUP_INSTALL,
        "update" => "--no-self-update --force --force-non-host -h|--help",
        "check" => "--no-self-update -h|--help",
        "default" => "--force-non-host -h|--help",
        "show" | "show active-toolchain" => "-v|--verbose -h|--help",
        "toolchain list" => "-v|--verbose -q|--quiet -h|--help",
        "target add" | "target remove" | "which" => "--toolchain= -h|--help",
        "component add" | "component remove" => "--toolchain= --target= -h|--help",
        "target list" | "component list" => "--toolchain= --installed -q|--quiet -h|--help",
        "override set" => "--path= -h|--help",
        "override unset" => "--path= --nonexistent -h|--help",
        "self uninstall" => "-y|--yes --no-modify-path -h|--help",
        "doc" => {
            "--path --serve --toolchain= --alloc --book --cargo --clippy --core \
            --edition-guide --embedded-book --error-codes --nomicon --proc_macro --reference \
            --releases --rust-by-example --rustc --rustc-docs --rustdoc --std --style-guide \
            --test --unstable-book -h|--help"
        }
        "uninstall"
        | "toolchain uninstall"
        | "toolchain link"
        | "override list"
        | "self update"
        | "self upgrade-data"
        | "show home"
        | "show profile"
        | "set profile"
        | "set default-host"
        | "set auto-self-update"
        | "set auto-install"
        | "completions"
        | "man"
        | "help" => "-h|--help",
        _ => return None,
    })
}

/// What an install of one toolchain sets besides: " and make it the default", " and use
/// it in the current folder" (`--default`, `--override`); `None` for these with several
/// toolchains (which one is not checked).
fn settings(a: &crate::ops::modern::Parsed, count: usize) -> Option<String> {
    let mut parts = Vec::new();
    if a.has(&["--default"]) {
        parts.push("make it the default");
    }
    if a.has(&["--override"]) {
        parts.push("use it in the current folder");
    }
    match (parts.is_empty(), count) {
        (true, _) => Some(String::new()),
        (false, 1) => Some(format!(" and {}", parts.join(" and "))),
        _ => None,
    }
}

/// The subcommands with subcommands of their own.
const NESTED: &[&str] = &[
    "toolchain",
    "target",
    "component",
    "override",
    "self",
    "set",
];

pub(super) fn rustup(cx: &Cx) -> Option<Operation> {
    let args = match cx.args.first() {
        Some(w) if w.text.starts_with('+') => cx.args.get(1..)?,
        _ => cx.args,
    };
    let i = crate::ops::modern::first_operand(args, RUSTUP_GLOBAL)?;
    let global = clap(args.get(..i)?, RUSTUP_GLOBAL)?;
    for (f, _) in &global.flags {
        match *f {
            "--help" => return Some(help_op("rustup")),
            "--version" => return Some(version_op("rustup")),
            _ => {}
        }
    }
    let sub = args.get(i)?;
    if sub.dynamic || may_split(sub) {
        return None;
    }
    let mut name = sub.text.clone();
    let mut words = args.get(i + 1..).unwrap_or_default();
    // `rustup show` takes a subcommand, or none.
    let nested = NESTED.contains(&name.as_str())
        || (name == "show" && words.first().is_some_and(|w| !w.text.starts_with('-')));
    if nested {
        let inner = words.first()?;
        if matches!(inner.text.as_str(), "-h" | "--help") {
            return Some(help_op(&format!("rustup {name}")));
        }
        name = format!("{name} {}", inner.text);
        words = words.get(1..).unwrap_or_default();
    }
    let a = clap(words, table(&name)?)?;
    if a.has(&["--help"]) {
        return Some(help_op(&format!("rustup {name}")));
    }
    let ops = &a.operands;
    if ops.iter().any(|w| may_split(w)) {
        return None;
    }
    let printed = |phrase: &str| op(Category::Print, phrase, "print").outputs(vec![Target::Stdout]);
    let names = |kind: &str| -> String {
        match ops.as_slice() {
            [one] => format!("the {kind} {}", q(&one.text)),
            many => format!("the {kind}s {}", list(quoted(many))),
        }
    };
    let for_toolchain = a
        .value("--toolchain")
        .map(|t| format!(" for the toolchain {}", q(&t.text)))
        .unwrap_or_default();
    Some(match (name.as_str(), ops.as_slice()) {
        ("update", []) => {
            if a.has(&["--no-self-update"]) {
                op(Category::Fetch, "update the Rust toolchains", "update")
            } else {
                op(
                    Category::Fetch,
                    "update the Rust toolchains and rustup",
                    "update",
                )
            }
        }
        ("update" | "install" | "toolchain install", [_, ..]) => {
            let verb = if name == "update" {
                "update"
            } else {
                "install"
            };
            op(
                Category::Fetch,
                &format!("{verb} {}{}", names("toolchain"), settings(&a, ops.len())?),
                verb,
            )
        }
        ("install" | "toolchain install", []) => op(
            Category::Fetch,
            &format!("install the active toolchain{}", settings(&a, 1)?),
            "install",
        ),
        ("uninstall" | "toolchain uninstall", [_, ..]) => op(
            Category::Delete,
            &format!("uninstall {}", names("toolchain")),
            "uninstall",
        ),
        ("toolchain list", []) => printed("list the installed toolchains"),
        ("toolchain link", [tc, path]) => op(
            Category::Edit,
            &format!("link the toolchain {} to {}", q(&tc.text), cx.show(path)),
            "link toolchain",
        )
        .inputs(vec![cx.target(path)]),
        ("check", []) => op(
            Category::Fetch,
            "check for updates of the Rust toolchains and rustup",
            "check updates",
        )
        .outputs(vec![Target::Stdout]),
        ("default", []) => printed("print the default toolchain"),
        ("default", [tc]) => op(
            Category::Edit,
            &format!("make {} the default toolchain", q(&tc.text)),
            "set default",
        ),
        ("show", []) => printed("show the installed toolchains"),
        ("show active-toolchain", []) => printed("show the active toolchain"),
        ("show home", []) => printed("print the rustup folder"),
        ("show profile", []) => printed("print the rustup profile"),
        ("target add", [_, ..]) => op(
            Category::Fetch,
            &format!("install {}{for_toolchain}", names("target")),
            "add target",
        ),
        ("target remove", [_, ..]) => op(
            Category::Delete,
            &format!("remove {}{for_toolchain}", names("target")),
            "remove target",
        ),
        ("component add", [_, ..]) => op(
            Category::Fetch,
            &format!("install {}{for_toolchain}", names("component")),
            "add component",
        ),
        ("component remove", [_, ..]) => op(
            Category::Delete,
            &format!("remove {}{for_toolchain}", names("component")),
            "remove component",
        ),
        ("target list" | "component list", []) => {
            let kind = if name.starts_with("target") {
                "targets"
            } else {
                "components"
            };
            let installed = if a.has(&["--installed"]) {
                "installed "
            } else {
                ""
            };
            printed(&format!("list the {installed}{kind}{for_toolchain}"))
        }
        ("override set", [tc]) => {
            let place = a.value("--path").map_or_else(|| cx.here(), |p| cx.show(p));
            op(
                Category::Edit,
                &format!("use the toolchain {} in {place}", q(&tc.text)),
                "set override",
            )
        }
        ("override unset", []) => {
            let place = a.value("--path").map_or_else(|| cx.here(), |p| cx.show(p));
            let what = if a.has(&["--nonexistent"]) {
                "the toolchain overrides of folders that no longer exist".to_string()
            } else {
                format!("the toolchain override of {place}")
            };
            op(Category::Edit, &format!("remove {what}"), "unset override")
        }
        ("override list", []) => printed("list the toolchain overrides"),
        ("which", [command]) => printed(&format!("print the path of {}", q(&command.text))),
        ("doc", [] | [_]) => {
            if a.has(&["--path"]) {
                printed("print the path of the Rust documentation")
            } else if a.has(&["--serve"]) {
                op(
                    Category::Other,
                    "serve the Rust documentation",
                    "serve docs",
                )
            } else {
                op(Category::Other, "open the Rust documentation", "open docs")
            }
        }
        ("man", [command]) => printed(&format!("show the man page of {}", q(&command.text))),
        ("self update", []) => op(Category::Fetch, "update rustup", "self update"),
        ("self uninstall", []) => op(
            Category::Delete,
            "uninstall rustup and every toolchain",
            "self uninstall",
        ),
        ("self upgrade-data", []) => {
            op(Category::Edit, "upgrade the data of rustup", "upgrade data")
        }
        (setting, [value]) if setting.starts_with("set ") => op(
            Category::Edit,
            &format!(
                "set the rustup setting {} to {}",
                q(&setting[4..]),
                q(&value.text)
            ),
            "set setting",
        ),
        ("completions", [shell] | [shell, _]) => printed(&format!(
            "print the rustup completion script for {}",
            q(&shell.text)
        )),
        ("help", []) => help_op("rustup"),
        ("help", [sub]) => help_op(&format!("rustup {}", sub.text)),
        _ => return None,
    })
}

/// rustc 1.100.1 (`rustc --help -v`). Left out: `-Z` (unstable options).
const RUSTC: &str = "-h|--help --cfg= --check-cfg= -L= -l= --crate-type= --crate-name= \
    --edition= --emit= --print= -g -O -o= --out-dir= --explain= --test --target= \
    -A|--allow= -W|--warn= --force-warn= -D|--deny= -F|--forbid= --cap-lints= \
    -C|--codegen= -V|--version -v|--verbose --extern= --sysroot= --error-format= --json= \
    --color= --diagnostic-width= --remap-path-prefix= --remap-path-scope=";

pub(super) fn rustc(cx: &Cx) -> Option<Operation> {
    let a = cx.strict_words(cx.args, RUSTC, EXACT)?;
    for (f, v) in &a.flags {
        match (f.as_str(), v.as_ref().map(|v| v.text.as_str())) {
            // `-C help`, `-W help`: the options of `-C`, the lints.
            ("--help", _) | ("--codegen" | "--warn", Some("help")) => {
                return Some(help_op("rustc"));
            }
            ("--version", _) => return Some(version_op("rustc")),
            _ => {}
        }
    }
    if !codegen_known(&a) {
        return None;
    }
    let printed =
        |phrase: String| op(Category::Print, &phrase, "print").outputs(vec![Target::Stdout]);
    if let Some(code) = a.value(&["--explain"]) {
        return Some(printed(format!(
            "explain the compiler error {}",
            q(&code.text)
        )));
    }
    let ops = &a.operands;
    // `@FILE` reads more arguments from the file.
    if ops
        .iter()
        .any(|w| may_split(w) || w.text == "-" || w.text.starts_with('@'))
    {
        return None;
    }
    // `--print INFO` without a file prints to stdout; with `INFO=FILE` it writes there.
    let prints = a.values(&["--print"]);
    if prints.iter().any(|p| p.dynamic || p.text.contains('=')) {
        return None;
    }
    if let ([], [info]) = (ops.as_slice(), prints.as_slice()) {
        return Some(printed(format!("print the compiler's {}", q(&info.text))));
    }
    let [input] = ops.as_slice() else {
        return None;
    };
    if !prints.is_empty() || a.has(&["--emit"]) {
        return None;
    }
    let source = cx.show(input);
    // Where the binary goes: `-o`, else the crate name (the file's stem) in `--out-dir`
    // or here. A library gets a name of its kind: not followed.
    let output: Option<Word> = match a.value(&["-o"]) {
        Some(o) => Some(o.clone()),
        None => {
            let types = a.values(&["--crate-type"]);
            let bin = types.iter().all(|t| t.text == "bin");
            let stem = a
                .value(&["--crate-name"])
                .map(|n| n.text.clone())
                .or_else(|| {
                    let file = input.text.rsplit('/').next()?;
                    file.strip_suffix(".rs").map(str::to_string)
                });
            match (bin && !input.dynamic, stem) {
                (true, Some(stem)) if !stem.is_empty() => {
                    let text = match a.value(&["--out-dir"]) {
                        Some(d) => format!("{}/{stem}", d.text.trim_end_matches('/')),
                        None => stem,
                    };
                    let dynamic = a.value(&["--out-dir"]).is_some_and(|d| d.dynamic);
                    Some(Word {
                        text,
                        dynamic,
                        glob: false,
                        braces: false,
                        quoted: false,
                        span: input.span,
                    })
                }
                // A library is named by its kind: the folder it goes to.
                _ => a.value(&["--out-dir"]).cloned(),
            }
        }
    };
    let into = output
        .as_ref()
        .map(|o| format!(" into {}", o.text))
        .unwrap_or_default();
    let what = if a.has(&["--test"]) {
        format!("compile the tests of {source}")
    } else {
        format!("compile {source}")
    };
    Some(
        op(Category::Other, &format!("{what}{into}"), "compile")
            .inputs(vec![cx.target(input)])
            .outputs(output.iter().map(|o| cx.target(o)).collect()),
    )
}

/// rustc's `-C` options whose effect is known: optimization, debug info, the target,
/// checks and names. Left out: those that run a program (`linker`, `ar`), write files
/// (`incremental`, `save-temps`, `profile-generate`, `remark`), read them
/// (`profile-use`) or pass words on (`link-arg`, `link-args`, `llvm-args`, `passes`).
const CODEGEN_KNOWN: &[&str] = &[
    "opt-level",
    "debuginfo",
    "target-cpu",
    "target-feature",
    "codegen-units",
    "lto",
    "panic",
    "strip",
    "debug-assertions",
    "overflow-checks",
    "embed-bitcode",
    "relocation-model",
    "code-model",
    "force-frame-pointers",
    "force-unwind-tables",
    "prefer-dynamic",
    "metadata",
    "extra-filename",
    "symbol-mangling-version",
    "split-debuginfo",
    "link-dead-code",
    "no-redzone",
    "soft-float",
    "rpath",
    "inline-threshold",
    "control-flow-guard",
    "dwarf-version",
    "jump-tables",
    "relro-level",
    "instrument-coverage",
];

/// Whether every `-C` of `a` is one of [`CODEGEN_KNOWN`] (or `-C help`).
pub(super) fn codegen_known(a: &crate::ops::Args) -> bool {
    a.values(&["--codegen"]).iter().all(|v| {
        let name = v.text.split_once('=').map_or(v.text.as_str(), |(n, _)| n);
        !v.dynamic && (v.text == "help" || CODEGEN_KNOWN.contains(&name))
    })
}

/// The compiler flags after `cargo rustc --` / `cargo clippy --`: rustc's options whose
/// effect is known, nothing that writes elsewhere (`-o`, `--out-dir`, `--emit`,
/// `--print`), no operands, no `@FILE`, no word known only at runtime.
pub(super) fn rustc_flags_known(words: &[Word]) -> bool {
    if words.iter().any(|w| w.dynamic || w.text.starts_with('@')) {
        return false;
    }
    let Some(a) = crate::ops::strict(words, RUSTC, EXACT) else {
        return false;
    };
    a.operands.is_empty()
        && !a.has(&[
            "-o",
            "--out-dir",
            "--emit",
            "--print",
            "--help",
            "--version",
            "--explain",
        ])
        && codegen_known(&a)
}

/// rustdoc's options after `cargo rustdoc --` whose effect is known (rustdoc 1.100.1
/// `--help`; the `--html-*` / `--markdown-*` files are read). Left out: `-o` /
/// `--out-dir` / `--output` (another folder), `--test` and `--test-args` (run the doc
/// tests), `-Z` and the codegen options.
const RUSTDOC_FLAGS: &str = "--document-private-items --document-hidden-items --cfg= \
    --check-cfg= -A|--allow= -W|--warn= -D|--deny= -F|--forbid= --cap-lints= \
    --crate-version= --default-theme= --enable-index-page --generate-link-to-definition \
    --extern-html-root-url= --extern-html-root-takes-precedence --show-type-layout \
    --html-in-header= --html-before-content= --html-after-content= --markdown-css= \
    --edition= --target= -v|--verbose";

/// The rustdoc flags after `cargo rustdoc --`, when every one is known; the files they
/// read.
pub(super) fn rustdoc_flags(words: &[Word]) -> Option<Vec<Word>> {
    if words.iter().any(|w| w.dynamic || w.text.starts_with('@')) {
        return None;
    }
    let a = crate::ops::strict(words, RUSTDOC_FLAGS, EXACT)?;
    if !a.operands.is_empty() {
        return None;
    }
    let files = [
        "--html-in-header",
        "--html-before-content",
        "--html-after-content",
        "--markdown-css",
    ];
    Some(a.values(&files).into_iter().cloned().collect())
}
