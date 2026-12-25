//! Regression tests for `npm pack` (#28) and small description/category fixes (#29).

use shlens::{Category, Files, parse_with};

fn step(cmd: &str) -> shlens::Step {
    let steps = parse_with(cmd, Some("/w")).steps();
    assert_eq!(steps.len(), 1, "expected one step for {cmd:?}");
    steps.into_iter().next().unwrap()
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn files(cmd: &str) -> Files {
    parse_with(cmd, Some("/w")).files()
}

fn unknown(cmd: &str) {
    assert!(
        category(cmd).is_none(),
        "expected {cmd:?} to be unknown, got {:?} ({})",
        category(cmd),
        phrase(cmd)
    );
}

// ------------------------------------------------------------------ #28 npm pack

#[test]
fn npm_pack_remote_package_and_local_outputs() {
    assert_eq!(category("npm pack left-pad"), Some(Category::Fetch));
    assert_eq!(
        phrase("npm pack left-pad"),
        "download the package `left-pad` as a .tgz file"
    );
    assert_eq!(files("npm pack left-pad").written, ["/w/*.tgz"]);

    assert_eq!(
        phrase("npm pack left-pad --pack-destination out"),
        "download the package `left-pad` as a .tgz file into out"
    );
    assert_eq!(
        files("npm pack left-pad --pack-destination out").written,
        ["/w/out"]
    );

    // Local package runs prepack/prepare scripts unless --ignore-scripts is given.
    assert_eq!(category("npm pack"), Some(Category::Archive));
    assert_eq!(
        phrase("npm pack"),
        "pack the package (running package scripts)"
    );
    assert_eq!(files("npm pack").written, ["/w/*.tgz"]);

    assert_eq!(phrase("npm pack --ignore-scripts"), "pack the package");
    assert_eq!(
        phrase("npm pack --pack-destination out"),
        "pack the package into out (running package scripts)"
    );
    assert_eq!(files("npm pack --pack-destination out").written, ["/w/out"]);
    assert_eq!(
        phrase("npm pack --dry-run"),
        "check what packing the package (running package scripts) would do"
    );
    assert!(files("npm pack --dry-run").written.is_empty());
}

// ------------------------------------------------------------------ #29 small wrong descriptions

#[test]
fn fnm_uninstall_does_not_delete_whole_fnm_dir() {
    let f = files("fnm --fnm-dir /srv/fnm uninstall 20");
    assert!(
        f.deleted.is_empty(),
        "expected /srv/fnm not to be deleted wholesale, got {:?}",
        f.deleted
    );
    assert_eq!(f.deleted_matching.len(), 1);
    assert_eq!(f.deleted_matching[0].resolved, "/srv/fnm/node-versions");
    assert_eq!(f.deleted_matching[0].patterns, ["v20*"]);
}

#[test]
fn jupyter_lab_subcommands_are_not_opened_as_files() {
    assert_eq!(category("jupyter lab clean"), Some(Category::Delete));
    assert_eq!(
        phrase("jupyter lab clean"),
        "delete the JupyterLab staging folder"
    );
    assert!(files("jupyter lab clean").read.is_empty());

    assert_eq!(category("jupyter lab clean --all"), Some(Category::Delete));
    assert_eq!(
        phrase("jupyter lab clean --all"),
        "delete the JupyterLab application folder"
    );

    assert_eq!(category("jupyter lab build"), Some(Category::Write));
    assert_eq!(
        phrase("jupyter lab build"),
        "build the JupyterLab application"
    );
    assert!(files("jupyter lab build").read.is_empty());

    // Other jupyter lab subcommands stay unknown.
    unknown("jupyter lab paths");
    unknown("jupyter lab extension");
    unknown("jupyter lab workspace");

    // Plain `jupyter lab` and paths still work.
    assert_eq!(phrase("jupyter lab"), "start JupyterLab");
    assert_eq!(category("jupyter lab"), Some(Category::RunCode));
}

#[test]
fn pnpm_env_use_global_does_not_repeat_globally() {
    assert_eq!(
        phrase("pnpm env use --global 20"),
        "install and use Node.js 20 globally"
    );
}

#[test]
fn systemctl_start_job_mode_isolate_matches_isolate() {
    assert_eq!(
        phrase("systemctl start rescue.target --job-mode=isolate"),
        "switch to the target `rescue.target`"
    );
    assert_eq!(
        phrase("systemctl start rescue.target --job-mode isolate"),
        "switch to the target `rescue.target`"
    );
}

#[test]
fn uv_uninstall_commands_are_delete() {
    assert_eq!(category("uv tool uninstall x"), Some(Category::Delete));
    assert_eq!(category("uv tool uninstall --all"), Some(Category::Delete));
    assert_eq!(category("uv pip uninstall x"), Some(Category::Delete));
}
