//! Tools around the Rust toolchain: wasm-bindgen (0.2.129), wasm-opt (Binaryen 116),
//! mdbook (0.5.4) and tspin (tailspin 5.5.0), each read with the option set of its
//! `--help`.

use super::*;
use crate::ops::may_split;
use crate::ops::modern::clap;
use crate::ops::system::{help_op, version_op};

/// The help or the version, when the first of them asks for it (clap).
fn special(a: &crate::ops::modern::Parsed, name: &str) -> Option<Operation> {
    a.flags.iter().find_map(|(f, _)| match *f {
        "--help" => Some(help_op(name)),
        "--version" => Some(version_op(name)),
        _ => None,
    })
}

/// wasm-bindgen 0.2.129 (`--help`, and the hidden `--nodejs`, `--web`, `--no-modules`,
/// `--typescript`, `--weak-refs`, `--reference-types`).
const WASM_BINDGEN: &str = "--target= --out-dir= --browser --no-typescript --omit-imports \
    --out-name= --debug --no-demangle --no-modules-global= --remove-name-section \
    --remove-producers-section --keep-lld-exports --keep-debug --split-debug-info \
    --debug-info-url= --encode-into= --omit-default-module-path --split-linked-modules \
    --ts-typed-array-buffers --experimental-reset-state-function \
    --force-enable-abort-handler -h|--help -V|--version --nodejs --web --no-modules \
    --typescript --weak-refs --reference-types";

pub(super) fn wasm_bindgen(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, WASM_BINDGEN)?;
    if let Some(o) = special(&a, "wasm-bindgen") {
        return Some(o);
    }
    let [input] = a.operands.as_slice() else {
        return None;
    };
    if may_split(input) {
        return None;
    }
    let out = a.value("--out-dir")?;
    Some(
        op(
            Category::Write,
            &format!(
                "generate the JavaScript bindings of {} into {}",
                cx.show(input),
                cx.show(out)
            ),
            "bindgen",
        )
        .inputs(vec![cx.target(input)])
        .outputs(vec![cx.target(out)]),
    )
}

/// wasm-opt (Binaryen 116, `--help`): each option is a word of its own (`-O3`, `-mvp`,
/// no clusters); the passes are left out (an option not here leaves it unknown).
const WASM_OPT_SWITCHES: &[&str] = &[
    "-O",
    "-O0",
    "-O1",
    "-O2",
    "-O3",
    "-O4",
    "-Os",
    "-Oz",
    "-S",
    "--emit-text",
    "-c",
    "--converge",
    "-g",
    "--debuginfo",
    "-q",
    "--quiet",
    "--all-features",
    "-all",
    "--mvp-features",
    "-mvp",
    "--detect-features",
    "--strip",
    "--strip-debug",
    "--strip-dwarf",
    "--strip-eh",
    "--strip-producers",
    "--strip-target-features",
];

/// The features wasm-opt turns on and off (`--enable-NAME`, `--disable-NAME`).
const WASM_FEATURES: &[&str] = &[
    "sign-ext",
    "threads",
    "mutable-globals",
    "nontrapping-float-to-int",
    "simd",
    "bulk-memory",
    "exception-handling",
    "tail-call",
    "reference-types",
    "multivalue",
    "gc",
    "memory64",
    "relaxed-simd",
    "extended-const",
    "strings",
    "multimemory",
    "typed-function-references",
];

pub(super) fn wasm_opt(cx: &Cx) -> Option<Operation> {
    match cx.args {
        [w] if w.text == "--version" => return Some(version_op("wasm-opt")),
        [w] if matches!(w.text.as_str(), "--help" | "-h") => return Some(help_op("wasm-opt")),
        _ => {}
    }
    let mut operands = Vec::new();
    let mut maps_in = Vec::new();
    let mut maps_out = Vec::new();
    let mut output = None;
    let mut i = 0;
    while let Some(w) = cx.args.get(i) {
        i += 1;
        let t = w.text.as_str();
        if w.dynamic && t.starts_with('-') || may_split(w) {
            return None;
        }
        if !t.starts_with('-') {
            operands.push(w);
            continue;
        }
        let feature = t
            .strip_prefix("--enable-")
            .or_else(|| t.strip_prefix("--disable-"));
        if WASM_OPT_SWITCHES.contains(&t) || feature.is_some_and(|f| WASM_FEATURES.contains(&f)) {
            continue;
        }
        let value = cx.args.get(i)?;
        i += 1;
        match t {
            "-o" | "--output" => output = Some(value),
            "-osm" | "--output-source-map" => maps_out.push(value),
            "-ism" | "--input-source-map" => maps_in.push(value),
            "-osu" | "--output-source-map-url" => {}
            _ => return None,
        }
    }
    let ([input], Some(out)) = (operands.as_slice(), output) else {
        return None;
    };
    let mut inputs = vec![cx.target(input)];
    inputs.extend(maps_in.iter().map(|m| cx.target(m)));
    let mut outputs = vec![cx.target(out)];
    outputs.extend(maps_out.iter().map(|m| cx.target(m)));
    Some(
        op(
            Category::Write,
            &format!("optimize {} into {}", cx.show(input), cx.show(out)),
            "optimize",
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

/// mdbook 0.5.4, `mdbook SUB --help`.
fn mdbook_table(sub: &str) -> Option<&'static str> {
    Some(match sub {
        "build" | "watch" => "-d|--dest-dir= -o|--open --watcher= -h|--help -V|--version",
        "serve" => {
            "-d|--dest-dir= -n|--hostname= -p|--port= -o|--open --watcher= -h|--help \
            -V|--version"
        }
        "test" => "-c|--chapter= -L|--library-path= -d|--dest-dir= -h|--help -V|--version",
        "init" => "--theme --force --title= --ignore= -h|--help -V|--version",
        "clean" => "-d|--dest-dir= -h|--help -V|--version",
        "completions" => "-h|--help -V|--version",
        _ => return None,
    })
}

pub(super) fn mdbook(cx: &Cx) -> Option<Operation> {
    let first = cx.args.first()?;
    match first.text.as_str() {
        "-h" | "--help" => return Some(help_op("mdbook")),
        "-V" | "--version" => return Some(version_op("mdbook")),
        _ => {}
    }
    let sub = first.text.as_str();
    let a = clap(cx.args.get(1..)?, mdbook_table(sub)?)?;
    if let Some(o) = special(&a, &format!("mdbook {sub}")) {
        return Some(o);
    }
    if a.operands.iter().any(|w| may_split(w)) || a.operands.len() > 1 {
        return None;
    }
    if sub == "completions" {
        let shell = a.operands.first()?;
        return Some(
            op(
                Category::Print,
                &format!("print the mdbook completion script for {}", q(&shell.text)),
                "print",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    let book = a.operands.first().copied();
    let place = book.map_or_else(|| cx.here(), |b| cx.show(b));
    // `--dest-dir` is relative to the book's folder.
    let dest = a.value("--dest-dir").map(|d| {
        let mut w = d.clone();
        if let Some(b) = book
            && !d.text.starts_with('/')
        {
            w.text = format!("{}/{}", b.text.trim_end_matches('/'), d.text);
            w.dynamic |= b.dynamic;
        }
        (d, w)
    });
    let into = dest
        .as_ref()
        .map(|(d, _)| format!(" into {}", cx.show(d)))
        .unwrap_or_default();
    let open = if a.has(&["--open"]) {
        " and open it"
    } else {
        ""
    };
    let mut inputs: Vec<Target> = book.iter().map(|b| cx.target(b)).collect();
    // `mdbook test -L DIR`: crates are read from there.
    inputs.extend(a.values("--library-path").iter().map(|l| cx.target(l)));
    let outputs: Vec<Target> = dest.iter().map(|(_, w)| cx.target(w)).collect();
    let o = match sub {
        "build" => op(
            Category::Write,
            &format!("build the book in {place}{into}{open}"),
            "build book",
        ),
        "watch" => op(
            Category::Write,
            &format!("build the book in {place}{into} each time a file changes{open}"),
            "watch book",
        ),
        "serve" => {
            let port = a
                .value("--port")
                .map(|p| format!(" on port {}", p.text))
                .unwrap_or_default();
            op(
                Category::Other,
                &format!("serve the book in {place}{port}{open}"),
                "serve book",
            )
        }
        "test" => op(
            Category::RunCode,
            &format!("run the code examples of the book in {place}"),
            "test book",
        ),
        "init" => {
            return Some(
                op(
                    Category::Write,
                    &format!("create a book in {place}"),
                    "init book",
                )
                .outputs(book.iter().map(|b| cx.target(b)).collect()),
            );
        }
        _ => op(Category::Delete, "delete the built book", "clean book"),
    };
    Some(o.inputs(inputs).outputs(outputs))
}

/// tspin 5.5.0 (`tspin --help`). Left out: `-e` / `--exec` and `--pager` (run a
/// command).
const TSPIN: &str = "-f|--follow -p|--print --config-path= --highlight= --enable= \
    --disable= --disable-builtin-keywords -h|--help -V|--version";

pub(super) fn tspin(cx: &Cx) -> Option<Operation> {
    let a = clap(cx.args, TSPIN)?;
    if let Some(o) = special(&a, "tspin") {
        return Some(o);
    }
    if a.operands.len() > 1 || a.operands.iter().any(|w| may_split(w)) {
        return None;
    }
    let source = cx
        .files_phrase(&a.operands)
        .unwrap_or_else(|| "the input".to_string());
    let verb = if a.has(&["--follow"]) {
        "follow"
    } else {
        "show"
    };
    let mut inputs = cx.inputs(&a.operands);
    inputs.extend(a.value("--config-path").map(|c| cx.target(c)));
    let mut o = op(
        Category::Read,
        &format!("{verb} {source} with log highlighting"),
        "highlight",
    )
    .inputs(inputs);
    if a.has(&["--print"]) {
        o = o.outputs(vec![Target::Stdout]);
    }
    Some(o)
}
