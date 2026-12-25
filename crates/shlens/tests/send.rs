//! `fetch` and `send`: a command that only reads from a remote or downloads to this
//! machine is `fetch`; one that changes something outside this machine is `send`. When it
//! cannot be told whether a remote is changed, it is `send` (a description may be vaguer
//! than the command, never more harmless).

use shlens::Category;

/// The category of the last step (`printf x | gh …`).
fn category(cmd: &str) -> Option<Category> {
    shlens::parse(cmd)
        .steps()
        .pop()
        .expect("a step")
        .op
        .map(|o| o.category)
}

fn check(cases: &[(&str, Category)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter(|(cmd, want)| category(cmd) != Some(*want))
        .map(|(cmd, want)| format!("{cmd}: want {want:?}, got {:?}", category(cmd)))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

use Category::{Fetch, Other, Send};

#[test]
fn category_serializes_as_send() {
    assert_eq!(serde_json::to_string(&Send).unwrap(), "\"send\"");
}

#[test]
fn git_push_sends() {
    check(&[
        ("git push", Send),
        ("git push origin main", Send),
        ("git push -u origin feature", Send),
        ("git push --force origin main", Send),
        ("git push --force-with-lease", Send),
        ("git push origin +main", Send),
        ("git push --tags", Send),
        ("git push origin --delete old", Send),
        ("git push origin :old", Send),
        ("git push --mirror backup", Send),
    ]);
}

#[test]
fn git_reads_stay_fetch() {
    check(&[
        ("git fetch", Fetch),
        ("git fetch origin main", Fetch),
        ("git pull", Fetch),
        ("git pull --rebase origin main", Fetch),
        ("git clone https://example.com/owner/repo.git", Fetch),
        ("git ls-remote origin", Fetch),
        ("git submodule update --init", Fetch),
        ("git remote update", Fetch),
    ]);
}

#[test]
fn git_dry_runs_and_local_commands_are_not_send() {
    check(&[
        ("git push --dry-run origin main", Other),
        ("git push -n", Other),
    ]);
    for cmd in [
        "git remote set-url origin https://example.com/owner/repo.git",
        "git config user.name x",
        "git commit -m x",
        "git tag v1.0",
    ] {
        assert_ne!(category(cmd), Some(Send), "{cmd}");
    }
}

#[test]
fn gh_changes_send() {
    check(&[
        ("gh pr create -t x -b y", Send),
        ("gh pr merge 12 --squash", Send),
        ("gh pr merge 12 --disable-auto", Send),
        ("gh pr comment 12 -b ok", Send),
        ("gh pr comment 12 --delete-last", Send),
        ("gh pr review 12 --approve", Send),
        ("gh pr edit 12 --add-label bug", Send),
        ("gh pr close 12", Send),
        ("gh pr reopen 12", Send),
        ("gh pr ready 12", Send),
        ("gh pr update-branch 12", Send),
        ("gh pr revert 12", Send),
        ("gh pr lock 12", Send),
        ("gh run rerun 123", Send),
        ("gh run cancel 123", Send),
        ("gh run delete 123", Send),
        ("gh issue create -t x -b y", Send),
        ("gh issue comment 34 -b ok", Send),
        ("gh issue close 34", Send),
        ("gh issue reopen 34", Send),
        ("gh issue edit 34 --add-label bug", Send),
        ("gh issue delete 34", Send),
        ("gh issue transfer 34 owner/other", Send),
        ("gh issue develop 34", Send),
        ("gh issue pin 34", Send),
        ("gh issue lock 34", Send),
        ("gh release create v1.0 dist/x.whl", Send),
        ("gh release upload v1.0 dist/x.whl", Send),
        ("gh release edit v1.0 --draft=false", Send),
        ("gh release delete v1.0", Send),
        ("gh release delete-asset v1.0 x.whl", Send),
        ("gh repo create owner/repo --public", Send),
        ("gh repo fork owner/repo", Send),
        ("gh repo edit --description x", Send),
        ("gh repo archive owner/repo", Send),
        ("gh repo delete owner/repo --yes", Send),
        ("gh repo rename new-name", Send),
        ("gh repo sync owner/fork", Send),
        ("gh repo deploy-key add key.pub", Send),
        ("gh repo deploy-key delete 1234", Send),
        ("gh workflow run ci.yml", Send),
        ("gh workflow enable ci.yml", Send),
        ("gh workflow disable ci.yml", Send),
        ("gh secret set TOKEN -b x", Send),
        ("gh secret delete TOKEN", Send),
        ("gh variable set NAME -b x", Send),
        ("gh variable delete NAME", Send),
        ("gh label create bug", Send),
        ("gh label edit bug --color ff0000", Send),
        ("gh label delete bug --yes", Send),
        ("gh label clone owner/other", Send),
        ("gh gist create notes.md", Send),
        ("gh gist edit 1234 -a notes.md", Send),
        ("gh gist rename 1234 a.md b.md", Send),
        ("gh gist delete 1234", Send),
        ("gh cache delete 1234", Send),
    ]);
}

#[test]
fn gh_reads_and_downloads_stay_fetch() {
    check(&[
        ("gh pr view 12", Fetch),
        ("gh pr list", Fetch),
        ("gh pr diff 12", Fetch),
        ("gh pr checks 12", Fetch),
        ("gh pr checkout 12", Fetch),
        ("gh run list", Fetch),
        ("gh run view 123 --log-failed", Fetch),
        ("gh run watch 123", Fetch),
        ("gh run download 123 -D out", Fetch),
        ("gh issue view 34", Fetch),
        ("gh issue develop 34 --list", Fetch),
        ("gh release view v1.0", Fetch),
        ("gh release download v1.0 -p '*.whl'", Fetch),
        ("gh repo view owner/repo", Fetch),
        ("gh repo clone owner/repo", Fetch),
        ("gh repo sync", Fetch),
        ("gh repo read-file README.md -o readme.md", Fetch),
        ("gh repo read-file README.md", Fetch),
        ("gh search issues x", Fetch),
        ("gh workflow list", Fetch),
        ("gh secret list", Fetch),
        ("gh secret set TOKEN -b x --no-store", Fetch),
        ("gh variable get NAME", Fetch),
        ("gh label list", Fetch),
        ("gh gist view 1234", Fetch),
        ("gh gist clone 1234", Fetch),
        ("gh cache list", Fetch),
        ("gh extension install owner/gh-ext", Fetch),
        ("gh extension upgrade --all", Fetch),
        ("gh status", Fetch),
    ]);
}

#[test]
fn gh_modes_keep_their_category() {
    check(&[
        ("gh pr create --web", Other),
        ("gh pr create --dry-run -t x -b y", Other),
        ("gh extension upgrade --all --dry-run", Other),
        ("gh pr merge 12 --help", Category::Print),
    ]);
}

#[test]
fn gh_api_sends_unless_it_only_reads() {
    check(&[
        ("gh api repos/owner/repo", Fetch),
        ("gh api user", Fetch),
        ("gh api -X GET search/issues -f q=x", Fetch),
        ("gh api --method get repos/owner/repo/pulls", Fetch),
        ("gh api -X HEAD repos/owner/repo", Fetch),
        ("gh api repos/owner/repo/issues -f title=x", Send),
        ("gh api repos/owner/repo/issues --input body.json", Send),
        ("gh api -X POST repos/owner/repo/dispatches", Send),
        ("gh api -X PATCH repos/owner/repo -f description=x", Send),
        (
            "gh api --method DELETE repos/owner/repo/git/refs/heads/old",
            Send,
        ),
        ("gh api -X \"$METHOD\" repos/owner/repo", Send),
        ("gh api", Send),
    ]);
}

#[test]
fn gh_api_graphql_sends_unless_it_is_a_query() {
    check(&[
        (
            "gh api graphql -f query='query { viewer { login } }'",
            Fetch,
        ),
        ("gh api graphql -f query='{ viewer { login } }'", Fetch),
        (
            "gh api graphql -f query='mutation { addStar(input: {starrableId: \"x\"}) { clientMutationId } }'",
            Send,
        ),
        // Mentions a mutation past its start: unsure.
        ("gh api graphql -f query='query { a } mutation { b }'", Send),
        ("gh api graphql -f query=\"$Q\"", Send),
        ("gh api graphql -F query=@q.graphql", Send),
        ("gh api graphql --input q.json", Send),
        ("gh api graphql -f query='subscription { x }'", Send),
        ("gh api graphql -f owner=x", Send),
    ]);
}

#[test]
fn curl_and_wget_send_with_another_method_or_a_body() {
    check(&[
        ("curl https://example.com", Fetch),
        ("curl -I https://example.com", Fetch),
        ("curl -o out.html https://example.com", Fetch),
        ("curl -X GET https://example.com/api", Fetch),
        ("curl --request head https://example.com", Fetch),
        ("wget https://example.com/x.tar.gz", Fetch),
        ("wget -O - https://example.com", Fetch),
        ("curl -X POST https://example.com/api", Send),
        ("curl -d x=1 https://example.com/api", Send),
        ("curl --data-raw x https://example.com/api", Send),
        ("curl --json '{}' https://example.com/api", Send),
        ("curl -F f=@a.txt https://example.com/upload", Send),
        ("curl -T a.txt https://example.com/upload", Send),
        ("curl -X DELETE https://example.com/api/1", Send),
        ("curl -X GET -d x=1 https://example.com/api", Send),
        ("curl -X \"$M\" https://example.com/api", Send),
        ("wget --post-data x=1 https://example.com/api", Send),
        ("wget --post-file body.json https://example.com/api", Send),
        ("wget --method=PUT https://example.com/api", Send),
        (
            "wget --method=GET --body-data x https://example.com/api",
            Send,
        ),
    ]);
}

#[test]
fn publishing_sends_installing_fetches() {
    check(&[
        ("npm publish", Send),
        ("pnpm publish", Send),
        ("yarn publish", Send),
        ("bun publish", Send),
        ("cargo publish", Send),
        ("uv publish", Send),
        ("npm install", Fetch),
        ("npm install zod", Fetch),
        ("npm audit", Fetch),
        ("npm outdated", Fetch),
        ("npm view zod", Fetch),
        ("bun upgrade", Fetch),
        ("cargo install ripgrep", Fetch),
        ("uv sync", Fetch),
        ("uv pip install requests", Fetch),
        ("uv self update", Fetch),
        ("playwright install", Fetch),
    ]);
}

fn phrase(cmd: &str) -> String {
    shlens::parse(cmd)
        .steps()
        .pop()
        .expect("a step")
        .op
        .expect("a description")
        .phrase
}

#[test]
fn curl_get_puts_the_data_in_the_url_and_reads() {
    check(&[
        ("curl -G -d q=x https://example.com/search", Fetch),
        (
            "curl --get --data-urlencode q=x https://example.com/search",
            Fetch,
        ),
        ("curl -G -X POST -d q=x https://example.com/search", Send),
        ("curl -G -T a.txt https://example.com/upload", Send),
    ]);
    assert_eq!(
        phrase("curl -G -d q=x https://example.com/search"),
        "fetch https://example.com/search"
    );
}

#[test]
fn a_publish_dry_run_sends_nothing() {
    check(&[
        ("cargo publish --dry-run", Other),
        ("cargo publish -n -p core", Other),
        ("npm publish --dry-run", Other),
        ("pnpm publish --dry-run", Other),
        ("bun publish --dry-run", Other),
        ("uv publish --dry-run", Other),
        ("npm publish --dry-run=false", Send),
        ("npm publish --access public", Send),
    ]);
    assert_eq!(
        phrase("cargo publish --dry-run -p core"),
        "check what publishing the crate `core` would do"
    );
    assert_eq!(
        phrase("npm publish --dry-run"),
        "check what publishing the package would do"
    );
}

#[test]
fn curl_options_that_bring_a_body_back_or_hide_the_request() {
    check(&[
        // -G moves only the -d data into the URL: a form is still posted.
        ("curl -G -F f=@a.txt https://example.com/upload", Send),
        ("curl -G --no-get -d x=1 https://example.com/api", Send),
        ("curl --data-ascii x=1 https://example.com/api", Send),
        ("curl --form-string a=1 https://example.com/api", Send),
        // Commands for the FTP / SFTP server.
        ("curl -Q 'DELE f' ftp://example.com/", Send),
        ("curl -X GET -X DELETE https://example.com/api/1", Send),
        // Several transfers: one of them changes something.
        (
            "curl -G https://example.com/a --next -d x=1 https://example.com/b",
            Send,
        ),
        (
            "curl -X POST https://example.com/a --next -X GET https://example.com/b",
            Send,
        ),
        (
            "curl https://example.com/a --next https://example.com/b",
            Fetch,
        ),
        (
            "curl -G -d q=x https://example.com/a -: -I https://example.com/b",
            Fetch,
        ),
        // The options of a request do not reach the next one.
        (
            "curl -G https://example.com/a -: -d q=x https://example.com/b",
            Send,
        ),
    ]);
}

/// Options from a file (wget's `--config`, curl's `-K`) and wget's settings beyond how it
/// talks to the server may change the request and where it writes: the command stays
/// unknown.
#[test]
fn wget_settings_that_hide_the_request() {
    for cmd in [
        "wget --config=w.cfg https://example.com/api",
        "wget -e method=DELETE https://example.com/api/1",
        "wget -e output_document=x https://example.com/a",
    ] {
        assert_eq!(category(cmd), None, "{cmd}");
    }
    check(&[("wget -e robots=off https://example.com/a", Fetch)]);
    // curl's options from a file too.
    for cmd in [
        "curl -K req.cfg https://example.com/api",
        "curl --config req.cfg https://example.com/api",
    ] {
        assert_eq!(category(cmd), None, "{cmd}");
    }
}

#[test]
fn a_dry_run_that_is_switched_off_again_sends() {
    check(&[
        ("npm publish --dry-run --no-dry-run", Send),
        ("npm publish --dry-run false", Send),
        ("pnpm publish --no-dry-run", Send),
        ("npm publish --no-dry-run --dry-run", Other),
        ("git push -n --no-dry-run origin main", Send),
        ("git push --no-dry-run -n origin main", Other),
        // The push option is `--dry-run`: it pushes.
        ("git push -o --dry-run origin main", Send),
    ]);
}

#[test]
fn gh_requests_with_a_body_or_an_unknown_method_send() {
    check(&[
        ("gh gist create notes.md -w", Send),
        ("gh api -X GET repos/owner/repo --input body.json", Send),
        (
            "gh api graphql -X \"$M\" -f query='{ viewer { login } }'",
            Send,
        ),
        (
            "gh api graphql --input doc.json -f query='query { viewer { login } }'",
            Send,
        ),
        (
            "gh api /graphql -f query='query { viewer { login } }'",
            Fetch,
        ),
        (
            "gh api https://api.github.com/graphql -f query='query { viewer { login } }'",
            Fetch,
        ),
    ]);
}
