//! Values with a language of their own: settings of ruff, filters of ffmpeg, formats of
//! tmux, expressions of xan, and options that say where a cache or a package is. What they
//! change, delete, write or run is said, or the command is unknown.

use shlens::Files;
use shlens::ir::Category;

fn steps(cmd: &str) -> Vec<(Option<Category>, String)> {
    shlens::parse(cmd)
        .steps()
        .into_iter()
        .map(|s| (s.op.map(|o| o.category), s.phrase))
        .collect()
}

/// The last step.
fn last(cmd: &str) -> (Option<Category>, String) {
    steps(cmd).pop().expect("a step")
}

fn files(cmd: &str) -> Files {
    shlens::parse(cmd).files()
}

#[track_caller]
fn unknown(cmd: &str) {
    let (category, phrase) = last(cmd);
    assert_eq!(category, None, "{cmd}: {phrase}");
    assert!(phrase.starts_with("run `"), "{cmd}: {phrase}");
}

#[track_caller]
fn is(cmd: &str, category: Category, phrase: &str) {
    assert_eq!(last(cmd), (Some(category), phrase.to_string()), "{cmd}");
}

#[test]
fn the_source_of_a_package_is_in_the_phrase() {
    for (cmd, phrase) in [
        (
            "uv tool install --from git+https://host.example/x ruff",
            "install the tool `ruff` from `git+https://host.example/x`",
        ),
        (
            "uv tool install --from 'ruff>=0.16' ruff",
            "install the tool `ruff`",
        ),
        (
            "uv tool install ruff --with other --with-editable ./p",
            "install the tool `ruff`, with `other` and the package in ./p",
        ),
        (
            "cargo add serde --git https://host.example/x --branch b",
            "add `serde` from https://host.example/x (branch `b`) to the dependencies",
        ),
        (
            "cargo add serde --path ../x",
            "add `serde` from ../x to the dependencies",
        ),
        ("cargo add serde", "add `serde` to the dependencies"),
    ] {
        assert_eq!(last(cmd).1, phrase, "{cmd}");
    }
}

#[test]
fn tmux_formats_that_run_a_command_are_unknown() {
    for cmd in [
        "tmux display-message -p '#(rm x)'",
        "tmux display-message -p \"$F\"",
        "tmux list-panes -a -F '#(rm x)'",
        "tmux list-panes -f '#(rm x)'",
        "tmux list-windows -F '#{x}#(rm x)'",
        "tmux list-sessions -F '###(rm x)'",
        "tmux new-window -c '#(rm x)'",
    ] {
        unknown(cmd);
    }
    assert_eq!(
        last("tmux display-message -p '#S'").0,
        Some(Category::Print)
    );
    assert_eq!(
        last("tmux list-panes -F '#{pane_id} ##(x)'").0,
        Some(Category::Find)
    );
}

#[test]
fn ruff_settings_that_fix() {
    for cmd in [
        "ruff check --config 'fix = true' src",
        "ruff --config 'fix-only=true' check src",
        "uvx ruff check --config fix=true src",
    ] {
        assert_eq!(last(cmd).0, Some(Category::Edit), "{cmd}");
        assert_eq!(files(cmd).written, ["src"], "{cmd}");
    }
    assert_eq!(
        last("ruff check --config 'fix = true' --config 'unsafe-fixes = true' src").1,
        "lint and fix src with ruff (unsafe fixes too)"
    );
    for cmd in [
        "ruff check --config 'fix = true' --no-fix src",
        "ruff check --config 'fix = true' --config 'fix = false' src",
        "ruff check --config 'line-length = 100' src",
        "ruff check --config ruff.toml src",
    ] {
        is(cmd, Category::Other, "lint src with ruff");
    }
    unknown("ruff check --config \"$SETTING\" src");
    assert_eq!(
        files("RUFF_OUTPUT_FILE=/srv/x ruff check").written,
        ["/srv/x"]
    );
}

#[test]
fn a_cache_folder_that_is_named_is_deleted() {
    for cmd in [
        "uv --cache-dir /srv/x cache clean",
        "uv cache clean --cache-dir=/srv/x",
        "UV_CACHE_DIR=/srv/x uv cache clean",
        "PRE_COMMIT_HOME=/srv/x pre-commit clean",
        "PREK_HOME=/srv/x prek cache clean",
        "DENO_DIR=/srv/x deno clean",
        "coverage erase --data-file=/srv/x",
        "COVERAGE_FILE=/srv/x coverage erase",
    ] {
        assert_eq!(files(cmd).deleted, ["/srv/x"], "{cmd}");
        assert!(files(cmd).read.is_empty(), "{cmd}");
        assert!(last(cmd).1.contains("/srv/x"), "{cmd}");
    }
    assert_eq!(
        files("npm cache clean --force --cache /srv/x").deleted,
        ["/srv/x/_cacache"]
    );
    for (cmd, phrase) in [
        ("uv cache clean", "clear the uv cache"),
        ("npm cache clean --force", "delete the npm cache"),
        ("pre-commit clean", "clear the pre-commit cache"),
    ] {
        is(cmd, Category::Delete, phrase);
    }
    // Not the whole folder.
    assert!(files("uv cache prune --cache-dir /srv/x").deleted != ["/srv/x"]);
}

#[test]
fn files_ffmpeg_writes_besides() {
    for (cmd, written) in [
        (
            "ffmpeg -i a.mp4 -vf metadata=print:file=/srv/x -f null -",
            &["/srv/x"][..],
        ),
        (
            "ffmpeg -i a.mp4 -vf \"metadata=add:key=k:value='a,b;c',metadata=print:file='/srv/x y'\" -f null -",
            &["/srv/x y"],
        ),
        (
            "ffmpeg -i a.mp4 -i b.mp4 -lavfi psnr=/srv/x -f null -",
            &["/srv/x"],
        ),
        (
            "ffmpeg -i a.mp4 -i b.mp4 -lavfi '[0:v][1:v]libvmaf=log_path=/srv/x[o]' -f null -",
            &["/srv/x"],
        ),
        ("ffmpeg -y -i a.mp4 -psnr b.mp4", &["b.mp4"]),
        ("ffmpeg -i a.mp4 file:/srv/b.mp4", &["/srv/b.mp4"]),
        (
            "ffmpeg -i a.mp4 -hls_segment_filename /srv/x%d.ts out.m3u8",
            &["/srv/x%d.ts", "out.m3u8"],
        ),
        (
            "FFREPORT=file=/srv/x:level=32 ffmpeg -i a.mp4 b.mp4",
            &["/srv/x", "b.mp4"],
        ),
    ] {
        let mut got = files(cmd).written;
        got.sort();
        assert_eq!(got, written, "{cmd}");
        assert!(!last(cmd).1.contains("discard"), "{cmd}");
    }
    for cmd in [
        "ffmpeg -i a.mp4 -vf \"$F\" b.mp4",
        "ffmpeg -i a.mp4 -vf weird=somefile=x b.mp4",
        "ffmpeg -i a.mp4 -af ladspa=file=./x b.mp4",
        "ffmpeg -i a.mp4 -x264-params stats=/srv/x b.mp4",
        "ffmpeg -i a.mp4 -filter_complex_script g -f null -",
        "ffmpeg -i a.mp4 'tee:a.mp4|b.mp4'",
        "FFREPORT=level=32 ffmpeg -i a.mp4 b.mp4",
    ] {
        unknown(cmd);
    }
}

#[test]
fn everyday_filters_change_nothing() {
    for filter in [
        "-vf scale=640:-1",
        "-vf 'fps=10,scale=320:-1:flags=lanczos'",
        "-vf \"scale=$W:-1\"",
        "-vf \"select='eq(n,0)',drawtext=text='a: b':x=(w-tw)/2\"",
        "-filter_complex '[0:v][0:a]concat=n=1:v=1:a=1[v][a]' -map '[v]'",
    ] {
        is(
            &format!("ffmpeg -i a.mp4 {filter} b.mp4"),
            Category::Write,
            "convert a.mp4 to b.mp4",
        );
    }
    is(
        "ffmpeg -i a.mp4 -af volumedetect -f null -",
        Category::Other,
        "decode a.mp4 and discard the output",
    );
}

#[test]
fn images_that_are_commands_are_unknown() {
    for cmd in [
        "convert '|x' out.png",
        "identify '|x'",
        "convert 'png:|x' out.png",
        "convert msl:x.msl out.png",
        "identify ephemeral:a.png",
    ] {
        unknown(cmd);
    }
}

#[test]
fn files_of_xan_expressions() {
    let f = files("xan eval 'write(\"x\", \"/srv/a\")'");
    assert_eq!(f.written, ["/srv/a"]);
    let f = files("xan eval 'copy(\"a\", \"/srv/b\")'");
    assert_eq!(
        (f.read, f.written),
        (vec!["a".into()], vec!["/srv/b".into()])
    );
    let f = files("xan eval 'move(\"a\", \"/srv/b\")'");
    assert_eq!(
        (f.deleted, f.written),
        (vec!["a".into()], vec!["/srv/b".into()])
    );
    // Not known, but something is written.
    assert_eq!(
        files("xan map 'write(x, name ++ \".txt\")' f.csv")
            .written
            .len(),
        1
    );
    assert!(files("xan map 'add(x, 1)' f.csv").written.is_empty());
}

#[test]
fn media_from_an_address_is_fetched() {
    for (cmd, phrase) in [
        (
            "identify https://host.example/a.png",
            "fetch and show the image details of https://host.example/a.png",
        ),
        (
            "ffprobe https://host.example/a.mp4",
            "fetch and show the media information of https://host.example/a.mp4",
        ),
    ] {
        is(cmd, Category::Fetch, phrase);
        assert!(files(cmd).read.is_empty(), "{cmd}");
    }
    is(
        "convert https://host.example/a.png b.png",
        Category::Write,
        "convert https://host.example/a.png to b.png",
    );
}
