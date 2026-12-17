//! Strictness regression tests for the custom-parsed handlers audited for issue #1:
//! `find`, `awk` / `gawk` / `mawk` / `nawk`, `echo`, `gh`, `media` (`ffmpeg`, `ffprobe`,
//! ImageMagick), `browser` (`playwright-cli`), and `tools` (`copier`, docs builders,
//! `tombi`, `deptry`, `knip`, `esbuild`, `dpkg-deb`, `tsx`, poppler, `rustfmt`).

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
    let s = shlens::parse(cmd).steps().pop().expect("a step");
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

// ------------------------------------------------------------------ 1. find

#[test]
fn find_file_writing_actions() {
    for cmd in [
        "find src -name '*.rs' -fprint out.txt",
        "find src -name '*.rs' -fprint0 out.txt",
        "find src -name '*.rs' -fls out.txt",
        "find src -name '*.rs' -fprintf out.txt '%p\\n'",
    ] {
        assert_eq!(category(cmd), Some(Category::Write), "{cmd}");
        assert_eq!(files(cmd).written, ["/w/out.txt"], "{cmd}");
        assert_eq!(files(cmd).read, ["/w/src"], "{cmd}");
    }
    // `-delete` combined with `-fprint` stays unknown (a `Delete` step can't separate
    // deleted targets from written files in `outputs`).
    unknown("find build -name '*.o' -fprint removed.txt -delete");
    // Output of `-fprint` is not a stdout path list for `xargs`.
    let flow = shlens::parse("find src -name '*.rs' -fprint out.txt | xargs rm");
    assert!(flow.files().deleted_matching.is_empty());
}

#[test]
fn find_files0_from_and_global_options() {
    let cmd = "find -files0-from list.txt -name '*.rs'";
    assert_eq!(category(cmd), Some(Category::Find));
    assert_eq!(files(cmd).read, ["/w/list.txt"]);
    assert_eq!(
        phrase(cmd),
        "find `*.rs` files under the files listed in list.txt"
    );
    // `-files0-from` with explicit start paths is invalid in GNU find.
    unknown("find src -files0-from list.txt");
    // Valid global options and `--`.
    assert_eq!(
        phrase("find -H -L -O2 -D stat -- src -type f -name '*.rs'"),
        "find `*.rs` files under src"
    );
    assert_eq!(phrase("find --help"), "show the help of `find`");
    assert_eq!(phrase("find -version"), "print the find version");
    assert_eq!(
        phrase("find . -maxdepth 0 --help"),
        "show the help of `find`"
    );
}

#[test]
fn find_unknown_malformed_and_dynamic_words() {
    // Unknown predicates, missing arguments, unbalanced parens, stray words.
    unknown("find . -bogus");
    unknown("find . -name");
    unknown("find . -fprintf out.txt");
    unknown("find . -fprint");
    unknown("find . -D");
    unknown("find . -O");
    unknown("find . -name '*.py' extra");
    unknown("find . \\( -name '*.py'");
    unknown("find . -name '*.py' \\)");
    unknown("find . !");
    // Dynamic or splittable words that could smuggle `-delete` or `-exec`.
    unknown("find . $EXPR");
    unknown("find $EXPR");
    unknown("find * -name '*.py'");
    unknown("find {.,-delete}");
    unknown("find . -$ACTION");
    unknown("find . -name {a,b}");
    unknown("find . -name *.py");
    unknown("find . -name '*.py' $EXTRA");
    // `xargs` appends arbitrary tokens to `find`.
    unknown("echo -delete | xargs find .");
}

#[test]
fn find_negation_and_or_delete() {
    // Negated `-type d` must not claim to find folders, and must not leak negation into
    // later predicates.
    let cmd = "find src ! -type d -name '*.rs'";
    assert_eq!(phrase(cmd), "find `*.rs` files under src");
    // Negated `-empty` must not claim `(empty)`.
    let cmd = "find src ! -empty";
    assert!(!phrase(cmd).contains("empty"), "{}", phrase(cmd));
    // `find . -name '*.py' -o -delete` deletes everything NOT matching `*.py`: never claim
    // it only deletes `*.py`.
    let cmd = "find build -name '*.keep' -o -delete";
    assert_eq!(category(cmd), Some(Category::Delete));
    assert_eq!(phrase(cmd), "delete build (with everything inside)");
    assert_eq!(files(cmd).deleted, ["/w/build"]);
    // `-prune -o -name '*.tmp' -delete` still keeps the filter and skipped path.
    let cmd = "find . -path './keep' -prune -o -name '*.tmp' -delete";
    assert_eq!(category(cmd), Some(Category::Delete));
    assert!(phrase(cmd).contains("`*.tmp`"), "{}", phrase(cmd));
    assert!(phrase(cmd).contains("skipping `./keep`"), "{}", phrase(cmd));
}

#[test]
fn find_exec_variants_and_multiple_execs() {
    // Multiple `-exec` actions: both commands are parsed as inner steps.
    let flow = shlens::parse(r"find . -name '*.tmp' -exec echo {} \; -exec rm {} \;");
    let phrases: Vec<String> = flow.steps().into_iter().map(|s| s.phrase).collect();
    assert_eq!(phrases.len(), 3, "{phrases:?}");
    assert!(phrases[2].starts_with("delete"), "{phrases:?}");

    // `-execdir` / `-okdir` run in each matched file's folder, not `find`'s cwd: a relative
    // path other than `{}` must not be falsely resolved to `find`'s cwd.
    let f = shlens::parse_with(
        r"find sub -name '*.tmp' -execdir rm side.txt \;",
        Some("/w"),
    )
    .files();
    assert!(
        !f.deleted.contains(&"/w/side.txt".to_string())
            && !f.deleted.contains(&"/w/sub/side.txt".to_string()),
        "{f:?}"
    );
    assert!(f.deleted.contains(&"side.txt".to_string()), "{f:?}");

    // `-ok` and `-okdir` only allow `;`, never `+`.
    unknown("find . -name '*.tmp' -ok rm {} +");
    unknown("find . -name '*.tmp' -okdir rm {} +");
    // `-exec ... +` requires `{}` right before `+`.
    unknown("find . -name '*.tmp' -exec rm {} extra +");
    // Unterminated `-exec` stays unknown and marks flow incomplete.
    let flow = shlens::parse("find . -name '*.tmp' -exec rm {}");
    assert!(!flow.complete);
    assert!(flow.steps()[0].op.is_none());
    // `-exec` as the argument to `-name` is NOT an exec action.
    let flow = shlens::parse("find . -name -exec");
    assert_eq!(flow.steps().len(), 1);
    assert_eq!(
        flow.steps()[0].phrase,
        "find `-exec` files under the current folder"
    );
}

// ------------------------------------------------------------------ 2. awk

#[test]
fn awk_strict_options_and_in_place() {
    // Valid options across awk, gawk, mawk, nawk.
    assert_eq!(
        phrase("gawk -F: -v x=1 '{print $1}' /etc/passwd"),
        "extract column 1 of /etc/passwd (split on `:`)"
    );
    assert_eq!(
        phrase("nawk -F, '{print $2}' data.csv"),
        "extract column 2 of data.csv (split on `,`)"
    );
    assert_eq!(
        phrase("gawk -e '{print $1}' data.txt"),
        "extract column 1 of data.txt"
    );
    assert_eq!(phrase("gawk --help"), "show the help of `gawk`");
    assert_eq!(phrase("awk --version"), "print the awk version");
    // `-i inplace` (in-place file editing!), `-i`/`--include`, `-l`/`--load`, `-E`/`--exec`,
    // file-writing `-o`/`-p`/`-d`, `-D`, `-W`, and unknown flags stay unknown.
    unknown("gawk -i inplace '{sub(/a/,\"b\")}1' notes.txt");
    unknown("gawk --include=inplace '{sub(/a/,\"b\")}1' notes.txt");
    unknown("gawk -l filefuncs '{print}' notes.txt");
    unknown("gawk -E prog.awk notes.txt");
    unknown("gawk -o out.awk '{print}' notes.txt");
    unknown("gawk -p prof.out '{print}' notes.txt");
    unknown("gawk -d vars.out '{print}' notes.txt");
    unknown("gawk -D '{print}' notes.txt");
    unknown("mawk -W exec prog.awk notes.txt");
    unknown("awk --frobnicate '{print $1}' notes.txt");
    unknown("awk -F");
    unknown("awk -v");
    // `-f FILE`: uninspected script on disk → RunCode, reading both script and data.
    let cmd = "awk -f script.awk data.txt";
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(files(cmd).read, ["/w/script.awk", "/w/data.txt"]);
    // Variable assignments after the script are not input files, while `foo-bar=1` is.
    assert_eq!(files("awk '{print $1}' x=1 data.txt").read, ["/w/data.txt"]);
    assert_eq!(files("awk '{print $1}' a-b=1").read, ["/w/a-b=1"]);
    // `xargs awk` with no script could pass an arbitrary script.
    unknown("echo '{system(\"id\")}' | xargs awk");
}

#[test]
fn awk_unsafe_inline_scripts_refused() {
    // External command execution, pipes, file redirects, `@include`/`@load`, `getline <`.
    unknown(r#"awk 'BEGIN { system("rm -rf /") }'"#);
    unknown(r#"awk '{ print $1 > "out.txt" }' data.txt"#);
    unknown(r#"awk '{ print $1 >> "out.txt" }' data.txt"#);
    unknown(r#"awk '{ printf "%s\n", $1 > "out.txt" }' data.txt"#);
    unknown(r#"awk '{ printf("%s\n", $1) > "out.txt" }' data.txt"#);
    unknown(r#"awk '{ print ($1 > 0) > "out.txt" }' data.txt"#);
    unknown(r#"awk '{ print $1 | "sh" }' data.txt"#);
    unknown(r#"awk '{ print $1 |& "sh" }' data.txt"#);
    unknown(r#"awk 'BEGIN { "date" | getline d; print d }'"#);
    unknown(r#"awk '{ getline line < "/etc/passwd"; print line }'"#);
    unknown(r#"awk 'BEGIN { while ((getline line < "/etc/passwd") > 0) print line }'"#);
    unknown(r#"gawk '@include "inplace" { sub(/a/, "b") } 1' data.txt"#);
    unknown(r#"gawk 'BEGIN { f = "system"; @f("id") }'"#);
    unknown(r#"gawk -e '{print $1}' -e '{system("id")}' data.txt"#);
    // Division before `print > file` must not confuse regex scanning.
    unknown(r#"awk '{ a = $1 / 2; print a > "out.txt" }' data.txt"#);
    // Dynamic / splittable inline script could hide side effects.
    unknown(r#"awk "$SCRIPT" data.txt"#);
    unknown(r#"awk "{print $COL}" data.txt"#);
    // Safe comparisons, logical OR, strings, comments, regexes still work!
    assert_eq!(
        category("awk 'NR>1 {s+=$2} END {print s}' data.txt"),
        Some(Category::Transform)
    );
    assert_eq!(
        category(r#"awk '{ if ($1 > 10 || $2 >= 5) print ($1 > $2 ? $1 : $2) }' data.txt"#),
        Some(Category::Transform)
    );
    assert_eq!(
        category(r#"awk '/a>b/ { print "x > y", $1 / 2 }' data.txt"#),
        Some(Category::Transform)
    );
}

// ------------------------------------------------------------------ 3. echo

#[test]
fn echo_flags_and_edge_cases() {
    // `-n` alone prints nothing, not an empty line.
    assert_eq!(phrase("echo -n"), "print nothing");
    assert_eq!(phrase("echo -ne"), "print nothing");
    assert_eq!(phrase("echo -nE"), "print nothing");
    assert_eq!(phrase("echo -e"), "print an empty line");
    assert_eq!(phrase("echo"), "print an empty line");
    assert_eq!(phrase("echo -n > out.txt"), "write nothing to out.txt");
    assert_eq!(files("echo -n > out.txt").written, ["/w/out.txt"]);
    // Clusters of `n`, `e`, `E` in any order; invalid cluster stops option parsing.
    assert_eq!(phrase("echo -eE hi"), "print `hi`");
    assert_eq!(phrase("echo -nE -e hi"), "print `hi`");
    assert_eq!(phrase("echo -nx hi"), "print `-nx hi`");
    assert_eq!(phrase("echo -- hi"), "print `-- hi`");
    // Bash builtin `echo --help` prints `--help`; `/bin/echo --help` shows help.
    assert_eq!(phrase("echo --help"), "print `--help`");
    assert_eq!(phrase("command echo --help"), "print `--help`");
    assert_eq!(phrase("/bin/echo --help"), "show the help of `echo`");
    assert_eq!(phrase("/bin/echo --version"), "print the echo version");
    assert_eq!(phrase("/bin/echo --help extra"), "print `--help extra`");
    // `xargs` appends inputs even with `-n`.
    let flow = shlens::parse("echo a | xargs echo -n");
    assert_eq!(flow.steps()[1].phrase, "join the input into one line");
}

// ------------------------------------------------------------------ 4. gh

#[test]
fn gh_strict_options() {
    // Unknown options on any subcommand must stay unknown.
    unknown("gh pr view --bogus 12");
    unknown("gh pr view -z 12");
    unknown("gh pr merge 12 --frobnicate");
    unknown("gh api --unknown /repos/a/b");
    unknown("gh issue list --bogus");
    unknown("gh pr view --bogus --help");
    unknown("gh pr --bogus view 12");
    unknown("gh pr --bogus --help");
    unknown("gh --version --bogus");
    // Missing values, invalid booleans, dynamic or splittable option words/values.
    unknown("gh pr view -R");
    unknown("gh pr create --dry-run=maybe -t x");
    unknown("gh pr view -$FLAGS 12");
    unknown("gh pr view -R {a/b,c/d} 12");
    // Last `--help` / `--dry-run` wins.
    assert_eq!(
        phrase("gh pr view --help --help=false 12"),
        "show pull request 12"
    );
    assert_eq!(
        category("gh pr create --dry-run --dry-run=false -t Ship"),
        Some(Category::Send)
    );
}

// ------------------------------------------------------------------ 5. media

#[test]
fn media_strictness() {
    // `ffprobe -o` writes a file!
    let cmd = "ffprobe -v error -of json -show_format -o info.json video.mp4";
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd).read, ["/w/video.mp4"]);
    assert_eq!(files(cmd).written, ["/w/info.json"]);
    // `-report`, `-vstats`, `-pass`, `-passlogfile`, `-f tee` write unaccounted files.
    unknown("ffprobe -report video.mp4");
    unknown("ffmpeg -report -i in.mp4 out.mp4");
    unknown("ffmpeg -vstats -i in.mp4 out.mp4");
    unknown("ffmpeg -i in.mp4 -pass 1 -f null -");
    unknown("ffmpeg -i in.mp4 -passlogfile p -f null -");
    unknown("ffmpeg -i in.mp4 -f tee 'a.mp4|b.mp4'");
    // Named side outputs are tracked as writes even with `-f null -`.
    let cmd = "ffmpeg -i in.mp4 -f null - -vstats_file stats.log";
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd).written, ["/w/stats.log"]);
    let cmd = "ffmpeg -i in.mp4 -sdp_file out.sdp -f null -";
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd).written, ["/w/out.sdp"]);
    // Dynamic/splittable option words & values, missing option values, xargs.
    unknown("ffmpeg -$OPT -i in.mp4 out.mp4");
    unknown("ffmpeg -i *.mp4 out.mp4");
    unknown("ffmpeg -i in.mp4 -c:v");
    unknown("echo out.mp4 | xargs ffmpeg -i in.mp4");
    // ImageMagick: missing option values, splittable output, `@file`, dynamic flags.
    unknown("magick in.png -set colorspace");
    unknown("magick in.png -resize");
    unknown("magick -$OPT in.png out.png");
    unknown("magick in.png {a,b}.png");
    unknown("magick in.png *.png");
    unknown("montage a.png {b,c}.png");
    unknown("magick @list.txt out.png");
    // `-write png:mid.png` strips the format prefix on the written target.
    assert_eq!(
        files("magick in.png -write png:mid.png out.png").written,
        ["/w/mid.png", "/w/out.png"]
    );
}

// ------------------------------------------------------------------ 6. browser

#[test]
fn browser_strictness() {
    // `--help` / `--version` can be turned off again.
    assert_eq!(
        category("playwright-cli --help --no-help open https://example.com"),
        Some(Category::Fetch)
    );
    assert_eq!(
        category("playwright-cli --help false open https://example.com"),
        Some(Category::Fetch)
    );
    assert_eq!(
        category("playwright-cli --version --no-version open https://example.com"),
        Some(Category::Fetch)
    );
    // `--dry-run --no-dry-run` installs for real.
    assert_eq!(
        category("playwright-cli install-browser --dry-run --no-dry-run chromium"),
        Some(Category::Fetch)
    );
    // Dynamic/splittable option names, values, and xargs.
    unknown("playwright-cli --{headed,persistent} open https://example.com");
    unknown("playwright-cli screenshot --filename {a,b}.png");
    unknown("playwright-cli $CMD https://example.com");
    unknown("echo https://example.com | xargs playwright-cli open");
}

// ------------------------------------------------------------------ 7. tools

#[test]
fn tools_strictness() {
    // Poppler: splittable option values or operands can overwrite files.
    unknown("pdftotext -f {1,2} report.pdf");
    unknown("pdftotext *.pdf");
    unknown("pdftoppm -png *.pdf out");
    unknown("pdfinfo *.pdf");
    unknown("echo out.txt | xargs pdftotext report.pdf");
    // `tsx`: missing `--tsconfig` value, `--tsconfig=FILE` input tracking, flags after `-e`.
    unknown("tsx --test --tsconfig");
    unknown("tsx -e 'console.log(1)' --import ./evil.js");
    unknown("tsx -e {a,b}");
    assert_eq!(
        files("tsx --tsconfig=tsconfig.dev.json src/a.ts").read,
        ["/w/src/a.ts", "/w/tsconfig.dev.json"]
    );
    // `esbuild`: splittable option values, `--inject` input tracking, xargs.
    unknown("esbuild src/app.ts --outfile={a,b}.js");
    unknown("esbuild src/app.ts --{bundle,serve}");
    assert_eq!(
        files("esbuild src/app.ts --bundle --inject:polyfill.js --outfile=dist/app.js").read,
        ["/w/src/app.ts", "/w/polyfill.js"]
    );
    // `rustfmt`: `--backup` writes `.bk` files; dynamic `--emit` stays unknown.
    let cmd = "rustfmt --backup src/lib.rs";
    assert_eq!(files(cmd).written, ["/w/src/lib.rs", "/w/src/lib.rs.bk"]);
    assert!(phrase(cmd).contains("keeping backups"), "{}", phrase(cmd));
    unknown("rustfmt --emit=$MODE src/lib.rs");
    // Splittable option values and operands in copier, mkdocs, dpkg-deb, tombi.
    unknown("mkdocs build -d {a,b}");
    unknown("copier copy {a,b} out");
    unknown("dpkg-deb -x *.deb out");
    unknown("tombi format a.toml -");
    unknown("echo --trust | xargs copier copy ../tpl out");
}
