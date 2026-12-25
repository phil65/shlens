//! Strict option parsing for `git` (`ops/git/`): every subcommand and global option reads
//! only the options of git 2.53.0, following `parse-options.c`, `setup_revisions` and
//! `diff_opt_parse`. Unknown options, ambiguous abbreviations, missing or unexpected
//! values, splittable values and omitted command-running options leave the command unknown.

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

fn files(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/repo")).files()
}

// ------------------------------------------------------------------ global options

#[test]
fn global_options_are_strict() {
    // Valid exact global options.
    assert_eq!(
        phrase("git --no-pager --no-optional-locks --no-advice status -s"),
        "show the working tree status (short)"
    );
    assert_eq!(
        phrase("git -P -C repo status"),
        "show the working tree status, in repo"
    );
    assert_eq!(
        phrase("git -c user.name=Ada -c core.pager=cat commit -m hi"),
        "commit staged changes: `hi`"
    );
    assert_eq!(
        phrase("git -c core.hooksPath=/dev/null commit -m hi"),
        "commit staged changes: `hi`, skipping hooks"
    );
    assert_eq!(
        phrase("git --version --build-options"),
        "print the git version"
    );
    assert_eq!(
        phrase("git --html-path"),
        "print the git HTML documentation path"
    );
    assert_eq!(phrase("git --exec-path"), "print the git executables path");
    assert_eq!(phrase("git --help commit"), "show help for git commit");

    // Unknown, abbreviated, attached `-C`/`-c`, missing or splittable values.
    unknown("git --frobnicate status");
    unknown("git --no-pag status");
    unknown("git -Crepo status");
    unknown("git -ccore.pager=cat status");
    unknown("git -C");
    unknown("git -C {a,b} status");
    unknown("git --git-dir");
    unknown("git --exec-path=/tmp/bin status");
    unknown("git --version --frob");
    unknown("git --html-path status");
    unknown("git $SUB status");
    unknown("git {status,diff}");

    // Dangerous `-c` overrides that execute external commands stay unknown.
    unknown("git -c core.fsmonitor=/tmp/evil status");
    unknown("git -c core.sshCommand='sh -c evil' fetch");
    unknown("git -c diff.external=/tmp/evil diff");
    unknown("git -c core.pager='sh -c evil' status");
    unknown("git -c core.editor='sh -c evil' commit");
    unknown("git -c filter.lfs.clean=/tmp/evil checkout");
    unknown("git -c credential.helper=/tmp/evil fetch");
    unknown("git --config-env core.sshCommand=CMD fetch");
}

// ------------------------------------------------------------------ parse-options rules

#[test]
fn parse_options_abbreviations_and_negations() {
    // Unique unambiguous abbreviations on `parse-options.c` commands.
    assert_eq!(
        phrase("git status --porc"),
        "show the working tree status (machine-readable)"
    );
    assert_eq!(
        phrase("git commit --amen --no-edit"),
        "amend the last commit (keeping its message)"
    );
    assert_eq!(
        phrase("git branch --merg main"),
        "list branches merged into main"
    );

    // Ambiguous abbreviations stay unknown.
    unknown("git status --no-"); // multiple --no-*
    unknown("git commit --a"); // --all, --amend, --author, --ahead-behind, ...
    unknown("git branch --c"); // --copy, --color, --column, --contains, --create-reflog

    // Negation (`--no-*`) cancels an earlier positive flag (last one wins).
    assert_eq!(
        phrase("git status -sb --no-short"),
        "show the working tree status (with the branch)"
    );
    assert_eq!(
        phrase("git status --porcelain --no-porcelain"),
        "show the working tree status"
    );
    assert_eq!(
        phrase("git status --ignored=no"),
        "show the working tree status"
    );
    assert_eq!(
        phrase("git commit --amend --no-amend -m fix"),
        "commit staged changes: `fix`"
    );
    assert_eq!(
        phrase("git commit --dry-run --no-dry-run -m fix"),
        "commit staged changes: `fix`"
    );
    assert_eq!(
        category("git commit --dry-run --no-dry-run -m fix"),
        Some(Category::Edit)
    );
    assert_eq!(
        phrase("git commit -n --verify -m fix"),
        "commit staged changes: `fix`"
    );
    assert_eq!(
        phrase("git push -f --no-force origin main"),
        "push main to origin"
    );
    assert_eq!(
        phrase("git push -n --no-dry-run origin main"),
        "push main to origin"
    );
    assert_eq!(
        category("git push -n --no-dry-run origin main"),
        Some(Category::Send)
    );
    assert_eq!(
        phrase("git pull --rebase --no-rebase origin main"),
        "pull main from origin"
    );
    assert_eq!(
        phrase("git rm --cached --no-cached a.txt"),
        "delete a.txt and stop tracking it"
    );
    assert_eq!(
        category("git rm --cached --no-cached a.txt"),
        Some(Category::Delete)
    );
    assert_eq!(
        phrase("git restore --staged --no-staged a.txt"),
        "discard changes to a.txt"
    );
    assert_eq!(
        phrase("git reset --hard --soft HEAD~1"),
        "undo the last commit, keeping its changes staged"
    );

    // Non-negatable flags stay unknown when negated.
    unknown("git reset --no-hard");
    unknown("git reset --no-soft");
    unknown("git push --no-ipv4");
    unknown("git commit --no-amend=1");
    unknown("git status --no-short=1");
}

#[test]
fn rev_and_diff_options_are_exact() {
    // `setup_revisions` and `diff_opt_parse` do not abbreviate.
    unknown("git log --onel -1");
    unknown("git log --no-merg -1");
    unknown("git diff --cach");
    unknown("git diff --name-on");
    unknown("git diff --no-stat");
    unknown("git rev-parse --abbre HEAD");

    // Attached-only vs separate-value rules verified against git 2.53.0.
    assert_eq!(
        phrase("git log --format=%H -1"),
        "show the last commit (custom format)"
    );
    unknown("git log --format %H -1");
    unknown("git log --format -1");
    assert_eq!(
        phrase("git log --pretty -1"),
        "show the last commit (custom format)"
    );
    assert_eq!(phrase("git log --date short -1"), "show the last commit");
    assert_eq!(phrase("git log --date=short -1"), "show the last commit");
    assert_eq!(
        phrase("git log --decorate=short -1"),
        "show the last commit"
    );
    assert_eq!(phrase("git log --no-decorate -1"), "show the last commit");
    assert_eq!(phrase("git diff -U3 HEAD"), "show uncommitted changes");
    assert_eq!(phrase("git diff -5 HEAD"), "show uncommitted changes");
    assert_eq!(
        phrase("git diff --diff-algorithm histogram HEAD"),
        "show uncommitted changes"
    );
    assert_eq!(
        phrase("git diff --stat=80 HEAD"),
        "summarize uncommitted changes"
    );
    assert_eq!(
        phrase("git diff --quiet --no-quiet HEAD"),
        "show uncommitted changes"
    );
    assert_eq!(
        phrase("git rev-parse --git-path HEAD"),
        "print the path of HEAD in the git folder"
    );
    unknown("git rev-parse --git-path=HEAD");
    assert_eq!(
        phrase("git rev-parse --path-format=relative --git-dir"),
        "print the git folder"
    );
    unknown("git rev-parse --path-format relative --git-dir");
}

#[test]
fn lastarg_default_and_attached_optional_values() {
    // `git branch --contains` / `--merged` take optional next word, `--points-at` requires a value.
    assert_eq!(
        phrase("git branch --contains"),
        "list branches containing the current commit"
    );
    assert_eq!(
        phrase("git branch --merged"),
        "list branches merged into the current branch"
    );
    assert_eq!(
        phrase("git branch --merged main"),
        "list branches merged into main"
    );
    unknown("git branch --points-at");
    assert_eq!(
        phrase("git branch --points-at HEAD"),
        "list branches pointing at HEAD"
    );

    // `git tag --points-at` defaults to HEAD (LASTARG_DEFAULT).
    assert_eq!(phrase("git tag --points-at"), "list tags");
    assert_eq!(
        phrase("git tag --points-at HEAD"),
        "list tags pointing at HEAD"
    );

    // Attached-only `-u` on `git status`: `-u no` leaves `no` as a pathspec!
    assert_eq!(phrase("git status -uno"), "show the working tree status");
    assert_eq!(
        phrase("git status -u src"),
        "show the working tree status of src"
    );
}

#[test]
fn unknown_options_and_splittable_values_stay_unknown() {
    for cmd in [
        "git status --frobnicate",
        "git status -Q",
        "git log --bogus -1",
        "git diff --bogus",
        "git show --bogus",
        "git add --bogus a.txt",
        "git commit --bogus -m x",
        "git commit -m",
        "git commit -m {a,b}",
        "git commit -$FLAGS -m x",
        "git checkout --bogus main",
        "git switch --bogus main",
        "git restore --bogus a.txt",
        "git branch --bogus",
        "git merge --bogus main",
        "git rebase --bogus main",
        "git reset --bogus HEAD",
        "git stash push --bogus",
        "git stash pop --bogus",
        "git stash clear extra",
        "git tag --bogus v1",
        "git remote --bogus",
        "git remote add --bogus origin url",
        "git remote add origin",
        "git remote show --bogus origin",
        "git rm --bogus a.txt",
        "git mv --bogus a.txt b.txt",
        "git worktree add --bogus ../wt",
        "git worktree list extra",
        "git worktree prune extra",
        "git cherry-pick --bogus abc1234",
        "git revert --bogus abc1234",
        "git clean --bogus -fd",
        "git config --bogus user.name",
        "git config get --bogus user.name",
        "git init --bogus",
        "git apply --bogus p.patch",
        "git bisect start --bogus",
        "git bisect run",
        "git bisect log extra",
        "git merge-base --bogus a b",
        "git rev-list --bogus HEAD",
        "git describe --bogus",
        "git reflog list extra",
        "git reflog expire --bogus",
        "git ls-remote --bogus origin",
        "git check-ignore --bogus a.txt",
        "git cat-file --bogus HEAD",
        "git symbolic-ref --bogus HEAD",
        "git for-each-ref --bogus",
        "git shortlog --bogus HEAD",
        "git cherry --bogus main",
        "git format-patch --bogus -1",
        "git archive --bogus HEAD",
        "git submodule status --bogus",
        "git submodule update --bogus",
        "git gc --bogus",
        "git gc extra",
        "git version --bogus",
        "git help --bogus",
        "git grep -y foo",
        "git update-index --cacheinfo=100644,abc1234,a.txt",
        "git commit --frob --help",
    ] {
        unknown(cmd);
    }
}

#[test]
fn omitted_dangerous_or_unaccounted_options_stay_unknown() {
    for cmd in [
        "git push --receive-pack=/tmp/evil origin main",
        "git push --exec=/tmp/evil origin main",
        "git fetch --upload-pack=/tmp/evil origin",
        "git pull --upload-pack=/tmp/evil origin",
        "git clone --upload-pack=/tmp/evil https://example.com/r.git",
        "git clone --bundle-uri=https://example.com/b https://example.com/r.git",
        "git ls-remote --upload-pack=/tmp/evil origin",
        "git archive --exec=/tmp/evil HEAD",
        "git grep -O foo",
        "git grep --open-files-in-pager foo",
        "git rm --pathspec-from-file=list.txt",
        "git checkout --pathspec-from-file=list.txt",
        "git restore --pathspec-from-file=list.txt",
        "git apply --build-fake-ancestor=tmp.idx p.patch",
        "git cat-file --batch",
        "git show-ref --exclude-existing",
    ] {
        unknown(cmd);
    }
}

#[test]
fn rebase_exec_runs_code() {
    let cmd = "git rebase -x 'cargo test' main";
    assert_eq!(
        phrase(cmd),
        "rebase the current branch onto main, running `cargo test` after each commit"
    );
    assert_eq!(category(cmd), Some(Category::RunCode));
}

#[test]
fn option_file_targets_are_tracked() {
    assert_eq!(files("git commit -t tpl.txt -m hi").read, ["/repo/tpl.txt"]);
    assert_eq!(files("git tag -F msg.txt v1.0").read, ["/repo/msg.txt"]);
    assert_eq!(files("git merge -F msg.txt topic").read, ["/repo/msg.txt"]);
    assert_eq!(
        files("git grep -f pats.txt src/").read,
        ["/repo/src/", "/repo/pats.txt"]
    );
    assert_eq!(
        files("git blame --contents draft.rs --ignore-revs-file .git-blame-ignore-revs src/lib.rs")
            .read,
        [
            "/repo/src/lib.rs",
            "/repo/draft.rs",
            "/repo/.git-blame-ignore-revs"
        ]
    );
    assert_eq!(
        files("git ls-files -o -X .extraignore").read,
        ["/repo/.extraignore"]
    );
    assert_eq!(
        files("git diff -O order.txt HEAD").read,
        ["/repo/order.txt"]
    );
    assert_eq!(
        files("git diff --quiet --output=out.patch HEAD").written,
        ["/repo/out.patch"]
    );
    assert_eq!(
        files("git archive --add-file extra.txt -o out.tar HEAD").read,
        ["/repo/extra.txt"]
    );
    assert_eq!(
        files("git format-patch --description-file desc.txt -o patches -1").read,
        ["/repo/desc.txt"]
    );
    assert_eq!(
        files("git init --separate-git-dir ../meta --template tpl repo").written,
        ["/repo/repo", "/meta"]
    );
    assert_eq!(
        files("git init --separate-git-dir ../meta --template tpl repo").read,
        ["/repo/tpl"]
    );
    assert_eq!(
        files("git bisect replay bisect.log").read,
        ["/repo/bisect.log"]
    );
}

#[test]
fn help_and_h_with_subcommands_that_have_their_own_h() {
    assert_eq!(phrase("git grep -h"), "show help for git grep");
    assert_eq!(phrase("git grep -h foo"), "search tracked files for `foo`");
    assert_eq!(phrase("git ls-remote -h"), "show help for git ls-remote");
    assert_eq!(
        phrase("git ls-remote -h origin"),
        "list the branches of origin"
    );
    // `-m --help` is a message value, not `--help`!
    assert_eq!(
        phrase("git commit -m --help"),
        "commit staged changes: `--help`"
    );
    assert_eq!(category("git commit -m --help"), Some(Category::Edit));
}

#[test]
fn odd_git_argv_never_panics() {
    for cmd in [
        "git",
        "git -",
        "git --",
        "git -C",
        "git -c",
        "git -c =",
        "git --=",
        "git status -",
        "git status --",
        "git status --=",
        "git log --format=",
        "git log -0",
        "git log -999999999999999999999999",
        "git commit -m '' --no-message",
        "git branch --contains --",
        "git remote",
        "git remote -v",
        "git remote --",
        "git submodule",
        "git submodule --",
        "git config",
        "git config get",
        "git config set",
        "git worktree",
        "git stash",
        "git stash push --",
        "git bisect",
        "git bundle",
        "git sparse-checkout",
        "git reflog",
        "git show-ref --hash=999",
        "git update-index --cacheinfo ,",
    ] {
        let f = shlens::parse(cmd);
        let _ = (f.render(), f.summary(), f.files(), f.graph());
    }
}
