//! The JavaScript package managers: npm, pnpm, yarn and bun's package manager commands
//! (bun running a file is `misc`), and corepack.
//!
//! npm and pnpm read their options with nopt: every option anywhere, from the complete
//! set of their configuration keys (npm 11's definitions, pnpm 10's types). Options that
//! say where a command works are read: `--prefix` / `-C` / `--dir` / `--cwd` (another
//! folder), `-w` / `--workspace` / `--filter` / `-r` / `--workspaces` (workspace
//! packages), `-g` (the global packages).

use super::jsargs::{self, COMMANDER, NOPT, Style};
use super::*;

/// Where a package manager command works: "" (here), " in web", " in the workspace
/// `web`", " in every workspace package", " globally".
fn scope(cx: &Cx, a: &Args, dir: &[&str], workspace: &[&str], every: &[&str]) -> String {
    let mut out = String::new();
    if a.has(&["--global"]) {
        out.push_str(" globally");
    }
    let names = a.values(workspace);
    match names.as_slice() {
        [] => {}
        [one] => out.push_str(&format!(" in the workspace {}", q(&one.text))),
        many => out.push_str(&format!(" in the workspaces {}", list(quoted(many)))),
    }
    if a.has(every) {
        out.push_str(" in every workspace package");
    }
    if let Some(d) = a.value(dir) {
        out.push_str(&format!(" in {}", cx.show(d)));
    }
    out
}

/// "install `zod`" → "check what installing `zod` would do" (a dry run changes nothing).
fn would(o: Operation) -> Operation {
    let (verb, rest) = o.phrase.split_once(' ').unwrap_or((&o.phrase, ""));
    let gerund = match verb {
        "run" => "running".to_string(),
        v => format!("{}ing", v.strip_suffix('e').unwrap_or(v)),
    };
    op(
        Category::Other,
        &format!("check what {gerund} {rest} would do"),
        &format!("{} (dry run)", o.short),
    )
}

/// What a package spec names, as `npm-package-arg` reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spec {
    /// `./web`, `/srv/web`, `file:web`.
    Folder,
    /// `web.tgz`, `./web.tar.gz`.
    Tarball,
    /// `user/repo`, `github:user/repo`, `git+https://…`.
    Git,
    /// `left-pad`, `@types/node@20`, `https://…/x.tgz`.
    Remote,
}

fn spec(text: &str) -> Spec {
    let tarball = [".tgz", ".tar.gz", ".tar"]
        .iter()
        .any(|end| text.ends_with(end));
    let url = text.starts_with("https://") || text.starts_with("http://");
    if !url
        && (tarball
            || text.starts_with(['.', '/'])
            || text.starts_with("~/")
            || text.starts_with("file:"))
    {
        return if tarball { Spec::Tarball } else { Spec::Folder };
    }
    let hosted = ["git", "github:", "gitlab:", "bitbucket:", "gist:"]
        .iter()
        .any(|p| text.starts_with(p) && text.contains(':'));
    if hosted || text.ends_with(".git") || (!url && !text.starts_with('@') && text.contains('/')) {
        return Spec::Git;
    }
    Spec::Remote
}

/// Whether a `--dry-run` follows a word only known at runtime: an option there may take
/// it as its value (`npm install $OPTS --dry-run`, with `OPTS=--prefix`).
fn dry_run_taken(words: &[Word]) -> bool {
    words
        .windows(2)
        .any(|w| w[0].dynamic && w[1].text.split('=').next() == Some("--dry-run"))
}

/// The phrase with `suffix` added: where the command works.
fn at(mut o: Operation, suffix: &str) -> Operation {
    o.phrase.push_str(suffix);
    o
}

// ------------------------------------------------------------------ shared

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

// ------------------------------------------------------------------ npm

/// npm 11. `None` for a command or option it doesn't know, `npm exec` (a runner, see
/// `runner.rs`) and the commands that open an editor or a shell.
pub(super) fn npm(cx: &Cx) -> Option<Operation> {
    let a = jsargs::read(cx.args, NPM, NOPT)?;
    // `-h`, `--help`, `-?` are npm's `--usage`.
    if a.has(&["--usage"]) {
        let what = match a.operands.first() {
            Some(sub) if !sub.dynamic => format!("npm {}", sub.text),
            _ => "npm".to_string(),
        };
        return Some(super::super::system::help_op(&what));
    }
    let (sub, rest) = a.operands.split_first()?;
    let rest: Vec<&Word> = rest.to_vec();
    let sub = npm_command(&sub.text)?;
    let here = scope(cx, &a, &["--prefix"], &["--workspace"], &["--workspaces"]);
    let dry = a.on(&["--dry-run"], "--no-dry-run") && !dry_run_taken(cx.args);
    let registry = a.value(&["--registry"]).map(|r| r.text.as_str());
    let to_registry = registry.map_or(String::new(), |r| format!(" to the registry {r}"));
    let in_registry = registry.map_or("the npm registry".to_string(), |r| {
        format!("the registry {r}")
    });
    let o = match sub {
        "install" => {
            let mut o = install(&rest);
            if !rest.is_empty() {
                o.phrase.push_str(&saved_as(&a, rest.len()));
            }
            at(o, &here)
        }
        "ci" if rest.is_empty() => at(
            op(
                Category::Fetch,
                "install the dependencies from the lockfile",
                "install dependencies",
            ),
            &here,
        ),
        "install-test" | "install-ci-test" if rest.is_empty() => at(
            op(
                Category::RunCode,
                "install the dependencies and run the package script `test`",
                "install and test",
            ),
            &here,
        ),
        "uninstall" => remove(&rest, &here)?,
        "update" => at(update(&rest), &here),
        "outdated" => at(outdated(&rest), &here),
        "audit" => audit(&rest, &here)?,
        "view" => view(&rest)?,
        "publish" => {
            let what = match rest.as_slice() {
                [] => "the package".to_string(),
                [one] => cx.show(one),
                _ => return None,
            };
            let o = op(
                Category::Send,
                &format!("publish {what}{here}{to_registry}"),
                "publish",
            );
            if dry {
                return Some(would(o));
            }
            o
        }
        "pack" => {
            let kinds: Vec<Spec> = rest.iter().map(|w| spec(&w.text)).collect();
            // `… | xargs npm pack`: names or folders, not known here.
            let listed = rest.is_empty() && cx.io.args_from_stdin;
            let local_paths = !listed
                && kinds
                    .iter()
                    .all(|k| matches!(k, Spec::Folder | Spec::Tarball));
            // Of a folder and of a git repository, not of a finished archive.
            let scripts = (rest.is_empty() && !listed
                || kinds.iter().any(|k| matches!(k, Spec::Folder | Spec::Git)))
                && !a.on(&["--ignore-scripts"], "--no-ignore-scripts");
            let scripts = if scripts {
                " (running package scripts)"
            } else {
                ""
            };
            let dest = a.value(&["--pack-destination"]);
            let into = dest.map_or(String::new(), |d| format!(" into {}", cx.show(d)));
            let mut o = if local_paths {
                let what = match rest.as_slice() {
                    [] => "the package".to_string(),
                    many => list(many.iter().map(|w| cx.show(w)).collect()),
                };
                op(
                    Category::Archive,
                    &format!("pack {what}{here}{into}{scripts}"),
                    "pack",
                )
                .inputs(cx.targets(&rest))
            } else if listed {
                op(
                    Category::Fetch,
                    &format!("pack each listed package{here}{into}"),
                    "pack",
                )
                .inputs(vec![Target::Stdin])
            } else {
                let noun = if rest.len() == 1 {
                    "the package"
                } else {
                    "the packages"
                };
                let ext = if rest.len() == 1 {
                    "a .tgz file"
                } else {
                    ".tgz files"
                };
                op(
                    Category::Fetch,
                    &format!(
                        "download {noun} {} as {ext}{here}{into}{scripts}",
                        list(quoted(&rest))
                    ),
                    "pack",
                )
                .inputs(
                    rest.iter()
                        .zip(&kinds)
                        .filter(|(_, k)| matches!(k, Spec::Folder | Spec::Tarball))
                        .map(|(w, _)| cx.target(w))
                        .collect(),
                )
            };
            if dry {
                return Some(would(o));
            }
            o.outputs = match dest {
                Some(d) => vec![cx.target(d)],
                None => vec![cx.target(&Word {
                    text: "*.tgz".into(),
                    dynamic: false,
                    glob: true,
                    braces: false,
                    quoted: false,
                    span: cx.cmd.span,
                })],
            };
            o
        }
        "version" => match rest.as_slice() {
            [] => op(Category::Print, "print the package versions", "versions")
                .outputs(vec![Target::Stdout]),
            [bump] => {
                let git = a.on(&["--git-tag-version"], "--no-git-tag-version")
                    || !a.has(&["--git-tag-version", "--no-git-tag-version"]);
                let mut phrase = format!("bump the package version ({}){here}", bump.text);
                if git && !a.has(&["--workspace", "--workspaces"]) {
                    phrase.push_str(", with a git commit and tag");
                }
                op(Category::Edit, &phrase, "bump version")
            }
            _ => return None,
        },
        "init" => match rest.as_slice() {
            [] => package_json(cx, &here),
            // `npm init vite`: runs `create-vite` (`npm exec`).
            [pkg, ..] => {
                let name = initializer(&pkg.text)?;
                let args: Vec<Word> = rest[1..].iter().map(|w| (*w).clone()).collect();
                op(
                    Category::RunCode,
                    &format!(
                        "run the project initializer {}{}{here}",
                        q(&name),
                        with_args(&args)
                    ),
                    &format!("run {}", q(&name)),
                )
            }
        },
        "run" => match rest.split_first() {
            None => op(Category::Print, "list the package scripts", "list scripts")
                .outputs(vec![Target::Stdout]),
            Some((script, args)) => {
                let args: Vec<Word> = args.iter().map(|w| (*w).clone()).collect();
                at(script_op(&script.text, &args), &here)
            }
        },
        "test" | "start" | "stop" | "restart" => {
            let args: Vec<Word> = rest.iter().map(|w| (*w).clone()).collect();
            at(script_op(sub, &args), &here)
        }
        "ls" | "ll" => {
            let what = if a.has(&["--global"]) {
                "the global packages".to_string()
            } else {
                "the installed packages".to_string()
            };
            let mut phrase = format!("list {what}");
            if !rest.is_empty() {
                phrase = format!("list the installed versions of {}", list(quoted(&rest)));
            }
            let here = here.replace(" globally", "");
            op(Category::Print, &format!("{phrase}{here}"), "list packages")
                .outputs(vec![Target::Stdout])
        }
        "link" => match rest.as_slice() {
            [] => op(
                Category::Other,
                &format!("link the package into the global packages{here}"),
                "link",
            ),
            many => op(
                Category::Other,
                &format!(
                    "link the global packages {} into node_modules{here}",
                    list(quoted(many))
                ),
                "link",
            ),
        },
        "search" if !rest.is_empty() => op(
            Category::Fetch,
            &format!("search the npm registry for {}", q(&texts(&rest).join(" "))),
            "search",
        ),
        "whoami" if rest.is_empty() => {
            op(Category::Fetch, "print the npm user name", "whoami").outputs(vec![Target::Stdout])
        }
        "ping" if rest.is_empty() => op(Category::Fetch, "ping the npm registry", "ping"),
        "doctor" => op(Category::Fetch, "check the npm environment", "doctor"),
        "cache" => {
            let o = npm_cache(&rest)?;
            if o.category == Category::Delete {
                let var = ["npm_config_cache", "NPM_CONFIG_CACHE"]
                    .into_iter()
                    .find(|v| super::python::variable(cx, v).is_some())
                    .unwrap_or("npm_config_cache");
                super::python::emptied(cx, o, a.value(&["--cache"]), var, "_cacache")
            } else {
                o
            }
        }
        "config" | "get" | "set" => npm_config(cx, &a, sub, &rest)?,
        "pkg" => npm_pkg(cx, &rest, &here)?,
        "help" | "help-search" => op(
            Category::Print,
            &format!(
                "show the help of {}",
                q(format!("npm {}", texts(&rest).join(" ")).trim())
            ),
            "help",
        )
        .outputs(vec![Target::Stdout]),
        "login" | "adduser" => op(Category::Send, &format!("log in to {in_registry}"), "login"),
        "logout" => op(
            Category::Send,
            &format!("log out of {in_registry}"),
            "logout",
        ),
        "deprecate" | "undeprecate" | "unpublish" => {
            let (pkg, _) = rest.split_first()?;
            let o = op(
                Category::Send,
                &format!("{sub} {} in {in_registry}", q(&pkg.text)),
                sub,
            );
            if dry {
                return Some(would(o));
            }
            o
        }
        "dist-tag" => match rest.split_first().map(|(s, r)| (s.text.as_str(), r)) {
            Some(("add", [spec, tag])) => op(
                Category::Send,
                &format!(
                    "tag {} as {} in the npm registry",
                    q(&spec.text),
                    q(&tag.text)
                ),
                "add dist-tag",
            ),
            Some(("rm", [pkg, tag])) => op(
                Category::Send,
                &format!(
                    "remove the tag {} of {} in the npm registry",
                    q(&tag.text),
                    q(&pkg.text)
                ),
                "remove dist-tag",
            ),
            Some(("ls", [] | [_])) | None => op(
                Category::Fetch,
                "list the tags of the package in the npm registry",
                "list dist-tags",
            ),
            _ => return None,
        },
        "owner" => match rest.split_first().map(|(s, r)| (s.text.as_str(), r)) {
            Some(("ls", [] | [_])) => op(
                Category::Fetch,
                "list the owners of the package in the npm registry",
                "list owners",
            ),
            Some(("add" | "rm", [user, ..])) => op(
                Category::Send,
                &format!(
                    "change the owners of the package in the npm registry ({})",
                    q(&user.text)
                ),
                "change owners",
            ),
            _ => return None,
        },
        "rebuild" => op(
            Category::RunCode,
            &format!("rebuild the installed packages{here}"),
            "rebuild",
        ),
        "dedupe" => at(
            op(
                Category::Fetch,
                "deduplicate the installed packages",
                "dedupe",
            ),
            &here,
        ),
        "prune" => at(
            op(
                Category::Delete,
                "remove the packages that are no dependencies from node_modules",
                "prune",
            ),
            &here,
        ),
        "fund" => op(
            Category::Print,
            &format!("list the funding links of the dependencies{here}"),
            "fund",
        )
        .outputs(vec![Target::Stdout]),
        "explain" if !rest.is_empty() => op(
            Category::Print,
            &format!("explain why {} is installed", list(quoted(&rest))),
            "explain",
        )
        .outputs(vec![Target::Stdout]),
        "root" if rest.is_empty() => op(
            Category::Print,
            &format!("print the node_modules folder{here}"),
            "root",
        )
        .outputs(vec![Target::Stdout]),
        "prefix" if rest.is_empty() => op(
            Category::Print,
            &format!("print the package folder{here}"),
            "prefix",
        )
        .outputs(vec![Target::Stdout]),
        "query" => match rest.as_slice() {
            [sel] => op(
                Category::Print,
                &format!("list the installed packages matching {}", q(&sel.text)),
                "query",
            )
            .outputs(vec![Target::Stdout]),
            _ => return None,
        },
        "sbom" if rest.is_empty() => op(
            Category::Print,
            &format!("print the software bill of materials of the project{here}"),
            "sbom",
        )
        .outputs(vec![Target::Stdout]),
        "shrinkwrap" if rest.is_empty() => {
            let file = Word {
                text: "npm-shrinkwrap.json".into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: cx.cmd.span,
            };
            op(
                Category::Write,
                "create npm-shrinkwrap.json from the lockfile",
                "shrinkwrap",
            )
            .outputs(vec![cx.target(&file)])
        }
        "find-dupes" => op(
            Category::Print,
            "list the packages installed more than once",
            "find dupes",
        )
        .outputs(vec![Target::Stdout]),
        "stars" => op(Category::Fetch, "list the starred packages", "stars"),
        "star" | "unstar" if !rest.is_empty() => op(
            Category::Send,
            &format!("{sub} {} in the npm registry", list(quoted(&rest))),
            sub,
        ),
        _ => return None,
    };
    let changes = matches!(
        sub,
        "install"
            | "ci"
            | "uninstall"
            | "update"
            | "dedupe"
            | "prune"
            | "version"
            | "link"
            | "rebuild"
            | "pack"
            | "shrinkwrap"
            | "audit"
    );
    if dry && changes && o.category != Category::Print {
        return Some(would(o));
    }
    Some(o)
}

/// An npm command by its name or alias (`npm help`, `cmd-list.js`); `None` for one not
/// described here, and for `exec` (a runner).
fn npm_command(name: &str) -> Option<&'static str> {
    Some(match name {
        "install" | "add" | "i" | "in" | "ins" | "inst" | "insta" | "instal" | "isnt" | "isnta"
        | "isntal" | "isntall" => "install",
        "ci" | "clean-install" | "ic" | "install-clean" | "isntall-clean" => "ci",
        "install-test" | "it" => "install-test",
        "install-ci-test" | "cit" | "clean-install-test" | "sit" => "install-ci-test",
        "uninstall" | "unlink" | "remove" | "rm" | "r" | "un" => "uninstall",
        "update" | "up" | "upgrade" | "udpate" => "update",
        "outdated" => "outdated",
        "audit" => "audit",
        "view" | "info" | "show" | "v" => "view",
        "publish" => "publish",
        "pack" => "pack",
        "version" | "verison" => "version",
        "init" | "create" | "innit" => "init",
        "run" | "run-script" | "rum" | "urn" => "run",
        "test" | "tst" | "t" => "test",
        "start" => "start",
        "stop" => "stop",
        "restart" => "restart",
        "ls" | "list" => "ls",
        "ll" | "la" => "ll",
        "link" | "ln" => "link",
        "search" | "find" | "s" | "se" => "search",
        "whoami" => "whoami",
        "ping" => "ping",
        "doctor" => "doctor",
        "cache" => "cache",
        "config" | "c" => "config",
        "get" => "get",
        "set" => "set",
        "pkg" => "pkg",
        "help" => "help",
        "help-search" => "help-search",
        "login" | "adduser" | "add-user" => "login",
        "logout" => "logout",
        "deprecate" => "deprecate",
        "undeprecate" => "undeprecate",
        "unpublish" => "unpublish",
        "dist-tag" | "dist-tags" => "dist-tag",
        "owner" | "author" => "owner",
        "rebuild" | "rb" => "rebuild",
        "dedupe" | "ddp" => "dedupe",
        "prune" => "prune",
        "fund" => "fund",
        "explain" | "why" => "explain",
        "root" => "root",
        "prefix" => "prefix",
        "query" => "query",
        "sbom" => "sbom",
        "shrinkwrap" => "shrinkwrap",
        "find-dupes" => "find-dupes",
        "star" => "star",
        "unstar" => "unstar",
        "stars" => "stars",
        _ => return None,
    })
}

/// The package `npm init NAME` runs: `vite` → `create-vite`, `@scope` → `@scope/create`,
/// `@scope/name` → `@scope/create-name` (a version stays).
fn initializer(spec: &str) -> Option<String> {
    if spec.starts_with(['.', '/']) || spec.contains("://") {
        return None;
    }
    if let Some(scoped) = spec.strip_prefix('@') {
        return Some(match scoped.split_once('/') {
            Some((scope, name)) => format!("@{scope}/create-{name}"),
            None => match scoped.split_once('@') {
                Some((scope, version)) => format!("@{scope}/create@{version}"),
                None => format!("@{scoped}/create"),
            },
        });
    }
    Some(format!("create-{spec}"))
}

/// " as a dev dependency" and the like, from the save options of npm and pnpm.
fn saved_as(a: &Args, n: usize) -> String {
    let plural = n > 1;
    let kind = if a.has(&["--save-dev"]) {
        "dev"
    } else if a.has(&["--save-optional"]) {
        "optional"
    } else if a.has(&["--save-peer"]) {
        "peer"
    } else {
        return String::new();
    };
    if plural {
        format!(" as {kind} dependencies")
    } else {
        format!(" as a {kind} dependency")
    }
}

fn remove(packages: &[&Word], here: &str) -> Option<Operation> {
    if packages.is_empty() {
        return None;
    }
    let from = if here.contains("globally") {
        "the global packages".to_string()
    } else {
        "the dependencies".to_string()
    };
    let here = here.replace(" globally", "");
    Some(op(
        Category::Edit,
        &format!("remove {} from {from}{here}", list(quoted(packages))),
        "remove dependency",
    ))
}

pub(super) fn update(packages: &[&Word]) -> Operation {
    let phrase = if packages.is_empty() {
        "update the dependencies".to_string()
    } else {
        format!("update {}", list(quoted(packages)))
    };
    op(Category::Fetch, &phrase, "update dependencies")
}

pub(super) fn outdated(packages: &[&Word]) -> Operation {
    let phrase = if packages.is_empty() {
        "list outdated dependencies".to_string()
    } else {
        format!("check whether {} are outdated", list(quoted(packages)))
    };
    op(Category::Fetch, &phrase, "outdated dependencies")
}

/// `audit`, `audit fix`, `audit signatures`.
fn audit(rest: &[&Word], here: &str) -> Option<Operation> {
    Some(
        match rest
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .as_slice()
        {
            [] => op(
                Category::Fetch,
                &format!("audit the dependencies for known vulnerabilities{here}"),
                "audit",
            ),
            ["fix"] => op(
                Category::Fetch,
                &format!("update the dependencies with known vulnerabilities{here}"),
                "audit fix",
            ),
            ["signatures"] => op(
                Category::Fetch,
                &format!("verify the registry signatures of the dependencies{here}"),
                "audit signatures",
            ),
            _ => return None,
        },
    )
}

/// `view PKG [FIELD…]`.
fn view(rest: &[&Word]) -> Option<Operation> {
    let (pkg, fields) = rest.split_first()?;
    let mut phrase = format!("look up {} in the npm registry", q(&pkg.text));
    if !fields.is_empty() {
        phrase.push_str(&format!(": {}", q(&texts(fields).join(" "))));
    }
    Some(op(
        Category::Fetch,
        &phrase,
        &format!("look up {}", q(&pkg.text)),
    ))
}

/// `npm init` / `pnpm init` without an initializer: package.json.
fn package_json(cx: &Cx, here: &str) -> Operation {
    let file = Word {
        text: "package.json".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    };
    let o = op(
        Category::Write,
        "create package.json",
        "create package.json",
    );
    if here.is_empty() {
        return o.outputs(vec![cx.target(&file)]);
    }
    at(o, here)
}

/// `npm cache clean|verify|ls|add`.
fn npm_cache(rest: &[&Word]) -> Option<Operation> {
    let (sub, args) = rest.split_first()?;
    Some(match (sub.text.as_str(), args) {
        ("clean" | "clear" | "rm", []) => {
            op(Category::Delete, "delete the npm cache", "clean cache")
        }
        ("verify", []) => op(Category::Other, "verify the npm cache", "verify cache"),
        ("ls", _) => {
            op(Category::Print, "list the npm cache", "list cache").outputs(vec![Target::Stdout])
        }
        ("add", pkgs) if !pkgs.is_empty() => op(
            Category::Fetch,
            &format!("add {} to the npm cache", list(quoted(pkgs))),
            "add to cache",
        ),
        _ => return None,
    })
}

/// `npm config set|get|delete|list`, `npm get`, `npm set`: the user's `.npmrc`, the
/// project's with `--location project`, the global one with `-g`.
fn npm_config(cx: &Cx, a: &Args, sub: &str, rest: &[&Word]) -> Option<Operation> {
    let (verb, args): (&str, &[&Word]) = match sub {
        "config" => {
            let (v, r) = rest.split_first()?;
            (v.text.as_str(), r)
        }
        s => (s, rest),
    };
    let which = match (
        a.value(&["--location"]).map(|w| w.text.as_str()),
        a.has(&["--global"]),
    ) {
        (Some("global"), _) | (None, true) => "the global npm configuration",
        (Some("project"), _) => "the project's .npmrc",
        (Some("user") | None, false) => "the npm configuration",
        _ => return None,
    };
    let _ = cx;
    Some(match verb {
        "set" if !args.is_empty() => {
            let pairs: Vec<String> = match args {
                [k, v] if !k.text.contains('=') => vec![format!("{}={}", k.text, v.text)],
                many if many.iter().all(|w| w.text.contains('=')) => {
                    many.iter().map(|w| w.text.clone()).collect()
                }
                _ => return None,
            };
            op(
                Category::Edit,
                &format!(
                    "set {} in {which}",
                    list(pairs.iter().map(|p| q(p)).collect())
                ),
                "set config",
            )
        }
        "get" => {
            let what = if args.is_empty() {
                "the npm configuration".to_string()
            } else {
                format!("{} from the npm configuration", list(quoted(args)))
            };
            op(Category::Print, &format!("print {what}"), "get config")
                .outputs(vec![Target::Stdout])
        }
        "delete" if !args.is_empty() => op(
            Category::Edit,
            &format!("delete {} from {which}", list(quoted(args))),
            "delete config",
        ),
        "list" | "ls" if args.is_empty() => op(
            Category::Print,
            "print the npm configuration",
            "list config",
        )
        .outputs(vec![Target::Stdout]),
        _ => return None,
    })
}

/// `npm pkg get|set|delete|fix`: package.json.
fn npm_pkg(cx: &Cx, rest: &[&Word], here: &str) -> Option<Operation> {
    let (verb, args) = rest.split_first()?;
    let file = Word {
        text: "package.json".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: cx.cmd.span,
    };
    // In another folder or the workspaces, package.json is theirs.
    let target = || -> Vec<Target> {
        if here.is_empty() {
            vec![cx.target(&file)]
        } else {
            Vec::new()
        }
    };
    Some(match verb.text.as_str() {
        "get" => {
            let what = if args.is_empty() {
                "package.json".to_string()
            } else {
                format!("{} from package.json", list(quoted(args)))
            };
            op(Category::Print, &format!("print {what}{here}"), "get")
                .inputs(target())
                .outputs(vec![Target::Stdout])
        }
        "set" if !args.is_empty() && args.iter().all(|w| w.text.contains('=')) => op(
            Category::Edit,
            &format!("set {} in package.json{here}", list(quoted(args))),
            "set",
        )
        .inputs(target())
        .outputs(target()),
        "delete" if !args.is_empty() => op(
            Category::Edit,
            &format!("delete {} from package.json{here}", list(quoted(args))),
            "delete",
        )
        .inputs(target())
        .outputs(target()),
        "fix" if args.is_empty() => op(
            Category::Edit,
            &format!("fix the errors in package.json{here}"),
            "fix",
        )
        .inputs(target())
        .outputs(target()),
        _ => return None,
    })
}

// ------------------------------------------------------------------ pnpm

/// The words up to a command's first operand read with `table` (`style` without
/// permutation), and where that operand is.
fn before_command<'a>(
    words: &'a [Word],
    table: &'static str,
    style: Style,
) -> Option<(Args<'a>, Option<usize>)> {
    let a = jsargs::read(
        words,
        table,
        Style {
            permute: false,
            ..style
        },
    )?;
    let at = a
        .operands
        .first()
        .and_then(|first| words.iter().position(|w| std::ptr::eq(w, *first)));
    let global = jsargs::read(words.get(..at.unwrap_or(words.len()))?, table, style)?;
    // After `--` there is no command.
    if at.is_some_and(|i| {
        i > 0
            && words
                .get(..i)
                .is_some_and(|ws| ws.iter().any(|w| w.text == "--"))
    }) {
        return None;
    }
    Some((global, at))
}

/// pnpm 10: options before the command and after it (after a script's name they are the
/// script's).
pub(super) fn pnpm(cx: &Cx) -> Option<Operation> {
    let (global, at) = before_command(cx.args, PNPM, NOPT)?;
    let i = at?;
    let sub = cx.args.get(i)?.text.as_str();
    let after = cx.args.get(i + 1..).unwrap_or_default();
    let sub = match sub {
        "i" => "install",
        "it" => "install-test",
        "ln" => "link",
        "rb" => "rebuild",
        "rm" | "uninstall" | "un" | "uni" => "remove",
        "up" | "upgrade" => "update",
        "ls" | "ll" | "la" => "list",
        "run-script" => "run",
        "t" | "tst" => "test",
        "c" => "config",
        s => s,
    };
    if global.has(&["--help"]) {
        return Some(super::super::system::help_op(&format!("pnpm {sub}")));
    }
    // A script's own options follow its name: `pnpm build --watch`. Between `run` and
    // the name they are pnpm's.
    if matches!(sub, "run" | "test" | "start") || !PNPM_COMMANDS.contains(&sub) {
        if cx.args.get(i).is_some_and(|w| w.dynamic) {
            return None;
        }
        let (name, args, here) = if sub == "run" {
            let (own, at) = before_command(after, PNPM, NOPT)?;
            if own.has(&["--help"]) {
                return Some(super::super::system::help_op("pnpm run"));
            }
            let here = pnpm_scope(cx, &[&global, &own]);
            let Some(j) = at else {
                return Some(
                    op(Category::Print, "list the package scripts", "list scripts")
                        .outputs(vec![Target::Stdout]),
                );
            };
            let name = after.get(j)?;
            if name.dynamic {
                return None;
            }
            (name.text.as_str(), after.get(j + 1..)?, here)
        } else {
            (sub, after, pnpm_scope(cx, &[&global]))
        };
        return Some(at_scope(script_op(name, args), &here));
    }
    let own = jsargs::read(after, PNPM, NOPT)?;
    if own.has(&["--help"]) {
        return Some(super::super::system::help_op(&format!("pnpm {sub}")));
    }
    let here = pnpm_scope(cx, &[&global, &own]);
    let a = Merged(&global, &own);
    let rest = &own.operands;
    let dry = a.on("--dry-run") && !dry_run_taken(cx.args);
    let o = match sub {
        "add" => {
            if rest.is_empty() {
                return None;
            }
            let mut o = install(rest);
            o.phrase.push_str(&saved_as_pnpm(&a, rest.len()));
            o
        }
        "install" if rest.is_empty() => {
            if a.has(&["--lockfile-only"]) {
                op(Category::Fetch, "update the lockfile", "update lockfile")
            } else {
                install(&[])
            }
        }
        "install-test" if rest.is_empty() => op(
            Category::RunCode,
            "install the dependencies and run the package script `test`",
            "install and test",
        ),
        "remove" => remove(rest, "")?,
        "update" => update(rest),
        "outdated" => outdated(rest),
        "audit" => {
            if a.has(&["--fix"]) {
                op(
                    Category::Edit,
                    "add overrides for the vulnerable dependencies to package.json",
                    "audit fix",
                )
            } else {
                op(
                    Category::Fetch,
                    "audit the dependencies for known vulnerabilities",
                    "audit",
                )
            }
        }
        "list" => {
            let phrase = if rest.is_empty() {
                "list the installed packages".to_string()
            } else {
                format!("list the installed versions of {}", list(quoted(rest)))
            };
            op(Category::Print, &phrase, "list packages").outputs(vec![Target::Stdout])
        }
        "why" if !rest.is_empty() => op(
            Category::Print,
            &format!("explain why {} is installed", list(quoted(rest))),
            "why",
        )
        .outputs(vec![Target::Stdout]),
        "licenses" => op(
            Category::Print,
            "list the licenses of the installed packages",
            "licenses",
        )
        .outputs(vec![Target::Stdout]),
        "publish" => {
            let to = a
                .value(&["--registry"])
                .map_or(String::new(), |r| format!(" to the registry {}", r.text));
            let o = op(
                Category::Send,
                &format!("publish the package{to}"),
                "publish",
            );
            if dry {
                return Some(at_scope(would(o), &here));
            }
            o
        }
        "pack" if rest.is_empty() => {
            let mut o = op(Category::Archive, "pack the package", "pack");
            if let Some(d) = a.value(&["--pack-destination"]) {
                o.phrase.push_str(&format!(" into {}", cx.show(d)));
                o.outputs = vec![cx.target(d)];
            }
            o
        }
        "rebuild" => op(
            Category::RunCode,
            "rebuild the installed packages",
            "rebuild",
        ),
        "prune" => op(
            Category::Delete,
            "remove the packages that are no dependencies from node_modules",
            "prune",
        ),
        "dedupe" => op(
            Category::Fetch,
            "deduplicate the installed packages",
            "dedupe",
        ),
        "fetch" => op(
            Category::Fetch,
            "download the packages of the lockfile into the store",
            "fetch",
        ),
        "import" if rest.is_empty() => {
            let file = Word {
                text: "pnpm-lock.yaml".into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: cx.cmd.span,
            };
            op(
                Category::Write,
                "create pnpm-lock.yaml from another lockfile",
                "import lockfile",
            )
            .outputs(vec![cx.target(&file)])
        }
        "store" => match rest
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["prune"] => op(
                Category::Delete,
                "remove unreferenced packages from the pnpm store",
                "prune store",
            ),
            ["path"] => op(Category::Print, "print the pnpm store folder", "store path")
                .outputs(vec![Target::Stdout]),
            ["status"] => op(
                Category::Other,
                "check the pnpm store for modified packages",
                "store status",
            ),
            ["add", pkgs @ ..] if !pkgs.is_empty() => op(
                Category::Fetch,
                &format!(
                    "add {} to the pnpm store",
                    list(pkgs.iter().map(|p| q(p)).collect())
                ),
                "add to store",
            ),
            _ => return None,
        },
        "root" | "bin" if rest.is_empty() => op(
            Category::Print,
            if sub == "root" {
                "print the node_modules folder"
            } else {
                "print the folder of the package binaries"
            },
            sub,
        )
        .outputs(vec![Target::Stdout]),
        "init" if rest.is_empty() => package_json(cx, &here),
        "create" if !rest.is_empty() => {
            let name = initializer(&rest[0].text)?;
            op(
                Category::RunCode,
                &format!("run the project initializer {}", q(&name)),
                &format!("run {}", q(&name)),
            )
        }
        "link" => match rest.as_slice() {
            [] => op(
                Category::Other,
                "link the package into the global packages",
                "link",
            ),
            many => op(
                Category::Other,
                &format!(
                    "link {} into node_modules",
                    list(many.iter().map(|w| cx.show(w)).collect())
                ),
                "link",
            ),
        },
        "unlink" => op(
            Category::Fetch,
            "replace the linked packages with installed ones",
            "unlink",
        ),
        "patch" => match rest.as_slice() {
            [pkg] => op(
                Category::Other,
                &format!("extract {} into a folder to patch it", q(&pkg.text)),
                "patch",
            ),
            _ => return None,
        },
        "patch-commit" => match rest.as_slice() {
            [dir] => op(
                Category::Edit,
                &format!(
                    "save the changes in {} as a patch of the package",
                    cx.show(dir)
                ),
                "commit patch",
            )
            .inputs(vec![cx.target(dir)]),
            _ => return None,
        },
        "deploy" => match rest.as_slice() {
            [dir] => op(
                Category::Write,
                &format!(
                    "deploy the package with its dependencies into {}",
                    cx.show(dir)
                ),
                "deploy",
            )
            .outputs(vec![cx.target(dir)]),
            _ => return None,
        },
        "self-update" => op(Category::Fetch, "update pnpm", "self-update"),
        "env" => match rest
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["use", version] if a.has(&["--global"]) => op(
                Category::Fetch,
                &format!("install and use Node.js {version}"),
                "use node",
            ),
            ["list" | "ls"] => op(
                Category::Print,
                "list the installed Node.js versions",
                "list node",
            )
            .outputs(vec![Target::Stdout]),
            _ => return None,
        },
        "config" => {
            let (verb, args) = rest.split_first()?;
            match (verb.text.as_str(), args) {
                ("get", [k]) => op(
                    Category::Print,
                    &format!("print {} from the pnpm configuration", q(&k.text)),
                    "get config",
                )
                .outputs(vec![Target::Stdout]),
                ("set", [k, v]) => op(
                    Category::Edit,
                    &format!(
                        "set {} in the pnpm configuration",
                        q(&format!("{}={}", k.text, v.text))
                    ),
                    "set config",
                ),
                ("delete", [k]) => op(
                    Category::Edit,
                    &format!("delete {} from the pnpm configuration", q(&k.text)),
                    "delete config",
                ),
                ("list", []) => op(
                    Category::Print,
                    "print the pnpm configuration",
                    "list config",
                )
                .outputs(vec![Target::Stdout]),
                _ => return None,
            }
        }
        _ => return None,
    };
    if dry
        && matches!(
            sub,
            "add" | "install" | "remove" | "update" | "pack" | "publish"
        )
    {
        return Some(at_scope(would(o), &here));
    }
    Some(at_scope(o, &here))
}

/// The commands of pnpm 10 (`pnpm help`); another word is a script.
const PNPM_COMMANDS: &[&str] = &[
    "add",
    "install",
    "install-test",
    "link",
    "prune",
    "rebuild",
    "remove",
    "unlink",
    "update",
    "audit",
    "licenses",
    "list",
    "outdated",
    "exec",
    "run",
    "start",
    "test",
    "cat-file",
    "cat-index",
    "find-hash",
    "pack",
    "publish",
    "root",
    "store",
    "why",
    "import",
    "patch",
    "patch-commit",
    "patch-remove",
    "deploy",
    "create",
    "dlx",
    "env",
    "self-update",
    "init",
    "fetch",
    "setup",
    "server",
    "approve-builds",
    "ignored-builds",
    "dedupe",
    "config",
    "get",
    "set",
    "bin",
    "doctor",
    "help",
    "recursive",
    "multi",
    "m",
    "docs",
    "home",
    "view",
    "info",
    "show",
    "v",
    "login",
    "logout",
    "whoami",
    "owner",
    "access",
    "deprecate",
    "undeprecate",
    "unpublish",
    "dist-tag",
    "search",
    "sbom",
    "version",
];

/// Two readings of options as one (those before a command and after it).
struct Merged<'a, 'b>(&'a Args<'b>, &'a Args<'b>);

impl Merged<'_, '_> {
    fn has(&self, names: &[&str]) -> bool {
        self.0.has(names) || self.1.has(names)
    }

    /// The switch `name` as the last reading leaves it (`--dry-run` before the command,
    /// `--no-dry-run` after it).
    fn on(&self, name: &str) -> bool {
        let off = format!("--no-{}", name.trim_start_matches('-'));
        for a in [self.1, self.0] {
            if a.has(&[name]) {
                return true;
            }
            if a.has(&[&off]) {
                return false;
            }
        }
        false
    }
    fn value(&self, names: &[&str]) -> Option<&Word> {
        self.1.value(names).or_else(|| self.0.value(names))
    }
}

/// " as a dev dependency" from pnpm's save options.
fn saved_as_pnpm(a: &Merged, n: usize) -> String {
    let kind = if a.has(&["--save-dev"]) {
        "dev"
    } else if a.has(&["--save-optional"]) {
        "optional"
    } else if a.has(&["--save-peer"]) {
        "peer"
    } else {
        return String::new();
    };
    if n > 1 {
        format!(" as {kind} dependencies")
    } else {
        format!(" as a {kind} dependency")
    }
}

/// Where a pnpm command works: `-C` / `--dir`, `-w` (the workspace root), `-r` (every
/// workspace package), `--filter` (the packages it selects), `-g`.
fn pnpm_scope(cx: &Cx, parts: &[&Args]) -> String {
    let has = |names: &[&str]| parts.iter().any(|a| a.has(names));
    let mut out = String::new();
    if has(&["--global"]) {
        out.push_str(" globally");
    }
    let filters: Vec<&Word> = parts
        .iter()
        .flat_map(|a| a.values(&["--filter", "--filter-prod"]))
        .collect();
    if !filters.is_empty() {
        out.push_str(&format!(
            " in the workspace packages matching {}",
            list(quoted(&filters))
        ));
    } else if has(&["--recursive"]) {
        out.push_str(" in every workspace package");
    }
    if has(&["--workspace-root"]) {
        out.push_str(" in the workspace root");
    }
    if let Some(d) = parts.iter().rev().find_map(|a| a.value(&["--dir"])) {
        out.push_str(&format!(" in {}", cx.show(d)));
    }
    out
}

/// The phrase with where it works, before ", with …" of a script.
fn at_scope(mut o: Operation, here: &str) -> Operation {
    if here.is_empty() {
        return o;
    }
    // "run the package script `x` with `--y`": the place goes after the name.
    if let Some(i) = o.phrase.find(" with `")
        && o.phrase.starts_with("run the package script")
    {
        o.phrase.insert_str(i, here);
        return o;
    }
    o.phrase.push_str(here);
    o
}

// ------------------------------------------------------------------ yarn

/// yarn 1 and yarn 2+ (berry): their commands and options where both read them alike;
/// what only one of them has is unknown unless the two describe it the same way.
pub(super) fn yarn(cx: &Cx) -> Option<Operation> {
    let (global, pos) = before_command(cx.args, YARN, COMMANDER)?;
    let dir = global
        .value(&["--cwd"])
        .map(|d| format!(" in {}", cx.show(d)));
    let here = dir.unwrap_or_default();
    let Some(i) = pos else {
        // `yarn` alone installs.
        if global.has(&["--help", "--version"]) {
            return None;
        }
        return Some(at(install(&[]), &here));
    };
    let sub = cx.args.get(i)?;
    if sub.dynamic {
        return None;
    }
    let after = cx.args.get(i + 1..).unwrap_or_default();
    yarn_command(cx, &sub.text, after, &here)
}

fn yarn_command(cx: &Cx, sub: &str, after: &[Word], here: &str) -> Option<Operation> {
    match sub {
        // `yarn workspace NAME COMMAND…` (both): a command in another workspace.
        "workspace" => {
            let (name, rest) = after.split_first()?;
            if name.text.starts_with('-') || name.dynamic {
                return None;
            }
            let (cmd, args) = rest.split_first()?;
            let place = format!("{here} in the workspace {}", q(&name.text));
            return yarn_command(cx, &cmd.text, args, &place);
        }
        // `yarn workspaces foreach [options] COMMAND…` (berry).
        "workspaces" => {
            let (verb, rest) = after.split_first()?;
            if verb.text != "foreach" {
                return None;
            }
            let (opts, at) = before_command(rest, YARN_FOREACH, COMMANDER)?;
            let j = at?;
            let place = if opts.has(&["--all"]) {
                format!("{here} in every workspace")
            } else {
                format!("{here} in the selected workspaces")
            };
            let (cmd, args) = rest.get(j..)?.split_first()?;
            return yarn_command(cx, &cmd.text, args, &place);
        }
        _ => {}
    }
    let (table, script) = match sub {
        "add" => (YARN_ADD, false),
        "install" => (YARN_INSTALL, false),
        "remove" => (YARN_REMOVE, false),
        "up" | "upgrade" => (YARN_UP, false),
        "why" | "info" | "outdated" => (YARN_COMMON, false),
        "version" => (YARN_VERSION, false),
        "run" => (YARN_COMMON, true),
        "dlx"
        | "exec"
        | "node"
        | "set"
        | "npm"
        | "global"
        | "cache"
        | "init"
        | "create"
        | "link"
        | "unlink"
        | "config"
        | "pack"
        | "publish"
        | "plugin"
        | "constraints"
        | "patch"
        | "patch-commit"
        | "rebuild"
        | "dedupe"
        | "explain"
        | "stage"
        | "unplug"
        | "search"
        | "help"
        | "bin"
        | "audit"
        | "autoclean"
        | "check"
        | "generate-lock-entry"
        | "import"
        | "licenses"
        | "list"
        | "login"
        | "logout"
        | "owner"
        | "policies"
        | "tag"
        | "team"
        | "upgrade-interactive"
        | "versions"
        | "sdks"
        | "npm-login"
        | "test"
        | "start"
        | "access" => {
            return yarn_other(cx, sub, after, here);
        }
        // Another word: a package script (both yarns).
        s => {
            return Some(at_scope(script_op(s, after), here));
        }
    };
    if script {
        let (own, at) = before_command(after, table, COMMANDER)?;
        let here = &yarn_dir(cx, &own, here);
        let Some(j) = at else {
            return Some(
                op(Category::Print, "list the package scripts", "list scripts")
                    .outputs(vec![Target::Stdout]),
            );
        };
        let name = after.get(j)?;
        if name.dynamic {
            return None;
        }
        return Some(at_scope(script_op(&name.text, after.get(j + 1..)?), here));
    }
    let a = jsargs::read(after, table, COMMANDER)?;
    let here = &yarn_dir(cx, &a, here);
    let rest = &a.operands;
    let o = match sub {
        "add" if !rest.is_empty() => {
            let mut o = install(rest);
            let kind = if a.has(&["--dev"]) {
                Some("dev")
            } else if a.has(&["--peer"]) {
                Some("peer")
            } else if a.has(&["--optional"]) {
                Some("optional")
            } else {
                None
            };
            if let Some(k) = kind {
                o.phrase.push_str(&if rest.len() > 1 {
                    format!(" as {k} dependencies")
                } else {
                    format!(" as a {k} dependency")
                });
            }
            o
        }
        "install" if rest.is_empty() => install(&[]),
        "remove" => remove(rest, "")?,
        "up" | "upgrade" => update(rest),
        "why" if !rest.is_empty() => op(
            Category::Print,
            &format!("explain why {} is installed", list(quoted(rest))),
            "why",
        )
        .outputs(vec![Target::Stdout]),
        "info" => view(rest)?,
        "outdated" => outdated(rest),
        "version" => {
            // yarn 1: `--new-version 1.2.3`, `--major`; it commits and tags in git. yarn
            // 2+: `version major` (no commit).
            let bumps = [
                "--major",
                "--minor",
                "--patch",
                "--premajor",
                "--preminor",
                "--prepatch",
                "--prerelease",
            ];
            let classic = a
                .value(&["--new-version"])
                .map(|w| w.text.clone())
                .or_else(|| {
                    bumps
                        .iter()
                        .find(|b| a.has(&[b]))
                        .map(|b| b[2..].to_string())
                });
            match (classic, rest.as_slice()) {
                (Some(v), []) => {
                    let mut phrase = format!("bump the package version ({v})");
                    if !a.has(&["--no-git-tag-version"]) {
                        phrase.push_str(", with a git commit and tag");
                    }
                    op(Category::Edit, &phrase, "bump version")
                }
                (None, [bump]) if !a.has(&["--message", "--preid", "--no-git-tag-version"]) => op(
                    Category::Edit,
                    &format!("bump the package version ({})", bump.text),
                    "bump version",
                ),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(at_scope(o, here))
}

/// `--cwd` after the command (yarn 1 reads its global options there too).
fn yarn_dir(cx: &Cx, a: &Args, here: &str) -> String {
    match a.value(&["--cwd"]) {
        Some(d) => format!("{here} in {}", cx.show(d)),
        None => here.to_string(),
    }
}

/// The yarn commands with one form only, or whose words both yarns read the same:
/// `yarn global add` (1), `yarn set version`, `yarn npm publish` (berry), `yarn cache
/// clean`, `yarn dlx` (a runner, see `runner.rs`).
fn yarn_other(cx: &Cx, sub: &str, after: &[Word], here: &str) -> Option<Operation> {
    let words: Vec<&str> = after.iter().map(|w| w.text.as_str()).collect();
    if after.iter().any(|w| w.dynamic) {
        return None;
    }
    let o = match (sub, words.as_slice()) {
        ("test" | "start", _) => script_op(sub, after),
        ("set", ["version", v]) if !v.starts_with('-') => op(
            Category::Fetch,
            &format!("switch the project to yarn {v}"),
            "set version",
        ),
        ("npm", ["publish", rest @ ..]) => {
            let a = jsargs::read(after.get(1..)?, YARN_NPM_PUBLISH, COMMANDER)?;
            let _ = rest;
            if !a.operands.is_empty() {
                return None;
            }
            let o = op(Category::Send, "publish the package", "publish");
            if a.has(&["--dry-run"]) { would(o) } else { o }
        }
        // yarn 1 (yarn 2+: `yarn npm publish`).
        ("publish", _) => {
            let a = jsargs::read(after, YARN_PUBLISH, COMMANDER)?;
            let what = match a.operands.as_slice() {
                [] => "the package".to_string(),
                [one] => cx.show(one),
                _ => return None,
            };
            op(Category::Send, &format!("publish {what}"), "publish")
        }
        ("cache", ["clean"]) => super::python::emptied(
            cx,
            op(Category::Delete, "delete the yarn cache", "clean cache"),
            None,
            "YARN_CACHE_FOLDER",
            "",
        ),
        ("global", ["add", pkgs @ ..])
            if !pkgs.is_empty() && pkgs.iter().all(|p| !p.starts_with('-')) =>
        {
            op(
                Category::Fetch,
                &format!(
                    "install {} globally",
                    list(pkgs.iter().map(|p| q(p)).collect())
                ),
                "install",
            )
        }
        ("global", ["remove", pkgs @ ..])
            if !pkgs.is_empty() && pkgs.iter().all(|p| !p.starts_with('-')) =>
        {
            op(
                Category::Edit,
                &format!(
                    "remove {} from the global packages",
                    list(pkgs.iter().map(|p| q(p)).collect())
                ),
                "remove",
            )
        }
        _ => return None,
    };
    Some(at_scope(o, here))
}

// ------------------------------------------------------------------ bun

/// bun's package manager commands, `run`, `test`, `build`, … (`bun --help`, bun 1.4.5).
/// `None` for running a file (`misc`), `bun x` (a runner), and code (`-e`).
pub(super) fn bun(cx: &Cx) -> Option<Operation> {
    let (global, at) = before_command(cx.args, BUN_RUNTIME, COMMANDER)?;
    if let Some(o) = jsargs::special(&global, "bun", "bun") {
        return Some(o);
    }
    if global.has(&["--revision"]) {
        return None;
    }
    if global.has(&["--eval", "--print"]) {
        // `misc` describes the code; what bun loads before it and the files it reads
        // its environment from are named here.
        let preload = global.values(&["--preload", "--require", "--import"]);
        let env_files = global.values(&["--env-file"]);
        if (preload.is_empty() && env_files.is_empty())
            || cx.cmd.embedded.is_none()
            || !runtime_args_ok("bun", cx.args)
        {
            return None;
        }
        let mut o = misc::run_code(cx);
        loading(&mut o, &preload);
        o.inputs.extend(env_files.iter().map(|w| cx.target(w)));
        return Some(o);
    }
    let i = at?;
    let word = cx.args.get(i)?;
    if word.dynamic {
        return None;
    }
    let sub = word.text.as_str();
    let after = cx.args.get(i + 1..).unwrap_or_default();
    let table = match sub {
        "install" | "i" => BUN_INSTALL,
        "add" | "a" => BUN_ADD,
        "remove" | "rm" => BUN_REMOVE,
        "update" => BUN_UPDATE,
        "outdated" => BUN_OUTDATED,
        "link" => BUN_LINK,
        "unlink" => BUN_UNLINK,
        "publish" => BUN_PUBLISH,
        "patch" => BUN_PATCH,
        "info" => BUN_INFO,
        "why" => BUN_WHY,
        "audit" => BUN_AUDIT,
        "dedupe" => BUN_DEDUPE,
        "prune" => BUN_PRUNE,
        "init" => BUN_INIT,
        "check" => BUN_CHECK,
        "fmt" => BUN_FMT,
        "build" => BUN_BUILD,
        "upgrade" => "--canary --stable --help|-h",
        "pm" => return bun_pm(cx, &global, after),
        "test" => return bun_test(cx, &global, after),
        "run" => return bun_run(cx, &global, after),
        // The template's files land in `--cwd`.
        "create" | "c" if !global.has(&["--cwd"]) => return bun_create(after),
        "create" | "c" => return None,
        "repl" => {
            jsargs::read(after, BUN_RUNTIME, COMMANDER)?;
            return Some(op(Category::RunCode, "start a JavaScript REPL", "repl"));
        }
        "x" | "exec" | "feedback" | "completions" | "getcompletes" | "discord" | "help" => {
            return None;
        }
        // `bun file.ts`: `misc` describes running the file (where it finds the file bun
        // runs), in watch mode here.
        s if looks_like_file(s) => {
            // `bun --cwd web main.ts` runs web/main.ts.
            if global.has(&["--cwd"]) {
                return None;
            }
            let watch = global.has(&["--watch", "--hot"]);
            let preload = global.values(&["--preload", "--require", "--import"]);
            let env_files = global.values(&["--env-file"]);
            if runtime_args_ok("bun", cx.args)
                && !watch
                && preload.is_empty()
                && env_files.is_empty()
            {
                return None;
            }
            let mut o = run_script(cx, word, after);
            if watch {
                o.phrase.push_str(" in watch mode");
            }
            loading(&mut o, &preload);
            o.inputs.extend(env_files.iter().map(|w| cx.target(w)));
            return Some(o);
        }
        // `bun build-docs`: a package script (or a file or a package binary of that
        // name, which bun tries next).
        s => {
            let here = bun_scope(cx, &[&global]);
            return Some(at_scope(script_op(s, after), &here));
        }
    };
    let a = jsargs::read(after, table, COMMANDER)?;
    if a.has(&["--help"]) {
        return Some(super::super::system::help_op(&format!("bun {sub}")));
    }
    let here = bun_scope(cx, &[&global, &a]);
    let rest = &a.operands;
    let dry = a.has(&["--dry-run"]) && !dry_run_taken(cx.args);
    let o = match sub {
        "install" | "i" | "add" | "a" => {
            if matches!(sub, "add" | "a") && rest.is_empty() {
                return None;
            }
            let mut o = install(rest);
            if !rest.is_empty() {
                let kind = if a.has(&["--dev"]) {
                    Some("dev")
                } else if a.has(&["--optional"]) {
                    Some("optional")
                } else if a.has(&["--peer"]) {
                    Some("peer")
                } else {
                    None
                };
                if let Some(k) = kind {
                    o.phrase.push_str(&if rest.len() > 1 {
                        format!(" as {k} dependencies")
                    } else {
                        format!(" as a {k} dependency")
                    });
                }
            }
            o
        }
        "remove" | "rm" => {
            let o = remove(rest, &here)?;
            return Some(if dry { would(o) } else { o });
        }
        "update" => update(rest),
        "outdated" => outdated(rest),
        "audit" => match rest
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .as_slice()
        {
            [] => op(
                Category::Fetch,
                "audit the dependencies for known vulnerabilities",
                "audit",
            ),
            ["fix"] => op(
                Category::Fetch,
                "update the dependencies with known vulnerabilities",
                "audit fix",
            ),
            _ => return None,
        },
        "dedupe" if rest.is_empty() => op(
            Category::Fetch,
            "deduplicate the installed packages",
            "dedupe",
        ),
        "prune" if rest.is_empty() => op(
            Category::Delete,
            "remove the packages that are not in the lockfile from node_modules",
            "prune",
        ),
        "link" => match rest.as_slice() {
            [] => op(Category::Other, "register the package for linking", "link"),
            many => op(
                Category::Edit,
                &format!("link {} into the dependencies", list(quoted(many))),
                "link",
            ),
        },
        "unlink" if rest.is_empty() => op(
            Category::Other,
            "unregister the package for linking",
            "unlink",
        ),
        "publish" => {
            let what = match rest.as_slice() {
                [] => "the package".to_string(),
                [tarball] => cx.show(tarball),
                _ => return None,
            };
            let to = a
                .value(&["--registry"])
                .map_or(String::new(), |r| format!(" to the registry {}", r.text));
            op(Category::Send, &format!("publish {what}{to}"), "publish")
        }
        "patch" => match (rest.as_slice(), a.has(&["--commit"])) {
            ([pkg], false) => op(
                Category::Other,
                &format!("prepare {} for patching", q(&pkg.text)),
                "patch",
            ),
            ([dir], true) => op(
                Category::Edit,
                &format!(
                    "save the changes in {} as a patch of the package",
                    cx.show(dir)
                ),
                "commit patch",
            )
            .inputs(vec![cx.target(dir)]),
            _ => return None,
        },
        "info" => view(rest)?,
        "why" if !rest.is_empty() => op(
            Category::Print,
            &format!("explain why {} is installed", list(quoted(rest))),
            "why",
        )
        .outputs(vec![Target::Stdout]),
        "init" => {
            let (place, out) = match rest.as_slice() {
                [] => (String::new(), None),
                [dir] => (format!(" in {}", cx.show(dir)), Some(cx.target(dir))),
                _ => return None,
            };
            let mut o = op(
                Category::Write,
                &format!("create a Bun project{place}"),
                "create project",
            );
            o.outputs = out.into_iter().collect();
            o
        }
        "check" => {
            let project = a.value(&["--project"]);
            let what = cx
                .files_phrase(rest)
                .or_else(|| project.map(|p| format!("the project {}", cx.show(p))))
                .unwrap_or_else(|| "the project".into());
            let inputs = match (rest.is_empty(), project) {
                (true, Some(p)) => vec![cx.target(p)],
                _ => paths(cx, rest),
            };
            let check = op(
                Category::Other,
                &format!("type-check {what} with bun"),
                "type-check",
            )
            .inputs(inputs);
            if a.has(&["--no-script"]) {
                check
            } else {
                // bun runs the package script `check` when there is one.
                op(
                    Category::RunCode,
                    &format!(
                        "run the package script `check` if there is one, else {}",
                        check.phrase
                    ),
                    "check",
                )
            }
        }
        "fmt" => {
            if a.has(&[
                "--init",
                "--doctor",
                "--stdin-filepath",
                "--staged",
                "--changed",
            ]) {
                return None;
            }
            let fmt = format(cx, "bun", rest, a.has(&["--check"]));
            if a.has(&["--no-script"]) {
                fmt
            } else {
                op(
                    Category::RunCode,
                    &format!(
                        "run the package script `fmt` if there is one, else {}",
                        fmt.phrase
                    ),
                    "format",
                )
            }
        }
        "build" => bun_build(cx, &a)?,
        "upgrade" if rest.is_empty() => op(Category::Fetch, "upgrade bun", "upgrade bun"),
        _ => return None,
    };
    let changes = matches!(
        sub,
        "install"
            | "i"
            | "add"
            | "a"
            | "remove"
            | "rm"
            | "update"
            | "publish"
            | "dedupe"
            | "prune"
            | "audit"
    );
    if dry && changes {
        return Some(at_scope(would(o), &here));
    }
    Some(at_scope(o, &here))
}

/// Where a bun command works: `--cwd`, `--filter`, `--workspaces`, `-g`.
fn bun_scope(cx: &Cx, parts: &[&Args]) -> String {
    let has = |names: &[&str]| parts.iter().any(|a| a.has(names));
    let mut out = String::new();
    if has(&["--global"]) {
        out.push_str(" globally");
    }
    let filters: Vec<&Word> = parts.iter().flat_map(|a| a.values(&["--filter"])).collect();
    if !filters.is_empty() {
        out.push_str(&format!(
            " in the workspace packages matching {}",
            list(quoted(&filters))
        ));
    } else if has(&["--workspaces"]) {
        out.push_str(" in every workspace package");
    }
    if let Some(d) = parts.iter().rev().find_map(|a| a.value(&["--cwd"])) {
        out.push_str(&format!(" in {}", cx.show(d)));
    }
    out
}

/// `bun run SCRIPT|FILE`: bun's options up to the name, the rest is the script's.
fn bun_run(cx: &Cx, global: &Args, after: &[Word]) -> Option<Operation> {
    let (own, at) = before_command(after, BUN_RUNTIME, COMMANDER)?;
    if own.has(&["--eval", "--print", "--help", "--version", "--revision"]) {
        return None;
    }
    let here = bun_scope(cx, &[global, &own]);
    let Some(j) = at else {
        return Some(
            op(Category::Print, "list the package scripts", "list scripts")
                .outputs(vec![Target::Stdout]),
        );
    };
    let script = after.get(j)?;
    if script.dynamic || looks_like_file(&script.text) {
        // `bun run file.ts args`: bun runs the file (in another folder: unknown).
        if !here.is_empty() {
            return None;
        }
        return Some(misc::run_code(&Cx {
            cmd: cx.cmd,
            io: cx.io,
            name: cx.name,
            args: after.get(j..)?,
        }));
    }
    Some(at_scope(
        script_op(&script.text, after.get(j + 1..)?),
        &here,
    ))
}

/// `bun create TEMPLATE [DIR]`: runs `create-TEMPLATE` (or fetches a GitHub repo).
fn bun_create(after: &[Word]) -> Option<Operation> {
    let (template, rest) = after.split_first()?;
    if template.dynamic || template.text.starts_with('-') {
        return None;
    }
    let name = initializer(&template.text)?;
    Some(op(
        Category::RunCode,
        &format!(
            "run the project initializer {}{}",
            q(&name),
            with_args(rest)
        ),
        &format!("run {}", q(&name)),
    ))
}

/// `bun build ENTRY… --outdir DIR` / `--outfile FILE` / `--compile`.
fn bun_build(cx: &Cx, a: &Args) -> Option<Operation> {
    if a.operands.is_empty() {
        return None;
    }
    let what = place(cx, &a.operands);
    let out = a.value(&["--outfile"]).or_else(|| a.value(&["--outdir"]));
    let verb = if a.has(&["--compile"]) {
        "compile"
    } else {
        "bundle"
    };
    let mut phrase = format!("{verb} {what} with bun");
    if a.has(&["--compile"]) {
        phrase = format!("compile {what} into an executable with bun");
    }
    let mut o = match out {
        Some(o) => {
            phrase.push_str(&format!(" into {}", cx.show(o)));
            op(Category::Write, &phrase, verb).outputs(vec![cx.target(o)])
        }
        // Without `--outdir` / `--outfile` the bundle goes to stdout (an executable is
        // written next to the entry, named after it).
        None if a.has(&["--compile"]) => op(Category::Write, &phrase, verb),
        None => op(Category::Other, &phrase, verb).outputs(vec![Target::Stdout]),
    };
    o.inputs = paths(cx, &a.operands);
    if a.has(&["--watch"]) {
        o.phrase.push_str(" in watch mode");
    }
    Some(o)
}

/// `bun pm …` (`bun pm --help`, bun 1.4.5).
fn bun_pm(cx: &Cx, global: &Args, after: &[Word]) -> Option<Operation> {
    let a = jsargs::read(after, BUN_PM, COMMANDER)?;
    // `-g` is part of what `pm ls` / `pm bin` print.
    let here = bun_scope(cx, &[global, &a]).replace(" globally", "");
    let words: Vec<&str> = a.operands.iter().map(|w| w.text.as_str()).collect();
    // The command words must be known; package names may be variables.
    if a.operands.iter().take(2).any(|w| w.dynamic)
        && !matches!(words.first(), Some(&"why" | &"view" | &"trust" | &"ls"))
    {
        return None;
    }
    if a.operands.first().is_some_and(|w| w.dynamic) {
        return None;
    }
    let printed = |phrase: &str, short: &str| {
        op(Category::Print, phrase, short).outputs(vec![Target::Stdout])
    };
    let o = match words.as_slice() {
        ["ls", names @ ..] => {
            let what = if a.has(&["--global"]) {
                "the global packages".to_string()
            } else {
                "the installed packages".to_string()
            };
            if names.is_empty() {
                printed(&format!("list {what}"), "list packages")
            } else {
                printed(
                    &format!(
                        "list the installed versions of {}",
                        list(names.iter().map(|n| q(n)).collect())
                    ),
                    "list packages",
                )
            }
        }
        ["bin"] if a.has(&["--global"]) => {
            printed("print the folder of the global package binaries", "bin")
        }
        ["bin"] => printed("print the folder of the package binaries", "bin"),
        ["why", pkg] => printed(&format!("explain why {} is installed", q(pkg)), "why"),
        ["licenses"] => printed("list the licenses of the installed packages", "licenses"),
        ["whoami"] => {
            op(Category::Fetch, "print the npm user name", "whoami").outputs(vec![Target::Stdout])
        }
        ["view", pkg, fields @ ..] => {
            let words: Vec<&Word> = a.operands.get(1..)?.to_vec();
            let _ = (pkg, fields);
            view(&words)?
        }
        ["hash" | "hash-string" | "hash-print"] => {
            printed("print the hash of the lockfile", "hash")
        }
        ["cache"] => printed("print the bun cache folder", "cache"),
        ["cache", "rm" | "clean"] => {
            let o = super::python::emptied(
                cx,
                op(Category::Delete, "delete the bun cache", "clean cache"),
                a.value(&["--cache-dir"]),
                "BUN_INSTALL_CACHE_DIR",
                "",
            );
            if a.has(&["--dry-run"]) { would(o) } else { o }
        }
        ["untrusted"] => printed(
            "list the dependencies whose scripts were not run",
            "untrusted",
        ),
        ["trust", names @ ..] if !names.is_empty() || a.has(&["--all"]) => op(
            Category::RunCode,
            &if names.is_empty() {
                "run the scripts of every untrusted dependency and trust them".to_string()
            } else {
                format!(
                    "run the scripts of {} and trust them",
                    list(names.iter().map(|n| q(n)).collect())
                )
            },
            "trust",
        ),
        ["pack"] => {
            let mut o = op(Category::Archive, "pack the package", "pack");
            if let Some(d) = a.value(&["--destination"]) {
                o.phrase.push_str(&format!(" into {}", cx.show(d)));
                o.outputs = vec![cx.target(d)];
            }
            if a.has(&["--dry-run"]) {
                o = would(o);
            }
            o
        }
        ["version"] => printed("print the package version", "version"),
        ["version", bump] => op(
            Category::Edit,
            &format!("bump the package version ({bump}), with a git commit and tag"),
            "bump version",
        ),
        ["pkg", "get", ..] => printed("print fields of package.json", "pkg get"),
        ["pkg", "set" | "delete" | "fix", ..] => op(Category::Edit, "change package.json", "pkg"),
        ["migrate"] => op(
            Category::Write,
            "convert another package manager's lockfile into bun.lock",
            "migrate",
        ),
        ["fetch"] => op(
            Category::Fetch,
            "download the dependencies into the cache",
            "fetch",
        ),
        ["scan"] => op(
            Category::Fetch,
            "scan the packages of the lockfile for vulnerabilities",
            "scan",
        ),
        _ => return None,
    };
    Some(at_scope(o, &here))
}

/// Whether `bun ARGS` names one of bun's commands (or its options can't be read): not a
/// file bun runs.
pub(super) fn bun_command(args: &[Word]) -> bool {
    let Some((_, at)) = before_command(args, BUN_RUNTIME, COMMANDER) else {
        return true;
    };
    at.and_then(|i| args.get(i)).is_some_and(|w| {
        !w.dynamic
            && matches!(
                w.text.as_str(),
                "install"
                    | "i"
                    | "add"
                    | "a"
                    | "remove"
                    | "rm"
                    | "update"
                    | "audit"
                    | "dedupe"
                    | "prune"
                    | "outdated"
                    | "link"
                    | "unlink"
                    | "publish"
                    | "patch"
                    | "pm"
                    | "info"
                    | "why"
                    | "build"
                    | "init"
                    | "create"
                    | "c"
                    | "upgrade"
                    | "repl"
                    | "exec"
                    | "x"
                    | "test"
                    | "run"
                    | "check"
                    | "fmt"
                    | "feedback"
                    | "completions"
                    | "getcompletes"
                    | "discord"
                    | "help"
            )
    })
}

// ------------------------------------------------------------------ corepack

/// corepack 0.34 (`corepack --help`): `corepack pnpm …` is a runner (`runner.rs`).
pub(super) fn corepack(cx: &Cx) -> Option<Operation> {
    let a = jsargs::read(cx.args, COREPACK, COMMANDER)?;
    let words: Vec<&str> = a.operands.iter().map(|w| w.text.as_str()).collect();
    if a.operands.iter().any(|w| w.dynamic) {
        return None;
    }
    Some(match words.as_slice() {
        ["enable", names @ ..] => op(
            Category::Write,
            &if names.is_empty() {
                "install the corepack shims of the package managers".to_string()
            } else {
                format!(
                    "install the corepack shims of {}",
                    list(names.iter().map(|n| q(n)).collect())
                )
            },
            "enable",
        ),
        ["disable", names @ ..] => op(
            Category::Delete,
            &if names.is_empty() {
                "remove the corepack shims of the package managers".to_string()
            } else {
                format!(
                    "remove the corepack shims of {}",
                    list(names.iter().map(|n| q(n)).collect())
                )
            },
            "disable",
        ),
        ["prepare" | "install", specs @ ..] => op(
            Category::Fetch,
            &if specs.is_empty() {
                "download the package manager of the project".to_string()
            } else {
                format!("download {}", list(specs.iter().map(|n| q(n)).collect()))
            },
            "prepare",
        ),
        ["use", spec] => op(
            Category::Edit,
            &format!(
                "download {} and set it as the project's package manager",
                q(spec)
            ),
            "use",
        ),
        ["up"] => op(
            Category::Edit,
            "update the project's package manager to its latest release",
            "up",
        ),
        ["cache", "clean" | "clear"] => super::python::emptied(
            cx,
            op(Category::Delete, "delete the corepack cache", "clean cache"),
            None,
            "COREPACK_HOME",
            "",
        ),
        _ => return None,
    })
}

// ------------------------------------------------------------------ option tables

/// npm 11.6's configuration keys and shorthands (`@npmcli/config` definitions): a key
/// with a Boolean type is a switch, one that is also a String takes a value only when the
/// next word is no option, every other takes a value. Every command takes every key.
const NPM: &str = "\
     --_auth= --access= --all|-a --allow-same-version --also= --audit --audit-level= \
     --auth-type= --before|-enjoy-by|--enjoy-by= --bin-links --browser=* --ca= --cache= \
     --cache-max= --cache-min= --cafile= --call|-c= --cert= --cidr= --color=* --commit-hooks \
     --cpu= --depth= --description|-desc|--desc --dev --diff= --diff-ignore-all-space \
     --diff-name-only --diff-no-prefix --diff-dst-prefix= --diff-src-prefix= --diff-text \
     --diff-unified= --dry-run --editor= --engine-strict --expect-result-count= \
     --expect-results --fetch-retries= --fetch-retry-factor= --fetch-retry-maxtimeout= \
     --fetch-retry-mintimeout= --fetch-timeout= --force|-f --foreground-scripts \
     --format-package-lock --fund --git= --git-tag-version --global|-g --globalconfig= \
     --global-style --heading= --https-proxy= --if-present --ignore-scripts --include= \
     --include-staged --include-workspace-root|-iwr|--iwr --init-author-email= \
     --init-author-name= --init-author-url= --init-license= --init-module= --init-type= \
     --init-version= --init-private --init.author.email= --init.author.name= \
     --init.author.url= --init.license= --init.module= --init.version= --install-links \
     --install-strategy= --json --key= --legacy-bundling --legacy-peer-deps --libc= --link \
     --local-address= --location|-L= --lockfile-version= --loglevel= --logs-dir= --logs-max= \
     --long|-l --maxsockets= --message|-m= --node-gyp= --node-options= --noproxy= --offline \
     --omit= --omit-lockfile-registry-resolved --only= --optional --os= --otp= --package= \
     --package-lock --package-lock-only --pack-destination= \
     --parseable|-porcelain|--porcelain|-p --prefer-dedupe --prefer-offline --prefer-online \
     --prefix|-C= --preid= --production --progress --provenance --provenance-file= --proxy= \
     --read-only|-readonly|--readonly --rebuild-bundle --registry|-reg|--reg= \
     --replace-registry-host= --save|-S --save-bundle|-B --save-dev|-D --save-exact|-E \
     --save-optional|-O --save-peer --save-prefix= --save-prod|-P --sbom-format= --sbom-type= \
     --scope= --script-shell= --searchexclude= --searchlimit= --searchopts= \
     --searchstaleness= --shell= --shrinkwrap --sign-git-commit --sign-git-tag \
     --strict-peer-deps --strict-ssl --tag= --tag-version-prefix= --timing --umask= --unicode \
     --update-notifier --usage|-help|--help|-?|-H|-h --user-agent= --userconfig= --version|-v \
     --versions --viewer= --which= --workspace|-w= --workspaces|-ws|--ws --workspaces-update \
     --yes|-y -d --dd|-dd --ddd|-ddd --quiet|-quiet -q -s --silent|-silent --verbose|-verbose \
     --local|-local -n --no|-no";

/// pnpm 10.12's configuration types (`@pnpm/config` and `@pnpm/npm-conf` in its bundle)
/// and the options of `pnpm help <command>`; `-D` / `-P` are `--save-dev` / `--save-prod`
/// (`--dev` / `--prod` for `install`, which shlens doesn't tell apart).
const PNPM: &str = "\
     --access= --allow-same-version --always-auth --also= --audit --auth-type= --bin-links \
     --browser= --ca= --cafile= --cache= --cache-lock-stale= --cache-lock-retries= \
     --cache-lock-wait= --cache-max= --cache-min= --cert= --cidr= --color= --depth= \
     --description --dev --dry-run --editor= --engine-strict --force|-f --fetch-retries= \
     --fetch-retry-factor= --fetch-retry-mintimeout= --fetch-retry-maxtimeout= --git= \
     --git-tag-version --commit-hooks --global|-g --globalconfig= --global-style --group= \
     --https-proxy= --user-agent= --ham-it-up --heading= --if-present --ignore-prepublish \
     --ignore-scripts --init-module= --init-author-name= --init-author-email= \
     --init-author-url= --init-license= --init-version= --json --key= --legacy-bundling \
     --link --local-address= --loglevel= --logstream= --logs-max= --long --maxsockets= \
     --message= --metrics-registry= --node-options= --node-version= --no-proxy= --offline \
     --onload-script= --only= --optional --package-lock --otp= --package-lock-only \
     --parseable --prefer-offline --prefer-online --prefix= --production --progress --proxy= \
     --provenance --read-only --rebuild-bundle --registry= --rollback --save --save-bundle \
     --save-dev|-D --save-exact|-E --save-optional|-O --save-prefix= --save-prod|-P --scope= \
     --script-shell= --scripts-prepend-node-path= --searchopts= --searchexclude= \
     --searchlimit= --searchstaleness= --send-metrics --shell= --shrinkwrap --sign-git-tag \
     --sso-poll-frequency= --sso-type= --strict-ssl --tag= --timing --tmp= --unicode \
     --unsafe-perm --usage --user= --userconfig= --umask= --version|-v --tag-version-prefix= \
     --versions --viewer= --_exit --auto-install-peers --bail --ci --cache-dir= \
     --catalog-mode= --child-concurrency= --merge-git-branch-lockfiles \
     --merge-git-branch-lockfiles-branch-pattern= --config-dir= \
     --dangerously-allow-all-builds --deploy-all-files --dedupe-peer-dependents \
     --dedupe-direct-deps --dedupe-injected-deps --dir|-C= --disallow-workspace-cycles \
     --enable-modules-dir --enable-pre-post-scripts --enable-global-virtual-store \
     --exclude-links-from-lockfile --extend-node-path --fetch-timeout= \
     --fetching-concurrency= --filter|-F= --filter-prod= --force-legacy-deploy \
     --frozen-lockfile --git-checks --git-shallow-hosts= --global-bin-dir= --global-dir= \
     --global-path= --global-pnpmfile= --git-branch-lockfile --hoist --hoist-pattern= \
     --hoist-workspace-packages --ignore-compatibility-db --ignore-dep-scripts \
     --ignore-pnpmfile --ignore-workspace --ignore-workspace-cycles \
     --ignore-workspace-root-check --optimistic-repeat-install --include-workspace-root \
     --init-package-manager --init-type= --inject-workspace-packages --legacy-dir-filtering \
     --link-workspace-packages=* --lockfile --lockfile-dir= --lockfile-directory= \
     --lockfile-include-tarball-url --lockfile-only --manage-package-manager-versions \
     --modules-cache-max-age= --dlx-cache-max-age= --modules-dir= --network-concurrency= \
     --node-linker= --noproxy= --npm-path= --only-built-dependencies= --pack-destination= \
     --pack-gzip-level= --package-import-method= --patches-dir= --pnpmfile= \
     --package-manager-strict --package-manager-strict-version --prefer-frozen-lockfile \
     --prefer-symlinked-executables --prefer-workspace-packages --public-hoist-pattern= \
     --publish-branch= --recursive-install --reporter= --resolution-mode= \
     --resolve-peers-from-workspace-root --aggregate-output --reporter-hide-prefix \
     --save-peer --save-catalog-name= --save-workspace-protocol --shamefully-flatten \
     --shamefully-hoist --shared-workspace-lockfile --shell-emulator --side-effects-cache \
     --side-effects-cache-readonly --symlink --sort --state-dir= --store-dir= --stream \
     --strict-dep-builds --strict-store-pkg-content-check --strict-peer-dependencies \
     --use-beta-cli --use-node-version= --use-running-store-server --use-store-server \
     --use-stderr --verify-deps-before-run --verify-store-integrity \
     --global-virtual-store-dir= --virtual-store-dir= --virtual-store-dir-max-length= \
     --peers-suffix-max-length= --workspace-concurrency= --workspace-packages= \
     --workspace-root|-w --test-pattern= --changed-files-ignore-pattern= --embed-readme \
     --update-notifier --registry-supports-time-field --fail-if-no-match \
     --sync-injected-deps-after-scripts= --help|-h --prod --location= --no-optional \
     --changed-files-ignore- --check --recursive|-r --remote --allow-build= --legacy \
     --edit-dir --ignore-existing --pending --out= --no-git-checks --report-summary \
     --audit-level= --fix --ignore= --ignore-registry-errors --ignore-unfixable --compatible \
     --format= --no-table --sort-by= --exclude-peers --only-projects --package= --shell-mode|-c \
     --silent|-s --no-reporter-hide-prefix --parallel --resume-from= --no-bail --sequential \
     --interactive|-i --latest|-L --workspace --no-frozen-lockfile --fix-lockfile --no-hoist \
     --no-lockfile --resolution-only --config --save-catalog";

/// yarn 1.22's global options (`yarn --help`): before the command (yarn 2+ has only
/// `--cwd` there) and after it.
macro_rules! yarn_global {
    () => {
        "\
     --cache-folder= --check-files --cwd= --disable-pnp --emoji=* --enable-pnp|--pnp --flat \
     --focus --force --frozen-lockfile --global-folder= --har --https-proxy= --ignore-engines \
     --ignore-optional --ignore-platform --ignore-scripts --json --link-duplicates \
     --link-folder= --modules-folder= --mutex= --network-concurrency= --network-timeout= \
     --no-bin-links --no-default-rc --no-lockfile --non-interactive --no-node-version-check \
     --no-progress --offline --otp= --prefer-offline --preferred-cache-folder= \
     --prod|--production=* --proxy= --pure-lockfile --registry= --silent|-s \
     --scripts-prepend-node-path=* --skip-integrity-check --strict-semver --update-checksums \
     --use-yarnrc= --version|-v --verbose --help|-h"
    };
}

/// yarn's options before the command.
const YARN: &str = yarn_global!();

/// `yarn add --help` of yarn 1.22 and yarn 4.12 together (no option means different
/// things in the two), with yarn 1's global options.
const YARN_ADD: &str = concat!(
    yarn_global!(),
    " --ignore-workspace-root-check|-W --dev|-D --peer|-P --optional|-O --exact|-E \
     --tilde|-T --audit|-A --fixed|-F --caret|-C --prefer-dev --interactive|-i --cached \
     --mode="
);

/// `yarn install --help` of yarn 1.22 and yarn 4.12.
const YARN_INSTALL: &str = concat!(
    yarn_global!(),
    " --audit|-A --global|-g --save|-S --save-dev|-D --save-peer|-P --save-optional|-O \
     --save-exact|-E --save-tilde|-T --immutable --immutable-cache --refresh-lockfile \
     --check-cache --check-resolutions --inline-builds --mode="
);

/// `yarn remove --help` of yarn 1.22 and yarn 4.12.
const YARN_REMOVE: &str = concat!(
    yarn_global!(),
    " --ignore-workspace-root-check|-W --all|-A --mode="
);

/// `yarn upgrade --help` (1.22) and `yarn up --help` (4.12).
const YARN_UP: &str = concat!(
    yarn_global!(),
    " --scope|-S= --latest|-L --exact|-E --pattern|-P=* --tilde|-T --caret|-C --audit|-A \
     --interactive|-i --fixed|-F --recursive|-R --mode="
);

/// `yarn why`, `info`, `outdated`, `run --help` of yarn 1.22 and yarn 4.12.
const YARN_COMMON: &str = concat!(
    yarn_global!(),
    " --recursive|-R --peers --all|-A --extra|-X= --cache --dependents --manifest \
     --name-only --virtuals"
);

/// `yarn version --help` of yarn 1.22 and yarn 4.12.
const YARN_VERSION: &str = concat!(
    yarn_global!(),
    " --new-version=* --major --minor --patch --premajor --preminor --prepatch --prerelease \
     --preid=* --message|-m=* --no-git-tag-version --no-commit-hooks --deferred|-d \
     --immediate|-i"
);

/// `yarn workspaces foreach --help` (yarn 4.12).
const YARN_FOREACH: &str = "\
     --from= --all|-A --recursive|-R --worktree|-W --verbose|-v --parallel|-p --interlaced|-i \
     --jobs|-j= --topological|-t --topological-dev --include= --exclude= --no-private --since \
     --dry-run|-n";

/// `yarn publish --help` (yarn 1.22).
const YARN_PUBLISH: &str = concat!(
    yarn_global!(),
    " --new-version=* --message=* --no-git-tag-version --no-commit-hooks --access=* --tag=* \
     --major --minor --patch --premajor --preminor --prepatch --prerelease --preid=*"
);

/// `yarn npm publish --help` (yarn 4.12).
const YARN_NPM_PUBLISH: &str = "\
     --access= --tag= --tolerate-republish --otp= --provenance --dry-run|-n --json";

/// `corepack --help` (corepack 0.34).
const COREPACK: &str = "\
     --install-directory= --global|-g --cache-only --json --output|-o= --help|-h --version|-v";

// The options of bun's package manager commands (`bun <command> --help`, bun 1.4.5):
// those they share, and each one's own. `-c` / `--config` takes its value only attached.

macro_rules! bun_pm {
    () => {
        "--config|-c=? --yarn|-y --production|-p --no-save --save --ca= --cafile= --dry-run \
         --frozen-lockfile --force|-f --cache-dir= --no-cache --silent --quiet --verbose \
         --no-progress --no-summary --no-verify --offline --prefer-offline --ignore-scripts \
         --trust --global|-g --cwd= --env-file= --no-env-file --backend= --registry= \
         --concurrent-scripts= --network-concurrency= --save-text-lockfile --omit= \
         --lockfile-only --linker= --minimum-release-age= --minimum-release-age-excludes= \
         --cpu= --os= --libc= --use-system-ca --use-openssl-ca --use-bundled-ca --help|-h"
    };
}

/// `bun install --help`.
pub(super) const BUN_INSTALL: &str = concat!(
    bun_pm!(),
    " ",
    "--dev|-d --optional --peer --save-prod --exact|-E --filter|-F= --analyze|-a \
         --only-missing --catalog="
);

/// `bun add --help`.
pub(super) const BUN_ADD: &str = concat!(
    bun_pm!(),
    " ",
    "--dev|-d --optional --peer --save-prod --exact|-E --filter|-F= --analyze|-a \
         --only-missing --catalog="
);

/// `bun remove --help`.
pub(super) const BUN_REMOVE: &str = concat!(bun_pm!(), " ", "--filter|-F=");

/// `bun update --help`.
pub(super) const BUN_UPDATE: &str = concat!(
    bun_pm!(),
    " ",
    "--latest|-L --interactive|-i --filter|-F= --recursive|-r --dev|-d --no-optional \
         --depth= --exact|-E"
);

/// `bun outdated --help`.
pub(super) const BUN_OUTDATED: &str = concat!(bun_pm!(), " ", "--filter|-F= --recursive|-r");

/// `bun link --help`.
pub(super) const BUN_LINK: &str = bun_pm!();

/// `bun unlink --help`.
pub(super) const BUN_UNLINK: &str = bun_pm!();

/// `bun publish --help`.
pub(super) const BUN_PUBLISH: &str = concat!(
    bun_pm!(),
    " ",
    "--access= --tag= --otp= --auth-type= --gzip-level= --tolerate-republish --filter|-F= \
         --recursive|-r"
);

/// `bun patch --help`.
pub(super) const BUN_PATCH: &str = concat!(bun_pm!(), " ", "--commit --patches-dir=");

/// `bun info --help`.
pub(super) const BUN_INFO: &str = concat!(bun_pm!(), " ", "--json");

/// `bun why --help`.
pub(super) const BUN_WHY: &str = concat!(bun_pm!(), " ", "--top --depth=");

/// `bun audit --help`.
pub(super) const BUN_AUDIT: &str = "--audit-level= --production|-p --omit= --ignore= --json --dry-run --latest|-L --cwd= \
         --help|-h";

/// `bun dedupe --help`.
pub(super) const BUN_DEDUPE: &str = "--check --dry-run --lockfile-only --frozen-lockfile --linker= --silent --cwd= \
         --help|-h";

/// `bun prune --help`.
pub(super) const BUN_PRUNE: &str = "--production|-p --omit= --check --dry-run --os= --cpu= --libc= --linker= \
         --filter|-F= --silent --cwd= --help|-h";

/// `bun init --help`.
pub(super) const BUN_INIT: &str = "--help|-h --yes|-y --minimal|-m --react|-r=?";

/// `bun check --help`.
pub(super) const BUN_CHECK: &str = "--project|-p= --pretty= --build|-b --no-pretty --all --threads= --timing --cwd= \
         --no-script --help|-h";

/// `bun fmt --help`.
pub(super) const BUN_FMT: &str = "--check|-c --staged --changed= --stdin-filepath= --print-width= --use-tabs --no-semi \
         --single-quote --init --doctor --no-script --all --help|-h";

/// `bun --help` (bun 1.4.5): the runtime options, before a command, for `run` and a file;
/// `--config`, `--shell` and `--inspect*` take their value only attached.
pub(super) const BUN_RUNTIME: &str = "\
     --silent --elide-lines= --version|-v --revision --filter|-F= --bun|-b --no-orphans \
     --shell=? --workspaces --parallel --sequential --no-exit-on-error --watch \
     --watch-kill-signal= --hot --no-clear-screen --check --smol --interactive --preload|-r= \
     --require= --import= --inspect=? --inspect-wait=? --inspect-brk=? --cpu-prof \
     --cpu-prof-name= --cpu-prof-dir= --cpu-prof-md --cpu-prof-interval= --heap-prof \
     --heap-prof-name= --heap-prof-dir= --heap-prof-md --heap-prof-interval= --if-present \
     --no-install --install= -i --eval|-e= --print|-p= --prefer-offline --prefer-latest \
     --port= --conditions= --fetch-preconnect= --experimental-http2-fetch \
     --experimental-http3-fetch --max-http-header-size= --insecure-http-parser \
     --dns-result-order= --experimental-stream-iter --expose-gc --no-deprecation \
     --throw-deprecation --no-warnings --trace-warnings --trace-deprecation \
     --pending-deprecation --redirect-warnings= --disable-warning= --title= \
     --zero-fill-buffers --use-system-ca --use-openssl-ca --use-bundled-ca --redis-preconnect \
     --sql-preconnect --no-addons --no-ffi-cc --unhandled-rejections= --console-depth= \
     --user-agent= --cron-title= --cron-period= --main-fields= --preserve-symlinks \
     --preserve-symlinks-main --extension-order= --tsconfig-override= --define|-d= --drop= \
     --feature= --loader|-l= --no-macros --jsx-factory= --jsx-fragment= --jsx-import-source= \
     --jsx-runtime= --jsx-side-effects --ignore-dce-annotations --env-file= --no-env-file \
     --cwd= --config|-c=? --help|-h";

/// `bun build --help` (bun 1.4.5) and the runtime options it reads too (`-e` is
/// `--external`); `--sourcemap` and `--metafile` take their value only attached.
const BUN_BUILD: &str = "\
     --production --compile --compile-exec-argv= --bytecode-order= --compile-jit-policy= \
     --compile-autoload-dotenv --no-compile-autoload-dotenv --compile-autoload-bunfig \
     --no-compile-autoload-bunfig --compile-autoload-tsconfig --no-compile-autoload-tsconfig \
     --compile-autoload-package-json --no-compile-autoload-package-json \
     --compile-executable-path= --asset= --bytecode --bytecode-depth= --no-optimize-bytecode \
     --watch --no-clear-screen --target= --outdir= --outfile= --metafile=? --metafile-md= \
     --sourcemap=? --banner= --footer= --format= --root= --splitting --no-split-require \
     --no-module-preload --min-chunk-size= --public-path= --external|-e= --allow-unresolved= \
     --reject-unresolved --packages= --entry-naming= --chunk-naming= --asset-naming= \
     --react-fast-refresh --react-compiler --no-bundle --check --emit-dce-annotations \
     --no-deprecated-namespace-object-setters --minify --minify-syntax --minify-whitespace \
     --minify-identifiers --keep-names --css-chunking --conditions= --app --env= \
     --windows-hide-console --windows-icon= --windows-title= --windows-publisher= \
     --windows-version= --windows-description= --windows-copyright= --silent --elide-lines= \
     --version|-v --revision --filter|-F= --bun|-b --no-orphans --shell=? --workspaces \
     --parallel --sequential --no-exit-on-error --watch-kill-signal= --hot --smol \
     --interactive --preload|-r= --require= --import= --inspect=? --inspect-wait=? \
     --inspect-brk=? --cpu-prof --cpu-prof-name= --cpu-prof-dir= --cpu-prof-md \
     --cpu-prof-interval= --heap-prof --heap-prof-name= --heap-prof-dir= --heap-prof-md \
     --heap-prof-interval= --if-present --no-install --install= -i --eval= --print|-p= \
     --prefer-offline --prefer-latest --port= --fetch-preconnect= --experimental-http2-fetch \
     --experimental-http3-fetch --max-http-header-size= --insecure-http-parser \
     --dns-result-order= --experimental-stream-iter --expose-gc --no-deprecation \
     --throw-deprecation --no-warnings --trace-warnings --trace-deprecation \
     --pending-deprecation --redirect-warnings= --disable-warning= --title= \
     --zero-fill-buffers --use-system-ca --use-openssl-ca --use-bundled-ca --redis-preconnect \
     --sql-preconnect --no-addons --no-ffi-cc --unhandled-rejections= --console-depth= \
     --user-agent= --cron-title= --cron-period= --main-fields= --preserve-symlinks \
     --preserve-symlinks-main --extension-order= --tsconfig-override= --define|-d= --drop= \
     --feature= --loader|-l= --no-macros --jsx-factory= --jsx-fragment= --jsx-import-source= \
     --jsx-runtime= --jsx-side-effects --ignore-dce-annotations --env-file= --no-env-file \
     --cwd= --config|-c=? --help|-h";

/// `bun pm --help` (bun 1.4.5): the options of its commands and those of `bun install`.
const BUN_PM: &str = concat!(
    bun_pm!(),
    " --dry-run --destination= --filename= --gzip-level= --quiet --global|-g --all --trusted \
     --prod --json --dev --long --filter|-F= --max-age= --stat --name-only -U="
);
