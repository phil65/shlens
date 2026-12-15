//! Snapshot tests: the rendered flow and summary for typical agent commands.
//! Update with `INSTA_UPDATE=always cargo test` (or `cargo insta review`), then read the diff.

fn show(cases: &[&str]) -> String {
    let mut out = String::new();
    for c in cases {
        let flow = shlens::parse(c);
        out.push_str(&format!(
            "$ {c}\n{}  summary: {}\n\n",
            flow.render(),
            flow.summary()
        ));
    }
    out
}

#[test]
fn structure() {
    insta::assert_snapshot!(show(&[
        "a; b",
        "a && b && c",
        "a || b",
        "a && b || c",
        "(a || b) && c",
        "a | b | c",
        "! a",
        "a &",
        "(cd sub && ls)",
        "{ echo a; echo b; } > out.txt",
        "for f in *.py; do wc -l \"$f\"; done",
        "for ((i=0; i<3; i++)); do echo $i; done",
        "while read -r line; do echo \"$line\"; done < list.txt",
        "until curl -s localhost:8000/health; do sleep 1; done",
        "if [ -f x ]; then cat x; elif test -d y; then ls y; else echo none; fi",
        "case \"$1\" in start|run) ./run.sh ;; *) echo usage ;; esac",
        "f() { ls; }; f",
        "X=1",
        "export A=1 B=2",
        "FOO=bar make test",
        "cd \"$(git rev-parse --show-toplevel)\" && ls",
        "cat <(sort a) <(sort b)",
        "a && b 2>&1 | tail -3; c",
        "> empty.txt",
    ]));
}

#[test]
fn read_and_search() {
    insta::assert_snapshot!(show(&[
        "cat README.md",
        "cat a.txt b.txt > both.txt",
        "cat -n src/main.rs",
        "head -n 20 log.txt",
        "head -20 log.txt",
        "tail -f server.log",
        "tail -n +5 data.csv",
        "sed -n '10,40p' src/lib.rs",
        "sed -n '/^## Specs/,/^## /p' AGENTS.md",
        "grep -rn 'TODO' src",
        "grep -rn --include='*.py' 'def main' .",
        "grep -l foo *.md",
        "grep -c error log.txt",
        "grep -v '^#' config.ini",
        "grep -q needle file && echo found",
        "grep -E 'a|b' -e c file",
        "rg 'fn parse' crates",
        "rg -l old_name",
        "rg -i -t py 'import os'",
        "rg --files -g '*.toml'",
        "ps aux | grep python",
        "nl file.txt",
        "tac log.txt",
        "strings binary.bin",
        "zcat logs.gz",
        "od -c file.bin",
    ]));
}

#[test]
fn transform_and_query() {
    insta::assert_snapshot!(show(&[
        "sed -i 's/old/new/g' a.py b.py",
        "sed -i.bak -e 's|/usr/local|/opt|' conf",
        "sed 's/foo/bar/' input.txt",
        "echo hi | sed 's/h/H/'",
        "sed -i '/^debug/d' settings.ini",
        "sed -i '3d' file",
        "sed -e 's/a/b/' -e 's/c/d/' f",
        "awk '{print $1}' access.log",
        "awk -F: '{print $1, $3}' /etc/passwd",
        "awk '/ERROR/' app.log",
        "awk 'NR>1 {s+=$2} END {print s}' data.txt",
        "sort -u names.txt",
        "sort -t, -k2 -n data.csv",
        "du -sh * | sort -rh | head -10",
        "uniq -c",
        "cut -d: -f1,3 /etc/passwd",
        "tr a-z A-Z",
        "tr -d '\\r' < win.txt > unix.txt",
        "wc -l src/*.rs",
        "cat f | wc -l",
        "paste a b",
        "column -t -s, data.csv",
        "fold -w 72 msg.txt",
        "jq '.items[].name' data.json",
        "jq -r '.version' package.json",
        "curl -s https://api.github.com/repos/x/y | jq '.stargazers_count'",
        "jq . data.json",
        "jq -n --arg v 1 '{version: $v}'",
        "yq '.services.web.image' compose.yml",
        "yq -i '.version = \"2\"' config.yaml",
        "xan headers data.csv",
        "xan select name,age people.csv",
        "sqlite3 app.db 'SELECT count(*) FROM users'",
        "sqlite3 app.db <<'EOF'\nCREATE TABLE t (x);\nINSERT INTO t VALUES (1);\nEOF",
        "diff -u old.txt new.txt",
        "diff -rq dir1 dir2",
        "comm -12 a.txt b.txt",
        "sha256sum dist/*.whl",
        "md5sum -c sums.md5",
        "html-to-markdown page.html",
        "basename /a/b/c.txt",
    ]));
}

#[test]
fn files() {
    insta::assert_snapshot!(show(&[
        "find . -name '*.py'",
        "find src -type f -name '*.rs' -newer Cargo.toml",
        "find . -type d -name node_modules -prune",
        "find /tmp -name '*.log' -mtime +7 -delete",
        "find . -maxdepth 1 -type d",
        "find . -name '*.pyc' -exec rm {} +",
        "find . -type d -name __pycache__ -exec rm -rf {} +",
        "find . -name '*.tmp' -print0 | xargs -0 rm -f",
        "find target/ui-snapshots -name '*.png' -mtime +7 -delete",
        "find build -delete",
        "find build -mindepth 1 -delete",
        "find . -name '*.md' -exec grep -l TODO {} \\;",
        "find . -name '*.py' | xargs grep -l TODO | head -5",
        "ls",
        "ls -la ~/dev",
        "ls -t logs | head -1",
        "tree -L 2 src",
        "du -sh .venv",
        "stat -c %s file.bin",
        "file image.png",
        "which python3",
        "mkdir -p build/out",
        "mktemp -d",
        "touch .keep",
        "rm -rf build dist",
        "rm a.txt",
        "rm -rf build/*.log",
        "rmdir empty",
        "cp -r src backup/",
        "cp a.txt b.txt",
        "mv old.py new.py",
        "mv *.log logs/",
        "ln -s ../shared/config.toml config.toml",
        "chmod +x run.sh",
        "echo hello > greeting.txt",
        "echo more >> notes.txt",
        "printf '%s\\n' a b c",
        "cat > notes.md <<'EOF'\n# Notes\n\nline\nEOF",
        "some_command | tee output.log",
        "split -l 1000 big.csv part_",
        "tar czf backup.tar.gz src docs",
        "tar -xzf release.tar.gz -C /opt",
        "tar tf archive.tar",
        "gzip -k data.json",
        "gunzip logs.gz",
        "base64 -d token.b64",
        "rg -l old | xargs sed -i 's/old/new/g'",
        "ls *.txt | xargs -I {} cp {} backup/{}",
        "xargs rm < files.txt",
    ]));
}

#[test]
fn code_network_and_misc() {
    insta::assert_snapshot!(show(&[
        "curl -sL https://example.com/install.sh -o install.sh",
        "curl -O https://example.com/file.tar.gz",
        "curl -X POST -H 'Content-Type: application/json' -d @body.json https://api.example.com/items",
        "curl -sI https://example.com",
        "wget https://example.com/data.zip",
        "rsync -avz --delete dist/ deploy@web1:/srv/www/",
        "python3 -c 'import sys; print(sys.version)'",
        "python3 script.py --verbose",
        "python3 -m http.server 8000",
        "python3 - <<'EOF'\nimport json\nprint(json.dumps({'a': 1}))\nEOF",
        "node -e 'console.log(process.version)'",
        "bash -c 'cd /tmp && ls -la'",
        "sh -c \"echo hi > out.txt\"",
        "bash <<'EOF'\nset -e\nmkdir -p out\ncp a out/\nEOF",
        "bash deploy.sh prod",
        "source .venv/bin/activate",
        "timeout 10 curl -s localhost:8080",
        "time make build",
        "env DEBUG=1 python3 app.py",
        "sleep 5",
        "seq 1 10",
        "date +%Y-%m-%d",
        "expr 1 + 2",
        "pwd",
        "cd ~/dev && pwd",
        "cd - ",
        "set -euo pipefail",
        "true",
        "exit 1",
        "[ -d .git ] || git init",
        "[[ $x == y ]] && echo same",
        "test -z \"$VAR\" && echo empty",
        "git status --short && cargo build --release",
        "grep \"foo",
        "for f in a b; do",
    ]));
}

/// Commands of the kind agents send (paths made up).
#[test]
fn agent_commands() {
    insta::assert_snapshot!(show(&[
        "cd ~/dev/project && git fetch origin && git worktree add --detach ../wt origin/main",
        "cd src && rg -l 'old_name' | xargs sed -i 's/old_name/new_name/g' && cat out.json | jq '.items[].id'",
        "for r in api web; do (cd $r && uv run pytest -q) || echo \"broken $r\"; done",
        "ls -la ~/.config/app/ 2>/dev/null; cat ~/.config/app/settings.json 2>/dev/null | head -50",
        "find . -name '*.toml' -not -path './node_modules/*' | head -20",
        "sed -n '1,80p' src/main.rs; echo ---; grep -n 'fn ' src/main.rs | head -40",
        "python3 -I - <<'EOF'\nimport pathlib\np = pathlib.Path('README.md')\ns = p.read_text()\np.write_text(s.replace('old', 'new'))\nEOF",
        "cat package.json | jq -r '.dependencies | keys[]' | sort",
        "wc -l $(git ls-files '*.py') | sort -n | tail -5",
        "curl -s localhost:3000/api/health | jq . && echo OK || echo FAIL",
        "mkdir -p out && for f in data/*.json; do jq '.name' \"$f\" >> out/names.txt; done",
        "test -f .env && export $(grep -v '^#' .env | xargs)",
        "grep -rn 'deprecated' --include='*.ts' src | cut -d: -f1 | sort | uniq -c | sort -rn | head",
        "cat <<'EOF' > /tmp/patch.py\nprint(1)\nEOF\npython3 /tmp/patch.py && rm /tmp/patch.py",
    ]));
}

/// `git` subcommands (more in `tests/git.rs`).
#[test]
fn git() {
    insta::assert_snapshot!(show(&[
        "git status --short && git diff --stat",
        "git add -A && git commit -qm 'fix: typo' && git push -q origin main",
        "git -C ../other log --oneline -5 -- src/lib.rs",
        "git fetch -q origin && git rebase origin/main",
        "git checkout -- a.txt; git restore --staged b.txt",
        "git stash -u && git pull --ff-only && git stash pop",
        "git clone --depth 1 https://example.com/team/tool.git /tmp/tool",
        "git worktree add -b fix ../wt origin/main && git -C ../wt status",
        "git diff main...feature -- docs | git apply -R",
        "git grep -n 'TODO' -- '*.rs' | wc -l",
        "git rev-parse --short HEAD > rev.txt",
        "git reset --hard HEAD~1 && git clean -fd",
        "git commit -F - <<'EOF'\nfeat: add x\n\nLonger body.\nEOF",
    ]));
}

/// `gh` subcommands (more in `tests/gh.rs`).
#[test]
fn gh() {
    insta::assert_snapshot!(show(&[
        "gh pr view 12 --json title,state -q .title",
        "gh pr create -B main -H fix -t 'Fix the parser' --body-file body.md",
        "gh pr checks 12 --watch && gh pr merge 12 --squash --delete-branch",
        "gh run list -R owner/repo -w CI -L 1 --json databaseId -q '.[0].databaseId'",
        "gh run view 123 --log-failed | tail -50",
        "gh run watch 123 --exit-status && gh release download v1.2 -p '*.whl' -D dist",
        "gh api 'repos/{owner}/{repo}/pulls' --paginate --jq '.[].number'",
        "gh issue create -R owner/repo -t 'Crash on start' -F - <<'EOF'\nSteps to reproduce\nEOF",
        "gh repo clone owner/repo && cd repo && gh pr checkout 12",
        "gh release create v1.2 dist/*.whl --generate-notes",
    ]));
}

/// Found in review (Gemini 4 Neon, 2026-12-09).
#[test]
fn review_cases() {
    insta::assert_snapshot!(show(&[
        "cat <<EOF && echo hi\nhello\nEOF",
        "grep --include=\"$EXT\" TODO src",
        "head -n\"$N\" file.txt",
        "echo a | cat <<EOF > out.txt\nhello\nEOF",
        "cd /tmp && bash <<EOF\nrm important.txt\nEOF",
        "cd /tmp && python3 - <<EOF\nprint(1)\nEOF",
        "grep <<EOF -i foo\nFOO\nEOF",
        "sed -i '' 's/old/new/g' a.py",
        "sed -i.new 's/old/new/g' a.py",
        "sed -ni 's/a/b/p' f",
        "find . | xargs -i cp {} backup/",
        "grep --color foo file.txt",
        "ls --color src",
        "cp --backup a.txt b.txt",
        "diff --unified a.txt b.txt",
        "bash -ec 'rm -rf build'",
        "bash -o errexit deploy.sh",
        "echo hi > \"$(mktemp)\"",
        "cat <<< \"$(git status)\"",
        "cd src && a || b",
        "cd - && ls",
    ]));
}

#[test]
fn review_cwd_cases() {
    let read = |c: &str| shlens::parse_with(c, Some("/repo")).files();
    assert_eq!(read("cd sub && cd - && cat f").read, ["/repo/f"]);
    assert_eq!(read("cd a && cd b && cd - && cat f").read, ["/repo/a/f"]);
    assert_eq!(
        read("if [ -d a ]; then cd a && cat x; else cat y; fi").read,
        ["/repo/a/x", "/repo/y"]
    );
    assert_eq!(
        read("cat <<'EOF' > a.txt && cd sub\nhello\nEOF\nrm b.txt").deleted,
        ["/repo/sub/b.txt"]
    );
}

/// Every node's span slices the source (on char boundaries).
#[test]
fn spans_slice_on_char_boundaries() {
    fn check(n: &shlens::Node, src: &str) {
        let span = n.span();
        assert!(
            src.get(span.start..span.end).is_some(),
            "bad span {span:?} in {src:?}"
        );
        n.children().into_iter().for_each(|c| check(c, src));
    }
    for c in [
        "cat <<ä && echo hi\nhello\nä",
        "cat <<EOF && echo ä\nhello\nEOF",
        "x=\"ä\" && cat <<'END' > \"ü.txt\" 2>&1 | tail -3\nü\nEND",
        "bash -c \"echo ä > ö\" && sh -c 'ls ü'",
        "echo \"ä $(date) ö\" | sed 's/ä/ae/'",
    ] {
        check(&shlens::parse(c).root, c);
    }
}

#[test]
fn files_view() {
    let f = shlens::parse(
        "cd src && sed -i 's/a/b/' main.rs && cp main.rs ../backup/ && rm -rf ../tmp && cat < in.txt > out.txt",
    );
    let files = f.files();
    assert_eq!(files.read, ["src/main.rs", "src/in.txt"]);
    assert_eq!(files.written, ["src/main.rs", "backup/", "src/out.txt"]);
    assert_eq!(files.deleted, ["tmp"]);
}

/// Commands that delete matching entries inside a folder report the folder with the
/// filter in `deleted_matching`, not the folder in `deleted`.
#[test]
fn files_deleted_matching() {
    let files = |c: &str| {
        let f = shlens::parse_with(c, Some("/repo")).files();
        let matching: Vec<String> = f.deleted_matching.iter().map(|m| m.describe()).collect();
        (f.deleted, matching)
    };
    let none: [&str; 0] = [];
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "find target/ui-snapshots -name '*.png' -mtime +7 -delete",
            &none,
            &["`*.png` files under /repo/target/ui-snapshots (modified more than 7 days ago)"],
        ),
        (
            "find . -maxdepth 1 -type f -name '*.bak' ! -name keep.bak -delete",
            &none,
            &["`*.bak` files in /repo (skipping `keep.bak`)"],
        ),
        (
            "find build -mindepth 1 -delete",
            &none,
            &["everything under /repo/build"],
        ),
        (
            "cd src && find . -name '*.pyc' -exec rm {} +",
            &none,
            &["`*.pyc` files under /repo/src"],
        ),
        (
            "find . -type d -name __pycache__ -exec rm -rf {} \\;",
            &none,
            &["`__pycache__` folders under /repo"],
        ),
        (
            "find . -name '*.tmp' -print0 | xargs -0 rm -f",
            &none,
            &["`*.tmp` files under /repo"],
        ),
        (
            "find logs -name '*.log' | xargs -I{} rm {}",
            &none,
            &["`*.log` files under /repo/logs"],
        ),
        (
            "rm -rf build/*.log",
            &none,
            &["`*.log` files in /repo/build"],
        ),
        ("rm *.o", &none, &["`*.o` files in /repo"]),
        // Without a filter the folder itself goes.
        ("find build -delete", &["/repo/build"], &none),
        ("find dist -exec rm -rf {} +", &["/repo/dist"], &none),
        ("rm -rf build", &["/repo/build"], &none),
        // Not a list of the found paths: nothing known.
        (
            "find . -name '*.md' -exec grep -l x {} + | xargs rm",
            &none,
            &none,
        ),
        // A glob before the last segment stays a path.
        ("rm src/*/out.txt", &["/repo/src/*/out.txt"], &none),
    ];
    for (cmd, deleted, matching) in cases {
        let (d, m) = files(cmd);
        assert_eq!(d, *deleted, "deleted of {cmd}");
        assert_eq!(m, *matching, "deleted_matching of {cmd}");
    }
}

#[test]
fn graph_view() {
    let f = shlens::parse("echo x > a.txt && sort a.txt | uniq > b.txt; cat $(ls b.txt)");
    let g = f.graph();
    let edges: Vec<String> = g
        .edges
        .iter()
        .map(|e| {
            format!(
                "{}-{:?}->{} {}",
                e.from,
                e.kind,
                e.to,
                e.label.clone().unwrap_or_default()
            )
        })
        .collect();
    insta::assert_snapshot!(edges.join("\n"));
}

#[test]
fn ir_json() {
    let f = shlens::parse("cd src && grep -rn TODO . | head -3 > todo.txt");
    insta::assert_json_snapshot!(f);
}

#[test]
fn incomplete_input_never_fails() {
    let cases = [
        "cd src && rg -l 'old_name' | xargs sed -i 's/old_name/new_name/g' && cat out.json | jq '.items[].id'",
        "for r in api web; do (cd $r && uv run pytest -q) || echo \"broken $r\"; done",
        "python3 - <<'EOF'\nimport json\nprint(json.dumps({'a': 1}))\nEOF",
        "if [ -f x ]; then cat x; elif test -d y; then ls y; else echo none; fi",
        "case \"$1\" in start|run) ./run.sh ;; *) echo usage ;; esac",
        "find . -name '*.md' -exec grep -l TODO {} \\;",
        "echo \"ä ö ü — ✓\" | sed 's/ä/ae/'",
    ];
    for c in cases {
        for (i, _) in c.char_indices().chain([(c.len(), ' ')]) {
            let f = shlens::parse(&c[..i]);
            let _ = (f.render(), f.summary(), f.files(), f.graph());
        }
    }
    assert!(!shlens::parse("grep \"foo").complete);
    assert!(shlens::parse("grep foo").complete);
}

#[test]
fn spans_point_into_source() {
    let src = "cd x && bash -c 'ls -la | head -3' && find . -exec rm {} \\;";
    for s in shlens::parse(src).steps() {
        let text = &src[s.span.start..s.span.end];
        assert!(!text.is_empty(), "empty span for {:?}", s.argv);
        if let Some(name) = s.argv.first() {
            assert!(text.contains(name.as_str()), "span {text:?} lacks {name}");
        }
    }
}

#[test]
fn modern_tools() {
    insta::assert_snapshot!(show(&[
        "fd -e rs . src",
        "fd -e tmp -x rm",
        "eza -la --git src",
        "bat -r 30:40 src/main.rs",
        "dust -d 2 target",
        "rg -l foo src | xargs sd foo bar",
        "jaq -r '.items[].name' data.json",
        "git diff | delta -s",
        "ast-grep -p 'foo($A)' -r 'bar($A)' -U src",
        "xh -I api.example.com/users name=ann",
        "hyperfine -w 3 'cargo build'",
        "just test",
        "z proj && ls",
        "trash old.log",
        "ouch d a.zip --dir out",
    ]));
}

#[test]
fn cwd_option_resolves_paths() {
    let f = shlens::parse_with("cat a.txt && cd sub && rm b.txt", Some("/repo"));
    let files = f.files();
    assert_eq!(files.read, ["/repo/a.txt"]);
    assert_eq!(files.deleted, ["/repo/sub/b.txt"]);
}

#[test]
fn schema_has_definitions() {
    let s = shlens::schema();
    let defs = s.get("$defs").and_then(|d| d.as_object()).unwrap();
    for name in [
        "Flow",
        "Node",
        "Command",
        "Operation",
        "Step",
        "Graph",
        "Files",
        "Matching",
    ] {
        assert!(defs.contains_key(name), "missing {name}");
    }
}
