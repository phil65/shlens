//! The JavaScript and TypeScript tools read their options from the tools' own option
//! tables, with the parser each uses: a value option's value is never a test filter, a
//! file or a package, an option they don't know leaves the command unknown, and options
//! that change what is written, installed or where it runs are read.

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

#[track_caller]
fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

fn read(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().read
}

fn written(cmd: &str) -> Vec<String> {
    shlens::parse(cmd).files().written
}

// ------------------------------------------------------------------ test runners

#[test]
fn vitest_reads_its_options_as_cac_does() {
    // `[value]` options take the next word when it is no option.
    assert_eq!(
        phrase("vitest run -u src/a"),
        "run the tests, updating the snapshots"
    );
    assert_eq!(
        phrase("vitest run src/a -u"),
        "run the tests in src/a, updating the snapshots"
    );
    // kebab-case names are the camel-case ones.
    assert_eq!(
        phrase("vitest run --test-name-pattern login"),
        "run the tests matching `login`"
    );
    assert_eq!(
        phrase("vitest run -t=login"),
        "run the tests matching `login`"
    );
    // The command is the first operand, after options.
    assert_eq!(
        phrase("vitest --reporter dot run src"),
        "run the tests in src"
    );
    assert_eq!(phrase("vitest --no-isolate run"), "run the tests");
    assert_eq!(
        phrase("vitest run --coverage"),
        "run the tests, with coverage"
    );
    assert_eq!(
        phrase("vitest run --coverage.enabled=false"),
        "run the tests"
    );
    // mri reads `-ta` as `-t -a`.
    unknown("vitest run -ta");
    unknown("vitest run --frobnicate src");
    unknown("vitest run --no-frobnicate");
    unknown("vitest run -t");
    // A required value that looks like an option: cac refuses it.
    unknown("vitest run --reporter --run");
    assert_eq!(phrase("vitest list src"), "list the tests in src");
    assert_eq!(
        phrase("vitest list --filesOnly src"),
        "list the test files in src"
    );
    // `list`'s own options.
    unknown("vitest run --filesOnly");
    assert_eq!(
        written("vitest run --reporter junit --outputFile report.xml"),
        ["report.xml"]
    );
    assert_eq!(read("vitest run -c vitest.e2e.ts"), ["vitest.e2e.ts"]);
    // Not a test run.
    unknown("vitest run --clearCache");
    unknown("vitest init browser");
}

#[test]
fn jest_reads_its_options_as_yargs_does() {
    // Array options take every word up to the next option.
    assert_eq!(
        phrase("jest --testPathIgnorePatterns e2e src"),
        "run the tests"
    );
    assert_eq!(
        phrase("jest --testPathIgnorePatterns e2e -- src"),
        "run the tests in src"
    );
    assert_eq!(
        phrase("jest --test-name-pattern login src"),
        "run the tests in src matching `login`"
    );
    assert_eq!(
        phrase("jest -u src"),
        "run the tests in src, updating the snapshots"
    );
    assert_eq!(
        phrase("jest --findRelatedTests src/a.ts"),
        "run the tests related to src/a.ts"
    );
    assert_eq!(phrase("jest --ci=false src"), "run the tests in src");
    assert_eq!(phrase("jest --listTests"), "list the tests");
    assert_eq!(written("jest --json --outputFile out.json"), ["out.json"]);
    unknown("jest --frobnicate src");
}

#[test]
fn bun_test_reads_bun_options() {
    assert_eq!(phrase("bun test --timeout 500 src"), "run the tests in src");
    assert_eq!(
        phrase("bun test -u src"),
        "run the tests in src, updating the snapshots"
    );
    assert_eq!(
        phrase("bun test --preload ./setup.ts src"),
        "run the tests in src"
    );
    // `--bail` takes its value only attached.
    assert_eq!(phrase("bun test --bail 3"), "run the tests in 3");
    assert_eq!(
        written("bun test --reporter junit --reporter-outfile junit.xml"),
        ["junit.xml"]
    );
}

#[test]
fn playwright_reads_its_options_as_commander_does() {
    // `--project <name...>` takes every word up to the next option.
    assert_eq!(
        phrase("playwright test --project chromium firefox"),
        "run the Playwright tests, projects `chromium` and `firefox`"
    );
    assert_eq!(
        phrase("playwright test --project=chromium e2e"),
        "run the Playwright tests in e2e, project `chromium`"
    );
    assert_eq!(
        phrase("playwright test --update-snapshots=changed e2e"),
        "run the Playwright tests in e2e, updating the snapshots"
    );
    assert_eq!(written("playwright test --output out e2e"), ["out"]);
    assert_eq!(
        phrase("playwright test --list"),
        "list the Playwright tests"
    );
    unknown("playwright test --frobnicate e2e");
    assert_eq!(
        phrase("playwright install --with-deps chromium"),
        "install the Playwright browser `chromium` and their system dependencies"
    );
    assert_eq!(
        phrase("playwright install-deps"),
        "install the system dependencies of the Playwright browsers"
    );
    assert_eq!(
        phrase("playwright install --dry-run"),
        "check what installing the Playwright browsers would do"
    );
    assert_eq!(
        category("playwright install --dry-run"),
        Some(Category::Other)
    );
    assert_eq!(
        phrase("playwright codegen -o tests/login.spec.ts localhost:3000"),
        "record browser actions on `localhost:3000` as Playwright code into tests/login.spec.ts"
    );
    assert_eq!(
        written("playwright codegen -o tests/login.spec.ts"),
        ["tests/login.spec.ts"]
    );
    assert_eq!(
        phrase("playwright uninstall"),
        "remove the Playwright browsers"
    );
    assert_eq!(
        phrase("playwright show-report build/report"),
        "show the Playwright test report build/report"
    );
}

// ------------------------------------------------------------------ lint, format, types

#[test]
fn formatters_and_linters_read_their_tables() {
    assert_eq!(
        phrase("prettier -l src"),
        "check the formatting of src with prettier"
    );
    assert_eq!(
        phrase("prettier --no-semi -w src"),
        "format src with prettier"
    );
    unknown("prettier --frobnicate src");
    unknown("prettier --stdin-filepath x.ts");
    assert_eq!(phrase("eslint --fix-dry-run src"), "lint src with eslint");
    assert_eq!(written("eslint -o report.txt src"), ["report.txt"]);
    assert_eq!(
        phrase("eslint --no-ignore --ext .ts src"),
        "lint src with eslint"
    );
    unknown("eslint --init");
    unknown("eslint --frobnicate src");
    assert_eq!(phrase("oxlint -D correctness src"), "lint src with oxlint");
    assert_eq!(phrase("oxlint -Dcorrectness src"), "lint src with oxlint");
    assert_eq!(
        read("oxlint -c .oxlintrc.json src"),
        ["src", ".oxlintrc.json"]
    );
    assert_eq!(phrase("oxlint --rules"), "list the oxlint rules");
    unknown("oxlint --frobnicate src");
    assert_eq!(phrase("oxfmt --threads 2 src"), "format src with oxfmt");
    assert_eq!(phrase("oxfmt --no-ignore=vcs src"), "format src with oxfmt");
    unknown("oxfmt --init");
    assert_eq!(
        phrase("oxfmt --migrate=prettier"),
        "migrate the prettier configuration into .oxfmtrc.json"
    );
    assert_eq!(written("oxfmt --migrate prettier"), [".oxfmtrc.json"]);
    unknown("oxfmt --frobnicate src");
}

#[test]
fn biome_reads_each_command_s_table() {
    assert_eq!(
        phrase("biome check --line-width 100 src"),
        "check src with biome"
    );
    assert_eq!(
        phrase("biome lint --only correctness/noUnusedVariables --write src"),
        "lint and fix src with biome"
    );
    // A formatter option `biome lint` doesn't have.
    unknown("biome lint --line-width 100 src");
    unknown("biome check --frobnicate src");
    // Files git names: not the operands.
    unknown("biome check --staged");
    assert_eq!(phrase("biome init"), "create biome.json");
    assert_eq!(written("biome init --jsonc"), ["biome.jsonc"]);
    assert_eq!(
        phrase("biome migrate --write"),
        "migrate the biome configuration"
    );
    assert_eq!(category("biome migrate --write"), Some(Category::Edit));
    assert_eq!(
        phrase("biome migrate prettier"),
        "check what migrating the prettier settings into the biome configuration would change"
    );
    assert_eq!(
        phrase("biome format --help"),
        "show the help of `biome format`"
    );
}

#[test]
fn typescript_reads_its_options_as_tsc_does() {
    // Names in any case, one dash or two.
    assert_eq!(
        phrase("tsc --noemit -p tsconfig.app.json"),
        "type-check the project tsconfig.app.json with tsc"
    );
    assert_eq!(phrase("tsc -noEmit"), "type-check the project with tsc");
    // A boolean takes a following `true` / `false`.
    assert_eq!(phrase("tsc --noEmit false"), "compile the project with tsc");
    assert_eq!(
        phrase("tsc --outDir build src/index.ts"),
        "compile src/index.ts with tsc into build"
    );
    assert_eq!(written("tsc --outDir build"), ["build"]);
    assert!(written("tsc --noEmit --outDir build").is_empty());
    assert_eq!(
        phrase("tsgo --noEmit --watch"),
        "type-check the project with tsgo in watch mode"
    );
    // `--build` has options of its own: `-v` is `--verbose`.
    assert_eq!(phrase("tsc -b -v"), "build the project with tsc");
    assert_eq!(
        phrase("tsc -b packages/a packages/b"),
        "build the projects packages/a and packages/b with tsc"
    );
    assert_eq!(
        phrase("tsc -b --clean"),
        "delete the build outputs of the project"
    );
    assert_eq!(category("tsc -b --clean"), Some(Category::Delete));
    unknown("tsc --frobnicate");
    // A response file holds options shlens can't see.
    unknown("tsc @args.txt");
    assert_eq!(
        phrase("tsc --showConfig -p tsconfig.app.json"),
        "print the TypeScript configuration of the project tsconfig.app.json"
    );
    assert_eq!(
        phrase("tsgo --listFilesOnly"),
        "list the files of the project"
    );
}

#[test]
fn next_reads_each_command_s_table() {
    assert_eq!(phrase("next build web"), "build the Next.js app in web");
    assert_eq!(
        phrase("next dev -p 3001"),
        "start the Next.js development server"
    );
    assert_eq!(
        phrase("next dev web --turbopack"),
        "start the Next.js development server of the app in web"
    );
    unknown("next build --frobnicate");
    unknown("next build a b");
    assert_eq!(
        phrase("next lint --dir src --dir lib --fix"),
        "lint and fix src and lib with next"
    );
}
