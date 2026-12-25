//! Regression tests for emptied build output folders (#24) and config file inputs (#25).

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

fn deleted_matching_paths(cmd: &str) -> Vec<String> {
    files(cmd)
        .deleted_matching
        .into_iter()
        .map(|m| m.resolved)
        .collect()
}

// ------------------------------------------------------------------ #24 emptied output folders

#[test]
fn mkdocs_build_empties_output_unless_dirty() {
    assert_eq!(
        phrase("mkdocs build -d site2"),
        "build the MkDocs site into site2 (emptied first)"
    );
    assert_eq!(category("mkdocs build -d site2"), Some(Category::Write));
    assert_eq!(files("mkdocs build -d site2").written, ["/w/site2"]);
    assert_eq!(
        deleted_matching_paths("mkdocs build -d site2"),
        ["/w/site2"]
    );

    assert_eq!(
        phrase("mkdocs build --dirty -d site2"),
        "build the MkDocs site into site2"
    );
    assert_eq!(files("mkdocs build --dirty -d site2").written, ["/w/site2"]);
    assert!(deleted_matching_paths("mkdocs build --dirty -d site2").is_empty());
}

#[test]
fn vite_build_empties_output_when_configured_or_inside_project() {
    assert_eq!(
        phrase("vite build --outDir ../out --emptyOutDir"),
        "build the Vite app into ../out (emptied first)"
    );
    assert_eq!(
        category("vite build --outDir ../out --emptyOutDir"),
        Some(Category::Write)
    );
    assert_eq!(
        files("vite build --outDir ../out --emptyOutDir").written,
        ["/out"]
    );
    assert_eq!(
        deleted_matching_paths("vite build --outDir ../out --emptyOutDir"),
        ["/out"]
    );

    // Outside project without --emptyOutDir: does not empty.
    assert_eq!(
        phrase("vite build --outDir ../out"),
        "build the Vite app into ../out"
    );
    assert!(deleted_matching_paths("vite build --outDir ../out").is_empty());

    // Inside project by default: empties.
    assert_eq!(
        phrase("vite build --outDir dist"),
        "build the Vite app into dist (emptied first)"
    );
    assert_eq!(
        deleted_matching_paths("vite build --outDir dist"),
        ["/w/dist"]
    );

    // Explicitly disabled with --no-emptyOutDir.
    assert_eq!(
        phrase("vite build --outDir dist --no-emptyOutDir"),
        "build the Vite app into dist"
    );
    assert!(deleted_matching_paths("vite build --outDir dist --no-emptyOutDir").is_empty());

    // Default vite build without --outDir: note only.
    assert_eq!(phrase("vite build"), "build the Vite app (emptied first)");
    assert!(deleted_matching_paths("vite build").is_empty());
}

#[test]
fn tsdown_and_tsup_emptied_outputs() {
    assert_eq!(
        phrase("tsdown src/index.ts -d out"),
        "bundle src/index.ts with tsdown into out (emptied first)"
    );
    assert_eq!(
        category("tsdown src/index.ts -d out"),
        Some(Category::Write)
    );
    assert_eq!(files("tsdown src/index.ts -d out").written, ["/w/out"]);
    assert_eq!(
        deleted_matching_paths("tsdown src/index.ts -d out"),
        ["/w/out"]
    );

    // tsdown --no-clean: does not empty.
    assert_eq!(
        phrase("tsdown src/index.ts -d out --no-clean"),
        "bundle src/index.ts with tsdown into out"
    );
    assert!(deleted_matching_paths("tsdown src/index.ts -d out --no-clean").is_empty());

    // tsdown without -d: note only (output folder may come from config).
    assert_eq!(
        phrase("tsdown"),
        "bundle the entries of the configuration with tsdown into dist (emptied first)"
    );
    assert!(deleted_matching_paths("tsdown").is_empty());

    // tsup --clean empties; without --clean it does not.
    assert_eq!(
        phrase("tsup a.ts --clean -d out"),
        "bundle a.ts with tsup into out (emptied first)"
    );
    assert_eq!(files("tsup a.ts --clean -d out").written, ["/w/out"]);
    assert_eq!(
        deleted_matching_paths("tsup a.ts --clean -d out"),
        ["/w/out"]
    );
    assert!(deleted_matching_paths("tsup a.ts -d out").is_empty());
}

#[test]
fn uv_and_poetry_build_clear_or_clean() {
    assert_eq!(
        phrase("uv build -o out --clear"),
        "build the package into out (emptied first)"
    );
    assert_eq!(category("uv build -o out --clear"), Some(Category::Write));
    assert_eq!(files("uv build -o out --clear").written, ["/w/out"]);
    assert_eq!(
        deleted_matching_paths("uv build -o out --clear"),
        ["/w/out"]
    );
    assert!(deleted_matching_paths("uv build -o out").is_empty());

    assert_eq!(
        phrase("poetry build --clean -o out"),
        "build the package with poetry into out (emptied first)"
    );
    assert_eq!(
        category("poetry build --clean -o out"),
        Some(Category::Write)
    );
    assert_eq!(files("poetry build --clean -o out").written, ["/w/out"]);
    assert_eq!(
        deleted_matching_paths("poetry build --clean -o out"),
        ["/w/out"]
    );
    assert!(deleted_matching_paths("poetry build -o out").is_empty());
}

// ------------------------------------------------------------------ #25 config file inputs

#[test]
fn knip_and_tsup_config_files_are_listed_as_read() {
    assert_eq!(files("knip -c conf/knip.json").read, ["/w/conf/knip.json"]);
    assert_eq!(
        files("knip --config conf/knip.json -t tsconfig.app.json").read,
        ["/w/conf/knip.json", "/w/tsconfig.app.json"]
    );
    assert_eq!(
        files("tsup --config conf/tsup.config.ts").read,
        ["/w/conf/tsup.config.ts"]
    );
    assert_eq!(
        files("tsdown -c conf/tsdown.config.ts").read,
        ["/w/conf/tsdown.config.ts"]
    );
}

// ------------------------------------------------------------------ review

#[test]
fn the_last_of_clean_and_dirty_counts() {
    let cmd = "mkdocs build --dirty --clean -d out";
    assert_eq!(
        phrase(cmd),
        "build the MkDocs site into out (emptied first)"
    );
    assert_eq!(deleted_matching_paths(cmd), ["/w/out"]);
    assert!(deleted_matching_paths("mkdocs build --clean --dirty -d out").is_empty());
    let cmd = "vite build --no-emptyOutDir --emptyOutDir --outDir ../out";
    assert_eq!(deleted_matching_paths(cmd), ["/out"]);
    let cmd = "vite build --emptyOutDir --no-emptyOutDir --outDir out";
    assert!(deleted_matching_paths(cmd).is_empty());
    assert_eq!(
        deleted_matching_paths("tsdown a.ts --no-clean --clean -d out"),
        ["/w/out"]
    );
}

/// They empty the folder as well.
#[test]
fn gh_deploy_pdm_and_no_write() {
    let cmd = "mkdocs gh-deploy -d out";
    assert_eq!(
        phrase(cmd),
        "build the MkDocs site into out (emptied first) and push it to GitHub Pages"
    );
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(deleted_matching_paths(cmd), ["/w/out"]);
    assert!(deleted_matching_paths("mkdocs gh-deploy --dirty -d out").is_empty());

    let cmd = "pdm build -d out";
    assert_eq!(
        phrase(cmd),
        "build the package with pdm into out (emptied first)"
    );
    assert_eq!(deleted_matching_paths(cmd), ["/w/out"]);
    assert!(deleted_matching_paths("pdm build --no-clean -d out").is_empty());

    let cmd = "tsdown a.ts --no-write -d out";
    assert_eq!(
        phrase(cmd),
        "bundle a.ts with tsdown without writing files, emptying out first"
    );
    assert_eq!(deleted_matching_paths(cmd), ["/w/out"]);
    assert!(files(cmd).written.is_empty());
}

/// vite reads `--outDir` relative to the project's folder, and empties it when it is
/// below that folder.
#[test]
fn which_folder_vite_empties() {
    let cmd = "vite build web --outDir out";
    assert_eq!(files(cmd).written, ["/w/web/out"]);
    assert_eq!(deleted_matching_paths(cmd), ["/w/web/out"]);
    let cmd = "vite build web --outDir ../out";
    assert_eq!(files(cmd).written, ["/w/out"]);
    assert!(deleted_matching_paths(cmd).is_empty());
    assert_eq!(
        deleted_matching_paths("vite build --outDir /w/dist"),
        ["/w/dist"]
    );
    for cmd in [
        "vite build --outDir .",
        "vite build --outDir ./",
        "vite build --outDir a/../../out",
        "vite build --outDir /srv/out",
        "vite build --outDir /w",
    ] {
        assert!(deleted_matching_paths(cmd).is_empty(), "{cmd}");
        assert!(!phrase(cmd).contains("emptied"), "{cmd}: {}", phrase(cmd));
    }
    // Not known where that is.
    for cmd in ["vite build --outDir \"$OUT\"", "vite build --outDir ~/out"] {
        assert!(deleted_matching_paths(cmd).is_empty(), "{cmd}");
        assert!(
            phrase(cmd).ends_with("(emptied first when it is inside the project)"),
            "{cmd}"
        );
    }
}

#[test]
fn knip_reads_its_configuration_in_the_folder_of_directory() {
    assert_eq!(
        files("knip -D web -c knip.json -t tsconfig.json").read,
        ["/w/web/knip.json", "/w/web/tsconfig.json"]
    );
}
