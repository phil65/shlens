//! Review findings for the Rust tools and the task runners: options whose effect the
//! description has to show (a command run, a file written, another folder or source),
//! or which leave the command unknown.

mod common;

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

// 1.
#[test]
fn clippy_driver_flags_after_the_dashes() {
    says(
        "cargo clippy -- -D warnings",
        "lint the project with clippy",
        Category::Other,
    );
    says(
        "cargo clippy --all-targets -- -W clippy::pedantic -A clippy::too_many_lines --cap-lints warn",
        "lint the project with clippy",
        Category::Other,
    );
    says(
        "cargo clippy -- -Dwarnings",
        "lint the project with clippy",
        Category::Other,
    );
    unknown("cargo clippy -- -o out");
    unknown("cargo clippy -- -C linker=tools/l.sh");
    unknown("cargo clippy -- $FLAGS");
    unknown("cargo clippy -- --emit=asm");
}

// 2.
#[test]
fn rustc_codegen_argfiles_print_and_out_dir() {
    unknown("rustc -C linker=tools/l.sh main.rs");
    unknown("rustc -C ar=tools/ar main.rs");
    unknown("rustc -C incremental=cache main.rs");
    unknown("rustc -Clink-arg=-fuse-ld=mold main.rs");
    says(
        "rustc -C opt-level=3 -C target-cpu=native main.rs",
        "compile main.rs into main",
        Category::Other,
    );
    unknown("rustc @flags.txt");
    unknown("rustc main.rs @flags.txt");
    unknown("rustc --print \"$SPEC\"");
    unknown("rustc --print cfg=out.txt");
    says(
        "rustc --crate-type lib --out-dir build lib.rs",
        "compile lib.rs into build",
        Category::Other,
    );
    assert_eq!(
        files("rustc --crate-type lib --out-dir build lib.rs").written,
        ["/w/build"]
    );
}

// 3.
#[test]
fn cargo_rustc_print_and_rustdoc_flags() {
    unknown("cargo rustc --print=cfg=out.txt");
    unknown("cargo rustc --print=cfg -- -o out");
    unknown("cargo rustc --print \"$SPEC\"");
    // It still builds the dependencies.
    says(
        "cargo rustc --print cfg",
        "build the dependencies of the project and print the compiler's `cfg`",
        Category::Other,
    );
    unknown("cargo rustc -- -C linker=tools/l.sh");
    unknown("cargo rustc -- @flags.txt");
    unknown("cargo rustdoc -- --output out --test");
    unknown("cargo rustdoc -- --test");
    unknown("cargo rustdoc -- -o out");
    says(
        "cargo rustdoc -- --document-private-items",
        "build the docs of the project with the rustdoc flags `--document-private-items`",
        Category::Other,
    );
}

// 4.
#[test]
fn insta_and_the_other_plugin_tables() {
    unknown("cargo insta review --diff-tool tools/diff.sh");
    says(
        "cargo insta accept --workspace-root ../other",
        "accept the pending snapshots of the workspace at ../other",
        Category::Edit,
    );
    assert_eq!(
        files("cargo insta accept --workspace-root ../other").written,
        ["/other"]
    );
    // insta passes the words after `--` to the test harness.
    says(
        "cargo insta test -- --nocapture",
        "run the tests with `--nocapture` and check the snapshots",
        Category::RunCode,
    );
    assert_eq!(
        files("cargo insta test -- --logfile out.txt").written,
        ["/w/out.txt"]
    );
    unknown("cargo insta test -- $ARGS");
    // nextest: cargo's `--config`; config files are read.
    unknown("cargo nextest run --config build.rustc-wrapper=x");
    assert_eq!(
        files("cargo nextest run --config-file ci.toml").read,
        ["/w/ci.toml"]
    );
    // cargo-expand passes `--config` to cargo; `--target-dir` is written.
    unknown("cargo expand --config build.rustc-wrapper=x");
    assert_eq!(files("cargo expand --target-dir out").written, ["/w/out"]);
    // cargo-audit: another advisory database.
    says(
        "cargo audit -u https://example.com/db.git",
        "check Cargo.lock for crates with security advisories (the advisory database from https://example.com/db.git)",
        Category::Fetch,
    );
    assert_eq!(files("cargo audit -d db").written, ["/w/db"]);
    // cargo-deny reads its configuration and metadata.
    assert_eq!(
        files("cargo deny --config ci/deny.toml list").read,
        ["/w/ci/deny.toml"]
    );
    // bacon: inline TOML can define the jobs' commands.
    unknown("bacon --config-toml 'jobs.x.command=[\"sh\"]'");
    assert_eq!(files("bacon --init").written, ["/w/bacon.toml"]);
}

// 5.
#[test]
fn runner_values_that_may_split() {
    unknown("mbx reserve --cpus $N ls");
    unknown("mbx exec --project-root $D ls");
    unknown("mbx +$TC test");
    unknown("rustup run $TC ls");
    says(
        "rustup run --install nightly cargo build",
        "build the project, via rustup with the toolchain `nightly`, installing it when missing",
        Category::Other,
    );
}

// 6.
#[test]
fn make_runs_the_makefile_in_every_mode() {
    says(
        "make -t build",
        "mark the make target `build` as up to date",
        Category::RunCode,
    );
    says(
        "make -n deploy",
        "show the commands of the make target `deploy`",
        Category::RunCode,
    );
    // `-f` takes `-j` as the makefile; after `--` the words are targets.
    says(
        "make -f -j 4",
        "run the make target `4` of -j",
        Category::RunCode,
    );
    says(
        "make -- -j 4",
        "run the make targets `-j` and `4`",
        Category::RunCode,
    );
    says("make -j .", "run the make target `.`", Category::RunCode);
}

// 7.
#[test]
fn task_init_list_and_summary() {
    says(
        "task --init sub",
        "create a Taskfile at sub",
        Category::Write,
    );
    assert_eq!(files("task --init sub").written, ["/w/sub"]);
    // `-d` doesn't move `--init` (task 3.55).
    assert_eq!(files("task --init -d other").written, ["/w/Taskfile.yml"]);
    says(
        "task -d web --list",
        "list the tasks, in web",
        Category::RunCode,
    );
    says(
        "task --summary build",
        "show the summary of the task `build`",
        Category::RunCode,
    );
    says(
        "task --download build",
        "run the task `build`, downloading the remote Taskfiles",
        Category::RunCode,
    );
    says(
        "task --dry deploy",
        "show the commands of the task `deploy`",
        Category::RunCode,
    );
}

// 8.
#[test]
fn mise_options_with_effects() {
    says(
        "mise trust --all",
        "trust the mise configs in the current folder and every folder above it",
        Category::Edit,
    );
    says(
        "mise use --remove node python@3.14",
        "use `python@3.14` and remove `node` in the mise config",
        Category::Edit,
    );
    says(
        "mise use --remove node",
        "remove `node` from the mise config",
        Category::Edit,
    );
    unknown("mise run --all");
    unknown("mise run --tag ci");
    unknown("mise run --shell bash build");
    assert_eq!(
        files("mise -C sub use -p mise.toml node@24").written,
        ["/w/sub/mise.toml"]
    );
    says("mise --version", "print the mise version", Category::Print);
    says("mise -V", "print the mise version", Category::Print);
}

// 9.
#[test]
fn install_sources_and_folders() {
    says(
        "cargo binstall --pkg-url https://example.com/tool.tgz ripgrep",
        "install `ripgrep` from a prebuilt binary at https://example.com/tool.tgz",
        Category::Fetch,
    );
    says(
        "cargo binstall --git https://example.com/tool.git tool",
        "install `tool` from https://example.com/tool.git",
        Category::Fetch,
    );
    says(
        "cargo binstall --bin-dir bin ripgrep",
        "install `ripgrep` from a prebuilt binary, into bin",
        Category::Fetch,
    );
    assert_eq!(
        files("cargo binstall --bin-dir bin ripgrep").written,
        ["/w/bin"]
    );
    says(
        "cargo install --registry internal tool",
        "install `tool` from the registry `internal`",
        Category::Fetch,
    );
    assert_eq!(
        files("cargo install --target-dir out tool").written,
        ["/w/out"]
    );
    says(
        "cargo install-update -a --root tools",
        "update the installed cargo binaries, in tools",
        Category::Fetch,
    );
}

// 10.
#[test]
fn cargo_owner_adds_and_removes() {
    says(
        "cargo owner --add alice --remove bob parser",
        "add `alice` to and remove `bob` from the owners of `parser`",
        Category::Send,
    );
}

// ------------------------------------------------------------------ the tables again

#[test]
fn options_whose_effect_shows() {
    // cargo's `-Z`: only the unstable flags whose effect is known.
    says(
        "cargo +nightly build -Z build-std",
        "build the project",
        Category::Other,
    );
    unknown("cargo +nightly build -Z frobnicate");
    unknown("cargo -Zscript tool.rs");
    // `cargo vendor --sync` reads more manifests.
    assert_eq!(
        files("cargo vendor -s other/Cargo.toml").read,
        ["/w/other/Cargo.toml"]
    );
    // rustfmt's `--backup` writes `.bk` files.
    unknown("cargo fmt -- --backup");
    // rustup: an install that also sets the default or an override.
    says(
        "rustup toolchain install nightly --default",
        "install the toolchain `nightly` and make it the default",
        Category::Fetch,
    );
    says(
        "rustup install nightly --override",
        "install the toolchain `nightly` and use it in the current folder",
        Category::Fetch,
    );
    says(
        "rustup doc --serve",
        "serve the Rust documentation",
        Category::Other,
    );
    // mise: another config, a system-wide install.
    says(
        "mise use -e ci node@24",
        "use `node@24` in mise.ci.toml",
        Category::Edit,
    );
    unknown("mise install --system node@24");
    // task: certificates are read, its caches written.
    assert_eq!(files("task --cacert ca.pem build").read, ["/w/ca.pem"]);
    assert_eq!(files("task --temp-dir tmp build").written, ["/w/tmp"]);
}

// ------------------------------------------------------------------ robustness

/// The commands in the Rust test files: string literals whose first word is one of the
/// tools.
fn test_commands() -> Vec<String> {
    let tools = [
        "cargo",
        "mbx",
        "rustup",
        "rustc",
        "make",
        "task",
        "mise",
        "cmake",
        "ninja",
        "wasm-bindgen",
        "wasm-opt",
        "mdbook",
        "tspin",
        "bacon",
        "MAKEFLAGS=-n",
    ];
    let mut out = Vec::new();
    for source in [
        include_str!("dev_rust.rs"),
        include_str!("dev_rust_review.rs"),
    ] {
        for part in source.split('"').skip(1).step_by(2) {
            let first = part.split(' ').next().unwrap_or("");
            if tools.contains(&first) {
                out.push(part.replace("\\\"", "\"").replace("\\\\", "\\"));
            }
        }
    }
    out
}

#[test]
fn every_word_prefix_never_panics() {
    let mut cmds = test_commands();
    assert!(cmds.len() > 300, "{}", cmds.len());
    // Each tool and each subcommand alone.
    for sub in [
        "cargo build",
        "cargo check",
        "cargo doc",
        "cargo rustc",
        "cargo rustdoc",
        "cargo test",
        "cargo bench",
        "cargo run",
        "cargo clippy",
        "cargo fmt",
        "cargo add",
        "cargo remove",
        "cargo update",
        "cargo install",
        "cargo uninstall",
        "cargo clean",
        "cargo publish",
        "cargo package",
        "cargo vendor",
        "cargo fetch",
        "cargo fix",
        "cargo generate-lockfile",
        "cargo login",
        "cargo logout",
        "cargo owner",
        "cargo yank",
        "cargo search",
        "cargo info",
        "cargo new",
        "cargo init",
        "cargo help",
        "cargo version",
        "cargo metadata",
        "cargo tree",
        "cargo locate-project",
        "cargo pkgid",
        "cargo verify-project",
        "cargo read-manifest",
        "cargo config",
        "cargo report",
        "cargo binstall",
        "cargo outdated",
        "cargo upgrade",
        "cargo set-version",
        "cargo install-update",
        "cargo about",
        "cargo miri",
        "cargo llvm-cov",
        "cargo nextest",
        "cargo insta",
        "cargo audit",
        "cargo deny",
        "cargo udeps",
        "cargo expand",
        "cargo machete",
        "mbx adopt",
        "mbx analyze",
        "mbx cache",
        "mbx clean",
        "mbx completion",
        "mbx doctor",
        "mbx edit",
        "mbx exec",
        "mbx explain",
        "mbx gc",
        "mbx prefetch",
        "mbx reserve",
        "mbx settings",
        "mbx setup",
        "mbx stats",
        "mbx tui",
        "mbx help",
        "rustup update",
        "rustup install",
        "rustup uninstall",
        "rustup toolchain",
        "rustup target",
        "rustup component",
        "rustup override",
        "rustup run",
        "rustup which",
        "rustup doc",
        "rustup self",
        "rustup set",
        "rustup show",
        "rustup check",
        "rustup default",
        "rustup completions",
        "rustup man",
        "mise run",
        "mise install",
        "mise use",
        "mise ls",
        "mise tasks",
        "mise trust",
        "mise upgrade",
        "mise prune",
        "mise exec",
        "mdbook build",
        "mdbook serve",
        "mdbook test",
        "mdbook init",
        "mdbook clean",
        "mdbook watch",
        "mdbook completions",
        "cmake --build",
    ] {
        cmds.push(sub.to_string());
    }
    for cmd in cmds {
        let words: Vec<&str> = cmd.split(' ').collect();
        for n in 1..=words.len() {
            common::exercise(&shlens::parse(&words[..n].join(" ")));
        }
    }
}

#[test]
fn files_the_plugins_read() {
    assert_eq!(
        files("cargo llvm-cov report --object bin/tool --lcov --output-path lcov.info").read,
        ["/w/bin/tool"]
    );
    assert_eq!(
        files("mdbook test -L deps guide").read,
        ["/w/guide", "/w/deps"]
    );
    assert_eq!(
        files("cargo about generate -c about.toml about.hbs").read,
        ["/w/about.hbs", "/w/about.toml"]
    );
}
