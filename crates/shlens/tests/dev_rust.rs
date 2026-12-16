//! The Rust toolchain: cargo read strictly (each subcommand's options from `cargo SUB
//! --help`), mbx, rustup and rustc, the cargo plugins, wasm tools and the task runners.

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

// ------------------------------------------------------------------ cargo, strict

#[test]
fn cargo_value_options_are_not_operands() {
    // `-m` is `--manifest-path`: its value is no test filter.
    says(
        "cargo test -m sub/Cargo.toml",
        "run the tests of the project at sub/Cargo.toml",
        Category::RunCode,
    );
    assert_eq!(
        files("cargo test -m sub/Cargo.toml").read,
        ["/w/sub/Cargo.toml"]
    );
    // `cargo tree -e normal`: `-e` takes the edge kinds.
    says(
        "cargo tree -e normal -i serde",
        "show what depends on `serde`",
        Category::Print,
    );
    // `-F` takes the features.
    says(
        "cargo test -F derive parser",
        "run the tests matching `parser`",
        Category::RunCode,
    );
    says(
        "cargo update -p serde --precise 1.0.200",
        "update `serde` to `1.0.200` in Cargo.lock",
        Category::Edit,
    );
}

#[test]
fn cargo_unknown_options_leave_the_command_unknown() {
    for cmd in [
        "cargo build --frob",
        "cargo build --rel",
        "cargo test --frob x",
        "cargo run --frob",
        "cargo clippy --frob",
        "cargo fmt --edition 2021",
        "cargo add --frob serde",
        "cargo update --frob",
        "cargo install --frob ripgrep",
        "cargo publish --frob",
        "cargo clean --frob",
        "cargo doc --frob",
        "cargo tree --frob",
        "cargo -x build",
        // A switch with a value, a value option without one.
        "cargo build --release=yes",
        "cargo build --features",
        "cargo test --exclude",
        // `--config` can set aliases, runners and wrappers.
        "cargo --config 'target.x.runner=\"sh\"' run",
        "cargo run --config build.rustc-wrapper=x",
        // A test name and a second operand.
        "cargo test a b",
        // `cargo clippy --allow-dirty` needs `--fix`.
        "cargo clippy --allow-dirty",
        // A crate name the shell may make several words of.
        "cargo add serde*",
        // Not a subcommand of cargo.
        "cargo frobnicate",
    ] {
        unknown(cmd);
    }
}

#[test]
fn cargo_run_takes_everything_after_the_first_operand() {
    // `cargo run x --release`: `--release` is the program's (cargo 1.100).
    says(
        "cargo run x --release",
        "build and run the project with `x --release`",
        Category::RunCode,
    );
    says(
        "cargo run --release x -- y",
        "build and run the project in release mode with `x -- y`",
        Category::RunCode,
    );
    says(
        "cargo run -- --release",
        "build and run the project with `--release`",
        Category::RunCode,
    );
    // After the first operand `--help` is the program's too.
    says(
        "cargo run x --help",
        "build and run the project with `x --help`",
        Category::RunCode,
    );
}

#[test]
fn cargo_help_and_version() {
    says(
        "cargo build --help",
        "show the help of `cargo build`",
        Category::Print,
    );
    says(
        "cargo help build",
        "show the help of `cargo build`",
        Category::Print,
    );
    says("cargo -h", "show the help of `cargo`", Category::Print);
    says("cargo -V", "print the cargo version", Category::Print);
    says("cargo version", "print the cargo version", Category::Print);
    says(
        "cargo --explain E0308",
        "explain the compiler error `E0308`",
        Category::Print,
    );
    says(
        "cargo --list",
        "list the installed cargo commands",
        Category::Print,
    );
    // `cargo install --version` takes a version.
    says(
        "cargo install ripgrep --version 14.1.0",
        "install `ripgrep` version `14.1.0`",
        Category::Fetch,
    );
}

#[test]
fn cargo_directories_and_outputs() {
    says(
        "cargo -C sub build",
        "build the project, in sub",
        Category::Other,
    );
    says(
        "cargo build --release --target-dir out",
        "build the project in release mode",
        Category::Other,
    );
    assert_eq!(files("cargo build --target-dir out").written, ["/w/out"]);
    assert_eq!(
        files("cargo -C sub build --target-dir out").written,
        ["/w/sub/out"]
    );
    says(
        "cargo build --profile dist --target x86_64-unknown-linux-gnu",
        "build the project with the profile `dist` for `x86_64-unknown-linux-gnu`",
        Category::Other,
    );
    says(
        "cargo doc --no-deps --open",
        "build the docs of the project and open them",
        Category::Other,
    );
    says(
        "cargo vendor third_party",
        "copy the sources of the dependencies into third_party",
        Category::Write,
    );
    assert_eq!(files("cargo vendor").written, ["/w/vendor"]);
    assert_eq!(files("cargo new -q demo").written, ["/w/demo"]);
}

#[test]
fn cargo_tests_and_benches() {
    says(
        "cargo test --no-run -p parser",
        "build the tests of `parser` without running them",
        Category::Other,
    );
    says("cargo test --doc", "run the doc tests", Category::RunCode);
    says(
        "cargo test -- --ignored",
        "run the ignored tests",
        Category::RunCode,
    );
    says(
        "cargo test lexer -- --exact --test-threads 1",
        "run the tests matching `lexer`",
        Category::RunCode,
    );
    says(
        "cargo test -- tokens --skip slow",
        "run the tests matching `tokens`, skipping `slow`",
        Category::RunCode,
    );
    says(
        "cargo bench -p parser --bench speed",
        "run the benchmarks of `parser` in `speed`",
        Category::RunCode,
    );
    // `cargo bench` has no `--release`.
    unknown("cargo bench --release");
}

#[test]
fn cargo_edits_and_sends() {
    says(
        "cargo clippy --fix --allow-dirty -p parser",
        "lint and fix the crate `parser` with clippy",
        Category::Edit,
    );
    says(
        "cargo clippy --explain needless_return",
        "explain the clippy lint `needless_return`",
        Category::Print,
    );
    says(
        "cargo fmt -p parser lexer --check",
        "check the formatting of the crates `parser` and `lexer` with rustfmt",
        Category::Other,
    );
    says(
        "cargo fmt -- --emit stdout",
        "print the project formatted with rustfmt",
        Category::Transform,
    );
    says(
        "cargo fmt -- src/lib.rs",
        "format the project and src/lib.rs with rustfmt",
        Category::Edit,
    );
    assert_eq!(files("cargo fmt -- src/lib.rs").written, ["/w/src/lib.rs"]);
    says(
        "cargo add serde --dry-run",
        "check what adding `serde` to the dependencies would do",
        Category::Other,
    );
    says(
        "cargo add --path ../parser",
        "add the crate in ../parser to the dependencies",
        Category::Edit,
    );
    says(
        "cargo remove --dev insta",
        "remove `insta` from the dev dependencies",
        Category::Edit,
    );
    says(
        "cargo update --dry-run",
        "check what updating the dependencies in Cargo.lock would do",
        Category::Other,
    );
    says(
        "cargo install --path . --root build/tools",
        "build and install the crate in the current folder, into build/tools",
        Category::Fetch,
    );
    assert_eq!(
        files("cargo install --path . --root build/tools").written,
        ["/w/build/tools"]
    );
    says(
        "cargo install --git https://example.com/tool.git --locked",
        "install the crate from https://example.com/tool.git",
        Category::Fetch,
    );
    says(
        "cargo install --list",
        "list the installed cargo binaries",
        Category::Print,
    );
    says(
        "cargo uninstall ripgrep",
        "uninstall `ripgrep`",
        Category::Delete,
    );
    says(
        "cargo publish -p parser",
        "publish the crate `parser`",
        Category::Send,
    );
    says(
        "cargo publish --dry-run",
        "check what publishing the project would do",
        Category::Other,
    );
    says(
        "cargo yank parser@1.0.1",
        "yank `parser@1.0.1` from the registry",
        Category::Send,
    );
    says(
        "cargo yank --undo --version 1.0.1 parser",
        "undo the yank of `parser` version `1.0.1`",
        Category::Send,
    );
    says(
        "cargo owner --add someone parser",
        "add `someone` to the owners of `parser`",
        Category::Send,
    );
    says(
        "cargo owner --list parser",
        "list the owners of `parser`",
        Category::Fetch,
    );
    says("cargo login", "log in to the registry", Category::Send);
    says("cargo logout", "log out of the registry", Category::Send);
}

#[test]
fn cargo_clean_and_small_commands() {
    says("cargo clean", "delete the build output", Category::Delete);
    says(
        "cargo clean -p parser --release",
        "delete the release build output of `parser`",
        Category::Delete,
    );
    says(
        "cargo clean --doc",
        "delete the built docs",
        Category::Delete,
    );
    says(
        "cargo clean --dry-run",
        "check what deleting the build output would do",
        Category::Other,
    );
    says(
        "cargo locate-project --workspace",
        "print the path of the workspace's Cargo.toml",
        Category::Print,
    );
    says(
        "cargo pkgid serde",
        "print the package ID of `serde`",
        Category::Print,
    );
    says(
        "cargo verify-project",
        "check that Cargo.toml is valid",
        Category::Other,
    );
    says(
        "cargo config get build.target -Zunstable-options",
        "print the cargo configuration `build.target`",
        Category::Print,
    );
    says(
        "cargo report future-incompatibilities",
        "show the future incompatibility report",
        Category::Print,
    );
    says(
        "cargo rustc --release -- -C target-cpu=native",
        "build the project in release mode with the compiler flags `-C target-cpu=native`",
        Category::Other,
    );
    // rustc flags that write files elsewhere.
    unknown("cargo rustc -- -o out");
    says(
        "cargo +nightly build -Z build-std",
        "build the project",
        Category::Other,
    );
}

