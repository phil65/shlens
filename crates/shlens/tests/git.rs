//! `git` subcommands: phrase, short form, category and the files they touch.

use shlens::{Category, Target};

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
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

fn urls(ts: &[Target]) -> Vec<String> {
    ts.iter()
        .filter_map(|t| match t {
            Target::Url { url } => Some(url.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn unknown_subcommands_stay_unknown() {
    assert_eq!(phrase("git frobnicate --x"), "run `git frobnicate --x`");
    assert_eq!(category("git frobnicate"), None);
    assert_eq!(category("git"), None);
    assert_eq!(category("git -C repo"), None);
    assert_eq!(category("git mktag"), None);
}

#[test]
fn global_options_come_before_the_subcommand() {
    assert_eq!(phrase("git --no-pager log -1"), "show the last commit");
    assert_eq!(
        phrase("git -c core.pager=cat diff"),
        "show unstaged changes"
    );
    assert_eq!(
        phrase("git --git-dir=.git --work-tree=. status"),
        "show the working tree status"
    );
    assert_eq!(
        phrase("git --git-dir .git --work-tree . status"),
        "show the working tree status"
    );
    assert_eq!(phrase("git --version"), "print the git version");
    assert_eq!(category("git --version"), Some(Category::Print));
}

#[test]
fn dash_c_runs_in_another_folder() {
    assert_eq!(
        phrase("git -C repo status"),
        "show the working tree status, in repo"
    );
    assert_eq!(short("git -C repo status"), "git status");
    assert_eq!(
        phrase("git -C a -C b log -1"),
        "show the last commit, in a/b"
    );
    assert_eq!(files("git -C sub add a.txt").read, ["/repo/sub/a.txt"]);
    assert_eq!(files("cd x && git -C ../y rm f").deleted, ["/repo/y/f"]);
    // A redirect is opened by the shell, not by git.
    assert_eq!(files("git -C sub log > out.txt").written, ["/repo/out.txt"]);
    assert_eq!(
        phrase("git -C repo init"),
        "create a git repository in repo"
    );
}

#[test]
fn status() {
    assert_eq!(phrase("git status"), "show the working tree status");
    assert_eq!(short("git status --short"), "git status");
    assert_eq!(category("git status"), Some(Category::Read));
    assert_eq!(
        phrase("git status --short"),
        "show the working tree status (short)"
    );
    assert_eq!(
        phrase("git status -sb"),
        "show the working tree status (short, with the branch)"
    );
    assert_eq!(
        phrase("git status --porcelain"),
        "show the working tree status (machine-readable)"
    );
    assert_eq!(
        phrase("git status src"),
        "show the working tree status of src"
    );
    assert_eq!(files("git status -- src").read, ["/repo/src"]);
    assert!(
        step("git status")
            .op
            .unwrap()
            .outputs
            .contains(&Target::Stdout)
    );
}

#[test]
fn log() {
    assert_eq!(phrase("git log"), "show the commit log");
    assert_eq!(short("git log --oneline -5"), "git log");
    assert_eq!(category("git log"), Some(Category::Read));
    assert_eq!(phrase("git log -1"), "show the last commit");
    assert_eq!(
        phrase("git log --oneline -1"),
        "show the last commit (one line)"
    );
    assert_eq!(
        phrase("git log --oneline -5"),
        "show the last 5 commits (one line each)"
    );
    assert_eq!(phrase("git log -n 3"), "show the last 3 commits");
    assert_eq!(phrase("git log -n3"), "show the last 3 commits");
    assert_eq!(phrase("git log --max-count=10"), "show the last 10 commits");
    assert_eq!(
        phrase("git log --oneline main..feature"),
        "show commits on feature not on main (one line each)"
    );
    assert_eq!(
        phrase("git log origin/main.."),
        "show commits on HEAD not on origin/main"
    );
    assert_eq!(
        phrase("git log -3 origin/main"),
        "show the last 3 commits of origin/main"
    );
    assert_eq!(
        phrase("git log --oneline -- src/lib.rs"),
        "show the commit log of src/lib.rs (one line each)"
    );
    assert_eq!(files("git log -- src/lib.rs").read, ["/repo/src/lib.rs"]);
    assert_eq!(
        phrase("git log --grep fix --author alice"),
        "show commits by alice with messages matching `fix`"
    );
    assert_eq!(
        phrase("git log --stat -2"),
        "show the last 2 commits (with changed files)"
    );
    assert_eq!(
        phrase("git log -p -1 -- a.rs"),
        "show the last commit of a.rs (with changes)"
    );
    assert_eq!(
        phrase("git log --format=%H -1"),
        "show the last commit (custom format)"
    );
}

#[test]
fn diff() {
    assert_eq!(phrase("git diff"), "show unstaged changes");
    assert_eq!(short("git diff --stat"), "git diff");
    assert_eq!(category("git diff"), Some(Category::Compare));
    assert_eq!(phrase("git diff --cached"), "show staged changes");
    assert_eq!(phrase("git diff --staged"), "show staged changes");
    assert_eq!(phrase("git diff --stat"), "summarize unstaged changes");
    assert_eq!(
        phrase("git diff --name-only"),
        "list the files with unstaged changes"
    );
    assert_eq!(phrase("git diff --quiet"), "check for unstaged changes");
    assert_eq!(phrase("git diff HEAD"), "show uncommitted changes");
    assert_eq!(phrase("git diff HEAD~1"), "show changes since HEAD~1");
    assert_eq!(
        phrase("git diff main..feature"),
        "show changes between main and feature"
    );
    assert_eq!(
        phrase("git diff abc1234 def5678"),
        "show changes between abc1234 and def5678"
    );
    assert_eq!(
        phrase("git diff main...feature"),
        "show changes on feature since it branched from main"
    );
    assert_eq!(
        phrase("git diff -- src/lib.rs"),
        "show unstaged changes in src/lib.rs"
    );
    assert_eq!(
        phrase("git diff src/lib.rs"),
        "show unstaged changes in src/lib.rs"
    );
    assert_eq!(files("git diff src/lib.rs").read, ["/repo/src/lib.rs"]);
    assert_eq!(
        phrase("git diff --stat origin/main..HEAD -- src"),
        "summarize changes between origin/main and HEAD in src"
    );
    assert_eq!(phrase("git diff main"), "show changes for main");
    assert!(files("git diff main").read.is_empty());
    assert_eq!(
        phrase("git diff --no-index a.txt b.txt"),
        "compare a.txt and b.txt"
    );
    assert_eq!(
        files("git diff --no-index a.txt b.txt").read,
        ["/repo/a.txt", "/repo/b.txt"]
    );
}

#[test]
fn show() {
    assert_eq!(phrase("git show"), "show the last commit");
    assert_eq!(category("git show"), Some(Category::Read));
    assert_eq!(phrase("git show abc1234"), "show commit abc1234");
    assert_eq!(
        phrase("git show --stat HEAD"),
        "show the last commit (with changed files)"
    );
    assert_eq!(
        phrase("git show -s --format=%s HEAD~2"),
        "show commit HEAD~2 (without the diff)"
    );
    assert_eq!(phrase("git show HEAD:src/a.py"), "show src/a.py at HEAD");
    assert_eq!(phrase("git show :a.txt"), "show the staged a.txt");
    // A file in a commit is not the file on disk.
    assert!(files("git show HEAD:src/a.py").read.is_empty());
    assert_eq!(
        phrase("git show abc1234 -- src/a.py"),
        "show commit abc1234 in src/a.py"
    );
}

#[test]
fn add() {
    assert_eq!(phrase("git add a.txt b.txt"), "stage a.txt and b.txt");
    assert_eq!(short("git add a.txt"), "git add");
    assert_eq!(category("git add a.txt"), Some(Category::Edit));
    assert_eq!(files("git add a.txt").read, ["/repo/a.txt"]);
    assert_eq!(phrase("git add -A"), "stage all changes");
    assert_eq!(phrase("git add --all"), "stage all changes");
    assert_eq!(
        phrase("git add ."),
        "stage all changes in the current folder"
    );
    assert_eq!(phrase("git add -u"), "stage changes to tracked files");
    assert_eq!(phrase("git add -- a.txt"), "stage a.txt");
    assert_eq!(
        phrase("git add -p a.rs"),
        "stage parts of a.rs interactively"
    );
    assert_eq!(phrase("git add -N a.rs"), "record that a.rs will be added");
    assert_eq!(
        phrase("git add -f build.log"),
        "stage build.log (even if ignored)"
    );
}

#[test]
fn commit() {
    assert_eq!(
        phrase("git commit -m 'fix typo'"),
        "commit staged changes: `fix typo`"
    );
    assert_eq!(short("git commit -m x"), "git commit");
    assert_eq!(category("git commit -m x"), Some(Category::Edit));
    assert_eq!(phrase("git commit"), "commit staged changes");
    assert_eq!(
        phrase("git commit -qam 'wip'"),
        "commit all changes to tracked files: `wip`"
    );
    assert_eq!(
        phrase("git commit -a -m wip"),
        "commit all changes to tracked files: `wip`"
    );
    assert_eq!(
        phrase("git commit --amend --no-edit"),
        "amend the last commit (keeping its message)"
    );
    assert_eq!(
        phrase("git commit --amend -m 'better'"),
        "amend the last commit: `better`"
    );
    assert_eq!(
        phrase("git commit -F msg.txt"),
        "commit staged changes with the message in msg.txt"
    );
    assert_eq!(files("git commit -F msg.txt").read, ["/repo/msg.txt"]);
    assert_eq!(
        phrase("git commit -F -"),
        "commit staged changes with the message from stdin"
    );
    assert_eq!(
        shlens::parse("cat msg.txt | git commit -F -").steps()[1].phrase,
        "commit staged changes with the message from the input"
    );
    assert_eq!(
        phrase("git commit -F - <<'EOF'\nfeat: add x\n\nbody\nEOF"),
        "commit staged changes: `feat: add x …`"
    );
    assert_eq!(
        phrase("git commit -m \"$(cat <<'EOF'\nfeat: add y\n\nbody\nEOF\n)\""),
        "commit staged changes: `feat: add y …`"
    );
    assert_eq!(
        phrase("git commit -m x a.rs b.rs"),
        "commit changes to a.rs and b.rs: `x`"
    );
    assert_eq!(
        phrase("git commit --no-verify -m x"),
        "commit staged changes: `x` (skipping hooks)"
    );
    assert_eq!(
        phrase("git commit --allow-empty -m x"),
        "create an empty commit: `x`"
    );
    assert_eq!(
        phrase("git commit --fixup abc1234"),
        "commit staged changes as a fixup for abc1234"
    );
}

#[test]
fn push_pull_fetch_are_network_operations() {
    assert_eq!(phrase("git push"), "push the current branch");
    assert_eq!(short("git push origin main"), "git push");
    assert_eq!(category("git push"), Some(Category::Send));
    assert_eq!(
        phrase("git push origin"),
        "push the current branch to origin"
    );
    assert_eq!(phrase("git push origin main"), "push main to origin");
    assert_eq!(
        phrase("git push -u origin feature"),
        "push feature to origin (and track it)"
    );
    assert_eq!(
        phrase("git push origin HEAD:main"),
        "push HEAD to main on origin"
    );
    assert_eq!(
        phrase("git push --force-with-lease origin main"),
        "force-push main to origin (only if unchanged there)"
    );
    assert_eq!(
        phrase("git push -f origin main"),
        "force-push main to origin"
    );
    assert_eq!(phrase("git push origin +main"), "force-push main to origin");
    assert_eq!(phrase("git push --tags"), "push all tags");
    assert_eq!(phrase("git push origin --tags"), "push all tags to origin");
    assert_eq!(phrase("git push origin v1.0"), "push v1.0 to origin");
    assert_eq!(
        phrase("git push origin --delete feature"),
        "delete feature on origin"
    );
    assert_eq!(
        phrase("git push origin :feature"),
        "delete feature on origin"
    );
    assert_eq!(
        phrase("git push origin main v1.0"),
        "push main and v1.0 to origin"
    );
    let o = step("git push https://example.com/x.git main").op.unwrap();
    assert_eq!(urls(&o.outputs), ["https://example.com/x.git"]);
    assert!(urls(&step("git push origin main").op.unwrap().outputs).is_empty());

    assert_eq!(phrase("git pull"), "pull changes into the current branch");
    assert_eq!(category("git pull"), Some(Category::Fetch));
    assert_eq!(phrase("git pull origin"), "pull changes from origin");
    assert_eq!(phrase("git pull origin main"), "pull main from origin");
    assert_eq!(
        phrase("git pull --ff-only"),
        "pull changes into the current branch (fast-forward only)"
    );
    assert_eq!(
        phrase("git pull --rebase origin main"),
        "pull main from origin (rebasing local commits)"
    );

    assert_eq!(phrase("git fetch"), "fetch changes from the remote");
    assert_eq!(category("git fetch"), Some(Category::Fetch));
    assert_eq!(phrase("git fetch origin"), "fetch changes from origin");
    assert_eq!(phrase("git fetch -q origin main"), "fetch main from origin");
    assert_eq!(phrase("git fetch --all"), "fetch changes from all remotes");
    assert_eq!(
        phrase("git fetch origin --tags --prune"),
        "fetch changes from origin (with tags, pruning deleted branches)"
    );
    let o = step("git fetch https://example.com/x.git").op.unwrap();
    assert_eq!(urls(&o.inputs), ["https://example.com/x.git"]);
}

#[test]
fn clone() {
    let url = "https://example.com/team/tool.git";
    assert_eq!(
        phrase(&format!("git clone {url}")),
        format!("clone {url} into tool")
    );
    assert_eq!(short(&format!("git clone {url}")), "git clone");
    assert_eq!(category(&format!("git clone {url}")), Some(Category::Fetch));
    assert_eq!(files(&format!("git clone {url}")).written, ["/repo/tool"]);
    let o = step(&format!("git clone {url} dir")).op.unwrap();
    assert_eq!(urls(&o.inputs), [url]);
    assert_eq!(
        phrase(&format!("git clone {url} dir")),
        format!("clone {url} into dir")
    );
    assert_eq!(
        phrase(&format!("git clone --depth 1 -b dev {url} dir")),
        format!("clone {url} into dir (branch dev, only the last commit)")
    );
    assert_eq!(
        phrase("git clone git@example.com:team/tool.git"),
        "clone git@example.com:team/tool.git into tool"
    );
    assert_eq!(phrase("git clone ../src copy"), "clone ../src into copy");
    assert_eq!(files("git clone ../src copy").read, ["/src"]);
    assert_eq!(files("git clone ../src copy").written, ["/repo/copy"]);
    // The folder name comes from a URL only known at runtime: no target.
    assert_eq!(phrase("git clone \"$URL\""), "clone $URL");
    assert!(files("git clone \"$URL\"").written.is_empty());
}

#[test]
fn checkout_switch_restore() {
    assert_eq!(phrase("git checkout main"), "switch to main");
    assert_eq!(short("git checkout main"), "git checkout");
    assert_eq!(category("git checkout main"), Some(Category::Navigate));
    assert_eq!(phrase("git checkout -"), "switch to the previous branch");
    assert_eq!(
        phrase("git checkout -b feature"),
        "create the branch feature and switch to it"
    );
    assert_eq!(category("git checkout -b feature"), Some(Category::Edit));
    assert_eq!(
        phrase("git checkout -b feature origin/main"),
        "create the branch feature from origin/main and switch to it"
    );
    assert_eq!(
        phrase("git checkout --detach origin/main"),
        "switch to origin/main (detached)"
    );
    assert_eq!(phrase("git checkout -- a.txt"), "discard changes to a.txt");
    assert_eq!(category("git checkout -- a.txt"), Some(Category::Edit));
    assert_eq!(files("git checkout -- a.txt").written, ["/repo/a.txt"]);
    assert_eq!(
        phrase("git checkout ."),
        "discard all changes in the current folder"
    );
    assert_eq!(
        phrase("git checkout src/a.py"),
        "discard changes to src/a.py"
    );
    assert_eq!(
        phrase("git checkout main -- a.txt"),
        "restore a.txt from main"
    );
    assert_eq!(files("git checkout main -- a.txt").written, ["/repo/a.txt"]);
    assert_eq!(
        phrase("git checkout HEAD~1 a.txt"),
        "restore a.txt from HEAD~1"
    );
    assert_eq!(
        phrase("git checkout --theirs a.txt"),
        "take their version of a.txt"
    );
    assert!(files("git checkout main").written.is_empty());

    assert_eq!(phrase("git switch main"), "switch to main");
    assert_eq!(category("git switch main"), Some(Category::Navigate));
    assert_eq!(
        phrase("git switch -c feature"),
        "create the branch feature and switch to it"
    );
    assert_eq!(phrase("git switch -"), "switch to the previous branch");
    assert_eq!(
        phrase("git switch --detach abc1234"),
        "switch to abc1234 (detached)"
    );

    assert_eq!(phrase("git restore a.txt"), "discard changes to a.txt");
    assert_eq!(category("git restore a.txt"), Some(Category::Edit));
    assert_eq!(files("git restore a.txt").written, ["/repo/a.txt"]);
    assert_eq!(phrase("git restore --staged a.txt"), "unstage a.txt");
    assert!(files("git restore --staged a.txt").written.is_empty());
    assert_eq!(
        phrase("git restore -SW a.txt"),
        "unstage and discard changes to a.txt"
    );
    assert_eq!(
        phrase("git restore --source=HEAD~1 a.txt"),
        "restore a.txt from HEAD~1"
    );
    assert_eq!(
        phrase("git restore ."),
        "discard all changes in the current folder"
    );
}

#[test]
fn branch() {
    assert_eq!(phrase("git branch"), "list branches");
    assert_eq!(short("git branch -a"), "git branch");
    assert_eq!(category("git branch"), Some(Category::Read));
    assert_eq!(phrase("git branch -a"), "list local and remote branches");
    assert_eq!(phrase("git branch -r"), "list remote branches");
    assert_eq!(
        phrase("git branch -vv"),
        "list branches (with their last commit)"
    );
    assert_eq!(
        phrase("git branch --contains abc1234"),
        "list branches containing abc1234"
    );
    assert_eq!(
        phrase("git branch --merged main"),
        "list branches merged into main"
    );
    assert_eq!(
        phrase("git branch --show-current"),
        "print the current branch"
    );
    assert_eq!(category("git branch --show-current"), Some(Category::Print));
    assert_eq!(phrase("git branch -d old"), "delete the branch old");
    assert_eq!(category("git branch -d old"), Some(Category::Delete));
    assert_eq!(
        phrase("git branch -D a b"),
        "delete the branches a and b (even if not merged)"
    );
    assert_eq!(phrase("git branch feature"), "create the branch feature");
    assert_eq!(category("git branch feature"), Some(Category::Edit));
    assert_eq!(
        phrase("git branch feature origin/main"),
        "create the branch feature at origin/main"
    );
    assert_eq!(
        phrase("git branch -m new"),
        "rename the current branch to new"
    );
    assert_eq!(
        phrase("git branch -m old new"),
        "rename the branch old to new"
    );
    assert_eq!(
        phrase("git branch -u origin/main"),
        "set the upstream of the current branch to origin/main"
    );
}

#[test]
fn merge_rebase_reset() {
    assert_eq!(
        phrase("git merge feature"),
        "merge feature into the current branch"
    );
    assert_eq!(short("git merge feature"), "git merge");
    assert_eq!(category("git merge feature"), Some(Category::Edit));
    assert_eq!(
        phrase("git merge --ff-only origin/main"),
        "merge origin/main into the current branch (fast-forward only)"
    );
    assert_eq!(
        phrase("git merge --no-ff -m 'merge it' feature"),
        "merge feature into the current branch (with a merge commit)"
    );
    assert_eq!(phrase("git merge --abort"), "abort the merge");

    assert_eq!(
        phrase("git rebase main"),
        "rebase the current branch onto main"
    );
    assert_eq!(category("git rebase main"), Some(Category::Edit));
    assert_eq!(
        phrase("git rebase -i HEAD~3"),
        "rebase the current branch onto HEAD~3 (interactively)"
    );
    assert_eq!(
        phrase("git rebase main feature"),
        "rebase feature onto main"
    );
    assert_eq!(
        phrase("git rebase --onto main old feature"),
        "rebase the commits of feature after old onto main"
    );
    assert_eq!(phrase("git rebase --continue"), "continue the rebase");
    assert_eq!(
        phrase("git rebase"),
        "rebase the current branch onto its upstream"
    );

    assert_eq!(phrase("git reset"), "unstage all changes");
    assert_eq!(short("git reset"), "git reset");
    assert_eq!(category("git reset"), Some(Category::Edit));
    assert_eq!(phrase("git reset a.txt"), "unstage a.txt");
    assert_eq!(phrase("git reset -- a.txt"), "unstage a.txt");
    assert_eq!(phrase("git reset HEAD a.txt"), "unstage a.txt");
    assert!(files("git reset a.txt").written.is_empty());
    assert_eq!(
        phrase("git reset --hard"),
        "discard all uncommitted changes"
    );
    assert_eq!(
        phrase("git reset --hard HEAD"),
        "discard all uncommitted changes"
    );
    assert_eq!(
        phrase("git reset --hard origin/main"),
        "reset the current branch to origin/main, discarding all uncommitted changes"
    );
    assert_eq!(
        phrase("git reset --hard HEAD~1"),
        "drop the last commit and all uncommitted changes"
    );
    assert_eq!(
        phrase("git reset --soft HEAD~1"),
        "undo the last commit, keeping its changes staged"
    );
    assert_eq!(
        phrase("git reset HEAD~3"),
        "undo the last 3 commits, keeping their changes"
    );
    assert_eq!(
        phrase("git reset HEAD^"),
        "undo the last commit, keeping its changes"
    );
    assert_eq!(
        phrase("git reset --soft main"),
        "reset the current branch to main, keeping the changes staged"
    );
    assert_eq!(
        phrase("git reset main"),
        "reset the current branch to main, keeping the changes"
    );
}

#[test]
fn stash() {
    assert_eq!(phrase("git stash"), "stash uncommitted changes");
    assert_eq!(short("git stash"), "git stash");
    assert_eq!(category("git stash"), Some(Category::Edit));
    assert_eq!(phrase("git stash push"), "stash uncommitted changes");
    assert_eq!(
        phrase("git stash -u"),
        "stash uncommitted changes, including untracked files"
    );
    assert_eq!(
        phrase("git stash push -m wip -- a.txt"),
        "stash changes to a.txt: `wip`"
    );
    assert_eq!(
        phrase("git stash pop"),
        "apply the latest stash and drop it"
    );
    assert_eq!(short("git stash pop"), "git stash pop");
    assert_eq!(
        phrase("git stash pop stash@{1}"),
        "apply stash@{1} and drop it"
    );
    assert_eq!(phrase("git stash apply"), "apply the latest stash");
    assert_eq!(phrase("git stash list"), "list stashes");
    assert_eq!(category("git stash list"), Some(Category::Read));
    assert_eq!(
        phrase("git stash show -p"),
        "show the changes in the latest stash"
    );
    assert_eq!(phrase("git stash drop"), "delete the latest stash");
    assert_eq!(category("git stash drop"), Some(Category::Delete));
    assert_eq!(phrase("git stash clear"), "delete all stashes");
    assert_eq!(category("git stash frobnicate"), None);
}

#[test]
fn tag_and_remote() {
    assert_eq!(phrase("git tag"), "list tags");
    assert_eq!(category("git tag"), Some(Category::Read));
    assert_eq!(phrase("git tag --sort=-v:refname"), "list tags");
    assert_eq!(phrase("git tag -l 'v1.*'"), "list tags matching `v1.*`");
    assert_eq!(
        phrase("git tag --points-at HEAD"),
        "list tags pointing at HEAD"
    );
    assert_eq!(phrase("git tag v1.0"), "create the tag v1.0");
    assert_eq!(category("git tag v1.0"), Some(Category::Edit));
    assert_eq!(
        phrase("git tag v1.0 abc1234"),
        "create the tag v1.0 at abc1234"
    );
    assert_eq!(
        phrase("git tag -a v1.0 -m 'release 1.0'"),
        "create the annotated tag v1.0: `release 1.0`"
    );
    assert_eq!(phrase("git tag -d v1.0"), "delete the tag v1.0");
    assert_eq!(category("git tag -d v1.0"), Some(Category::Delete));

    assert_eq!(phrase("git remote"), "list remotes");
    assert_eq!(phrase("git remote -v"), "list remotes (with their URLs)");
    assert_eq!(short("git remote -v"), "git remote");
    assert_eq!(
        phrase("git remote get-url origin"),
        "print the URL of origin"
    );
    assert_eq!(short("git remote get-url origin"), "git remote get-url");
    assert_eq!(
        phrase("git remote add upstream https://example.com/x.git"),
        "add the remote upstream (https://example.com/x.git)"
    );
    assert_eq!(
        phrase("git remote set-url origin https://example.com/y.git"),
        "set the URL of origin to https://example.com/y.git"
    );
    assert_eq!(phrase("git remote remove old"), "remove the remote old");
    assert_eq!(category("git remote remove old"), Some(Category::Delete));
}

#[test]
fn rm_and_mv_touch_files() {
    assert_eq!(phrase("git rm a.txt"), "delete a.txt and stop tracking it");
    assert_eq!(short("git rm a.txt"), "git rm");
    assert_eq!(category("git rm a.txt"), Some(Category::Delete));
    assert_eq!(files("git rm -q a.txt").deleted, ["/repo/a.txt"]);
    assert_eq!(
        phrase("git rm -r build"),
        "delete build (with everything inside) and stop tracking it"
    );
    assert_eq!(
        phrase("git rm --cached secrets.env"),
        "stop tracking secrets.env (keeping the file)"
    );
    assert!(files("git rm --cached secrets.env").deleted.is_empty());

    assert_eq!(phrase("git mv a.txt b.txt"), "rename a.txt to b.txt");
    assert_eq!(phrase("git mv a.txt docs/"), "move a.txt to docs/");
    assert_eq!(category("git mv a.txt b.txt"), Some(Category::Move));
    let f = files("git mv a.txt b.txt");
    assert_eq!(f.deleted, ["/repo/a.txt"]);
    assert_eq!(f.written, ["/repo/b.txt"]);
}

#[test]
fn repository_information() {
    assert_eq!(
        phrase("git rev-parse --show-toplevel"),
        "print the top folder of the repository"
    );
    assert_eq!(category("git rev-parse HEAD"), Some(Category::Print));
    assert_eq!(short("git rev-parse HEAD"), "git rev-parse");
    assert_eq!(
        phrase("git rev-parse --abbrev-ref HEAD"),
        "print the current branch"
    );
    assert_eq!(
        phrase("git rev-parse --short HEAD"),
        "print the short hash of the current commit"
    );
    assert_eq!(phrase("git rev-parse main"), "print the hash of main");
    assert_eq!(
        phrase("git rev-parse HEAD > sha.txt"),
        "write the hash of the current commit to sha.txt"
    );
    assert_eq!(phrase("git rev-parse --git-dir"), "print the git folder");

    assert_eq!(phrase("git ls-files"), "list tracked files");
    assert_eq!(category("git ls-files"), Some(Category::Find));
    assert_eq!(phrase("git ls-files src"), "list tracked files in src");
    assert_eq!(
        phrase("git ls-files '*.py'"),
        "list tracked files matching `*.py`"
    );
    assert!(files("git ls-files '*.py'").read.is_empty());
    assert_eq!(
        phrase("git ls-files --others --exclude-standard"),
        "list untracked files (not ignored)"
    );

    assert_eq!(
        phrase("git blame src/lib.rs"),
        "show who last changed each line of src/lib.rs"
    );
    assert_eq!(category("git blame a.rs"), Some(Category::Read));
    assert_eq!(files("git blame -L 10,20 a.rs").read, ["/repo/a.rs"]);
    assert_eq!(
        phrase("git blame -L 10,20 a.rs"),
        "show who last changed lines 10 to 20 of a.rs"
    );

    assert_eq!(
        phrase("git config user.name"),
        "print the config value user.name"
    );
    assert_eq!(
        category("git config --get user.name"),
        Some(Category::Print)
    );
    assert_eq!(
        phrase("git config --global user.name 'A B'"),
        "set the config value user.name to `A B` (global)"
    );
    assert_eq!(category("git config user.name x"), Some(Category::Edit));
    assert_eq!(phrase("git config --list"), "list the config");
    assert_eq!(
        phrase("git config --unset core.hooksPath"),
        "remove the config value core.hooksPath"
    );

    assert_eq!(
        phrase("git merge-base --is-ancestor a b"),
        "check whether a is an ancestor of b"
    );
    assert_eq!(
        phrase("git merge-base main HEAD"),
        "print the common ancestor of main and HEAD"
    );
    assert_eq!(
        phrase("git rev-list --count main..HEAD"),
        "count the commits on HEAD not on main"
    );
    assert_eq!(
        phrase("git describe --tags --abbrev=0"),
        "print the nearest tag of the current commit"
    );
    assert_eq!(phrase("git reflog -5"), "show the last 5 reflog entries");
    assert_eq!(
        phrase("git ls-remote --tags origin"),
        "list the tags of origin"
    );
    assert_eq!(category("git ls-remote origin"), Some(Category::Fetch));
    assert_eq!(
        phrase("git check-ignore -v a.log"),
        "check whether a.log is ignored"
    );
    assert_eq!(
        phrase("git cat-file -t abc1234"),
        "print the type of abc1234"
    );
    assert_eq!(
        phrase("git cherry -v origin/main"),
        "list the commits of the current branch not yet in origin/main"
    );
    assert_eq!(
        phrase("git ls-tree -r --name-only HEAD"),
        "list the files in HEAD"
    );
}

#[test]
fn grep() {
    assert_eq!(phrase("git grep foo"), "search tracked files for `foo`");
    assert_eq!(short("git grep foo"), "search for `foo`");
    assert_eq!(category("git grep foo"), Some(Category::Search));
    assert_eq!(phrase("git grep -n foo -- src"), "search src for `foo`");
    assert_eq!(files("git grep -n foo -- src").read, ["/repo/src"]);
    assert_eq!(
        phrase("git grep -n foo -- '*.rs'"),
        "search tracked `*.rs` files for `foo`"
    );
    assert!(files("git grep -n foo -- '*.rs'").read.is_empty());
    assert_eq!(
        phrase("git grep -i -e foo"),
        "search tracked files for `foo` (ignoring case)"
    );
    assert_eq!(
        phrase("git grep -l foo"),
        "search tracked files for `foo`, list matching files"
    );
    let o = step("git grep -iF foo").op.unwrap();
    assert!(matches!(
        o.details,
        Some(shlens::Details::Search {
            ignore_case: true,
            fixed: true,
            ..
        })
    ));
}

#[test]
fn worktree() {
    assert_eq!(
        phrase("git worktree add --detach ../wt origin/main"),
        "create a worktree at ../wt on origin/main (detached)"
    );
    assert_eq!(short("git worktree add ../wt"), "git worktree add");
    assert_eq!(category("git worktree add ../wt"), Some(Category::Write));
    assert_eq!(files("git worktree add ../wt").written, ["/wt"]);
    assert_eq!(
        phrase("git worktree add -b feature ../wt main"),
        "create a worktree at ../wt on the new branch feature from main"
    );
    assert_eq!(
        phrase("git worktree add ../wt"),
        "create a worktree at ../wt"
    );
    assert_eq!(
        phrase("git worktree remove --force ../wt"),
        "remove the worktree ../wt (even with changes)"
    );
    assert_eq!(
        category("git worktree remove ../wt"),
        Some(Category::Delete)
    );
    assert_eq!(files("git worktree remove ../wt").deleted, ["/wt"]);
    assert_eq!(phrase("git worktree list"), "list worktrees");
    assert_eq!(
        phrase("git worktree prune"),
        "clean up records of deleted worktrees"
    );
}

#[test]
fn other_subcommands() {
    assert_eq!(
        phrase("git cherry-pick abc1234"),
        "apply commit abc1234 to the current branch"
    );
    assert_eq!(category("git cherry-pick abc1234"), Some(Category::Edit));
    assert_eq!(
        phrase("git cherry-pick -n a1b2c3d e4f5a6b"),
        "apply commits a1b2c3d and e4f5a6b to the current branch (without committing)"
    );
    assert_eq!(phrase("git cherry-pick --abort"), "abort the cherry-pick");
    assert_eq!(
        phrase("git revert --no-edit abc1234"),
        "undo commit abc1234 with a new commit"
    );

    assert_eq!(
        phrase("git clean -fd"),
        "delete untracked files and folders in the current folder"
    );
    assert_eq!(category("git clean -fd"), Some(Category::Delete));
    let f = files("git clean -fdx build");
    assert_eq!(f.deleted_matching.len(), 1);
    assert_eq!(f.deleted_matching[0].resolved, "/repo/build");
    assert_eq!(
        phrase("git clean -n"),
        "list untracked files that would be deleted in the current folder"
    );

    assert_eq!(
        phrase("git init"),
        "create a git repository in the current folder"
    );
    assert_eq!(category("git init"), Some(Category::Write));
    assert_eq!(
        phrase("git init -b main proj"),
        "create a git repository in proj (first branch main)"
    );
    assert_eq!(files("git init proj").written, ["/repo/proj"]);

    assert_eq!(phrase("git apply fix.patch"), "apply the patch fix.patch");
    assert_eq!(category("git apply fix.patch"), Some(Category::Edit));
    assert_eq!(files("git apply fix.patch").read, ["/repo/fix.patch"]);
    assert_eq!(
        phrase("git apply --check fix.patch"),
        "check whether fix.patch applies"
    );
    assert_eq!(
        phrase("git apply -R fix.patch"),
        "reverse the patch fix.patch"
    );
    assert_eq!(
        shlens::parse("git diff | git apply").steps()[1].phrase,
        "apply the patch from the input"
    );

    assert_eq!(phrase("git bisect start"), "start a bisect");
    assert_eq!(phrase("git bisect bad"), "mark the current commit as bad");
    assert_eq!(phrase("git bisect good v1.0"), "mark v1.0 as good");
    assert_eq!(phrase("git bisect reset"), "end the bisect");
    assert_eq!(
        phrase("git bisect run ./test.sh"),
        "find the first bad commit by running `./test.sh`"
    );
}

/// Review findings (Gemini 4 Neon, 2026-12-15), checked against git 2.53.
#[test]
fn reset_patch_never_moves_head() {
    assert_eq!(
        phrase("git reset -p HEAD~1"),
        "unstage parts of changes interactively, taking them from HEAD~1"
    );
    assert_eq!(
        phrase("git reset -p"),
        "unstage parts of changes interactively"
    );
    assert_eq!(
        phrase("git reset --patch -- a.rs"),
        "unstage parts of a.rs interactively"
    );
    assert_eq!(category("git reset -p HEAD~1"), Some(Category::Edit));
}

#[test]
fn restore_staged_from_a_source() {
    assert_eq!(
        phrase("git restore --staged --source=main a.txt"),
        "stage the version of a.txt from main"
    );
    assert!(
        files("git restore --staged --source=main a.txt")
            .written
            .is_empty()
    );
    assert_eq!(
        phrase("git restore -SW -s HEAD~2 a.txt"),
        "restore a.txt from HEAD~2, staged and in the working tree"
    );
    assert_eq!(
        files("git restore -SW -s HEAD~2 a.txt").written,
        ["/repo/a.txt"]
    );
    assert_eq!(
        phrase("git restore --theirs a.txt"),
        "take their version of a.txt"
    );
    assert_eq!(
        phrase("git restore -p a.txt"),
        "discard parts of the changes to a.txt interactively"
    );
}

#[test]
fn checkout_modes_that_do_not_switch() {
    assert_eq!(
        phrase("git checkout --theirs Makefile"),
        "take their version of Makefile"
    );
    assert_eq!(
        files("git checkout --theirs Makefile").written,
        ["/repo/Makefile"]
    );
    assert_eq!(
        phrase("git checkout --ours Makefile README"),
        "take our version of Makefile and README"
    );
    assert_eq!(
        phrase("git checkout -p main"),
        "take parts of main interactively"
    );
    assert_eq!(category("git checkout -p main"), Some(Category::Edit));
    assert_eq!(
        phrase("git checkout -p"),
        "discard parts of changes interactively"
    );
    assert_eq!(
        phrase("git checkout -d abc1234"),
        "switch to abc1234 (detached)"
    );
}

#[test]
fn a_file_extension_wins_over_a_version() {
    assert_eq!(
        phrase("git checkout 0001-init.sql"),
        "discard changes to 0001-init.sql"
    );
    assert_eq!(
        phrase("git diff 2026-01-01-report.md"),
        "show unstaged changes in 2026-01-01-report.md"
    );
    assert_eq!(phrase("git reset 0001-init.sql"), "unstage 0001-init.sql");
    // Still versions.
    assert_eq!(phrase("git checkout v1.2.3"), "switch to v1.2.3");
    assert_eq!(phrase("git diff 1.0"), "show changes since 1.0");
}

#[test]
fn options_with_an_attached_value_only() {
    assert_eq!(
        phrase("git cherry --abbrev main feature"),
        "list the commits of feature not yet in main"
    );
    assert_eq!(
        phrase("git ls-tree --abbrev main src/"),
        "list the top-level files in main under src/"
    );
    assert_eq!(
        phrase("git format-patch --from HEAD~3"),
        "save the commits since HEAD~3 as patch files"
    );
    assert_eq!(
        phrase("git format-patch --from --stdout main..HEAD"),
        "print the commits on HEAD not on main as patches"
    );
    // git takes the next word as the commit, also when it looks like an option.
    assert_eq!(
        phrase("git branch --contains abc1234 -a"),
        "list local and remote branches containing abc1234"
    );
}

#[test]
fn shortlog_n_sorts() {
    assert_eq!(
        phrase("git shortlog -sn main..HEAD"),
        "summarize the commits on HEAD not on main by author"
    );
    assert_eq!(
        phrase("git shortlog -sn HEAD -- src/"),
        "summarize the commits of HEAD by author"
    );
}

#[test]
fn config_sections_and_url_matches() {
    assert_eq!(
        phrase("git config --remove-section branch.old"),
        "remove the config section branch.old"
    );
    assert_eq!(
        category("git config --remove-section branch.old"),
        Some(Category::Delete)
    );
    assert_eq!(
        phrase("git config --rename-section old new"),
        "rename the config section old to new"
    );
    assert_eq!(
        phrase("git config --get-urlmatch http https://example.com"),
        "print the config value http for https://example.com"
    );
    assert_eq!(
        category("git config --get-urlmatch http https://example.com"),
        Some(Category::Print)
    );
    assert_eq!(
        phrase("git config remove-section branch.old"),
        "remove the config section branch.old"
    );
    assert_eq!(
        phrase("git config --file cfg.ini core.x 1"),
        "set the config value core.x to `1` in cfg.ini"
    );
    assert_eq!(
        files("git config --file cfg.ini core.x 1").written,
        ["/repo/cfg.ini"]
    );
    assert_eq!(
        files("git config --file cfg.ini core.x").read,
        ["/repo/cfg.ini"]
    );
}

#[test]
fn remote_modes() {
    assert_eq!(
        phrase("git remote set-url --delete origin https://old.example/r"),
        "remove the URL https://old.example/r from origin"
    );
    assert_eq!(
        phrase("git remote set-url --add origin https://example.com/r"),
        "add the URL https://example.com/r to origin"
    );
    assert_eq!(
        phrase("git remote set-url --push origin https://example.com/r"),
        "set the push URL of origin to https://example.com/r"
    );
    assert_eq!(
        phrase("git remote set-head origin -d"),
        "remove the default branch of origin"
    );
    assert_eq!(
        phrase("git remote set-head origin main"),
        "set the default branch of origin to main"
    );
    assert_eq!(
        phrase("git remote prune --dry-run origin"),
        "list the branches of origin that would be pruned"
    );
    assert_ne!(category("git remote prune -n origin"), Some(Category::Edit));
    assert_eq!(
        phrase("git remote update origin"),
        "fetch changes from origin"
    );
    assert_eq!(
        phrase("git remote update"),
        "fetch changes from all remotes"
    );
    assert_eq!(
        phrase("git remote -v show origin"),
        "show details of the remote origin"
    );
}

#[test]
fn rebase_root_and_show_patch() {
    assert_eq!(
        phrase("git rebase --root feature"),
        "rebase all commits of feature"
    );
    assert_eq!(
        phrase("git rebase --onto newbase --root feature"),
        "rebase all commits of feature onto newbase"
    );
    assert_eq!(
        phrase("git rebase -i --root"),
        "rebase all commits of the current branch (interactively)"
    );
    assert_eq!(
        phrase("git rebase --show-current-patch"),
        "show the patch the rebase stopped at"
    );
    assert_eq!(
        category("git rebase --show-current-patch"),
        Some(Category::Read)
    );
    assert_eq!(
        phrase("git rebase -C 3 main"),
        "rebase the current branch onto main"
    );
}

#[test]
fn pull_and_fetch_option_values() {
    // `git pull -j[=<n>]` takes an attached value only; detached `-j 4` fails in git.
    assert_eq!(phrase("git pull -j4 origin main"), "pull main from origin");
    assert_eq!(
        phrase("git pull --jobs=4 origin main"),
        "pull main from origin"
    );
    unknown("git pull -j 4 origin main");
    assert_eq!(
        phrase("git pull --shallow-since 2026-01-01 origin"),
        "pull changes from origin"
    );
    let o = step("git fetch --filter blob:none https://example.com/r.git main")
        .op
        .unwrap();
    assert_eq!(o.phrase, "fetch main from https://example.com/r.git");
    assert_eq!(urls(&o.inputs), ["https://example.com/r.git"]);
    assert_eq!(phrase("git fetch -j 8 origin"), "fetch changes from origin");
    assert_eq!(phrase("git fetch -m a b"), "fetch changes from a and b");
}

#[test]
fn worktree_remove_reports_the_folder_as_deleted() {
    assert_eq!(files("git worktree remove ../wt").deleted, ["/wt"]);
}

/// Dry runs, help and other modes that change nothing.
#[test]
fn modes_that_change_nothing() {
    for cmd in [
        "git push -n origin main",
        "git push --dry-run",
        "git fetch --dry-run origin",
        "git pull --dry-run",
        "git mv -n a.txt b.txt",
        "git commit --short",
        "git commit --porcelain",
        "git worktree prune -n",
        "git reflog expire -n --all",
        "git reflog delete --dry-run HEAD@{1}",
        "git commit --help",
        "git reset -h",
        "git diff --check",
        "git archive --list",
        "git rebase --show-current-patch",
    ] {
        let o = step(cmd).op.unwrap_or_else(|| panic!("{cmd}: unknown"));
        assert!(
            matches!(
                o.category,
                Category::Read
                    | Category::Print
                    | Category::Compare
                    | Category::Find
                    | Category::Other
            ),
            "{cmd}: {:?} {}",
            o.category,
            o.phrase
        );
        assert!(
            o.outputs.iter().all(|t| matches!(t, Target::Stdout)),
            "{cmd}: {:?}",
            o.outputs
        );
    }
    assert_eq!(
        phrase("git push -n origin main"),
        "check what pushing main to origin would do"
    );
    assert_eq!(
        phrase("git mv -n a.txt b.txt"),
        "check what renaming a.txt to b.txt would do"
    );
    assert_eq!(phrase("git commit --short"), "show what would be committed");
    assert_eq!(phrase("git commit --help"), "show help for git commit");
    assert_eq!(phrase("git reset -h"), "show help for git reset");
    assert_eq!(
        phrase("git worktree prune -n"),
        "list records of deleted worktrees that would be cleaned up"
    );
    assert_eq!(
        phrase("git diff --check"),
        "check unstaged changes for whitespace errors"
    );
    assert_eq!(phrase("git archive --list"), "list the archive formats");
    // `-h` is an option of its own in some subcommands.
    assert_eq!(phrase("git grep -h foo"), "search tracked files for `foo`");
}

/// Further modes found going through `git <sub> -h`.
#[test]
fn other_modes() {
    assert_eq!(
        phrase("git diff --output=d.patch"),
        "show unstaged changes, save to d.patch"
    );
    assert_eq!(
        files("git diff --output d.patch HEAD").written,
        ["/repo/d.patch"]
    );
    assert_eq!(
        phrase("git log -S foo -O order.txt"),
        "show commits adding or removing `foo`"
    );
    assert_eq!(
        phrase("git commit -p -m x"),
        "commit parts of changes chosen interactively: `x`"
    );
    assert_eq!(
        phrase("git push --prune origin"),
        "push the current branch to origin (deleting remote branches gone here)"
    );
    assert_eq!(
        phrase("git fetch -P origin"),
        "fetch changes from origin (pruning deleted tags)"
    );
    assert_eq!(
        phrase("git pull --squash origin main"),
        "pull main from origin (squashed, not committed)"
    );
    assert_eq!(
        phrase("git rev-parse --symbolic-full-name @{u}"),
        "print the full name of the upstream branch"
    );
    assert_eq!(
        phrase("git rev-parse --is-bare-repository"),
        "print repository information"
    );
    assert_eq!(
        phrase("git describe --contains abc1234"),
        "print the first tag containing abc1234"
    );
    assert_eq!(
        phrase("git merge-base --independent a b"),
        "print which of a and b are not reachable from the others"
    );
    assert_eq!(
        phrase("git stash push -p"),
        "stash parts of changes interactively"
    );
    assert_eq!(
        phrase("git add --refresh"),
        "refresh the staging information"
    );
    assert_eq!(phrase("git add -e"), "stage changes by editing the diff");
    assert_eq!(
        phrase("git rebase --keep-base main"),
        "rebase the current branch onto main (keeping its base)"
    );
    assert_eq!(
        phrase("git branch --edit-description"),
        "edit the description of the current branch"
    );
    assert_eq!(phrase("git reflog list"), "list the refs with a reflog");
    assert_eq!(
        phrase("git clone -n https://example.com/r.git"),
        "clone https://example.com/r.git into r (without checking out files)"
    );
    assert_eq!(
        phrase("git clean -fdi"),
        "delete untracked files and folders in the current folder (interactively)"
    );
    assert_eq!(
        phrase("git checkout -U 5 -p"),
        "discard parts of changes interactively"
    );
}

#[test]
fn more_option_values() {
    assert_eq!(
        phrase("git blame --diff-algorithm histogram a.rs"),
        "show who last changed each line of a.rs"
    );
    assert_eq!(
        phrase("git for-each-ref --exclude refs/tags refs/heads"),
        "list refs under refs/heads"
    );
    assert_eq!(
        phrase("git init --ref-format files proj"),
        "create a git repository in proj"
    );
}

// ------------------------------------------------------------------ plumbing

fn unknown(cmd: &str) {
    assert_eq!(category(cmd), None, "{cmd}: {}", phrase(cmd));
}

#[test]
fn bundles() {
    let cmd = "git bundle create ../repo.bundle --all";
    assert_eq!(phrase(cmd), "pack all refs into the bundle ../repo.bundle");
    assert_eq!(category(cmd), Some(Category::Archive));
    assert_eq!(files(cmd).written, ["/repo.bundle"]);
    assert_eq!(short(cmd), "git bundle create");
    assert_eq!(
        phrase("git bundle create -q out.bundle main v1.0"),
        "pack main and v1.0 into the bundle out.bundle"
    );
    assert_eq!(
        phrase("git bundle create b.bundle --branches"),
        "pack all branches into the bundle b.bundle"
    );
    let cmd = "git bundle verify out.bundle";
    assert_eq!(phrase(cmd), "verify the bundle out.bundle");
    assert_eq!(category(cmd), Some(Category::Other));
    assert_eq!(files(cmd).read, ["/repo/out.bundle"]);
    let cmd = "git bundle list-heads out.bundle";
    assert_eq!(phrase(cmd), "list the refs in the bundle out.bundle");
    assert_eq!(category(cmd), Some(Category::Read));
    assert_eq!(files(cmd).read, ["/repo/out.bundle"]);
    assert_eq!(
        phrase("git -C sub bundle verify ../x.bundle"),
        "verify the bundle ../x.bundle, in sub"
    );
    assert_eq!(
        files("git -C sub bundle verify ../x.bundle").read,
        ["/repo/x.bundle"]
    );
    let cmd = "git bundle unbundle out.bundle";
    assert_eq!(phrase(cmd), "unpack the objects of the bundle out.bundle");
    assert_eq!(category(cmd), Some(Category::Edit));
    unknown("git bundle create out.bundle --since=2.weeks");
    unknown("git bundle create");
    unknown("git bundle frob x");
}

#[test]
fn merge_tree() {
    let cmd = "git merge-tree --write-tree main feature";
    assert_eq!(
        phrase(cmd),
        "merge main and feature in memory and print the resulting tree"
    );
    assert_eq!(category(cmd), Some(Category::Print));
    assert_eq!(files(cmd), shlens::Files::default());
    assert_eq!(
        phrase("git merge-tree --write-tree --name-only HEAD origin/main"),
        "merge HEAD and origin/main in memory and print the resulting tree (conflicting files by name)"
    );
    let cmd = "git merge-tree --write-tree --quiet HEAD topic";
    assert_eq!(
        phrase(cmd),
        "check whether HEAD and topic merge without conflicts"
    );
    assert_eq!(category(cmd), Some(Category::Other));
    // The deprecated three-tree form and unknown options stay unknown.
    unknown("git merge-tree base a b");
    unknown("git merge-tree --write-tree --stdin");
    unknown("git merge-tree --write-tree --frob a b");
}

#[test]
fn objects() {
    let cmd = "git hash-object src/a.txt";
    assert_eq!(phrase(cmd), "print the object hash of src/a.txt");
    assert_eq!(category(cmd), Some(Category::Print));
    assert_eq!(files(cmd).read, ["/repo/src/a.txt"]);
    let cmd = "git hash-object -w src/a.txt";
    assert_eq!(
        phrase(cmd),
        "store src/a.txt in the object database and print its hash"
    );
    assert_eq!(files(cmd).read, ["/repo/src/a.txt"]);
    assert_eq!(
        shlens::parse("printf x | git hash-object -w --stdin").steps()[1].phrase,
        "store the input in the object database and print its hash"
    );
    let cmd = "git write-tree";
    assert_eq!(
        phrase(cmd),
        "write the index as a tree object and print its hash"
    );
    assert_eq!(category(cmd), Some(Category::Print));
    let cmd = "git commit-tree 4b825dc -p HEAD -m 'snapshot'";
    assert_eq!(
        phrase(cmd),
        "create a commit of the tree 4b825dc (parent HEAD) and print its hash: `snapshot`"
    );
    assert_eq!(category(cmd), Some(Category::Print));
    assert_eq!(
        files("git commit-tree 4b825dc -F msg.txt").read,
        ["/repo/msg.txt"]
    );
    let cmd = "git stash create";
    assert_eq!(
        phrase(cmd),
        "create a stash commit of the uncommitted changes and print its hash"
    );
    assert_eq!(category(cmd), Some(Category::Print));
    unknown("git hash-object --frob a.txt");
    unknown("git commit-tree -p HEAD");
}

#[test]
fn index_and_refs() {
    let cmd = "git update-index -q --refresh";
    assert_eq!(phrase(cmd), "refresh the index");
    assert_eq!(category(cmd), Some(Category::Edit));
    let cmd = "git update-index --add --cacheinfo 100644,e69de29,docs/x.md";
    assert_eq!(
        phrase(cmd),
        "add docs/x.md to the index as the object e69de29"
    );
    // An index entry, not a file of the working tree.
    assert_eq!(files(cmd), shlens::Files::default());
    let cmd = "git update-index --assume-unchanged config.local";
    assert_eq!(phrase(cmd), "mark config.local as assumed unchanged");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(
        phrase("git update-index --no-skip-worktree a b"),
        "clear the skip-worktree mark of a and b"
    );
    assert_eq!(
        phrase("git update-index --chmod=+x run.sh"),
        "mark run.sh as executable in the index"
    );
    let cmd = "git update-index --add new.txt";
    assert_eq!(phrase(cmd), "update the index entry of new.txt");
    assert_eq!(files(cmd).read, ["/repo/new.txt"]);
    assert_eq!(
        phrase("git update-index --force-remove gone.txt"),
        "remove gone.txt from the index"
    );
    unknown("git update-index --index-version 4");

    let cmd = "git update-ref refs/heads/main abc123";
    assert_eq!(phrase(cmd), "point refs/heads/main at abc123");
    assert_eq!(category(cmd), Some(Category::Edit));
    let cmd = "git update-ref -d refs/heads/old";
    assert_eq!(phrase(cmd), "delete the ref refs/heads/old");
    assert_eq!(category(cmd), Some(Category::Delete));
    assert_eq!(
        phrase("git update-ref --stdin < updates.txt"),
        "update refs as listed in the input"
    );
    unknown("git update-ref refs/heads/main");

    let cmd = "git read-tree HEAD";
    assert_eq!(phrase(cmd), "read HEAD into the index");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(
        phrase("git read-tree -m -u HEAD topic"),
        "merge HEAD and topic into the index, updating the working tree"
    );
    assert_eq!(phrase("git read-tree --empty"), "empty the index");
    assert_eq!(
        phrase("git read-tree --prefix=vendor/lib/ lib/main"),
        "read lib/main into the index under vendor/lib/"
    );
    let cmd = "git read-tree -n -m HEAD topic";
    assert_eq!(phrase(cmd), "check merging HEAD and topic into the index");
    assert_eq!(category(cmd), Some(Category::Other));
    unknown("git read-tree --index-output=idx HEAD");
}

#[test]
fn sparse_checkout() {
    let cmd = "git sparse-checkout set docs src/core";
    assert_eq!(phrase(cmd), "limit the working tree to docs and src/core");
    assert_eq!(category(cmd), Some(Category::Edit));
    assert_eq!(short(cmd), "git sparse-checkout set");
    assert_eq!(
        phrase("git sparse-checkout add tests"),
        "add tests to the sparse checkout"
    );
    assert_eq!(
        phrase("git sparse-checkout list"),
        "list the sparse-checkout patterns"
    );
    assert_eq!(category("git sparse-checkout list"), Some(Category::Read));
    assert_eq!(
        phrase("git sparse-checkout disable"),
        "turn off the sparse checkout (restoring all files)"
    );
    unknown("git sparse-checkout set --frob x");
    unknown("git sparse-checkout");
}

#[test]
fn show_ref_and_fsck() {
    let cmd = "git show-ref";
    assert_eq!(phrase(cmd), "list the refs");
    assert_eq!(category(cmd), Some(Category::Read));
    assert_eq!(phrase("git show-ref --tags"), "list the tags");
    assert_eq!(
        phrase("git show-ref --branches main"),
        "list the branches matching main"
    );
    let cmd = "git show-ref --verify -q refs/heads/main";
    assert_eq!(phrase(cmd), "check that refs/heads/main exists");
    assert_eq!(category(cmd), Some(Category::Other));
    assert_eq!(
        phrase("git show-ref --exists refs/tags/v1"),
        "check that refs/tags/v1 exists"
    );
    assert_eq!(
        phrase("git show-ref --verify refs/heads/main"),
        "show refs/heads/main"
    );
    let cmd = "git fsck";
    assert_eq!(phrase(cmd), "check the integrity of the repository");
    assert_eq!(category(cmd), Some(Category::Other));
    let cmd = "git fsck --lost-found --no-reflogs";
    assert_eq!(
        phrase(cmd),
        "check the integrity of the repository, saving dangling objects to .git/lost-found"
    );
    assert_eq!(category(cmd), Some(Category::Write));
    unknown("git fsck --frob");
}

#[test]
fn help_as_an_option_value_is_no_help() {
    // `-m` takes `--help` as its message: the ref is updated.
    assert_ne!(
        category("git update-ref -m --help refs/heads/x HEAD"),
        Some(Category::Print)
    );
    assert_ne!(category("git commit -m --help"), Some(Category::Print));
    assert_eq!(phrase("git commit --help"), "show help for git commit");
}

#[test]
fn another_work_tree_is_named_and_resolves_the_paths() {
    let clean = "delete untracked and ignored files and folders in /srv/site";
    for cmd in [
        "git --git-dir=/srv/site/.git --work-tree=/srv/site clean -fdx",
        "git --git-dir /srv/site/.git --work-tree /srv/site/ clean -fdx",
        "GIT_DIR=/srv/site/.git GIT_WORK_TREE=/srv/site git clean -fdx",
        "env GIT_DIR=/srv/site/.git GIT_WORK_TREE=/srv/site git clean -fdx",
        // The options win.
        "GIT_DIR=x GIT_WORK_TREE=y git --git-dir=/srv/site/.git --work-tree=/srv/site clean -fdx",
    ] {
        assert_eq!(phrase(cmd).trim_end_matches('/'), clean, "{cmd}");
        let deleted = files(cmd).deleted_matching;
        assert_eq!(deleted[0].resolved.trim_end_matches('/'), "/srv/site");
    }
    let site = "git --git-dir=/srv/site/.git --work-tree=/srv/site";
    let cmd = format!("{site} checkout -- hosts");
    assert_eq!(phrase(&cmd), "discard changes to hosts, in /srv/site");
    assert_eq!(files(&cmd).written, ["/srv/site/hosts"]);
    assert_eq!(files(&format!("{site} restore .")).written, ["/srv/site"]);
    assert_eq!(
        files(&format!("{site} rm -rf conf")).deleted,
        ["/srv/site/conf"]
    );
    assert_eq!(
        phrase(&format!("{site} reset --hard")),
        "discard all uncommitted changes, in /srv/site"
    );
    assert_eq!(
        phrase("git --git-dir=$HOME/.cfg --work-tree=$HOME checkout -f"),
        "check out the current branch (discarding local changes), in the work tree $HOME, with the repository $HOME/.cfg"
    );
    // Both are relative to `-C`.
    let cmd = "git --git-dir=../site/.git --work-tree=../site -C sub rm a";
    assert_eq!(phrase(cmd), "delete a and stop tracking it, in site");
    assert_eq!(files(cmd).deleted, ["/repo/site/a"]);
}

#[test]
fn paths_stay_where_git_starts_inside_the_work_tree() {
    // `files` starts in /repo.
    for (cmd, file) in [
        ("git --work-tree=/ rm a", "/repo/a"),
        ("git --work-tree=/repo rm a", "/repo/a"),
        ("git --work-tree=.. rm a", "/repo/a"),
        ("git -C sub --work-tree=.. rm a", "/repo/sub/a"),
        ("git --work-tree=/rep rm a", "/rep/a"),
        ("git --git-dir=/srv/r.git rm a", "/repo/a"),
        (
            "cd ~/x; git --git-dir=~/.cfg --work-tree=$HOME rm a",
            "~/x/a",
        ),
    ] {
        assert_eq!(files(cmd).deleted, [file], "{cmd}");
    }
    assert_eq!(
        phrase("git --work-tree=.. reset --hard"),
        "discard all uncommitted changes, in the work tree .."
    );
    assert_eq!(
        phrase("git --git-dir=/srv/r.git branch -D main"),
        "delete the branch main (even if not merged), in the repository /srv/r.git"
    );
    assert_eq!(
        phrase("GIT_DIR=.git GIT_WORK_TREE=. git status"),
        "show the working tree status"
    );
    for cmd in [
        "git --git-dir= status",
        "GIT_DIR= git status",
        "GIT_DIR=/srv/r.git git init",
    ] {
        assert_eq!(category(cmd), None, "{cmd}");
    }
}

#[test]
fn whether_git_starts_inside_the_work_tree_may_be_unknown() {
    let home = "git --git-dir=$HOME/.cfg --work-tree=$HOME";
    for (cmd, cwd, file) in [
        // `/home/u/proj/.bashrc` if `/home/u` is the home folder, else `~/.bashrc`.
        (
            format!("{home} checkout -- .bashrc"),
            Some("/home/u/proj"),
            "$PWD/.bashrc",
        ),
        (format!("{home} checkout -- .bashrc"), None, "$PWD/.bashrc"),
        (format!("{home} checkout -- ~/.bashrc"), None, "~/.bashrc"),
        (
            "git --work-tree=~ checkout -- .bashrc".into(),
            None,
            "$PWD/.bashrc",
        ),
        (
            "git -C sub --work-tree=$D checkout -- a".into(),
            Some("/repo"),
            "$PWD/a",
        ),
        (
            "cd $D; git --work-tree=/srv/site checkout -- a".into(),
            Some("/repo"),
            "$PWD/a",
        ),
        // Known: the same start.
        (format!("cd ~/x && {home} checkout -- a"), None, "~/x/a"),
        (format!("cd ~ && {home} checkout -- a"), None, "~/a"),
        (
            "cd ~/x && git --work-tree=~/y checkout -- a".into(),
            None,
            "~/y/a",
        ),
        (
            "git --work-tree=/srv/site checkout -- a".into(),
            None,
            "/srv/site/a",
        ),
    ] {
        let written = shlens::parse_with(&cmd, cwd).files().written;
        assert_eq!(written, [file], "{cmd} in {cwd:?}");
    }
    assert_eq!(
        phrase(&format!("{home} checkout -- .bashrc")),
        "discard changes to .bashrc, in the work tree $HOME, with the repository $HOME/.cfg"
    );
    assert_eq!(
        phrase("git --work-tree=/ rm -rf etc"),
        "delete etc (with everything inside) and stop tracking it, in the work tree /"
    );
}

#[test]
fn options_that_overwrite_or_send_more_are_named() {
    for (cmd, expected) in [
        (
            "git checkout -B main origin/main",
            "create the branch main from origin/main and switch to it (resetting it if it exists)",
        ),
        (
            "git switch -C main",
            "create the branch main and switch to it (resetting it if it exists)",
        ),
        (
            "git switch -c main",
            "create the branch main and switch to it",
        ),
        (
            "git worktree add -B main ../w",
            "create a worktree at ../w on the new branch main (resetting it if it exists)",
        ),
        (
            "git branch -f main",
            "create the branch main (resetting it if it exists)",
        ),
        (
            "git branch -M old main",
            "rename the branch old to main (replacing an existing one)",
        ),
        (
            "git branch -m -f old main",
            "rename the branch old to main (replacing an existing one)",
        ),
        ("git branch -m old main", "rename the branch old to main"),
        (
            "git branch -C old main",
            "copy the branch old to main (replacing an existing one)",
        ),
        (
            "git push --mirror backup",
            "mirror all refs to backup (overwriting refs there and deleting those gone here)",
        ),
        (
            "git push origin main --tags",
            "push main to origin (with all tags)",
        ),
        (
            "git push --repo=https://x.example/r.git",
            "push the current branch to https://x.example/r.git",
        ),
        (
            "git push --repo=other origin",
            "push the current branch to origin",
        ),
        ("git push origin tag v1.0", "push the tag v1.0 to origin"),
        (
            "git push -f origin tag v1 main",
            "force-push the tag v1 and main to origin",
        ),
        (
            "git push --delete origin tag v1",
            "delete the tag v1 on origin",
        ),
        (
            "git gc --prune=now",
            "clean up the repository (deleting unreachable objects of any age)",
        ),
        ("git gc --prune=1.week.ago", "clean up the repository"),
        (
            "git reflog expire --expire=now --all",
            "delete all reflog entries",
        ),
        (
            "git reflog expire --expire-unreachable=now --all",
            "delete old and unreachable reflog entries",
        ),
        ("git reflog expire --all", "delete old reflog entries"),
    ] {
        assert_eq!(phrase(cmd), expected);
    }
    let o = step("git push --repo=https://x.example/r.git").op.unwrap();
    assert_eq!(urls(&o.outputs), ["https://x.example/r.git"]);
}

#[test]
fn bare_clones_end_in_git() {
    for option in ["--bare", "--mirror"] {
        for url in ["https://x.example/r", "https://x.example/r.git"] {
            let cmd = format!("git clone {option} {url}");
            assert_eq!(files(&cmd).written, ["/repo/r.git"], "{cmd}");
        }
        let cmd = format!("git clone {option} https://x.example/r d");
        assert_eq!(files(&cmd).written, ["/repo/d"]);
    }
}

#[test]
fn excluding_pathspecs_of_clean_are_kept() {
    let cmd = "git clean -fd ':!keep' ':^b'";
    assert_eq!(
        phrase(cmd),
        "delete untracked files and folders in the current folder (skipping `keep` and `b`)"
    );
    let deleted = files(cmd).deleted_matching;
    assert_eq!(deleted[0].resolved, "/repo");
    assert_eq!(
        deleted[0].conditions,
        ["untracked", "skipping `keep` and `b`"]
    );
    assert_eq!(
        phrase("git clean -nd src ':!src/a'"),
        "list untracked files and folders that would be deleted in src (skipping `src/a`)"
    );
    // The whole work tree, also from a folder in it.
    assert_eq!(phrase("git clean -fd :/"), "run `git clean -fd :/`");
}

#[test]
fn a_hooks_path_turns_hooks_off_or_leaves_the_command_unknown() {
    for value in ["/dev/null", ""] {
        assert_eq!(
            phrase(&format!("git -c core.hooksPath={value} push")),
            "push the current branch, skipping hooks"
        );
    }
    assert_eq!(
        phrase("git -c core.hooksPath=/dev/null commit --no-verify -m x"),
        "commit staged changes: `x` (skipping hooks)"
    );
    assert_eq!(category("git -c core.hooksPath=/tmp/h commit -m x"), None);
}
