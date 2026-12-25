//! Review findings for the JavaScript tools: the last of a switch and its negation
//! counts, options that load code, write files or move the command are part of the
//! description (or leave it unknown), and the words a tool passes on are not its own.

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

/// A switch that makes a command harmless, turned off again later, doesn't.
#[test]
fn the_last_of_a_switch_and_its_negation_counts() {
    for (cmd, want) in [
        ("pnpm publish --dry-run --no-dry-run", Category::Send),
        ("pnpm --dry-run publish --no-dry-run", Category::Send),
        ("pnpm publish --dry-run --dry-run=false", Category::Send),
        ("pnpm add zod --dry-run --no-dry-run", Category::Fetch),
        ("wrangler deploy --dry-run --no-dry-run", Category::Send),
        ("wrangler types --check --no-check", Category::Write),
        ("vite build --help --no-help", Category::Other),
        ("jest --listTests --no-listTests", Category::RunCode),
        ("jest --showConfig --showConfig false", Category::RunCode),
        ("tsc --showConfig --showConfig false", Category::Other),
        ("tsc -b --dry --dry false", Category::Other),
        ("npm publish --dry-run --no-dry-run", Category::Send),
        ("bun publish --dry-run", Category::Other),
        ("deno publish --dry-run", Category::Other),
        ("playwright install --dry-run", Category::Other),
    ] {
        assert_eq!(category(cmd), Some(want), "{cmd}: {}", phrase(cmd));
    }
    // deno has no `--no-dry-run` (deno 2.9.9: "unexpected argument").
    unknown("deno publish --dry-run --no-dry-run");
    assert_eq!(
        phrase("tsc -b --dry --dry false"),
        "build the project with tsc"
    );
    assert_eq!(
        phrase("vite build --help --no-help"),
        "build the Vite app (emptied first)"
    );
    // Help asked for and not taken back.
    assert_eq!(
        phrase("vite build --no-help --help"),
        "show the help of `vite build`"
    );
    assert_eq!(phrase("jest --help"), "show the help of `jest`");
}

/// yargs and nopt read a `true` / `false` after a short switch too.
#[test]
fn a_short_switch_takes_a_boolean_word() {
    assert_eq!(category("wrangler deploy -h false"), Some(Category::Send));
    assert_eq!(category("jest -h false"), Some(Category::RunCode));
    assert_eq!(phrase("npm install -D false zod"), "install `zod`");
}

/// TypeScript compares `true` / `false` as written: `FALSE` is a file (tried with
/// TypeScript 7.0 and 5.9: "Could not resolve the path 'FALSE'").
#[test]
fn typescript_reads_an_upper_case_false_as_a_file() {
    assert_eq!(phrase("tsc --noEmit FALSE"), "type-check FALSE with tsc");
}

#[test]
fn runners_keep_what_they_change() {
    unknown("deno x --preload ./setup.ts -A prettier --check src");
    unknown("dx --require ./setup.js prettier --check src");
    unknown("deno x --env-file=.env.local prettier --check src");
    assert_eq!(
        phrase("deno x -A prettier --check src"),
        "check the formatting of src with prettier, via deno x with all permissions"
    );
    assert_eq!(
        phrase("dotenv -v NODE_OPTIONS=--trace-warnings node --check app.js"),
        "check the syntax of app.js, via dotenv with .env and `NODE_OPTIONS=--trace-warnings`"
    );
    assert_eq!(
        read("dotenv -e .env.local -- node x.js"),
        ["x.js", ".env.local"]
    );
    // A brace list is two words: an assignment and the command.
    unknown("cross-env {A=1,B} echo hi");
}

#[test]
fn preloads_are_part_of_every_node_bun_and_deno_run() {
    assert_eq!(
        phrase("node --require ./setup.js --check app.js"),
        "check the syntax of app.js, loading `./setup.js` first"
    );
    assert_eq!(
        category("node --require ./setup.js --check app.js"),
        Some(Category::RunCode)
    );
    assert_eq!(
        phrase("node --import ./setup.mjs --test"),
        "run the tests, loading `./setup.mjs` first"
    );
    assert_eq!(
        phrase("node --inspect-port 9229 -r ./setup.js x.js"),
        "run the JavaScript script x.js, loading `./setup.js` first"
    );
    assert_eq!(
        phrase("bun --preload ./setup.ts main.ts"),
        "run the JavaScript script main.ts, loading `./setup.ts` first"
    );
    assert_eq!(
        phrase("deno run --preload ./setup.ts main.ts"),
        "run the JavaScript script main.ts, loading `./setup.ts` first"
    );
    assert_eq!(
        phrase("deno test --require ./setup.js"),
        "run the Deno tests, loading `./setup.js` first"
    );
}

#[test]
fn options_with_effects_are_described() {
    assert_eq!(
        phrase("eslint --plugin ./local-rules.js src"),
        "lint src with eslint, loading `./local-rules.js`"
    );
    assert_eq!(
        phrase("eslint --suppress-all src"),
        "lint src with eslint and record its violations as suppressions"
    );
    assert_eq!(category("eslint --suppress-all src"), Some(Category::Edit));
    assert_eq!(
        written("eslint --suppress-all src"),
        ["eslint-suppressions.json"]
    );
    assert_eq!(
        written("eslint --prune-suppressions --suppressions-location sup.json src"),
        ["sup.json"]
    );
    assert_eq!(
        written("eslint --cache --cache-location .cache/es src"),
        [".cache/es"]
    );
    assert_eq!(
        phrase("prettier --plugin ./plugin.js --check src"),
        "check the formatting of src with prettier, loading `./plugin.js`"
    );
    assert_eq!(
        read("prettier --config cfg.mjs --check src"),
        ["src", "cfg.mjs"]
    );
    assert_eq!(
        phrase("deno audit --fix"),
        "update the dependencies with known vulnerabilities"
    );
    assert_eq!(
        phrase("deno coverage --html cov"),
        "write the HTML coverage report of cov into cov/html"
    );
    assert_eq!(
        written("deno coverage --lcov --output cov.lcov cov"),
        ["cov.lcov"]
    );
    unknown("wrangler whoami --install-skills");
    assert_eq!(
        written("wrangler deploy --dry-run --outfile out.js --metafile meta.json"),
        ["out.js", "meta.json"]
    );
    assert_eq!(
        written("biome check --reporter-file report.txt src"),
        ["report.txt"]
    );
    assert_eq!(
        written("biome lint --log-file biome.log src"),
        ["biome.log"]
    );
}

#[test]
fn bun_s_own_options_before_a_command_count() {
    assert_eq!(phrase("bun --watch test"), "run the tests in watch mode");
    unknown("bun --cwd web test");
    unknown("bun --cwd web main.ts");
    unknown("bun --cwd web create vite");
    assert_eq!(
        phrase("bun --preload ./setup.ts test"),
        "run the tests, loading `./setup.ts` first"
    );
}

#[test]
fn deno_values_and_files() {
    assert_eq!(
        phrase("deno install -e main.ts"),
        "install the dependencies of main.ts"
    );
    // deno refuses `--entrypoint` with `--global`.
    unknown("deno install -g -e main.ts https://example.org/tool.ts");
    // `--external` takes every word up to the next option (deno 2.9.9 bundled 0
    // modules here).
    unknown("deno bundle --external react src/main.ts -o dist/out.js");
    assert_eq!(
        phrase("deno bundle --external=react src/main.ts -o dist/out.js"),
        "bundle src/main.ts with deno into dist/out.js"
    );
    assert_eq!(
        phrase("deno clean -e main.ts"),
        "delete the Deno cache except what main.ts needs"
    );
    assert_eq!(phrase("deno install -- npm:zod"), "install `npm:zod`");
    assert_eq!(phrase("deno fmt -- src/a.ts"), "format src/a.ts with deno");
    unknown("deno fmt -- -");
    assert_eq!(
        phrase("deno doc --html -- mod.ts"),
        "write the HTML documentation of mod.ts into docs"
    );
    assert_eq!(phrase("deno test -- --flag"), "run the Deno tests");
}

#[test]
fn script_arguments_belong_to_the_script() {
    assert_eq!(
        phrase("pnpm build --dir dist"),
        "run the package script `build` with `--dir dist`"
    );
    assert_eq!(
        phrase("pnpm test --coverage"),
        "run the package script `test` with `--coverage`"
    );
    assert_eq!(
        phrase("pnpm build --watch"),
        "run the package script `build` with `--watch`"
    );
    assert_eq!(
        phrase("pnpm test -- --watch"),
        "run the package script `test` with `--watch`"
    );
    assert_eq!(
        phrase("pnpm run build --watch"),
        "run the package script `build` with `--watch`"
    );
    assert_eq!(
        phrase("pnpm --filter web build --watch"),
        "run the package script `build` in the workspace packages matching `web` with `--watch`"
    );
    assert_eq!(
        phrase("npm test -- -t x"),
        "run the package script `test` with `-t x`"
    );
    assert_eq!(
        phrase("yarn build --watch"),
        "run the package script `build` with `--watch`"
    );
    assert_eq!(
        phrase("yarn test --coverage"),
        "run the package script `test` with `--coverage`"
    );
    assert_eq!(
        phrase("bun run build --watch"),
        "run the package script `build` with `--watch`"
    );
}

#[test]
fn tsx_runs_code() {
    assert_eq!(
        phrase("tsx -e 'console.log(1)'"),
        "run TypeScript: `console.log(1)`"
    );
    assert_eq!(category("tsx -e 'console.log(1)'"), Some(Category::RunCode));
}

/// The JavaScript tools and their commands.
const HEADS: &[&str] = &[
    "node",
    "bun",
    "bun install",
    "bun add",
    "bun remove",
    "bun update",
    "bun outdated",
    "bun link",
    "bun unlink",
    "bun publish",
    "bun patch",
    "bun info",
    "bun why",
    "bun audit",
    "bun dedupe",
    "bun prune",
    "bun init",
    "bun check",
    "bun fmt",
    "bun build",
    "bun upgrade",
    "bun pm",
    "bun test",
    "bun run",
    "bun create",
    "bun repl",
    "bun x",
    "deno",
    "deno run",
    "deno serve",
    "deno watch",
    "deno task",
    "deno eval",
    "deno test",
    "deno bench",
    "deno fmt",
    "deno lint",
    "deno check",
    "deno compile",
    "deno bundle",
    "deno cache",
    "deno install",
    "deno add",
    "deno remove",
    "deno uninstall",
    "deno outdated",
    "deno update",
    "deno publish",
    "deno init",
    "deno create",
    "deno info",
    "deno doc",
    "deno coverage",
    "deno upgrade",
    "deno clean",
    "deno repl",
    "deno jupyter",
    "deno why",
    "deno list",
    "deno audit",
    "deno x",
    "dx",
    "npm",
    "npm install",
    "npm ci",
    "npm install-test",
    "npm uninstall",
    "npm update",
    "npm outdated",
    "npm audit",
    "npm view",
    "npm publish",
    "npm pack",
    "npm version",
    "npm init",
    "npm run",
    "npm test",
    "npm start",
    "npm stop",
    "npm restart",
    "npm ls",
    "npm link",
    "npm search",
    "npm whoami",
    "npm ping",
    "npm doctor",
    "npm cache",
    "npm config",
    "npm pkg",
    "npm help",
    "npm login",
    "npm logout",
    "npm deprecate",
    "npm unpublish",
    "npm dist-tag",
    "npm owner",
    "npm rebuild",
    "npm dedupe",
    "npm prune",
    "npm fund",
    "npm explain",
    "npm root",
    "npm prefix",
    "npm query",
    "npm sbom",
    "npm shrinkwrap",
    "npm find-dupes",
    "npm star",
    "npm stars",
    "npm exec",
    "npx",
    "pnpm",
    "pnpm add",
    "pnpm install",
    "pnpm install-test",
    "pnpm remove",
    "pnpm update",
    "pnpm outdated",
    "pnpm audit",
    "pnpm list",
    "pnpm why",
    "pnpm licenses",
    "pnpm publish",
    "pnpm pack",
    "pnpm rebuild",
    "pnpm prune",
    "pnpm dedupe",
    "pnpm fetch",
    "pnpm import",
    "pnpm store",
    "pnpm root",
    "pnpm bin",
    "pnpm init",
    "pnpm create",
    "pnpm link",
    "pnpm unlink",
    "pnpm patch",
    "pnpm patch-commit",
    "pnpm deploy",
    "pnpm self-update",
    "pnpm env",
    "pnpm config",
    "pnpm run",
    "pnpm exec",
    "pnpm dlx",
    "pnpm test",
    "pnpx",
    "yarn",
    "yarn add",
    "yarn install",
    "yarn remove",
    "yarn up",
    "yarn upgrade",
    "yarn why",
    "yarn info",
    "yarn outdated",
    "yarn version",
    "yarn run",
    "yarn workspace",
    "yarn workspaces",
    "yarn exec",
    "yarn dlx",
    "corepack",
    "corepack enable",
    "corepack disable",
    "corepack prepare",
    "corepack use",
    "corepack install",
    "corepack up",
    "corepack pnpm",
    "corepack yarn",
    "vitest",
    "vitest run",
    "vitest watch",
    "vitest dev",
    "vitest bench",
    "vitest related",
    "vitest list",
    "vitest init",
    "jest",
    "playwright",
    "playwright test",
    "playwright install",
    "playwright install-deps",
    "playwright uninstall",
    "playwright show-report",
    "playwright codegen",
    "prettier",
    "biome",
    "biome check",
    "biome ci",
    "biome format",
    "biome lint",
    "biome migrate",
    "biome init",
    "biome rage",
    "biome start",
    "biome stop",
    "biome clean",
    "biome explain",
    "biome version",
    "oxlint",
    "oxfmt",
    "eslint",
    "tsc",
    "tsc -b",
    "tsgo",
    "next",
    "next build",
    "next dev",
    "next start",
    "next typegen",
    "next info",
    "next lint",
    "tsx",
    "tsx watch",
    "vite",
    "vite build",
    "vite dev",
    "vite serve",
    "vite preview",
    "vite optimize",
    "tsup",
    "tsdown",
    "turbo",
    "turbo run",
    "drizzle-kit",
    "drizzle-kit generate",
    "drizzle-kit migrate",
    "drizzle-kit push",
    "drizzle-kit studio",
    "drizzle-kit check",
    "drizzle-kit pull",
    "drizzle-kit introspect",
    "drizzle-kit drop",
    "drizzle-kit up",
    "drizzle-kit export",
    "changeset",
    "changeset add",
    "changeset version",
    "changeset publish",
    "changeset status",
    "changeset pre",
    "changeset tag",
    "changeset init",
    "wrangler",
    "wrangler deploy",
    "wrangler dev",
    "wrangler types",
    "wrangler tail",
    "wrangler login",
    "wrangler logout",
    "wrangler whoami",
    "wrangler secret",
    "wrangler d1",
    "wrangler kv",
    "wrangler pages",
    "cross-env",
    "dotenv",
    "wrangler d1 execute",
    "wrangler d1 migrations apply",
    "wrangler kv key put",
    "wrangler secret put",
    "wrangler pages deploy",
    "deno x -A",
    "bun --cwd",
    "node --require",
];

const TOKENS: &[&str] = &[
    "",
    "--",
    "-",
    "--help",
    "-h",
    "--no-help",
    "--version",
    "-v",
    "false",
    "--dry-run",
    "--no-dry-run",
    "--cwd",
    "-e",
    "x",
    "a.ts",
    "$x",
    "é",
    "--x=",
    "-p",
];

/// Every word-prefix of every command of the JavaScript tests, each tool and command
/// alone and with two tokens: no panic, and every view walks the flow.
#[test]
fn no_prefix_panics() {
    let sources = [include_str!("dev_js.rs"), include_str!("dev_js_review.rs")];
    let mut commands: Vec<String> = Vec::new();
    for src in sources {
        for literal in string_literals(src) {
            let first = literal.split_whitespace().next().unwrap_or_default();
            if HEADS.iter().any(|h| h.split(' ').next() == Some(first)) {
                commands.push(literal);
            }
        }
    }
    assert!(commands.len() > 300, "{}", commands.len());
    for cmd in &commands {
        let words: Vec<&str> = cmd.split_whitespace().collect();
        for n in 1..=words.len() {
            common::exercise(&shlens::parse(&words[..n].join(" ")));
        }
    }
    for head in HEADS {
        for a in TOKENS {
            for b in TOKENS {
                common::exercise(&shlens::parse(&format!("{head} {a} {b}")));
            }
        }
    }
}

/// The contents of the `"…"` literals of a Rust source (escapes left as written).
fn string_literals(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(n) = chars.next() {
                        s.push(n);
                    }
                }
                '"' => break,
                c => s.push(c),
            }
        }
        out.push(s);
    }
    out
}

/// `bun --preload ./setup.ts -e CODE`: the code, and what bun loads before it.
#[test]
fn bun_code_with_a_preload() {
    for cmd in [
        "bun --preload ./setup.ts -e 'console.log(1)'",
        "bun -r ./setup.ts -e 'console.log(1)'",
        "bun --preload=./setup.ts --eval 'console.log(1)'",
    ] {
        assert_eq!(
            phrase(cmd),
            "run JavaScript: `console.log(1)`, loading `./setup.ts` first",
            "{cmd}"
        );
        assert_eq!(category(cmd), Some(Category::RunCode), "{cmd}");
    }
    assert_eq!(
        phrase("bun --env-file .env.test -p '1 + 1'"),
        "run JavaScript: `1 + 1`"
    );
    assert_eq!(read("bun --env-file .env.test -p '1 + 1'"), [".env.test"]);
    assert_eq!(
        phrase("bun -e 'console.log(1)'"),
        "run JavaScript: `console.log(1)`"
    );
}
