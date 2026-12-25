//! Project tools: copier, docs builders (mkdocs, mknodes, zensical), tombi, deptry, knip,
//! esbuild, dpkg-deb and tsx.

use shlens::{Category, Target};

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

fn none() -> shlens::Files {
    shlens::Files::default()
}

fn urls(cmd: &str) -> Vec<String> {
    step(cmd)
        .op
        .map(|o| {
            o.inputs
                .into_iter()
                .filter_map(|t| match t {
                    Target::Url { url } => Some(url),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn unknown(cmd: &str) {
    assert_eq!(category(cmd), None, "{cmd}: {}", phrase(cmd));
}

// ------------------------------------------------------------------ copier

#[test]
fn copier() {
    let cmd = "copier copy ../templates/lib demo -d project_name=demo --defaults";
    assert_eq!(
        phrase(cmd),
        "render the template ../templates/lib into demo"
    );
    assert_eq!(category(cmd), Some(Category::Write));
    let f = files(cmd);
    assert_eq!(f.read, ["/templates/lib"]);
    assert_eq!(f.written, ["/w/demo"]);
    // Trusted templates run their tasks, migrations and Jinja extensions.
    let cmd = "copier copy --trust --defaults --vcs-ref HEAD gh:acme/tpl out";
    assert_eq!(
        phrase(cmd),
        "render the template gh:acme/tpl into out, trusting its code"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(urls(cmd), ["gh:acme/tpl"]);
    assert_eq!(files(cmd).written, ["/w/out"]);
    assert_eq!(
        category("copier copy --UNSAFE -T ../tpl out"),
        Some(Category::RunCode)
    );
    let cmd = "copier copy --pretend ../tpl out";
    assert_eq!(
        phrase(cmd),
        "check what rendering the template ../tpl into out would do"
    );
    assert_eq!(category(cmd), Some(Category::Other));
    assert_eq!(files(cmd).written, Vec::<String>::new());
    let cmd = "copier update --defaults --skip-answered --conflict rej";
    assert_eq!(phrase(cmd), "update the current folder from its template");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(
        category("copier update --trust --defaults --skip-answered"),
        Some(Category::RunCode)
    );
    assert_eq!(
        phrase("copier update --trust -A sub"),
        "update sub from its template, trusting its code"
    );
    assert_eq!(files("copier update -A sub").written, ["/w/sub"]);
    assert_eq!(
        phrase("copier recopy -f sub"),
        "render sub again from its template"
    );
    assert_eq!(phrase("copier --help"), "show the help of `copier`");
    assert_eq!(
        phrase("copier copy --help"),
        "show the help of `copier copy`"
    );
    unknown("copier copy --frob ../tpl out");
    unknown("copier copy ../tpl");
    unknown("copier update a b");
    unknown("copier check-update");
}

// ------------------------------------------------------------------ docs builders

#[test]
fn mkdocs() {
    assert_eq!(
        phrase("mkdocs build"),
        "build the MkDocs site (emptied first)"
    );
    assert_eq!(category("mkdocs build"), Some(Category::Write));
    assert_eq!(files("mkdocs build"), none());
    let cmd = "mkdocs build --strict -d out";
    assert_eq!(
        phrase(cmd),
        "build the MkDocs site into out (strict, emptied first)"
    );
    assert_eq!(files(cmd).written, ["/w/out"]);
    // A site folder given with another config is relative to that config's folder.
    let cmd = "mkdocs build -f docs/mkdocs.yml -d out";
    assert_eq!(
        phrase(cmd),
        "build the MkDocs site of docs/mkdocs.yml into out (emptied first)"
    );
    assert_eq!(files(cmd).read, ["/w/docs/mkdocs.yml"]);
    assert_eq!(files(cmd).written, Vec::<String>::new());
    let cmd = "mkdocs serve -a 0.0.0.0:9000";
    assert_eq!(
        phrase(cmd),
        "start the MkDocs development server at 0.0.0.0:9000"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    let cmd = "mkdocs gh-deploy --force";
    assert_eq!(
        phrase(cmd),
        "build the MkDocs site (emptied first) and push it to GitHub Pages (force)"
    );
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(phrase("mkdocs new demo"), "create a MkDocs project in demo");
    assert_eq!(files("mkdocs new demo").written, ["/w/demo"]);
    unknown("mkdocs build --frob");
    unknown("mkdocs build extra");
    unknown("mkdocs deploy");
}

#[test]
fn mknodes_and_zensical() {
    assert_eq!(phrase("mknodes build"), "build the MkNodes site");
    assert_eq!(category("mknodes build"), Some(Category::Write));
    let cmd = "mknodes build -d site --strict";
    assert_eq!(phrase(cmd), "build the MkNodes site into site (strict)");
    assert_eq!(files(cmd).written, ["/w/site"]);
    assert_eq!(
        phrase("mkdocs-mknodes build --engine zensical"),
        "build the MkNodes site (engine `zensical`)"
    );
    let cmd = "mkdocs-mknodes generate --engine markdown --generated-dir gen";
    assert_eq!(
        phrase(cmd),
        "generate the MkNodes pages into gen (engine `markdown`)"
    );
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd).written, ["/w/gen"]);
    assert_eq!(
        phrase("mknodes serve"),
        "start the MkNodes development server"
    );
    assert_eq!(category("mknodes serve"), Some(Category::RunCode));
    // Options of an older version stay unknown.
    unknown("mknodes build -s cli_build:build -o site");

    assert_eq!(
        phrase("zensical build --strict"),
        "build the Zensical site (strict)"
    );
    assert_eq!(category("zensical build"), Some(Category::Write));
    assert_eq!(
        files("zensical build -f docs/zensical.toml").read,
        ["/w/docs/zensical.toml"]
    );
    assert_eq!(
        phrase("zensical serve"),
        "start the Zensical development server"
    );
    assert_eq!(category("zensical serve"), Some(Category::RunCode));
    assert_eq!(
        phrase("zensical new site"),
        "create a Zensical project in site"
    );
    assert_eq!(files("zensical new site").written, ["/w/site"]);
    assert_eq!(phrase("zensical --version"), "print the zensical version");
    unknown("zensical build --clean-all");
}

// ------------------------------------------------------------------ checkers

#[test]
fn tombi() {
    let cmd = "tombi format --check pyproject.toml";
    assert_eq!(
        phrase(cmd),
        "check the formatting of pyproject.toml with tombi"
    );
    assert_eq!(category(cmd), Some(Category::Other));
    assert_eq!(files(cmd).read, ["/w/pyproject.toml"]);
    assert_eq!(files(cmd).written, Vec::<String>::new());
    let cmd = "tombi format Cargo.toml";
    assert_eq!(phrase(cmd), "format Cargo.toml with tombi");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(files(cmd).written, ["/w/Cargo.toml"]);
    assert_eq!(
        phrase("tombi format"),
        "format the current folder with tombi"
    );
    assert_eq!(phrase("tombi lint a.toml"), "lint a.toml with tombi");
    assert_eq!(category("tombi lint a.toml"), Some(Category::Other));
    unknown("tombi format --diff a.toml");
    unknown("tombi format --frob a.toml");
    unknown("tombi lsp");
}

#[test]
fn deptry() {
    let cmd = "deptry src";
    assert_eq!(phrase(cmd), "check the dependencies of src with deptry");
    assert_eq!(category(cmd), Some(Category::Other));
    assert_eq!(files(cmd).read, ["/w/src"]);
    let cmd = "deptry . -o report.json --config pyproject.toml";
    assert_eq!(
        phrase(cmd),
        "check the dependencies of the current folder with deptry, writing the report to report.json"
    );
    assert_eq!(files(cmd).written, ["/w/report.json"]);
    assert_eq!(files(cmd).read, ["/w", "/w/pyproject.toml"]);
    assert_eq!(
        phrase("deptry -ddg dev,docs -i DEP002 src"),
        "check the dependencies of src with deptry"
    );
    unknown("deptry --frob src");
    unknown("deptry");
}

#[test]
fn knip() {
    let cmd = "knip";
    assert_eq!(
        phrase(cmd),
        "find unused files, dependencies and exports with knip"
    );
    assert_eq!(category(cmd), Some(Category::Other));
    assert_eq!(
        phrase("knip --include files,exports --reporter compact"),
        "find unused code with knip (`files,exports`)"
    );
    let cmd = "knip --fix --fix-type exports,types";
    assert_eq!(
        phrase(cmd),
        "remove unused code found by knip (`exports,types`)"
    );
    assert_eq!(category(cmd), Some(Category::Edit));
    let cmd = "knip --fix --allow-remove-files";
    assert_eq!(phrase(cmd), "remove unused code and files found by knip");
    assert_eq!(category(cmd), Some(Category::Delete));
    unknown("knip --frob");
    unknown("knip src");
}

// ------------------------------------------------------------------ builds

#[test]
fn esbuild() {
    let cmd = "esbuild src/app.ts --bundle --format=esm --minify --outfile=dist/app.js";
    assert_eq!(phrase(cmd), "bundle src/app.ts into dist/app.js (minified)");
    assert_eq!(category(cmd), Some(Category::Write));
    let f = files(cmd);
    assert_eq!(f.read, ["/w/src/app.ts"]);
    assert_eq!(f.written, ["/w/dist/app.js"]);
    let cmd = "esbuild src/a.ts src/b.ts --outdir=dist --tsconfig=tsconfig.build.json";
    assert_eq!(phrase(cmd), "transpile src/a.ts and src/b.ts into dist");
    assert_eq!(
        files(cmd).read,
        ["/w/src/a.ts", "/w/src/b.ts", "/w/tsconfig.build.json"]
    );
    assert_eq!(files(cmd).written, ["/w/dist"]);
    let cmd = "esbuild src/app.ts --bundle";
    assert_eq!(phrase(cmd), "bundle src/app.ts and print the result");
    assert_eq!(category(cmd), Some(Category::Transform));
    let cmd = "esbuild src/app.ts --bundle --servedir=www --serve=8000";
    assert_eq!(phrase(cmd), "serve the bundle of src/app.ts at 8000");
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(
        phrase("esbuild src/app.ts --bundle --outfile=out.js --watch"),
        "bundle src/app.ts into out.js (watch mode)"
    );
    unknown("esbuild src/app.ts --outfile dist/app.js");
    unknown("esbuild src/app.ts --frob=1");
    unknown("esbuild out=src/app.ts --outdir=dist");
}

#[test]
fn dpkg_deb() {
    let cmd = "dpkg-deb -I tool_1.0_amd64.deb";
    assert_eq!(
        phrase(cmd),
        "show the package information of tool_1.0_amd64.deb"
    );
    assert_eq!(category(cmd), Some(Category::Read));
    assert_eq!(files(cmd).read, ["/w/tool_1.0_amd64.deb"]);
    assert_eq!(
        phrase("dpkg-deb -c tool.deb"),
        "list the contents of tool.deb"
    );
    assert_eq!(
        phrase("dpkg-deb -f tool.deb Package Version"),
        "show the fields Package and Version of tool.deb"
    );
    let cmd = "dpkg-deb -x tool.deb out";
    assert_eq!(phrase(cmd), "extract tool.deb into out");
    assert_eq!(category(cmd), Some(Category::Archive));
    assert_eq!(files(cmd).read, ["/w/tool.deb"]);
    assert_eq!(files(cmd).written, ["/w/out"]);
    let cmd = "dpkg-deb -e tool.deb ctl";
    assert_eq!(
        phrase(cmd),
        "extract the control files of tool.deb into ctl"
    );
    let cmd = "dpkg-deb --root-owner-group -b pkgroot dist/tool.deb";
    assert_eq!(phrase(cmd), "build the package dist/tool.deb from pkgroot");
    assert_eq!(category(cmd), Some(Category::Archive));
    assert_eq!(files(cmd).read, ["/w/pkgroot"]);
    assert_eq!(files(cmd).written, ["/w/dist/tool.deb"]);
    // Without a name the file is named after the folder or the package: no target.
    assert_eq!(files("dpkg-deb -b pkgroot").written, Vec::<String>::new());
    unknown("dpkg-deb -x tool.deb");
    unknown("dpkg-deb -c -x tool.deb out");
    unknown("dpkg-deb --frob -c tool.deb");
}

#[test]
fn tsx() {
    let cmd = "tsx scripts/gen.ts --dry-run";
    assert_eq!(
        phrase(cmd),
        "run the TypeScript script scripts/gen.ts with `--dry-run`"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(files(cmd).read, ["/w/scripts/gen.ts"]);
    assert_eq!(
        phrase("tsx watch src/server.ts"),
        "run the TypeScript script src/server.ts in watch mode"
    );
    assert_eq!(
        phrase("tsx --tsconfig tsconfig.dev.json src/a.ts"),
        "run the TypeScript script src/a.ts"
    );
    // Inline code would need the parser to keep it as embedded code.
    unknown("tsx --inspect src/a.ts");
    unknown("tsx");
}

// ------------------------------------------------------------------ more tools

#[test]
fn poppler() {
    let cmd = "pdfinfo report.pdf";
    assert_eq!(phrase(cmd), "show the information of report.pdf");
    assert_eq!(category(cmd), Some(Category::Read));
    assert_eq!(files(cmd).read, ["/w/report.pdf"]);
    assert_eq!(
        phrase("pdfinfo -box report.pdf"),
        "show the information of report.pdf (page boxes)"
    );
    let cmd = "pdftotext -layout report.pdf -";
    assert_eq!(
        phrase(cmd),
        "print the text of report.pdf (keeping the layout)"
    );
    assert_eq!(category(cmd), Some(Category::Read));
    assert_eq!(files(cmd).written, Vec::<String>::new());
    let cmd = "pdftotext -f 2 -l 3 report.pdf out.txt";
    assert_eq!(
        phrase(cmd),
        "extract the text of report.pdf to out.txt (pages 2 to 3)"
    );
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd).written, ["/w/out.txt"]);
    // Without a name the text goes next to the PDF.
    let cmd = "pdftotext docs/report.pdf";
    assert_eq!(
        phrase(cmd),
        "extract the text of docs/report.pdf to docs/report.txt"
    );
    assert_eq!(files(cmd).written, ["/w/docs/report.txt"]);
    assert_eq!(files("pdftotext -bbox a.pdf").written, ["/w/a.html"]);
    let cmd = "pdftoppm -r 50 -png -f 2 -l 2 -singlefile a.pdf page";
    assert_eq!(phrase(cmd), "render page 2 of a.pdf to page.png");
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd).read, ["/w/a.pdf"]);
    assert_eq!(files(cmd).written, ["/w/page.png"]);
    let cmd = "pdftoppm -r 150 -png a.pdf out/p";
    assert_eq!(
        phrase(cmd),
        "render the pages of a.pdf to PNG images named out/p-…"
    );
    assert_eq!(files(cmd).written, Vec::<String>::new());
    unknown("pdftotext -frob a.pdf");
    unknown("pdftotext -f2 a.pdf");
    unknown("pdftoppm -png a.pdf");
    unknown("pdfinfo");
}

#[test]
fn rust_tools() {
    let cmd = "rustfmt --edition 2024 src/lib.rs";
    assert_eq!(phrase(cmd), "format src/lib.rs with rustfmt");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(files(cmd).written, ["/w/src/lib.rs"]);
    let cmd = "rustfmt --edition 2024 --check src/lib.rs";
    assert_eq!(
        phrase(cmd),
        "check the formatting of src/lib.rs with rustfmt"
    );
    assert_eq!(category(cmd), Some(Category::Other));
    assert_eq!(
        phrase("rustfmt --edition 2024 --check"),
        "check the formatting of stdin with rustfmt"
    );
    assert_eq!(
        phrase("rustfmt --emit stdout a.rs"),
        "print a.rs formatted with rustfmt"
    );
    assert_eq!(
        files("rustfmt --emit stdout a.rs").written,
        Vec::<String>::new()
    );
    unknown("rustfmt --frob a.rs");
    assert_eq!(phrase("rustc --version"), "print the rustc version");
    assert_eq!(phrase("rustc main.rs"), "compile main.rs into main");

    let cmd = "maturin develop --release -q";
    assert_eq!(
        phrase(cmd),
        "build the Python extension in release mode and install it into the virtual environment"
    );
    assert_eq!(category(cmd), Some(Category::Fetch));
    let cmd = "maturin build -q --release --out dist";
    assert_eq!(phrase(cmd), "build the wheels in release mode into dist");
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd).written, ["/w/dist"]);
    assert_eq!(category("maturin build --release"), Some(Category::Other));
    let cmd = "maturin sdist --out dist";
    assert_eq!(phrase(cmd), "build a source distribution into dist");
    assert_eq!(files(cmd).written, ["/w/dist"]);
    assert_eq!(phrase("maturin --version"), "print the maturin version");
    // `-i` takes several interpreters.
    assert_eq!(
        phrase("maturin build -i 3.13 3.14"),
        "build the wheels (Python `3.13` and `3.14`)"
    );
    assert_eq!(category("maturin publish"), Some(Category::Send));
}

// ------------------------------------------------------------------ review findings

#[test]
fn help_as_an_option_value_is_no_help() {
    // The value of an option, whatever it looks like: the command runs.
    assert_eq!(category("mkdocs gh-deploy -m --help"), Some(Category::Send));
    assert_eq!(
        category("copier copy --trust -r -h ../tpl out"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("pdftotext -opw -h a.pdf out.txt"),
        Some(Category::Write)
    );
    assert_eq!(
        files("pdftotext -opw -h a.pdf out.txt").written,
        ["/w/out.txt"]
    );
    assert_eq!(
        category("deptry --config --help src"),
        Some(Category::Other)
    );
    // rustc's `-o` takes the next word (getopts): the output is a file named `-h`.
    assert_eq!(phrase("rustc -o -h main.rs"), "compile main.rs into -h");
    // rustc reads `--help` after the input too.
    assert_eq!(phrase("rustc main.rs --help"), "show the help of `rustc`");
    // Help among the options still is help.
    assert_eq!(
        phrase("mkdocs build --help"),
        "show the help of `mkdocs build`"
    );
    assert_eq!(
        phrase("mkdocs gh-deploy --force -h"),
        "show the help of `mkdocs gh-deploy`"
    );
    assert_eq!(phrase("pdftotext -h"), "show the help of `pdftotext`");
    assert_eq!(phrase("copier copy -h"), "show the help of `copier copy`");
    assert_eq!(phrase("rustc --help"), "show the help of `rustc`");
    assert_eq!(phrase("tsx --help"), "show the help of `tsx`");
    assert_eq!(
        category("tsx scripts/gen.ts --help"),
        Some(Category::RunCode)
    );
}

#[test]
fn implied_fixes_and_writes() {
    // `--fix-type` and `--allow-remove-files` turn on fixing.
    assert_eq!(category("knip --fix-type exports"), Some(Category::Edit));
    assert_eq!(
        phrase("knip --fix-type exports"),
        "remove unused code found by knip (`exports`)"
    );
    assert_eq!(
        category("knip --fix-type files --allow-remove-files"),
        Some(Category::Delete)
    );
    assert_eq!(
        category("knip --allow-remove-files"),
        Some(Category::Delete)
    );
    // Files are removed only when `files` is among the fixed types.
    assert_eq!(
        category("knip --fix --fix-type exports --allow-remove-files"),
        Some(Category::Edit)
    );
    // A trusted template runs its Jinja extensions also in a dry run.
    let cmd = "copier copy --pretend --trust ../tpl out";
    assert_eq!(
        phrase(cmd),
        "check what rendering the template ../tpl into out would do, trusting its code"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
    assert_eq!(files(cmd).written, Vec::<String>::new());
    // deptry's report is a file it writes.
    assert_eq!(category("deptry -o report.json src"), Some(Category::Write));
    // esbuild's metafile and mangle cache are files, also when the bundle is printed.
    let cmd = "esbuild src/app.ts --bundle --metafile=meta.json";
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(
        phrase(cmd),
        "bundle src/app.ts and print the result, writing the metafile to meta.json"
    );
    assert_eq!(files(cmd).written, ["/w/meta.json"]);
    let cmd = "esbuild src/app.ts --mangle-props=_$ --mangle-cache=cache.json";
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(files(cmd).read, ["/w/src/app.ts", "/w/cache.json"]);
    assert_eq!(files(cmd).written, ["/w/cache.json"]);
}

#[test]
fn rustfmt_toolchain_and_stdin() {
    let cmd = "rustfmt +nightly src/lib.rs";
    assert_eq!(phrase(cmd), "format src/lib.rs with rustfmt");
    assert_eq!(files(cmd).read, ["/w/src/lib.rs"]);
    assert_eq!(files(cmd).written, ["/w/src/lib.rs"]);
    assert_eq!(category("rustfmt +nightly"), Some(Category::Transform));
    assert_eq!(files("rustfmt +nightly").written, Vec::<String>::new());
    // Only the first word selects a toolchain.
    unknown("rustfmt src/lib.rs +nightly");
}

#[test]
fn short_options_with_an_equals_sign() {
    // click and getopt keep the `=` in the value (`-d=site` is the folder `=site`).
    unknown("mkdocs build -d=site");
    unknown("deptry -o=report.json src");
    unknown("deptry -o= report.json src");
    unknown("dpkg-deb -Z=xz -b pkg out.deb");
}

#[test]
fn tombi_stdin() {
    let cmd = "tombi format -";
    assert_eq!(phrase(cmd), "format the input with tombi");
    assert_eq!(category(cmd), Some(Category::Transform));
    assert_eq!(files(cmd), none());
    assert_eq!(
        phrase("tombi format --check -"),
        "check the formatting of the input with tombi"
    );
    assert_eq!(category("tombi format --check -"), Some(Category::Other));
    assert_eq!(phrase("tombi lint -"), "lint the input with tombi");
}
