//! JavaScript and TypeScript tools: vitest, jest, playwright, prettier, biome, oxlint,
//! eslint, oxfmt, tsc (and tsgo, vue-tsc) and next.
//!
//! Each reads its options from a table that follows the tool's `--help` (version noted at
//! each table), with the parser family it uses ([`jsargs`]): an option not in the table
//! leaves the command unknown.

use super::jsargs::{self, CAC, COMMANDER, Negate, Style, YARGS};
use super::*;

/// A file a tool writes or reads without being named on the command line
/// (`eslint-suppressions.json`, `coverage/html`).
pub(super) fn implied(cx: &Cx, path: &str) -> Target {
    cx.target(&Word {
        text: path.into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    })
}

/// What tsc writes besides its output, also without emitting: a trace folder, a CPU
/// profile, the incremental build information.
fn diagnostics_files(cx: &Cx, a: &Args) -> Vec<Target> {
    a.values(&[
        "--generateTrace",
        "--generateCpuProfile",
        "--tsBuildInfoFile",
    ])
    .iter()
    .map(|w| cx.target(w))
    .collect()
}

/// `tool --help` alone (each tool reads it otherwise with its option table).
pub(super) fn lone_help(cx: &Cx) -> Option<Operation> {
    match cx.args {
        [w] if matches!(w.text.as_str(), "--help" | "-h" | "-?") => {
            Some(super::super::system::help_op(cx.name))
        }
        _ => None,
    }
}

pub(super) fn vitest(cx: &Cx) -> Option<Operation> {
    let a = jsargs::read(cx.args, VITEST, CAC)?;
    let what = match a.operands.first().map(|w| w.text.as_str()) {
        Some(sub @ ("run" | "watch" | "dev" | "bench" | "related" | "list" | "init")) => {
            format!("vitest {sub}")
        }
        _ => "vitest".to_string(),
    };
    if let Some(o) = jsargs::special(&a, &what, cx.name) {
        return Some(o);
    }
    // cac takes the first operand as the command.
    let listing = a.operands.first().is_some_and(|w| w.text == "list");
    if !listing
        && a.has(&[
            "--filesOnly",
            "--json",
            "--staticParse",
            "--staticParseConcurrency",
        ])
    {
        return None;
    }
    let mut filters = a.operands.clone();
    let mut watch = a.on(&["--watch"], "--no-watch") && !a.has(&["--run"]);
    let mut what = "the tests";
    let mut prep = "in";
    let sub = filters.first().map(|w| w.text.as_str());
    match sub {
        Some("run") => {
            filters.remove(0);
            watch = false;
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
        Some("list") => {
            filters.remove(0);
            let what = if a.has(&["--filesOnly"]) {
                "the test files"
            } else {
                "the tests"
            };
            let mut phrase = format!("list {what}");
            if !filters.is_empty() {
                phrase.push_str(&format!(" in {}", list(texts(&filters))));
            }
            // Without `--staticParse` (vitest 5 has it on) the test files run.
            let runs = a.flags.iter().any(|(f, v)| {
                f == "--no-staticParse"
                    || f == "--staticParse" && v.as_ref().is_some_and(|v| v.text == "false")
            });
            let category = if runs {
                Category::RunCode
            } else {
                Category::Print
            };
            let mut o = op(category, &phrase, "list tests");
            o.outputs = match a.value(&["--json"]) {
                Some(f) => vec![cx.target(f)],
                None => vec![Target::Stdout],
            };
            return Some(o);
        }
        Some("init" | "doctor" | "complete") => return None,
        _ => {}
    }
    // Runs no tests: merges reports, lists tags, clears the caches.
    if a.has(&[
        "--mergeReports",
        "--listTags",
        "--clearCache",
        "--standalone",
    ]) {
        return None;
    }
    let mut extra = Vec::new();
    if let Some(p) = a.value(&["--project"]) {
        extra.push(format!("project {}", q(&p.text)));
    }
    if let Some(r) = a.value(&["--root"]) {
        extra.push(format!("with the root {}", cx.show(r)));
    }
    if let Some(d) = a.value(&["--dir"]) {
        extra.push(format!("under {}", cx.show(d)));
    }
    if a.flags.iter().any(|(f, v)| {
        f == "--update"
            && v.as_ref()
                .is_none_or(|v| v.text != "false" && v.text != "none")
    }) {
        extra.push("updating the snapshots".into());
    }
    if a.on(&["--coverage", "--coverage.enabled"], "--no-coverage") {
        extra.push("with coverage".into());
    }
    let mut o = Tests {
        what,
        prep,
        filters: texts(&filters),
        matching: a.value(&["--testNamePattern"]).map(|w| w.text.clone()),
        watch,
        extra: (!extra.is_empty()).then(|| extra.join(", ")),
    }
    .op();
    o.inputs = a
        .values(&["--config"])
        .iter()
        .map(|w| cx.target(w))
        .collect();
    o.outputs = a
        .values(&["--outputFile"])
        .iter()
        .map(|w| cx.target(w))
        .collect();
    Some(o)
}

pub(super) fn jest(cx: &Cx) -> Option<Operation> {
    let a = jsargs::read(cx.args, JEST, YARGS)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    if a.has(&["--listTests"]) {
        return Some(
            op(Category::Print, "list the tests", "list tests").outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&["--showConfig"]) {
        return Some(
            op(
                Category::Print,
                "print the Jest configuration",
                "show config",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&["--clearCache"]) {
        return None;
    }
    let mut extra = Vec::new();
    if a.has(&["--updateSnapshot"]) {
        extra.push("updating the snapshots".to_string());
    }
    if a.on(&["--coverage", "--collectCoverage"], "--no-coverage") {
        extra.push("with coverage".into());
    }
    let mut o = Tests {
        what: "the tests",
        prep: if a.has(&["--findRelatedTests"]) {
            "related to"
        } else {
            "in"
        },
        filters: texts(&a.operands),
        matching: a.value(&["--testNamePattern"]).map(|w| w.text.clone()),
        watch: a.has(&["--watch", "--watchAll"]),
        extra: (!extra.is_empty()).then(|| extra.join(", ")),
    }
    .op();
    // `--config` may be JSON instead of a file.
    o.inputs = a
        .values(&["--config"])
        .iter()
        .filter(|w| !w.text.trim_start().starts_with('{'))
        .map(|w| cx.target(w))
        .collect();
    o.outputs = a
        .values(&["--outputFile"])
        .iter()
        .map(|w| cx.target(w))
        .collect();
    Some(o)
}

/// `bun test`: `rest` are the words after `test`, with bun's own options before it.
pub(super) fn bun_test(cx: &Cx, global: &Args, rest: &[Word]) -> Option<Operation> {
    let a = jsargs::read(rest, BUN_TEST, COMMANDER)?;
    if let Some(o) = jsargs::special(&a, "bun test", "bun") {
        return Some(o);
    }
    // Code instead of the tests, another folder or the workspace packages (`bun --cwd web
    // test` looks for the tests there).
    let both = [global, &a];
    let has = |names: &[&str]| both.iter().any(|x| x.has(names));
    if has(&[
        "--eval",
        "--print",
        "--revision",
        "--filter",
        "--workspaces",
    ]) || global.has(&["--cwd"])
    {
        return None;
    }
    let mut extra = Vec::new();
    if a.has(&["--update-snapshots"]) {
        extra.push("updating the snapshots".to_string());
    }
    if a.has(&["--coverage", "--coverage-reporter", "--coverage-dir"]) {
        extra.push("with coverage".into());
    }
    if let Some(d) = a.value(&["--cwd"]) {
        extra.push(format!("in {}", cx.show(d)));
    }
    let mut o = Tests {
        what: "the tests",
        prep: "in",
        filters: texts(&a.operands),
        matching: a.value(&["--test-name-pattern"]).map(|w| w.text.clone()),
        watch: has(&["--watch", "--hot"]),
        extra: (!extra.is_empty()).then(|| extra.join(", ")),
    }
    .op();
    o.outputs = a
        .values(&["--reporter-outfile", "--coverage-dir"])
        .iter()
        .map(|w| cx.target(w))
        .collect();
    let preload: Vec<&Word> = both
        .iter()
        .flat_map(|x| x.values(&["--preload", "--require", "--import"]))
        .collect();
    loading(&mut o, &preload);
    o.inputs.extend(
        both.iter()
            .flat_map(|x| x.values(&["--env-file"]))
            .map(|w| cx.target(w)),
    );
    Some(o)
}

pub(super) fn playwright(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    match sub {
        "test" => {
            let a = jsargs::read(rest, PLAYWRIGHT_TEST, COMMANDER)?;
            if let Some(o) = jsargs::special(&a, &format!("playwright {sub}"), cx.name) {
                return Some(o);
            }
            // The test files run to find the tests in them.
            if a.has(&["--list"]) {
                return Some(
                    op(Category::RunCode, "list the Playwright tests", "list tests")
                        .outputs(vec![Target::Stdout]),
                );
            }
            let mut extra = Vec::new();
            let projects = a.values(&["--project"]);
            if !projects.is_empty() {
                let word = if projects.len() == 1 {
                    "project"
                } else {
                    "projects"
                };
                extra.push(format!("{word} {}", list(quoted(&projects))));
            }
            if a.flags.iter().any(|(f, v)| {
                f == "--update-snapshots" && v.as_ref().is_none_or(|v| v.text != "none")
            }) {
                extra.push("updating the snapshots".into());
            }
            if a.has(&["--ui"]) {
                extra.push("in the UI".into());
            }
            let mut inputs: Vec<Target> = Vec::new();
            for name in [
                "--config",
                "--test-list",
                "--test-list-invert",
                "--tsconfig",
            ] {
                inputs.extend(a.values(&[name]).iter().map(|w| cx.target(w)));
            }
            let mut o = Tests {
                what: "the Playwright tests",
                prep: "in",
                filters: texts(&a.operands),
                matching: a.value(&["--grep"]).map(|w| w.text.clone()),
                watch: false,
                extra: (!extra.is_empty()).then(|| extra.join(", ")),
            }
            .op();
            o.inputs = inputs;
            o.outputs = a
                .values(&["--output"])
                .iter()
                .map(|w| cx.target(w))
                .collect();
            Some(o)
        }
        "install" | "install-deps" => {
            let a = jsargs::read(rest, PLAYWRIGHT_INSTALL, COMMANDER)?;
            if let Some(o) = jsargs::special(&a, &format!("playwright {sub}"), cx.name) {
                return Some(o);
            }
            if a.has(&["--list"]) && sub == "install" {
                return Some(
                    op(
                        Category::Print,
                        "list the installed Playwright browsers",
                        "list browsers",
                    )
                    .outputs(vec![Target::Stdout]),
                );
            }
            let browsers = match a.operands.as_slice() {
                [] => "the Playwright browsers".to_string(),
                [one] => format!("the Playwright browser {}", q(&one.text)),
                many => format!("the Playwright browsers {}", list(quoted(many))),
            };
            let what = if sub == "install-deps" {
                format!("the system dependencies of {browsers}")
            } else if a.has(&["--with-deps"]) {
                format!("{browsers} and their system dependencies")
            } else {
                browsers
            };
            if a.has(&["--dry-run"]) {
                return Some(op(
                    Category::Other,
                    &format!("check what installing {what} would do"),
                    "install browsers (dry run)",
                ));
            }
            Some(op(
                Category::Fetch,
                &format!("install {what}"),
                "install browsers",
            ))
        }
        "uninstall" => {
            let a = jsargs::read(rest, "--all --help|-h", COMMANDER)?;
            if let Some(o) = jsargs::special(&a, &format!("playwright {sub}"), cx.name) {
                return Some(o);
            }
            if !a.operands.is_empty() {
                return None;
            }
            Some(op(
                Category::Delete,
                "remove the Playwright browsers",
                "remove browsers",
            ))
        }
        "show-report" => {
            let a = jsargs::read(rest, "--host= --port= --help|-h", COMMANDER)?;
            if let Some(o) = jsargs::special(&a, &format!("playwright {sub}"), cx.name) {
                return Some(o);
            }
            let (what, inputs) = match a.operands.as_slice() {
                [] => ("the Playwright test report".to_string(), Vec::new()),
                [r] => (
                    format!("the Playwright test report {}", cx.show(r)),
                    vec![cx.target(r)],
                ),
                _ => return None,
            };
            Some(op(Category::Other, &format!("show {what}"), "show report").inputs(inputs))
        }
        "codegen" => {
            let a = jsargs::read(rest, PLAYWRIGHT_CODEGEN, COMMANDER)?;
            if let Some(o) = jsargs::special(&a, &format!("playwright {sub}"), cx.name) {
                return Some(o);
            }
            let page = match a.operands.as_slice() {
                [] => String::new(),
                [url] => format!(" on {}", q(&url.text)),
                _ => return None,
            };
            let out = a.value(&["--output"]);
            let mut o = op(
                if out.is_some() {
                    Category::Write
                } else {
                    Category::Other
                },
                &format!(
                    "record browser actions{page} as Playwright code{}",
                    out.map(|w| format!(" into {}", cx.show(w)))
                        .unwrap_or_default()
                ),
                "record code",
            );
            o.outputs = out.map(|w| cx.target(w)).into_iter().collect();
            o.inputs = a
                .values(&["--load-storage"])
                .iter()
                .map(|w| cx.target(w))
                .collect();
            for name in ["--save-storage", "--save-har"] {
                o.outputs
                    .extend(a.values(&[name]).iter().map(|w| cx.target(w)));
            }
            Some(o)
        }
        _ => None,
    }
}

pub(super) fn prettier(cx: &Cx) -> Option<Operation> {
    let a = jsargs::read(cx.args, PRETTIER, PRETTIER_STYLE)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    if a.has(&[
        "--find-config-path",
        "--file-info",
        "--support-info",
        "--stdin-filepath",
    ]) {
        return None;
    }
    let mut o = if a.has(&["--write"]) {
        format(cx, "prettier", &a.operands, false)
    } else if a.has(&["--check", "--list-different"]) {
        format(cx, "prettier", &a.operands, true)
    } else {
        let what = place(cx, &a.operands);
        op(
            Category::Transform,
            &format!("print {what} formatted with prettier"),
            "format",
        )
        .inputs(paths(cx, &a.operands))
        .outputs(vec![Target::Stdout])
    };
    let plugins = a.values(&["--plugin"]);
    if !plugins.is_empty() {
        o.phrase
            .push_str(&format!(", loading {}", list(quoted(&plugins))));
        o.category = Category::RunCode;
    }
    o.inputs.extend(
        a.values(&["--config", "--ignore-path"])
            .iter()
            .map(|w| cx.target(w)),
    );
    if a.has(&["--cache"]) {
        o.outputs.push(match a.value(&["--cache-location"]) {
            Some(w) => cx.target(w),
            None => implied(cx, "node_modules/.cache/prettier/.prettier-cache"),
        });
    }
    Some(o)
}

/// prettier's reader (minimist underneath): `--no-NAME` for its switches.
const PRETTIER_STYLE: Style = Style {
    camel: false,
    negate: Negate::Switches,
    short_attached: false,
    permute: true,
    bool_word: false,
    long_short: false,
};

/// eslint's reader (optionator): `--no-NAME` for its switches.
const ESLINT_STYLE: Style = PRETTIER_STYLE;

pub(super) fn biome(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    let table = match sub {
        "check" => BIOME_CHECK,
        "ci" => BIOME_CI,
        "format" => BIOME_FORMAT,
        "lint" => BIOME_LINT,
        "migrate" => BIOME_MIGRATE,
        "init" => BIOME_INIT,
        "rage" => BIOME_RAGE,
        "start" => BIOME_START,
        "stop" | "clean" | "explain" => "--help|-h",
        "version" => BIOME_VERSION,
        _ => return None,
    };
    let a = jsargs::read(rest, table, COMMANDER)?;
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op(&format!("biome {sub}")));
    }
    let write = a.has(&["--write", "--fix"]);
    // Read from stdin, written to stdout; staged or changed files: what git says;
    // suppression comments written into the files.
    if a.has(&[
        "--stdin-file-path",
        "--staged",
        "--changed",
        "--since",
        "--suppress",
    ]) {
        return None;
    }
    let mut o = biome_command(cx, sub, &a, write)?;
    if a.has(&["--watch"]) {
        o.phrase.push_str(" in watch mode");
    }
    o.inputs
        .extend(a.values(&["--config-path"]).iter().map(|w| cx.target(w)));
    o.outputs.extend(
        a.values(&["--reporter-file", "--log-file", "--log-path"])
            .iter()
            .map(|w| cx.target(w)),
    );
    Some(o)
}

fn biome_command(cx: &Cx, sub: &str, a: &Args, write: bool) -> Option<Operation> {
    Some(match sub {
        "lint" => lint(cx, "biome", &a.operands, write),
        "format" => format(cx, "biome", &a.operands, !write),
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
            op(
                Category::Other,
                &format!("check {what} with biome"),
                "check",
            )
            .inputs(targets)
        }
        "migrate" => {
            // `biome migrate prettier`, `eslint`: import their settings.
            let from = match a.operands.as_slice() {
                [] => None,
                [s] if matches!(s.text.as_str(), "prettier" | "eslint") => Some(s.text.as_str()),
                _ => return None,
            };
            let what = match from {
                Some(t) => format!("the {t} settings into the biome configuration"),
                None => "the biome configuration".into(),
            };
            if write {
                op(Category::Edit, &format!("migrate {what}"), "migrate")
            } else {
                op(
                    Category::Other,
                    &format!("check what migrating {what} would change"),
                    "migrate (dry run)",
                )
            }
        }
        "init" => {
            if !a.operands.is_empty() {
                return None;
            }
            let name = if a.has(&["--jsonc"]) {
                "biome.jsonc"
            } else {
                "biome.json"
            };
            let file = Word {
                text: name.into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: cx.cmd.span,
            };
            op(
                Category::Write,
                &format!("create {name}"),
                &format!("create {name}"),
            )
            .outputs(vec![cx.target(&file)])
        }
        "explain" => match a.operands.as_slice() {
            [rule] => op(
                Category::Print,
                &format!("explain the biome rule {}", q(&rule.text)),
                "explain rule",
            )
            .outputs(vec![Target::Stdout]),
            _ => return None,
        },
        "rage" if a.operands.is_empty() => op(
            Category::Print,
            "print a biome troubleshooting report",
            "report",
        )
        .outputs(vec![Target::Stdout]),
        "version" if a.operands.is_empty() => {
            op(Category::Print, "print the biome version", "version").outputs(vec![Target::Stdout])
        }
        "start" if a.operands.is_empty() => {
            op(Category::RunCode, "start the biome server", "start server")
        }
        "stop" if a.operands.is_empty() => {
            op(Category::Other, "stop the biome server", "stop server")
        }
        "clean" if a.operands.is_empty() => op(
            Category::Delete,
            "delete the biome server logs",
            "delete logs",
        ),
        _ => return None,
    })
}

pub(super) fn oxlint(cx: &Cx) -> Option<Operation> {
    let a = jsargs::read(cx.args, OXLINT, COMMANDER)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    // They don't lint (list the rules, print the configuration, start a server, write
    // `.oxlintrc.json`).
    if a.has(&["--rules"]) && a.operands.is_empty() {
        return Some(
            op(Category::Print, "list the oxlint rules", "list rules")
                .outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&["--rules", "--print-config", "--lsp", "--init"]) {
        return None;
    }
    let fix = a.has(&["--fix", "--fix-suggestions", "--fix-dangerously"]);
    let mut o = lint(cx, "oxlint", &a.operands, fix);
    o.inputs.extend(
        a.values(&["--config", "--tsconfig"])
            .iter()
            .map(|w| cx.target(w)),
    );
    Some(o)
}

pub(super) fn eslint(cx: &Cx) -> Option<Operation> {
    let a = jsargs::read(cx.args, ESLINT, ESLINT_STYLE)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    // They don't lint files (a wizard, a server, stdin, the configuration).
    if a.has(&[
        "--init",
        "--mcp",
        "--env-info",
        "--inspect-config",
        "--print-config",
        "--stdin",
    ]) {
        return None;
    }
    let mut o = lint(cx, "eslint", &a.operands, a.has(&["--fix"]));
    // Suppressions: recorded for every violation (or a rule's), or the unused removed.
    let suppress = a.has(&["--suppress-all", "--suppress-rule"]);
    if suppress || a.has(&["--prune-suppressions"]) {
        o.phrase.push_str(if suppress {
            " and record its violations as suppressions"
        } else {
            " and remove the unused suppressions"
        });
        o.category = if o.category == Category::Other {
            Category::Edit
        } else {
            o.category
        };
        o.outputs.push(match a.value(&["--suppressions-location"]) {
            Some(w) => cx.target(w),
            None => implied(cx, "eslint-suppressions.json"),
        });
    }
    // Plugins, a parser and a formatter that is not built in are code eslint loads.
    let builtin = ["stylish", "json", "json-with-metadata", "html"];
    let mut loads = a.values(&["--plugin", "--parser"]);
    loads.extend(
        a.values(&["--format"])
            .into_iter()
            .filter(|w| !builtin.contains(&w.text.as_str())),
    );
    if !loads.is_empty() {
        o.phrase
            .push_str(&format!(", loading {}", list(quoted(&loads))));
        o.category = Category::RunCode;
    }
    o.inputs
        .extend(a.values(&["--config"]).iter().map(|w| cx.target(w)));
    o.outputs
        .extend(a.values(&["--output-file"]).iter().map(|w| cx.target(w)));
    if a.has(&["--cache"]) {
        o.outputs.push(
            match a
                .value(&["--cache-location"])
                .or(a.value(&["--cache-file"]))
            {
                Some(w) => cx.target(w),
                None => implied(cx, ".eslintcache"),
            },
        );
    }
    Some(o)
}

pub(super) fn oxfmt(cx: &Cx) -> Option<Operation> {
    let a = jsargs::read(cx.args, OXFMT, COMMANDER)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    // Other modes: write `.oxfmtrc.json`, migrate a configuration, a server, stdin.
    if let Some(from) = a.value(&["--migrate"])
        && a.operands.is_empty()
        && matches!(from.text.as_str(), "prettier" | "biome")
    {
        let file = Word {
            text: ".oxfmtrc.json".into(),
            dynamic: false,
            glob: false,
            braces: false,
            quoted: false,
            span: cx.cmd.span,
        };
        return Some(
            op(
                Category::Write,
                &format!("migrate the {} configuration into .oxfmtrc.json", from.text),
                "migrate config",
            )
            .outputs(vec![cx.target(&file)]),
        );
    }
    if a.has(&["--init", "--migrate", "--lsp", "--stdin-filepath"]) {
        return None;
    }
    let check = a.has(&["--check", "--list-different"]);
    let mut o = format(cx, "oxfmt", &a.operands, check);
    o.inputs.extend(
        a.values(&["--config", "--ignore-path"])
            .iter()
            .map(|w| cx.target(w)),
    );
    Some(o)
}

pub(super) fn tsc(cx: &Cx) -> Option<Operation> {
    // `--build` must come first; its own options differ (`-v` is `--verbose` there).
    let build = cx.args.first().is_some_and(|w| {
        matches!(
            w.text.to_ascii_lowercase().as_str(),
            "-b" | "--build" | "-build"
        )
    });
    let a = if build {
        jsargs::typescript(&cx.args[1..], TSC_BUILD)?
    } else {
        jsargs::typescript(cx.args, TSC)?
    };
    if a.has(&["--help", "--all"]) {
        return Some(super::super::system::help_op(cx.name));
    }
    if a.has(&["--version"]) {
        return Some(super::super::system::version_op(cx.name));
    }
    if a.has(&["--init"]) {
        let file = Word {
            text: "tsconfig.json".into(),
            dynamic: false,
            glob: false,
            braces: false,
            quoted: false,
            span: cx.cmd.span,
        };
        return Some(
            op(
                Category::Write,
                "create tsconfig.json",
                "create tsconfig.json",
            )
            .outputs(vec![cx.target(&file)]),
        );
    }
    let project = a.value(&["--project"]);
    let of = match (cx.files_phrase(&a.operands), project) {
        (Some(files), _) => files,
        (None, Some(p)) => format!("the project {}", cx.show(p)),
        (None, None) => "the project".to_string(),
    };
    if a.has(&["--showConfig"]) && !build {
        return Some(
            op(
                Category::Print,
                &format!("print the TypeScript configuration of {of}"),
                "show config",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    if a.has(&["--listFilesOnly"]) && !build {
        return Some(
            op(
                Category::Print,
                &format!("list the files of {of}"),
                "list files",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    let mut inputs: Vec<Target> = project.map(|p| cx.target(p)).into_iter().collect();
    inputs.extend(cx.targets(&a.operands));
    if build {
        let what = match a.operands.as_slice() {
            [] => "the project".to_string(),
            [one] => format!("the project {}", cx.show(one)),
            many => format!(
                "the projects {}",
                list(many.iter().map(|w| cx.show(w)).collect())
            ),
        };
        if a.has(&["--clean"]) {
            return Some(
                op(
                    Category::Delete,
                    &format!("delete the build outputs of {what}"),
                    "clean",
                )
                .inputs(inputs),
            );
        }
        let verb = if a.has(&["--dry"]) {
            "show what building"
        } else {
            "build"
        };
        let mut phrase = format!("{verb} {what} with {}", cx.name);
        if a.has(&["--dry"]) {
            phrase.push_str(" would do");
        }
        if a.has(&["--watch"]) {
            phrase.push_str(" in watch mode");
        }
        return Some(
            op(Category::Other, &phrase, "build")
                .inputs(inputs)
                .outputs(diagnostics_files(cx, &a)),
        );
    }
    let what = of;
    let no_emit = a.on(&["--noEmit"], "--no-noEmit");
    let (verb, short) = if no_emit {
        ("type-check", "type-check")
    } else {
        ("compile", "compile")
    };
    let mut phrase = format!("{verb} {what} with {}", cx.name);
    if a.has(&["--watch"]) {
        phrase.push_str(" in watch mode");
    }
    let mut outputs = diagnostics_files(cx, &a);
    if !no_emit {
        for name in ["--outDir", "--outFile", "--declarationDir"] {
            outputs.extend(a.values(&[name]).iter().map(|w| cx.target(w)));
        }
        if let Some(d) = a.value(&["--outDir"]) {
            phrase.push_str(&format!(" into {}", cx.show(d)));
        } else if let Some(f) = a.value(&["--outFile"]) {
            phrase.push_str(&format!(" into {}", cx.show(f)));
        }
    }
    Some(
        op(Category::Other, &phrase, short)
            .inputs(inputs)
            .outputs(outputs),
    )
}

pub(super) fn next(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    let table = match sub {
        "build" => NEXT_BUILD,
        "dev" => NEXT_DEV,
        "start" => NEXT_START,
        "typegen" => "--webpack --help|-h",
        "info" => "--verbose --help|-h",
        "lint" => NEXT_LINT,
        _ => return None,
    };
    let a = jsargs::read(rest, table, COMMANDER)?;
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op(&format!("next {sub}")));
    }
    // `[directory]`: the app's folder.
    let dir = match a.operands.as_slice() {
        [] => None,
        [d] => Some(*d),
        _ => return None,
    };
    let app = match dir {
        Some(d) => format!("the Next.js app in {}", cx.show(d)),
        None => "the Next.js app".to_string(),
    };
    let of = dir
        .map(|d| format!(" of the app in {}", cx.show(d)))
        .unwrap_or_default();
    let inputs: Vec<Target> = dir.map(|d| cx.target(d)).into_iter().collect();
    Some(match sub {
        "build" => op(Category::Other, &format!("build {app}"), "build").inputs(inputs),
        "dev" => op(
            Category::RunCode,
            &format!("start the Next.js development server{of}"),
            "start dev server",
        ),
        "start" => op(
            Category::RunCode,
            &format!("start the Next.js server{of}"),
            "start server",
        ),
        "typegen" => op(
            Category::Other,
            &format!("generate the Next.js route types{of}"),
            "generate types",
        ),
        "info" if dir.is_none() => op(
            Category::Print,
            "print information about the system for Next.js bug reports",
            "info",
        )
        .outputs(vec![Target::Stdout]),
        "lint" => {
            if a.has(&["--strict"]) {
                return None;
            }
            let mut files: Vec<&Word> = a.values(&["--dir", "--file"]);
            if files.is_empty() {
                files.extend(dir);
            }
            let mut o = lint(cx, "next", &files, a.has(&["--fix"]));
            o.outputs
                .extend(a.values(&["--output-file"]).iter().map(|w| cx.target(w)));
            o
        }
        _ => return None,
    })
}

/// `vitest --help --expand-help` (vitest 5.1, cac): `<value>` as `=`, `[value]` as `=*`
/// (taken when the next word is no option: `vitest -u src` updates with the value `src`,
/// tried).
macro_rules! vitest {
    () => {
        "\
     --version|-v --root|-r= --config|-c= --update|-u=* --watch|-w --testNamePattern|-t= \
     --dir= --ui --open --api=* --api.port=* --api.host=* --api.strictPort --api.allowExec \
     --api.allowWrite --silent=* --hideSkippedTests --reporter= --outputFile= --coverage \
     --coverage.provider= --coverage.enabled --coverage.include= --coverage.exclude= \
     --coverage.clean --coverage.cleanOnRerun --coverage.reportsDirectory= \
     --coverage.reporter= --coverage.reportOnFailure --coverage.allowExternal \
     --coverage.skipFull --coverage.thresholds.100 --coverage.thresholds.perFile= \
     --coverage.thresholds.autoUpdate= --coverage.thresholds.lines= \
     --coverage.thresholds.functions= --coverage.thresholds.branches= \
     --coverage.thresholds.statements= --coverage.ignoreClassMethods= \
     --coverage.processingConcurrency= --coverage.customProviderModule= \
     --coverage.watermarks.statements= --coverage.watermarks.lines= \
     --coverage.watermarks.branches= --coverage.watermarks.functions= --coverage.changed= \
     --coverage.excludeAfterRemap --coverage.htmlDir= --coverage.autoAttachSubprocess --mode= \
     --isolate --globals --injectCjsGlobals --dom --browser= --browser.enabled \
     --browser.name= --browser.headless --browser.ui --browser.detailsPanelPosition= \
     --browser.connectTimeout= --browser.dependencySourcemaps --browser.trackUnhandledErrors \
     --browser.importMapMocks --browser.trace= --browser.traceView \
     --browser.traceView.enabled --browser.traceView.mode= --browser.traceView.recordCanvas \
     --browser.traceView.inlineImages --browser.traceView.ariaSnapshot --browser.locators= \
     --browser.locators.exact --pool= --execArgv= --vmMemoryLimit= --fileParallelism \
     --maxWorkers= --environment= --passWithNoTests --logHeapUsage --detectAsyncLeaks \
     --allowOnly --dangerouslyIgnoreUnhandledErrors --shard= --changed=* --sinceLastRun \
     --lastFailed --sequence= --sequence.shuffle --sequence.shuffle.files \
     --sequence.shuffle.tests --sequence.concurrent --sequence.seed= --sequence.hooks= \
     --sequence.setupFiles= --testTimeout= --hookTimeout= --bail=* --retry= --retry.count= \
     --retry.delay= --retry.condition= --repeats= --diff= --diff.aAnnotation= \
     --diff.aIndicator= --diff.bAnnotation= --diff.bIndicator= --diff.commonIndicator= \
     --diff.contextLines= --diff.emptyFirstOrLastLinePlaceholder= --diff.expand \
     --diff.includeChangeCounts --diff.omitAnnotationLines --diff.printBasicPrototype \
     --diff.maxDepth= --diff.truncateThreshold= --diff.truncateAnnotation= --exclude= \
     --expandSnapshotDiff --disableConsoleIntercept --typecheck --typecheck.enabled \
     --typecheck.only --typecheck.checker= --typecheck.allowJs --typecheck.ignoreSourceErrors \
     --typecheck.build --typecheck.tsconfig= --typecheck.spawnTimeout= --project|-p= \
     --slowTestThreshold= --teardownTimeout= --cache --maxConcurrency= --fsModuleCache \
     --fsModuleCachePath= --expect --expect.requireAssertions --expect.poll \
     --expect.poll.interval= --expect.poll.timeout= --printConsoleTrace --includeTaskLocation \
     --attachmentsDir= --run --no-color --clearScreen --configLoader= --standalone \
     --mergeReports=* --listTags=* --clearCache --tagsFilter= --strictTags --sharedViteServer \
     --experimental= --experimental.importDurations --experimental.importDurations.print= \
     --experimental.importDurations.limit= --experimental.importDurations.failOnDanger \
     --experimental.importDurations.thresholds \
     --experimental.importDurations.thresholds.warn= \
     --experimental.importDurations.thresholds.danger= --experimental.viteModuleRunner \
     --experimental.nodeLoader --experimental.traceTimeline --experimental.vcsProvider= \
     --experimental.recordDependencies --experimental.preParse --experimental.diagnostics \
     --experimental.diagnostics.isolate --experimental.diagnostics.environment \
     --experimental.diagnostics.import --experimental.diagnostics.transform --help|-h"
    };
}

/// `vitest list --help`: its own options besides those above.
macro_rules! vitest_list {
    () => {
        "--filesOnly --json=* --staticParse --staticParseConcurrency="
    };
}

/// Every option of vitest, `list`'s too (the handler refuses those elsewhere).
pub(super) const VITEST: &str = concat!(vitest!(), " ", vitest_list!());

/// `jest --help` (jest 30.5, yargs): `[array]` options take every word up to the next
/// option (`--testPathIgnorePatterns a src` ignores both, tried).
pub(super) const JEST: &str = "\
     --help|-h --version --all --automock --bail|-b --cache --cacheDirectory= \
     --changedFilesWithAncestor --changedSince= --ci --clearCache --clearMocks \
     --collectCoverage --collectCoverageFrom= --collectTests --color --colors --config|-c= \
     --coverage --coverageDirectory= --coveragePathIgnorePatterns=+ --coverageProvider= \
     --coverageReporters=+ --coverageThreshold= --debug --detectLeaks --detectOpenHandles \
     --errorOnDeprecated --expand|-e --filter= --findRelatedTests --forceExit --globalSetup= \
     --globalTeardown= --globals= --haste= --ignoreProjects=+ --injectGlobals --json \
     --lastCommit --listTests --logHeapUsage --maxConcurrency= --maxWorkers|-w= \
     --moduleDirectories=+ --moduleFileExtensions=+ --moduleNameMapper= \
     --modulePathIgnorePatterns=+ --modulePaths=+ --noStackTrace --notify --notifyMode= \
     --onlyChanged|-o --onlyFailures|-f --openHandlesTimeout= --outputFile= --passWithNoTests \
     --preset= --prettierPath= --projects=+ --randomize --reporters=+ --resetMocks \
     --resetModules --resolver= --restoreMocks --rootDir= --roots=+ --runInBand|-i \
     --runTestsByPath --runner= --seed= --selectProjects=+ --setupFiles=+ \
     --setupFilesAfterEnv=+ --shard= --showConfig --showSeed --silent --skipFilter \
     --snapshotSerializers=+ --testEnvironment|--env= --testEnvironmentOptions= \
     --testFailureExitCode= --testLocationInResults --testMatch=+ --testNamePattern|-t= \
     --testPathIgnorePatterns=+ --testPathPatterns=+ --testRegex=+ --testResultsProcessor= \
     --testRunner= --testSequencer= --testTimeout= --transform= --transformIgnorePatterns=+ \
     --unmockedModulePathPatterns=+ --updateSnapshot|-u --useStderr --verbose \
     --waitForUnhandledRejections --watch --watchAll --watchPathIgnorePatterns=+ --watchman \
     --workerGracefulExitTimeout= --workerThreads";

/// `bun test --help` and the runtime options of `bun --help` (bun 1.4.5); `--bail`,
/// `--changed`, `--parallel`, `--config`, `--shell` and `--inspect*` take their value
/// only attached.
pub(super) const BUN_TEST: &str = "\
     --no-orphans --timeout= --update-snapshots|-u --rerun-each= --retry= --todo --only \
     --pass-with-no-tests --concurrent --randomize --seed= --coverage --coverage-reporter= \
     --coverage-dir= --bail=? --test-name-pattern|-t= --reporter= --reporter-outfile= --dots \
     --only-failures --max-concurrency= --path-ignore-patterns= --changed=? --isolate \
     --no-isolate --parallel=? --parallel-delay= --test-worker --shard= --timings= \
     --update-timings --silent --elide-lines= --version|-v --revision --filter|-F= --bun|-b \
     --shell=? --workspaces --sequential --no-exit-on-error --watch --watch-kill-signal= \
     --hot --no-clear-screen --check --smol --interactive --preload|-r= --require= --import= \
     --inspect=? --inspect-wait=? --inspect-brk=? --cpu-prof --cpu-prof-name= --cpu-prof-dir= \
     --cpu-prof-md --cpu-prof-interval= --heap-prof --heap-prof-name= --heap-prof-dir= \
     --heap-prof-md --heap-prof-interval= --if-present --no-install --install= -i --eval|-e= \
     --print|-p= --prefer-offline --prefer-latest --port= --conditions= --fetch-preconnect= \
     --experimental-http2-fetch --experimental-http3-fetch --max-http-header-size= \
     --insecure-http-parser --dns-result-order= --experimental-stream-iter --expose-gc \
     --no-deprecation --throw-deprecation --no-warnings --trace-warnings --trace-deprecation \
     --pending-deprecation --redirect-warnings= --disable-warning= --title= \
     --zero-fill-buffers --use-system-ca --use-openssl-ca --use-bundled-ca --redis-preconnect \
     --sql-preconnect --no-addons --no-ffi-cc --unhandled-rejections= --console-depth= \
     --user-agent= --cron-title= --cron-period= --main-fields= --preserve-symlinks \
     --preserve-symlinks-main --extension-order= --tsconfig-override= --define|-d= --drop= \
     --feature= --loader|-l= --no-macros --jsx-factory= --jsx-fragment= --jsx-import-source= \
     --jsx-runtime= --jsx-side-effects --ignore-dce-annotations --env-file= --no-env-file \
     --cwd= --config|-c=? --help|-h";

/// `playwright test --help` (Playwright 1.66, commander); `--project <name...>` takes
/// every word up to the next option.
pub(super) const PLAYWRIGHT_TEST: &str = "\
     --add-reporter= --browser= --config|-c= --debug=* --fail-on-flaky-tests --forbid-only \
     --fully-parallel --grep|-g= --grep-invert|-G= --global-timeout= --headed \
     --ignore-snapshots --workers|-j= --last-failed --last-failed-file= --list \
     --max-failures= --no-deps --only-changed=* --output= --pass-with-no-tests --project=+ \
     --quiet --repeat-each= --reporter= --retries= --run-agents= --shard= --shuffle=* \
     --test-list= --test-list-invert= --timeout= --trace= --tsconfig= --update-snapshots|-u=* \
     --ui --ui-host= --ui-port= --update-source-method= -x --help|-h";

/// `playwright install --help`, `install-deps --help` (Playwright 1.66).
pub(super) const PLAYWRIGHT_INSTALL: &str = "\
     --with-deps --dry-run --list --force --only-shell --no-shell --no-progress --no-remove \
     --help|-h";

/// `playwright codegen --help` (Playwright 1.66).
pub(super) const PLAYWRIGHT_CODEGEN: &str = "\
     --output|-o= --target= --test-id-attribute= --browser|-b= --block-service-workers \
     --channel= --color-scheme= --device= --geolocation= --http-credentials= \
     --ignore-https-errors --load-storage= --lang= --proxy-server= --proxy-bypass= \
     --save-har= --save-har-glob= --save-storage= --timezone= --timeout= --user-agent= \
     --user-data-dir= --viewport-size= --help|-h";

/// `prettier --help` (prettier 3.10).
pub(super) const PRETTIER: &str = "\
     --check|-c --list-different|-l --write|-w --arrow-parens= --bracket-same-line \
     --no-bracket-spacing --embedded-language-formatting= --end-of-line= \
     --experimental-operator-position= --no-experimental-ternaries \
     --html-whitespace-sensitivity= --jsx-single-quote --object-wrap= --parser= \
     --print-width= --prose-wrap= --quote-props= --no-semi --single-attribute-per-line \
     --single-quote --tab-width= --trailing-comma= --use-tabs --vue-indent-script-and-style \
     --config= --no-config --config-precedence= --no-editorconfig --find-config-path= \
     --ignore-path= --plugin= --with-node-modules --cursor-offset= --range-end= \
     --range-start= --cache --cache-location= --cache-strategy= --check-ignore-pragma \
     --no-color --no-error-on-unmatched-pattern --file-info= --help|-h=* --ignore-unknown|-u \
     --insert-pragma --log-level= --require-pragma --stdin-filepath= --support-info \
     --version|-v";

/// `oxlint --help` (oxlint 1.97, bpaf).
pub(super) const OXLINT: &str = "\
     --config|-c= --tsconfig= --init --allow|-A= --warn|-W= --deny|-D= \
     --disable-unicorn-plugin --disable-oxc-plugin --disable-typescript-plugin \
     --import-plugin --react-plugin --jsdoc-plugin --jest-plugin --vitest-plugin \
     --jsx-a11y-plugin --nextjs-plugin --react-perf-plugin --promise-plugin --node-plugin \
     --vue-plugin --fix --fix-suggestions --fix-dangerously --ignore-path= --ignore-pattern= \
     --no-ignore --quiet --deny-warnings --max-warnings= --format|-f= --debug= --silent \
     --no-error-on-unmatched-pattern --threads= --print-config \
     --report-unused-disable-directives --report-unused-disable-directives-severity= --rules \
     --lsp --disable-nested-config --type-aware --type-check --help|-h --version|-V";

/// `oxfmt --help` (oxfmt 0.83, bpaf); `--no-ignore` takes a value only attached.
pub(super) const OXFMT: &str = "\
     --init --migrate= --lsp --stdin-filepath= --write --check --list-different --config|-c= \
     --disable-nested-config --ignore-path= --with-node-modules --no-ignore=? \
     --no-error-on-unmatched-pattern --threads= --help|-h --version|-V";

/// `eslint --help` (eslint 10.17, optionator): `[String]` options take one value each
/// time.
pub(super) const ESLINT: &str = "\
     --no-config-lookup --config|-c= --inspect-config --ext= --global= --parser= \
     --parser-options= --plugin= --rule= --fix --fix-dry-run --fix-type= --no-ignore \
     --ignore-pattern= --stdin --stdin-filename= --quiet --max-warnings= --output-file|-o= \
     --format|-f= --color --no-inline-config --report-unused-disable-directives \
     --report-unused-disable-directives-severity= --report-unused-inline-configs= --cache \
     --cache-file= --cache-location= --cache-strategy= --suppress-all --suppress-rule= \
     --suppressions-location= --prune-suppressions --pass-on-unpruned-suppressions --init \
     --env-info --no-error-on-unmatched-pattern --exit-on-fatal-error --no-warn-ignored \
     --pass-on-no-patterns --debug --help|-h --version|-v --print-config= --stats --flag= \
     --mcp --concurrency= --ignore --inline-config --error-on-unmatched-pattern \
     --warn-ignored --config-lookup";

/// `tsc --help --all` (TypeScript 7.0, the same with tsgo) and the options TypeScript 5.9
/// has besides; names in any case, `-name` like `--name`.
pub(super) const TSC: &str = "\
     --all --build|-b --checkers= --help|-h|-? --ignoreConfig --init --listFilesOnly \
     --locale= --pprofDir= --project|-p= --quiet|-q --showConfig --singleThreaded \
     --version|-v --watch|-w --allowArbitraryExtensions --allowImportingTsExtensions \
     --allowUmdGlobalAccess --baseUrl= --customConditions= --module|-m= --moduleResolution= \
     --moduleSuffixes= --noResolve --noUncheckedSideEffectImports --resolveJsonModule \
     --resolvePackageJsonExports --resolvePackageJsonImports \
     --rewriteRelativeImportExtensions --rootDir= --rootDirs= --typeRoots= --types= --allowJs \
     --checkJs --maxNodeModuleJsDepth= --allowSyntheticDefaultImports --erasableSyntaxOnly \
     --esModuleInterop --forceConsistentCasingInFileNames --isolatedDeclarations \
     --isolatedModules --preserveSymlinks --verbatimModuleSyntax --allowUnreachableCode \
     --allowUnusedLabels --alwaysStrict --deduplicatePackages --exactOptionalPropertyTypes \
     --noFallthroughCasesInSwitch --noImplicitAny --noImplicitOverride --noImplicitReturns \
     --noImplicitThis --noPropertyAccessFromIndexSignature --noUncheckedIndexedAccess \
     --noUnusedLocals --noUnusedParameters --stableTypeOrdering --strict \
     --strictBindCallApply --strictBuiltinIteratorReturn --strictFunctionTypes \
     --strictNullChecks --strictPropertyInitialization --useUnknownInCatchVariables \
     --assumeChangesOnlyAffectDirectDependencies --composite --disableReferencedProjectLoad \
     --disableSolutionSearching --disableSourceOfProjectReferenceRedirect --incremental|-i \
     --tsBuildInfoFile= --declaration|-d --declarationDir= --declarationMap \
     --downlevelIteration --emitBOM --emitDeclarationOnly --importHelpers --inlineSourceMap \
     --inlineSources --mapRoot= --newLine= --noEmit --noEmitHelpers --noEmitOnError --outDir= \
     --outFile= --preserveConstEnums --removeComments --sourceMap --sourceRoot= \
     --stripInternal --diagnostics --explainFiles --extendedDiagnostics --generateCpuProfile= \
     --generateTrace= --listEmittedFiles --listFiles --noCheck --traceResolution \
     --disableSizeLimit --emitDecoratorMetadata --experimentalDecorators --jsx= --jsxFactory= \
     --jsxFragmentFactory= --jsxImportSource= --lib= --libReplacement --moduleDetection= \
     --noLib --reactNamespace= --target|-t= --useDefineForClassFields --noErrorTruncation \
     --preserveWatchOutput --pretty --skipDefaultLibCheck --skipLibCheck --watchInterval= \
     --watchFile= --watchDirectory= --fallbackPolling= --synchronousWatchDirectory \
     --excludeDirectories= --excludeFiles= --charset= --importsNotUsedAsValues= \
     --keyofStringsOnly --noImplicitUseStrict --noStrictGenericChecks --out= \
     --preserveValueImports --suppressExcessPropertyErrors --suppressImplicitAnyIndexErrors";

/// `tsc --build`: its own options (`-v` is `--verbose`, `-d` `--dry`) and those of `TSC`
/// that work in it.
pub(super) const TSC_BUILD: &str = "\
     --build|-b --verbose|-v --dry|-d --force|-f --clean --builders= --stopBuildOnErrors \
     --help|-h|-? --watch|-w --preserveWatchOutput --listFiles --explainFiles \
     --listEmittedFiles --pretty --traceResolution --diagnostics --extendedDiagnostics \
     --generateCpuProfile= --generateTrace= --incremental|-i --declaration --declarationMap \
     --emitDeclarationOnly --sourceMap --inlineSourceMap --quiet|-q --singleThreaded \
     --checkers= --locale= --pprofDir= --noCheck --noEmit --skipLibCheck --sourceMap \
     --stopBuildOnErrors --assumeChangesOnlyAffectDirectDependencies";

/// `next build --help` (Next.js 16.5, commander).
pub(super) const NEXT_BUILD: &str = "\
     --analyze --debug|-d --debug-prerender --no-mangling --profile --experimental-app-only \
     --turbo --turbopack --webpack --custom-webpack --experimental-build-mode=* \
     --experimental-debug-memory-usage --experimental-upload-trace= \
     --experimental-next-config-strip-types --debug-build-paths= --experimental-cpu-prof \
     --internal-trace=* --help|-h";

/// `next dev --help` (Next.js 16.5).
pub(super) const NEXT_DEV: &str = "\
     --inspect=* --turbo --turbopack --webpack --custom-webpack --port|-p= --hostname|-H= \
     --disable-source-maps --experimental-https --experimental-https-key= \
     --experimental-https-cert= --experimental-https-ca= --no-server-fast-refresh \
     --experimental-upload-trace= --experimental-next-config-strip-types \
     --experimental-cpu-prof --internal-trace=* --help|-h";

/// `next start --help` (Next.js 16.5).
pub(super) const NEXT_START: &str = "\
     --port|-p= --hostname|-H= --keepAliveTimeout= --experimental-next-config-strip-types \
     --experimental-cpu-prof --experimental-new-server --help|-h";

/// `next lint --help` (Next.js 15.5; removed in 16): `<x...>` take every word up to the
/// next option.
pub(super) const NEXT_LINT: &str = "\
     --dir|-d=+ --file=+ --ext=% --config|-c= --resolve-plugins-relative-to= --strict \
     --rulesdir=+ --fix --fix-type= --ignore-path= --no-ignore --quiet --max-warnings=* \
     --output-file|-o= --format|-f= --no-inline-config \
     --report-unused-disable-directives-severity= --no-cache --cache-location= \
     --cache-strategy=* --error-on-unmatched-pattern --help|-h";

// The option tables of biome (`biome <command> --help`, biome 2.6), shared between its
// commands.

macro_rules! biome_common {
    () => {
        "--json-parse-allow-comments= --json-parse-allow-trailing-commas= \
         --css-parse-css-modules= --css-parse-tailwind-directives= --vcs-enabled= \
         --vcs-client-kind= --vcs-use-ignore-file= --vcs-root= --vcs-default-branch= \
         --files-max-size= --files-ignore-unknown= --colors= --use-server --verbose \
         --config-path= --max-diagnostics= --skip-parse-errors --no-errors-on-unmatched \
         --error-on-warnings --reporter= --reporter-file= --diagnostic-level= --log-file= \
         --log-prefix-name= --log-path= --log-level= --log-kind= --changed --since= --help|-h"
    };
}

macro_rules! biome_formatter {
    () => {
        "--format-with-errors= --indent-style= --indent-width= --line-ending= --line-width= \
         --attribute-position= --bracket-same-line= --bracket-spacing= --delimiter-spacing= \
         --expand= --trailing-newline= --use-editorconfig= --javascript-formatter-enabled= \
         --jsx-quote-style= --quote-properties= --trailing-commas= --semicolons= \
         --arrow-parentheses= --javascript-formatter-indent-style= \
         --javascript-formatter-indent-width= --javascript-formatter-line-ending= \
         --javascript-formatter-line-width= --javascript-formatter-quote-style= \
         --javascript-formatter-attribute-position= --javascript-formatter-bracket-spacing= \
         --javascript-formatter-delimiter-spacing= --javascript-formatter-expand= \
         --javascript-formatter-operator-linebreak= --javascript-formatter-trailing-newline= \
         --graphql-formatter-enabled= --graphql-formatter-indent-style= \
         --graphql-formatter-indent-width= --graphql-formatter-line-ending= \
         --graphql-formatter-line-width= --graphql-formatter-quote-style= \
         --graphql-formatter-trailing-newline= --css-formatter-enabled= \
         --css-formatter-indent-style= --css-formatter-indent-width= \
         --css-formatter-line-ending= --css-formatter-line-width= --css-formatter-quote-style= \
         --css-formatter-delimiter-spacing= --css-formatter-trailing-newline= \
         --html-formatter-enabled= --html-formatter-indent-style= \
         --html-formatter-indent-width= --html-formatter-line-ending= \
         --html-formatter-line-width= --html-formatter-attribute-position= \
         --html-formatter-bracket-same-line= --html-formatter-whitespace-sensitivity= \
         --html-formatter-indent-script-and-style= --html-formatter-self-close-void-elements= \
         --html-formatter-trailing-newline= --md-formatter-enabled= \
         --md-formatter-indent-style= --md-formatter-indent-width= --md-formatter-line-width= \
         --md-formatter-trailing-newline= --md-formatter-line-ending= \
         --md-formatter-prose-wrap= --md-formatter-format-embeds= --yaml-formatter-enabled= \
         --yaml-formatter-indent-width= --yaml-formatter-line-width= \
         --yaml-formatter-quote-style= --yaml-formatter-bracket-spacing= \
         --yaml-formatter-trailing-newline= --yaml-formatter-line-ending= \
         --json-formatter-enabled= --json-formatter-indent-style= \
         --json-formatter-indent-width= --json-formatter-line-ending= \
         --json-formatter-line-width= --json-formatter-trailing-commas= \
         --json-formatter-expand= --json-formatter-bracket-spacing= \
         --json-formatter-delimiter-spacing= --json-formatter-trailing-newline="
    };
}

macro_rules! biome_check_own {
    () => {
        "--md-parse-frontmatter= --jsx-everywhere= --javascript-linter-enabled= \
         --javascript-assist-enabled= --json-linter-enabled= --json-assist-enabled= \
         --css-linter-enabled= --css-assist-enabled= --md-linter-enabled= --md-analyze-embeds= \
         --yaml-linter-enabled= --graphql-linter-enabled= --graphql-assist-enabled= \
         --grit-formatter-enabled= --grit-formatter-indent-style= \
         --grit-formatter-indent-width= --grit-formatter-line-ending= \
         --grit-formatter-line-width= --grit-formatter-trailing-newline= --grit-linter-enabled= \
         --grit-assist-enabled= --html-linter-enabled= --html-assist-enabled= --assist-enabled= \
         --write --unsafe --fix --formatter-enabled= --linter-enabled= --enforce-assist= \
         --profile-rules --profile-type-inference --stdin-file-path= --staged --only= --skip= \
         --watch"
    };
}

macro_rules! biome_ci_own {
    () => {
        "--jsx-everywhere= --javascript-linter-enabled= --javascript-assist-enabled= \
         --json-linter-enabled= --json-assist-enabled= --css-linter-enabled= \
         --css-assist-enabled= --md-parse-frontmatter= --md-linter-enabled= \
         --md-analyze-embeds= --yaml-linter-enabled= --graphql-linter-enabled= \
         --graphql-assist-enabled= --grit-formatter-enabled= --grit-formatter-indent-style= \
         --grit-formatter-indent-width= --grit-formatter-line-ending= \
         --grit-formatter-line-width= --grit-formatter-trailing-newline= --grit-linter-enabled= \
         --grit-assist-enabled= --html-linter-enabled= --html-assist-enabled= --assist-enabled= \
         --formatter-enabled= --linter-enabled= --enforce-assist= --threads= --only= --skip="
    };
}

macro_rules! biome_format_own {
    () => {
        "--stdin-file-path= --write --fix --staged --watch"
    };
}

macro_rules! biome_lint_own {
    () => {
        "--md-parse-frontmatter= --javascript-linter-enabled= --json-linter-enabled= \
         --css-linter-enabled= --graphql-linter-enabled= --md-linter-enabled= --write --unsafe \
         --fix --suppress --reason= --md-analyze-embeds= --only= --skip= --stdin-file-path= \
         --staged --profile-rules --profile-type-inference --watch"
    };
}

macro_rules! biome_migrate {
    () => {
        "--colors= --use-server --verbose --config-path= --max-diagnostics= --skip-parse-errors \
         --no-errors-on-unmatched --error-on-warnings --reporter= --reporter-file= \
         --diagnostic-level= --log-file= --log-prefix-name= --log-path= --log-level= \
         --log-kind= --write --fix --help|-h"
    };
}

macro_rules! biome_rage {
    () => {
        "--colors= --use-server --verbose --config-path= --max-diagnostics= --skip-parse-errors \
         --no-errors-on-unmatched --error-on-warnings --reporter= --reporter-file= \
         --diagnostic-level= --log-file= --log-prefix-name= --log-path= --log-level= \
         --log-kind= --daemon-logs --formatter --linter --help|-h"
    };
}

macro_rules! biome_start {
    () => {
        "--log-file= --log-prefix-name= --log-path= --log-level= --log-kind= --watcher-kind= \
         --watcher-polling-interval= --help|-h"
    };
}

macro_rules! biome_version {
    () => {
        "--colors= --use-server --verbose --config-path= --max-diagnostics= --skip-parse-errors \
         --no-errors-on-unmatched --error-on-warnings --reporter= --reporter-file= \
         --diagnostic-level= --help|-h"
    };
}

macro_rules! biome_init {
    () => {
        "--jsonc --git --help|-h"
    };
}

/// `biome check --help` (biome 2.6, bpaf).
pub(super) const BIOME_CHECK: &str = concat!(
    biome_common!(),
    " ",
    biome_formatter!(),
    " ",
    biome_check_own!()
);

/// `biome ci --help`.
pub(super) const BIOME_CI: &str = concat!(
    biome_common!(),
    " ",
    biome_formatter!(),
    " ",
    biome_ci_own!()
);

/// `biome format --help`.
pub(super) const BIOME_FORMAT: &str = concat!(
    biome_common!(),
    " ",
    biome_formatter!(),
    " ",
    biome_format_own!()
);

/// `biome lint --help`.
pub(super) const BIOME_LINT: &str = concat!(biome_common!(), " ", biome_lint_own!());

/// `biome migrate --help`.
pub(super) const BIOME_MIGRATE: &str = biome_migrate!();

/// `biome init --help`.
pub(super) const BIOME_INIT: &str = biome_init!();

/// `biome rage --help`.
pub(super) const BIOME_RAGE: &str = biome_rage!();

/// `biome start --help`.
pub(super) const BIOME_START: &str = biome_start!();

/// `biome version --help`.
pub(super) const BIOME_VERSION: &str = biome_version!();
