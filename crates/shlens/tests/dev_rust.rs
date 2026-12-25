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
    assert_eq!(
        files("cargo fmt -- src/lib.rs").written,
        ["/w", "/w/src/lib.rs"]
    );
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

// ------------------------------------------------------------------ mbx

#[test]
fn mbx_runs_cargo_commands() {
    says(
        "mbx test -p parser",
        "run the tests of `parser`, via mbx",
        Category::RunCode,
    );
    says(
        "mbx clippy --workspace --all-targets -- -D warnings",
        "lint the workspace with clippy, via mbx",
        Category::Other,
    );
    says(
        "mbx fmt --all --check",
        "check the formatting of the workspace with rustfmt, via mbx",
        Category::Other,
    );
    says(
        "mbx +nightly build --release",
        "build the project in release mode, via mbx",
        Category::Other,
    );
    says(
        "mbx update --workspace",
        "update the workspace packages in Cargo.lock, via mbx",
        Category::Edit,
    );
    says(
        "mbx test --help",
        "show the help of `cargo test`, via mbx",
        Category::Print,
    );
    says(
        "mbx explain build --workspace",
        "build the workspace, via mbx explaining its cache misses",
        Category::Other,
    );
    let s = step("mbx exec --project-root . make -j8 -- all");
    assert_eq!(s.argv, ["make", "-j8", "--", "all"]);
    assert_eq!(s.wrappers[0].name, "mbx");
    let s = step("mbx reserve --memory 6GiB --cpus 4 -- ./vm.sh");
    assert_eq!(s.argv, ["./vm.sh"]);
    assert_eq!(
        s.wrappers[0].note.as_deref(),
        Some("via mbx, holding build capacity")
    );
    // cargo reads the options: one it doesn't know leaves the command unknown.
    unknown("mbx build --frob");
    // `mbx cargo …` runs `cargo cargo …`, which cargo doesn't have.
    unknown("mbx cargo test");
    // mbx takes no cargo options before the subcommand, and a toolchain only as `+NAME`.
    unknown("mbx -q build");
    unknown("mbx nightly build");
    unknown("mbx +nightly clean");
}

#[test]
fn mbx_own_commands() {
    says("mbx --version", "print the mbx version", Category::Print);
    says("mbx --help", "show the help of `mbx`", Category::Print);
    says(
        "mbx gc --help",
        "show the help of `mbx gc`",
        Category::Print,
    );
    says(
        "mbx clean",
        "delete the managed build output of the current workspace",
        Category::Delete,
    );
    says(
        "mbx clean --under /srv/work",
        "delete the managed build output of every workspace under /srv/work",
        Category::Delete,
    );
    says(
        "mbx gc --max-size 20GiB",
        "delete old build state and cache objects",
        Category::Delete,
    );
    says(
        "mbx gc --dry-run",
        "check what deleting old build state and cache objects would do",
        Category::Other,
    );
    says(
        "mbx stats --json",
        "show the build time mbx saved",
        Category::Print,
    );
    says(
        "mbx cache stats",
        "show the mbx cache statistics",
        Category::Print,
    );
    says(
        "mbx cache export --format tar build/cache.tar",
        "export the cache entries of the last build to build/cache.tar",
        Category::Archive,
    );
    assert_eq!(
        files("mbx cache export build/cache.tar").written,
        ["/w/build/cache.tar"]
    );
    says(
        "mbx cache import build/cache.tar",
        "import the cache export build/cache.tar into the mbx store",
        Category::Archive,
    );
    says(
        "mbx cache remove",
        "delete the managed build output and cache claims of the current workspace",
        Category::Delete,
    );
    says(
        "mbx settings set gc.max_size 20GiB",
        "set the mbx setting `gc.max_size` to `20GiB`",
        Category::Edit,
    );
    says(
        "mbx settings get gc.max_size",
        "print the mbx setting `gc.max_size`",
        Category::Print,
    );
    says(
        "mbx doctor --json",
        "check the mbx installation, cache and toolchain",
        Category::Other,
    );
    says(
        "mbx setup --yes",
        "make plain cargo commands run through mbx",
        Category::Edit,
    );
    says("mbx setup --status", "check the mbx setup", Category::Other);
    says(
        "mbx adopt --dry-run",
        "check what moving the target folder of the current folder under mbx management would do",
        Category::Other,
    );
    says(
        "mbx explain --last",
        "explain the cache misses of the last build",
        Category::Print,
    );
    says(
        "mbx prefetch build --workspace",
        "download the predicted build results from the remote cache",
        Category::Fetch,
    );
    says(
        "mbx tui --once",
        "show the mbx cache activity",
        Category::Print,
    );
    unknown("mbx gc --frob");
    unknown("mbx stats --json=1");
    unknown("mbx cache frob");
    unknown("mbx settings set gc.max_size");
}

// ------------------------------------------------------------------ task runners

#[test]
fn make_targets() {
    says("make test", "run the make target `test`", Category::RunCode);
    says("make", "run the default make target", Category::RunCode);
    says(
        "make build install",
        "run the make targets `build` and `install`",
        Category::RunCode,
    );
    says(
        "make -C sub install",
        "run the make target `install`, in sub",
        Category::RunCode,
    );
    says(
        "make -j 4 test CC=clang",
        "run the make target `test` with `CC=clang`",
        Category::RunCode,
    );
    // `-j` takes the next word only when it is a number.
    says(
        "make -j test",
        "run the make target `test`",
        Category::RunCode,
    );
    says(
        "make -f build.mk all",
        "run the make target `all` of build.mk",
        Category::RunCode,
    );
    assert_eq!(files("make -f build.mk all").read, ["/w/build.mk"]);
    assert_eq!(files("make -C sub -f build.mk").read, ["/w/sub/build.mk"]);
    // `-n` runs no recipe, but `$(shell …)` and `+` lines still run.
    says(
        "make -n deploy",
        "show the commands of the make target `deploy`",
        Category::RunCode,
    );
    says(
        "make --dry deploy",
        "show the commands of the make target `deploy`",
        Category::RunCode,
    );
    says(
        "make -q build",
        "check whether the make target `build` is up to date",
        Category::RunCode,
    );
    says(
        "make -t build",
        "mark the make target `build` as up to date",
        Category::RunCode,
    );
    says(
        "make -B -k all",
        "run the make target `all`, rebuilding everything",
        Category::RunCode,
    );
    says(
        "make --eval='X := 1' all",
        "run the make target `all` with the make code `X := 1`",
        Category::RunCode,
    );
    says("make --version", "print the make version", Category::Print);
    says("make -h", "show the help of `make`", Category::Print);
    unknown("make --frob");
    unknown("make --j=3 all");
    says("make -j", "run the default make target", Category::RunCode);
    // `MAKEFLAGS` can add any option.
    unknown("MAKEFLAGS=-n make deploy");
    unknown("make build*");
}

#[test]
fn task_tasks() {
    says("task build", "run the task `build`", Category::RunCode);
    says("task", "run the default task", Category::RunCode);
    says(
        "task lint test",
        "run the tasks `lint` and `test`",
        Category::RunCode,
    );
    says(
        "task -d web build",
        "run the task `build`, in web",
        Category::RunCode,
    );
    says(
        "task -t ci.yml build",
        "run the task `build` of ci.yml",
        Category::RunCode,
    );
    assert_eq!(files("task -t ci.yml build").read, ["/w/ci.yml"]);
    says(
        "task test -- -run TestParse",
        "run the task `test` with `-run TestParse`",
        Category::RunCode,
    );
    says(
        "task build MODE=release",
        "run the task `build` with `MODE=release`",
        Category::RunCode,
    );
    says(
        "task -w build",
        "run the task `build` each time a file changes",
        Category::RunCode,
    );
    says(
        "task -g backup",
        "run the task `backup` of the global Taskfile",
        Category::RunCode,
    );
    // Listing reads the Taskfile, whose `sh:` variables run.
    says("task --list", "list the tasks", Category::RunCode);
    says("task -a", "list the tasks", Category::RunCode);
    says(
        "task --dry deploy",
        "show the commands of the task `deploy`",
        Category::RunCode,
    );
    says(
        "task --dry=false deploy",
        "run the task `deploy`",
        Category::RunCode,
    );
    says(
        "task --init",
        "create a Taskfile in the current folder",
        Category::Write,
    );
    says("task --version", "print the task version", Category::Print);
    unknown("task --frob");
    unknown("task --dry=maybe deploy");
}

// ------------------------------------------------------------------ rustup, rustc

#[test]
fn rustup_commands() {
    says(
        "rustup update",
        "update the Rust toolchains and rustup",
        Category::Fetch,
    );
    says(
        "rustup update stable --no-self-update",
        "update the toolchain `stable`",
        Category::Fetch,
    );
    says(
        "rustup toolchain install nightly -c rustfmt,clippy --profile minimal",
        "install the toolchain `nightly`",
        Category::Fetch,
    );
    says(
        "rustup toolchain uninstall 1.80.0",
        "uninstall the toolchain `1.80.0`",
        Category::Delete,
    );
    says(
        "rustup toolchain list -v",
        "list the installed toolchains",
        Category::Print,
    );
    says(
        "rustup target add wasm32-unknown-unknown",
        "install the target `wasm32-unknown-unknown`",
        Category::Fetch,
    );
    says(
        "rustup target add --toolchain nightly wasm32-wasip2",
        "install the target `wasm32-wasip2` for the toolchain `nightly`",
        Category::Fetch,
    );
    says(
        "rustup target list --installed",
        "list the installed targets",
        Category::Print,
    );
    says(
        "rustup component add rust-src llvm-tools",
        "install the components `rust-src` and `llvm-tools`",
        Category::Fetch,
    );
    says(
        "rustup component remove rust-docs",
        "remove the component `rust-docs`",
        Category::Delete,
    );
    says(
        "rustup default nightly",
        "make `nightly` the default toolchain",
        Category::Edit,
    );
    says(
        "rustup show",
        "show the installed toolchains",
        Category::Print,
    );
    says(
        "rustup show active-toolchain",
        "show the active toolchain",
        Category::Print,
    );
    says(
        "rustup check",
        "check for updates of the Rust toolchains and rustup",
        Category::Fetch,
    );
    says(
        "rustup override set nightly --path web",
        "use the toolchain `nightly` in web",
        Category::Edit,
    );
    says(
        "rustup override unset",
        "remove the toolchain override of the current folder",
        Category::Edit,
    );
    says(
        "rustup which cargo",
        "print the path of `cargo`",
        Category::Print,
    );
    says(
        "rustup doc --std",
        "open the Rust documentation",
        Category::Other,
    );
    says("rustup self update", "update rustup", Category::Fetch);
    says(
        "rustup set profile minimal",
        "set the rustup setting `profile` to `minimal`",
        Category::Edit,
    );
    says(
        "rustup --version",
        "print the rustup version",
        Category::Print,
    );
    says(
        "rustup target add --help",
        "show the help of `rustup target add`",
        Category::Print,
    );
    // `rustup run TOOLCHAIN CMD…` runs the command.
    let s = step("rustup run nightly cargo build --release");
    assert_eq!(s.argv, ["cargo", "build", "--release"]);
    assert_eq!(
        s.phrase,
        "build the project in release mode, via rustup with the toolchain `nightly`"
    );
    unknown("rustup target add --frob x");
    unknown("rustup frob");
    unknown("rustup toolchain");
}

#[test]
fn rustc_compiles() {
    says(
        "rustc main.rs",
        "compile main.rs into main",
        Category::Other,
    );
    assert_eq!(files("rustc main.rs").read, ["/w/main.rs"]);
    assert_eq!(files("rustc main.rs").written, ["/w/main"]);
    says(
        "rustc -O --edition 2024 -o build/app src/main.rs",
        "compile src/main.rs into build/app",
        Category::Other,
    );
    assert_eq!(
        files("rustc -o build/app src/main.rs").written,
        ["/w/build/app"]
    );
    says(
        "rustc --out-dir build src/main.rs",
        "compile src/main.rs into build/main",
        Category::Other,
    );
    says(
        "rustc --crate-type lib lib.rs",
        "compile lib.rs",
        Category::Other,
    );
    says(
        "rustc --explain E0308",
        "explain the compiler error `E0308`",
        Category::Print,
    );
    says(
        "rustc --print cfg",
        "print the compiler's `cfg`",
        Category::Print,
    );
    says("rustc -vV", "print the rustc version", Category::Print);
    says(
        "rustc --version",
        "print the rustc version",
        Category::Print,
    );
    unknown("rustc --frob main.rs");
    unknown("rustc a.rs b.rs");
}

// ------------------------------------------------------------------ cargo plugins

#[test]
fn cargo_plugins_installed_here() {
    says(
        "cargo binstall -y ripgrep",
        "install `ripgrep` from a prebuilt binary",
        Category::Fetch,
    );
    says(
        "cargo binstall --dry-run --version 14.1.0 ripgrep",
        "check what installing `ripgrep` version `14.1.0` from a prebuilt binary would do",
        Category::Other,
    );
    assert_eq!(
        files("cargo binstall --root tools ripgrep").written,
        ["/w/tools"]
    );
    says(
        "cargo outdated -R",
        "check the dependencies for newer versions",
        Category::Fetch,
    );
    says(
        "cargo outdated --workspace --exit-code 1",
        "check the dependencies of the workspace for newer versions",
        Category::Fetch,
    );
    says(
        "cargo upgrade",
        "upgrade the dependency requirements in Cargo.toml",
        Category::Edit,
    );
    says(
        "cargo upgrade -p serde --incompatible",
        "upgrade `serde` in Cargo.toml, to incompatible versions too",
        Category::Edit,
    );
    says(
        "cargo upgrade --dry-run",
        "check what upgrading the dependency requirements in Cargo.toml would do",
        Category::Other,
    );
    says(
        "cargo set-version 1.2.0",
        "set the version of the project to `1.2.0`",
        Category::Edit,
    );
    says(
        "cargo set-version --bump minor -p parser",
        "bump the version of the crate `parser` (minor)",
        Category::Edit,
    );
    says(
        "cargo install-update -a",
        "update the installed cargo binaries",
        Category::Fetch,
    );
    says(
        "cargo install-update ripgrep fd-find",
        "update the installed cargo binaries `ripgrep` and `fd-find`",
        Category::Fetch,
    );
    says(
        "cargo install-update -l",
        "list the installed cargo binaries and their updates",
        Category::Fetch,
    );
    says(
        "cargo about generate about.hbs -o licenses.html",
        "write the licenses of the dependencies to licenses.html",
        Category::Write,
    );
    assert_eq!(
        files("cargo about generate about.hbs -o licenses.html").read,
        ["/w/about.hbs"]
    );
    says(
        "cargo miri test -p parser",
        "run the tests of `parser` in the Miri interpreter",
        Category::RunCode,
    );
    says(
        "cargo miri run --bin demo",
        "build and run `demo` in the Miri interpreter",
        Category::RunCode,
    );
    says(
        "cargo miri setup",
        "prepare the Miri sysroot",
        Category::Fetch,
    );
    says(
        "cargo binstall --help",
        "show the help of `cargo binstall`",
        Category::Print,
    );
    unknown("cargo binstall --frob ripgrep");
    unknown("cargo outdated --frob");
    unknown("cargo upgrade --frob");
    unknown("cargo miri frob");
    // A plugin without a table.
    unknown("cargo frob-plugin run");
}

#[test]
fn cargo_llvm_cov() {
    says(
        "cargo llvm-cov",
        "run the tests and measure their code coverage",
        Category::RunCode,
    );
    says(
        "cargo llvm-cov --workspace --lcov --output-path lcov.info",
        "run the tests of the workspace and measure their code coverage, writing the report to lcov.info",
        Category::RunCode,
    );
    assert_eq!(
        files("cargo llvm-cov --lcov --output-path lcov.info").written,
        ["/w/lcov.info"]
    );
    says(
        "cargo llvm-cov --html --open",
        "run the tests and measure their code coverage, then open the report",
        Category::RunCode,
    );
    says(
        "cargo llvm-cov report --html --output-dir cov",
        "write the code coverage report to cov",
        Category::Write,
    );
    says(
        "cargo llvm-cov clean --workspace",
        "delete the code coverage data",
        Category::Delete,
    );
    says(
        "cargo llvm-cov run --bin demo",
        "build and run `demo` and measure its code coverage",
        Category::RunCode,
    );
    unknown("cargo llvm-cov --frob");
    unknown("cargo llvm-cov --target-dir x");
}

// ------------------------------------------------------------------ wasm and others

#[test]
fn wasm_tools() {
    says(
        "wasm-bindgen --target web --out-dir pkg target/wasm32-unknown-unknown/release/app.wasm",
        "generate the JavaScript bindings of target/wasm32-unknown-unknown/release/app.wasm into pkg",
        Category::Write,
    );
    let f = files("wasm-bindgen --out-dir pkg app.wasm");
    assert_eq!(f.read, ["/w/app.wasm"]);
    assert_eq!(f.written, ["/w/pkg"]);
    says(
        "wasm-bindgen --version",
        "print the wasm-bindgen version",
        Category::Print,
    );
    unknown("wasm-bindgen --frob --out-dir pkg app.wasm");
    unknown("wasm-bindgen --out-dir pkg a.wasm b.wasm");
    says(
        "wasm-opt -Oz --enable-bulk-memory in.wasm -o out.wasm",
        "optimize in.wasm into out.wasm",
        Category::Write,
    );
    let f = files("wasm-opt -O3 in.wasm -o out.wasm");
    assert_eq!(f.read, ["/w/in.wasm"]);
    assert_eq!(f.written, ["/w/out.wasm"]);
    says(
        "wasm-opt --version",
        "print the wasm-opt version",
        Category::Print,
    );
    unknown("wasm-opt --frob in.wasm -o out.wasm");
    // Without `-o` it writes nothing (or prints, with other options).
    unknown("wasm-opt -O3 in.wasm");
}

#[test]
fn mdbook_and_tspin() {
    says(
        "mdbook build",
        "build the book in the current folder",
        Category::Write,
    );
    says(
        "mdbook build guide -d ../site",
        "build the book in guide into ../site",
        Category::Write,
    );
    assert_eq!(files("mdbook build guide -d out").written, ["/w/guide/out"]);
    says(
        "mdbook serve -p 3001 --open",
        "serve the book in the current folder on port 3001 and open it",
        Category::Other,
    );
    says(
        "mdbook test guide",
        "run the code examples of the book in guide",
        Category::RunCode,
    );
    says(
        "mdbook init notes --title Notes",
        "create a book in notes",
        Category::Write,
    );
    says("mdbook clean", "delete the built book", Category::Delete);
    unknown("mdbook build --frob");
    says(
        "tspin app.log",
        "show app.log with log highlighting",
        Category::Read,
    );
    says(
        "tspin -f app.log",
        "follow app.log with log highlighting",
        Category::Read,
    );
    // `--exec` and `--pager` run commands.
    unknown("tspin -e 'tail -f x'");
    unknown("tspin --pager less app.log");
}

#[test]
fn cmake_and_ninja() {
    says(
        "cmake --build build -j 8 --target server",
        "build the target `server` of the CMake project in build",
        Category::RunCode,
    );
    says(
        "cmake --build build",
        "build the CMake project in build",
        Category::RunCode,
    );
    says(
        "ninja -C build",
        "build the default ninja targets, in build",
        Category::RunCode,
    );
    says(
        "ninja -C build test",
        "build the ninja target `test`, in build",
        Category::RunCode,
    );
    unknown("cmake --build build --frob");
    unknown("ninja --frob");
}

#[test]
fn mise_commands() {
    says(
        "mise run test",
        "run the mise task `test`",
        Category::RunCode,
    );
    says(
        "mise r build --release",
        "run the mise task `build` with `--release`",
        Category::RunCode,
    );
    says("mise run", "run the default mise task", Category::RunCode);
    says(
        "mise run -C web lint",
        "run the mise task `lint`, in web",
        Category::RunCode,
    );
    says(
        "mise run -n deploy",
        "show the run order of the mise task `deploy`",
        Category::RunCode,
    );
    says(
        "mise install",
        "install the tools of the mise config",
        Category::Fetch,
    );
    says("mise install node@24", "install `node@24`", Category::Fetch);
    says(
        "mise use node@24",
        "use `node@24` in the mise config",
        Category::Edit,
    );
    says(
        "mise use -g python@3.14",
        "use `python@3.14` in the global mise config",
        Category::Edit,
    );
    says(
        "mise use --dry-run node@24",
        "check what using `node@24` in the mise config would do",
        Category::Other,
    );
    says("mise ls", "list the installed tools", Category::Print);
    says("mise tasks", "list the mise tasks", Category::Print);
    says(
        "mise trust",
        "trust the mise config in the current folder",
        Category::Edit,
    );
    says("mise up", "upgrade the installed tools", Category::Fetch);
    says(
        "mise prune",
        "delete the tool versions no config uses",
        Category::Delete,
    );
    // `--on HOST` runs the tasks over SSH, `--at-setup` a shell command.
    unknown("mise run --on devbox test");
    unknown("mise run --at-setup 'make deps' --at main test");
    unknown("mise run --frob test");
    unknown("mise up --pr");
    unknown("mise build");
}

#[test]
fn cargo_plugins_from_their_source() {
    says(
        "cargo nextest run -p parser",
        "run the tests of `parser` with nextest",
        Category::RunCode,
    );
    says(
        "cargo nextest run -E 'test(lexer)' --no-capture",
        "run the tests matching the filter `test(lexer)` with nextest",
        Category::RunCode,
    );
    says(
        "cargo nextest r tokens -- --ignored",
        "run the ignored tests matching `tokens` with nextest",
        Category::RunCode,
    );
    says(
        "cargo nextest list --workspace",
        "list the tests of the workspace with nextest",
        Category::Other,
    );
    says(
        "cargo nextest archive --archive-file tests.tar.zst",
        "build the tests and archive them into tests.tar.zst",
        Category::Archive,
    );
    assert_eq!(
        files("cargo nextest archive --archive-file tests.tar.zst").written,
        ["/w/tests.tar.zst"]
    );
    unknown("cargo nextest run -- --frob");
    unknown("cargo nextest run --frob");
    says(
        "cargo insta test --accept",
        "run the tests and accept the new snapshots",
        Category::RunCode,
    );
    says(
        "cargo insta test --unreferenced=delete",
        "run the tests and check the snapshots, deleting unreferenced snapshots",
        Category::RunCode,
    );
    says(
        "cargo insta review",
        "review the pending snapshots",
        Category::Edit,
    );
    says(
        "cargo insta accept",
        "accept the pending snapshots",
        Category::Edit,
    );
    says(
        "cargo insta reject",
        "reject the pending snapshots",
        Category::Delete,
    );
    says(
        "cargo insta pending-snapshots",
        "list the pending snapshots",
        Category::Print,
    );
    // `-e` takes every word up to the next option.
    unknown("cargo insta show -e snap tests/snapshots/a.snap");
    says(
        "cargo audit",
        "check Cargo.lock for crates with security advisories",
        Category::Fetch,
    );
    says(
        "cargo deny check licenses",
        "check the dependencies against deny.toml (`licenses`)",
        Category::Fetch,
    );
    says("cargo deny init", "create deny.toml", Category::Write);
    says(
        "cargo udeps --all-targets",
        "find the unused dependencies of the project",
        Category::Other,
    );
    says(
        "cargo expand --lib parser::span",
        "show the macro-expanded code of `parser::span`",
        Category::Other,
    );
    says(
        "cargo machete --fix",
        "remove the unused dependencies from the Cargo.toml files in the current folder",
        Category::Edit,
    );
    unknown("cargo machete . --fix");
    says(
        "bacon test",
        "run the bacon job `test` each time a file changes",
        Category::RunCode,
    );
    says(
        "bacon",
        "run the default bacon job each time a file changes",
        Category::RunCode,
    );
}

#[test]
fn odd_arguments_never_panic() {
    let heads = [
        "cargo",
        "cargo +x",
        "cargo -C",
        "cargo test",
        "cargo run",
        "cargo fmt",
        "cargo clippy",
        "cargo nextest",
        "cargo nextest run",
        "cargo insta",
        "cargo llvm-cov",
        "cargo miri",
        "cargo deny",
        "cargo audit",
        "cargo machete",
        "mbx",
        "mbx +x",
        "mbx cache",
        "mbx settings",
        "mbx exec",
        "mbx reserve",
        "rustup",
        "rustup run",
        "rustup target",
        "rustc",
        "make",
        "task",
        "mise",
        "mise run",
        "cmake --build",
        "ninja",
        "wasm-opt",
        "wasm-bindgen",
        "mdbook",
        "tspin",
        "bacon",
    ];
    let tokens = [
        "",
        "--",
        "-",
        "-p",
        "-j",
        "--help",
        "-C",
        "x",
        "=",
        "--x=",
        "$x",
        "*",
        "é",
        "test",
        "--release",
        ":::",
    ];
    for head in heads {
        for a in tokens {
            for b in tokens {
                let flow = shlens::parse(&format!("{head} {a} {b}"));
                let _ = (flow.steps(), flow.render(), flow.files(), flow.summary());
            }
        }
    }
}
