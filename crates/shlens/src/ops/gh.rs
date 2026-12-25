//! `gh` (the GitHub CLI) and its subcommands.
//!
//! Each subcommand is a flat function over its arguments, with the options it takes from
//! `gh <command> <subcommand> --help` (gh 2.97). Reading from GitHub (view, list) and
//! downloading from it (clone, `release download`, `pr checkout`) is `fetch`; changing
//! something there (create, merge, delete, `api` with another method than GET) is `send`,
//! like `git push`. Opening the browser (`--web`) is `other`.

use super::git::{clone_dir, is_url, message, noted, printed};
use super::search::{attached_value, next_value};
use super::{Args, Cx, OpExt, Stdin, list, may_split, op, q, shell_changes, trunc};
use crate::ir::{Category, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    if cx.name != "gh" {
        return None;
    }
    let args = cx.args;
    let first_word = args.first()?;
    if first_word.dynamic || may_split(first_word) {
        return None;
    }
    let first = first_word.text.as_str();
    match first {
        "--version" => {
            if args.len() != 1 {
                return None;
            }
            return Some(printed(
                Category::Print,
                "print the gh version".into(),
                "gh version",
            ));
        }
        "version" => {
            if args.len() == 1 {
                return Some(printed(
                    Category::Print,
                    "print the gh version".into(),
                    "gh version",
                ));
            }
            if args.len() == 2 && matches!(args[1].text.as_str(), "--help" | "-h") {
                return Some(help("version"));
            }
            return None;
        }
        "--help" | "-h" => {
            if args.len() != 1 {
                return None;
            }
            return Some(help(""));
        }
        "help" => {
            if args[1..]
                .iter()
                .any(|w| w.text.starts_with('-') && w.text != "--help" && w.text != "-h")
            {
                return None;
            }
            let topic: Vec<&str> = args[1..]
                .iter()
                .map(|w| w.text.as_str())
                .take_while(|t| !t.starts_with('-'))
                .collect();
            return Some(help(&topic.join(" ")));
        }
        t if t.starts_with('-') => return None,
        _ => {}
    }
    let group = match first {
        "ext" | "extensions" => "extension",
        g => g,
    };
    let mut words = args[1..].to_vec();
    let mut sub = String::new();
    if !matches!(group, "api" | "browse" | "status") {
        let Ok(name) = take_sub(&mut words, group) else {
            return Some(help(group));
        };
        sub = canonical(group, &name?).to_string();
    }
    if (group, sub.as_str()) == ("repo", "deploy-key") {
        let Ok(action) = take_sub(&mut words, "repo") else {
            return Some(help("repo deploy-key"));
        };
        sub = format!("deploy-key {}", canonical(group, &action?));
    }
    let sub = sub.as_str();
    let (spec, handler) = lookup(group, sub)?;
    let short = if sub.is_empty() {
        format!("gh {group}")
    } else {
        format!("gh {group} {sub}")
    };
    let inner = Cx {
        cmd: cx.cmd,
        io: cx.io,
        name: cx.name,
        args: &words,
    };
    let (a, after) = read(&words, spec)?;
    if asks_help(&a, spec) {
        return Some(help(short.trim_start_matches("gh ")));
    }
    let g = G {
        cx: &inner,
        a,
        after,
        short,
        repo_flag: spec.values.contains(&"--repo"),
    };
    let mut o = handler(&g)?;
    if !matches!(group, "auth" | "api")
        && let Some(h) = g.gh_host()
        && !g.names_host(&h)
    {
        o.phrase.push_str(&format!(" on {h}"));
    }
    Some(o)
}

/// Complete option set of one `gh` subcommand (gh 2.97.0).
#[derive(Clone, Copy)]
struct Spec {
    /// Options taking a mandatory value (`--repo OWNER/REPO`, `-R o/r`).
    values: &'static [&'static str],
    /// Boolean switches (`--web`, `-d`, `--draft=false`).
    switches: &'static [&'static str],
    /// Options with an optional attached value (`gh browse -c[=SHA]`).
    optional: &'static [&'static str],
}

const fn spec(values: &'static [&'static str], switches: &'static [&'static str]) -> Spec {
    Spec {
        values,
        switches,
        optional: &[],
    }
}

/// Options and arguments as gh reads them (cobra/pflag), strictly against `spec`:
/// an option not in `spec` (other than `--help`, and `-h` when the subcommand doesn't use
/// `-h`), a missing value, an invalid boolean value, an option word the shell may change,
/// or a splittable option value returns `None`.
fn read<'a>(words: &'a [Word], spec: Spec) -> Option<(Args<'a>, &'a [Word])> {
    let is_val = |n: &str| spec.values.contains(&n);
    let is_sw = |n: &str| {
        n == "--help"
            || (n == "-h" && !spec.values.contains(&"-h") && !spec.switches.contains(&"-h"))
            || spec.switches.contains(&n)
    };
    let is_opt = |n: &str| spec.optional.contains(&n);
    let mut flags = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" && !w.dynamic && !may_split(w) {
            return Some((Args { flags, operands }, &words[i..]));
        }
        if t.len() < 2 || !t.starts_with('-') {
            operands.push(w);
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (long, None),
            };
            if shell_changes(w, name) {
                return None;
            }
            let full = format!("--{name}");
            if is_val(&full) {
                let val = match attached {
                    Some(v) => attached_value(w, v)?,
                    None => next_value(words, &mut i)?.clone(),
                };
                flags.push((full, Some(val)));
            } else if is_opt(&full) {
                let val = match attached {
                    Some(v) => Some(attached_value(w, v)?),
                    None => None,
                };
                flags.push((full, val));
            } else if is_sw(&full) {
                let val = match attached {
                    Some(v) => {
                        let v = attached_value(w, v)?;
                        if !v.dynamic && boolean(&v.text).is_none() {
                            return None;
                        }
                        Some(v)
                    }
                    None => None,
                };
                flags.push((full, val));
            } else {
                return None;
            }
            continue;
        }
        let mut rest = &t[1..];
        while let Some(c) = rest.chars().next() {
            if shell_changes(w, &c.to_string()) {
                return None;
            }
            let name = format!("-{c}");
            let after = &rest[c.len_utf8()..];
            if is_val(&name) {
                let val = if let Some(v) = after.strip_prefix('=') {
                    attached_value(w, v)?
                } else if after.is_empty() {
                    next_value(words, &mut i)?.clone()
                } else {
                    attached_value(w, after)?
                };
                flags.push((name, Some(val)));
                break;
            }
            if is_opt(&name) {
                if let Some(v) = after.strip_prefix('=') {
                    flags.push((name, Some(attached_value(w, v)?)));
                    break;
                }
                if !after.is_empty() {
                    flags.push((name, Some(attached_value(w, after)?)));
                    break;
                }
                flags.push((name, None));
                break;
            }
            if is_sw(&name) {
                if let Some(v) = after.strip_prefix('=') {
                    let v = attached_value(w, v)?;
                    if !v.dynamic && boolean(&v.text).is_none() {
                        return None;
                    }
                    flags.push((name, Some(v)));
                    break;
                }
                flags.push((name, None));
                rest = after;
                continue;
            }
            return None;
        }
    }
    Some((Args { flags, operands }, &words[words.len()..]))
}

/// `--help` (the last `--help` / `-h` is on, not `--help=false`), or `-h` where the
/// subcommand has no `-h` of its own (pflag answers an unknown `-h` with the help).
fn asks_help(a: &Args, spec: Spec) -> bool {
    let sub_has_h = spec.values.contains(&"-h") || spec.switches.contains(&"-h");
    a.flags
        .iter()
        .rev()
        .find(|(f, _)| f == "--help" || (f == "-h" && !sub_has_h))
        .is_some_and(|(_, v)| v.as_ref().is_none_or(|v| boolean(&v.text) == Some(true)))
}

/// A switch's value as pflag reads it (`strconv.ParseBool`); `None`: not a boolean (gh
/// fails).
fn boolean(t: &str) -> Option<bool> {
    match t {
        "1" | "t" | "T" | "true" | "TRUE" | "True" => Some(true),
        "0" | "f" | "F" | "false" | "FALSE" | "False" => Some(false),
        _ => None,
    }
}

/// Takes the subcommand out of `words`: the first argument, after the persistent options
/// of the command (`gh pr -R o/r view 12`). `Err`: a help request for the command (`gh pr
/// --help`, `gh pr -h`); `Ok(None)`: no subcommand (or an unknown option before it).
fn take_sub(words: &mut Vec<Word>, group: &str) -> Result<Option<String>, ()> {
    let has_repo = matches!(
        group,
        "pr" | "issue"
            | "run"
            | "release"
            | "workflow"
            | "cache"
            | "label"
            | "secret"
            | "variable"
            | "repo"
    );
    let mut i = 0;
    while let Some(w) = words.get(i) {
        if w.dynamic || may_split(w) {
            return Ok(None);
        }
        match w.text.as_str() {
            "--" => return Ok(None),
            "--help" | "-h" => return Err(()),
            "-R" | "--repo" if has_repo => {
                if words.get(i + 1).is_none_or(may_split) {
                    return Ok(None);
                }
                i += 2;
            }
            t if has_repo && (t.starts_with("--repo=") || (t.starts_with("-R") && t.len() > 2)) => {
                i += 1;
            }
            t if t.starts_with('-') && t.len() > 1 => return Ok(None),
            _ => return Ok(Some(words.remove(i).text)),
        }
    }
    Ok(None)
}

/// The name a subcommand goes by, for its aliases (`gh pr ls`, `gh pr co`).
fn canonical<'s>(group: &str, sub: &'s str) -> &'s str {
    match (group, sub) {
        (_, "ls") => "list",
        ("pr" | "issue" | "release" | "repo" | "gist", "new") => "create",
        ("pr", "co") => "checkout",
        ("secret" | "variable", "remove") => "delete",
        ("extension", "uninstall") => "remove",
        (_, s) => s,
    }
}

type Handler = fn(&G) -> Option<Operation>;

fn lookup(group: &str, sub: &str) -> Option<(Spec, Handler)> {
    const WEB: &[&str] = &["-w", "--web"];
    const YES: &[&str] = &["--yes"];
    const Y_YES: &[&str] = &["-y", "--yes"];
    const COMMENTS_WEB: &[&str] = &["-c", "--comments", "-w", "--web"];
    const COMMENT_SW: &[&str] = &[
        "--create-if-none",
        "--delete-last",
        "--edit-last",
        "-e",
        "--editor",
        "-w",
        "--web",
        "--yes",
    ];
    const FORCE: &[&str] = &["-f", "--force"];
    const ALL: &[&str] = &["-a", "--all"];
    const USER_SW: &[&str] = &["-u", "--user"];
    Some(match (group, sub) {
        ("api", _) => (
            spec(
                API,
                &[
                    "--allow-escape-sequences",
                    "-i",
                    "--include",
                    "--paginate",
                    "--silent",
                    "--slurp",
                    "--verbose",
                ],
            ),
            api,
        ),
        ("browse", _) => (
            Spec {
                values: BROWSE,
                switches: &[
                    "-a",
                    "--actions",
                    "--blame",
                    "-n",
                    "--no-browser",
                    "-p",
                    "--projects",
                    "-r",
                    "--releases",
                    "-s",
                    "--settings",
                    "-w",
                    "--wiki",
                ],
                optional: &["-c", "--commit"],
            },
            browse,
        ),
        ("status", _) => (spec(STATUS, &[]), status),
        ("pr", "view") => (spec(PR_VIEW, COMMENTS_WEB), pr_view),
        ("pr", "list") => (spec(PR_LIST, &["-d", "--draft", "-w", "--web"]), pr_list),
        ("pr", "create") => (
            spec(
                PR_CREATE,
                &[
                    "-d",
                    "--draft",
                    "--dry-run",
                    "-e",
                    "--editor",
                    "-f",
                    "--fill",
                    "--fill-first",
                    "--fill-verbose",
                    "--no-maintainer-edit",
                    "-w",
                    "--web",
                ],
            ),
            pr_create,
        ),
        ("pr", "merge") => (
            spec(
                PR_MERGE,
                &[
                    "--admin",
                    "--auto",
                    "-d",
                    "--delete-branch",
                    "--disable-auto",
                    "-m",
                    "--merge",
                    "-r",
                    "--rebase",
                    "-s",
                    "--squash",
                ],
            ),
            pr_merge,
        ),
        ("pr", "checks") => (
            spec(
                PR_CHECKS,
                &["--fail-fast", "--required", "--watch", "-w", "--web"],
            ),
            pr_checks,
        ),
        ("pr", "diff") => (
            spec(
                PR_DIFF,
                &[
                    "--allow-escape-sequences",
                    "--name-only",
                    "--patch",
                    "-w",
                    "--web",
                ],
            ),
            pr_diff,
        ),
        ("pr", "checkout") => (
            spec(
                PR_CHECKOUT,
                &["--detach", "-f", "--force", "--recurse-submodules"],
            ),
            pr_checkout,
        ),
        ("pr", "comment") => (spec(PR_COMMENT, COMMENT_SW), pr_comment),
        ("pr", "review") => (
            spec(
                PR_REVIEW,
                &[
                    "-a",
                    "--approve",
                    "-c",
                    "--comment",
                    "-r",
                    "--request-changes",
                ],
            ),
            pr_review,
        ),
        ("pr", "edit") => (spec(PR_EDIT, &["--remove-milestone"]), pr_edit),
        ("pr", "close") => (spec(PR_CLOSE, &["-d", "--delete-branch"]), pr_close),
        ("pr", "reopen") => (spec(PR_REOPEN, &[]), pr_reopen),
        ("pr", "ready") => (spec(PR_READY, &["--undo"]), pr_ready),
        ("pr", "status") => (spec(PR_STATUS, &["-c", "--conflict-status"]), pr_status),
        ("pr", "update-branch") => (spec(PR_UPDATE_BRANCH, &["--rebase"]), pr_update_branch),
        ("pr", "revert") => (spec(PR_REVERT, &["-d", "--draft"]), pr_revert),
        ("pr", "lock") => (spec(PR_LOCK, &[]), pr_lock),
        ("pr", "unlock") => (spec(REPO_ONLY, &[]), pr_lock),
        ("run", "list") => (spec(RUN_LIST, ALL), run_list),
        ("run", "view") => (
            spec(
                RUN_VIEW,
                &[
                    "--exit-status",
                    "--log",
                    "--log-failed",
                    "-v",
                    "--verbose",
                    "-w",
                    "--web",
                ],
            ),
            run_view,
        ),
        ("run", "watch") => (spec(RUN_WATCH, &["--compact", "--exit-status"]), run_watch),
        ("run", "rerun") => (spec(RUN_RERUN, &["-d", "--debug", "--failed"]), run_rerun),
        ("run", "cancel") => (spec(REPO_ONLY, &["--force"]), run_cancel),
        ("run", "delete") => (spec(REPO_ONLY, &[]), run_delete),
        ("run", "download") => (spec(RUN_DOWNLOAD, &[]), run_download),
        ("issue", "view") => (spec(ISSUE_VIEW, COMMENTS_WEB), issue_view),
        ("issue", "list") => (spec(ISSUE_LIST, WEB), issue_list),
        ("issue", "create") => (
            spec(ISSUE_CREATE, &["-e", "--editor", "-w", "--web"]),
            issue_create,
        ),
        ("issue", "comment") => (spec(ISSUE_COMMENT, COMMENT_SW), issue_comment),
        ("issue", "close") => (spec(ISSUE_CLOSE, &[]), issue_close),
        ("issue", "reopen") => (spec(ISSUE_REOPEN, &[]), issue_reopen),
        ("issue", "edit") => (
            spec(
                ISSUE_EDIT,
                &["--remove-milestone", "--remove-parent", "--remove-type"],
            ),
            issue_edit,
        ),
        ("issue", "delete") => (spec(REPO_ONLY, YES), issue_delete),
        ("issue", "transfer") => (spec(REPO_ONLY, &[]), issue_transfer),
        ("issue", "develop") => (
            spec(ISSUE_DEVELOP, &["-c", "--checkout", "-l", "--list"]),
            issue_develop,
        ),
        ("issue", "status") => (spec(ISSUE_STATUS, &[]), issue_status),
        ("issue", "pin" | "unpin") => (spec(REPO_ONLY, &[]), issue_pin),
        ("issue", "lock") => (spec(ISSUE_LOCK, &[]), issue_lock),
        ("issue", "unlock") => (spec(REPO_ONLY, &[]), issue_lock),
        ("release", "view") => (spec(RELEASE_VIEW, WEB), release_view),
        ("release", "list") => (
            spec(
                RELEASE_LIST,
                &["--exclude-drafts", "--exclude-pre-releases"],
            ),
            release_list,
        ),
        ("release", "create") => (
            spec(
                RELEASE_CREATE,
                &[
                    "-d",
                    "--draft",
                    "--fail-on-no-commits",
                    "--generate-notes",
                    "--latest",
                    "--notes-from-tag",
                    "-p",
                    "--prerelease",
                    "--verify-tag",
                ],
            ),
            release_create,
        ),
        ("release", "download") => (
            spec(
                RELEASE_DOWNLOAD,
                &["--allow-escape-sequences", "--clobber", "--skip-existing"],
            ),
            release_download,
        ),
        ("release", "upload") => (spec(REPO_ONLY, &["--clobber"]), release_upload),
        ("release", "delete") => (
            spec(REPO_ONLY, &["--cleanup-tag", "-y", "--yes"]),
            release_delete,
        ),
        ("release", "delete-asset") => (spec(REPO_ONLY, Y_YES), release_delete_asset),
        ("release", "edit") => (
            spec(
                RELEASE_EDIT,
                &["--draft", "--latest", "--prerelease", "--verify-tag"],
            ),
            release_edit,
        ),
        ("release", "verify") => (spec(RELEASE_VERIFY, &[]), release_verify),
        ("release", "verify-asset") => (spec(RELEASE_VERIFY, &[]), release_verify_asset),
        ("repo", "view") => (spec(REPO_VIEW, WEB), repo_view),
        ("repo", "clone") => (spec(REPO_CLONE, &["--no-upstream"]), repo_clone),
        ("repo", "create") => (
            spec(
                REPO_CREATE,
                &[
                    "--add-readme",
                    "-c",
                    "--clone",
                    "--disable-issues",
                    "--disable-wiki",
                    "--include-all-branches",
                    "--internal",
                    "--private",
                    "--public",
                    "--push",
                ],
            ),
            repo_create,
        ),
        ("repo", "list") => (
            spec(
                REPO_LIST,
                &["--archived", "--fork", "--no-archived", "--source"],
            ),
            repo_list,
        ),
        ("repo", "edit") => (
            spec(
                REPO_EDIT,
                &[
                    "--accept-visibility-change-consequences",
                    "--allow-forking",
                    "--allow-update-branch",
                    "--delete-branch-on-merge",
                    "--enable-advanced-security",
                    "--enable-auto-merge",
                    "--enable-discussions",
                    "--enable-issues",
                    "--enable-merge-commit",
                    "--enable-projects",
                    "--enable-rebase-merge",
                    "--enable-secret-scanning",
                    "--enable-secret-scanning-push-protection",
                    "--enable-squash-merge",
                    "--enable-wiki",
                    "--template",
                ],
            ),
            repo_edit,
        ),
        ("repo", "fork") => (
            spec(REPO_FORK, &["--clone", "--default-branch-only", "--remote"]),
            repo_fork,
        ),
        ("repo", "set-default") => (
            spec(&[], &["-u", "--unset", "-v", "--view"]),
            repo_set_default,
        ),
        ("repo", "archive" | "unarchive") => (spec(&[], Y_YES), repo_archive),
        ("repo", "delete") => (spec(&[], YES), repo_archive),
        ("repo", "rename") => (spec(REPO_ONLY, Y_YES), repo_rename),
        ("repo", "sync") => (spec(REPO_SYNC, &["--force"]), repo_sync),
        ("repo", "read-file") => (
            spec(REPO_READ_FILE, &["--allow-escape-sequences", "--clobber"]),
            repo_read_file,
        ),
        ("repo", "read-dir") => (spec(REPO_READ_DIR, &[]), repo_read_dir),
        ("repo", "deploy-key add") => (
            spec(REPO_DEPLOY_KEY_ADD, &["-w", "--allow-write"]),
            deploy_key_add,
        ),
        ("repo", "deploy-key list") => (spec(REPO_DEPLOY_KEY_LIST, &[]), deploy_key_list),
        ("repo", "deploy-key delete") => (spec(REPO_ONLY, &[]), deploy_key_delete),
        ("workflow", "list") => (spec(WORKFLOW_LIST, ALL), workflow_list),
        ("workflow", "view") => (
            spec(WORKFLOW_VIEW, &["-w", "--web", "-y", "--yaml"]),
            workflow_view,
        ),
        ("workflow", "run") => (spec(WORKFLOW_RUN, &["--json"]), workflow_run),
        ("workflow", "enable" | "disable") => (spec(REPO_ONLY, &[]), workflow_enable),
        ("auth", "status") => (
            spec(AUTH_STATUS, &["-a", "--active", "-t", "--show-token"]),
            auth_status,
        ),
        ("auth", "token") => (spec(AUTH_USER, &[]), auth_token),
        ("auth", "login") => (
            spec(
                AUTH_LOGIN,
                &[
                    "-c",
                    "--clipboard",
                    "--insecure-storage",
                    "--skip-ssh-key",
                    "-w",
                    "--web",
                    "--with-token",
                ],
            ),
            auth_login,
        ),
        ("auth", "logout") => (spec(AUTH_USER, &[]), auth_logout),
        ("auth", "refresh") => (
            spec(
                AUTH_REFRESH,
                &["-c", "--clipboard", "--insecure-storage", "--reset-scopes"],
            ),
            auth_refresh,
        ),
        ("auth", "switch") => (spec(AUTH_USER, &[]), auth_switch),
        ("auth", "setup-git") => (spec(AUTH_HOST, FORCE), auth_setup_git),
        ("search", "issues") => (
            spec(
                SEARCH_ISSUES,
                &[
                    "--archived",
                    "--include-prs",
                    "--locked",
                    "--no-assignee",
                    "--no-label",
                    "--no-milestone",
                    "--no-project",
                    "-w",
                    "--web",
                ],
            ),
            search,
        ),
        ("search", "prs") => (
            spec(
                SEARCH_PRS,
                &[
                    "--archived",
                    "--draft",
                    "--locked",
                    "--merged",
                    "--no-assignee",
                    "--no-label",
                    "--no-milestone",
                    "--no-project",
                    "-w",
                    "--web",
                ],
            ),
            search,
        ),
        ("search", "code") => (spec(SEARCH_CODE, WEB), search),
        ("search", "repos") => (spec(SEARCH_REPOS, &["--archived", "-w", "--web"]), search),
        ("search", "commits") => (spec(SEARCH_COMMITS, &["--merge", "-w", "--web"]), search),
        ("secret", "list") => (spec(SECRET_LIST, USER_SW), secret_list),
        ("secret", "set") => (
            spec(
                SECRET_SET,
                &["--no-repos-selected", "--no-store", "-u", "--user"],
            ),
            secret_set,
        ),
        ("secret", "delete") => (spec(SECRET_DELETE, USER_SW), secret_delete),
        ("variable", "list") => (spec(VARIABLE_LIST, &[]), variable_list),
        ("variable", "get") => (spec(VARIABLE_LIST, &[]), variable_get),
        ("variable", "set") => (spec(VARIABLE_SET, &[]), variable_set),
        ("variable", "delete") => (spec(VARIABLE_DELETE, &[]), variable_delete),
        ("label", "list") => (spec(LABEL_LIST, WEB), label_list),
        ("label", "create") => (spec(LABEL_CREATE, FORCE), label_create),
        ("label", "edit") => (spec(LABEL_EDIT, &[]), label_edit),
        ("label", "delete") => (spec(REPO_ONLY, YES), label_delete),
        ("label", "clone") => (spec(REPO_ONLY, FORCE), label_clone),
        ("gist", "list") => (
            spec(GIST_LIST, &["--include-content", "--public", "--secret"]),
            gist_list,
        ),
        ("gist", "view") => (
            spec(
                GIST_VIEW,
                &[
                    "--allow-escape-sequences",
                    "--files",
                    "-r",
                    "--raw",
                    "-w",
                    "--web",
                ],
            ),
            gist_view,
        ),
        ("gist", "create") => (
            spec(GIST_CREATE, &["-p", "--public", "-w", "--web"]),
            gist_create,
        ),
        ("gist", "edit") => (spec(GIST_EDIT, &[]), gist_edit),
        ("gist", "delete") => (spec(&[], YES), gist_delete),
        ("gist", "clone") => (spec(&[], &[]), gist_clone),
        ("gist", "rename") => (spec(&[], &[]), gist_rename),
        ("cache", "list") => (spec(CACHE_LIST, &[]), cache_list),
        ("cache", "delete") => (
            spec(CACHE_DELETE, &["-a", "--all", "--succeed-on-no-caches"]),
            cache_delete,
        ),
        ("extension", "list") => (spec(&[], &[]), extension_list),
        ("extension", "install") => (spec(EXTENSION_INSTALL, &["--force"]), extension_install),
        ("extension", "remove") => (spec(&[], &[]), extension_remove),
        ("extension", "upgrade") => (
            spec(&[], &["--all", "--dry-run", "--force"]),
            extension_upgrade,
        ),
        ("extension", "search") => (spec(EXTENSION_SEARCH, WEB), extension_search),
        ("extension", "browse") => (
            spec(&[], &["--debug", "-s", "--single-column"]),
            extension_browse,
        ),
        ("extension", "create") => (spec(EXTENSION_CREATE, &[]), extension_create),
        _ => return None,
    })
}

// ------------------------------------------------------------------ option tables
//
// The options that take a value, per subcommand (`gh <command> <subcommand> --help`).
// Options with an optional value (`gh browse -c[=SHA]`) take it only after `=`: they
// are left out, so the next word stays an argument.

const REPO_ONLY: &[&str] = &["-R", "--repo"];
const API: &[&str] = &[
    "--cache",
    "-F",
    "--field",
    "-H",
    "--header",
    "--hostname",
    "--input",
    "-q",
    "--jq",
    "-X",
    "--method",
    "-p",
    "--preview",
    "-f",
    "--raw-field",
    "-t",
    "--template",
];
const AUTH_HOST: &[&str] = &["-h", "--hostname"];
const AUTH_USER: &[&str] = &["-h", "--hostname", "-u", "--user"];
const AUTH_LOGIN: &[&str] = &["-p", "--git-protocol", "-h", "--hostname", "-s", "--scopes"];
const AUTH_REFRESH: &[&str] = &[
    "-h",
    "--hostname",
    "-r",
    "--remove-scopes",
    "-s",
    "--scopes",
];
const AUTH_STATUS: &[&str] = &["-h", "--hostname", "--jq", "--json", "--template"];
const BROWSE: &[&str] = &["-b", "--branch", "-R", "--repo"];
const CACHE_DELETE: &[&str] = &["-r", "--ref", "-R", "--repo"];
const CACHE_LIST: &[&str] = &[
    "-q",
    "--jq",
    "--json",
    "-k",
    "--key",
    "-L",
    "--limit",
    "-O",
    "--order",
    "-r",
    "--ref",
    "-S",
    "--sort",
    "-t",
    "--template",
    "-R",
    "--repo",
];
const EXTENSION_CREATE: &[&str] = &["--precompiled"];
const EXTENSION_INSTALL: &[&str] = &["--pin"];
const EXTENSION_SEARCH: &[&str] = &[
    "-q",
    "--jq",
    "--json",
    "--license",
    "-L",
    "--limit",
    "--order",
    "--owner",
    "--sort",
    "-t",
    "--template",
];
const GIST_CREATE: &[&str] = &["-d", "--desc", "-f", "--filename"];
const GIST_EDIT: &[&str] = &[
    "-a",
    "--add",
    "-d",
    "--desc",
    "-f",
    "--filename",
    "-r",
    "--remove",
];
const GIST_LIST: &[&str] = &["--filter", "-L", "--limit"];
const GIST_VIEW: &[&str] = &["-f", "--filename"];
const ISSUE_CLOSE: &[&str] = &[
    "-c",
    "--comment",
    "--duplicate-of",
    "-r",
    "--reason",
    "-R",
    "--repo",
];
const ISSUE_COMMENT: &[&str] = &["-b", "--body", "-F", "--body-file", "-R", "--repo"];
const ISSUE_CREATE: &[&str] = &[
    "-a",
    "--assignee",
    "--blocked-by",
    "--blocking",
    "-b",
    "--body",
    "-F",
    "--body-file",
    "-l",
    "--label",
    "-m",
    "--milestone",
    "--parent",
    "-p",
    "--project",
    "--recover",
    "-T",
    "--template",
    "-t",
    "--title",
    "--type",
    "-R",
    "--repo",
];
const ISSUE_DEVELOP: &[&str] = &[
    "-b",
    "--base",
    "--branch-repo",
    "-n",
    "--name",
    "-R",
    "--repo",
];
const ISSUE_EDIT: &[&str] = &[
    "--add-assignee",
    "--add-blocked-by",
    "--add-blocking",
    "--add-label",
    "--add-project",
    "--add-sub-issue",
    "-b",
    "--body",
    "-F",
    "--body-file",
    "-m",
    "--milestone",
    "--parent",
    "--remove-assignee",
    "--remove-blocked-by",
    "--remove-blocking",
    "--remove-label",
    "--remove-project",
    "--remove-sub-issue",
    "-t",
    "--title",
    "--type",
    "-R",
    "--repo",
];
const ISSUE_LIST: &[&str] = &[
    "--app",
    "-a",
    "--assignee",
    "-A",
    "--author",
    "-q",
    "--jq",
    "--json",
    "-l",
    "--label",
    "-L",
    "--limit",
    "--mention",
    "-m",
    "--milestone",
    "-S",
    "--search",
    "-s",
    "--state",
    "-t",
    "--template",
    "--type",
    "-R",
    "--repo",
];
const ISSUE_LOCK: &[&str] = &["-r", "--reason", "-R", "--repo"];
const ISSUE_REOPEN: &[&str] = &["-c", "--comment", "-R", "--repo"];
const ISSUE_STATUS: &[&str] = &["-q", "--jq", "--json", "-t", "--template", "-R", "--repo"];
const ISSUE_VIEW: &[&str] = ISSUE_STATUS;
const LABEL_CREATE: &[&str] = &["-c", "--color", "-d", "--description", "-R", "--repo"];
const LABEL_EDIT: &[&str] = &[
    "-c",
    "--color",
    "-d",
    "--description",
    "-n",
    "--name",
    "-R",
    "--repo",
];
const LABEL_LIST: &[&str] = &[
    "-q",
    "--jq",
    "--json",
    "-L",
    "--limit",
    "--order",
    "-S",
    "--search",
    "--sort",
    "-t",
    "--template",
    "-R",
    "--repo",
];
const PR_CHECKOUT: &[&str] = &["-b", "--branch", "-R", "--repo"];
const PR_CHECKS: &[&str] = &[
    "-i",
    "--interval",
    "-q",
    "--jq",
    "--json",
    "-t",
    "--template",
    "-R",
    "--repo",
];
const PR_CLOSE: &[&str] = &["-c", "--comment", "-R", "--repo"];
const PR_COMMENT: &[&str] = ISSUE_COMMENT;
const PR_CREATE: &[&str] = &[
    "-a",
    "--assignee",
    "-B",
    "--base",
    "-b",
    "--body",
    "-F",
    "--body-file",
    "-H",
    "--head",
    "-l",
    "--label",
    "-m",
    "--milestone",
    "-p",
    "--project",
    "--recover",
    "-r",
    "--reviewer",
    "-T",
    "--template",
    "-t",
    "--title",
    "-R",
    "--repo",
];
const PR_DIFF: &[&str] = &["--color", "-e", "--exclude", "-R", "--repo"];
const PR_EDIT: &[&str] = &[
    "--add-assignee",
    "--add-label",
    "--add-project",
    "--add-reviewer",
    "-B",
    "--base",
    "-b",
    "--body",
    "-F",
    "--body-file",
    "-m",
    "--milestone",
    "--remove-assignee",
    "--remove-label",
    "--remove-project",
    "--remove-reviewer",
    "-t",
    "--title",
    "-R",
    "--repo",
];
const PR_LIST: &[&str] = &[
    "--app",
    "-a",
    "--assignee",
    "-A",
    "--author",
    "-B",
    "--base",
    "-H",
    "--head",
    "-q",
    "--jq",
    "--json",
    "-l",
    "--label",
    "-L",
    "--limit",
    "-S",
    "--search",
    "-s",
    "--state",
    "-t",
    "--template",
    "-R",
    "--repo",
];
const PR_LOCK: &[&str] = ISSUE_LOCK;
const PR_MERGE: &[&str] = &[
    "-A",
    "--author-email",
    "-b",
    "--body",
    "-F",
    "--body-file",
    "--match-head-commit",
    "-t",
    "--subject",
    "-R",
    "--repo",
];
const PR_READY: &[&str] = REPO_ONLY;
const PR_REOPEN: &[&str] = ISSUE_REOPEN;
const PR_REVERT: &[&str] = &[
    "-b",
    "--body",
    "-F",
    "--body-file",
    "-t",
    "--title",
    "-R",
    "--repo",
];
const PR_REVIEW: &[&str] = &["-b", "--body", "-F", "--body-file", "-R", "--repo"];
const PR_STATUS: &[&str] = ISSUE_STATUS;
const PR_UPDATE_BRANCH: &[&str] = REPO_ONLY;
const PR_VIEW: &[&str] = ISSUE_STATUS;
const RELEASE_CREATE: &[&str] = &[
    "--discussion-category",
    "-n",
    "--notes",
    "-F",
    "--notes-file",
    "--notes-start-tag",
    "--target",
    "-t",
    "--title",
    "-R",
    "--repo",
];
const RELEASE_DOWNLOAD: &[&str] = &[
    "-A",
    "--archive",
    "-D",
    "--dir",
    "-O",
    "--output",
    "-p",
    "--pattern",
    "-R",
    "--repo",
];
const RELEASE_EDIT: &[&str] = &[
    "--discussion-category",
    "-n",
    "--notes",
    "-F",
    "--notes-file",
    "--tag",
    "--target",
    "-t",
    "--title",
    "-R",
    "--repo",
];
const RELEASE_LIST: &[&str] = &[
    "-q",
    "--jq",
    "--json",
    "-L",
    "--limit",
    "-O",
    "--order",
    "-t",
    "--template",
    "-R",
    "--repo",
];
/// `release verify` and `release verify-asset`.
const RELEASE_VERIFY: &[&str] = &["--format", "-q", "--jq", "-t", "--template", "-R", "--repo"];
const RELEASE_VIEW: &[&str] = ISSUE_STATUS;
const REPO_CLONE: &[&str] = &["-u", "--upstream-remote-name"];
const REPO_CREATE: &[&str] = &[
    "-d",
    "--description",
    "-g",
    "--gitignore",
    "-h",
    "--homepage",
    "-l",
    "--license",
    "-r",
    "--remote",
    "-s",
    "--source",
    "-t",
    "--team",
    "-p",
    "--template",
];
const REPO_EDIT: &[&str] = &[
    "--add-topic",
    "--default-branch",
    "-d",
    "--description",
    "-h",
    "--homepage",
    "--remove-topic",
    "--squash-merge-commit-message",
    "--visibility",
];
const REPO_FORK: &[&str] = &["--fork-name", "--org", "--remote-name"];
const REPO_LIST: &[&str] = &[
    "-q",
    "--jq",
    "--json",
    "-l",
    "--language",
    "-L",
    "--limit",
    "-t",
    "--template",
    "--topic",
    "--visibility",
];
const REPO_READ_DIR: &[&str] = &[
    "-q",
    "--jq",
    "--json",
    "--ref",
    "-R",
    "--repo",
    "-t",
    "--template",
];
const REPO_READ_FILE: &[&str] = &[
    "-q",
    "--jq",
    "--json",
    "-o",
    "--output",
    "--ref",
    "-R",
    "--repo",
    "-t",
    "--template",
];
const REPO_DEPLOY_KEY_ADD: &[&str] = &["-t", "--title", "-R", "--repo"];
const REPO_DEPLOY_KEY_LIST: &[&str] = &["-q", "--jq", "--json", "-t", "--template", "-R", "--repo"];
const REPO_SYNC: &[&str] = &["-b", "--branch", "-s", "--source"];
const REPO_VIEW: &[&str] = &["-b", "--branch", "-q", "--jq", "--json", "-t", "--template"];
const RUN_DOWNLOAD: &[&str] = &[
    "-D",
    "--dir",
    "-n",
    "--name",
    "-p",
    "--pattern",
    "-R",
    "--repo",
];
const RUN_LIST: &[&str] = &[
    "-b",
    "--branch",
    "-c",
    "--commit",
    "--created",
    "-e",
    "--event",
    "-q",
    "--jq",
    "--json",
    "-L",
    "--limit",
    "-s",
    "--status",
    "-t",
    "--template",
    "-u",
    "--user",
    "-w",
    "--workflow",
    "-R",
    "--repo",
];
const RUN_RERUN: &[&str] = &["-j", "--job", "-R", "--repo"];
const RUN_VIEW: &[&str] = &[
    "-a",
    "--attempt",
    "-j",
    "--job",
    "-q",
    "--jq",
    "--json",
    "-t",
    "--template",
    "-R",
    "--repo",
];
const RUN_WATCH: &[&str] = &["-i", "--interval", "-R", "--repo"];
const SEARCH_CODE: &[&str] = &[
    "--extension",
    "--filename",
    "-q",
    "--jq",
    "--json",
    "--language",
    "-L",
    "--limit",
    "--match",
    "--owner",
    "-R",
    "--repo",
    "--size",
    "-t",
    "--template",
];
const SEARCH_COMMITS: &[&str] = &[
    "--author",
    "--author-date",
    "--author-email",
    "--author-name",
    "--committer",
    "--committer-date",
    "--committer-email",
    "--committer-name",
    "--hash",
    "-q",
    "--jq",
    "--json",
    "-L",
    "--limit",
    "--order",
    "--owner",
    "--parent",
    "-R",
    "--repo",
    "--sort",
    "-t",
    "--template",
    "--tree",
    "--visibility",
];
const SEARCH_ISSUES: &[&str] = &[
    "--app",
    "--assignee",
    "--author",
    "--closed",
    "--commenter",
    "--comments",
    "--created",
    "--interactions",
    "--involves",
    "-q",
    "--jq",
    "--json",
    "--label",
    "--language",
    "-L",
    "--limit",
    "--match",
    "--mentions",
    "--milestone",
    "--order",
    "--owner",
    "--project",
    "--reactions",
    "-R",
    "--repo",
    "--sort",
    "--state",
    "--team-mentions",
    "-t",
    "--template",
    "--updated",
    "--visibility",
];
const SEARCH_PRS: &[&str] = &[
    "--app",
    "--assignee",
    "--author",
    "-B",
    "--base",
    "--checks",
    "--closed",
    "--commenter",
    "--comments",
    "--created",
    "-H",
    "--head",
    "--interactions",
    "--involves",
    "-q",
    "--jq",
    "--json",
    "--label",
    "--language",
    "-L",
    "--limit",
    "--match",
    "--mentions",
    "--merged-at",
    "--milestone",
    "--order",
    "--owner",
    "--project",
    "--reactions",
    "-R",
    "--repo",
    "--review",
    "--review-requested",
    "--reviewed-by",
    "--sort",
    "--state",
    "--team-mentions",
    "-t",
    "--template",
    "--updated",
    "--visibility",
];
const SEARCH_REPOS: &[&str] = &[
    "--created",
    "--followers",
    "--forks",
    "--good-first-issues",
    "--help-wanted-issues",
    "--include-forks",
    "-q",
    "--jq",
    "--json",
    "--language",
    "--license",
    "-L",
    "--limit",
    "--match",
    "--number-topics",
    "--order",
    "--owner",
    "--size",
    "--sort",
    "--stars",
    "-t",
    "--template",
    "--topic",
    "--updated",
    "--visibility",
];
const SECRET_DELETE: &[&str] = &["-a", "--app", "-e", "--env", "-o", "--org", "-R", "--repo"];
const SECRET_LIST: &[&str] = &[
    "-a",
    "--app",
    "-e",
    "--env",
    "-q",
    "--jq",
    "--json",
    "-o",
    "--org",
    "-t",
    "--template",
    "-R",
    "--repo",
];
const SECRET_SET: &[&str] = &[
    "-a",
    "--app",
    "-b",
    "--body",
    "-e",
    "--env",
    "-f",
    "--env-file",
    "-o",
    "--org",
    "-r",
    "--repos",
    "-v",
    "--visibility",
    "-R",
    "--repo",
];
const STATUS: &[&str] = &["-e", "--exclude", "-o", "--org"];
const VARIABLE_DELETE: &[&str] = &["-e", "--env", "-o", "--org", "-R", "--repo"];
/// `variable list` and `variable get`.
const VARIABLE_LIST: &[&str] = &[
    "-e",
    "--env",
    "-q",
    "--jq",
    "--json",
    "-o",
    "--org",
    "-t",
    "--template",
    "-R",
    "--repo",
];
const VARIABLE_SET: &[&str] = &[
    "-b",
    "--body",
    "-e",
    "--env",
    "-f",
    "--env-file",
    "-o",
    "--org",
    "-r",
    "--repos",
    "-v",
    "--visibility",
    "-R",
    "--repo",
];
const WORKFLOW_LIST: &[&str] = &[
    "-q",
    "--jq",
    "--json",
    "-L",
    "--limit",
    "-t",
    "--template",
    "-R",
    "--repo",
];
const WORKFLOW_RUN: &[&str] = &[
    "-F",
    "--field",
    "-f",
    "--raw-field",
    "-r",
    "--ref",
    "-R",
    "--repo",
];
const WORKFLOW_VIEW: &[&str] = &["-r", "--ref", "-R", "--repo"];

// ------------------------------------------------------------------ helpers

/// A subcommand's parsed arguments.
struct G<'c, 'a> {
    cx: &'c Cx<'a>,
    a: Args<'a>,
    /// The words after `--`.
    after: &'a [Word],
    short: String,
    /// Takes `-R/--repo` (and so `GH_REPO`).
    repo_flag: bool,
}

impl<'a> G<'_, 'a> {
    /// The arguments: before `--` and after it.
    fn ops(&self) -> Vec<&'a Word> {
        self.a
            .operands
            .iter()
            .copied()
            .chain(self.after.iter())
            .collect()
    }

    fn arg(&self, i: usize) -> Option<&'a Word> {
        self.ops().get(i).copied()
    }

    fn has(&self, names: &[&str]) -> bool {
        self.a.has(names)
    }

    fn val(&self, names: &[&str]) -> Option<&Word> {
        self.a.value(names)
    }

    fn text(&self, names: &[&str]) -> Option<String> {
        self.val(names).map(|w| w.text.clone())
    }

    fn texts(&self, names: &[&str]) -> Vec<String> {
        self.a
            .values(names)
            .iter()
            .map(|w| w.text.clone())
            .collect()
    }

    /// The last of the switches `names` is on (`--draft`, `--draft=true`; not
    /// `--draft=0`).
    fn on(&self, names: &[&str]) -> bool {
        self.last(names)
            .is_some_and(|v| v.is_none_or(|v| boolean(&v.text) == Some(true)))
    }

    /// The last of the switches `names` is explicitly off (`--draft=false`, `=0`, `=F`).
    fn off(&self, names: &[&str]) -> bool {
        self.last(names)
            .is_some_and(|v| v.is_some_and(|v| boolean(&v.text) == Some(false)))
    }

    fn last(&self, names: &[&str]) -> Option<Option<&Word>> {
        self.a
            .flags
            .iter()
            .rev()
            .find(|(f, _)| names.contains(&f.as_str()))
            .map(|(_, v)| v.as_ref())
    }

    /// The host of `--hostname` or `GH_HOST`.
    fn gh_host(&self) -> Option<String> {
        self.text(&["--hostname"]).or_else(|| {
            self.cx
                .cmd
                .env
                .iter()
                .rev()
                .find(|a| a.name == "GH_HOST")
                .and_then(|a| a.value.as_ref())
                .filter(|w| !w.text.is_empty())
                .map(|w| w.text.clone())
        })
    }

    /// Whether the repository or an operand already says the host (`HOST/OWNER/REPO`, a
    /// URL): the phrase names it then. Another text with the same word does not count.
    fn names_host(&self, host: &str) -> bool {
        let says = |t: &str| {
            let t = t.split_once("://").map_or(t, |(_, rest)| rest);
            t.strip_prefix(host).is_some_and(|r| r.starts_with('/'))
        };
        self.repo().is_some_and(|r| says(&r)) || self.ops().iter().any(|w| says(&w.text))
    }

    /// The repository of `-R/--repo` or `GH_REPO`.
    fn repo(&self) -> Option<String> {
        if !self.repo_flag {
            return None;
        }
        self.text(&["-R", "--repo"]).or_else(|| {
            self.cx
                .cmd
                .env
                .iter()
                .rev()
                .find(|a| a.name == "GH_REPO")
                .and_then(|a| a.value.as_ref())
                .map(|w| w.text.clone())
        })
    }

    /// " in owner/repo": the repository a URL names, else the one of `-R`.
    fn at(&self, from_url: Option<String>) -> String {
        from_url
            .or_else(|| self.repo())
            .map(|r| format!(" in {r}"))
            .unwrap_or_default()
    }

    /// " of owner/repo" (for the browser).
    fn of(&self, from_url: Option<String>) -> String {
        from_url
            .or_else(|| self.repo())
            .map(|r| format!(" of {r}"))
            .unwrap_or_default()
    }

    /// Data fetched from GitHub and printed.
    fn shows(&self, phrase: String, notes: &[String]) -> Operation {
        printed(Category::Fetch, with(phrase, notes), &self.short)
    }

    /// A change on GitHub.
    fn changes(&self, phrase: String, notes: &[String]) -> Operation {
        op(Category::Send, &with(phrase, notes), &self.short)
    }

    /// Something downloaded from GitHub to this machine (clone, release assets).
    fn downloads(&self, phrase: String, notes: &[String]) -> Operation {
        op(Category::Fetch, &with(phrase, notes), &self.short)
    }

    /// `--web`: a page opened in the browser instead.
    fn web(&self, what: &str) -> Operation {
        op(
            Category::Other,
            &format!("open {what} in the browser"),
            &self.short,
        )
    }

    fn web_on(&self) -> bool {
        self.on(&["-w", "--web"])
    }
}

fn help(topic: &str) -> Operation {
    let phrase = if topic.is_empty() {
        "show gh help".to_string()
    } else {
        format!("show help for gh {topic}")
    };
    printed(Category::Print, phrase, "gh help")
}

fn with(phrase: String, notes: &[String]) -> String {
    let notes: Vec<&str> = notes.iter().map(String::as_str).collect();
    noted(phrase, &notes)
}

/// `--json FIELDS`, `--jq EXPR`, `--template T` (only where these mean that).
fn format_notes(g: &G) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(f) = g.val(&["--json"]) {
        notes.push(format!("fields {}", q(&f.text)));
    }
    if let Some(e) = g.val(&["-q", "--jq"]) {
        notes.push(format!("filtered with {}", q(&e.text)));
    } else if g.has(&["-t", "--template"]) {
        notes.push("formatted with a template".into());
    }
    notes
}

/// A number as given (`12`, `#12`) or a variable that holds one.
fn number(w: &Word) -> Option<String> {
    let t = w.text.strip_prefix('#').unwrap_or(&w.text);
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        return Some(t.to_string());
    }
    w.dynamic.then(|| w.text.clone())
}

/// `https://github.com/OWNER/REPO/<kind>/<n>…` (`actions/runs/<n>` for runs): the
/// repository and the number.
fn github_url(t: &str, kind: &str) -> Option<(String, String)> {
    let rest = t.split_once("://")?.1;
    let mut parts = rest.split(['/', '?', '#']);
    let _host = parts.next()?;
    let owner = parts.next().filter(|s| !s.is_empty())?;
    let repo = parts.next().filter(|s| !s.is_empty())?;
    let mut k = parts.next()?;
    if k == "actions" {
        k = parts.next()?;
    }
    let n = parts.next()?;
    (k == kind && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        .then(|| (format!("{owner}/{repo}"), n.to_string()))
}

/// A pull request as given: a number, a URL or a branch; none is the current branch's.
fn pr_ref(w: Option<&Word>) -> (String, Option<String>) {
    let Some(w) = w else {
        return ("the pull request of the current branch".into(), None);
    };
    if let Some((repo, n)) = github_url(&w.text, "pull") {
        return (format!("pull request {n}"), Some(repo));
    }
    if let Some(n) = number(w) {
        return (format!("pull request {n}"), None);
    }
    if w.text.contains("://") {
        return (format!("pull request {}", w.text), None);
    }
    (format!("the pull request of branch {}", w.text), None)
}

/// An issue (or a run): a number or a URL.
fn numbered(w: Option<&Word>, noun: &str, kind: &str, none: &str) -> (String, Option<String>) {
    let Some(w) = w else {
        return (none.to_string(), None);
    };
    if let Some((repo, n)) = github_url(&w.text, kind) {
        return (format!("{noun} {n}"), Some(repo));
    }
    let n = number(w).unwrap_or_else(|| w.text.clone());
    (format!("{noun} {n}"), None)
}

fn issue_ref(w: Option<&Word>) -> (String, Option<String>) {
    numbered(w, "issue", "issues", "an issue")
}

fn run_ref(w: Option<&Word>) -> (String, Option<String>) {
    numbered(w, "run", "runs", "a workflow run")
}

/// What the command reads from stdin: the `< file`, or the input.
fn stdin_target(cx: &Cx) -> Target {
    match &cx.io.stdin {
        Stdin::File(f) => cx.target(f),
        _ => Target::Stdin,
    }
}

/// Where stdin comes from, as a phrase.
fn stdin_name(cx: &Cx) -> String {
    match &cx.io.stdin {
        Stdin::File(f) => f.text.clone(),
        _ => "the input".into(),
    }
}

/// A file argument; `-` is stdin.
fn file_target(cx: &Cx, w: &Word) -> Target {
    if w.text == "-" {
        stdin_target(cx)
    } else {
        cx.target(w)
    }
}

/// The file an option names (`-F FILE`) as shown and as a target; `-`, or no value
/// (tree-sitter-bash drops a `-` right before `<<EOF`), is stdin. `None`: no such option.
fn file_option(g: &G, names: &[&str]) -> Option<(String, Target)> {
    if !g.has(names) {
        return None;
    }
    Some(match g.val(names).filter(|f| f.text != "-") {
        Some(f) => (g.cx.show(f), g.cx.target(f)),
        None => (stdin_name(g.cx), stdin_target(g.cx)),
    })
}

/// The text a command posts (`-b TEXT`, `-F FILE`; `-` is stdin): the end of the
/// phrase and what it reads.
fn body(g: &G, text: &[&str], file: &[&str]) -> (String, Vec<Target>) {
    if let Some(b) = g.val(text) {
        return (format!(": {}", message(&b.text)), Vec::new());
    }
    if !g.has(file) {
        return (String::new(), Vec::new());
    }
    // tree-sitter-bash drops a `-` right before `<<EOF`: a missing value is stdin too.
    if let Some(f) = g.val(file).filter(|f| f.text != "-") {
        return (
            format!(" with the text of {}", g.cx.show(f)),
            vec![g.cx.target(f)],
        );
    }
    let cx = g.cx;
    let phrase = match &cx.io.stdin {
        Stdin::Text(t) => format!(": {}", message(&t.text)),
        Stdin::File(f) => format!(" with the text of {}", f.text),
        Stdin::Pipe => " with the text from the input".into(),
        Stdin::Terminal => " with the text from stdin".into(),
    };
    (phrase, vec![stdin_target(cx)])
}

/// ": `title`" when given.
fn titled(g: &G, names: &[&str]) -> String {
    g.val(names)
        .map(|t| format!(": {}", q(&t.text)))
        .unwrap_or_default()
}

/// "1 pull request", "5 pull requests".
fn count(n: &str, one: &str, many: &str) -> String {
    if n == "1" {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// A word made from part of another (`a.zip` of `a.zip#Label`).
fn part(w: &Word, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: w.dynamic,
        glob: w.glob,
        braces: w.braces,
        quoted: w.quoted,
        span: w.span,
    }
}

/// Release assets as files: `file#label` names `file`.
fn assets(ws: &[&Word]) -> Vec<Word> {
    ws.iter()
        .map(|w| match w.text.split_once('#') {
            Some((f, _)) if !f.is_empty() => part(w, f),
            _ => (*w).clone(),
        })
        .collect()
}

fn shown(cx: &Cx, ws: &[Word]) -> String {
    list(ws.iter().map(|w| cx.show(w)).collect())
}

// ------------------------------------------------------------------ gh pr

fn pr_view(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    if g.web_on() {
        return Some(g.web(&format!("{what}{}", g.of(repo))));
    }
    let mut notes = Vec::new();
    if g.on(&["-c", "--comments"]) {
        notes.push("with comments".into());
    }
    notes.extend(format_notes(g));
    Some(g.shows(format!("show {what}{}", g.at(repo)), &notes))
}

/// " by alice with the label bug": the filters of `pr list` / `issue list`.
fn list_filters(g: &G) -> String {
    let mut f = String::new();
    if let Some(a) = g.text(&["-A", "--author"]) {
        f.push_str(&format!(" by {a}"));
    }
    if let Some(a) = g.text(&["--app"]) {
        f.push_str(&format!(" by the app {a}"));
    }
    if let Some(a) = g.text(&["-a", "--assignee"]) {
        f.push_str(&format!(" assigned to {a}"));
    }
    match g.texts(&["-l", "--label"]).as_slice() {
        [] => {}
        [one] => f.push_str(&format!(" with the label {one}")),
        many => f.push_str(&format!(" with the labels {}", list(many.to_vec()))),
    }
    if let Some(m) = g.text(&["-m", "--milestone"]) {
        f.push_str(&format!(" in milestone {m}"));
    }
    if let Some(m) = g.text(&["--mention"]) {
        f.push_str(&format!(" mentioning {m}"));
    }
    if let Some(t) = g.text(&["--type"]) {
        f.push_str(&format!(" of type {t}"));
    }
    if let Some(b) = g.text(&["-B", "--base"]) {
        f.push_str(&format!(" into {b}"));
    }
    if let Some(h) = g.text(&["-H", "--head"]) {
        f.push_str(&format!(" from {h}"));
    }
    if let Some(s) = g.text(&["-S", "--search"]) {
        f.push_str(&format!(" matching {}", q(&s)));
    }
    f
}

/// `pr list`, `issue list`: "list up to 5 closed issues in o/r by alice".
fn listing(g: &G, one: &str, many: &str) -> Operation {
    if g.web_on() {
        return g.web(&format!("the {many}{}", g.of(None)));
    }
    let state = g.text(&["-s", "--state"]);
    let limit = g.text(&["-L", "--limit"]);
    let mut adjective = match state.as_deref() {
        None => "open ".to_string(),
        Some("all") if limit.is_none() => "all ".into(),
        Some("all") => String::new(),
        Some(s) => format!("{s} "),
    };
    if g.on(&["-d", "--draft"]) {
        adjective.push_str("draft ");
    }
    let noun = match &limit {
        Some(n) => format!(
            "up to {}",
            count(
                n,
                &format!("{adjective}{one}"),
                &format!("{adjective}{many}")
            )
        ),
        None => format!("{adjective}{many}"),
    };
    let phrase = format!("list {noun}{}{}", g.at(None), list_filters(g));
    g.shows(phrase, &format_notes(g))
}

fn pr_list(g: &G) -> Option<Operation> {
    Some(listing(g, "pull request", "pull requests"))
}

fn pr_create(g: &G) -> Option<Operation> {
    if g.web_on() {
        return Some(g.web(&format!("a new pull request{}", g.of(None))));
    }
    let draft = if g.on(&["-d", "--draft"]) {
        "draft "
    } else {
        ""
    };
    let mut noun = format!("{draft}pull request{}", g.at(None));
    if let Some(h) = g.text(&["-H", "--head"]) {
        noun.push_str(&format!(" from {h}"));
    }
    if let Some(b) = g.text(&["-B", "--base"]) {
        noun.push_str(&format!(" into {b}"));
    }
    let mut notes = Vec::new();
    if g.on(&["-f", "--fill", "--fill-verbose"]) {
        notes.push("title and body from the commits".to_string());
    } else if g.on(&["--fill-first"]) {
        notes.push("title and body from the first commit".to_string());
    }
    let title = titled(g, &["-t", "--title"]);
    let (_, inputs) = body(g, &["-b", "--body"], &["-F", "--body-file"]);
    let (category, phrase) = if g.on(&["--dry-run"]) {
        (Category::Other, format!("preview a new {noun}"))
    } else {
        (Category::Send, format!("create a {noun}"))
    };
    Some(
        op(
            category,
            &format!("{}{title}", with(phrase, &notes)),
            &g.short,
        )
        .inputs(inputs),
    )
}

fn pr_merge(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    let at = g.at(repo);
    if g.on(&["--disable-auto"]) {
        return Some(g.changes(format!("disable auto-merge for {what}{at}"), &[]));
    }
    let phrase = if g.on(&["--auto"]) {
        format!("enable auto-merge for {what}{at}")
    } else {
        format!("merge {what}{at}")
    };
    let mut notes = Vec::new();
    if g.on(&["-s", "--squash"]) {
        notes.push("squash".to_string());
    } else if g.on(&["-r", "--rebase"]) {
        notes.push("rebase".into());
    } else if g.on(&["-m", "--merge"]) {
        notes.push("merge commit".into());
    }
    if g.on(&["-d", "--delete-branch"]) {
        notes.push("delete the branch".into());
    }
    if g.on(&["--admin"]) {
        notes.push("bypassing branch protection".into());
    }
    if let Some(sha) = g.text(&["--match-head-commit"]) {
        notes.push(format!("only if the head is {sha}"));
    }
    let subject = titled(g, &["-t", "--subject"]);
    let (_, inputs) = body(g, &["-b", "--body"], &["-F", "--body-file"]);
    Some(
        op(
            Category::Send,
            &format!("{}{subject}", with(phrase, &notes)),
            &g.short,
        )
        .inputs(inputs),
    )
}

fn pr_checks(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    if g.web_on() {
        return Some(g.web(&format!("the checks of {what}{}", g.of(repo))));
    }
    let at = g.at(repo);
    let mut notes = Vec::new();
    if g.on(&["--required"]) {
        notes.push("required ones only".to_string());
    }
    if g.on(&["--watch"]) {
        if g.on(&["--fail-fast"]) {
            notes.push("stop at the first failure".into());
        }
        if let Some(i) = g.text(&["-i", "--interval"]) {
            notes.push(format!("checking every {i} seconds"));
        }
        return Some(g.shows(
            format!("wait for the checks of {what}{at} to finish"),
            &notes,
        ));
    }
    notes.extend(format_notes(g));
    Some(g.shows(format!("show the checks of {what}{at}"), &notes))
}

fn pr_diff(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    if g.web_on() {
        return Some(g.web(&format!("the changes of {what}{}", g.of(repo))));
    }
    let at = g.at(repo);
    let phrase = if g.on(&["--name-only"]) {
        format!("list the files changed by {what}{at}")
    } else {
        format!("show the changes of {what}{at}")
    };
    let mut notes = Vec::new();
    if g.on(&["--patch"]) {
        notes.push("as patches".to_string());
    }
    let excluded = g.texts(&["-e", "--exclude"]);
    if !excluded.is_empty() {
        notes.push(format!(
            "excluding {}",
            list(excluded.iter().map(|e| q(e)).collect())
        ));
    }
    Some(g.shows(phrase, &notes))
}

fn pr_checkout(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    let mut phrase = format!("check out {what}{}", g.at(repo));
    if let Some(b) = g.text(&["-b", "--branch"]) {
        phrase.push_str(&format!(" as branch {b}"));
    }
    let mut notes = Vec::new();
    if g.on(&["--detach"]) {
        notes.push("detached".to_string());
    }
    if g.on(&["-f", "--force"]) {
        notes.push("resetting the local branch".into());
    }
    if g.on(&["--recurse-submodules"]) {
        notes.push("with submodules".into());
    }
    Some(g.downloads(phrase, &notes))
}

/// `pr comment`, `issue comment`.
fn comment(g: &G, what: &str, repo: Option<String>) -> Operation {
    if g.web_on() {
        return g.web(&format!("{what}{} to comment", g.of(repo)));
    }
    let at = g.at(repo);
    if g.on(&["--delete-last"]) {
        return g.changes(format!("delete your last comment on {what}{at}"), &[]);
    }
    let (text, inputs) = body(g, &["-b", "--body"], &["-F", "--body-file"]);
    let verb = if g.on(&["--edit-last"]) {
        "edit your last comment on"
    } else {
        "comment on"
    };
    let mut phrase = format!("{verb} {what}{at}{text}");
    if text.is_empty() && g.on(&["-e", "--editor"]) {
        phrase.push_str(" (in an editor)");
    }
    op(Category::Send, &phrase, &g.short).inputs(inputs)
}

fn pr_comment(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    Some(comment(g, &what, repo))
}

fn pr_review(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    let at = g.at(repo);
    let (text, inputs) = body(g, &["-b", "--body"], &["-F", "--body-file"]);
    let phrase = if g.on(&["-a", "--approve"]) {
        format!("approve {what}{at}")
    } else if g.on(&["-r", "--request-changes"]) {
        format!("request changes on {what}{at}")
    } else if g.on(&["-c", "--comment"]) {
        format!("review {what}{at} with a comment")
    } else {
        format!("review {what}{at}")
    };
    Some(op(Category::Send, &format!("{phrase}{text}"), &g.short).inputs(inputs))
}

/// What `pr edit` / `issue edit` change.
fn edit_notes(g: &G) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(t) = g.text(&["-t", "--title"]) {
        notes.push(format!("title {}", q(&t)));
    }
    if g.has(&["-b", "--body", "-F", "--body-file"]) {
        notes.push("body".into());
    }
    if let Some(b) = g.text(&["-B", "--base"]) {
        notes.push(format!("base {b}"));
    }
    if let Some(m) = g.text(&["-m", "--milestone"]) {
        notes.push(format!("milestone {m}"));
    }
    if g.on(&["--remove-milestone"]) {
        notes.push("remove the milestone".into());
    }
    for (flag, what) in [
        ("--add-label", "add label"),
        ("--remove-label", "remove label"),
        ("--add-reviewer", "add reviewer"),
        ("--remove-reviewer", "remove reviewer"),
        ("--add-assignee", "add assignee"),
        ("--remove-assignee", "remove assignee"),
        ("--add-project", "add to project"),
        ("--remove-project", "remove from project"),
    ] {
        let values = g.texts(&[flag]);
        if !values.is_empty() {
            notes.push(format!("{what} {}", list(values)));
        }
    }
    notes
}

fn edit_inputs(g: &G) -> Vec<Target> {
    body(g, &["-b", "--body"], &["-F", "--body-file"]).1
}

fn pr_edit(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    Some(
        g.changes(format!("edit {what}{}", g.at(repo)), &edit_notes(g))
            .inputs(edit_inputs(g)),
    )
}

fn comment_note(g: &G) -> Option<String> {
    g.text(&["-c", "--comment"])
        .map(|c| format!("comment {}", q(&c)))
}

fn pr_close(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    let mut notes = Vec::new();
    if g.on(&["-d", "--delete-branch"]) {
        notes.push("delete the branch".to_string());
    }
    notes.extend(comment_note(g));
    Some(g.changes(format!("close {what}{}", g.at(repo)), &notes))
}

fn pr_reopen(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    let notes: Vec<String> = comment_note(g).into_iter().collect();
    Some(g.changes(format!("reopen {what}{}", g.at(repo)), &notes))
}

fn pr_ready(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    let state = if g.on(&["--undo"]) {
        "a draft"
    } else {
        "ready for review"
    };
    Some(g.changes(format!("mark {what}{} as {state}", g.at(repo)), &[]))
}

fn pr_status(g: &G) -> Option<Operation> {
    Some(g.shows(
        format!("show the status of your pull requests{}", g.at(None)),
        &format_notes(g),
    ))
}

fn pr_update_branch(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    let notes: Vec<String> = if g.on(&["--rebase"]) {
        vec!["rebase".into()]
    } else {
        Vec::new()
    };
    Some(g.changes(
        format!("update the branch of {what}{} from its base", g.at(repo)),
        &notes,
    ))
}

fn pr_revert(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    let draft = if g.on(&["-d", "--draft"]) {
        "draft "
    } else {
        ""
    };
    let title = titled(g, &["-t", "--title"]);
    Some(
        g.changes(
            format!(
                "create a {draft}pull request reverting {what}{}{title}",
                g.at(repo)
            ),
            &[],
        )
        .inputs(edit_inputs(g)),
    )
}

/// `pr lock` / `pr unlock` (the subcommand is in the short form).
fn pr_lock(g: &G) -> Option<Operation> {
    let (what, repo) = pr_ref(g.arg(0));
    Some(lock(g, &what, repo))
}

fn lock(g: &G, what: &str, repo: Option<String>) -> Operation {
    let verb = if g.short.ends_with("unlock") {
        "unlock"
    } else {
        "lock"
    };
    let notes: Vec<String> = g
        .text(&["-r", "--reason"])
        .map(|r| format!("as {r}"))
        .into_iter()
        .collect();
    g.changes(
        format!("{verb} the conversation of {what}{}", g.at(repo)),
        &notes,
    )
}

// ------------------------------------------------------------------ gh run

fn run_list(g: &G) -> Option<Operation> {
    let limit = g.text(&["-L", "--limit"]);
    let workflow = g.text(&["-w", "--workflow"]);
    let noun = match (limit.as_deref(), workflow) {
        (Some("1"), Some(w)) => format!("the last run of workflow {w}"),
        (Some("1"), None) => "the last workflow run".into(),
        (Some(n), Some(w)) => format!("the last {n} runs of workflow {w}"),
        (Some(n), None) => format!("the last {n} workflow runs"),
        (None, Some(w)) => format!("runs of workflow {w}"),
        (None, None) => "workflow runs".into(),
    };
    let mut phrase = format!("list {noun}");
    for (names, prep) in [
        (&["-b", "--branch"][..], "on branch"),
        (&["-c", "--commit"], "for commit"),
        (&["-e", "--event"], "triggered by"),
        (&["-s", "--status"], "with status"),
        (&["-u", "--user"], "by"),
        (&["--created"], "created"),
    ] {
        if let Some(v) = g.text(names) {
            phrase.push_str(&format!(" {prep} {v}"));
        }
    }
    phrase.push_str(&g.at(None));
    let mut notes = Vec::new();
    if g.on(&["-a", "--all"]) {
        notes.push("including disabled workflows".to_string());
    }
    notes.extend(format_notes(g));
    Some(g.shows(phrase, &notes))
}

fn run_view(g: &G) -> Option<Operation> {
    let id = g.arg(0);
    let (run, repo) = run_ref(id);
    let subject = match (g.text(&["-j", "--job"]), id) {
        (Some(j), Some(_)) => format!("job {j} of {run}"),
        (Some(j), None) => format!("job {j}"),
        (None, _) => run,
    };
    if g.web_on() {
        return Some(g.web(&format!("{subject}{}", g.of(repo))));
    }
    let at = g.at(repo);
    let phrase = if g.on(&["--log-failed"]) {
        format!("show the failed log of {subject}{at}")
    } else if g.on(&["--log"]) {
        format!("show the log of {subject}{at}")
    } else {
        format!("show {subject}{at}")
    };
    let mut notes = Vec::new();
    if let Some(a) = g.text(&["-a", "--attempt"]) {
        notes.push(format!("attempt {a}"));
    }
    if g.on(&["-v", "--verbose"]) {
        notes.push("with steps".into());
    }
    if g.on(&["--exit-status"]) {
        notes.push("exit non-zero if it failed".into());
    }
    notes.extend(format_notes(g));
    Some(g.shows(phrase, &notes))
}

fn run_watch(g: &G) -> Option<Operation> {
    let (run, repo) = run_ref(g.arg(0));
    let mut notes = Vec::new();
    if g.on(&["--exit-status"]) {
        notes.push("fail if the run fails".to_string());
    }
    if let Some(i) = g.text(&["-i", "--interval"]) {
        notes.push(format!("checking every {i} seconds"));
    }
    if g.on(&["--compact"]) {
        notes.push("compact".into());
    }
    Some(g.shows(format!("wait for {run}{} to finish", g.at(repo)), &notes))
}

fn run_rerun(g: &G) -> Option<Operation> {
    let id = g.arg(0);
    let (run, repo) = run_ref(id);
    let at = g.at(repo);
    let phrase = match (g.text(&["-j", "--job"]), id) {
        (Some(j), Some(_)) => format!("rerun job {j} of {run}{at}"),
        (Some(j), None) => format!("rerun job {j}{at}"),
        (None, _) if g.on(&["--failed"]) => format!("rerun the failed jobs of {run}{at}"),
        (None, _) => format!("rerun all jobs of {run}{at}"),
    };
    let notes: Vec<String> = if g.on(&["-d", "--debug"]) {
        vec!["with debug logging".into()]
    } else {
        Vec::new()
    };
    Some(g.changes(phrase, &notes))
}

fn run_cancel(g: &G) -> Option<Operation> {
    let (run, repo) = run_ref(g.arg(0));
    let notes: Vec<String> = if g.on(&["--force"]) {
        vec!["forcibly".into()]
    } else {
        Vec::new()
    };
    Some(g.changes(format!("cancel {run}{}", g.at(repo)), &notes))
}

fn run_delete(g: &G) -> Option<Operation> {
    let (run, repo) = run_ref(g.arg(0));
    Some(g.changes(format!("delete {run}{}", g.at(repo)), &[]))
}

fn run_download(g: &G) -> Option<Operation> {
    let id = g.arg(0);
    let (run, repo) = run_ref(id);
    let at = g.at(repo);
    let names = g.texts(&["-n", "--name"]);
    let patterns: Vec<String> = g.texts(&["-p", "--pattern"]).iter().map(|p| q(p)).collect();
    let mut what = match names.len() {
        0 if patterns.is_empty() => "the artifacts".to_string(),
        0 => format!("the artifacts matching {}", list(patterns.clone())),
        1 => format!("the artifact {}", names[0]),
        _ => format!("the artifacts {}", list(names.clone())),
    };
    if !names.is_empty() && !patterns.is_empty() {
        what.push_str(&format!(" and the ones matching {}", list(patterns)));
    }
    let mut phrase = if id.is_some() {
        format!("download {what} of {run}{at}")
    } else if what == "the artifacts" {
        format!("download workflow artifacts{at}")
    } else {
        format!("download {what}{at}")
    };
    let mut outputs = Vec::new();
    if let Some(d) = g.val(&["-D", "--dir"]) {
        phrase.push_str(&format!(" into {}", g.cx.show(d)));
        outputs.push(g.cx.target(d));
    }
    Some(g.downloads(phrase, &[]).outputs(outputs))
}

// ------------------------------------------------------------------ gh issue

fn issue_view(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    if g.web_on() {
        return Some(g.web(&format!("{what}{}", g.of(repo))));
    }
    let mut notes = Vec::new();
    if g.on(&["-c", "--comments"]) {
        notes.push("with comments".into());
    }
    notes.extend(format_notes(g));
    Some(g.shows(format!("show {what}{}", g.at(repo)), &notes))
}

fn issue_list(g: &G) -> Option<Operation> {
    Some(listing(g, "issue", "issues"))
}

fn issue_create(g: &G) -> Option<Operation> {
    if g.web_on() {
        return Some(g.web(&format!("a new issue{}", g.of(None))));
    }
    let mut notes = Vec::new();
    let labels = g.texts(&["-l", "--label"]);
    if !labels.is_empty() {
        notes.push(format!("labels {}", list(labels)));
    }
    let assignees = g.texts(&["-a", "--assignee"]);
    if !assignees.is_empty() {
        notes.push(format!("assigned to {}", list(assignees)));
    }
    let title = titled(g, &["-t", "--title"]);
    Some(
        op(
            Category::Send,
            &format!(
                "{}{title}",
                with(format!("create an issue{}", g.at(None)), &notes)
            ),
            &g.short,
        )
        .inputs(edit_inputs(g)),
    )
}

fn issue_comment(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    Some(comment(g, &what, repo))
}

fn issue_close(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    let mut notes = Vec::new();
    if let Some(d) = g.text(&["--duplicate-of"]) {
        notes.push(format!("as a duplicate of {d}"));
    } else if let Some(r) = g.text(&["-r", "--reason"]) {
        notes.push(format!("as {r}"));
    }
    notes.extend(comment_note(g));
    Some(g.changes(format!("close {what}{}", g.at(repo)), &notes))
}

fn issue_reopen(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    let notes: Vec<String> = comment_note(g).into_iter().collect();
    Some(g.changes(format!("reopen {what}{}", g.at(repo)), &notes))
}

fn issue_edit(g: &G) -> Option<Operation> {
    let ops = g.ops();
    let (what, repo) = match ops.as_slice() {
        [] | [_] => issue_ref(ops.first().copied()),
        many => (
            format!(
                "issues {}",
                list(
                    many.iter()
                        .map(|w| number(w).unwrap_or_else(|| w.text.clone()))
                        .collect()
                )
            ),
            None,
        ),
    };
    Some(
        g.changes(format!("edit {what}{}", g.at(repo)), &edit_notes(g))
            .inputs(edit_inputs(g)),
    )
}

fn issue_delete(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    Some(g.changes(format!("delete {what}{}", g.at(repo)), &[]))
}

fn issue_transfer(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    let to = g
        .arg(1)
        .map(|d| format!(" to {}", d.text))
        .unwrap_or_default();
    Some(g.changes(format!("move {what}{}{to}", g.at(repo)), &[]))
}

fn issue_develop(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    let at = g.at(repo);
    if g.on(&["-l", "--list"]) {
        return Some(g.shows(format!("list the branches of {what}{at}"), &[]));
    }
    let mut phrase = format!("create a branch for {what}{at}");
    if let Some(n) = g.text(&["-n", "--name"]) {
        phrase.push_str(&format!(" named {n}"));
    }
    let mut notes = Vec::new();
    if let Some(b) = g.text(&["-b", "--base"]) {
        notes.push(format!("from {b}"));
    }
    if g.on(&["-c", "--checkout"]) {
        notes.push("and check it out".into());
    }
    Some(g.changes(phrase, &notes))
}

fn issue_status(g: &G) -> Option<Operation> {
    Some(g.shows(
        format!("show the status of your issues{}", g.at(None)),
        &format_notes(g),
    ))
}

fn issue_pin(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    let verb = if g.short.ends_with("unpin") {
        "unpin"
    } else {
        "pin"
    };
    Some(g.changes(format!("{verb} {what}{}", g.at(repo)), &[]))
}

fn issue_lock(g: &G) -> Option<Operation> {
    let (what, repo) = issue_ref(g.arg(0));
    Some(lock(g, &what, repo))
}

// ------------------------------------------------------------------ gh release

fn release_ref(w: Option<&Word>, none: &str) -> String {
    w.map_or(none.to_string(), |t| format!("release {}", t.text))
}

fn release_view(g: &G) -> Option<Operation> {
    let what = release_ref(g.arg(0), "the latest release");
    if g.web_on() {
        return Some(g.web(&format!("{what}{}", g.of(None))));
    }
    Some(g.shows(format!("show {what}{}", g.at(None)), &format_notes(g)))
}

fn release_list(g: &G) -> Option<Operation> {
    let oldest_first = g.text(&["-O", "--order"]).as_deref() == Some("asc");
    let noun = match g.text(&["-L", "--limit"]) {
        Some(n) if oldest_first => format!("up to {}", count(&n, "release", "releases")),
        Some(n) if n == "1" => "the last release".to_string(),
        Some(n) => format!("the last {n} releases"),
        None => "releases".into(),
    };
    let mut notes = Vec::new();
    if oldest_first {
        notes.push("oldest first".to_string());
    }
    if g.on(&["--exclude-drafts"]) {
        notes.push("without drafts".into());
    }
    if g.on(&["--exclude-pre-releases"]) {
        notes.push("without pre-releases".into());
    }
    notes.extend(format_notes(g));
    Some(g.shows(format!("list {noun}{}", g.at(None)), &notes))
}

/// The notes of `release create` / `release edit` and the file they read.
fn release_notes(g: &G, notes: &mut Vec<String>) -> Vec<Target> {
    let mut inputs = Vec::new();
    if g.on(&["--generate-notes"]) {
        notes.push("generated notes".into());
    }
    if let Some((name, target)) = file_option(g, &["-F", "--notes-file"]) {
        notes.push(format!("notes from {name}"));
        inputs.push(target);
    } else if g.has(&["-n", "--notes"]) {
        notes.push("with notes".into());
    }
    if g.on(&["--notes-from-tag"]) {
        notes.push("notes from the tag".into());
    }
    if g.on(&["--verify-tag"]) {
        notes.push("only if the tag exists".into());
    }
    if let Some(t) = g.text(&["--target"]) {
        notes.push(format!("at {t}"));
    }
    if g.off(&["--latest"]) {
        notes.push("not marked as latest".into());
    } else if g.on(&["--latest"]) {
        notes.push("marked as latest".into());
    }
    inputs
}

/// ": `title`" unless the title is the tag.
fn release_title(g: &G, tag: Option<&Word>) -> String {
    match g.val(&["-t", "--title"]) {
        Some(t) if tag.is_none_or(|tag| tag.text != t.text) => format!(": {}", q(&t.text)),
        _ => String::new(),
    }
}

fn release_create(g: &G) -> Option<Operation> {
    let ops = g.ops();
    let tag = ops.first().copied();
    let files = assets(ops.get(1..).unwrap_or_default());
    let draft = g.on(&["-d", "--draft"]);
    let mut phrase = match (tag, draft) {
        (Some(t), true) => format!("create draft release {}", t.text),
        (Some(t), false) => format!("publish release {}", t.text),
        (None, true) => "create a draft release".into(),
        (None, false) => "publish a release".into(),
    };
    phrase.push_str(&g.at(None));
    if !files.is_empty() {
        phrase.push_str(&format!(" with {}", shown(g.cx, &files)));
    }
    let mut notes = Vec::new();
    if g.on(&["-p", "--prerelease"]) {
        notes.push("pre-release".to_string());
    }
    let mut inputs: Vec<Target> = files.iter().map(|f| g.cx.target(f)).collect();
    inputs.extend(release_notes(g, &mut notes));
    let title = release_title(g, tag);
    Some(
        op(
            Category::Send,
            &format!("{}{title}", with(phrase, &notes)),
            &g.short,
        )
        .inputs(inputs),
    )
}

fn release_download(g: &G) -> Option<Operation> {
    let release = release_ref(g.arg(0), "the latest release");
    let patterns: Vec<String> = g.texts(&["-p", "--pattern"]).iter().map(|p| q(p)).collect();
    let what = if let Some(a) = g.text(&["-A", "--archive"]) {
        format!("the source code ({a})")
    } else if !patterns.is_empty() {
        format!("the assets matching {}", list(patterns))
    } else {
        "the assets".into()
    };
    let at = g.at(None);
    let mut outputs = Vec::new();
    let mut phrase = format!("download {what} of {release}{at}");
    match g.val(&["-O", "--output"]) {
        Some(o) if o.text == "-" => {
            phrase = format!("print {what} of {release}{at}");
            outputs.push(Target::Stdout);
        }
        Some(o) => {
            phrase.push_str(&format!(" to {}", g.cx.show(o)));
            outputs.push(g.cx.target(o));
        }
        None => {}
    }
    if let Some(d) = g.val(&["-D", "--dir"]) {
        phrase.push_str(&format!(" into {}", g.cx.show(d)));
        outputs.push(g.cx.target(d));
    }
    let mut notes = Vec::new();
    if g.on(&["--clobber"]) {
        notes.push("overwriting existing files".to_string());
    } else if g.on(&["--skip-existing"]) {
        notes.push("skipping existing files".into());
    }
    Some(g.downloads(phrase, &notes).outputs(outputs))
}

fn release_upload(g: &G) -> Option<Operation> {
    let ops = g.ops();
    let release = release_ref(ops.first().copied(), "a release");
    let files = assets(ops.get(1..).unwrap_or_default());
    let what = if files.is_empty() {
        "files".to_string()
    } else {
        shown(g.cx, &files)
    };
    let notes: Vec<String> = if g.on(&["--clobber"]) {
        vec!["replacing assets of the same name".into()]
    } else {
        Vec::new()
    };
    let inputs = files.iter().map(|f| g.cx.target(f)).collect();
    Some(
        g.changes(format!("upload {what} to {release}{}", g.at(None)), &notes)
            .inputs(inputs),
    )
}

fn release_delete(g: &G) -> Option<Operation> {
    let release = release_ref(g.arg(0), "a release");
    let tag = if g.on(&["--cleanup-tag"]) {
        " and its tag"
    } else {
        ""
    };
    Some(g.changes(format!("delete {release}{tag}{}", g.at(None)), &[]))
}

fn release_delete_asset(g: &G) -> Option<Operation> {
    let release = release_ref(g.arg(0), "a release");
    let asset = g
        .arg(1)
        .map_or("an asset".to_string(), |a| format!("the asset {}", a.text));
    Some(g.changes(format!("delete {asset} of {release}{}", g.at(None)), &[]))
}

fn release_edit(g: &G) -> Option<Operation> {
    let tag = g.arg(0);
    let release = release_ref(tag, "a release");
    let at = g.at(None);
    let phrase = if g.off(&["--draft"]) {
        format!("publish {release}{at}")
    } else if g.on(&["--draft"]) {
        format!("turn {release}{at} into a draft")
    } else {
        format!("edit {release}{at}")
    };
    let mut notes = Vec::new();
    if let Some(t) = g.text(&["--tag"]) {
        notes.push(format!("tag {t}"));
    }
    if g.off(&["--prerelease"]) {
        notes.push("not a pre-release".to_string());
    } else if g.on(&["--prerelease"]) {
        notes.push("pre-release".into());
    }
    let inputs = release_notes(g, &mut notes);
    let title = release_title(g, tag);
    Some(
        op(
            Category::Send,
            &format!("{}{title}", with(phrase, &notes)),
            &g.short,
        )
        .inputs(inputs),
    )
}

fn release_verify(g: &G) -> Option<Operation> {
    let release = release_ref(g.arg(0), "the latest release");
    Some(g.shows(
        format!("verify the attestation of {release}{}", g.at(None)),
        &[],
    ))
}

fn release_verify_asset(g: &G) -> Option<Operation> {
    let ops = g.ops();
    let (tag, file) = match ops.as_slice() {
        [t, f, ..] => (Some(*t), Some(*f)),
        [f] => (None, Some(*f)),
        [] => (None, None),
    };
    let release = release_ref(tag, "the latest release");
    let what = file.map_or("an asset".to_string(), |f| g.cx.show(f));
    Some(
        g.shows(
            format!("verify {what} against {release}{}", g.at(None)),
            &[],
        )
        .inputs(file.map(|f| vec![g.cx.target(f)]).unwrap_or_default()),
    )
}

// ------------------------------------------------------------------ gh repo

/// "owner/repo" or "the current repository".
fn repo_of(w: Option<&Word>) -> String {
    w.map_or("the current repository".to_string(), |w| w.text.clone())
}

/// "the repository owner/repo" or "the current repository".
fn repo_named(w: Option<&Word>) -> String {
    w.map_or("the current repository".to_string(), |w| {
        format!("the repository {}", w.text)
    })
}

fn repo_view(g: &G) -> Option<Operation> {
    let what = repo_named(g.arg(0));
    if g.web_on() {
        return Some(g.web(&what));
    }
    let mut notes = Vec::new();
    if let Some(b) = g.text(&["-b", "--branch"]) {
        notes.push(format!("branch {b}"));
    }
    notes.extend(format_notes(g));
    Some(g.shows(format!("show {what}"), &notes))
}

fn repo_clone(g: &G) -> Option<Operation> {
    // Words after `--` go to `git clone`.
    let Some(repo) = g.a.operands.first().copied() else {
        return Some(g.downloads("clone a repository".into(), &[]));
    };
    let derived = clone_dir(repo).map(|d| part(repo, &d));
    let dir = g.a.operands.get(1).copied().or(derived.as_ref());
    let mut phrase = format!("clone {}", repo.text);
    if let Some(d) = dir {
        phrase.push_str(&format!(" into {}", g.cx.show(d)));
    }
    let inputs = if is_url(&repo.text) {
        vec![Target::Url {
            url: repo.text.clone(),
        }]
    } else {
        Vec::new()
    };
    Some(
        g.downloads(phrase, &[])
            .inputs(inputs)
            .outputs(dir.map(|d| vec![g.cx.target(d)]).unwrap_or_default()),
    )
}

fn repo_create(g: &G) -> Option<Operation> {
    let mut phrase = match g.arg(0) {
        Some(n) => format!("create the repository {}", n.text),
        None => "create a repository".into(),
    };
    let mut inputs = Vec::new();
    if let Some(s) = g.val(&["-s", "--source"]) {
        phrase.push_str(&format!(" from {}", g.cx.show(s)));
        inputs.push(g.cx.target(s));
    }
    let mut notes = Vec::new();
    for (flag, note) in [
        ("--public", "public"),
        ("--private", "private"),
        ("--internal", "internal"),
    ] {
        if g.on(&[flag]) {
            notes.push(note.to_string());
        }
    }
    if let Some(t) = g.text(&["-p", "--template"]) {
        notes.push(format!("from the template {t}"));
    }
    if g.on(&["--add-readme"]) {
        notes.push("with a README".into());
    }
    if g.on(&["--push"]) {
        notes.push("and push it".into());
    }
    if g.on(&["-c", "--clone"]) {
        notes.push("and clone it".into());
    }
    Some(g.changes(phrase, &notes).inputs(inputs))
}

fn repo_list(g: &G) -> Option<Operation> {
    let whose = match g.arg(0) {
        Some(o) => format!("repositories of {}", o.text),
        None => "your repositories".into(),
    };
    let phrase = match g.text(&["-L", "--limit"]) {
        Some(n) => format!("list up to {n} {whose}"),
        None => format!("list {whose}"),
    };
    let mut notes = Vec::new();
    for (flag, note) in [
        ("--fork", "forks only"),
        ("--source", "no forks"),
        ("--archived", "archived only"),
        ("--no-archived", "not archived"),
    ] {
        if g.on(&[flag]) {
            notes.push(note.to_string());
        }
    }
    if let Some(v) = g.text(&["--visibility"]) {
        notes.push(format!("{v} only"));
    }
    if let Some(l) = g.text(&["-l", "--language"]) {
        notes.push(format!("language {l}"));
    }
    let topics = g.texts(&["--topic"]);
    if !topics.is_empty() {
        notes.push(format!("topic {}", list(topics)));
    }
    notes.extend(format_notes(g));
    Some(g.shows(phrase, &notes))
}

fn repo_edit(g: &G) -> Option<Operation> {
    let mut notes = Vec::new();
    if g.has(&["-d", "--description"]) {
        notes.push("description".to_string());
    }
    if g.has(&["-h", "--homepage"]) {
        notes.push("homepage".into());
    }
    if let Some(v) = g.text(&["--visibility"]) {
        notes.push(format!("make it {v}"));
    }
    if let Some(b) = g.text(&["--default-branch"]) {
        notes.push(format!("default branch {b}"));
    }
    for (flag, what) in [
        ("--add-topic", "add topic"),
        ("--remove-topic", "remove topic"),
    ] {
        let values = g.texts(&[flag]);
        if !values.is_empty() {
            notes.push(format!("{what} {}", list(values)));
        }
    }
    for (flag, value) in &g.a.flags {
        if let Some(feature) = flag.strip_prefix("--enable-") {
            let verb = match value.as_ref().map(|v| boolean(&v.text)) {
                None | Some(Some(true)) => "enable",
                Some(Some(false)) => "disable",
                Some(None) => continue,
            };
            notes.push(format!("{verb} {}", feature.replace('-', " ")));
        }
    }
    Some(g.changes(
        format!("change the settings of {}", repo_of(g.arg(0))),
        &notes,
    ))
}

fn repo_fork(g: &G) -> Option<Operation> {
    let mut notes = Vec::new();
    if let Some(o) = g.text(&["--org"]) {
        notes.push(format!("into {o}"));
    }
    if let Some(n) = g.text(&["--fork-name"]) {
        notes.push(format!("as {n}"));
    }
    if g.on(&["--default-branch-only"]) {
        notes.push("only the default branch".into());
    }
    if g.on(&["--clone"]) {
        notes.push("and clone it".into());
    } else if g.on(&["--remote"]) {
        notes.push("and add it as a remote".into());
    }
    Some(g.changes(
        format!("fork {}", repo_of(g.a.operands.first().copied())),
        &notes,
    ))
}

fn repo_set_default(g: &G) -> Option<Operation> {
    if g.on(&["-v", "--view"]) {
        return Some(printed(
            Category::Print,
            "show the default repository".into(),
            &g.short,
        ));
    }
    let phrase = if g.on(&["-u", "--unset"]) {
        "unset the default repository".to_string()
    } else {
        match g.arg(0) {
            Some(r) => format!("set {} as the default repository", r.text),
            None => "choose the default repository".into(),
        }
    };
    Some(op(Category::Edit, &phrase, &g.short))
}

/// `repo archive`, `repo unarchive`, `repo delete` (the subcommand is in the short form).
fn repo_archive(g: &G) -> Option<Operation> {
    let verb = g.short.rsplit(' ').next().unwrap_or("archive").to_string();
    Some(g.changes(format!("{verb} {}", repo_named(g.arg(0))), &[]))
}

fn repo_rename(g: &G) -> Option<Operation> {
    let what = match g.repo() {
        Some(r) => format!("the repository {r}"),
        None => "the current repository".into(),
    };
    let to = g
        .arg(0)
        .map(|n| format!(" to {}", n.text))
        .unwrap_or_default();
    Some(g.changes(format!("rename {what}{to}"), &[]))
}

/// `repo sync owner/fork` updates a repository on GitHub; without one, the local
/// repository is updated from its remote.
fn repo_sync(g: &G) -> Option<Operation> {
    let remote = g.arg(0);
    let what = match remote {
        Some(d) => format!("the repository {}", d.text),
        None => "the local repository".into(),
    };
    let from = g
        .text(&["-s", "--source"])
        .unwrap_or_else(|| "its source".into());
    let mut notes = Vec::new();
    if let Some(b) = g.text(&["-b", "--branch"]) {
        notes.push(format!("branch {b}"));
    }
    if g.on(&["--force"]) {
        notes.push("discarding diverging changes".into());
    }
    let phrase = format!("update {what} from {from}");
    Some(if remote.is_some() {
        g.changes(phrase, &notes)
    } else {
        g.downloads(phrase, &notes)
    })
}

fn repo_read_file(g: &G) -> Option<Operation> {
    let path = g.arg(0).map_or("a file".to_string(), |p| p.text.clone());
    let mut what = format!(
        "{path} of {}",
        g.repo().unwrap_or_else(|| "the current repository".into())
    );
    if let Some(r) = g.text(&["--ref"]) {
        what.push_str(&format!(" at {r}"));
    }
    match g.val(&["-o", "--output"]).filter(|o| o.text != "-") {
        Some(o) => Some(
            g.downloads(format!("save {what} to {}", g.cx.show(o)), &[])
                .outputs(vec![g.cx.target(o)]),
        ),
        None => Some(g.shows(format!("show {what}"), &format_notes(g))),
    }
}

fn repo_read_dir(g: &G) -> Option<Operation> {
    let folder = g.arg(0).map_or("the top folder".to_string(), |p| {
        format!("the folder {}", p.text)
    });
    let mut phrase = format!(
        "list {folder} of {}",
        g.repo().unwrap_or_else(|| "the current repository".into())
    );
    if let Some(r) = g.text(&["--ref"]) {
        phrase.push_str(&format!(" at {r}"));
    }
    Some(g.shows(phrase, &format_notes(g)))
}

fn deploy_key_add(g: &G) -> Option<Operation> {
    let key = g.arg(0);
    let mut notes = Vec::new();
    if g.on(&["-w", "--allow-write"]) {
        notes.push("with write access".to_string());
    }
    if let Some(t) = g.text(&["-t", "--title"]) {
        notes.push(format!("title {}", q(&t)));
    }
    let what = key.map_or("a deploy key".to_string(), |k| {
        format!("the deploy key {}", g.cx.show(k))
    });
    Some(
        g.changes(format!("add {what}{}", g.at(None)), &notes)
            .inputs(key.map(|k| vec![file_target(g.cx, k)]).unwrap_or_default()),
    )
}

fn deploy_key_list(g: &G) -> Option<Operation> {
    Some(g.shows(
        format!("list the deploy keys{}", g.at(None)),
        &format_notes(g),
    ))
}

fn deploy_key_delete(g: &G) -> Option<Operation> {
    let what = g.arg(0).map_or("a deploy key".to_string(), |k| {
        format!("the deploy key {}", k.text)
    });
    Some(g.changes(format!("delete {what}{}", g.at(None)), &[]))
}

// ------------------------------------------------------------------ gh api

fn api(g: &G) -> Option<Operation> {
    let Some(endpoint) = g.arg(0) else {
        return Some(g.changes("call the GitHub API".into(), &[]));
    };
    let fields = g.a.values(&["-f", "--raw-field", "-F", "--field"]);
    let input = g.has(&["--input"]);
    let method_word = g.val(&["-X", "--method"]);
    let method = match method_word {
        Some(m) => m.text.to_uppercase(),
        None if !fields.is_empty() || input => "POST".into(),
        None => "GET".into(),
    };
    let key = |w: &Word| -> String {
        w.text
            .split_once('=')
            .map_or(w.text.clone(), |(k, _)| k.to_string())
    };
    let mut notes = Vec::new();
    // `/graphql` and the full URL reach the same endpoint.
    let graphql = endpoint.text.trim_start_matches('/') == "graphql"
        || endpoint.text.contains("://") && endpoint.text.ends_with("/graphql");
    let get = matches!(method.as_str(), "GET" | "HEAD") && !method_word.is_some_and(|m| m.dynamic);
    // Only a GET (HEAD) or a GraphQL query just reads; a method known only at runtime
    // may change something.
    let (mut phrase, reads) = if graphql {
        // A query is posted; with any other method given the request is not known.
        let posted = method_word.is_none_or(|m| !m.dynamic && method == "POST");
        let (phrase, query) = graphql_phrase(g, input, &mut notes);
        (phrase, query && posted)
    } else {
        // `--input` is a request body, whatever the method.
        (
            format!(
                "call the GitHub API: {method} {}",
                trunc(&endpoint.text, 80)
            ),
            get && !input,
        )
    };
    if let Some(h) = g.gh_host() {
        phrase.push_str(&format!(" on {h}"));
    }
    if g.on(&["--paginate"]) {
        notes.push("all pages".to_string());
    }
    if !graphql && !fields.is_empty() {
        notes.push(format!(
            "fields {}",
            list(fields.iter().map(|w| key(w)).collect())
        ));
    }
    let mut inputs = Vec::new();
    if input {
        // A missing value (tree-sitter-bash drops `-` before `<<EOF`) is stdin too.
        match g.val(&["--input"]).filter(|f| f.text != "-") {
            Some(f) => {
                notes.push(format!("body from {}", g.cx.show(f)));
                inputs.push(g.cx.target(f));
            }
            None => {
                let from = match &g.cx.io.stdin {
                    Stdin::File(f) => f.text.clone(),
                    Stdin::Pipe | Stdin::Text(_) => "the input".into(),
                    Stdin::Terminal => "stdin".into(),
                };
                notes.push(format!("body from {from}"));
                inputs.push(stdin_target(g.cx));
            }
        }
    }
    inputs.extend(field_files(g));
    notes.extend(format_notes(g));
    if g.on(&["-i", "--include"]) {
        notes.push("with the response headers".into());
    }
    let silent = g.on(&["--silent"]);
    if silent {
        notes.push("without printing the response".into());
    }
    let category = if reads {
        Category::Fetch
    } else {
        Category::Send
    };
    let o = op(category, &with(phrase, &notes), &g.short).inputs(inputs);
    Some(if silent {
        o
    } else {
        o.outputs(vec![Target::Stdout])
    })
}

/// The file a typed field reads (`-F key=@file`, `@-`: stdin); `-f` fields and other
/// values are sent as written.
fn field_file(w: &Word) -> Option<Word> {
    let (_, value) = w.text.split_once('=')?;
    let path = value.strip_prefix('@').filter(|p| !p.is_empty())?;
    Some(part(w, path))
}

/// What the typed fields (`-F/--field`) of `gh api` and `gh workflow run` read.
fn field_files(g: &G) -> Vec<Target> {
    g.a.values(&["-F", "--field"])
        .iter()
        .filter_map(|w| field_file(w))
        .map(|f| file_target(g.cx, &f))
        .collect()
}

/// `gh api graphql`: a query only when its text says so; a text from a file, stdin or a
/// variable, or one that mentions `mutation` past its start, is just a request. True
/// with the phrase for a query (it only reads).
fn graphql_phrase(g: &G, input: bool, notes: &mut Vec<String>) -> (String, bool) {
    // Raw fields are set first, typed ones after them; the last `query` wins.
    let field =
        g.a.values(&["-f", "--raw-field"])
            .into_iter()
            .map(|w| (false, w))
            .chain(
                g.a.values(&["-F", "--field"])
                    .into_iter()
                    .map(|w| (true, w)),
            )
            .rfind(|(_, w)| w.text.split_once('=').is_some_and(|(k, _)| k == "query"));
    let mut text = None;
    if let Some((typed, w)) = field {
        match field_file(w).filter(|_| typed) {
            Some(f) => notes.push(format!(
                "query from {}",
                if f.text == "-" {
                    stdin_name(g.cx)
                } else {
                    g.cx.show(&f)
                }
            )),
            None if !w.dynamic && !input => {
                text = w.text.split_once('=').map(|(_, v)| v);
            }
            None => {}
        }
    }
    let request = "send a GraphQL request to the GitHub API";
    let Some(text) = text else {
        return (request.into(), false);
    };
    let start = graphql_start(text);
    if start.is_empty() {
        return (request.into(), false);
    }
    if start.starts_with("mutation") && !start[8..].starts_with(is_name_char) {
        (
            format!("send a GraphQL mutation to the GitHub API: {}", q(start)),
            false,
        )
    } else if mentions_mutation(text) || start.starts_with("subscription") {
        (format!("{request}: {}", q(start)), false)
    } else {
        (format!("query the GitHub GraphQL API: {}", q(start)), true)
    }
}

/// A GraphQL document past its leading whitespace and `#` comments.
fn graphql_start(text: &str) -> &str {
    let mut rest = text.trim_start();
    while rest.starts_with('#') {
        rest = rest.split_once('\n').map_or("", |(_, r)| r).trim_start();
    }
    rest
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The word `mutation` anywhere in a document.
fn mentions_mutation(text: &str) -> bool {
    text.match_indices("mutation").any(|(i, _)| {
        !text[..i].ends_with(is_name_char) && !text[i + 8..].starts_with(is_name_char)
    })
}

// ------------------------------------------------------------------ gh workflow

fn workflow_ref(w: Option<&Word>) -> String {
    w.map_or("a workflow".to_string(), |w| {
        format!("the workflow {}", w.text)
    })
}

fn workflow_list(g: &G) -> Option<Operation> {
    let phrase = match g.text(&["-L", "--limit"]) {
        Some(n) => format!("list up to {}", count(&n, "workflow", "workflows")),
        None => "list the workflows".into(),
    };
    let mut notes = Vec::new();
    if g.on(&["-a", "--all"]) {
        notes.push("including disabled ones".to_string());
    }
    notes.extend(format_notes(g));
    Some(g.shows(format!("{phrase}{}", g.at(None)), &notes))
}

fn workflow_view(g: &G) -> Option<Operation> {
    let w = g.arg(0);
    if g.web_on() {
        return Some(g.web(&format!("{}{}", workflow_ref(w), g.of(None))));
    }
    let mut phrase = match w {
        Some(w) if g.on(&["-y", "--yaml"]) => format!("show the YAML of workflow {}", w.text),
        _ => format!("show {}", workflow_ref(w)),
    };
    phrase.push_str(&g.at(None));
    if let Some(r) = g.text(&["-r", "--ref"]) {
        phrase.push_str(&format!(" at {r}"));
    }
    Some(g.shows(phrase, &[]))
}

fn workflow_run(g: &G) -> Option<Operation> {
    let mut phrase = format!("start {}{}", workflow_ref(g.arg(0)), g.at(None));
    if let Some(r) = g.text(&["-r", "--ref"]) {
        phrase.push_str(&format!(" on {r}"));
    }
    let fields = g.a.values(&["-f", "--raw-field", "-F", "--field"]);
    let mut notes = Vec::new();
    if !fields.is_empty() {
        let keys: Vec<String> = fields
            .iter()
            .map(|w| {
                w.text
                    .split_once('=')
                    .map_or(w.text.clone(), |(k, _)| k.to_string())
            })
            .collect();
        notes.push(format!("inputs {}", list(keys)));
    }
    let mut inputs = field_files(g);
    if g.on(&["--json"]) {
        notes.push(format!("inputs as JSON from {}", stdin_name(g.cx)));
        inputs.push(stdin_target(g.cx));
    }
    Some(g.changes(phrase, &notes).inputs(inputs))
}

/// `workflow enable` / `workflow disable` (the subcommand is in the short form).
fn workflow_enable(g: &G) -> Option<Operation> {
    let verb = g.short.rsplit(' ').next().unwrap_or("enable").to_string();
    Some(g.changes(
        format!("{verb} {}{}", workflow_ref(g.arg(0)), g.at(None)),
        &[],
    ))
}

// ------------------------------------------------------------------ gh auth

fn host(g: &G, prep: &str) -> String {
    g.text(&["-h", "--hostname"])
        .or_else(|| g.gh_host())
        .map(|h| format!(" {prep} {h}"))
        .unwrap_or_default()
}

fn auth_status(g: &G) -> Option<Operation> {
    let mut notes = Vec::new();
    if g.on(&["-a", "--active"]) {
        notes.push("active account only".to_string());
    }
    if g.on(&["-t", "--show-token"]) {
        notes.push("showing the token".into());
    }
    Some(printed(
        Category::Print,
        with(
            format!("show the GitHub login status{}", host(g, "for")),
            &notes,
        ),
        &g.short,
    ))
}

fn auth_token(g: &G) -> Option<Operation> {
    let mut phrase = format!("print the GitHub token{}", host(g, "for"));
    if let Some(u) = g.text(&["-u", "--user"]) {
        phrase.push_str(&format!(" of {u}"));
    }
    Some(printed(Category::Print, phrase, &g.short))
}

fn auth_login(g: &G) -> Option<Operation> {
    let mut notes = Vec::new();
    let mut inputs = Vec::new();
    if g.on(&["--with-token"]) {
        notes.push(format!("token from {}", stdin_name(g.cx)));
        inputs.push(stdin_target(g.cx));
    } else if g.on(&["-w", "--web"]) {
        notes.push("in the browser".into());
    }
    let scopes = g.texts(&["-s", "--scopes"]);
    if !scopes.is_empty() {
        notes.push(format!("scopes {}", list(scopes)));
    }
    Some(
        op(
            Category::Other,
            &with(format!("log in to GitHub{}", host(g, "at")), &notes),
            &g.short,
        )
        .inputs(inputs),
    )
}

fn auth_logout(g: &G) -> Option<Operation> {
    let mut phrase = format!("log out of GitHub{}", host(g, "at"));
    if let Some(u) = g.text(&["-u", "--user"]) {
        phrase.push_str(&format!(" as {u}"));
    }
    Some(op(Category::Other, &phrase, &g.short))
}

fn auth_refresh(g: &G) -> Option<Operation> {
    let mut notes = Vec::new();
    let added = g.texts(&["-s", "--scopes"]);
    if !added.is_empty() {
        notes.push(format!("adding scopes {}", list(added)));
    }
    let removed = g.texts(&["-r", "--remove-scopes"]);
    if !removed.is_empty() {
        notes.push(format!("removing scopes {}", list(removed)));
    }
    if g.on(&["--reset-scopes"]) {
        notes.push("resetting the scopes".into());
    }
    Some(op(
        Category::Other,
        &with(format!("refresh the GitHub login{}", host(g, "at")), &notes),
        &g.short,
    ))
}

fn auth_switch(g: &G) -> Option<Operation> {
    let mut phrase = format!("switch the GitHub account{}", host(g, "at"));
    if let Some(u) = g.text(&["-u", "--user"]) {
        phrase.push_str(&format!(" to {u}"));
    }
    Some(op(Category::Other, &phrase, &g.short))
}

fn auth_setup_git(g: &G) -> Option<Operation> {
    Some(op(
        Category::Edit,
        &format!("set up git to use the GitHub login{}", host(g, "for")),
        &g.short,
    ))
}

// ------------------------------------------------------------------ gh search

fn search(g: &G) -> Option<Operation> {
    let kind = g.short.rsplit(' ').next().unwrap_or("");
    let noun = match kind {
        "issues" if g.on(&["--include-prs"]) => "issues and pull requests",
        "issues" => "issues",
        "prs" => "pull requests",
        "code" => "code",
        "repos" => "repositories",
        _ => "commits",
    };
    let mut adjective = String::new();
    if let Some(s) = g.text(&["--state"]) {
        adjective.push_str(&format!("{s} "));
    }
    if g.on(&["--merged"]) {
        adjective.push_str("merged ");
    }
    if g.on(&["--draft"]) {
        adjective.push_str("draft ");
    }
    let repos = g.texts(&["-R", "--repo"]);
    let owners = g.texts(&["--owner"]);
    let place = if !repos.is_empty() {
        format!(" in {}", list(repos))
    } else if !owners.is_empty() {
        format!(" of {}", list(owners))
    } else {
        " on GitHub".into()
    };
    let query: Vec<&str> = g.ops().iter().map(|w| w.text.as_str()).collect();
    let what = format!("{adjective}{noun}{place}");
    if g.web_on() {
        return Some(g.web(&format!("a search for {what}")));
    }
    let mut phrase = format!("search {what}");
    if !query.is_empty() {
        phrase.push_str(&format!(" for {}", q(&query.join(" "))));
    }
    let mut notes = Vec::new();
    if let Some(n) = g.text(&["-L", "--limit"]) {
        notes.push(format!("up to {}", count(&n, "result", "results")));
    }
    for (flag, what) in [
        ("--language", "language"),
        ("--author", "author"),
        ("--label", "label"),
        ("--filename", "file name"),
        ("--extension", "extension"),
    ] {
        if let Some(v) = g.text(&[flag]) {
            notes.push(format!("{what} {v}"));
        }
    }
    if let Some(s) = g.text(&["--sort"]) {
        notes.push(format!("sorted by {s}"));
    }
    notes.extend(format_notes(g));
    Some(g.shows(phrase, &notes))
}

// ------------------------------------------------------------------ gh secret, variable

/// " of organization o", " of environment e", " of your user", " in owner/repo".
fn scope(g: &G) -> String {
    if let Some(o) = g.text(&["-o", "--org"]) {
        format!(" of organization {o}")
    } else if let Some(e) = g.text(&["-e", "--env"]) {
        format!(" of environment {e}{}", g.at(None))
    } else if g.on(&["-u", "--user"]) && g.short.starts_with("gh secret") {
        " of your user".into()
    } else {
        g.at(None)
    }
}

fn secret_list(g: &G) -> Option<Operation> {
    Some(g.shows(format!("list the secrets{}", scope(g)), &format_notes(g)))
}

fn variable_list(g: &G) -> Option<Operation> {
    Some(g.shows(format!("list the variables{}", scope(g)), &format_notes(g)))
}

fn variable_get(g: &G) -> Option<Operation> {
    let name = g.arg(0).map_or("a variable".to_string(), |n| {
        format!("the variable {}", n.text)
    });
    Some(g.shows(format!("print {name}{}", scope(g)), &format_notes(g)))
}

/// `secret set` / `variable set`.
fn set_value(g: &G, noun: &str) -> Operation {
    let scope = scope(g);
    // `--env-file` and `--no-store` exclude each other: gh refuses the pair.
    if let Some((from, target)) = file_option(g, &["-f", "--env-file"]) {
        return g
            .changes(format!("set the {noun}s from {from}{scope}"), &[])
            .inputs(vec![target]);
    }
    let name = g
        .arg(0)
        .map_or(format!("a {noun}"), |n| format!("the {noun} {}", n.text));
    let mut notes = Vec::new();
    let mut inputs = Vec::new();
    if !g.has(&["-b", "--body"]) && !matches!(g.cx.io.stdin, Stdin::Terminal) {
        notes.push(format!("value from {}", stdin_name(g.cx)));
        inputs.push(stdin_target(g.cx));
    }
    if g.on(&["--no-store"]) {
        return printed(
            Category::Fetch,
            with(format!("encrypt a value for {name}{scope}"), &notes),
            &g.short,
        )
        .inputs(inputs);
    }
    g.changes(format!("set {name}{scope}"), &notes)
        .inputs(inputs)
}

fn secret_set(g: &G) -> Option<Operation> {
    Some(set_value(g, "secret"))
}

fn variable_set(g: &G) -> Option<Operation> {
    Some(set_value(g, "variable"))
}

fn delete_value(g: &G, noun: &str) -> Operation {
    let name = g
        .arg(0)
        .map_or(format!("a {noun}"), |n| format!("the {noun} {}", n.text));
    g.changes(format!("delete {name}{}", scope(g)), &[])
}

fn secret_delete(g: &G) -> Option<Operation> {
    Some(delete_value(g, "secret"))
}

fn variable_delete(g: &G) -> Option<Operation> {
    Some(delete_value(g, "variable"))
}

// ------------------------------------------------------------------ gh label

fn label_name(g: &G) -> String {
    g.arg(0)
        .map_or("a label".to_string(), |n| format!("the label {}", n.text))
}

fn label_list(g: &G) -> Option<Operation> {
    let mut phrase = format!("list the labels{}", g.at(None));
    if let Some(s) = g.text(&["-S", "--search"]) {
        phrase.push_str(&format!(" matching {}", q(&s)));
    }
    if g.web_on() {
        return Some(g.web(&format!("the labels{}", g.of(None))));
    }
    Some(g.shows(phrase, &format_notes(g)))
}

fn label_create(g: &G) -> Option<Operation> {
    let notes: Vec<String> = if g.on(&["-f", "--force"]) {
        vec!["or update it".into()]
    } else {
        Vec::new()
    };
    Some(g.changes(format!("create {}{}", label_name(g), g.at(None)), &notes))
}

fn label_edit(g: &G) -> Option<Operation> {
    let notes: Vec<String> = g
        .text(&["-n", "--name"])
        .map(|n| format!("rename it to {n}"))
        .into_iter()
        .collect();
    Some(g.changes(format!("edit {}{}", label_name(g), g.at(None)), &notes))
}

fn label_delete(g: &G) -> Option<Operation> {
    Some(g.changes(format!("delete {}{}", label_name(g), g.at(None)), &[]))
}

fn label_clone(g: &G) -> Option<Operation> {
    let from = g
        .arg(0)
        .map_or("another repository".to_string(), |s| s.text.clone());
    let to = g.repo().map(|r| format!(" to {r}")).unwrap_or_default();
    let notes: Vec<String> = if g.on(&["-f", "--force"]) {
        vec!["overwriting existing ones".into()]
    } else {
        Vec::new()
    };
    Some(g.changes(format!("copy the labels of {from}{to}"), &notes))
}

// ------------------------------------------------------------------ gh gist

fn gist_ref(w: Option<&Word>) -> String {
    w.map_or("a gist".to_string(), |w| format!("gist {}", w.text))
}

fn gist_list(g: &G) -> Option<Operation> {
    let phrase = match g.text(&["-L", "--limit"]) {
        Some(n) => format!("list up to {n} of your gists"),
        None => "list your gists".into(),
    };
    let mut notes = Vec::new();
    if g.on(&["--public"]) {
        notes.push("public only".to_string());
    } else if g.on(&["--secret"]) {
        notes.push("secret only".into());
    }
    if let Some(f) = g.text(&["--filter"]) {
        notes.push(format!("matching {}", q(&f)));
    }
    Some(g.shows(phrase, &notes))
}

fn gist_view(g: &G) -> Option<Operation> {
    let gist = gist_ref(g.arg(0));
    if g.web_on() {
        return Some(g.web(&gist));
    }
    let phrase = if g.on(&["--files"]) {
        format!("list the files of {gist}")
    } else if let Some(f) = g.text(&["-f", "--filename"]) {
        format!("show {f} of {gist}")
    } else {
        format!("show {gist}")
    };
    let notes: Vec<String> = if g.on(&["-r", "--raw"]) {
        vec!["raw".into()]
    } else {
        Vec::new()
    };
    Some(g.shows(phrase, &notes))
}

fn gist_create(g: &G) -> Option<Operation> {
    let ops = g.ops();
    let files: Vec<&Word> = ops.iter().copied().filter(|w| w.text != "-").collect();
    let from_stdin = files.len() < ops.len() || ops.is_empty();
    let mut sources: Vec<String> = files.iter().map(|w| g.cx.show(w)).collect();
    let mut inputs: Vec<Target> = files.iter().map(|w| g.cx.target(w)).collect();
    if from_stdin {
        sources.push(stdin_name(g.cx));
        inputs.push(stdin_target(g.cx));
    }
    let mut notes = Vec::new();
    if g.on(&["-p", "--public"]) {
        notes.push("public".to_string());
    }
    if g.web_on() {
        notes.push("and open it in the browser".into());
    }
    Some(
        g.changes(format!("create a gist from {}", list(sources)), &notes)
            .inputs(inputs),
    )
}

/// `gh gist edit ID [FILE]`: FILE (`-` stdin) is the new content of the file `-f`
/// picks, or of the one `-a NAME` adds; without FILE, `-a NAME` reads NAME and an edit
/// opens an editor.
fn gist_edit(g: &G) -> Option<Operation> {
    let mut phrase = format!("edit {}", gist_ref(g.arg(0)));
    let mut notes = Vec::new();
    let mut inputs = Vec::new();
    let source = g.arg(1);
    if let Some(src) = source {
        if src.text == "-" {
            phrase.push_str(&format!(" with the text of {}", stdin_name(g.cx)));
        } else {
            phrase.push_str(&format!(" with the text of {}", g.cx.show(src)));
        }
        inputs.push(file_target(g.cx, src));
    }
    if let Some(f) = g.text(&["-f", "--filename"]) {
        notes.push(format!("file {f}"));
    }
    if let Some(a) = g.val(&["-a", "--add"]) {
        notes.push(format!("add {}", g.cx.show(a)));
        if source.is_none() {
            inputs.push(g.cx.target(a));
        }
    }
    if let Some(r) = g.text(&["-r", "--remove"]) {
        notes.push(format!("remove {r}"));
    }
    if g.has(&["-d", "--desc"]) {
        notes.push("description".into());
    }
    Some(g.changes(phrase, &notes).inputs(inputs))
}

fn gist_delete(g: &G) -> Option<Operation> {
    Some(g.changes(format!("delete {}", gist_ref(g.arg(0))), &[]))
}

fn gist_clone(g: &G) -> Option<Operation> {
    // Words after `--` go to `git clone`.
    let Some(id) = g.a.operands.first().copied() else {
        return Some(g.downloads("clone a gist".into(), &[]));
    };
    let derived = clone_dir(id).map(|d| part(id, &d));
    let dir = g.a.operands.get(1).copied().or(derived.as_ref());
    let mut phrase = format!("clone gist {}", id.text);
    if let Some(d) = dir {
        phrase.push_str(&format!(" into {}", g.cx.show(d)));
    }
    Some(
        g.downloads(phrase, &[])
            .outputs(dir.map(|d| vec![g.cx.target(d)]).unwrap_or_default()),
    )
}

fn gist_rename(g: &G) -> Option<Operation> {
    let ops = g.ops();
    let phrase = match ops.as_slice() {
        [id, old, new, ..] => format!("rename {} to {} in gist {}", old.text, new.text, id.text),
        _ => format!("rename a file in {}", gist_ref(ops.first().copied())),
    };
    Some(g.changes(phrase, &[]))
}

// ------------------------------------------------------------------ gh browse, status, cache, extension

fn browse(g: &G) -> Option<Operation> {
    let repo = g.repo();
    let whole = repo.as_ref().map_or("the repository".to_string(), |r| {
        format!("the repository {r}")
    });
    let page = [
        (&["-a", "--actions"][..], "the Actions page"),
        (&["-p", "--projects"], "the projects page"),
        (&["-r", "--releases"], "the releases page"),
        (&["-s", "--settings"], "the settings page"),
        (&["-w", "--wiki"], "the wiki"),
    ]
    .into_iter()
    .find(|(names, _)| g.on(names))
    .map(|(_, page)| page);
    let of = g.of(None);
    let what = match (page, g.arg(0)) {
        (Some(p), _) => format!("{p} of {whole}"),
        (None, Some(w)) => match number(w) {
            Some(n) => format!("issue or pull request {n}{of}"),
            None => format!("{}{of}{}", w.text, browse_at(g)),
        },
        (None, None) => format!("{whole}{}", browse_at(g)),
    };
    if g.on(&["-n", "--no-browser"]) {
        return Some(printed(
            Category::Print,
            format!("print the URL of {what}"),
            &g.short,
        ));
    }
    Some(g.web(&what))
}

/// " on branch b", " at commit c": `-c` takes a value only after `=` (`-c=SHA`);
/// alone it is the last commit.
fn browse_at(g: &G) -> String {
    let mut at = String::new();
    if let Some(b) = g.text(&["-b", "--branch"]) {
        at.push_str(&format!(" on branch {b}"));
    }
    if let Some(c) = g.text(&["--commit", "-c"]) {
        at.push_str(&format!(" at commit {c}"));
    } else if g.on(&["-c", "--commit"]) {
        at.push_str(" at the last commit");
    }
    at
}

fn status(g: &G) -> Option<Operation> {
    let mut notes = Vec::new();
    if let Some(o) = g.text(&["-o", "--org"]) {
        notes.push(format!("in organization {o}"));
    }
    let excluded = g.texts(&["-e", "--exclude"]);
    if !excluded.is_empty() {
        notes.push(format!("excluding {}", list(excluded)));
    }
    Some(g.shows(
        "show your issues, pull requests and notifications".into(),
        &notes,
    ))
}

fn cache_list(g: &G) -> Option<Operation> {
    let mut notes = Vec::new();
    if let Some(k) = g.text(&["-k", "--key"]) {
        notes.push(format!("keys starting with {}", q(&k)));
    }
    if let Some(r) = g.text(&["-r", "--ref"]) {
        notes.push(format!("for {r}"));
    }
    notes.extend(format_notes(g));
    Some(g.shows(format!("list the Actions caches{}", g.at(None)), &notes))
}

fn cache_delete(g: &G) -> Option<Operation> {
    let what = if g.on(&["-a", "--all"]) {
        "all Actions caches".to_string()
    } else {
        g.arg(0).map_or("an Actions cache".to_string(), |k| {
            format!("the Actions cache {}", k.text)
        })
    };
    Some(g.changes(format!("delete {what}{}", g.at(None)), &[]))
}

fn extension_name(g: &G) -> String {
    g.arg(0).map_or("a gh extension".to_string(), |n| {
        format!("the gh extension {}", n.text)
    })
}

fn extension_list(g: &G) -> Option<Operation> {
    Some(printed(
        Category::Print,
        "list the installed gh extensions".into(),
        &g.short,
    ))
}

fn extension_install(g: &G) -> Option<Operation> {
    let notes: Vec<String> = g
        .text(&["--pin"])
        .map(|p| format!("pinned to {p}"))
        .into_iter()
        .collect();
    Some(g.downloads(format!("install {}", extension_name(g)), &notes))
}

fn extension_remove(g: &G) -> Option<Operation> {
    Some(op(
        Category::Delete,
        &format!("remove {}", extension_name(g)),
        &g.short,
    ))
}

fn extension_upgrade(g: &G) -> Option<Operation> {
    let what = if g.on(&["--all"]) {
        "all gh extensions".to_string()
    } else {
        extension_name(g)
    };
    if g.on(&["--dry-run"]) {
        return Some(op(
            Category::Other,
            &format!("check for updates of {what}"),
            &g.short,
        ));
    }
    Some(g.downloads(format!("upgrade {what}"), &[]))
}

fn extension_search(g: &G) -> Option<Operation> {
    if g.web_on() {
        return Some(g.web("a search for gh extensions"));
    }
    let query: Vec<&str> = g.ops().iter().map(|w| w.text.as_str()).collect();
    let phrase = if query.is_empty() {
        "search gh extensions".to_string()
    } else {
        format!("search gh extensions for {}", q(&query.join(" ")))
    };
    Some(g.shows(phrase, &format_notes(g)))
}

fn extension_browse(g: &G) -> Option<Operation> {
    Some(op(Category::Other, "browse gh extensions", &g.short))
}

fn extension_create(g: &G) -> Option<Operation> {
    Some(op(
        Category::Write,
        &format!("create {}", extension_name(g)),
        &g.short,
    ))
}
