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
    ] {
        assert!(defs.contains_key(name), "missing {name}");
    }
}
