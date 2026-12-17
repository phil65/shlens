//! Writes and checks `docs/examples.md`: what shlens says about typical commands, one
//! section per kind of tool. The page is generated from the lists below, so it shows what
//! this version really says.
//!
//! After a change to a phrase, or to add an example:
//! `UPDATE_DOCS=1 cargo test -p shlens --test docs_examples`, then read the diff.

use std::fmt::Write as _;
use std::path::PathBuf;

/// A table of commands: each one line with its steps' phrases and categories.
struct Table {
    title: &'static str,
    intro: &'static str,
    /// False for the section that shows what stays unknown.
    known: bool,
    commands: &'static [&'static str],
}

/// Commands shown whole: the text tree and the files view.
struct Trees {
    title: &'static str,
    intro: &'static str,
    commands: &'static [&'static str],
}

const STRUCTURE: Trees = Trees {
    title: "Whole commands",
    intro: "A command is read as a flow: what runs after what, what is piped into what, \
            in which folder, and which files it touches. Below each command is the flow, as \
            the text tree (`shlens explain`) and as a Mermaid flowchart (`shlens explain \
            -f mermaid`; drawn left to right here: `--direction lr`, the default is top to \
            bottom), and the files view.",
    commands: &[
        r#"cat access.log | grep " 500 " | sort | uniq -c | sort -rn | head -5 > top.txt"#,
        "cd build && rm -rf dist && tar -czf ../release.tgz .",
        r#"for f in *.md; do sed -i "s/foo/bar/g" "$f"; done"#,
        r#"OUT=build/report; mkdir -p "$OUT" && pytest -q > "$OUT/tests.log" 2>&1 || echo failed"#,
        "if [ -f uv.lock ]; then uv sync; else npm ci; fi",
        "deploy() { rsync -a dist/ web1:/srv/app/; }; npm run build && deploy",
        r#"git commit -m "fix: $(git diff --cached --name-only | wc -l) files""#,
        "cat > notes.txt <<EOF\nfirst line\nsecond line\nEOF",
    ],
};

const NESTED: Trees = Trees {
    title: "Code inside a command",
    intro: "Code handed to another shell or run once per file is parsed as a flow of its \
            own: `sh -c`, `bash <<EOF`, `ssh host '…'`, `find -exec`, `xargs`, `fd -x`, \
            `watchexec`, `hyperfine`. What runs on another machine says so, and its files \
            are not listed as local ones.",
    commands: &[
        r#"sh -c 'cd /srv/app && rm -rf cache && mkdir cache'"#,
        r#"ssh web1 "cd /srv/app && git pull && systemctl restart app""#,
        r#"find . -name "*.pyc" -exec rm {} +"#,
        "git ls-files '*.py' | xargs ruff format",
        "fd -e log -x gzip -k {}",
        "bash <<'EOF'\nset -e\ncargo build --release\ncp target/release/app /usr/local/bin/\nEOF",
    ],
};

const TABLES: &[Table] = &[
    Table {
        title: "Files",
        intro: "`ls`, `tree`, `find`, `cp`, `mv`, `rm`, `mkdir`, `ln`, `chmod`, `chown`, \
                `touch`, `install`, `dd`, `truncate`, `shred`, `du`, `stat`, `tar`, `zip` / `unzip`, `gzip`, `xz`, `zstd`.",
        known: true,
        commands: &[
            "ls -la src",
            "find src -name '*.rs' -newer Cargo.toml",
            "cp -r assets dist/",
            "mv draft.md notes.md",
            "rm -rf build node_modules",
            "rm logs/*.log",
            "mkdir -p src/components",
            "ln -s ../shared/config.toml config.toml",
            "chmod +x scripts/release.sh",
            "install -Dm 755 target/release/app /usr/local/bin/app",
            "dd if=/dev/zero of=disk.img bs=1M count=10",
            "truncate -s 0 app.log",
            "shred -uz secret.key",
            "tar -czf backup.tgz -C data .",
            "tar -xzf backup.tgz -C restore",
            "unzip -o bundle.zip -d out",
            "gzip access.log",
            "gunzip -k dump.sql.gz",
            "du -sh target",
        ],
    },
    Table {
        title: "Text",
        intro: "`cat`, `head`, `tail`, `sed`, `awk`, `sort`, `uniq`, `cut`, `tr`, `wc`, \
                `tee`, `diff`, `echo`, `printf`.",
        known: true,
        commands: &[
            "cat README.md",
            "head -n 20 CHANGELOG.md",
            "tail -f app.log",
            "sed -i 's/0.3.3/0.3.4/' Cargo.toml",
            "sed -n '10,20p' src/main.rs",
            "awk '{print $2}' access.log",
            "sort -u names.txt -o names.txt",
            "cut -d, -f1,3 data.csv",
            "wc -l src/*.rs",
            "diff -u old.txt new.txt",
            "echo 'done' >> build.log",
            "cargo build 2>&1 | tee build.log",
        ],
    },
    Table {
        title: "Search",
        intro: "`grep`, `rg`, `git grep`, `ast-grep`, `rga`. Pattern, folders and what is \
                printed (file names, counts) are read from the options.",
        known: true,
        commands: &[
            "grep -rn TODO src",
            "grep -il 'error' logs/*.log",
            "rg 'fn main' -t rust",
            "rg -l --glob '*.toml' version",
            "rg -F 'a.b(' src tests",
            "git grep -n 'unsafe'",
            "ast-grep -p 'console.log($A)' src",
        ],
    },
    Table {
        title: "Structured data",
        intro: "`jq`, `yq`, `sqlite3`, `xan`, `xsv`, `qsv`, `jaq`, `jless`.",
        known: true,
        commands: &[
            "jq '.dependencies | keys' package.json",
            "jq -r '.[].name' < users.json",
            "yq -i '.version = \"2\"' config.yaml",
            "sqlite3 app.db 'select count(*) from users'",
            "xan select name,email users.csv",
            "xan sort -s created users.csv | xan head -l 10",
            "xsv stats --everything users.csv",
            "qsv select 1-3 users.csv -o subset.csv",
            "jless package.json",
        ],
    },
    Table {
        title: "Git",
        intro: "The everyday commands with their options: what is staged, committed, \
                pushed or thrown away, and where.",
        known: true,
        commands: &[
            "git status --short",
            "git add -A",
            "git commit -m 'fix: handle empty input'",
            "git push origin HEAD:main",
            "git push --force-with-lease",
            "git pull --rebase",
            "git checkout -b feature/login",
            "git restore src/main.rs",
            "git reset --hard origin/main",
            "git stash pop",
            "git log --oneline -5",
            "git diff main...HEAD -- src",
            "git worktree add ../app-fix origin/main",
            "git tag v1.2.0 && git push origin v1.2.0",
            "git clean -fdx",
        ],
    },
    Table {
        title: "GitHub CLI",
        intro: "`gh` with its pull request, issue, run, release, repo and `api` commands. \
                What only reads is `fetch`, what changes something on GitHub is `send`.",
        known: true,
        commands: &[
            "gh pr create --fill",
            "gh pr view 42 --json title,state",
            "gh pr merge 42 --squash",
            "gh pr checks",
            "gh run list -L 5",
            "gh run watch 123456",
            "gh issue create -t 'Crash on start' -b 'Steps'",
            "gh release create v1.2.0 --generate-notes",
            "gh api repos/acme/app/pulls",
        ],
    },
    Table {
        title: "Python",
        intro: "`uv` (also as a runner: `uv run`, `uvx`), `pytest`, `ruff`, `ty`, `mypy`, \
                `pyright`, `python` (also `python -m`), `maturin`, `prek` / `pre-commit`, \
                `duty`, `hatch`, `poetry`, `pdm`, `pixi`, `tox`, `nox`, `coverage`, `twine`, \
                app servers, `marimo`, `alembic`, `copier`, `mkdocs`, `zensical`.",
        known: true,
        commands: &[
            "uv sync --all-extras",
            "uv add httpx",
            "uv lock --upgrade-package httpx",
            "uv run pytest -x tests/test_api.py::test_login",
            "uv run ruff check --fix src",
            "uv run ruff format --check",
            "uv run ty check",
            "uv build && uv publish",
            "uv version --bump patch",
            "uvx ruff check .",
            "uv pip install -e .",
            "pytest -k login --cov=src",
            "pytest --junitxml=build/junit.xml tests",
            "ty check --fix src",
            "python -m venv .venv",
            "poetry add -G dev pytest",
            "hatch run test",
            "coverage run -m pytest",
            "uvicorn main:app --reload",
            "alembic upgrade head",
            "python -c 'import sys; print(sys.version)'",
            "python scripts/migrate.py --dry-run",
            "maturin develop --release",
            "prek run -a",
        ],
    },
    Table {
        title: "JavaScript and TypeScript",
        intro: "`bun`, `npm`, `pnpm`, `yarn`, `corepack` (also as runners: `bunx`, `npx`, \
                `pnpm dlx`, `deno x`), `node`, `deno`, `tsx`, `tsc` / `tsgo`, `vitest`, \
                `jest`, Playwright, `oxlint`, `oxfmt`, `eslint`, `prettier`, `biome`, \
                `esbuild`, `vite`, `tsup`, `tsdown`, `turbo`, `next`, `knip`, \
                `drizzle-kit`, `changeset`, `wrangler`, `cross-env`, `dotenv`.",
        known: true,
        commands: &[
            "bun install",
            "bun add -d vitest",
            "bun run build",
            "bun test src/parser.test.ts",
            "bunx tsc --noEmit",
            "npm ci",
            "npm run lint -- --fix",
            "npm publish --access public",
            "pnpm add zod",
            "npx vitest run --coverage",
            "tsc -p tsconfig.build.json",
            "oxlint --fix src",
            "prettier --write 'src/**/*.ts'",
            "biome check --write src",
            "playwright test --headed",
            "node -e 'console.log(process.version)'",
            "node --test --watch test/",
            "tsx scripts/seed.ts",
            "deno run --allow-read main.ts",
            "deno task build",
            "pnpm --filter web build",
            "npm version patch",
            "vite build --outDir build",
            "turbo run lint test",
            "drizzle-kit push",
            "wrangler deploy",
        ],
    },
    Table {
        title: "Rust",
        intro: "`cargo` with its build, test, lint, dependency and publish commands (every \
                option read as cargo reads it), `mbx` and `cross` in front of cargo, `rustup`, \
                `rustc`, `rustdoc`, `rustfmt`, the cargo plugins `nextest`, `insta`, `binstall`, \
                `llvm-cov`, `upgrade`, `miri`, `semver-checks`, `bloat`, `release`, `msrv`, \
                `mutants`, `flamegraph` and others, `wasm-bindgen`, `wasm-opt`, `wasm-pack` and \
                `mdbook`.",
        known: true,
        commands: &[
            "cargo build --release",
            "cargo test -p parser -- --nocapture",
            "cargo test -- --ignored",
            "cargo clippy --all-targets -- -D warnings",
            "cargo clippy --fix --allow-dirty",
            "cargo fmt --all --check",
            "cargo run --example demo -- input.txt",
            "cargo add serde --features derive",
            "cargo update -p serde --precise 1.0.200",
            "cargo publish -p parser",
            "cargo install --path . --root build/tools",
            "cargo clean -p parser",
            "mbx test -p parser",
            "mbx gc --dry-run",
            "rustup target add wasm32-unknown-unknown",
            "rustup run nightly cargo build",
            "rustc -o build/app src/main.rs",
            "rustdoc --test src/lib.rs",
            "cargo binstall -y ripgrep",
            "cargo llvm-cov --lcov --output-path lcov.info",
            "cargo nextest run -p parser",
            "cargo insta test --accept",
            "cargo semver-checks",
            "cargo release patch",
            "cargo mutants",
            "cargo flamegraph",
            "wasm-bindgen --target web --out-dir pkg app.wasm",
            "wasm-pack build",
            "cross test",
            "mdbook build guide",
        ],
    },
    Table {
        title: "Task runners",
        intro: "`make`, `task`, `mise run` and `just` run what a makefile, Taskfile, mise \
                config or justfile says; `cmake --build` and `ninja` build.",
        known: true,
        commands: &[
            "make test",
            "make -C sub install PREFIX=/opt/app",
            "make -n deploy",
            "task build",
            "task -d web lint -- --fix",
            "mise run test",
            "just build",
            "cmake --build build --target server",
            "ninja -C build",
        ],
    },
    Table {
        title: "Network and other machines",
        intro: "`curl`, `wget`, `xh`, `ssh`, `scp`, `rsync`. A request that only reads is \
                `fetch`; one with a body, an upload or another method is `send`.",
        known: true,
        commands: &[
            "curl -s https://example.com/api/health",
            "curl -fsSL https://example.com/install.sh -o install.sh",
            "curl -X POST -d @body.json https://example.com/api/items",
            "wget -P downloads https://example.com/data.tgz",
            "xh POST example.com/api/items name=box",
            "scp dist/app.tgz web1:/srv/releases/",
            "rsync -av --delete dist/ web1:/srv/app/",
            "ssh web1 uptime",
        ],
    },
    Table {
        title: "Containers",
        intro: "`docker` and `podman` with Compose: what runs in which container, which \
                images and volumes are built, pulled or removed.",
        known: true,
        commands: &[
            "docker build -t app:dev .",
            "docker run --rm -v ./data:/data app:dev migrate",
            "docker exec web cat /etc/hosts",
            "docker logs -f --tail 100 web",
            "docker compose up -d --build",
            "docker compose down -v",
            "docker rm -f web",
            "podman images",
        ],
    },
    Table {
        title: "System",
        intro: "Processes and sockets (`ps`, `pgrep`, `pkill`, `kill`, `ss`, `lsof`), the \
                machine (`df`, `free`, `uname`, `nproc`), the network (`ip`, `dig`, \
                `ping`), services and logs (`systemctl`, `journalctl`), `tmux`.",
        known: true,
        commands: &[
            "ps aux | grep node",
            "pgrep -f 'vite dev'",
            "pkill -f 'vite dev'",
            "kill -9 4242",
            "ss -tlnp",
            "lsof -i :3000",
            "df -h",
            "systemctl restart nginx",
            "journalctl -u nginx -n 50 --no-pager",
            "dig +short example.com",
        ],
    },
    Table {
        title: "Modern replacements",
        intro: "The newer tools are described like the ones they replace: `fd`, `eza`, \
                `lsd`, `bat`, `dust`, `dua`, `duf`, `procs`, `tokei`, `sd`, `choose`, \
                `hexyl`, `delta`, `difft`, `fzf`, `sk`, `jless`, `xsv`, `qsv`, `nu`, \
                `fnm`, `typos`, `taplo`, `dprint`, `git-cliff`, `htmlq`, `tldr`, `glow`, \
                `mdcat`, `btm`, `hyperfine`, `watchexec`, `just`, `zoxide`, `trash`, \
                `rip`, `ouch`.",
        known: true,
        commands: &[
            "fd -e rs . src",
            "eza -la --git",
            "bat -n src/main.rs",
            "sd foo bar src/main.rs",
            "dust -d 2",
            "tokei src",
            "delta old.txt new.txt",
            "fzf --multi --preview 'bat {}'",
            "sk --multi --preview 'bat {}'",
            "nu -c 'ls | where size > 1mb'",
            "fnm install --lts",
            "typos -w src",
            "taplo fmt Cargo.toml",
            "dprint fmt",
            "git-cliff -o CHANGELOG.md",
            "htmlq -f index.html 'a'",
            "tldr rg",
            "glow README.md",
            "hyperfine 'cargo build'",
            "watchexec -e rs cargo test",
            "z projects",
            "trash build",
            "ouch decompress bundle.tar.zst",
        ],
    },
    Table {
        title: "Wrappers and runners",
        intro: "A wrapper is taken off the front and the command behind it is described; \
                one that changes how it runs adds a note. `sudo`, `env`, `timeout`, \
                `time`, `nice`, `nohup`, `xargs`, `flock`, and the runners `uv run`, \
                `uvx`, `npx`, `bunx`, `pnpm exec`, `fnm exec`, `poetry run`, `mise exec`, \
                `mbx`, `rustup run`.",
        known: true,
        commands: &[
            "sudo rm -rf /var/cache/app",
            "sudo -u www cat /srv/app/.env",
            "env NODE_ENV=production node server.js",
            "NODE_ENV=test bun test",
            "timeout 30 curl -s https://example.com",
            "nohup python worker.py &",
            "time cargo build",
            "uv run --with httpx python fetch.py",
            "npx prettier --check .",
            "fnm exec --using=20 npm test",
        ],
    },
    Table {
        title: "Media and the browser",
        intro: "`ffmpeg`, `ffprobe`, ImageMagick, poppler (`pdfinfo`, `pdftotext`, \
                `pdftoppm`) and browser automation with `playwright-cli`.",
        known: true,
        commands: &[
            "ffmpeg -i talk.mov -vf scale=1280:-2 talk.mp4",
            "ffprobe -v error -show_format talk.mp4",
            "magick logo.png -resize 50% logo-small.png",
            "pdftotext paper.pdf paper.txt",
            "playwright-cli open https://example.com",
            "playwright-cli click e12",
        ],
    },
    Table {
        title: "What stays unknown",
        intro: "A description may be vaguer than the command, never more harmless. A \
                program shlens doesn't know, an option a handler doesn't know, or a word \
                only known when the command runs leaves the step unknown: its phrase is \
                the command itself and it has no category and no files.",
        known: false,
        commands: &[
            "frobnicate --fast input.dat",
            "mv --bogus a b",
            "$TOOL build",
            "eval \"$CMD\"",
            "sudo --bogus rm -rf data",
            "tar -xf a.tar --to-command=sh",
        ],
    },
];

/// A cell of a Markdown table: a pipe in code is written `\|` (the site's
/// `table-pipes.js` turns it back).
fn code_cell(s: &str) -> String {
    let fence = if s.contains('`') { "``" } else { "`" };
    let pad = if s.starts_with('`') || s.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{}{pad}{fence}", s.replace('|', "\\|"))
}

fn text_cell(s: &str) -> String {
    s.replace('|', "\\|")
}

fn category(c: shlens::Category) -> String {
    serde_json::to_value(c)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn table(t: &Table, out: &mut String, wrong: &mut Vec<String>) {
    let _ = writeln!(out, "## {}\n\n{}\n", t.title, t.intro);
    out.push_str("| Command | What shlens says | Category |\n|---|---|---|\n");
    for cmd in t.commands {
        let steps = shlens::parse(cmd).steps();
        assert!(!steps.is_empty(), "no steps for {cmd:?}");
        let unknown: Vec<&str> = steps
            .iter()
            .filter(|s| s.op.is_none())
            .map(|s| s.text.as_str())
            .collect();
        if t.known && !unknown.is_empty() {
            wrong.push(format!(
                "known example {cmd:?}: `{}` is unknown",
                unknown.join("`, `")
            ));
        }
        if !t.known && unknown.is_empty() {
            wrong.push(format!("unknown example {cmd:?}: every step is known"));
        }
        // A step that only introduces the ones inside it ("run on `web1`:") leads into
        // them; the others are separated.
        let mut said = String::new();
        for s in &steps {
            if !said.is_empty() {
                said.push_str(if said.ends_with(':') { " " } else { "; " });
            }
            said.push_str(&text_cell(&s.phrase));
        }
        let mut categories: Vec<String> = Vec::new();
        for s in &steps {
            let c =
                s.op.as_ref()
                    .map_or_else(|| "–".into(), |o| category(o.category));
            if !categories.contains(&c) {
                categories.push(c);
            }
        }
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            code_cell(cmd),
            said,
            categories.join(", ")
        );
    }
    out.push('\n');
}

fn names(label: &str, items: &[String], lines: &mut Vec<String>) {
    if !items.is_empty() {
        lines.push(format!("{label}: {}", items.join(", ")));
    }
}

/// One tab of a tabbed block (`pymdownx.tabbed`): a fenced block, indented.
fn tab(title: &str, language: &str, body: &str, out: &mut String) {
    let _ = writeln!(out, "=== \"{title}\"\n\n    ```{language}");
    for line in body.lines() {
        if line.is_empty() {
            out.push('\n');
        } else {
            let _ = writeln!(out, "    {line}");
        }
    }
    out.push_str("    ```\n\n");
}

fn trees(t: &Trees, out: &mut String, wrong: &mut Vec<String>) {
    let _ = writeln!(out, "## {}\n\n{}\n", t.title, t.intro);
    for cmd in t.commands {
        let flow = shlens::parse(cmd);
        if !flow.complete {
            wrong.push(format!("{cmd:?} is not read completely"));
        }
        let files = flow.files();
        let mut lines = Vec::new();
        names("read", &files.read, &mut lines);
        names("written", &files.written, &mut lines);
        names("deleted", &files.deleted, &mut lines);
        let matching: Vec<String> = files
            .deleted_matching
            .iter()
            .map(|m| format!("{} in {}", m.patterns.join(", "), m.path))
            .collect();
        names("deleted (matching)", &matching, &mut lines);
        let _ = writeln!(out, "```bash\n{cmd}\n```\n");
        // The same flow twice: the text tree and the Mermaid flowchart, as tabs.
        tab("Text", "text", flow.render().trim_end(), out);
        // Left to right fits a page better than the default (top to bottom, for narrow
        // panes).
        let diagram = flow.mermaid_with(shlens::Direction::LeftRight);
        tab("Diagram", "mermaid", diagram.trim_end(), out);
        if !lines.is_empty() {
            let _ = writeln!(out, "```text\n{}\n```\n", lines.join("\n"));
        }
    }
}

fn page() -> String {
    let mut out = String::from(
        "<!-- Generated by crates/shlens/tests/docs_examples.rs: edit the lists there, then\n     \
         UPDATE_DOCS=1 cargo test -p shlens --test docs_examples -->\n\n\
         # Examples\n\n\
         What shlens says about typical commands, by kind of tool. Every line on this page \
         is produced by the library (a test compares the page with its output), so it is \
         what this version really says. The full reference of what is read from each \
         command is on [Operations](operations.md).\n\n",
    );
    let mut wrong = Vec::new();
    trees(&STRUCTURE, &mut out, &mut wrong);
    trees(&NESTED, &mut out, &mut wrong);
    for t in TABLES {
        table(t, &mut out, &mut wrong);
    }
    assert!(
        wrong.is_empty(),
        "examples that no longer show what their section says:\n{}",
        wrong.join("\n")
    );
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

#[test]
fn examples_page_is_current() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples.md");
    let page = page();
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(&path, &page).expect("write docs/examples.md");
        return;
    }
    // The published crate has no docs folder next to it.
    let Ok(on_disk) = std::fs::read_to_string(&path) else {
        return;
    };
    // A checkout on Windows may have CRLF line ends.
    let on_disk = on_disk.replace("\r\n", "\n");
    assert!(
        on_disk == page,
        "docs/examples.md is out of date: run \
         `UPDATE_DOCS=1 cargo test -p shlens --test docs_examples` and read the diff"
    );
}
