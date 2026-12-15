//! The modern replacements of the file tools: `fd` (`fdfind`), `eza` (`exa`), `lsd`,
//! `bat` (`batcat`), `dust`, `dua`, `duf`, `procs` and `tokei`, described like `find`,
//! `ls`, `cat`, `du`, `df` and `ps`. Options outside each tool's table leave the command
//! unknown; options that run a program (`fd -x`) say so.

use shlens::{Category, Details, Files, Step, Target};

/// The last step that is not inside an inner flow (the commands `fd -x`,
/// `hyperfine`, `watchexec`, `just -c` run are steps of their own).
fn step(cmd: &str) -> Step {
    let mut s = shlens::parse_with(cmd, Some("/home/me/proj")).steps();
    s.retain(|s| {
        !s.blocks
            .iter()
            .any(|b| matches!(b, shlens::Block::Inner { .. }))
    });
    s.pop().expect(cmd)
}

fn phrase(cmd: &str) -> String {
    let s = step(cmd);
    assert!(s.op.is_some(), "{cmd}: unknown");
    s.phrase
}

/// The phrase of the first step.
fn first(cmd: &str) -> String {
    shlens::parse_with(cmd, Some("/home/me/proj"))
        .steps()
        .remove(0)
        .phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn inputs(cmd: &str) -> Vec<String> {
    names(step(cmd).op.expect(cmd).inputs)
}

fn outputs(cmd: &str) -> Vec<String> {
    names(step(cmd).op.expect(cmd).outputs)
}

fn names(ts: Vec<Target>) -> Vec<String> {
    ts.into_iter()
        .map(|t| match t {
            Target::Path { resolved, .. } => resolved,
            Target::Stdin => "<stdin>".into(),
            Target::Stdout => "<stdout>".into(),
            Target::Matching(m) => format!("{}/{}", m.resolved, m.patterns.join("|")),
            other => format!("{other:?}"),
        })
        .collect()
}

fn files(cmd: &str) -> Files {
    shlens::parse_with(cmd, Some("/home/me/proj")).files()
}

fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

// ------------------------------------------------------------------ fd

#[test]
fn fd_finds_like_find() {
    assert_eq!(phrase("fd"), "find files under the current folder");
    assert_eq!(
        phrase("fd main"),
        "find files matching `main` under the current folder"
    );
    assert_eq!(phrase("fd -e rs . src"), "find `.rs` files under src");
    assert_eq!(
        phrase("fdfind -e rs -e .toml"),
        "find `.rs` and `.toml` files under the current folder"
    );
    assert_eq!(phrase("fd -g '*.rs' src"), "find `*.rs` files under src");
    assert_eq!(
        phrase("fd -tf -H test src tests"),
        "find files matching `test` under src and tests (including hidden files)"
    );
    assert_eq!(
        phrase("fd -td build"),
        "find folders matching `build` under the current folder"
    );
    assert_eq!(phrase("fd -tx . bin"), "find executable files under bin");
    assert_eq!(phrase("fd -te -td . src"), "find empty folders under src");
    assert_eq!(
        phrase("fd -u -d 2 -E node_modules conf"),
        "find files matching `conf` under the current folder (including hidden and ignored files, at most 2 levels deep, skipping `node_modules`)"
    );
    assert_eq!(
        phrase("fd -F a.b src"),
        "find files whose name contains `a.b` under src"
    );
    assert_eq!(
        phrase("fd --exact main.rs"),
        "find files named `main.rs` under the current folder"
    );
    assert_eq!(
        phrase("fd -l -e rs"),
        "find `.rs` files under the current folder (with details)"
    );
    assert_eq!(
        phrase("fd -i readme"),
        "find files matching `readme` under the current folder (ignoring case)"
    );
    assert_eq!(
        phrase("fd -e rs --search-path src --search-path lib"),
        "find `.rs` files under src and lib"
    );
    assert_eq!(category("fd -e rs"), Some(Category::Find));
    assert_eq!(
        inputs("fd -e rs . src lib"),
        ["/home/me/proj/src", "/home/me/proj/lib"]
    );
    assert_eq!(inputs("fd x"), ["/home/me/proj"]);
    assert_eq!(outputs("fd x"), ["<stdout>"]);
    match step("fd -g '*.rs' -tf").op.unwrap().details {
        Some(Details::Find { names, file_type }) => {
            assert_eq!(names, ["*.rs"]);
            assert_eq!(file_type.as_deref(), Some("file"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn fd_reads_options_like_clap() {
    // Options after operands, clusters, attached values.
    assert_eq!(
        phrase("fd main src -H"),
        "find files matching `main` under src (including hidden files)"
    );
    assert_eq!(
        phrase("fd -Htf main"),
        "find files matching `main` under the current folder (including hidden files)"
    );
    assert_eq!(
        phrase("fd -d3 x"),
        "find files matching `x` under the current folder (at most 3 levels deep)"
    );
    assert_eq!(
        phrase("fd --max-depth=3 x"),
        "find files matching `x` under the current folder (at most 3 levels deep)"
    );
    assert_eq!(phrase("fd -- -x src"), "find files matching `-x` under src");
    // The last of a switch and its negation counts.
    assert_eq!(
        phrase("fd -H --no-hidden x"),
        "find files matching `x` under the current folder"
    );
    unknown("fd --bogus x");
    unknown("fd --hidd x");
    unknown("fd -y x");
    unknown("fd --hidden=yes x");
    unknown("fd -d");
    unknown("fd -t bogus x");
    unknown("fd -t $T x");
    // The pattern may become several words.
    unknown("fd *.rs src");
    unknown("fd -E {a,b} x");
    assert_eq!(phrase("fd x src/*"), "find files matching `x` under src/*");
    // xargs appends words: they would be the pattern.
    unknown("ls | xargs fd");
    assert_eq!(phrase("fd --version"), "print the fd version");
    assert_eq!(phrase("fd -h"), "show the help of `fd`");
    // A file listing ignore patterns is read.
    assert_eq!(
        inputs("fd --ignore-file .myignore x"),
        ["/home/me/proj/.myignore", "/home/me/proj"]
    );
    // `-C` moves the search; the paths are relative to it.
    assert_eq!(
        phrase("fd -C sub -e rs . src"),
        "find `.rs` files under sub/src"
    );
    assert_eq!(inputs("fd -C sub -e rs . src"), ["/home/me/proj/sub/src"]);
    assert_eq!(inputs("fd -C sub x"), ["/home/me/proj/sub"]);
    // `--search-path` and path operands don't go together.
    unknown("fd --search-path a x b");
}

#[test]
fn fd_quiet_checks() {
    assert_eq!(
        phrase("fd -q -e lock"),
        "check whether there are `.lock` files under the current folder"
    );
    assert_eq!(category("fd -q -e lock"), Some(Category::Find));
}

#[test]
fn fd_exec_runs_a_command() {
    // The commands it runs are steps of their own (see `modern_nested.rs`): fd finds.
    assert_eq!(
        phrase("fd -e tmp -x rm"),
        "find `.tmp` files under the current folder"
    );
    assert_eq!(category("fd -e tmp -x rm"), Some(Category::Find));
    assert_eq!(
        phrase("fd -e rs -X wc -l"),
        "find `.rs` files under the current folder"
    );
    // `;` ends the command; options and operands may follow.
    assert_eq!(
        phrase("fd -x echo {} \\; -e rs . src"),
        "find `.rs` files under src"
    );
    assert_eq!(
        phrase("fd --exec echo a \\; --exec echo b \\; x"),
        "find files matching `x` under the current folder"
    );
    // A command shlens can't follow stays in the phrase: here the other placeholders.
    // Without `;` everything after `-x` belongs to the command, options too.
    assert_eq!(
        phrase("fd -e jpg -x convert {} -resize 50% {.}.png"),
        "find `.jpg` files under the current folder and run `convert {} -resize 50% {.}.png` on each"
    );
    assert_eq!(
        category("fd -e jpg -x convert {} -resize 50% {.}.png"),
        Some(Category::RunCode)
    );
    assert_eq!(
        phrase("fd -e rs -X wc -l {//}"),
        "find `.rs` files under the current folder and run `wc -l {//}` on all of them"
    );
    unknown("fd -x");
    unknown("fd --exec=rm x");
    unknown("fd -xrm x");
    assert_eq!(files("fd -e jpg -x convert {} {.}.png"), {
        let mut f = Files::default();
        f.read = vec!["/home/me/proj".into()];
        f
    });
}

// ------------------------------------------------------------------ eza, exa, lsd

#[test]
fn eza_lists_like_ls() {
    assert_eq!(phrase("eza"), "list the current folder");
    assert_eq!(
        phrase("eza -la src"),
        "list src (with details, including hidden files)"
    );
    assert_eq!(
        phrase("eza -l --git -s size -r src"),
        "list src (with details, sorted by `size`, reversed)"
    );
    assert_eq!(phrase("eza -D"), "list the current folder (only folders)");
    assert_eq!(phrase("eza -d src"), "show the entry for src");
    assert_eq!(
        phrase("eza -T -L 2 src"),
        "show the folder tree of src (2 levels deep)"
    );
    assert_eq!(
        phrase("eza --tree --level=3"),
        "show the folder tree of the current folder (3 levels deep)"
    );
    assert_eq!(
        phrase("eza -R -I '*.pyc|target' ."),
        "list the current folder (recursively, skipping `*.pyc|target`)"
    );
    assert_eq!(
        phrase("eza --git-ignore src"),
        "list src (skipping git-ignored files)"
    );
    assert_eq!(category("eza -la"), Some(Category::Find));
    assert_eq!(
        inputs("eza src lib"),
        ["/home/me/proj/src", "/home/me/proj/lib"]
    );
    assert_eq!(outputs("eza src"), ["<stdout>"]);
    // `-h` is the header row; the help is `-?`, the version `-v`.
    assert_eq!(phrase("eza -lh src"), "list src (with details)");
    assert_eq!(phrase("eza -v"), "print the eza version");
    assert_eq!(phrase("eza '-?'"), "show the help of `eza`");
    // An optional value is the next word when it is no option: it must be valid.
    assert_eq!(phrase("eza --color always src"), "list src");
    unknown("eza --color src");
    unknown("eza -F src");
    assert_eq!(phrase("eza -F -l src"), "list src (with details)");
    assert_eq!(phrase("eza --icons=always src"), "list src");
    unknown("eza --bogus");
    unknown("eza -y");
    unknown("eza --color-scale size src");
    // Names from the input.
    assert_eq!(
        phrase("ls | eza --stdin -l"),
        "list the files named in the input (with details)"
    );
    assert_eq!(inputs("ls | eza --stdin"), ["<stdin>"]);
    // Lines of code.
    assert_eq!(phrase("eza --code src"), "count the lines of code in src");
    assert_eq!(category("eza --code src"), Some(Category::Transform));
}

#[test]
fn exa_has_its_own_table() {
    assert_eq!(
        phrase("exa -la src"),
        "list src (with details, including hidden files)"
    );
    assert_eq!(
        phrase("exa -TL2 src"),
        "show the folder tree of src (2 levels deep)"
    );
    // exa's `--icons` and `-F` are switches.
    assert_eq!(phrase("exa --icons src"), "list src");
    assert_eq!(phrase("exa -F src"), "list src");
    assert_eq!(phrase("exa --colour=never src"), "list src");
    unknown("exa --stdin");
    unknown("exa --code src");
    unknown("exa -f");
}

#[test]
fn lsd_lists_like_ls() {
    assert_eq!(
        phrase("lsd -la src"),
        "list src (with details, including hidden files)"
    );
    assert_eq!(
        phrase("lsd -lt"),
        "list the current folder (with details, newest first)"
    );
    assert_eq!(phrase("lsd -S src"), "list src (largest first)");
    assert_eq!(
        phrase("lsd --tree --depth 2 src"),
        "show the folder tree of src (2 levels deep)"
    );
    assert_eq!(phrase("lsd -d src"), "show the entry for src");
    // `-h` is human-readable sizes; the help is `--help` only.
    assert_eq!(phrase("lsd -lh"), "list the current folder (with details)");
    assert_eq!(phrase("lsd --help"), "show the help of `lsd`");
    assert_eq!(phrase("lsd -V"), "print the lsd version");
    assert_eq!(
        inputs("lsd --config-file my.yaml src"),
        ["/home/me/proj/my.yaml", "/home/me/proj/src"]
    );
    unknown("lsd --bogus");
    unknown("lsd -T");
}

// ------------------------------------------------------------------ bat

#[test]
fn bat_shows_like_cat() {
    assert_eq!(phrase("bat src/main.rs"), "show src/main.rs");
    assert_eq!(
        phrase("batcat -n src/main.rs"),
        "show src/main.rs with line numbers"
    );
    assert_eq!(phrase("bat -p a.txt b.txt"), "show a.txt and b.txt");
    assert_eq!(first("bat -pp a.txt | head"), "read a.txt");
    assert_eq!(
        phrase("bat a.txt b.txt > all.txt"),
        "concatenate a.txt and b.txt, save to all.txt"
    );
    assert_eq!(
        phrase("bat -r 30:40 src/main.rs"),
        "show lines 30–40 of src/main.rs"
    );
    assert_eq!(
        phrase("bat --line-range=:40 src/main.rs"),
        "show lines 1–40 of src/main.rs"
    );
    assert_eq!(
        phrase("bat -r 40: src/main.rs"),
        "show src/main.rs from line 40 on"
    );
    assert_eq!(phrase("bat -r 7 src/main.rs"), "show line 7 of src/main.rs");
    assert_eq!(
        phrase("bat -r 30:+10 src/main.rs"),
        "show lines `30:+10` of src/main.rs"
    );
    assert_eq!(
        phrase("bat -d src/main.rs"),
        "show the changed lines of src/main.rs"
    );
    assert_eq!(phrase("bat -l json < data.txt"), "show data.txt");
    assert_eq!(phrase("cat x | bat -l json"), "pass the input through");
    assert_eq!(phrase("bat - a.txt"), "show the input and a.txt");
    assert_eq!(category("bat src/main.rs"), Some(Category::Read));
    assert_eq!(inputs("bat src/main.rs"), ["/home/me/proj/src/main.rs"]);
    assert_eq!(inputs("bat"), ["<stdin>"]);
    assert_eq!(outputs("bat x"), ["<stdout>"]);
    assert_eq!(
        phrase("bat --list-languages"),
        "list the languages of `bat`"
    );
    assert_eq!(phrase("bat --list-themes"), "list the themes of `bat`");
    assert_eq!(phrase("bat -V"), "print the bat version");
    unknown("bat --bogus x");
    unknown("bat -l");
    unknown("bat --list-themes --list-languages");
}

#[test]
fn bat_pager_and_config() {
    // A pager runs only when bat pages.
    assert_eq!(
        phrase("bat --pager 'less -RF' x"),
        "show x, paged with `less -RF`"
    );
    assert_eq!(
        category("bat --pager 'less -RF' x"),
        Some(Category::RunCode)
    );
    assert_eq!(
        shlens::parse("bat --pager 'less -RF' x | head").steps()[0]
            .op
            .as_ref()
            .map(|o| o.category),
        Some(Category::Read)
    );
    assert_eq!(
        category("bat --pager 'less -RF' --paging=never x"),
        Some(Category::Read)
    );
    assert_eq!(
        category("bat --pager 'less -RF' -P x"),
        Some(Category::Read)
    );
    assert_eq!(
        category("bat --pager 'less -RF' -pp x"),
        Some(Category::Read)
    );
    // The last of them counts.
    assert_eq!(
        shlens::parse("bat --pager 'less -RF' -pp --paging=always x | wc").steps()[0]
            .op
            .as_ref()
            .map(|o| o.category),
        Some(Category::RunCode)
    );
    assert_eq!(
        shlens::parse("bat --pager 'less -RF' --paging=always -pp x | wc").steps()[0]
            .op
            .as_ref()
            .map(|o| o.category),
        Some(Category::Read)
    );
    assert_eq!(
        category("bat --pager 'less -RF' --paging=always x > out.txt"),
        Some(Category::RunCode)
    );
    assert_eq!(category("bat --pager builtin x"), Some(Category::Read));
    // Configuration from the environment can add options and the pager.
    unknown("BAT_CONFIG_PATH=my.conf bat x");
    unknown("BAT_PAGER='sh -c x' bat x");
    unknown("env BAT_OPTS=--pager=x bat x");
    unknown("PAGER=more bat x");
    assert_eq!(phrase("BAT_THEME=ansi bat x"), "show x");
}

#[test]
fn bat_cache_and_files_it_writes() {
    assert_eq!(
        phrase("bat cache --build"),
        "rebuild the syntax and theme cache of `bat`"
    );
    assert_eq!(category("bat cache --build"), Some(Category::Write));
    assert_eq!(
        phrase("bat cache -b --source themes --target cache-out"),
        "rebuild the syntax and theme cache of `bat` from themes into cache-out"
    );
    assert_eq!(
        inputs("bat cache -b --source themes --target out"),
        ["/home/me/proj/themes"]
    );
    assert_eq!(
        outputs("bat cache -b --source themes --target out"),
        ["/home/me/proj/out"]
    );
    assert_eq!(
        phrase("bat cache --clear"),
        "clear the syntax and theme cache of `bat`"
    );
    assert_eq!(category("bat cache --clear"), Some(Category::Delete));
    // Alone, `cache` may be a file to show.
    unknown("bat cache");
    unknown("bat cache -b -c");
    unknown("bat cache --bogus");
    assert_eq!(phrase("bat x cache"), "show x and cache");
    assert_eq!(
        phrase("bat --generate-config-file"),
        "write a default config file for `bat`"
    );
    assert_eq!(
        category("bat --generate-config-file"),
        Some(Category::Write)
    );
    assert_eq!(
        phrase("bat --config-file"),
        "print the path of the config file of `bat`"
    );
}

// ------------------------------------------------------------------ dust, dua, duf

#[test]
fn dust_and_dua_show_disk_usage() {
    assert_eq!(phrase("dust"), "show the disk usage of the current folder");
    assert_eq!(phrase("dust target"), "show the disk usage of target");
    assert_eq!(
        phrase("dust -d 2 -n 20 target src"),
        "show the disk usage of target and src (2 levels deep, the 20 largest entries)"
    );
    assert_eq!(
        phrase("dust -F -X node_modules ."),
        "show the disk usage of the current folder (only files, skipping node_modules)"
    );
    assert_eq!(
        phrase("dust -e '\\.png$'"),
        "show the disk usage of the current folder (only paths matching `\\.png$`)"
    );
    assert_eq!(category("dust target"), Some(Category::Find));
    assert_eq!(inputs("dust target"), ["/home/me/proj/target"]);
    assert_eq!(inputs("dust"), ["/home/me/proj"]);
    assert_eq!(
        inputs("dust --files-from list.txt"),
        ["/home/me/proj/list.txt"]
    );
    assert_eq!(
        phrase("dust --files-from list.txt"),
        "show the disk usage of the paths listed in list.txt"
    );
    assert_eq!(inputs("find . | dust --files-from -"), ["<stdin>"]);
    assert_eq!(
        inputs("dust --config d.toml -I ignore.txt src"),
        [
            "/home/me/proj/d.toml",
            "/home/me/proj/ignore.txt",
            "/home/me/proj/src"
        ]
    );
    unknown("dust --bogus");
    unknown("dust -d");

    assert_eq!(phrase("dua"), "show the disk usage of the current folder");
    assert_eq!(
        phrase("dua src target"),
        "show the disk usage of src and target"
    );
    assert_eq!(
        phrase("dua a -d 2 src"),
        "show the disk usage of src (2 levels deep)"
    );
    assert_eq!(
        phrase("dua aggregate --import snap.bin"),
        "show the disk usage recorded in snap.bin"
    );
    assert_eq!(
        inputs("dua aggregate --import snap.bin"),
        ["/home/me/proj/snap.bin"]
    );
    assert_eq!(
        outputs("dua --log-file dua.log src"),
        ["<stdout>", "/home/me/proj/dua.log"]
    );
    // The interactive view can delete what it shows.
    assert_eq!(
        phrase("dua i"),
        "browse the disk usage of the current folder interactively (it can delete entries)"
    );
    assert_eq!(
        phrase("dua interactive target"),
        "browse the disk usage of target interactively (it can delete entries)"
    );
    assert_eq!(category("dua i target"), Some(Category::Delete));
    assert_eq!(files("dua i target").deleted_matching.len(), 1);
    assert_eq!(
        outputs("dua i --export snap.bin src")[1],
        "/home/me/proj/snap.bin"
    );
    assert_eq!(category("dua clean"), Some(Category::Delete));
    assert_eq!(
        phrase("dua clean -d 3 ~/code"),
        "find disposable folders under ~/code (3 levels deep) to delete interactively"
    );
    unknown("dua -d 2 src");
    unknown("dua flamegraph src");
    unknown("DUA_LOG_FILE=x dua src");
    unknown("dua --bogus");
}

#[test]
fn duf_shows_free_space() {
    assert_eq!(
        phrase("duf"),
        "show the free disk space of all file systems"
    );
    assert_eq!(phrase("duf /home"), "show the free disk space of /home");
    assert_eq!(
        phrase("duf -inodes"),
        "show the free inodes of all file systems"
    );
    assert_eq!(
        phrase("duf --only local -json"),
        "show the free disk space of all file systems"
    );
    assert_eq!(
        phrase("duf -only=local /home"),
        "show the free disk space of /home"
    );
    assert_eq!(category("duf"), Some(Category::Read));
    // Go's flag package stops at the first operand.
    assert_eq!(
        phrase("duf /home -json"),
        "show the free disk space of /home and -json"
    );
    assert_eq!(phrase("duf -version"), "print the duf version");
    assert_eq!(phrase("duf -h"), "show the help of `duf`");
    unknown("duf -bogus");
    unknown("duf -json=maybe");
    unknown("duf -only");
}

// ------------------------------------------------------------------ procs, tokei

#[test]
fn procs_lists_like_ps() {
    assert_eq!(phrase("procs"), "list all processes");
    assert_eq!(
        phrase("procs python"),
        "list the processes matching `python`"
    );
    assert_eq!(
        phrase("procs -o zsh bash"),
        "list the processes matching `zsh` or `bash`"
    );
    assert_eq!(phrase("procs -t"), "list all processes (as a tree)");
    assert_eq!(
        phrase("procs -w nginx"),
        "watch the processes matching `nginx`"
    );
    assert_eq!(
        phrase("procs --sortd cpu"),
        "list all processes (sorted by `cpu`, descending)"
    );
    assert_eq!(category("procs"), Some(Category::Find));
    assert_eq!(
        phrase("procs --gen-config"),
        "print a sample config of `procs`"
    );
    assert_eq!(
        phrase("procs --gen-completion-out zsh"),
        "print the zsh completion script of `procs`"
    );
    assert_eq!(
        phrase("procs --gen-completion bash"),
        "write the bash completion script of `procs` to procs.bash"
    );
    assert_eq!(
        category("procs --gen-completion bash"),
        Some(Category::Write)
    );
    assert_eq!(
        outputs("procs --gen-completion zsh"),
        ["/home/me/proj/_procs"]
    );
    // A config file can name the pager.
    unknown("procs --load-config p.toml");
    assert_eq!(inputs("procs --procfs /proc2"), ["/proc2"]);
    unknown("procs --gen-completion bogus");
    // procs checks its modes in a fixed order.
    assert_eq!(
        category("procs --list --gen-completion bash"),
        Some(Category::Print)
    );
    assert_eq!(
        category("procs --gen-man-page --gen-completion bash"),
        Some(Category::Write)
    );
    unknown("PAGER=x procs");
    unknown("procs --bogus");
}

#[test]
fn tokei_counts_lines_of_code() {
    assert_eq!(
        phrase("tokei"),
        "count the lines of code in the current folder"
    );
    assert_eq!(
        phrase("tokei src tests"),
        "count the lines of code in src and tests"
    );
    assert_eq!(
        phrase("tokei -f -e vendor -t Rust,Python src"),
        "count the lines of code in src (per file, skipping `vendor`, only Rust,Python)"
    );
    assert_eq!(
        phrase("tokei --hidden --no-ignore"),
        "count the lines of code in the current folder (including hidden and ignored files)"
    );
    assert_eq!(
        phrase("tokei -o json src"),
        "count the lines of code in src (as JSON)"
    );
    assert_eq!(category("tokei src"), Some(Category::Transform));
    assert_eq!(inputs("tokei src"), ["/home/me/proj/src"]);
    assert_eq!(outputs("tokei src"), ["<stdout>"]);
    assert_eq!(phrase("tokei -l"), "list the languages of `tokei`");
    // What `-i` does with the stats of an earlier run could not be made out.
    unknown("tokei -i stats.json");
    unknown("tokei --bogus");
    unknown("tokei -o");
}
