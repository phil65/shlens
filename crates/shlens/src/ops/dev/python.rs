//! Python tools: pytest, ruff, mypy, uv.

use super::*;

pub(super) fn pytest(cx: &Cx) -> Operation {
    let a = Args::parse_optional(cx.args, PYTEST_VALUE, PYTEST_OPTIONAL);
    let listing = a.has(&["--collect-only", "--co"]);
    let what = if listing {
        "the tests"
    } else if a.has(&["--lf", "--last-failed"]) {
        "the tests that failed last time"
    } else {
        "the tests"
    };
    // `file::Class::test` ids: the file is read.
    let files: Vec<Word> = a
        .operands
        .iter()
        .filter_map(|w| {
            let file = w.text.split("::").next().unwrap_or("");
            (!file.is_empty()).then(|| Word {
                text: file.to_string(),
                ..(*w).clone()
            })
        })
        .collect();
    let inputs = files.iter().map(|w| cx.target(w)).collect();
    let tail = |phrase: String| -> String {
        let mut phrase = phrase;
        if let Some(k) = a.value(&["-k"]) {
            phrase.push_str(&format!(" matching {}", q(&k.text)));
        }
        if let Some(m) = a.value(&["-m"]) {
            phrase.push_str(&format!(" marked {}", q(&m.text)));
        }
        if a.has(&["-x", "--exitfirst"]) {
            phrase.push_str(", stop at the first failure");
        }
        phrase
    };
    let verb = if listing { "list" } else { "run" };
    let head = match a.operands.as_slice() {
        // `pytest tests/test_api.py::test_login`
        [one] if !listing && one.text.contains("::") => {
            match (one.text.split_once("::"), files.first()) {
                (Some((_, test)), Some(file)) if !test.is_empty() => {
                    format!("run {} in {}", q(test), cx.show(file))
                }
                _ => format!("{verb} {what} in {}", cx.show(one)),
            }
        }
        [] => format!("{verb} {what}"),
        ops => format!(
            "{verb} {what} in {}",
            list(ops.iter().map(|w| cx.show(w)).collect())
        ),
    };
    let short = if listing { "list tests" } else { "run tests" };
    let category = if listing {
        Category::Other
    } else {
        Category::RunCode
    };
    op(category, &tail(head), short).inputs(inputs)
}

pub(super) fn ruff(cx: &Cx) -> Option<Operation> {
    let sub = cx.args.first()?.text.as_str();
    let rest = cx.args.get(1..).unwrap_or_default();
    let value = if sub == "format" {
        RUFF_FORMAT_VALUE
    } else {
        RUFF_CHECK_VALUE
    };
    let a = Args::parse(rest, value);
    match sub {
        "check" => {
            let fix = a.has(&["--fix", "--fix-only"]) && !a.has(&["--no-fix", "--diff"]);
            Some(lint(cx, "ruff", &a.operands, fix))
        }
        "format" => {
            let check = a.has(&["--check", "--diff"]);
            Some(format(cx, "ruff", &a.operands, check))
        }
        _ => None,
    }
}

pub(super) fn mypy(cx: &Cx) -> Operation {
    let a = cx.parse(MYPY_VALUE);
    let modules = a.values(&["-p", "--package", "-m", "--module"]);
    let project = if a.has(&["-c", "--command"]) {
        "the given code".to_string()
    } else if !modules.is_empty() {
        list(modules.iter().map(|w| q(&w.text)).collect())
    } else {
        "the project".to_string()
    };
    type_check(cx, "mypy", &a.operands, Some(project))
}

pub(super) fn uv(cx: &Cx) -> Option<Operation> {
    let i = subcommand(cx.args, UV_GLOBAL_VALUE)?;
    let sub = cx.args.get(i)?.text.as_str();
    let rest = cx.args.get(i + 1..).unwrap_or_default();
    let parse = |value: &[&str]| Args::parse(rest, value);
    Some(match sub {
        "sync" => op(
            Category::Fetch,
            "install the project's dependencies",
            "install dependencies",
        ),
        "add" | "remove" => {
            let a = parse(if sub == "add" {
                UV_ADD_VALUE
            } else {
                UV_REMOVE_VALUE
            });
            if a.operands.is_empty() {
                return None;
            }
            let group = if a.has(&["--dev"]) {
                "the dev dependencies".to_string()
            } else if let Some(g) = a.value(&["--group"]) {
                format!("the dependency group {}", q(&g.text))
            } else if let Some(e) = a.value(&["--optional"]) {
                format!("the optional dependencies {}", q(&e.text))
            } else {
                "the dependencies".to_string()
            };
            let names = list(quoted(&a.operands));
            if sub == "add" {
                op(
                    Category::Edit,
                    &format!("add {names} to {group}"),
                    "add dependency",
                )
            } else {
                op(
                    Category::Edit,
                    &format!("remove {names} from {group}"),
                    "remove dependency",
                )
            }
        }
        "lock" => {
            let a = parse(UV_LOCK_VALUE);
            let upgraded = a.values(&["-P", "--upgrade-package"]);
            if a.has(&["--check", "--locked"]) {
                op(
                    Category::Other,
                    "check that the lock file is up to date",
                    "check lock file",
                )
            } else if a.has(&["-U", "--upgrade"]) {
                op(
                    Category::Edit,
                    "upgrade all packages in the lock file",
                    "upgrade",
                )
            } else if !upgraded.is_empty() {
                op(
                    Category::Edit,
                    &format!("upgrade {} in the lock file", list(quoted(&upgraded))),
                    "upgrade",
                )
            } else {
                op(Category::Edit, "update the lock file", "lock")
            }
        }
        "pip" => uv_pip(cx, rest)?,
        "help" => {
            let topic: Vec<&str> = rest
                .iter()
                .map(|w| w.text.as_str())
                .take_while(|t| !t.starts_with('-'))
                .take(2)
                .collect();
            let what = std::iter::once("uv")
                .chain(topic)
                .collect::<Vec<_>>()
                .join(" ");
            op(
                Category::Print,
                &format!("show the help of {}", q(&what)),
                "help",
            )
            .outputs(vec![Target::Stdout])
        }
        "export" => {
            // Paths are relative to the folder `--directory` moves to.
            if has_directory(cx.args) {
                return None;
            }
            let a = parse(UV_EXPORT_VALUE);
            if !a.operands.is_empty() {
                return None;
            }
            match a.value(&["-o", "--output-file"]) {
                Some(out) => op(
                    Category::Write,
                    &format!("export the locked dependencies to {}", cx.show(out)),
                    "export",
                )
                .outputs(vec![cx.target(out)]),
                None => op(
                    Category::Print,
                    "print the locked dependencies as requirements",
                    "export",
                )
                .outputs(vec![Target::Stdout]),
            }
        }
        "build" => {
            let a = parse(UV_BUILD_VALUE);
            let phrase = match a.value(&["--package"]) {
                Some(p) => format!("build the package {}", q(&p.text)),
                None => "build the package".to_string(),
            };
            op(Category::Other, &phrase, "build")
        }
        "version" => {
            let a = parse(UV_VERSION_VALUE);
            let bumps = a.values(&["--bump"]);
            if !bumps.is_empty() {
                op(
                    Category::Edit,
                    &format!("bump the project version ({})", texts(&bumps).join(", ")),
                    "bump version",
                )
            } else if let Some(v) = a.operands.first() {
                op(
                    Category::Edit,
                    &format!("set the project version to {}", v.text),
                    "set version",
                )
            } else {
                op(Category::Print, "print the project version", "version")
                    .outputs(vec![Target::Stdout])
            }
        }
        "publish" => publish(&parse(UV_PUBLISH_VALUE), &["--dry-run"], "the package"),
        "tree" => op(
            Category::Print,
            "show the dependency tree",
            "dependency tree",
        )
        .outputs(vec![Target::Stdout]),
        "venv" => {
            let a = parse(UV_VENV_VALUE);
            match a.operands.first() {
                Some(dir) => op(
                    Category::Write,
                    &format!("create a virtual environment in {}", cx.show(dir)),
                    "create venv",
                )
                .outputs(vec![cx.target(dir)]),
                None => op(
                    Category::Write,
                    "create a virtual environment",
                    "create venv",
                ),
            }
        }
        "python" => {
            let sub = rest.first()?.text.as_str();
            let value = match sub {
                "install" => UV_PYTHON_INSTALL_VALUE,
                "find" => UV_PYTHON_FIND_VALUE,
                _ => UV_PYTHON_PIN_VALUE,
            };
            let a = Args::parse(rest.get(1..).unwrap_or_default(), value);
            let versions = texts(&a.operands).join(", ");
            match sub {
                "list" => op(Category::Print, "list the Python versions", "list Pythons"),
                "install" if versions.is_empty() => {
                    op(Category::Fetch, "install Python", "install Python")
                }
                "install" => op(
                    Category::Fetch,
                    &format!("install Python {versions}"),
                    "install Python",
                ),
                "find" => op(
                    Category::Find,
                    &format!("find a Python interpreter{}", suffix_space(&versions)),
                    "find Python",
                ),
                "pin" if !versions.is_empty() => op(
                    Category::Write,
                    &format!("pin the Python version to {versions}"),
                    "pin Python",
                ),
                _ => return None,
            }
        }
        "cache" => match rest.first()?.text.as_str() {
            "dir" => op(Category::Print, "print the uv cache folder", "cache dir")
                .outputs(vec![Target::Stdout]),
            "clean" => op(Category::Delete, "clear the uv cache", "clear cache"),
            "prune" => op(Category::Delete, "prune the uv cache", "prune cache"),
            _ => return None,
        },
        "tool" => {
            let sub = rest.first()?.text.as_str();
            let value = match sub {
                "install" => UV_TOOL_INSTALL_VALUE,
                "upgrade" => UV_TOOL_UPGRADE_VALUE,
                _ => UV_TOOL_UNINSTALL_VALUE,
            };
            let a = Args::parse(rest.get(1..).unwrap_or_default(), value);
            let names = list(quoted(&a.operands));
            match sub {
                "install" if !a.operands.is_empty() => op(
                    Category::Fetch,
                    &format!("install the tool {names}"),
                    "install tool",
                ),
                "upgrade" if a.has(&["--all"]) => {
                    op(Category::Fetch, "upgrade all tools", "upgrade tools")
                }
                "upgrade" if !a.operands.is_empty() => op(
                    Category::Fetch,
                    &format!("upgrade the tool {names}"),
                    "upgrade tool",
                ),
                "uninstall" if !a.operands.is_empty() => op(
                    Category::Other,
                    &format!("uninstall the tool {names}"),
                    "uninstall tool",
                ),
                "list" => op(Category::Print, "list the installed tools", "list tools"),
                _ => return None,
            }
        }
        "self" if rest.first().is_some_and(|w| w.text == "update") => {
            op(Category::Fetch, "update uv", "update uv")
        }
        "init" => {
            let a = parse(UV_INIT_VALUE);
            match a.operands.first() {
                Some(dir) => op(
                    Category::Write,
                    &format!("create a Python project in {}", cx.show(dir)),
                    "create project",
                )
                .outputs(vec![cx.target(dir)]),
                None => op(Category::Write, "create a Python project", "create project"),
            }
        }
        _ => return None,
    })
}

/// `--directory` anywhere: uv runs in that folder, so paths are relative to it.
pub(super) fn has_directory(args: &[Word]) -> bool {
    args.iter()
        .any(|w| w.text == "--directory" || w.text.starts_with("--directory="))
}

pub(super) fn suffix_space(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!(" {s}")
    }
}

/// `uv pip …`: `rest` are the words after `pip`.
pub(super) fn uv_pip(cx: &Cx, rest: &[Word]) -> Option<Operation> {
    let sub = rest.first()?.text.as_str();
    let value = match sub {
        "install" => UV_PIP_INSTALL_VALUE,
        "sync" => UV_PIP_SYNC_VALUE,
        "uninstall" => UV_PIP_UNINSTALL_VALUE,
        "compile" => UV_PIP_COMPILE_VALUE,
        "tree" => UV_PIP_TREE_VALUE,
        "check" => UV_PIP_CHECK_VALUE,
        _ => UV_PIP_SHOW_VALUE,
    };
    let a = Args::parse(rest.get(1..).unwrap_or_default(), value);
    Some(match sub {
        "install" | "sync" => {
            let mut what = quoted(&a.operands);
            what.extend(
                a.values(&["-e", "--editable"])
                    .iter()
                    .map(|w| format!("{} (editable)", q(&w.text))),
            );
            let requirements = a.values(&["-r", "--requirements", "--requirement"]);
            if !requirements.is_empty() {
                what.push(format!(
                    "the packages in {}",
                    list(requirements.iter().map(|w| cx.show(w)).collect())
                ));
            }
            let inputs = requirements.iter().map(|w| cx.target(w)).collect();
            if what.is_empty() {
                return None;
            }
            op(
                Category::Fetch,
                &format!("install {}", list(what)),
                "install",
            )
            .inputs(inputs)
        }
        "check" if a.operands.is_empty() => op(
            Category::Other,
            "check that the installed packages have compatible dependencies",
            "check packages",
        ),
        "tree" if a.operands.is_empty() => {
            let of = match a.values(&["--package"]).as_slice() {
                [] => "the installed packages".to_string(),
                many => list(quoted(many)),
            };
            let notes = if a.has(&["--invert", "--reverse"]) {
                " (inverted)"
            } else {
                ""
            };
            op(
                Category::Print,
                &format!("show the dependency tree of {of}{notes}"),
                "dependency tree",
            )
            .outputs(vec![Target::Stdout])
        }
        "compile" => {
            // Only the options of `uv pip compile --help`: a hidden or unknown one may
            // take a value that would read as a requirements file.
            let known = a.flags.iter().all(|(f, v)| {
                let f = f.as_str();
                UV_PIP_COMPILE_VALUE.contains(&f) && v.is_some()
                    || UV_PIP_COMPILE_SWITCHES.contains(&f) && v.is_none()
            });
            if !known || has_directory(cx.args) || a.operands.is_empty() {
                return None;
            }
            let sources = list(
                a.operands
                    .iter()
                    .map(|w| {
                        if w.text == "-" {
                            "the input".to_string()
                        } else {
                            cx.show(w)
                        }
                    })
                    .collect(),
            );
            let inputs = a
                .operands
                .iter()
                .map(|w| {
                    if w.text == "-" {
                        cx.stdin_target()
                    } else {
                        cx.target(w)
                    }
                })
                .collect();
            let (to, outputs) = match a.value(&["-o", "--output-file"]) {
                Some(out) => (format!(" to {}", cx.show(out)), vec![cx.target(out)]),
                None => (String::new(), vec![Target::Stdout]),
            };
            op(
                Category::Fetch,
                &format!("pin the requirements in {sources}{to}"),
                "compile requirements",
            )
            .inputs(inputs)
            .outputs(outputs)
        }
        "uninstall" if !a.operands.is_empty() => op(
            Category::Other,
            &format!("uninstall {}", list(quoted(&a.operands))),
            "uninstall",
        ),
        "list" | "freeze" => op(
            Category::Print,
            "list the installed packages",
            "list packages",
        )
        .outputs(vec![Target::Stdout]),
        "show" if !a.operands.is_empty() => op(
            Category::Print,
            &format!(
                "show the installed {} {}",
                if a.operands.len() == 1 {
                    "package"
                } else {
                    "packages"
                },
                list(quoted(&a.operands))
            ),
            "show package",
        )
        .outputs(vec![Target::Stdout]),
        _ => return None,
    })
}

/// pytest 9 (`pytest --help`) and the common plugins (xdist, cov, timeout, rerunfailures).
pub(super) const PYTEST_VALUE: &[&str] = &[
    "-k",
    "-m",
    "-c",
    "--config-file",
    "-p",
    "-o",
    "--override-ini",
    "-r",
    "--report-chars",
    "-W",
    "--pythonwarnings",
    "--maxfail",
    "--pdbcls",
    "--capture",
    "--lfnf",
    "--last-failed-no-failures",
    "--durations",
    "--durations-min",
    "--verbosity",
    "--tb",
    "--show-capture",
    "--color",
    "--code-highlight",
    "--pastebin",
    "--junitxml",
    "--junit-xml",
    "--junitprefix",
    "--junit-prefix",
    "--max-warnings",
    "--ignore",
    "--ignore-glob",
    "--deselect",
    "--confcutdir",
    "--import-mode",
    "--doctest-report",
    "--doctest-glob",
    "--rootdir",
    "--basetemp",
    "--assert",
    "--log-level",
    "--log-format",
    "--log-date-format",
    "--log-cli-level",
    "--log-cli-format",
    "--log-cli-date-format",
    "--log-file",
    "--log-file-mode",
    "--log-file-level",
    "--log-file-format",
    "--log-file-date-format",
    "--log-auto-indent",
    "--log-disable",
    "-n",
    "--numprocesses",
    "--maxprocesses",
    "--dist",
    "--cov-report",
    "--cov-config",
    "--cov-fail-under",
    "--timeout",
    "--reruns",
    "--reruns-delay",
    "--asyncio-mode",
];

/// argparse `nargs='?'`: a value only when the next word is no option (`--cov`, `--cov src`).
pub(super) const PYTEST_OPTIONAL: &[&str] = &["--cov", "--debug", "--cache-show"];

/// `ruff check --help` (ruff 0.14).
pub(super) const RUFF_CHECK_VALUE: &[&str] = &[
    "--output-format",
    "-o",
    "--output-file",
    "--target-version",
    "--extension",
    "--select",
    "--ignore",
    "--extend-select",
    "--per-file-ignores",
    "--extend-per-file-ignores",
    "--fixable",
    "--unfixable",
    "--extend-fixable",
    "--exclude",
    "--extend-exclude",
    "--cache-dir",
    "--stdin-filename",
    "--config",
    "--color",
];

/// `ruff format --help`.
pub(super) const RUFF_FORMAT_VALUE: &[&str] = &[
    "--extension",
    "--target-version",
    "--output-format",
    "--cache-dir",
    "--stdin-filename",
    "--exclude",
    "--extend-exclude",
    "--line-length",
    "--range",
    "--config",
    "--color",
];

/// `ty check --help`.
pub(super) const TY_VALUE: &[&str] = &[
    "--baseline",
    "--project",
    "--python",
    "--typeshed",
    "--extra-search-path",
    "--python-version",
    "--python-platform",
    "-c",
    "--config",
    "--config-file",
    "--output-format",
    "--error",
    "--warn",
    "--ignore",
    "--exclude",
    "--color",
];

/// `mypy --help` (mypy 1.19).
pub(super) const MYPY_VALUE: &[&str] = &[
    "--enable-incomplete-feature",
    "-O",
    "--output",
    "--config-file",
    "--python-version",
    "--follow-imports",
    "--python-executable",
    "--platform",
    "--always-true",
    "--always-false",
    "--untyped-calls-exclude",
    "--deprecated-calls-exclude",
    "--disable-error-code",
    "--enable-error-code",
    "--cache-dir",
    "--custom-typing-module",
    "--custom-typeshed-dir",
    "--shadow-file",
    "-n",
    "--num-workers",
    "--any-exprs-report",
    "--cobertura-xml-report",
    "--html-report",
    "--linecount-report",
    "--linecoverage-report",
    "--lineprecision-report",
    "--txt-report",
    "--xml-report",
    "--xslt-html-report",
    "--xslt-txt-report",
    "--junit-xml",
    "--junit-format",
    "--find-occurrences",
    "--exclude",
    "-m",
    "--module",
    "-p",
    "--package",
    "-c",
    "--command",
];

/// `pyright --help`, `basedpyright --help` (`--threads` takes an optional value).
pub(super) const PYRIGHT_VALUE: &[&str] = &[
    "-p",
    "--project",
    "-t",
    "--typeshedpath",
    "-v",
    "--venvpath",
    "--createstub",
    "--level",
    "--pythonplatform",
    "--pythonpath",
    "--pythonversion",
    "--verifytypes",
    "--gitlabcodequality",
    "--baselinefile",
];

/// `cargo build|test|run|add|install --help`: `<value>`.
/// `uv export --help`: `<value>` (uv 0.13).
pub(super) const UV_EXPORT_VALUE: &[&str] = &[
    "--format",
    "--package",
    "--prune",
    "--extra",
    "--no-extra",
    "--group",
    "--no-group",
    "--only-group",
    "--no-editable-package",
    "-o",
    "--output-file",
    "--no-emit-package",
    "--script",
    "--index",
    "--default-index",
    "-i",
    "--index-url",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--index-strategy",
    "--keyring-provider",
    "-P",
    "--upgrade-package",
    "--upgrade-group",
    "--resolution",
    "--prerelease",
    "--prerelease-package",
    "--fork-strategy",
    "--exclude-newer",
    "--exclude-newer-package",
    "--no-sources-package",
    "-C",
    "--config-setting",
    "--config-settings-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-binary-package",
    "--link-mode",
    "--cache-dir",
    "--refresh-package",
    "-p",
    "--python",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

/// `uv pip compile --help`: `<value>` (uv 0.13).
pub(super) const UV_PIP_COMPILE_VALUE: &[&str] = &[
    "-c",
    "--constraints",
    "--overrides",
    "--excludes",
    "-b",
    "--build-constraints",
    "--extra",
    "--group",
    "--cert",
    "-o",
    "--output-file",
    "--format",
    "--annotation-style",
    "--custom-compile-command",
    "--no-binary",
    "--only-binary",
    "--python-platform",
    "--no-emit-package",
    "--torch-backend",
    "--index",
    "--default-index",
    "-i",
    "--index-url",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--index-strategy",
    "--keyring-provider",
    "-P",
    "--upgrade-package",
    "--upgrade-group",
    "--resolution",
    "--prerelease",
    "--prerelease-package",
    "--fork-strategy",
    "--exclude-newer",
    "--exclude-newer-package",
    "--no-sources-package",
    "-C",
    "--config-setting",
    "--config-settings-package",
    "--no-build-isolation-package",
    "--link-mode",
    "--cache-dir",
    "--refresh-package",
    "-p",
    "--python",
    "--python-version",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

/// `uv pip compile --help`: the switches (uv 0.13).
pub(super) const UV_PIP_COMPILE_SWITCHES: &[&str] = &[
    "--require-build-hashes",
    "--all-extras",
    "--no-deps",
    "--no-strip-extras",
    "--no-strip-markers",
    "--no-annotate",
    "--no-header",
    "--system",
    "--generate-hashes",
    "--no-build",
    "--universal",
    "--emit-index-url",
    "--emit-find-links",
    "--emit-build-options",
    "--emit-index-annotation",
    "--no-index",
    "-U",
    "--upgrade",
    "--no-sources",
    "--no-build-isolation",
    "-n",
    "--no-cache",
    "--refresh",
    "--managed-python",
    "--no-managed-python",
    "--no-python-downloads",
    "-q",
    "--quiet",
    "-v",
    "--verbose",
    "--system-certs",
    "--offline",
    "--no-progress",
    "--no-config",
];

/// `uv pip tree --help`: `<value>` (uv 0.13).
pub(super) const UV_PIP_TREE_VALUE: &[&str] = &[
    "-d",
    "--depth",
    "--prune",
    "--package",
    "--cert",
    "--index",
    "--default-index",
    "-i",
    "--index-url",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--index-strategy",
    "--keyring-provider",
    "--exclude-newer",
    "--exclude-newer-package",
    "-p",
    "--python",
    "--cache-dir",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

/// `uv pip check --help`: `<value>` (uv 0.13).
pub(super) const UV_PIP_CHECK_VALUE: &[&str] = &[
    "--python-version",
    "--python-platform",
    "--cert",
    "-p",
    "--python",
    "--cache-dir",
    "--color",
    "--allow-insecure-host",
    "--directory",
    "--project",
    "--config-file",
];

/// `uv add --help` (uv 0.13).
pub(super) const UV_ADD_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--bounds",
    "--branch",
    "-c",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraints",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "--group",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "-m",
    "--marker",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-install-package",
    "--no-sources-package",
    "--optional",
    "-p",
    "-P",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "-r",
    "--refresh-package",
    "--reinstall-package",
    "--requirements",
    "--resolution",
    "--rev",
    "--script",
    "--tag",
    "--upgrade-group",
    "--upgrade-package",
];

/// `uv remove --help` (uv 0.13).
/// `uv publish --help`: the options that take a value.
pub(super) const UV_PUBLISH_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--check-url",
    "--color",
    "--config-file",
    "--directory",
    "--index",
    "--keyring-provider",
    "-p",
    "--password",
    "--project",
    "--publish-url",
    "-t",
    "--token",
    "--trusted-publishing",
    "-u",
    "--username",
];

pub(super) const UV_REMOVE_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "--group",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "--optional",
    "-p",
    "-P",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--refresh-package",
    "--reinstall-package",
    "--resolution",
    "--script",
    "--upgrade-group",
    "--upgrade-package",
];

/// `uv lock --help` (uv 0.13).
pub(super) const UV_LOCK_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "-p",
    "-P",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--refresh-package",
    "--resolution",
    "--script",
    "--upgrade-group",
    "--upgrade-package",
];

/// `uv pip install --help` (uv 0.13).
pub(super) const UV_PIP_INSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-b",
    "--build-constraints",
    "-c",
    "-C",
    "--cache-dir",
    "--cert",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraints",
    "--default-index",
    "--directory",
    "-e",
    "--editable",
    "--exclude-newer",
    "--exclude-newer-package",
    "--excludes",
    "--extra",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "--group",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary",
    "--no-build-isolation-package",
    "--no-editable-package",
    "--no-sources-package",
    "--only-binary",
    "--output-format",
    "--overrides",
    "-p",
    "-P",
    "--prefix",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--python-platform",
    "--python-version",
    "-r",
    "--refresh-package",
    "--reinstall-package",
    "--requirements",
    "--resolution",
    "-t",
    "--target",
    "--torch-backend",
    "--upgrade-group",
    "--upgrade-package",
];

/// `uv pip sync --help` (uv 0.13).
pub(super) const UV_PIP_SYNC_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-b",
    "--build-constraints",
    "-c",
    "-C",
    "--cache-dir",
    "--cert",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraints",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--group",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary",
    "--no-sources-package",
    "--only-binary",
    "--output-format",
    "-p",
    "--prefix",
    "--project",
    "--python",
    "--python-platform",
    "--python-version",
    "--refresh-package",
    "--reinstall-package",
    "-t",
    "--target",
    "--torch-backend",
];

/// `uv pip uninstall --help` (uv 0.13).
pub(super) const UV_PIP_UNINSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--cert",
    "--color",
    "--config-file",
    "--directory",
    "--keyring-provider",
    "-p",
    "--prefix",
    "--project",
    "--python",
    "-r",
    "--requirements",
    "-t",
    "--target",
];

/// `uv pip show --help` (uv 0.13).
pub(super) const UV_PIP_SHOW_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--cert",
    "--color",
    "--config-file",
    "--directory",
    "-p",
    "--prefix",
    "--project",
    "--python",
    "-t",
    "--target",
];

/// `uv build --help` (uv 0.13).
pub(super) const UV_BUILD_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-b",
    "--build-constraints",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "-o",
    "--out-dir",
    "-p",
    "-P",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--refresh-package",
    "--resolution",
    "--upgrade-group",
    "--upgrade-package",
];

/// `uv version --help` (uv 0.13).
pub(super) const UV_VERSION_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--bump",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "--output-format",
    "-p",
    "-P",
    "--package",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--refresh-package",
    "--reinstall-package",
    "--resolution",
    "--upgrade-group",
    "--upgrade-package",
];

/// `uv venv --help` (uv 0.13).
pub(super) const UV_VENV_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "-p",
    "--project",
    "--prompt",
    "--python",
    "--refresh-package",
];

/// `uv python install --help` (uv 0.13).
pub(super) const UV_PYTHON_INSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--graalpy-mirror",
    "-i",
    "--install-dir",
    "--mirror",
    "--project",
    "--pyodide-mirror",
    "--pypy-mirror",
    "--python-downloads-json-url",
];

/// `uv python find --help` (uv 0.13).
pub(super) const UV_PYTHON_FIND_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--project",
    "--python-downloads-json-url",
    "--script",
];

/// `uv python pin --help` (uv 0.13).
pub(super) const UV_PYTHON_PIN_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--project",
    "--python-downloads-json-url",
];

/// `uv tool install --help` (uv 0.13).
pub(super) const UV_TOOL_INSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-b",
    "--build-constraints",
    "-c",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-settings-package",
    "--constraints",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--excludes",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "--overrides",
    "-p",
    "-P",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--python-platform",
    "--refresh-package",
    "--reinstall-package",
    "--resolution",
    "--torch-backend",
    "--upgrade-group",
    "--upgrade-package",
    "-w",
    "--with",
    "--with-editable",
    "--with-executables-from",
    "--with-requirements",
];

/// `uv tool upgrade --help` (uv 0.13).
pub(super) const UV_TOOL_UPGRADE_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "-C",
    "--cache-dir",
    "--color",
    "--config-file",
    "--config-setting",
    "--config-setting-package",
    "--default-index",
    "--directory",
    "--exclude-newer",
    "--exclude-newer-package",
    "--extra-index-url",
    "-f",
    "--find-links",
    "--fork-strategy",
    "-i",
    "--index",
    "--index-strategy",
    "--index-url",
    "--keyring-provider",
    "--link-mode",
    "--no-binary-package",
    "--no-build-isolation-package",
    "--no-build-package",
    "--no-sources-package",
    "-p",
    "--prerelease",
    "--prerelease-package",
    "--project",
    "--python",
    "--python-platform",
    "--reinstall-package",
    "--resolution",
];

/// `uv tool uninstall --help` (uv 0.13).
pub(super) const UV_TOOL_UNINSTALL_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--cache-dir",
    "--color",
    "--config-file",
    "--directory",
    "--project",
];

/// `uv init --help` (uv 0.13).
pub(super) const UV_INIT_VALUE: &[&str] = &[
    "--allow-insecure-host",
    "--author-from",
    "--build-backend",
    "--cache-dir",
    "--color",
    "--config-file",
    "--description",
    "--directory",
    "--name",
    "-p",
    "--project",
    "--python",
    "--vcs",
];
