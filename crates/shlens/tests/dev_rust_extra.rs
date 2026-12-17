//! Strict handlers for additional Rust toolchain and Cargo plugin tools:
//! rustdoc, cargo semver-checks, cargo bloat, cargo release, cargo msrv,
//! cargo mutants, cargo flamegraph / flamegraph, wasm-pack, and cross.

use shlens::Category;

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn files(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/w")).files()
}

#[track_caller]
fn unknown(cmd: &str) {
    assert_eq!(category(cmd), None, "{cmd}: {}", phrase(cmd));
}

#[track_caller]
fn says(cmd: &str, expected: &str, cat: Category) {
    assert_eq!(phrase(cmd), expected, "{cmd}");
    assert_eq!(category(cmd), Some(cat), "{cmd}");
}

// ------------------------------------------------------------------ rustdoc

#[test]
fn rustdoc_docs_and_doctests() {
    says(
        "rustdoc src/lib.rs",
        "build the docs of src/lib.rs into doc",
        Category::Write,
    );
    let f = files("rustdoc src/lib.rs");
    assert_eq!(f.read, ["/w/src/lib.rs"]);
    assert_eq!(f.written, ["/w/doc"]);

    says(
        "rustdoc -o out --crate-name demo --edition 2024 src/lib.rs",
        "build the docs of src/lib.rs into out",
        Category::Write,
    );
    let f = files("rustdoc -o out --crate-name demo --edition 2024 src/lib.rs");
    assert_eq!(f.read, ["/w/src/lib.rs"]);
    assert_eq!(f.written, ["/w/out"]);

    let f = files(
        "rustdoc --out-dir build --html-in-header head.html --extend-css style.css src/lib.rs",
    );
    assert_eq!(f.read, ["/w/src/lib.rs", "/w/head.html", "/w/style.css"]);
    assert_eq!(f.written, ["/w/build"]);

    says(
        "rustdoc --output legacy_out -C opt-level=2 -W missing_docs -L target/deps --extern serde=libserde.rlib --cfg 'feature=\"full\"' --check-cfg 'cfg(feature)' src/lib.rs",
        "build the docs of src/lib.rs into legacy_out",
        Category::Write,
    );
    assert_eq!(
        files("rustdoc --output legacy_out src/lib.rs").written,
        ["/w/legacy_out"]
    );

    // `--test` runs doctests (`RunCode`) and does not write `doc`.
    says(
        "rustdoc --test src/lib.rs",
        "run the doc tests of src/lib.rs",
        Category::RunCode,
    );
    let f = files("rustdoc --test src/lib.rs");
    assert_eq!(f.read, ["/w/src/lib.rs"]);
    assert!(f.written.is_empty());

    says(
        "rustdoc --test --test-args '--nocapture' --test-run-directory sub src/lib.rs",
        "run the doc tests of src/lib.rs",
        Category::RunCode,
    );

    says(
        "rustdoc --check-theme custom.css",
        "check the rustdoc theme custom.css",
        Category::Other,
    );
    assert_eq!(
        files("rustdoc --check-theme custom.css").read,
        ["/w/custom.css"]
    );
}

#[test]
fn rustdoc_help_version_and_unknown() {
    says(
        "rustdoc --help",
        "show the help of `rustdoc`",
        Category::Print,
    );
    says("rustdoc -h", "show the help of `rustdoc`", Category::Print);
    says(
        "rustdoc -C help",
        "show the help of `rustdoc`",
        Category::Print,
    );
    says(
        "rustdoc -W help",
        "show the help of `rustdoc`",
        Category::Print,
    );
    says(
        "rustdoc --version",
        "print the rustdoc version",
        Category::Print,
    );
    says("rustdoc -V", "print the rustdoc version", Category::Print);

    for cmd in [
        "rustdoc",
        "rustdoc --frob src/lib.rs",
        "rustdoc -C linker=tools/l.sh src/lib.rs",
        "rustdoc -C incremental=cache src/lib.rs",
        "rustdoc -Z unstable-options src/lib.rs",
        "rustdoc --test --test-runtool ./run src/lib.rs",
        "rustdoc --test --test-builder ./rustc src/lib.rs",
        "rustdoc --test --test-args '--logfile out.txt' src/lib.rs",
        "rustdoc --test --test-args \"$ARGS\" src/lib.rs",
        "rustdoc @flags.txt",
        "rustdoc -w json src/lib.rs",
        "rustdoc a.rs b.rs",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ cargo semver-checks

#[test]
fn cargo_semver_checks() {
    says(
        "cargo semver-checks",
        "check the project for semver violations",
        Category::Fetch,
    );
    says(
        "cargo semver-checks check-release --workspace",
        "check the workspace for semver violations",
        Category::Fetch,
    );
    says(
        "cargo semver-checks -p core --baseline-version 0.3.0 --release-type minor",
        "check the crate `core` against version `0.3.0` for semver violations",
        Category::Fetch,
    );
    says(
        "cargo semver-checks --baseline-rev main --all-features",
        "check the project against revision `main` for semver violations",
        Category::Other,
    );
    says(
        "cargo semver-checks --baseline-root ../old --manifest-path sub/Cargo.toml",
        "check the project at sub/Cargo.toml against ../old for semver violations",
        Category::Other,
    );
    assert_eq!(
        files("cargo semver-checks --baseline-root ../old --manifest-path sub/Cargo.toml").read,
        ["/w/sub/Cargo.toml", "/old"]
    );
    says(
        "cargo semver-checks diff-files -b old.json -c new.json",
        "check new.json against old.json for semver violations",
        Category::Other,
    );
    assert_eq!(
        files("cargo semver-checks diff-files -b old.json -c new.json").read,
        ["/w/new.json", "/w/old.json"]
    );
    says(
        "cargo semver-checks --list",
        "list the cargo-semver-checks lints",
        Category::Print,
    );
    says(
        "cargo semver-checks --explain function_missing",
        "explain the semver lint `function_missing`",
        Category::Print,
    );
    says(
        "cargo semver-checks --bugreport",
        "print system and cargo information for a cargo-semver-checks bug report",
        Category::Print,
    );

    // Direct binary and mbx invocations.
    says(
        "cargo-semver-checks --workspace",
        "check the workspace for semver violations",
        Category::Fetch,
    );
    says(
        "cargo-semver-checks semver-checks -p core",
        "check the crate `core` for semver violations",
        Category::Fetch,
    );
    says(
        "mbx semver-checks --baseline-rev v1.0.0",
        "check the project against revision `v1.0.0` for semver violations, via mbx",
        Category::Other,
    );

    // Help & version.
    says(
        "cargo semver-checks --help",
        "show the help of `cargo semver-checks`",
        Category::Print,
    );
    says(
        "cargo semver-checks -Z help",
        "show the help of `cargo semver-checks`",
        Category::Print,
    );
    says(
        "cargo semver-checks -V",
        "print the cargo-semver-checks version",
        Category::Print,
    );
    says(
        "cargo-semver-checks --version",
        "print the cargo-semver-checks version",
        Category::Print,
    );

    for cmd in [
        "cargo semver-checks --frob",
        "cargo semver-checks -c new.json",
        "cargo semver-checks -Z unstable-options",
        "cargo semver-checks extra",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ cargo bloat

#[test]
fn cargo_bloat() {
    says(
        "cargo bloat --release --crates",
        "analyze the binary size of the project by crate in release mode",
        Category::Other,
    );
    says(
        "cargo bloat -p cli --bin app -n 30 --filter std --target-dir out --manifest-path sub/Cargo.toml",
        "analyze the binary size of the binary `app`",
        Category::Other,
    );
    let f = files("cargo bloat -p cli --bin app --target-dir out --manifest-path sub/Cargo.toml");
    assert_eq!(f.read, ["/w/sub/Cargo.toml"]);
    assert_eq!(f.written, ["/w/out"]);

    says(
        "cargo bloat --example demo --message-format json -w",
        "analyze the binary size of the example `demo`",
        Category::Other,
    );
    says(
        "cargo bloat --lib --split-std --full-fn",
        "analyze the binary size of the library",
        Category::Other,
    );
    says(
        "cargo-bloat bloat --release",
        "analyze the binary size of the project in release mode",
        Category::Other,
    );
    says(
        "mbx bloat --release --crates",
        "analyze the binary size of the project by crate in release mode, via mbx",
        Category::Other,
    );
    says(
        "cargo bloat --help",
        "show the help of `cargo bloat`",
        Category::Print,
    );
    says(
        "cargo bloat -V",
        "print the cargo-bloat version",
        Category::Print,
    );

    for cmd in [
        "cargo bloat --frob",
        "cargo bloat -r",
        "cargo bloat --config build.rustc-wrapper=x",
        "cargo bloat --message-format xml",
        "cargo bloat extra",
        "cargo-bloat --release",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ cargo release

#[test]
fn cargo_release_dry_run_vs_execute() {
    // Dry run by default (`Category::Other`).
    says(
        "cargo release patch",
        "check what releasing the project (`patch`) would do",
        Category::Other,
    );
    says(
        "cargo release --dry-run minor",
        "check what releasing the project (`minor`) would do",
        Category::Other,
    );
    let f = files("cargo release -p core 1.2.0 --manifest-path sub/Cargo.toml --config rel.toml");
    assert_eq!(f.read, ["/w/sub/Cargo.toml", "/w/rel.toml"]);

    // Execute (`-x` / `--execute`): `Category::Send` unless both `--no-publish` and `--no-push`.
    says(
        "cargo release patch --execute",
        "release the project (`patch`)",
        Category::Send,
    );
    says(
        "cargo release -x --workspace --no-confirm",
        "release the workspace",
        Category::Send,
    );
    says(
        "cargo release patch -x --no-publish --no-push",
        "release the project (`patch`) without publishing or pushing",
        Category::Edit,
    );
    says(
        "cargo release patch -x --no-publish",
        "release the project (`patch`) without publishing",
        Category::Send,
    );
    says(
        "cargo release patch -x --no-push",
        "release the project (`patch`) without pushing",
        Category::Send,
    );
    // Later `--publish` / `--push` overrides earlier `--no-publish` / `--no-push`.
    says(
        "cargo release patch -x --no-publish --publish --no-push --push",
        "release the project (`patch`)",
        Category::Send,
    );

    // Direct & mbx forms.
    says(
        "cargo-release release patch",
        "check what releasing the project (`patch`) would do",
        Category::Other,
    );
    says(
        "mbx release patch",
        "check what releasing the project (`patch`) would do, via mbx",
        Category::Other,
    );
}

#[test]
fn cargo_release_steps_help_and_unknown() {
    says(
        "cargo release changes",
        "list the unreleased changes of the project",
        Category::Print,
    );
    says(
        "cargo release version minor",
        "check what bumping the version of the project (`minor`) would do",
        Category::Other,
    );
    says(
        "cargo release version minor -x",
        "bump the version of the project (`minor`)",
        Category::Edit,
    );
    says(
        "cargo release tag",
        "check what creating the release git tag for the project would do",
        Category::Other,
    );
    says(
        "cargo release tag -x",
        "create the release git tag for the project",
        Category::Edit,
    );
    says(
        "cargo release commit -x",
        "create a release commit for the project",
        Category::Edit,
    );
    says(
        "cargo release publish",
        "check what publishing the project would do",
        Category::Other,
    );
    says(
        "cargo release publish -x",
        "publish the project",
        Category::Send,
    );
    says(
        "cargo release push -x",
        "push the release commits and tags of the project",
        Category::Send,
    );
    // `cargo release hook` runs the hook even in dry-run mode (with DRY_RUN=true).
    says(
        "cargo release hook",
        "run the pre-release hook of the project (dry run)",
        Category::RunCode,
    );
    says(
        "cargo release hook -x",
        "run the pre-release hook of the project",
        Category::RunCode,
    );
    says(
        "cargo release config",
        "print the cargo-release configuration",
        Category::Print,
    );
    says(
        "cargo release config -o release.toml",
        "write the cargo-release configuration to release.toml",
        Category::Write,
    );
    assert_eq!(
        files("cargo release config -o release.toml").written,
        ["/w/release.toml"]
    );

    says(
        "cargo release --help",
        "show the help of `cargo release`",
        Category::Print,
    );
    says(
        "cargo release -V",
        "print the cargo-release version",
        Category::Print,
    );
    says(
        "cargo release tag --help",
        "show the help of `cargo release tag`",
        Category::Print,
    );

    for cmd in [
        "cargo release --pre-release-hook ./hook.sh -x",
        "cargo release --pre-release-replacements foo",
        "cargo release -x --dry-run patch",
        "cargo release --unpublished patch",
        "cargo release --frob",
        "cargo release -Z unknown",
        "cargo release patch extra",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ cargo msrv

#[test]
fn cargo_msrv() {
    says(
        "cargo msrv find",
        "find the MSRV of the project",
        Category::Fetch,
    );
    says(
        "cargo msrv find --bisect --min 1.70 --max 1.85",
        "find the MSRV of the project",
        Category::Fetch,
    );
    says(
        "cargo msrv find --write-msrv --manifest-path sub/Cargo.toml",
        "find the MSRV of the project at sub/Cargo.toml and write it to Cargo.toml",
        Category::Edit,
    );
    let f = files("cargo msrv find --write-msrv --manifest-path sub/Cargo.toml");
    assert_eq!(f.read, ["/w/sub/Cargo.toml"]);
    assert_eq!(f.written, ["/w/sub/Cargo.toml"]);

    says(
        "cargo msrv find --write-toolchain-file --path sub",
        "find the MSRV of the project at sub and write rust-toolchain",
        Category::Edit,
    );
    let f = files("cargo msrv find --write-toolchain-file --path sub");
    assert_eq!(f.read, ["/w/sub"]);
    assert_eq!(f.written, ["/w/sub/rust-toolchain"]);

    says(
        "cargo msrv find -- cargo test",
        "find the MSRV of the project by running `cargo test`",
        Category::RunCode,
    );
    says(
        "cargo msrv verify",
        "verify the MSRV of the project",
        Category::Fetch,
    );
    says(
        "cargo msrv verify --rust-version 1.75.0 -- cargo test",
        "verify the MSRV `1.75.0` of the project by running `cargo test`",
        Category::RunCode,
    );
    says(
        "cargo msrv list --highlight serde",
        "list the MSRVs of the dependencies",
        Category::Print,
    );
    says(
        "cargo msrv show -p core",
        "show the MSRV of `core`",
        Category::Print,
    );
    says(
        "cargo msrv set 1.80.0 --manifest-path sub/Cargo.toml",
        "set the MSRV of the project at sub/Cargo.toml to `1.80.0`",
        Category::Edit,
    );
    let f = files("cargo msrv set 1.80.0 --manifest-path sub/Cargo.toml");
    assert_eq!(f.read, ["/w/sub/Cargo.toml"]);
    assert_eq!(f.written, ["/w/sub/Cargo.toml"]);

    says(
        "cargo msrv set --workspace-msrv 1.80.0",
        "set the workspace MSRV to `1.80.0`",
        Category::Edit,
    );
    says(
        "cargo msrv completions bash",
        "print the cargo-msrv completion script for `bash`",
        Category::Print,
    );

    // Direct & mbx invocations.
    says("cargo-msrv show", "show the MSRV", Category::Print);
    says(
        "cargo-msrv msrv verify",
        "verify the MSRV of the project",
        Category::Fetch,
    );
    says("mbx msrv show", "show the MSRV, via mbx", Category::Print);

    // Help & version.
    says(
        "cargo msrv --help",
        "show the help of `cargo msrv`",
        Category::Print,
    );
    says(
        "cargo msrv -V",
        "print the cargo-msrv version",
        Category::Print,
    );
    says(
        "cargo msrv find --help",
        "show the help of `cargo msrv find`",
        Category::Print,
    );

    for cmd in [
        "cargo msrv --frob",
        "cargo msrv find --frob",
        "cargo msrv set",
        "cargo msrv find -- $CMD",
        "cargo msrv --path a --manifest-path b/Cargo.toml show",
        "cargo msrv frob",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ cargo mutants

#[test]
fn cargo_mutants() {
    says("cargo mutants", "run mutation tests", Category::RunCode);
    assert_eq!(files("cargo mutants").written, ["/w/mutants.out"]);

    says(
        "cargo mutants -o out -j 4 -p core --in-diff pr.diff --config .cargo/mutants.toml",
        "run mutation tests of `core`",
        Category::RunCode,
    );
    let f =
        files("cargo mutants -o out -j 4 -p core --in-diff pr.diff --config .cargo/mutants.toml");
    assert_eq!(f.read, ["/w/.cargo/mutants.toml", "/w/pr.diff"]);
    assert_eq!(f.written, ["/w/out"]);

    says(
        "cargo mutants --in-place -- --nocapture",
        "run mutation tests in place with `--nocapture`",
        Category::RunCode,
    );
    let f = files("cargo mutants -d sub");
    assert_eq!(f.read, ["/w/sub"]);
    assert_eq!(f.written, ["/w/sub/mutants.out"]);

    says(
        "cargo mutants --check",
        "check the generated mutants without running tests",
        Category::Other,
    );
    assert_eq!(files("cargo mutants --check").written, ["/w/mutants.out"]);

    // `--list` and `--list-files` -> `Category::Find` and no `mutants.out`.
    says(
        "cargo mutants --list --json",
        "list the possible mutants",
        Category::Find,
    );
    assert!(files("cargo mutants --list --json").written.is_empty());

    says(
        "cargo mutants --list-files -p core",
        "list the source files to mutate of `core`",
        Category::Find,
    );
    assert!(
        files("cargo mutants --list-files -p core")
            .written
            .is_empty()
    );

    says(
        "cargo mutants --Zmutate-file src/lib.rs",
        "list the possible mutants in src/lib.rs",
        Category::Find,
    );
    assert_eq!(
        files("cargo mutants --Zmutate-file src/lib.rs").read,
        ["/w/src/lib.rs"]
    );

    // `-V` is `--unviable` (NOT `--version`!).
    says("cargo mutants -V", "run mutation tests", Category::RunCode);
    says(
        "cargo mutants --cap-lints false --copy-target true --test-tool nextest",
        "run mutation tests",
        Category::RunCode,
    );
    says(
        "cargo mutants --completions zsh",
        "print the cargo-mutants completion script for `zsh`",
        Category::Print,
    );
    says(
        "cargo mutants --emit-schema config",
        "print the schema of the cargo-mutants configuration",
        Category::Print,
    );

    // Direct & mbx invocations.
    says(
        "cargo-mutants mutants --list",
        "list the possible mutants",
        Category::Find,
    );
    says(
        "mbx mutants --list",
        "list the possible mutants, via mbx",
        Category::Find,
    );

    // Help & version.
    says(
        "cargo mutants --help",
        "show the help of `cargo mutants`",
        Category::Print,
    );
    says(
        "cargo mutants --version",
        "print the cargo-mutants version",
        Category::Print,
    );

    for cmd in [
        "cargo mutants --frob",
        "cargo mutants -C --config=x",
        "cargo mutants --cargo-test-arg --foo",
        "cargo mutants -- $ARGS",
        "cargo mutants extra",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ flamegraph

#[test]
fn cargo_and_standalone_flamegraph() {
    says(
        "cargo flamegraph",
        "profile the project and write the flamegraph to flamegraph.svg",
        Category::RunCode,
    );
    assert_eq!(files("cargo flamegraph").written, ["/w/flamegraph.svg"]);

    says(
        "cargo flamegraph -b app -o prof.svg --open -- --input data.bin",
        "profile `app` with `--input data.bin` and write the flamegraph to prof.svg and open it",
        Category::RunCode,
    );
    assert_eq!(
        files("cargo flamegraph -b app -o prof.svg -- --input data.bin").written,
        ["/w/prof.svg"]
    );

    says(
        "cargo flamegraph --bench speed --manifest-path sub/Cargo.toml --root",
        "profile the benchmark `speed` and write the flamegraph to flamegraph.svg as root",
        Category::RunCode,
    );
    let f = files("cargo flamegraph --bench speed --manifest-path sub/Cargo.toml --root");
    assert_eq!(f.read, ["/w/sub/Cargo.toml"]);
    assert_eq!(f.written, ["/w/flamegraph.svg"]);

    says(
        "cargo flamegraph --unit-test -- --exact",
        "profile the unit tests with `--exact` and write the flamegraph to flamegraph.svg",
        Category::RunCode,
    );
    says(
        "cargo-flamegraph flamegraph -o out.svg",
        "profile the project and write the flamegraph to out.svg",
        Category::RunCode,
    );
    says(
        "mbx flamegraph -b app",
        "profile `app` and write the flamegraph to flamegraph.svg, via mbx",
        Category::RunCode,
    );

    // Standalone `flamegraph`.
    says(
        "flamegraph -o cpu.svg -- ./target/release/app --work",
        "profile `./target/release/app --work` and write the flamegraph to cpu.svg",
        Category::RunCode,
    );
    assert_eq!(
        files("flamegraph -o cpu.svg -- ./target/release/app --work").written,
        ["/w/cpu.svg"]
    );

    says(
        "flamegraph --pid 1234",
        "profile process `1234` and write the flamegraph to flamegraph.svg",
        Category::RunCode,
    );
    says(
        "flamegraph --perfdata perf.data -o out.svg",
        "generate a flamegraph from perf.data into out.svg",
        Category::Write,
    );
    let f = files("flamegraph --perfdata perf.data -o out.svg");
    assert_eq!(f.read, ["/w/perf.data"]);
    assert_eq!(f.written, ["/w/out.svg"]);

    says(
        "flamegraph --completions fish",
        "print the flamegraph completion script for `fish`",
        Category::Print,
    );

    // Help & version.
    says(
        "cargo flamegraph --help",
        "show the help of `cargo flamegraph`",
        Category::Print,
    );
    says(
        "cargo flamegraph -V",
        "print the cargo-flamegraph version",
        Category::Print,
    );
    says(
        "flamegraph --help",
        "show the help of `flamegraph`",
        Category::Print,
    );
    says(
        "flamegraph -V",
        "print the flamegraph version",
        Category::Print,
    );

    for cmd in [
        "cargo flamegraph --frob",
        "cargo flamegraph -c 'record -o other.data'",
        "cargo flamegraph --post-process 'sed s/a/b/'",
        "cargo flamegraph --root=-u",
        "flamegraph",
        "flamegraph --pid 123 -- ./app",
        "flamegraph -- $CMD",
        "flamegraph --frob -- ./app",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ wasm-pack

#[test]
fn wasm_pack() {
    says(
        "wasm-pack build",
        "build the WebAssembly package of the project into pkg",
        Category::Write,
    );
    assert_eq!(files("wasm-pack build").written, ["/w/pkg"]);

    says(
        "wasm-pack build -t web -d dist --release crates/wasm",
        "build the WebAssembly package of crates/wasm for `web` into dist",
        Category::Write,
    );
    let f = files("wasm-pack build -t web -d dist --release crates/wasm");
    assert_eq!(f.read, ["/w/crates/wasm"]);
    assert_eq!(f.written, ["/w/crates/wasm/dist"]);

    let f = files("wasm-pack build -- --features serde --target-dir out");
    assert_eq!(f.written, ["/w/out", "/w/pkg"]);

    says(
        "wasm-pack init -d out",
        "build the WebAssembly package of the project into out",
        Category::Write,
    );

    says(
        "wasm-pack test --headless --firefox",
        "run the WebAssembly tests of the project in headless Firefox",
        Category::RunCode,
    );
    says(
        "wasm-pack test --node crates/wasm -- --features test",
        "run the WebAssembly tests of crates/wasm in Node.js",
        Category::RunCode,
    );
    assert_eq!(
        files("wasm-pack test --node crates/wasm").read,
        ["/w/crates/wasm"]
    );

    says(
        "wasm-pack pack -d dist crates/wasm",
        "pack the WebAssembly package in crates/wasm/dist into a tarball",
        Category::Archive,
    );
    assert_eq!(
        files("wasm-pack pack -d dist crates/wasm").read,
        ["/w/crates/wasm/dist", "/w/crates/wasm"]
    );

    says(
        "wasm-pack publish --access public",
        "publish the WebAssembly package in pkg to npm",
        Category::Send,
    );
    assert_eq!(files("wasm-pack publish").read, ["/w/pkg"]);

    says(
        "wasm-pack new my-wasm",
        "create the WebAssembly project my-wasm",
        Category::Write,
    );
    assert_eq!(files("wasm-pack new my-wasm").written, ["/w/my-wasm"]);

    says(
        "wasm-pack login -r https://registry.npmjs.org/",
        "log in to the npm registry https://registry.npmjs.org/",
        Category::Other,
    );

    // Help & version.
    says(
        "wasm-pack --help",
        "show the help of `wasm-pack`",
        Category::Print,
    );
    says(
        "wasm-pack -V",
        "print the wasm-pack version",
        Category::Print,
    );
    says(
        "wasm-pack build --help",
        "show the help of `wasm-pack build`",
        Category::Print,
    );

    for cmd in [
        "wasm-pack build --frob",
        "wasm-pack build -- --config build.rustc-wrapper=x",
        "wasm-pack test",
        "wasm-pack test --headless --node",
        "wasm-pack new",
        "wasm-pack frob",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ cross

#[test]
fn cross_wrapper() {
    says(
        "cross build --target aarch64-unknown-linux-gnu --release",
        "build the project in release mode for `aarch64-unknown-linux-gnu`, via cross",
        Category::Other,
    );
    says(
        "cross test --target x86_64-unknown-linux-musl -p core",
        "run the tests of `core`, via cross",
        Category::RunCode,
    );
    says(
        "cross run --target aarch64-unknown-linux-gnu -- --flag",
        "build and run the project for `aarch64-unknown-linux-gnu` with `--flag`, via cross",
        Category::RunCode,
    );
    says(
        "cross check --workspace",
        "check the workspace for errors, via cross",
        Category::Other,
    );
    says(
        "cross clippy --all-targets -- -D warnings",
        "lint the project with clippy, via cross",
        Category::Other,
    );
    says(
        "cross bench --target aarch64-unknown-linux-gnu",
        "run the benchmarks, via cross",
        Category::RunCode,
    );
    says(
        "cross doc --no-deps",
        "build the docs of the project, via cross",
        Category::Other,
    );
    says(
        "cross rustc --target aarch64-unknown-linux-gnu",
        "build the project for `aarch64-unknown-linux-gnu`, via cross",
        Category::Other,
    );
    says(
        "cross +nightly build --target aarch64-unknown-linux-gnu --target-dir out",
        "build the project for `aarch64-unknown-linux-gnu`, via cross",
        Category::Other,
    );
    assert_eq!(
        files("cross +nightly build --target aarch64-unknown-linux-gnu --target-dir out").written,
        ["/w/out"]
    );
    assert_eq!(
        files("cross -C sub build --target-dir out").written,
        ["/w/sub/out"]
    );

    // Help & version.
    says("cross --help", "show the help of `cross`", Category::Print);
    says("cross -V", "print the cross version", Category::Print);
    says(
        "cross build --help",
        "show the help of `cross build`",
        Category::Print,
    );
    says(
        "cross help test",
        "show the help of `cross test`",
        Category::Print,
    );

    for cmd in [
        "cross build --frob",
        "cross --config build.rustc-wrapper=x build",
        "cross rustc -- --emit=asm",
        "cross frobnicate",
    ] {
        unknown(cmd);
    }
}

#[test]
fn prefixes_never_panic() {
    let cmds = [
        "rustdoc -o out --crate-name demo --html-in-header h.html src/lib.rs",
        "rustdoc --test --test-args '--nocapture' src/lib.rs",
        "cargo semver-checks check-release -p core --baseline-version 0.3.0",
        "cargo bloat --release --crates --target-dir out",
        "cargo release patch -x --no-publish --no-push --config rel.toml",
        "cargo release version minor -x",
        "cargo msrv find --write-msrv --write-toolchain-file -- cargo test",
        "cargo mutants -o out -p core --in-diff pr.diff -- --nocapture",
        "cargo flamegraph -b app -o prof.svg --open -- --input data.bin",
        "flamegraph --perfdata perf.data -o out.svg",
        "wasm-pack build -t web -d dist --release crates/wasm -- --features serde",
        "wasm-pack test --headless --firefox crates/wasm -- --features test",
        "cross +nightly -C sub build --target aarch64-unknown-linux-gnu --release",
    ];
    for cmd in cmds {
        for (i, _) in cmd.char_indices() {
            let _ = shlens::parse(&cmd[..i]);
        }
        let _ = shlens::parse(cmd);
    }
}
