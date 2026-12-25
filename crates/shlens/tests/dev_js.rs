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
        "run the tests in src, loading `./setup.ts` first"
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

// ------------------------------------------------------------------ package managers

#[test]
fn npm_reads_its_options_as_nopt_does() {
    // Every configuration key, anywhere; shorthands cluster (`-gD`).
    assert_eq!(
        phrase("npm i -gD zod"),
        "install `zod` as a dev dependency globally"
    );
    assert_eq!(
        phrase("npm install zod --save-dev"),
        "install `zod` as a dev dependency"
    );
    assert_eq!(
        phrase("npm install --registry https://r.example zod"),
        "install `zod`"
    );
    // A switch takes a following `true` / `false`.
    assert_eq!(phrase("npm install --dry-run false zod"), "install `zod`");
    assert_eq!(
        phrase("npm install --dry-run zod"),
        "check what installing `zod` would do"
    );
    // A value option takes the next word even when it looks like an option: unknown.
    unknown("npm --prefix --dry-run install zod");
    // Abbreviations (which nopt resolves) and keys npm doesn't have.
    unknown("npm install --save-d zod");
    unknown("npm install --frobnicate zod");
    // Where it works.
    assert_eq!(
        phrase("npm run build -ws"),
        "run the package script `build` in every workspace package"
    );
    assert_eq!(
        phrase("npm install -w web -w api zod"),
        "install `zod` in the workspaces `web` and `api`"
    );
    assert_eq!(
        phrase("npm ci --prefix web"),
        "install the dependencies from the lockfile in web"
    );
}

#[test]
fn npm_commands() {
    assert_eq!(
        phrase("npm version minor --no-git-tag-version"),
        "bump the package version (minor)"
    );
    assert_eq!(
        phrase("npm version minor"),
        "bump the package version (minor), with a git commit and tag"
    );
    assert_eq!(
        phrase("npm init vite web"),
        "run the project initializer `create-vite` with `web`"
    );
    assert_eq!(category("npm init vite web"), Some(Category::RunCode));
    assert_eq!(
        phrase("npm create @acme/app"),
        "run the project initializer `@acme/create-app`"
    );
    assert_eq!(
        phrase("npm pkg set scripts.lint=eslint"),
        "set `scripts.lint=eslint` in package.json"
    );
    assert_eq!(written("npm pkg set scripts.lint=eslint"), ["package.json"]);
    assert_eq!(
        phrase("npm config set fund false"),
        "set `fund=false` in the npm configuration"
    );
    assert_eq!(category("npm config set fund false"), Some(Category::Edit));
    assert_eq!(
        phrase("npm config get registry"),
        "print `registry` from the npm configuration"
    );
    assert_eq!(phrase("npm cache clean --force"), "delete the npm cache");
    assert_eq!(phrase("npm ls zod"), "list the installed versions of `zod`");
    assert_eq!(phrase("npm ls -g"), "list the global packages");
    assert_eq!(phrase("npm why zod"), "explain why `zod` is installed");
    assert_eq!(
        phrase("npm link"),
        "link the package into the global packages"
    );
    assert_eq!(
        phrase("npm search zod"),
        "search the npm registry for `zod`"
    );
    assert_eq!(category("npm whoami"), Some(Category::Fetch));
    assert_eq!(category("npm login"), Some(Category::Send));
    assert_eq!(
        category("npm dist-tag add zod@1.2.3 next"),
        Some(Category::Send)
    );
    assert_eq!(
        category("npm deprecate zod@1 'use 2'"),
        Some(Category::Send)
    );
    assert_eq!(category("npm unpublish zod@1.0.0"), Some(Category::Send));
    assert_eq!(
        phrase("npm audit fix"),
        "update the dependencies with known vulnerabilities"
    );
    assert_eq!(
        phrase("npm prune"),
        "remove the packages that are no dependencies from node_modules"
    );
    assert_eq!(phrase("npm rebuild"), "rebuild the installed packages");
    assert_eq!(written("npm shrinkwrap"), ["npm-shrinkwrap.json"]);
    assert_eq!(
        phrase("npm pack --pack-destination dist"),
        "pack the package into dist (running package scripts)"
    );
    assert_eq!(
        phrase("npm install-test"),
        "install the dependencies and run the package script `test`"
    );
    // A shell string, an editor, a shell.
    unknown("npm exec -c 'eslint .'");
    unknown("npm edit zod");
    unknown("npm explore zod");
}

#[test]
fn pnpm_commands_and_options() {
    assert_eq!(
        phrase("pnpm --filter web build"),
        "run the package script `build` in the workspace packages matching `web`"
    );
    assert_eq!(
        phrase("pnpm -r test"),
        "run the package script `test` in every workspace package"
    );
    // After a script's name the options are the script's.
    assert_eq!(
        phrase("pnpm run build --watch"),
        "run the package script `build` with `--watch`"
    );
    assert_eq!(
        phrase("pnpm add -D --save-exact vitest"),
        "install `vitest` as a dev dependency"
    );
    assert_eq!(phrase("pnpm why zod"), "explain why `zod` is installed");
    assert_eq!(phrase("pnpm ls"), "list the installed packages");
    assert_eq!(
        phrase("pnpm store prune"),
        "remove unreferenced packages from the pnpm store"
    );
    assert_eq!(category("pnpm store prune"), Some(Category::Delete));
    assert_eq!(phrase("pnpm update zod"), "update `zod`");
    assert_eq!(
        phrase("pnpm remove zod"),
        "remove `zod` from the dependencies"
    );
    assert_eq!(written("pnpm import"), ["pnpm-lock.yaml"]);
    assert_eq!(phrase("pnpm rebuild"), "rebuild the installed packages");
    assert_eq!(
        phrase("pnpm patch-commit build/patched"),
        "save the changes in build/patched as a patch of the package"
    );
    assert_eq!(written("pnpm deploy --filter api build/api"), ["build/api"]);
    assert_eq!(
        phrase("pnpm create vite"),
        "run the project initializer `create-vite`"
    );
    assert_eq!(phrase("pnpm self-update"), "update pnpm");
    unknown("pnpm add --frobnicate zod");
}

#[test]
fn yarn_commands_of_both_lines() {
    assert_eq!(
        phrase("yarn workspace web add zod"),
        "install `zod` in the workspace `web`"
    );
    assert_eq!(
        phrase("yarn workspaces foreach -A run build"),
        "run the package script `build` in every workspace"
    );
    assert_eq!(
        phrase("yarn set version stable"),
        "switch the project to yarn stable"
    );
    assert_eq!(category("yarn npm publish"), Some(Category::Send));
    assert_eq!(
        phrase("yarn npm publish --dry-run"),
        "check what publishing the package would do"
    );
    assert_eq!(phrase("yarn up zod"), "update `zod`");
    assert_eq!(phrase("yarn cache clean"), "delete the yarn cache");
    // yarn 2+: no commit.
    assert_eq!(
        phrase("yarn version patch"),
        "bump the package version (patch)"
    );
    unknown("yarn add --frobnicate zod");
}

#[test]
fn bun_package_manager_commands() {
    assert_eq!(
        phrase("bun install --frozen-lockfile --production"),
        "install the dependencies"
    );
    assert_eq!(phrase("bun add --cwd web zod"), "install `zod` in web");
    assert_eq!(
        phrase("bun remove -g zod"),
        "remove `zod` from the global packages"
    );
    assert_eq!(
        phrase("bun --filter web run build"),
        "run the package script `build` in the workspace packages matching `web`"
    );
    assert_eq!(phrase("bun pm ls"), "list the installed packages");
    assert_eq!(phrase("bun pm cache rm"), "delete the bun cache");
    assert_eq!(
        phrase("bun pm untrusted"),
        "list the dependencies whose scripts were not run"
    );
    assert_eq!(
        phrase("bun pm trust esbuild"),
        "run the scripts of `esbuild` and trust them"
    );
    assert_eq!(category("bun pm trust esbuild"), Some(Category::RunCode));
    assert_eq!(phrase("bun why zod"), "explain why `zod` is installed");
    assert_eq!(phrase("bun info zod"), "look up `zod` in the npm registry");
    assert_eq!(phrase("bun patch zod"), "prepare `zod` for patching");
    assert_eq!(
        phrase("bun create vite web"),
        "run the project initializer `create-vite` with `web`"
    );
    assert_eq!(
        phrase("bun audit fix"),
        "update the dependencies with known vulnerabilities"
    );
    assert_eq!(
        phrase("bun publish --dry-run"),
        "check what publishing the package would do"
    );
    // `bun check` / `bun fmt` run the project's script of that name if there is one.
    assert_eq!(
        phrase("bun check --no-script src"),
        "type-check src with bun"
    );
    assert_eq!(
        phrase("bun fmt"),
        "run the package script `fmt` if there is one, else format the current folder with bun"
    );
    assert_eq!(category("bun fmt"), Some(Category::RunCode));
    // bun refuses options it doesn't know: no script `install`.
    unknown("bun install -q");
    unknown("bun --frobnicate x.ts");
    // A file named like a command is not what bun runs.
    assert_eq!(phrase("bun pm.ts"), "run the JavaScript script pm.ts");
    assert_eq!(
        phrase("bun build ./a.ts --outfile out.js --define process.env.MODE=prod"),
        "bundle ./a.ts with bun into out.js"
    );
    assert_eq!(written("bun build ./a.ts --outfile out.js"), ["out.js"]);
    assert_eq!(
        phrase("bun build --compile ./cli.ts --outfile mycli"),
        "compile ./cli.ts into an executable with bun into mycli"
    );
}

#[test]
fn corepack_commands_and_its_runner() {
    assert_eq!(
        phrase("corepack pnpm install"),
        "install the dependencies, via corepack"
    );
    assert_eq!(
        phrase("corepack use pnpm@9"),
        "download `pnpm@9` and set it as the project's package manager"
    );
    assert_eq!(category("corepack enable"), Some(Category::Write));
    unknown("corepack frobnicate");
}

// ------------------------------------------------------------------ runtimes

#[test]
fn deno_has_subcommands() {
    assert_eq!(
        phrase("deno run -A main.ts"),
        "run the JavaScript script main.ts, with all permissions"
    );
    assert_eq!(read("deno run -A main.ts"), ["main.ts"]);
    assert_eq!(
        phrase("deno run --allow-read --allow-net=example.com main.ts --port 8000"),
        "run the JavaScript script main.ts with `--port 8000`, allowed to read files and use the network"
    );
    assert_eq!(
        phrase("deno -A main.ts"),
        "run the JavaScript script main.ts, with all permissions"
    );
    assert_eq!(
        phrase("deno run https://example.com/x.ts"),
        "fetch and run the script `https://example.com/x.ts`"
    );
    assert_eq!(
        phrase("deno run npm:cowsay hi"),
        "run the package `npm:cowsay` with `hi`"
    );
    assert_eq!(
        phrase("deno run dev"),
        "run the task `dev` (or the script of that name)"
    );
    assert_eq!(
        phrase("deno test --allow-read src/"),
        "run the Deno tests in src/, allowed to read files"
    );
    assert_eq!(phrase("deno fmt"), "format the current folder with deno");
    assert_eq!(category("deno fmt"), Some(Category::Edit));
    assert_eq!(
        phrase("deno fmt --check src"),
        "check the formatting of src with deno"
    );
    assert_eq!(
        phrase("deno lint --fix"),
        "lint and fix the current folder with deno"
    );
    assert_eq!(phrase("deno check main.ts"), "type-check main.ts with deno");
    assert_eq!(phrase("deno task build"), "run the deno task `build`");
    assert_eq!(phrase("deno task"), "list the deno tasks");
    assert_eq!(
        phrase("deno add -D npm:vitest"),
        "install `npm:vitest` as a dev dependency"
    );
    assert_eq!(
        phrase("deno compile -A -o build/app main.ts"),
        "compile main.ts into an executable build/app"
    );
    assert_eq!(
        written("deno compile -A -o build/app main.ts"),
        ["build/app"]
    );
    assert_eq!(written("deno bundle -o dist/x.js main.ts"), ["dist/x.js"]);
    assert_eq!(
        phrase("deno eval 'console.log(1)'"),
        "run JavaScript: `console.log(1)`"
    );
    assert_eq!(category("deno publish"), Some(Category::Send));
    assert_eq!(
        phrase("deno publish --dry-run"),
        "check what publishing the package to JSR would do"
    );
    assert_eq!(phrase("deno clean"), "delete the Deno cache");
    assert_eq!(phrase("deno upgrade"), "upgrade deno");
    assert_eq!(
        phrase("deno x eslint src"),
        "lint src with eslint, via deno x"
    );
    assert_eq!(phrase("deno --quiet fmt src"), "format src with deno");
    assert_eq!(phrase("deno run --help"), "show the help of `deno run`");
    unknown("deno run --frobnicate main.ts");
    // `run`'s options only before a script.
    unknown("deno -A fmt");
}

#[test]
fn node_modes_and_options() {
    assert_eq!(phrase("node --test"), "run the tests");
    assert_eq!(
        phrase("node --test --watch test/"),
        "run the tests in test/ in watch mode"
    );
    assert_eq!(phrase("node --run build"), "run the package script `build`");
    assert_eq!(phrase("node -c x.js"), "check the syntax of x.js");
    assert_eq!(
        phrase("node --watch x.js"),
        "run the JavaScript script x.js in watch mode"
    );
    assert_eq!(
        phrase("node --import tsx x.ts"),
        "run the JavaScript script x.ts, loading `tsx` first"
    );
    assert_eq!(read("node --env-file .env x.js"), ["x.js", ".env"]);
    // A value option of node's: its value is no script.
    assert_eq!(
        phrase("node --inspect-port 9229 x.js a"),
        "run the JavaScript script x.js with `a`"
    );
    assert_eq!(
        phrase("node --max-old-space-size=4096 x.js"),
        "run the JavaScript script x.js"
    );
    // After the script, the words are the script's.
    assert_eq!(
        phrase("node x.js --help"),
        "run the JavaScript script x.js with `--help`"
    );
    assert_eq!(phrase("node -v"), "print the node version");
    unknown("node --frobnicate x.js");
}

#[test]
fn bun_runs_files_and_commands() {
    assert_eq!(
        phrase("bun --define a=b x.ts"),
        "run the JavaScript script x.ts"
    );
    assert_eq!(
        phrase("bun --hot server.ts"),
        "run the JavaScript script server.ts in watch mode"
    );
    assert_eq!(
        phrase("bun test --frobnicate"),
        "run `bun test --frobnicate`"
    );
}

// ------------------------------------------------------------------ the rest of the stack

#[test]
fn vite_and_the_bundlers() {
    assert_eq!(phrase("vite"), "start the Vite development server");
    assert_eq!(
        phrase("vite dev --port 3000 --strictPort"),
        "start the Vite development server"
    );
    assert_eq!(
        phrase("vite build --outDir build web"),
        "build the Vite app in web into build (emptied first)"
    );
    assert_eq!(written("vite build --outDir build"), ["build"]);
    assert_eq!(
        phrase("vite preview"),
        "start a server to preview the Vite build"
    );
    unknown("vite build --port 3000");
    assert_eq!(
        phrase("tsup src/index.ts --format esm,cjs --dts"),
        "bundle src/index.ts with tsup into dist"
    );
    assert_eq!(
        written("tsup --define.VERSION 1.0 src/index.ts -d lib"),
        ["lib"]
    );
    assert_eq!(
        phrase("tsdown --on-success 'node dist/index.js'"),
        "bundle the entries of the configuration with tsdown into dist (emptied first), then run `node dist/index.js`"
    );
    assert_eq!(
        category("tsdown --on-success 'node dist/index.js'"),
        Some(Category::RunCode)
    );
    unknown("tsup --frobnicate src/index.ts");
}

#[test]
fn turbo_runs_tasks_across_the_workspace() {
    assert_eq!(
        phrase("turbo run build test --filter web"),
        "run the tasks `build` and `test` in the workspace packages matching `web`"
    );
    assert_eq!(
        phrase("turbo build"),
        "run the task `build` in the workspace packages"
    );
    assert_eq!(
        phrase("turbo lint -- --fix"),
        "run the task `lint` in the workspace packages with `--fix`"
    );
    assert_eq!(category("turbo build --dry-run"), Some(Category::Print));
    unknown("turbo prune web");
    unknown("turbo build --frobnicate");
}

#[test]
fn database_and_release_tools() {
    assert_eq!(
        phrase("drizzle-kit generate --out migrations"),
        "generate SQL migrations from the schema into migrations"
    );
    assert_eq!(
        written("drizzle-kit generate --out migrations"),
        ["migrations"]
    );
    assert_eq!(category("drizzle-kit migrate"), Some(Category::Send));
    assert_eq!(category("drizzle-kit push --force"), Some(Category::Send));
    assert_eq!(
        read("drizzle-kit push --config drizzle.config.ts"),
        ["drizzle.config.ts"]
    );
    unknown("drizzle-kit push --frobnicate");
    assert_eq!(phrase("changeset"), "write a changeset");
    assert_eq!(written("changeset add --empty"), [".changeset"]);
    assert_eq!(category("changeset version"), Some(Category::Edit));
    assert_eq!(category("changeset publish"), Some(Category::Send));
    assert_eq!(
        phrase("changeset status --since main"),
        "show the pending changesets"
    );
}

#[test]
fn wrangler_commands() {
    assert_eq!(phrase("wrangler deploy"), "deploy the Worker to Cloudflare");
    assert_eq!(category("wrangler deploy"), Some(Category::Send));
    assert_eq!(
        phrase("wrangler deploy --dry-run --outdir build"),
        "check what deploying the Worker would do"
    );
    assert_eq!(
        phrase("wrangler d1 execute web1 --remote --command 'select 1'"),
        "run the SQL `select 1` on the remote D1 database `web1`"
    );
    assert_eq!(
        category("wrangler d1 execute web1 --remote --command 'select 1'"),
        Some(Category::Send)
    );
    assert_eq!(
        read("wrangler d1 execute web1 --file schema.sql"),
        ["schema.sql"]
    );
    assert_eq!(
        category("wrangler secret put API_KEY"),
        Some(Category::Send)
    );
    assert_eq!(written("wrangler types"), ["worker-configuration.d.ts"]);
    assert_eq!(
        phrase("wrangler pages deploy dist"),
        "deploy dist to Cloudflare Pages"
    );
    assert_eq!(
        phrase("wrangler deploy --help"),
        "show the help of `wrangler deploy`"
    );
    unknown("wrangler deploy --frobnicate");
}

#[test]
fn env_wrappers_describe_the_command_they_run() {
    assert_eq!(
        phrase("cross-env NODE_ENV=production vite build"),
        "build the Vite app (emptied first), via cross-env with `NODE_ENV=production`"
    );
    assert_eq!(
        phrase("dotenv -e .env.local -- vitest run"),
        "run the tests, via dotenv with .env.local"
    );
    // python-dotenv's commands, and the forms that run nothing.
    unknown("dotenv list");
    unknown("dotenv -p FOO");
}

#[test]
fn tsx_runs_node_s_test_runner() {
    assert_eq!(phrase("tsx --test"), "run the tests");
    assert_eq!(
        phrase("tsx --test test/a.test.ts"),
        "run the tests in test/a.test.ts"
    );
    assert_eq!(phrase("tsx watch --test"), "run the tests in watch mode");
}
