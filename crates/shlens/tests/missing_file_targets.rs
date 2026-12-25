//! Regression tests for known written files (#26) and default current-folder / project
//! targets (#27).

use shlens::{Category, Files, parse_with};

fn phrase(cmd: &str) -> String {
    let steps = parse_with(cmd, Some("/w")).steps();
    assert_eq!(steps.len(), 1, "expected one step for {cmd:?}");
    steps[0].phrase.clone()
}

fn category(cmd: &str) -> Option<Category> {
    let steps = parse_with(cmd, Some("/w")).steps();
    assert_eq!(steps.len(), 1, "expected one step for {cmd:?}");
    steps[0].op.as_ref().map(|o| o.category)
}

fn files(cmd: &str) -> Files {
    parse_with(cmd, Some("/w")).files()
}

// ------------------------------------------------------------------ #26 known written files

#[test]
fn qsv_validate_with_schema_lists_output_files() {
    let cmd = "qsv validate f.csv schema.json";
    assert_eq!(category(cmd), Some(Category::Write));
    assert!(
        phrase(cmd).contains("f.csv.valid"),
        "unexpected phrase: {}",
        phrase(cmd)
    );
    let f = files(cmd);
    assert_eq!(f.read, ["/w/f.csv", "/w/schema.json"]);
    assert_eq!(
        f.written,
        [
            "/w/f.csv.valid",
            "/w/f.csv.invalid",
            "/w/f.csv.validation-errors.tsv",
        ]
    );

    // Without a schema it stays Query with no written files.
    assert_eq!(category("qsv validate f.csv"), Some(Category::Query));
    assert!(files("qsv validate f.csv").written.is_empty());
}

#[test]
fn pdftoppm_lists_output_glob() {
    let cmd = "pdftoppm -png a.pdf out/p";
    assert_eq!(category(cmd), Some(Category::Write));
    let f = files(cmd);
    assert_eq!(f.read, ["/w/a.pdf"]);
    assert_eq!(f.written, ["/w/out/p-*.png"]);
}

#[test]
fn mogrify_format_lists_converted_outputs() {
    let cmd = "mogrify -format jpg img/*.png";
    assert_eq!(category(cmd), Some(Category::Write));
    let f = files(cmd);
    assert_eq!(f.read, ["/w/img/*.png"]);
    assert_eq!(f.written, ["/w/img/*.jpg"]);

    assert_eq!(files("mogrify -format webp a.png").written, ["/w/a.webp"]);
}

#[test]
fn jupyter_nbconvert_lists_converted_output_files() {
    let cmd = "jupyter nbconvert --to html a.ipynb";
    assert_eq!(category(cmd), Some(Category::Write));
    let f = files(cmd);
    assert_eq!(f.read, ["/w/a.ipynb"]);
    assert_eq!(f.written, ["/w/a.html"]);

    assert_eq!(
        files("jupyter nbconvert --to markdown sub/notes.ipynb").written,
        ["/w/sub/notes.md"]
    );
    assert_eq!(
        files("jupyter nbconvert --to pdf a.ipynb").written,
        ["/w/a.pdf"]
    );
    // --output-dir still lists the output directory.
    assert_eq!(
        files("jupyter nbconvert --to html --output-dir out a.ipynb").written,
        ["/w/out"]
    );
    // --stdout does not list a file.
    assert!(
        files("jupyter nbconvert --to html --stdout a.ipynb")
            .written
            .is_empty()
    );
}

// ------------------------------------------------------------------ #27 default current-folder targets

#[test]
fn formatters_and_linters_without_paths_target_current_folder() {
    for cmd in [
        "ruff format",
        "ruff check --fix",
        "eslint --fix",
        "oxlint --fix",
        "biome format --write",
        "oxfmt",
        "deno fmt",
    ] {
        let f = files(cmd);
        assert_eq!(f.read, ["/w"], "expected read [/w] for {cmd}");
        assert_eq!(f.written, ["/w"], "expected written [/w] for {cmd}");
    }

    // Read-only checks read the current folder without writing it.
    for cmd in ["ruff check", "eslint", "deno fmt --check"] {
        let f = files(cmd);
        assert_eq!(f.read, ["/w"], "expected read [/w] for {cmd}");
        assert!(f.written.is_empty(), "expected no written for {cmd}");
    }

    // With `cd sub && ruff format`: resolves against sub.
    let f = files("cd sub && ruff format");
    assert_eq!(f.read, ["/w/sub"]);
    assert_eq!(f.written, ["/w/sub"]);
}

#[test]
fn cargo_edit_and_clean_commands_list_project_and_target_dir() {
    for cmd in [
        "cargo fmt",
        "cargo fix",
        "cargo clippy --fix",
        "cargo machete --fix",
    ] {
        let f = files(cmd);
        assert_eq!(f.read, ["/w"], "expected read [/w] for {cmd}");
        assert_eq!(f.written, ["/w"], "expected written [/w] for {cmd}");
    }

    // Read-only cargo fmt --check / cargo machete read the folder without writing.
    assert_eq!(files("cargo fmt --check").read, ["/w"]);
    assert!(files("cargo fmt --check").written.is_empty());
    assert_eq!(files("cargo machete").read, ["/w"]);
    assert!(files("cargo machete").written.is_empty());

    // cargo clean deletes `target`; partial clean uses deleted_matching.
    assert_eq!(files("cargo clean").deleted, ["/w/target"]);
    assert!(files("cargo clean").deleted_matching.is_empty());

    let partial = files("cargo clean --release");
    assert!(partial.deleted.is_empty());
    assert_eq!(partial.deleted_matching.len(), 1);
    assert_eq!(partial.deleted_matching[0].resolved, "/w/target");

    let by_pkg = files("cargo clean -p parser");
    assert!(by_pkg.deleted.is_empty());
    assert_eq!(by_pkg.deleted_matching.len(), 1);
    assert_eq!(by_pkg.deleted_matching[0].resolved, "/w/target");

    let doc = files("cargo clean --doc");
    assert!(doc.deleted.is_empty());
    assert_eq!(doc.deleted_matching.len(), 1);
    assert_eq!(doc.deleted_matching[0].resolved, "/w/target");

    // Dry run deletes nothing.
    let dry = files("cargo clean --dry-run");
    assert!(dry.deleted.is_empty());
    assert!(dry.deleted_matching.is_empty());
}

// ------------------------------------------------------------------ review

/// The files after `--` go to rustfmt with the crates' own files.
#[test]
fn cargo_fmt_with_files_still_formats_the_project() {
    let f = files("cargo fmt -- src/lib.rs");
    assert_eq!(f.read, ["/w", "/w/src/lib.rs"]);
    assert_eq!(f.written, ["/w", "/w/src/lib.rs"]);
}

#[test]
fn cargo_clean_of_another_project_or_the_workspace() {
    let cmd = "cargo clean --manifest-path web/Cargo.toml";
    assert_eq!(files(cmd).deleted, ["/w/web/target"]);
    assert_eq!(
        files("cargo clean --manifest-path Cargo.toml").deleted,
        ["/w/target"]
    );
    // The artifacts of the workspace's packages, not those of the dependencies.
    let f = files("cargo clean --workspace");
    assert!(f.deleted.is_empty());
    assert_eq!(f.deleted_matching[0].resolved, "/w/target");
}

/// A wrong name is worse than none.
#[test]
fn written_names_are_the_ones_the_tool_writes() {
    let written = |cmd: &str| files(cmd).written;
    assert_eq!(
        written("jupyter nbconvert --to slides a.ipynb"),
        ["/w/a.slides.html"]
    );
    assert_eq!(
        written("jupyter nbconvert --to html \"$D/a.ipynb\""),
        ["$D/a.html"]
    );
    for cmd in [
        "jupyter nbconvert a.ipynb",
        "jupyter nbconvert --to notebook --nbformat 3 a.ipynb",
        "jupyter nbconvert --to html \"$F\"",
        "mogrify -format jpg \"$F\"",
    ] {
        assert!(written(cmd).is_empty(), "{cmd}: {:?}", written(cmd));
    }
    assert_eq!(written("mogrify -format jpg \"$F.png\""), ["$F.jpg"]);
    assert_eq!(
        written("qsv validate --valid-output ok.csv f.csv schema.json"),
        [
            "/w/f.csv.valid",
            "/w/f.csv.invalid",
            "/w/f.csv.validation-errors.tsv",
            "/w/ok.csv"
        ]
    );
}

#[test]
fn pyright_reads_the_project_it_is_given() {
    assert_eq!(files("pyright -p web").read, ["/w/web"]);
    assert_eq!(files("pyright").read, ["/w"]);
}
