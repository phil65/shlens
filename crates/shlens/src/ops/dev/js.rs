//! JavaScript and TypeScript tools: vitest, jest, playwright, prettier, biome, tsc, next,
//! and the package managers (npm, pnpm, yarn, bun).

use super::*;

pub(super) fn vitest(cx: &Cx) -> Operation {
    let a = Args::parse_optional(cx.args, VITEST_VALUE, VITEST_OPTIONAL);
    let mut filters = a.operands.clone();
    let mut watch = a.has(&["-w", "--watch"]);
    let mut what = "the tests";
    let mut prep = "in";
    match filters.first().map(|w| w.text.as_str()) {
        Some("run") => {
            filters.remove(0);
        }
        Some("watch" | "dev") => {
            filters.remove(0);
            watch = true;
        }
        Some("bench") => {
            filters.remove(0);
            what = "the benchmarks";
        }
        // `vitest related a.ts b.ts`: the tests that import these files.
        Some("related") => {
            filters.remove(0);
            prep = "related to";
        }
        _ => {}
    }
    Tests {
        what,
        prep,
        filters: texts(&filters),
        matching: a
            .value(&["-t", "--testNamePattern"])
            .map(|w| w.text.clone()),
        watch,
        extra: None,
    }
    .op()
}

pub(super) fn jest(cx: &Cx) -> Operation {
    let a = cx.parse(JEST_VALUE);
    Tests {
        what: "the tests",
        prep: "in",
        filters: texts(&a.operands),
        matching: a
            .value(&["-t", "--testNamePattern"])
            .map(|w| w.text.clone()),
        watch: a.has(&["--watch", "--watchAll"]),
        extra: None,
    }
    .op()
}

/// `bun test`: `rest` are the words after `test`.
pub(super) fn bun_test(rest: &[Word]) -> Operation {
    let a = Args::parse(rest, BUN_TEST_VALUE);
    Tests {
        what: "the tests",
        prep: "in",
        filters: texts(&a.operands),
        matching: a
            .value(&["-t", "--test-name-pattern"])
            .map(|w| w.text.clone()),
        watch: a.has(&["--watch"]),
        extra: None,
    }
    .op()
}

pub(super) fn playwright(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    match sub {
        "test" => {
            let a = Args::parse_optional(rest, PLAYWRIGHT_VALUE, PLAYWRIGHT_OPTIONAL);
            let projects = a.values(&["--project"]);
            let extra = (!projects.is_empty()).then(|| {
                let names: Vec<&Word> = projects.into_iter().collect();
                let word = if names.len() == 1 {
                    "project"
                } else {
                    "projects"
                };
                format!("{word} {}", list(quoted(&names)))
            });
            Some(
                Tests {
                    what: "the Playwright tests",
                    prep: "in",
                    filters: texts(&a.operands),
                    matching: a.value(&["-g", "--grep"]).map(|w| w.text.clone()),
                    watch: false,
                    extra,
                }
                .op(),
            )
        }
        "install" => {
            let a = Args::parse(rest, &[]);
            let phrase = match a.operands.as_slice() {
                [] => "install the Playwright browsers".to_string(),
                [one] => format!("install the Playwright browser {}", q(&one.text)),
                many => format!("install the Playwright browsers {}", list(quoted(many))),
            };
            Some(op(Category::Fetch, &phrase, "install browsers"))
        }
        "show-report" => Some(op(
            Category::Other,
            "show the Playwright test report",
            "show report",
        )),
        _ => None,
    }
}

pub(super) fn prettier(cx: &Cx) -> Operation {
    let a = cx.parse(PRETTIER_VALUE);
    if a.has(&["-w", "--write"]) {
        return format(cx, "prettier", &a.operands, false);
    }
    if a.has(&["-c", "--check", "-l", "--list-different"]) {
        return format(cx, "prettier", &a.operands, true);
    }
    let what = place(cx, &a.operands);
    op(
        Category::Transform,
        &format!("print {what} formatted with prettier"),
        "format",
    )
    .inputs(paths(cx, &a.operands))
    .outputs(vec![Target::Stdout])
}

pub(super) fn biome(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    // Every long option but the few flags takes a value (`--indent-style space`).
    let value: Vec<&str> = rest
        .iter()
        .map(|w| w.text.as_str())
        .filter(|t| t.starts_with("--") && !t.contains('=') && !BIOME_FLAGS.contains(t))
        .collect();
    let a = Args::parse(rest, &value);
    let write = a.has(&["--write", "--fix", "--apply", "--apply-unsafe"]);
    match sub {
        "lint" => Some(lint(cx, "biome", &a.operands, write)),
        "format" => Some(format(cx, "biome", &a.operands, !write)),
        "check" | "ci" => {
            let what = place(cx, &a.operands);
            let targets = paths(cx, &a.operands);
            if write && sub == "check" {
                return Some(
                    op(
                        Category::Edit,
                        &format!("check and fix {what} with biome"),
                        "check and fix",
                    )
                    .inputs(targets.clone())
                    .outputs(targets),
                );
            }
            Some(
                op(
                    Category::Other,
                    &format!("check {what} with biome"),
                    "check",
                )
                .inputs(targets),
            )
        }
        _ => None,
    }
}

pub(super) fn tsc(cx: &Cx) -> Operation {
    let a = cx.parse(TSC_VALUE);
    let project = a.value(&["-p", "--project"]);
    if a.has(&["--init"]) {
        let file = Word {
            text: "tsconfig.json".into(),
            dynamic: false,
            glob: false,
            span: cx.cmd.span,
        };
        return op(
            Category::Write,
            "create tsconfig.json",
            "create tsconfig.json",
        )
        .outputs(vec![cx.target(&file)]);
    }
    let what = match (cx.files_phrase(&a.operands), project) {
        (Some(files), _) => files,
        (None, Some(p)) => format!("the project {}", cx.show(p)),
        (None, None) => "the project".to_string(),
    };
    let mut inputs: Vec<Target> = project.map(|p| cx.target(p)).into_iter().collect();
    inputs.extend(cx.targets(&a.operands));
    let (verb, short) = if a.has(&["-b", "--build"]) {
        ("build", "build")
    } else if a.has(&["--noEmit"]) {
        ("type-check", "type-check")
    } else {
        ("compile", "compile")
    };
    op(
        Category::Other,
        &format!("{verb} {what} with {}", cx.name),
        short,
    )
    .inputs(inputs)
}

pub(super) fn next(cx: &Cx) -> Option<Operation> {
    Some(match cx.args.first()?.text.as_str() {
        "build" => op(Category::Other, "build the Next.js app", "build"),
        "dev" => op(
            Category::RunCode,
            "start the Next.js development server",
            "start dev server",
        ),
        "start" => op(
            Category::RunCode,
            "start the Next.js server",
            "start server",
        ),
        "lint" => {
            let a = Args::parse(cx.args.get(1..).unwrap_or_default(), &["--dir", "-d"]);
            lint(cx, "next", &a.operands, a.has(&["--fix"]))
        }
        "typegen" => op(
            Category::Other,
            "generate the Next.js route types",
            "generate types",
        ),
        _ => return None,
    })
}

pub(super) fn package_manager(cx: &Cx) -> Option<Operation> {
    let value = package_manager_value(cx.name);
    let found = subcommand(cx.args, value);
    // `bun -e code`, `bun -p code`: bun runs code (`misc`).
    let own = cx
        .args
        .get(..found.unwrap_or(cx.args.len()))
        .unwrap_or_default();
    if cx.name == "bun"
        && own
            .iter()
            .any(|w| matches!(w.text.as_str(), "-e" | "--eval" | "-p" | "--print"))
    {
        return None;
    }
    let Some(i) = found else {
        // `yarn` alone installs.
        return (cx.name == "yarn" && cx.args.iter().all(|w| w.text.starts_with('-')))
            .then(|| install(&[]));
    };
    let sub = cx.args.get(i)?.text.as_str();
    let rest = cx.args.get(i + 1..).unwrap_or_default();
    let bun = cx.name == "bun";
    // The options of `bun add` / `install` / … differ from bun's own (`-d` is `--dev`).
    let deps_value = if bun { BUN_INSTALL_OPTIONS } else { value };
    Some(match sub {
        "run" | "run-script" => {
            let a = Args::parse(rest, value);
            let Some(script) = a.operands.first() else {
                return Some(op(
                    Category::Print,
                    "list the package scripts",
                    "list scripts",
                ));
            };
            if bun && looks_like_file(&script.text) {
                // `bun run file.ts args`: bun runs the file.
                let pos = rest.iter().position(|w| std::ptr::eq(w, *script))?;
                return Some(misc::run_code(&Cx {
                    cmd: cx.cmd,
                    io: cx.io,
                    name: cx.name,
                    args: rest.get(pos..).unwrap_or_default(),
                }));
            }
            let pos = rest.iter().position(|w| std::ptr::eq(w, *script))?;
            script_op(&script.text, rest.get(pos + 1..).unwrap_or_default())
        }
        "test" if bun => bun_test(rest),
        "test" | "t" | "tst" | "start" | "stop" | "restart" => {
            let name = match sub {
                "t" | "tst" => "test",
                s => s,
            };
            script_op(name, rest)
        }
        "install" | "i" | "ci" | "add" | "a" | "isntall" | "in" => {
            let a = Args::parse(rest, deps_value);
            install_op(cx, &a)
        }
        "uninstall" | "remove" | "rm" | "un" | "r" | "unlink" => {
            let a = Args::parse(rest, deps_value);
            if a.operands.is_empty() {
                return None;
            }
            op(
                Category::Edit,
                &format!("remove {} from the dependencies", list(quoted(&a.operands))),
                "remove dependency",
            )
        }
        // `bun upgrade` upgrades bun itself.
        "upgrade" if bun => op(Category::Fetch, "upgrade bun", "upgrade bun"),
        "update" | "up" | "upgrade" => {
            let a = Args::parse(rest, deps_value);
            let phrase = if a.operands.is_empty() {
                "update the dependencies".to_string()
            } else {
                format!("update {}", list(quoted(&a.operands)))
            };
            op(Category::Fetch, &phrase, "update dependencies")
        }
        "outdated" => op(
            Category::Fetch,
            "list outdated dependencies",
            "outdated dependencies",
        ),
        "audit" => op(
            Category::Fetch,
            "audit the dependencies for known vulnerabilities",
            "audit",
        ),
        "view" | "info" | "show" | "v" => {
            let a = Args::parse(rest, deps_value);
            let (pkg, fields) = a.operands.split_first()?;
            let mut phrase = format!("look up {} in the npm registry", q(&pkg.text));
            if !fields.is_empty() {
                phrase.push_str(&format!(": {}", q(&texts(fields).join(" "))));
            }
            op(
                Category::Fetch,
                &phrase,
                &format!("look up {}", q(&pkg.text)),
            )
        }
        "publish" if dry_run_taken(rest, &["--dry-run"]) => {
            op(Category::Send, "publish the package", "publish")
        }
        "publish" => publish(&Args::parse(rest, value), &["--dry-run"], "the package"),
        "pack" => op(Category::Archive, "pack the package", "pack"),
        "version" => {
            // yarn 1: `--new-version 1.2.3`, `--major`; npm: `version patch`.
            let a = Args::parse_optional(rest, deps_value, YARN_VERSION_OPTIONAL);
            let bump = a
                .value(&["--new-version"])
                .map(|w| w.text.clone())
                .or_else(|| {
                    [
                        "major",
                        "minor",
                        "patch",
                        "premajor",
                        "preminor",
                        "prepatch",
                        "prerelease",
                    ]
                    .into_iter()
                    .find(|b| a.has(&[&format!("--{b}")]))
                    .map(str::to_string)
                })
                .or_else(|| a.operands.first().map(|w| w.text.clone()));
            match bump {
                Some(v) => op(
                    Category::Edit,
                    &format!("bump the package version ({v})"),
                    "bump version",
                ),
                None => op(Category::Print, "print the package versions", "versions"),
            }
        }
        "init" => {
            let a = Args::parse(rest, deps_value);
            // `npm init vite` runs an initializer package.
            if !a.operands.is_empty() {
                return None;
            }
            let file = Word {
                text: "package.json".into(),
                dynamic: false,
                glob: false,
                span: cx.cmd.span,
            };
            op(
                Category::Write,
                "create package.json",
                "create package.json",
            )
            .outputs(vec![cx.target(&file)])
        }
        "build" if bun => {
            let a = Args::parse(rest, BUN_BUILD_VALUE);
            op(
                Category::Other,
                &format!("bundle {} with bun", place(cx, &a.operands)),
                "bundle",
            )
            .inputs(paths(cx, &a.operands))
        }
        // `bun x` and `npm exec` with nothing to run, other subcommands.
        "exec"
        | "x"
        | "dlx"
        | "pm"
        | "link"
        | "patch"
        | "create"
        | "c"
        | "repl"
        | "why"
        | "upgrade-interactive"
        | "help"
        | "completions"
        | "feedback"
        | "config"
        | "cache"
        | "login"
        | "logout"
        | "whoami"
        | "search"
        | "ls"
        | "list"
        | "prune"
        | "dedupe"
        | "fund"
        | "doctor"
        | "explain"
        | "query"
        | "rebuild"
        | "set"
        | "get"
        | "pkg"
        | "owner"
        | "access"
        | "team"
        | "token"
        | "profile"
        | "star"
        | "stars"
        | "unstar"
        | "unpublish"
        | "deprecate"
        | "dist-tag"
        | "hook"
        | "edit"
        | "explore"
        | "docs"
        | "bugs"
        | "repo"
        | "ping"
        | "prefix"
        | "root"
        | "bin"
        | "sbom"
        | "org"
        | "shrinkwrap"
        | "diff"
        | "install-test"
        | "it"
        | "cit"
        | "install-ci-test"
        | "workspace"
        | "workspaces"
        | "env"
        | "store"
        | "setup"
        | "import"
        | "licenses"
        | "outdated-interactive"
        | "plugin"
        | "dlx-create" => return None,
        // `bun build-docs`, `pnpm lint`, `yarn check`: a package script.
        s if cx.name != "npm" => {
            if bun && (looks_like_file(s) || cx.args.get(i).is_some_and(|w| w.dynamic)) {
                // `bun file.ts`: `misc` describes running the file.
                return None;
            }
            script_op(s, rest)
        }
        _ => return None,
    })
}

/// The options with a value of a package manager, for every subcommand described here
/// (`npm help install`, `pnpm help add`, `yarn add --help`, `bun add --help`, …).
pub(super) fn package_manager_value(name: &str) -> &'static [&'static str] {
    match name {
        "pnpm" => PNPM_OPTIONS,
        "yarn" => YARN_OPTIONS,
        // Before the subcommand and for `bun run`: the options of bun itself.
        "bun" => BUN_VALUE,
        _ => NPM_OPTIONS,
    }
}

/// `bun run X`: a file (`scripts/x.ts`, `./x.js`) rather than a script name.
pub(super) fn looks_like_file(s: &str) -> bool {
    s.contains('/')
        || [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts"]
            .iter()
            .any(|ext| s.ends_with(ext))
}

/// "run the package script `build` with `--watch`".
pub(super) fn script_op(name: &str, rest: &[Word]) -> Operation {
    let args = match rest.first() {
        Some(w) if w.text == "--" => rest.get(1..).unwrap_or_default(),
        _ => rest,
    };
    op(
        Category::RunCode,
        &format!("run the package script {}{}", q(name), with_args(args)),
        &format!("run {}", q(name)),
    )
}

/// `install` with no packages: all dependencies.
pub(super) fn install(packages: &[&Word]) -> Operation {
    if packages.is_empty() {
        return op(
            Category::Fetch,
            "install the dependencies",
            "install dependencies",
        );
    }
    op(
        Category::Fetch,
        &format!("install {}", list(quoted(packages))),
        "install",
    )
}

pub(super) fn install_op(cx: &Cx, a: &Args) -> Operation {
    let mut o = install(&a.operands);
    if a.operands.is_empty() {
        return o;
    }
    let dev = a.has(&["-D", "--save-dev", "--dev"]) || (cx.name == "bun" && a.has(&["-d"]));
    if dev {
        let kind = if a.operands.len() == 1 {
            " as a dev dependency"
        } else {
            " as dev dependencies"
        };
        o.phrase.push_str(kind);
    }
    if a.has(&["-g", "--global"]) {
        o.phrase.push_str(" globally");
    }
    o
}

/// `vitest --help` (vitest 4): `<value>`.
pub(super) const VITEST_VALUE: &[&str] = &[
    "-r",
    "--root",
    "-c",
    "--config",
    "-t",
    "--testNamePattern",
    "--dir",
    "--reporter",
    "--outputFile",
    "--mode",
    "--browser",
    "--pool",
    "--execArgv",
    "--vmMemoryLimit",
    "--maxWorkers",
    "--environment",
    "--shard",
    "--sequence",
    "--testTimeout",
    "--hookTimeout",
    "--retry",
    "--repeats",
    "--diff",
    "--exclude",
    "-p",
    "--project",
    "--slowTestThreshold",
    "--teardownTimeout",
    "--maxConcurrency",
    "--fsModuleCachePath",
    "--attachmentsDir",
    "--configLoader",
    "--tagsFilter",
    "--experimental",
];

/// `vitest --help`: `[value]`.
pub(super) const VITEST_OPTIONAL: &[&str] = &[
    "-u",
    "--update",
    "--api",
    "--silent",
    "--changed",
    "--inspect",
    "--inspectBrk",
    "--bail",
    "--mergeReports",
    "--listTags",
];

/// `jest --help` (jest 30): the options that are no `[boolean]`.
pub(super) const JEST_VALUE: &[&str] = &[
    "--cacheDirectory",
    "--changedSince",
    "--collectCoverageFrom",
    "-c",
    "--config",
    "--coverageDirectory",
    "--coveragePathIgnorePatterns",
    "--coverageProvider",
    "--coverageReporters",
    "--coverageThreshold",
    "--filter",
    "--globalSetup",
    "--globalTeardown",
    "--globals",
    "--haste",
    "--ignoreProjects",
    "--maxConcurrency",
    "-w",
    "--maxWorkers",
    "--moduleDirectories",
    "--moduleFileExtensions",
    "--moduleNameMapper",
    "--modulePathIgnorePatterns",
    "--modulePaths",
    "--notifyMode",
    "--openHandlesTimeout",
    "--outputFile",
    "--preset",
    "--prettierPath",
    "--projects",
    "--reporters",
    "--resolver",
    "--rootDir",
    "--roots",
    "--runner",
    "--seed",
    "--selectProjects",
    "--setupFiles",
    "--setupFilesAfterEnv",
    "--shard",
    "--snapshotSerializers",
    "--testEnvironment",
    "--testEnvironmentOptions",
    "--testFailureExitCode",
    "--testMatch",
    "-t",
    "--testNamePattern",
    "--testPathIgnorePatterns",
    "--testPathPatterns",
    "--testRegex",
    "--testResultsProcessor",
    "--testRunner",
    "--testSequencer",
    "--testTimeout",
    "--transform",
    "--transformIgnorePatterns",
    "--unmockedModulePathPatterns",
    "--watchPathIgnorePatterns",
    "--workerGracefulExitTimeout",
];

/// `bun test --help` (bun 1.4); `--bail`, `--changed` and `--parallel` take their value only
/// attached.
pub(super) const BUN_TEST_VALUE: &[&str] = &[
    "-t",
    "--test-name-pattern",
    "--timeout",
    "--rerun-each",
    "--retry",
    "--seed",
    "--coverage-reporter",
    "--coverage-dir",
    "--reporter",
    "--reporter-outfile",
    "--max-concurrency",
    "--path-ignore-patterns",
    "--parallel-delay",
    "--shard",
    "--timings",
    "-r",
    "--preload",
    "--env-file",
    "--cwd",
];

/// `playwright test --help`: `<value>`.
pub(super) const PLAYWRIGHT_VALUE: &[&str] = &[
    "--add-reporter",
    "--browser",
    "-c",
    "--config",
    "-g",
    "--grep",
    "-G",
    "--grep-invert",
    "--global-timeout",
    "-j",
    "--workers",
    "--last-failed-file",
    "--max-failures",
    "--output",
    "--project",
    "--repeat-each",
    "--reporter",
    "--retries",
    "--run-agents",
    "--shard",
    "--test-list",
    "--test-list-invert",
    "--timeout",
    "--trace",
    "--tsconfig",
    "--ui-host",
    "--ui-port",
    "--update-source-method",
];

/// `playwright test --help`: `[value]`.
pub(super) const PLAYWRIGHT_OPTIONAL: &[&str] = &[
    "--debug",
    "--only-changed",
    "--shuffle",
    "-u",
    "--update-snapshots",
];

/// `tsc --help --all` (TypeScript 7): the options that are no boolean.
pub(super) const TSC_VALUE: &[&str] = &[
    "--checkers",
    "--locale",
    "--pprofDir",
    "-p",
    "--project",
    "--baseUrl",
    "--customConditions",
    "-m",
    "--module",
    "--moduleResolution",
    "--moduleSuffixes",
    "--rootDir",
    "--rootDirs",
    "--typeRoots",
    "--types",
    "--maxNodeModuleJsDepth",
    "--tsBuildInfoFile",
    "--declarationDir",
    "--mapRoot",
    "--newLine",
    "--outDir",
    "--outFile",
    "--sourceRoot",
    "--generateCpuProfile",
    "--generateTrace",
    "--jsx",
    "--jsxFactory",
    "--jsxFragmentFactory",
    "--jsxImportSource",
    "--lib",
    "--moduleDetection",
    "--reactNamespace",
    "-t",
    "--target",
    "--watchInterval",
    "--watchFile",
    "--watchDirectory",
    "--fallbackPolling",
    "--excludeDirectories",
    "--excludeFiles",
    "--builders",
];

/// `oxlint --help`.
pub(super) const OXLINT_VALUE: &[&str] = &[
    "-c",
    "--config",
    "--tsconfig",
    "-A",
    "--allow",
    "-W",
    "--warn",
    "-D",
    "--deny",
    "-f",
    "--format",
    "--ignore-path",
    "--ignore-pattern",
    "--max-warnings",
    "--threads",
    "--debug",
    "--report-unused-disable-directives-severity",
];

/// `oxfmt --help`.
pub(super) const OXFMT_VALUE: &[&str] = &[
    "--migrate",
    "--stdin-filepath",
    "-c",
    "--config",
    "--ignore-path",
    "--threads",
];

/// `eslint --help` (eslint 9).
pub(super) const ESLINT_VALUE: &[&str] = &[
    "-c",
    "--config",
    "--parser",
    "--parser-options",
    "--rule",
    "--fix-type",
    "--stdin-filename",
    "--max-warnings",
    "-o",
    "--output-file",
    "-f",
    "--format",
    "--report-unused-disable-directives-severity",
    "--report-unused-inline-configs",
    "--cache-file",
    "--cache-location",
    "--cache-strategy",
    "--suppressions-location",
    "--print-config",
    "--concurrency",
    "--ext",
    "--global",
    "--plugin",
    "--ignore-pattern",
    "--flag",
];

/// `prettier --help` (prettier 3).
pub(super) const PRETTIER_VALUE: &[&str] = &[
    "--arrow-parens",
    "--embedded-language-formatting",
    "--end-of-line",
    "--experimental-operator-position",
    "--html-whitespace-sensitivity",
    "--object-wrap",
    "--parser",
    "--print-width",
    "--prose-wrap",
    "--quote-props",
    "--tab-width",
    "--trailing-comma",
    "--config",
    "--config-precedence",
    "--find-config-path",
    "--ignore-path",
    "--plugin",
    "--cursor-offset",
    "--range-end",
    "--range-start",
    "--cache-location",
    "--cache-strategy",
    "--file-info",
    "--log-level",
    "--stdin-filepath",
];

/// The long options of `biome check` / `lint` / `format` without a value (`biome check
/// --help`, biome 2); every other long option takes one (`--indent-style space`).
pub(super) const BIOME_FLAGS: &[&str] = &[
    "--use-server",
    "--verbose",
    "--skip-parse-errors",
    "--no-errors-on-unmatched",
    "--error-on-warnings",
    "--write",
    "--unsafe",
    "--fix",
    "--apply",
    "--apply-unsafe",
    "--profile-rules",
    "--profile-type-inference",
    "--staged",
    "--changed",
    "--watch",
    "--help",
    "--version",
    "--suppress",
];

/// npm (`npm help install`, `run`, `version`, `view`) and its config options with a value.
pub(super) const NPM_OPTIONS: &[&str] = &[
    "-w",
    "--workspace",
    "--prefix",
    "-C",
    "--registry",
    "--cache",
    "--userconfig",
    "--loglevel",
    "--omit",
    "--include",
    "--install-strategy",
    "--before",
    "--cpu",
    "--os",
    "--libc",
    "--script-shell",
    "--preid",
    "-m",
    "--message",
    "--tag",
    "--access",
    "--otp",
    "--save-prefix",
];

/// pnpm 10 (`pnpm help add`, `install`, `remove`, `update`, `run`); `-w` is
/// `--workspace-root`, no value.
pub(super) const PNPM_OPTIONS: &[&str] = &[
    "-C",
    "--dir",
    "-F",
    "--filter",
    "--filter-prod",
    "--loglevel",
    "--reporter",
    "--workspace-concurrency",
    "--changed-files-ignore-pattern",
    "--test-pattern",
    "--store-dir",
    "--virtual-store-dir",
    "--lockfile-dir",
    "--modules-dir",
    "--child-concurrency",
    "--network-concurrency",
    "--hoist-pattern",
    "--public-hoist-pattern",
    "--depth",
    "--save-catalog-name",
    "--resume-from",
    "--registry",
    "--allow-build",
    "--package",
];

/// yarn 1 (`yarn add --help`, `yarn run --help`) and yarn 2+ `dlx -p`.
pub(super) const YARN_OPTIONS: &[&str] = &[
    "--cwd",
    "--use-yarnrc",
    "--link-folder",
    "--global-folder",
    "--modules-folder",
    "--preferred-cache-folder",
    "--cache-folder",
    "--mutex",
    "--proxy",
    "--https-proxy",
    "--registry",
    "--network-concurrency",
    "--network-timeout",
    "--otp",
    "-p",
    "--package",
];

/// `yarn version --help`: `[value]`.
pub(super) const YARN_VERSION_OPTIONAL: &[&str] = &["--new-version", "--preid", "--message"];

/// `bun add|install|remove|update --help` (bun 1.4); `-c` / `--config` takes its value
/// only attached.
pub(super) const BUN_INSTALL_OPTIONS: &[&str] = &[
    "--ca",
    "--cafile",
    "--cache-dir",
    "--cwd",
    "--env-file",
    "--backend",
    "--registry",
    "--concurrent-scripts",
    "--network-concurrency",
    "--omit",
    "--linker",
    "--minimum-release-age",
    "--minimum-release-age-excludes",
    "--cpu",
    "--os",
    "--libc",
    "-F",
    "--filter",
    "--catalog",
    "--depth",
];

/// `bun build --help` (bun 1.4); `--sourcemap` and `--metafile` take their value only
/// attached.
pub(super) const BUN_BUILD_VALUE: &[&str] = &[
    "--compile-exec-argv",
    "--bytecode-order",
    "--compile-jit-policy",
    "--compile-executable-path",
    "--asset",
    "--bytecode-depth",
    "--target",
    "--outdir",
    "--outfile",
    "--banner",
    "--footer",
    "--format",
    "--root",
    "--min-chunk-size",
    "--public-path",
    "-e",
    "--external",
    "--allow-unresolved",
    "--packages",
    "--entry-naming",
    "--chunk-naming",
    "--asset-naming",
    "--conditions",
    "--env",
    "--windows-icon",
    "--windows-title",
    "--windows-publisher",
    "--windows-version",
    "--windows-description",
    "--windows-copyright",
];
