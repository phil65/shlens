//! `gh` (the GitHub CLI) subcommands: phrase, short form, category and the files they
//! touch. Option tables come from `gh <command> <subcommand> --help` (gh 2.97).

use shlens::{Category, Target};

/// The step of the `gh` command (the last one: `printf x | gh …`).
fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().pop().expect("a step")
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn short(cmd: &str) -> String {
    step(cmd).short
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn files(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/repo")).files()
}

fn inputs(cmd: &str) -> Vec<Target> {
    step(cmd).op.map(|o| o.inputs).unwrap_or_default()
}

fn outputs(cmd: &str) -> Vec<Target> {
    step(cmd).op.map(|o| o.outputs).unwrap_or_default()
}

fn urls(ts: &[Target]) -> Vec<String> {
    ts.iter()
        .filter_map(|t| match t {
            Target::Url { url } => Some(url.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn unknown_forms_stay_unknown() {
    assert_eq!(phrase("gh frobnicate x"), "run `gh frobnicate x`");
    assert_eq!(category("gh"), None);
    assert_eq!(category("gh pr"), None);
    assert_eq!(category("gh pr frobnicate 1"), None);
    assert_eq!(category("gh repo deploy-key frobnicate"), None);
    assert_eq!(category("gh extension exec dash"), None);
    assert_eq!(category("gh codespace list"), None);
    assert_eq!(category("gh -R owner/repo"), None);
}

#[test]
fn help_and_version() {
    assert_eq!(phrase("gh --version"), "print the gh version");
    assert_eq!(phrase("gh version"), "print the gh version");
    assert_eq!(category("gh --version"), Some(Category::Print));
    assert_eq!(phrase("gh --help"), "show gh help");
    assert_eq!(phrase("gh help"), "show gh help");
    assert_eq!(phrase("gh help pr merge"), "show help for gh pr merge");
    assert_eq!(phrase("gh pr --help"), "show help for gh pr");
    // A help request never changes anything.
    assert_eq!(phrase("gh pr merge --help"), "show help for gh pr merge");
    assert_eq!(
        phrase("gh pr merge 12 --squash --help"),
        "show help for gh pr merge"
    );
    assert_eq!(category("gh pr merge 12 --help"), Some(Category::Print));
    assert_eq!(short("gh pr merge 12 --help"), "gh help");
    assert_eq!(phrase("gh api --help"), "show help for gh api");
    assert_eq!(
        phrase("gh repo delete --help"),
        "show help for gh repo delete"
    );
    // `-h` is no help flag in gh: here it is the host.
    assert_eq!(
        phrase("gh auth status -h github.com"),
        "show the GitHub login status for github.com"
    );
    // After `--` it is an argument.
    assert_eq!(
        phrase("gh repo clone owner/repo -- --help"),
        "clone owner/repo into repo"
    );
}

#[test]
fn repository_option() {
    assert_eq!(
        phrase("gh pr view 12 -R owner/repo"),
        "show pull request 12 in owner/repo"
    );
    assert_eq!(
        phrase("gh pr view 12 --repo=owner/repo"),
        "show pull request 12 in owner/repo"
    );
    assert_eq!(
        phrase("gh pr view 12 --repo owner/repo"),
        "show pull request 12 in owner/repo"
    );
    // Before the subcommand (a persistent option of `gh pr`).
    assert_eq!(
        phrase("gh pr -R owner/repo view 12"),
        "show pull request 12 in owner/repo"
    );
    assert_eq!(short("gh pr -R owner/repo view 12"), "gh pr view");
    assert_eq!(
        phrase("GH_REPO=owner/repo gh pr view 12"),
        "show pull request 12 in owner/repo"
    );
    // A URL names the repository itself.
    assert_eq!(
        phrase("gh pr view https://github.com/owner/repo/pull/12"),
        "show pull request 12 in owner/repo"
    );
    assert_eq!(
        phrase("gh issue view https://github.com/owner/repo/issues/7"),
        "show issue 7 in owner/repo"
    );
    assert_eq!(
        phrase("gh run view https://github.com/owner/repo/actions/runs/123"),
        "show run 123 in owner/repo"
    );
}

#[test]
fn pr_view() {
    assert_eq!(phrase("gh pr view 12"), "show pull request 12");
    assert_eq!(short("gh pr view 12"), "gh pr view");
    assert_eq!(category("gh pr view 12"), Some(Category::Fetch));
    assert!(outputs("gh pr view 12").contains(&Target::Stdout));
    assert_eq!(
        phrase("gh pr view"),
        "show the pull request of the current branch"
    );
    assert_eq!(phrase("gh pr view '#12'"), "show pull request 12");
    assert_eq!(phrase("gh pr view $n"), "show pull request $n");
    assert_eq!(
        phrase("gh pr view feature/x"),
        "show the pull request of branch feature/x"
    );
    assert_eq!(
        phrase("gh pr view 12 --comments"),
        "show pull request 12 (with comments)"
    );
    assert_eq!(
        phrase("gh pr view 12 -R owner/repo --json state,title -q .state"),
        "show pull request 12 in owner/repo (fields `state,title`, filtered with `.state`)"
    );
    assert_eq!(
        phrase("gh pr view 12 --json title --template '{{.title}}'"),
        "show pull request 12 (fields `title`, formatted with a template)"
    );
    assert_eq!(
        phrase("gh pr view 12 --web"),
        "open pull request 12 in the browser"
    );
    assert_eq!(category("gh pr view -w"), Some(Category::Other));
    assert!(!outputs("gh pr view -w").contains(&Target::Stdout));
}

#[test]
fn pr_list() {
    assert_eq!(phrase("gh pr list"), "list open pull requests");
    assert_eq!(short("gh pr ls"), "gh pr list");
    assert_eq!(category("gh pr list"), Some(Category::Fetch));
    assert_eq!(
        phrase("gh pr ls --state merged -L 5 -R owner/repo"),
        "list up to 5 merged pull requests in owner/repo"
    );
    assert_eq!(
        phrase("gh pr list -s all -A alice -l bug -B main"),
        "list all pull requests by alice with the label bug into main"
    );
    assert_eq!(
        phrase("gh pr list --draft"),
        "list open draft pull requests"
    );
    assert_eq!(
        phrase("gh pr list -H fix -S 'is:unread'"),
        "list open pull requests from fix matching `is:unread`"
    );
    assert_eq!(
        phrase("gh pr list -L1 --json number"),
        "list up to 1 open pull request (fields `number`)"
    );
    assert_eq!(
        phrase("gh pr list --web"),
        "open the pull requests in the browser"
    );
}

#[test]
fn pr_create() {
    assert_eq!(
        phrase("gh pr create --title 'Fix it' --body x"),
        "create a pull request: `Fix it`"
    );
    assert_eq!(category("gh pr create -t x -b y"), Some(Category::Fetch));
    assert_eq!(short("gh pr new -t x"), "gh pr create");
    assert_eq!(
        phrase("gh pr create -R owner/repo -B main -H fix -t 'Fix it' --body-file body.md"),
        "create a pull request in owner/repo from fix into main: `Fix it`"
    );
    assert_eq!(
        files("gh pr create -t x --body-file body.md").read,
        ["/repo/body.md"]
    );
    assert_eq!(
        phrase("gh pr create -d --fill"),
        "create a draft pull request (title and body from the commits)"
    );
    // A template name is not a file shlens can name.
    assert_eq!(
        phrase("gh pr create -T bug.md -t x"),
        "create a pull request: `x`"
    );
    assert!(files("gh pr create -T bug.md -t x").read.is_empty());
    // `-` is stdin.
    assert!(files("gh pr create -t x -F -").read.is_empty());
    assert!(inputs("echo hi | gh pr create -t x -F -").contains(&Target::Stdin));
    assert_eq!(
        phrase("gh pr create --web"),
        "open a new pull request in the browser"
    );
    assert_eq!(category("gh pr create --web"), Some(Category::Other));
    assert_eq!(
        phrase("gh pr create --dry-run -t x"),
        "preview a new pull request: `x`"
    );
    assert_eq!(
        category("gh pr create --dry-run -t x"),
        Some(Category::Other)
    );
}

#[test]
fn pr_merge() {
    assert_eq!(
        phrase("gh pr merge 12 --squash"),
        "merge pull request 12 (squash)"
    );
    assert_eq!(category("gh pr merge 12 --squash"), Some(Category::Fetch));
    assert_eq!(
        phrase("gh pr merge 12 -R owner/repo --squash --delete-branch"),
        "merge pull request 12 in owner/repo (squash, delete the branch)"
    );
    assert_eq!(
        phrase("gh pr merge 12 -sd"),
        "merge pull request 12 (squash, delete the branch)"
    );
    assert_eq!(
        phrase("gh pr merge 12 --rebase --admin"),
        "merge pull request 12 (rebase, bypassing branch protection)"
    );
    assert_eq!(
        phrase("gh pr merge 12 --merge --match-head-commit abc1234"),
        "merge pull request 12 (merge commit, only if the head is abc1234)"
    );
    assert_eq!(
        phrase("gh pr merge 12 --auto --squash"),
        "enable auto-merge for pull request 12 (squash)"
    );
    assert_eq!(
        phrase("gh pr merge 12 --disable-auto"),
        "disable auto-merge for pull request 12"
    );
    // `-t` takes the subject: `12` stays the pull request.
    assert_eq!(
        phrase("gh pr merge -t 'feat: x' 12 --squash"),
        "merge pull request 12 (squash): `feat: x`"
    );
    assert_eq!(
        files("gh pr merge 12 --squash --body-file msg.md").read,
        ["/repo/msg.md"]
    );
    assert_eq!(
        phrase("gh pr merge"),
        "merge the pull request of the current branch"
    );
}

#[test]
fn pr_checks_and_diff() {
    assert_eq!(
        phrase("gh pr checks 12"),
        "show the checks of pull request 12"
    );
    assert_eq!(
        phrase("gh pr checks 12 --watch --fail-fast -i 10"),
        "wait for the checks of pull request 12 to finish (stop at the first failure, checking every 10 seconds)"
    );
    assert_eq!(
        phrase("gh pr checks --required"),
        "show the checks of the pull request of the current branch (required ones only)"
    );
    assert_eq!(
        phrase("gh pr checks 12 --web"),
        "open the checks of pull request 12 in the browser"
    );
    assert_eq!(
        phrase("gh pr diff 12"),
        "show the changes of pull request 12"
    );
    assert_eq!(category("gh pr diff 12"), Some(Category::Fetch));
    assert_eq!(
        phrase("gh pr diff 12 --name-only"),
        "list the files changed by pull request 12"
    );
    assert_eq!(
        phrase("gh pr diff 12 --patch -e '*.lock'"),
        "show the changes of pull request 12 (as patches, excluding `*.lock`)"
    );
    assert_eq!(files("gh pr diff 12 > pr.diff").written, ["/repo/pr.diff"]);
}

#[test]
fn pr_checkout_and_conversation() {
    assert_eq!(phrase("gh pr checkout 12"), "check out pull request 12");
    assert_eq!(category("gh pr checkout 12"), Some(Category::Fetch));
    assert_eq!(
        phrase("gh pr co 12 -b review --detach"),
        "check out pull request 12 as branch review (detached)"
    );
    assert_eq!(short("gh pr co 12"), "gh pr checkout");
    assert_eq!(
        phrase("gh pr comment 12 --body 'Looks good'"),
        "comment on pull request 12: `Looks good`"
    );
    assert_eq!(
        phrase("gh pr comment 12 -F notes.md"),
        "comment on pull request 12 with the text of notes.md"
    );
    assert_eq!(
        files("gh pr comment 12 -F notes.md").read,
        ["/repo/notes.md"]
    );
    assert_eq!(
        phrase("gh pr comment 12 --body-file - <<'EOF'\nhi there\nEOF"),
        "comment on pull request 12: `hi there`"
    );
    assert_eq!(
        phrase("gh pr comment 12 --edit-last -b x"),
        "edit your last comment on pull request 12: `x`"
    );
    assert_eq!(
        phrase("gh pr comment 12 --delete-last --yes"),
        "delete your last comment on pull request 12"
    );
    assert_eq!(
        phrase("gh pr review 12 --approve"),
        "approve pull request 12"
    );
    assert_eq!(
        phrase("gh pr review 12 -r -b 'needs tests'"),
        "request changes on pull request 12: `needs tests`"
    );
    assert_eq!(
        phrase("gh pr review 12 -c -b x"),
        "review pull request 12 with a comment: `x`"
    );
    assert_eq!(
        phrase("gh pr edit 12 --title New --add-label bug"),
        "edit pull request 12 (title `New`, add label bug)"
    );
    assert_eq!(files("gh pr edit 12 -F body.md").read, ["/repo/body.md"]);
    assert_eq!(
        phrase("gh pr close 12 -d -c superseded"),
        "close pull request 12 (delete the branch, comment `superseded`)"
    );
    assert_eq!(phrase("gh pr reopen 12"), "reopen pull request 12");
    assert_eq!(
        phrase("gh pr ready 12"),
        "mark pull request 12 as ready for review"
    );
    assert_eq!(
        phrase("gh pr ready 12 --undo"),
        "mark pull request 12 as a draft"
    );
    assert_eq!(
        phrase("gh pr status"),
        "show the status of your pull requests"
    );
    assert_eq!(
        phrase("gh pr update-branch 12 --rebase"),
        "update the branch of pull request 12 from its base (rebase)"
    );
}

#[test]
fn run_list_and_view() {
    assert_eq!(phrase("gh run list"), "list workflow runs");
    assert_eq!(category("gh run list"), Some(Category::Fetch));
    assert_eq!(short("gh run ls"), "gh run list");
    assert_eq!(
        phrase("gh run list -R owner/repo -L1 -w Build -b main --json status,conclusion -q '.[0]'"),
        "list the last run of workflow Build on branch main in owner/repo (fields `status,conclusion`, filtered with `.[0]`)"
    );
    assert_eq!(phrase("gh run list -L 5"), "list the last 5 workflow runs");
    assert_eq!(phrase("gh run list -L5"), "list the last 5 workflow runs");
    assert_eq!(phrase("gh run list -L=5"), "list the last 5 workflow runs");
    assert_eq!(
        phrase("gh run list --limit=5"),
        "list the last 5 workflow runs"
    );
    assert_eq!(
        phrase("gh run list -c abc1234 -e push -s failure"),
        "list workflow runs for commit abc1234 triggered by push with status failure"
    );
    assert_eq!(phrase("gh run view 123"), "show run 123");
    assert_eq!(
        phrase("gh run view 123 --log-failed -R owner/repo"),
        "show the failed log of run 123 in owner/repo"
    );
    assert_eq!(phrase("gh run view 123 --log"), "show the log of run 123");
    assert_eq!(
        phrase("gh run view --job 456 --log"),
        "show the log of job 456"
    );
    assert_eq!(phrase("gh run view 123 -j 456"), "show job 456 of run 123");
    assert_eq!(
        phrase("gh run view 123 --exit-status -v"),
        "show run 123 (with steps, exit non-zero if it failed)"
    );
    assert_eq!(
        phrase("gh run view 123 --attempt 2 --log"),
        "show the log of run 123 (attempt 2)"
    );
    assert_eq!(phrase("gh run view"), "show a workflow run");
    assert_eq!(
        phrase("gh run view 123 --web"),
        "open run 123 in the browser"
    );
}

#[test]
fn run_changes() {
    assert_eq!(phrase("gh run watch 123"), "wait for run 123 to finish");
    assert_eq!(category("gh run watch 123"), Some(Category::Fetch));
    assert_eq!(
        phrase("gh run watch 123 --exit-status --interval 30"),
        "wait for run 123 to finish (fail if the run fails, checking every 30 seconds)"
    );
    assert_eq!(
        phrase("gh run rerun 123 --failed"),
        "rerun the failed jobs of run 123"
    );
    assert_eq!(category("gh run rerun 123"), Some(Category::Fetch));
    assert_eq!(phrase("gh run rerun 123"), "rerun all jobs of run 123");
    assert_eq!(phrase("gh run rerun --job 456"), "rerun job 456");
    assert_eq!(
        phrase("gh run rerun 123 --failed --debug"),
        "rerun the failed jobs of run 123 (with debug logging)"
    );
    assert_eq!(phrase("gh run cancel 123"), "cancel run 123");
    assert_eq!(phrase("gh run delete 123"), "delete run 123");
    assert_eq!(
        phrase("gh run download 123 -D dist"),
        "download the artifacts of run 123 into dist"
    );
    assert_eq!(files("gh run download 123 -D dist").written, ["/repo/dist"]);
    assert_eq!(
        phrase("gh run download 123 -n wheels"),
        "download the artifact wheels of run 123"
    );
    assert_eq!(
        phrase("gh run download 123 -p 'py-*'"),
        "download the artifacts matching `py-*` of run 123"
    );
    assert_eq!(phrase("gh run download"), "download workflow artifacts");
}

#[test]
fn issues() {
    assert_eq!(phrase("gh issue view 34"), "show issue 34");
    assert_eq!(category("gh issue view 34"), Some(Category::Fetch));
    assert_eq!(
        phrase("gh issue view 34 --comments"),
        "show issue 34 (with comments)"
    );
    assert_eq!(phrase("gh issue list"), "list open issues");
    assert_eq!(
        phrase("gh issue list --state closed -L 20 -l bug"),
        "list up to 20 closed issues with the label bug"
    );
    assert_eq!(
        phrase("gh issue create -t Crash -F body.md -R owner/repo"),
        "create an issue in owner/repo: `Crash`"
    );
    assert_eq!(
        files("gh issue create -t Crash -F body.md").read,
        ["/repo/body.md"]
    );
    assert_eq!(
        phrase("gh issue comment 34 -b Fixed"),
        "comment on issue 34: `Fixed`"
    );
    assert_eq!(
        phrase("gh issue close 34 --reason 'not planned'"),
        "close issue 34 (as not planned)"
    );
    assert_eq!(
        phrase("gh issue close 34 -c 'Fixed in v1'"),
        "close issue 34 (comment `Fixed in v1`)"
    );
    assert_eq!(
        phrase("gh issue close 34 --duplicate-of 12"),
        "close issue 34 (as a duplicate of 12)"
    );
    assert_eq!(phrase("gh issue reopen 34"), "reopen issue 34");
    assert_eq!(
        phrase("gh issue edit 1 2 --add-label bug"),
        "edit issues 1 and 2 (add label bug)"
    );
    assert_eq!(phrase("gh issue delete 34 --yes"), "delete issue 34");
    assert_eq!(
        phrase("gh issue transfer 34 owner/other"),
        "move issue 34 to owner/other"
    );
    assert_eq!(
        phrase("gh issue develop 34 -c"),
        "create a branch for issue 34 (and check it out)"
    );
    assert_eq!(
        phrase("gh issue create --web"),
        "open a new issue in the browser"
    );
}

#[test]
fn releases() {
    assert_eq!(phrase("gh release view v1.2"), "show release v1.2");
    assert_eq!(phrase("gh release view"), "show the latest release");
    assert_eq!(phrase("gh release list -L 3"), "list the last 3 releases");
    assert_eq!(phrase("gh release list"), "list releases");
    assert_eq!(
        phrase("gh release create v1.2 --title v1.2 --generate-notes"),
        "publish release v1.2 (generated notes)"
    );
    assert_eq!(
        category("gh release create v1.2 --generate-notes"),
        Some(Category::Fetch)
    );
    assert_eq!(
        phrase("gh release create v1.2 dist/a.whl --notes-file notes.md -t 'Big one'"),
        "publish release v1.2 with dist/a.whl (notes from notes.md): `Big one`"
    );
    assert_eq!(
        files("gh release create v1.2 dist/a.whl --notes-file notes.md").read,
        ["/repo/dist/a.whl", "/repo/notes.md"]
    );
    assert_eq!(
        phrase("gh release create v1.2 --draft"),
        "create draft release v1.2"
    );
    assert_eq!(
        phrase("gh release create v1.2 -p --verify-tag"),
        "publish release v1.2 (pre-release, only if the tag exists)"
    );
    assert_eq!(
        phrase("gh release download v1.2 -D dist"),
        "download the assets of release v1.2 into dist"
    );
    assert_eq!(
        files("gh release download v1.2 -D dist").written,
        ["/repo/dist"]
    );
    assert_eq!(
        phrase("gh release download -p '*.whl'"),
        "download the assets matching `*.whl` of the latest release"
    );
    assert_eq!(
        phrase("gh release download v1.2 -A zip"),
        "download the source code (zip) of release v1.2"
    );
    assert_eq!(
        phrase("gh release download v1.2 -p x.tgz -O out.tgz"),
        "download the assets matching `x.tgz` of release v1.2 to out.tgz"
    );
    assert_eq!(
        files("gh release download v1.2 -p x.tgz -O out.tgz").written,
        ["/repo/out.tgz"]
    );
    assert!(
        files("gh release download v1.2 -p x -O -")
            .written
            .is_empty()
    );
    assert_eq!(
        phrase("gh release upload v1.2 a.zip 'b.zip#Label' --clobber"),
        "upload a.zip and b.zip to release v1.2 (replacing assets of the same name)"
    );
    assert_eq!(
        files("gh release upload v1.2 a.zip 'b.zip#Label'").read,
        ["/repo/a.zip", "/repo/b.zip"]
    );
    assert_eq!(
        phrase("gh release delete v1.2 --yes --cleanup-tag"),
        "delete release v1.2 and its tag"
    );
    assert_eq!(
        phrase("gh release delete-asset v1.2 a.zip -y"),
        "delete the asset a.zip of release v1.2"
    );
    assert_eq!(
        phrase("gh release edit v1.2 --draft=false"),
        "publish release v1.2"
    );
    assert_eq!(
        phrase("gh release edit v1.2 --notes-file n.md"),
        "edit release v1.2 (notes from n.md)"
    );
    assert_eq!(files("gh release edit v1.2 -F n.md").read, ["/repo/n.md"]);
}

#[test]
fn repositories() {
    assert_eq!(
        phrase("gh repo view owner/repo"),
        "show the repository owner/repo"
    );
    assert_eq!(phrase("gh repo view"), "show the current repository");
    assert_eq!(
        phrase("gh repo view owner/repo --json name -q .name"),
        "show the repository owner/repo (fields `name`, filtered with `.name`)"
    );
    assert_eq!(
        phrase("gh repo view -w"),
        "open the current repository in the browser"
    );
    assert_eq!(
        phrase("gh repo clone owner/repo"),
        "clone owner/repo into repo"
    );
    assert_eq!(category("gh repo clone owner/repo"), Some(Category::Fetch));
    assert_eq!(files("gh repo clone owner/repo").written, ["/repo/repo"]);
    assert_eq!(
        phrase("gh repo clone owner/repo dir -- --depth 1"),
        "clone owner/repo into dir"
    );
    assert_eq!(
        files("gh repo clone owner/repo dir -- --depth 1").written,
        ["/repo/dir"]
    );
    assert_eq!(
        urls(&inputs("gh repo clone https://github.com/owner/repo.git")),
        ["https://github.com/owner/repo.git"]
    );
    assert_eq!(
        phrase("gh repo create owner/tool --private --source . --push"),
        "create the repository owner/tool from the current folder (private, and push it)"
    );
    assert_eq!(
        files("gh repo create owner/tool --private --source . --push").read,
        ["/repo"]
    );
    assert_eq!(
        phrase("gh repo list owner -L 50"),
        "list up to 50 repositories of owner"
    );
    assert_eq!(phrase("gh repo list"), "list your repositories");
    assert_eq!(
        phrase("gh repo edit owner/repo --description x --add-topic cli"),
        "change the settings of owner/repo (description, add topic cli)"
    );
    assert_eq!(
        phrase("gh repo edit --enable-wiki=false"),
        "change the settings of the current repository (disable wiki)"
    );
    assert_eq!(
        phrase("gh repo fork owner/repo --clone"),
        "fork owner/repo (and clone it)"
    );
    assert_eq!(
        phrase("gh repo set-default owner/repo"),
        "set owner/repo as the default repository"
    );
    assert_eq!(
        category("gh repo set-default owner/repo"),
        Some(Category::Edit)
    );
    assert_eq!(
        phrase("gh repo set-default -v"),
        "show the default repository"
    );
    assert_eq!(
        phrase("gh repo set-default --unset"),
        "unset the default repository"
    );
    assert_eq!(
        phrase("gh repo archive owner/repo --yes"),
        "archive the repository owner/repo"
    );
    assert_eq!(
        phrase("gh repo delete owner/repo --yes"),
        "delete the repository owner/repo"
    );
    assert_eq!(
        category("gh repo delete owner/repo --yes"),
        Some(Category::Fetch)
    );
    assert_eq!(
        phrase("gh repo rename tool2 -R owner/tool --yes"),
        "rename the repository owner/tool to tool2"
    );
    assert_eq!(
        phrase("gh repo sync"),
        "update the local repository from its source"
    );
    assert_eq!(
        phrase("gh repo read-file README.md -R owner/repo -o out.md"),
        "save README.md of owner/repo to out.md"
    );
    assert_eq!(
        files("gh repo read-file README.md -o out.md").written,
        ["/repo/out.md"]
    );
    assert_eq!(
        phrase("gh repo deploy-key add key.pub -R owner/repo -w -t ci"),
        "add the deploy key key.pub in owner/repo (with write access, title `ci`)"
    );
    assert_eq!(
        files("gh repo deploy-key add key.pub").read,
        ["/repo/key.pub"]
    );
    assert_eq!(
        phrase("gh repo deploy-key ls -R owner/repo"),
        "list the deploy keys in owner/repo"
    );
    assert_eq!(
        phrase("gh repo deploy-key delete 42"),
        "delete the deploy key 42"
    );
}

#[test]
fn api() {
    assert_eq!(
        phrase("gh api repos/owner/repo/pulls"),
        "call the GitHub API: GET repos/owner/repo/pulls"
    );
    assert_eq!(short("gh api repos/owner/repo/pulls"), "gh api");
    assert_eq!(category("gh api user"), Some(Category::Fetch));
    assert!(outputs("gh api user").contains(&Target::Stdout));
    assert_eq!(
        phrase("gh api 'repos/{owner}/{repo}/pulls' --paginate --jq '.[].number'"),
        "call the GitHub API: GET repos/{owner}/{repo}/pulls (all pages, filtered with `.[].number`)"
    );
    assert_eq!(
        phrase("gh api repos/owner/repo/issues -f title=Bug -F body=@issue.md"),
        "call the GitHub API: POST repos/owner/repo/issues (fields title and body)"
    );
    assert_eq!(
        files("gh api repos/owner/repo/issues -f title=Bug -F body=@issue.md").read,
        ["/repo/issue.md"]
    );
    assert_eq!(
        phrase("gh api -X DELETE repos/owner/repo/git/refs/tags/v1"),
        "call the GitHub API: DELETE repos/owner/repo/git/refs/tags/v1"
    );
    assert_eq!(
        phrase("gh api --method get search/issues -f q=bug"),
        "call the GitHub API: GET search/issues (fields q)"
    );
    assert_eq!(
        phrase("gh api repos/owner/repo/contents/x --input payload.json -X PUT"),
        "call the GitHub API: PUT repos/owner/repo/contents/x (body from payload.json)"
    );
    assert_eq!(
        files("gh api repos/owner/repo/contents/x --input payload.json").read,
        ["/repo/payload.json"]
    );
    assert_eq!(
        phrase("gh api repos/owner/repo/dispatches --input -"),
        "call the GitHub API: POST repos/owner/repo/dispatches (body from stdin)"
    );
    assert_eq!(
        phrase("gh api -H 'Accept: application/vnd.github.raw' repos/owner/repo/readme"),
        "call the GitHub API: GET repos/owner/repo/readme"
    );
    assert_eq!(
        phrase("gh api graphql -f query='query { viewer { login } }'"),
        "query the GitHub GraphQL API: `query { viewer { login } }`"
    );
    assert_eq!(
        phrase("gh api graphql -f query='mutation { x }'"),
        "send a GraphQL mutation to the GitHub API: `mutation { x }`"
    );
    assert_eq!(
        phrase("gh api user --silent"),
        "call the GitHub API: GET user (without printing the response)"
    );
    assert!(!outputs("gh api user --silent").contains(&Target::Stdout));
    assert_eq!(phrase("gh api"), "call the GitHub API");
}

#[test]
fn workflows_and_auth() {
    assert_eq!(
        phrase("gh workflow run release.yml -R owner/repo --ref main"),
        "start the workflow release.yml in owner/repo on main"
    );
    assert_eq!(category("gh workflow run ci.yml"), Some(Category::Fetch));
    assert_eq!(
        phrase("gh workflow run ci.yml -f level=debug -F n=2"),
        "start the workflow ci.yml (inputs level and n)"
    );
    assert_eq!(
        phrase("gh workflow list --all"),
        "list the workflows (including disabled ones)"
    );
    assert_eq!(
        phrase("gh workflow view ci.yml --yaml"),
        "show the YAML of workflow ci.yml"
    );
    assert_eq!(
        phrase("gh workflow disable ci.yml"),
        "disable the workflow ci.yml"
    );
    assert_eq!(phrase("gh auth status"), "show the GitHub login status");
    assert_eq!(category("gh auth status"), Some(Category::Print));
    assert_eq!(phrase("gh auth token"), "print the GitHub token");
    assert_eq!(category("gh auth token"), Some(Category::Print));
    assert_eq!(phrase("gh auth login"), "log in to GitHub");
    assert_eq!(
        phrase("gh auth login --with-token < token.txt"),
        "log in to GitHub (token from token.txt)"
    );
    assert_eq!(
        files("gh auth login --with-token < token.txt").read,
        ["/repo/token.txt"]
    );
    assert_eq!(
        phrase("echo $T | gh auth login --with-token"),
        "log in to GitHub (token from the input)"
    );
    assert_eq!(phrase("gh auth logout"), "log out of GitHub");
    assert_eq!(
        phrase("gh auth setup-git"),
        "set up git to use the GitHub login"
    );
    assert_eq!(category("gh auth setup-git"), Some(Category::Edit));
    assert_eq!(
        phrase("gh auth refresh -s read:project"),
        "refresh the GitHub login (adding scopes read:project)"
    );
}

#[test]
fn search() {
    assert_eq!(
        phrase("gh search issues 'broken pipe' --repo owner/repo --limit 10"),
        "search issues in owner/repo for `broken pipe` (up to 10 results)"
    );
    assert_eq!(category("gh search issues x"), Some(Category::Fetch));
    assert_eq!(
        phrase("gh search prs --owner org --state open"),
        "search open pull requests of org"
    );
    assert_eq!(
        phrase("gh search code foo -R owner/repo --json path"),
        "search code in owner/repo for `foo` (fields `path`)"
    );
    assert_eq!(
        phrase("gh search repos mcp evals --language rust"),
        "search repositories on GitHub for `mcp evals` (language rust)"
    );
    assert_eq!(
        phrase("gh search issues x --include-prs"),
        "search issues and pull requests on GitHub for `x`"
    );
}

#[test]
fn secrets_variables_labels() {
    assert_eq!(
        phrase("gh secret list -R owner/repo"),
        "list the secrets in owner/repo"
    );
    assert_eq!(
        phrase("gh secret set TOKEN -R owner/repo"),
        "set the secret TOKEN in owner/repo"
    );
    assert_eq!(category("gh secret set TOKEN"), Some(Category::Fetch));
    assert_eq!(
        phrase("printf x | gh secret set TOKEN"),
        "set the secret TOKEN (value from the input)"
    );
    assert_eq!(phrase("gh secret set -f .env"), "set the secrets from .env");
    assert_eq!(files("gh secret set -f .env").read, ["/repo/.env"]);
    assert_eq!(
        phrase("gh secret set TOKEN --org team -v all"),
        "set the secret TOKEN of organization team"
    );
    assert_eq!(phrase("gh secret delete TOKEN"), "delete the secret TOKEN");
    assert_eq!(phrase("gh secret remove TOKEN"), "delete the secret TOKEN");
    assert_eq!(
        phrase("gh variable get NAME -e prod"),
        "print the variable NAME of environment prod"
    );
    assert_eq!(
        phrase("gh variable set NAME --body x"),
        "set the variable NAME"
    );
    assert_eq!(phrase("gh variable list"), "list the variables");
    assert_eq!(
        phrase("gh label create bug --color FF0000"),
        "create the label bug"
    );
    assert_eq!(phrase("gh label list"), "list the labels");
    assert_eq!(phrase("gh label delete bug --yes"), "delete the label bug");
}

#[test]
fn gists_browse_status_cache_extensions() {
    assert_eq!(
        phrase("gh gist create notes.md --public"),
        "create a gist from notes.md (public)"
    );
    assert_eq!(files("gh gist create notes.md").read, ["/repo/notes.md"]);
    assert_eq!(phrase("gh gist view abc123"), "show gist abc123");
    assert_eq!(phrase("gh gist delete abc123 --yes"), "delete gist abc123");
    assert_eq!(phrase("gh gist list"), "list your gists");
    assert_eq!(phrase("gh browse"), "open the repository in the browser");
    assert_eq!(category("gh browse"), Some(Category::Other));
    assert_eq!(
        phrase("gh browse 12"),
        "open issue or pull request 12 in the browser"
    );
    assert_eq!(
        phrase("gh browse src/main.rs:12 -R owner/repo"),
        "open src/main.rs:12 of owner/repo in the browser"
    );
    assert_eq!(phrase("gh browse -n"), "print the URL of the repository");
    assert_eq!(category("gh browse -n"), Some(Category::Print));
    assert_eq!(
        phrase("gh browse --actions"),
        "open the Actions page of the repository in the browser"
    );
    // `-c` takes a value only after `=`.
    assert_eq!(
        phrase("gh browse -c main.go"),
        "open main.go at the last commit in the browser"
    );
    assert_eq!(
        phrase("gh status"),
        "show your issues, pull requests and notifications"
    );
    assert_eq!(phrase("gh cache list"), "list the Actions caches");
    assert_eq!(phrase("gh cache delete --all"), "delete all Actions caches");
    assert_eq!(
        phrase("gh cache delete key1"),
        "delete the Actions cache key1"
    );
    assert_eq!(
        phrase("gh extension list"),
        "list the installed gh extensions"
    );
    assert_eq!(
        phrase("gh ext install owner/gh-dash"),
        "install the gh extension owner/gh-dash"
    );
    assert_eq!(
        phrase("gh extension remove dash"),
        "remove the gh extension dash"
    );
    assert_eq!(
        phrase("gh extension upgrade --all"),
        "upgrade all gh extensions"
    );
    assert_eq!(
        phrase("gh extension upgrade --all --dry-run"),
        "check for updates of all gh extensions"
    );
    assert_eq!(
        category("gh extension upgrade --all --dry-run"),
        Some(Category::Other)
    );
}

/// Any argv survives: no operands, options only, a trailing `--`, `--opt=value`,
/// a value option at the end.
#[test]
fn odd_argv_survives() {
    let subs = [
        "api",
        "browse",
        "status",
        "pr view",
        "pr list",
        "pr create",
        "pr merge",
        "pr checks",
        "pr diff",
        "pr checkout",
        "pr comment",
        "pr review",
        "pr edit",
        "pr close",
        "pr reopen",
        "pr ready",
        "pr status",
        "pr update-branch",
        "pr revert",
        "pr lock",
        "run list",
        "run view",
        "run watch",
        "run rerun",
        "run cancel",
        "run delete",
        "run download",
        "issue view",
        "issue list",
        "issue create",
        "issue comment",
        "issue close",
        "issue reopen",
        "issue edit",
        "issue delete",
        "issue transfer",
        "issue develop",
        "issue status",
        "issue pin",
        "issue lock",
        "release view",
        "release list",
        "release create",
        "release download",
        "release upload",
        "release delete",
        "release delete-asset",
        "release edit",
        "release verify",
        "release verify-asset",
        "repo view",
        "repo clone",
        "repo create",
        "repo list",
        "repo edit",
        "repo fork",
        "repo set-default",
        "repo archive",
        "repo unarchive",
        "repo delete",
        "repo rename",
        "repo deploy-key",
        "repo deploy-key add",
        "repo deploy-key list",
        "repo sync",
        "repo read-file",
        "repo read-dir",
        "workflow list",
        "workflow view",
        "workflow run",
        "workflow enable",
        "workflow disable",
        "auth status",
        "auth token",
        "auth login",
        "auth logout",
        "auth refresh",
        "auth switch",
        "auth setup-git",
        "search issues",
        "search prs",
        "search code",
        "search repos",
        "search commits",
        "secret list",
        "secret set",
        "secret delete",
        "variable list",
        "variable get",
        "variable set",
        "variable delete",
        "label list",
        "label create",
        "label edit",
        "label delete",
        "label clone",
        "gist list",
        "gist view",
        "gist create",
        "gist edit",
        "gist delete",
        "gist clone",
        "gist rename",
        "cache list",
        "cache delete",
        "extension list",
        "extension install",
        "extension remove",
        "extension upgrade",
        "extension search",
        "extension browse",
        "extension create",
    ];
    let tails = [
        "",
        " --",
        " -- --",
        " -R",
        " --repo=",
        " --json",
        " -L",
        " -L=",
        " -X",
        " --input",
        " -f",
        " -F",
        " -p",
        " -D",
        " -O",
        " -t",
        " --web=false",
        " --draft=false",
        " -",
        " ''",
        " https://github.com/",
        " https://github.com/o/r/pull/",
    ];
    for s in subs {
        for t in tails {
            let cmd = format!("gh {s}{t}");
            let flow = shlens::parse(&cmd);
            let _ = (flow.steps(), flow.render(), flow.files(), flow.summary());
        }
    }
}

/// Review findings (Gemini 4 Neon, 2026-12-15): options are read the way gh (pflag)
/// reads them, once, before anything looks at them.
#[test]
fn help_only_where_gh_reads_the_flag() {
    // The value of an option, not a help request.
    assert_eq!(
        phrase("gh pr comment 12 --body --help"),
        "comment on pull request 12: `--help`"
    );
    assert_eq!(
        category("gh pr comment 12 --body --help"),
        Some(Category::Fetch)
    );
    assert_eq!(
        phrase("gh issue create -t --help -b x"),
        "create an issue: `--help`"
    );
    assert_eq!(
        phrase("gh pr merge 12 --squash -b --help"),
        "merge pull request 12 (squash)"
    );
    assert_eq!(phrase("gh secret set KEY -b --help"), "set the secret KEY");
    assert_eq!(
        phrase("gh api repos/o/r/issues -f x=--help"),
        "call the GitHub API: POST repos/o/r/issues (fields x)"
    );
    // `-h` is help where the subcommand has no `-h` of its own (pflag), also in a cluster.
    assert_eq!(phrase("gh pr view 12 -h"), "show help for gh pr view");
    assert_eq!(phrase("gh pr merge 12 -sh"), "show help for gh pr merge");
    assert_eq!(phrase("gh pr -h"), "show help for gh pr");
    assert_eq!(phrase("gh pr view --help=false 12"), "show pull request 12");
}

#[test]
fn graphql_is_a_query_only_when_the_text_says_so() {
    assert_eq!(
        phrase("gh api graphql --input q.json"),
        "send a GraphQL request to the GitHub API (body from q.json)"
    );
    assert_eq!(
        phrase("gh api graphql -F query=@m.graphql"),
        "send a GraphQL request to the GitHub API (query from m.graphql)"
    );
    assert_eq!(
        files("gh api graphql -F query=@m.graphql").read,
        ["/repo/m.graphql"]
    );
    assert_eq!(
        phrase("gh api graphql -f query='# close it\nmutation { x }'"),
        "send a GraphQL mutation to the GitHub API: `mutation { x }`"
    );
    // The last `query` wins, and `-F` fields are applied after `-f` ones.
    assert_eq!(
        phrase("gh api graphql -f query='{ viewer { login } }' -f query='mutation { x }'"),
        "send a GraphQL mutation to the GitHub API: `mutation { x }`"
    );
    assert_eq!(
        phrase("gh api graphql -F query='mutation { x }' -f query='{ a }'"),
        "send a GraphQL mutation to the GitHub API: `mutation { x }`"
    );
    assert_eq!(
        phrase("gh api graphql -f query='# only a comment'"),
        "send a GraphQL request to the GitHub API"
    );
    assert_eq!(
        phrase("gh api graphql -f query=\"$Q\""),
        "send a GraphQL request to the GitHub API"
    );
    assert_eq!(
        phrase("gh api graphql -f query='{ a { mutation } }'"),
        "send a GraphQL request to the GitHub API: `{ a { mutation } }`"
    );
    assert_eq!(
        phrase("gh api graphql -f query='fragment f on User { login } query { viewer { ...f } }'"),
        "query the GitHub GraphQL API: `fragment f on User { login } query { viewer { .…`"
    );
}

#[test]
fn switches_read_like_pflag_booleans() {
    for off in ["0", "f", "F", "false", "False", "FALSE"] {
        assert_eq!(
            phrase(&format!("gh pr create --dry-run={off} -t Ship")),
            "create a pull request: `Ship`"
        );
        assert_eq!(
            phrase(&format!("gh release edit v1 --draft={off}")),
            "publish release v1"
        );
    }
    assert_eq!(
        category("gh pr create --dry-run=0 -t Ship"),
        Some(Category::Fetch)
    );
    assert_eq!(
        phrase("gh pr create -w=false -t x"),
        "create a pull request: `x`"
    );
    assert_eq!(
        phrase("gh pr view 12 --web=T"),
        "open pull request 12 in the browser"
    );
    assert_eq!(
        phrase("gh secret set T -b v --no-store=0"),
        "set the secret T"
    );
    assert_eq!(
        phrase("gh issue develop 12 --list=0"),
        "create a branch for issue 12"
    );
    assert_eq!(
        phrase("gh pr merge 12 --disable-auto=0"),
        "merge pull request 12"
    );
    assert_eq!(
        phrase("gh repo edit --enable-wiki=0"),
        "change the settings of the current repository (disable wiki)"
    );
}

#[test]
fn an_option_value_is_never_split() {
    assert_eq!(
        phrase("gh pr close -c -c=12 99"),
        "close pull request 99 (comment `-c=12`)"
    );
    assert_eq!(phrase("gh secret set -b -b=FOO BAR"), "set the secret BAR");
    assert_eq!(
        phrase("gh repo deploy-key add -t=ci key.pub"),
        "add the deploy key key.pub (title `ci`)"
    );
}

#[test]
fn files_read_by_fields() {
    // `-f` sends the text as it is; only `-F` reads `@file` (`@-`: stdin).
    assert!(
        files("gh api repos/o/r/issues -f body=@octocat")
            .read
            .is_empty()
    );
    assert!(!inputs("echo x | gh api repos/o/r/issues -f body=@-").contains(&Target::Stdin));
    assert!(
        files("gh api repos/o/r/issues -F body='ref=@main'")
            .read
            .is_empty()
    );
    assert!(inputs("echo x | gh api repos/o/r/issues -F body=@-").contains(&Target::Stdin));
    assert_eq!(
        files("gh workflow run deploy.yml -F payload=@data.json").read,
        ["/repo/data.json"]
    );
    // `gh gist edit ID [FILE]`: FILE is the new content (`-` stdin); `-f` picks the file
    // in the gist; `-a NAME` reads NAME unless FILE is given.
    assert_eq!(
        phrase("gh gist edit abc -f config.json local.json"),
        "edit gist abc with the text of local.json (file config.json)"
    );
    assert_eq!(
        files("gh gist edit abc -f config.json local.json").read,
        ["/repo/local.json"]
    );
    assert_eq!(files("gh gist edit abc -a new.txt").read, ["/repo/new.txt"]);
    assert_eq!(
        files("gh gist edit abc -a new.txt src.txt").read,
        ["/repo/src.txt"]
    );
    assert!(inputs("echo x | gh gist edit abc -").contains(&Target::Stdin));
}

#[test]
fn browse_commit_and_branch() {
    assert_eq!(
        phrase("gh browse src/main.rs -c=abc1234"),
        "open src/main.rs at commit abc1234 in the browser"
    );
    assert_eq!(
        phrase("gh browse -b main"),
        "open the repository on branch main in the browser"
    );
    assert_eq!(
        phrase("gh browse -c"),
        "open the repository at the last commit in the browser"
    );
}

#[test]
fn stdin_before_a_heredoc() {
    let notes = "gh release create v1 -F - <<'EOF'\nnotes\nEOF";
    assert_eq!(phrase(notes), "publish release v1 (notes from the input)");
    assert!(inputs(notes).contains(&Target::Stdin));
    let env = "gh secret set -f - <<'EOF'\nA=1\nEOF";
    assert_eq!(phrase(env), "set the secrets from the input");
    assert!(inputs(env).contains(&Target::Stdin));
}
