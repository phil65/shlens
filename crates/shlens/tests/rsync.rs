//! `rsync`: copies between this machine and another one (`host:path` over a remote shell,
//! `host::module` and `rsync://` from a daemon) or between local paths. Remote paths are
//! no files of this machine; local sources are read, a local destination is written, and
//! what `--delete`, `--remove-source-files` and `-n` change is said.

use shlens::{Category, Files, Matching, Target};

fn step(cmd: &str) -> shlens::Step {
    let mut s = shlens::parse_with(cmd, Some("/home/me/proj")).steps();
    assert_eq!(s.len(), 1, "{cmd}");
    s.remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn short(cmd: &str) -> String {
    step(cmd).short
}

fn files(cmd: &str) -> Files {
    shlens::parse_with(cmd, Some("/home/me/proj")).files()
}

fn inputs(cmd: &str) -> Vec<Target> {
    step(cmd).op.expect(cmd).inputs
}

fn unknown(cmd: &str) {
    let s = step(cmd);
    assert!(s.op.is_none(), "{cmd}: {}", s.phrase);
}

fn read(paths: &[&str]) -> Files {
    let mut f = Files::default();
    f.read = paths.iter().map(|p| p.to_string()).collect();
    f
}

fn read_written(r: &[&str], w: &[&str]) -> Files {
    let mut f = read(r);
    f.written = w.iter().map(|p| p.to_string()).collect();
    f
}

// ------------------------------------------------------------------ directions

#[test]
fn uploads_are_sent() {
    let cmd = "rsync -a src/ web1:/srv/app/";
    assert_eq!(
        phrase(cmd),
        "upload src/ to `web1:/srv/app/` (with everything inside)"
    );
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(short(cmd), "upload to `web1`");
    // The remote path is no file here.
    assert_eq!(files(cmd), read(&["/home/me/proj/src/"]));
    assert_eq!(
        phrase("rsync -vz report.txt deploy@web1:reports/"),
        "upload report.txt to `deploy@web1:reports/`"
    );
    assert_eq!(
        short("rsync report.txt deploy@web1:"),
        "upload to `deploy@web1`"
    );
    // A daemon: `host::module` and `rsync://`.
    assert_eq!(
        category("rsync -a data/ web1::backup/app/"),
        Some(Category::Send)
    );
    assert_eq!(short("rsync -a data/ web1::backup/"), "upload to `web1`");
    assert_eq!(
        phrase("rsync -a data/ rsync://web1:8730/backup/"),
        "upload data/ to `rsync://web1:8730/backup/` (with everything inside)"
    );
    assert_eq!(
        short("rsync -a data/ rsync://web1/backup/"),
        "upload to `web1`"
    );
}

#[test]
fn downloads_are_fetched() {
    let cmd = "rsync -av web1:/var/log/app/ logs/";
    assert_eq!(
        phrase(cmd),
        "download `web1:/var/log/app/` to logs/ (with everything inside)"
    );
    assert_eq!(category(cmd), Some(Category::Fetch));
    assert_eq!(short(cmd), "download from `web1`");
    assert_eq!(files(cmd), read_written(&[], &["/home/me/proj/logs/"]));
    // More sources from the same host.
    assert_eq!(
        phrase("rsync web1:/etc/app.conf :/etc/hosts conf/"),
        "download `web1:/etc/app.conf` and `:/etc/hosts` to conf/"
    );
    assert_eq!(
        category("rsync -a rsync://web1/backup/app/ restore/"),
        Some(Category::Fetch)
    );
}

#[test]
fn local_copies_write() {
    let cmd = "rsync -a src/ backup/";
    assert_eq!(phrase(cmd), "copy src/ to backup/ (with everything inside)");
    assert_eq!(category(cmd), Some(Category::Write));
    assert_eq!(
        files(cmd),
        read_written(&["/home/me/proj/src/"], &["/home/me/proj/backup/"])
    );
    // A colon after a slash is part of a local name.
    assert_eq!(phrase("rsync ./a:b backup/"), "copy ./a:b to backup/");
    assert_eq!(category("rsync dir/a:b backup/"), Some(Category::Write));
    // `--no-r` after `-a` turns the recursion off again.
    assert_eq!(
        phrase("rsync -a --no-r src/ backup/"),
        "copy src/ to backup/"
    );
    assert_eq!(
        phrase("rsync --no-r -a src/ backup/"),
        "copy src/ to backup/ (with everything inside)"
    );
}

#[test]
fn listing() {
    assert_eq!(phrase("rsync web1:/srv/"), "list `web1:/srv/`");
    assert_eq!(category("rsync web1:/srv/"), Some(Category::Fetch));
    assert_eq!(
        phrase("rsync -r data/"),
        "list data/ (with everything inside)"
    );
    assert_eq!(category("rsync -r data/"), Some(Category::Find));
    assert_eq!(files("rsync -r data/"), read(&["/home/me/proj/data/"]));
    // `--list-only` lists the sources instead of copying them.
    let cmd = "rsync -a --list-only src/ backup/";
    assert_eq!(phrase(cmd), "list src/ (with everything inside)");
    assert_eq!(files(cmd), read(&["/home/me/proj/src/"]));
}

// ------------------------------------------------------------------ what changes

#[test]
fn delete_at_the_destination() {
    // On another machine: still sent, and said.
    let cmd = "rsync -a --delete src/ web1:/srv/app/";
    assert_eq!(
        phrase(cmd),
        "upload src/ to `web1:/srv/app/` (with everything inside), deleting the files there that are not in the source"
    );
    assert_eq!(category(cmd), Some(Category::Send));
    // Here: the entries of the destination may be deleted (and the rest rewritten).
    let cmd = "rsync -a --delete src/ backup/";
    assert_eq!(
        phrase(cmd),
        "copy src/ to backup/ (with everything inside), deleting the files in backup/ that are not in the source"
    );
    assert_eq!(category(cmd), Some(Category::Delete));
    let f = files(cmd);
    assert_eq!(f.read, ["/home/me/proj/src/"]);
    assert_eq!(f.deleted, Vec::<String>::new());
    let [m]: [Matching; 1] = f.deleted_matching.try_into().unwrap();
    assert_eq!(m.path, "backup/");
    assert_eq!(m.resolved, "/home/me/proj/backup/");
    assert!(m.patterns.is_empty() && m.file_type.is_none() && m.recursive);
    assert_eq!(m.conditions, ["not in the source"]);
    assert_eq!(
        category("rsync -a --delete web1:/srv/app/ mirror/"),
        Some(Category::Delete)
    );
    for opt in [
        "--del",
        "--delete-before",
        "--delete-during",
        "--delete-delay",
        "--delete-after",
        "--delete-excluded",
        "--delete-missing-args",
    ] {
        let cmd = format!("rsync -a {opt} src/ backup/");
        assert_eq!(category(&cmd), Some(Category::Delete), "{cmd}");
    }
}

#[test]
fn remove_source_files_is_a_move() {
    let cmd = "rsync -a --remove-source-files out/ web1:/srv/inbox/";
    assert_eq!(
        phrase(cmd),
        "move out/ to `web1:/srv/inbox/` (with everything inside)"
    );
    assert_eq!(category(cmd), Some(Category::Move));
    let f = files(cmd);
    assert_eq!(f.deleted, ["/home/me/proj/out/"]);
    assert!(f.read.is_empty(), "{:?}", f.read);
    let cmd = "rsync --remove-sent-files report.txt archive/";
    assert_eq!(phrase(cmd), "move report.txt to archive/");
    assert_eq!(category(cmd), Some(Category::Move));
    let f = files(cmd);
    assert_eq!(f.deleted, ["/home/me/proj/report.txt"]);
    assert_eq!(f.written, ["/home/me/proj/archive/"]);
    // The files deleted are on the other machine: it is changed.
    let cmd = "rsync -a --remove-source-files web1:/srv/outbox/ inbox/";
    assert_eq!(
        phrase(cmd),
        "move `web1:/srv/outbox/` to inbox/ (with everything inside)"
    );
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(files(cmd), read_written(&[], &["/home/me/proj/inbox/"]));
    // Both: deleting here wins.
    assert_eq!(
        category("rsync -a --remove-source-files --delete src/ backup/"),
        Some(Category::Delete)
    );
}

#[test]
fn dry_runs_change_nothing() {
    let cmd = "rsync -an --delete src/ backup/";
    assert_eq!(
        phrase(cmd),
        "show what `rsync -an --delete src/ backup/` would do"
    );
    assert_eq!(category(cmd), Some(Category::Other));
    assert_eq!(
        files(cmd),
        read(&["/home/me/proj/src/", "/home/me/proj/backup/"])
    );
    // The other machine is still asked.
    let cmd = "rsync -a --dry-run src/ web1:/srv/app/";
    assert_eq!(category(cmd), Some(Category::Fetch));
    assert_eq!(files(cmd), read(&["/home/me/proj/src/"]));
    assert_eq!(
        category("rsync -n --remove-source-files web1:/x/ y/"),
        Some(Category::Fetch)
    );
    // A command run there is not a plain read.
    assert_eq!(
        category("rsync -n --rsync-path='sudo rsync' web1:/x/ y/"),
        Some(Category::Send)
    );
}

// ------------------------------------------------------------------ programs

#[test]
fn remote_shell() {
    let cmd = "rsync -a -e 'ssh -p 2222 -i deploy.key' src/ web1:/srv/";
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(
        files(cmd),
        read(&["/home/me/proj/deploy.key", "/home/me/proj/src/"])
    );
    assert_eq!(
        category("rsync -e ssh src/ web1:/srv/"),
        Some(Category::Send)
    );
    assert_eq!(
        category("rsync --rsh=/usr/bin/ssh src/ web1:/srv/"),
        Some(Category::Send)
    );
    // `-o` (`--owner`) takes no value: `=x` is no option.
    unknown("rsync -essh -o=x src/ web1:/srv/");
    assert_eq!(
        category("RSYNC_RSH='ssh -p 2222' rsync src/ web1:/srv/"),
        Some(Category::Send)
    );
    // Another program, or ssh running one, is not described.
    unknown("rsync -e 'ssh -o ProxyCommand=nc' src/ web1:/srv/");
    unknown("rsync -e 'docker exec -i' src/ app:/srv/");
    unknown("rsync -e 'ssh -L 8080:localhost:80' src/ web1:/srv/");
    unknown("rsync -e 'ssh web2' src/ web1:/srv/");
    unknown("rsync -e \"$RSH\" src/ web1:/srv/");
    unknown("rsync -e 'ssh -o \"User x\"' src/ web1:/srv/");
    unknown("RSYNC_RSH=nc rsync src/ web1:/srv/");
    unknown("RSYNC_CONNECT_PROG='nc %H 873' rsync src/ web1::backup/");
}

#[test]
fn rsync_path_runs_a_command_there() {
    let cmd = "rsync -a --rsync-path='sudo rsync' web1:/etc/app/ conf/";
    assert_eq!(
        phrase(cmd),
        "download `web1:/etc/app/` to conf/ (with everything inside), running `sudo rsync` on `web1`"
    );
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(files(cmd), read_written(&[], &["/home/me/proj/conf/"]));
}

// ------------------------------------------------------------------ files of options

#[test]
fn files_of_options() {
    let cmd = "rsync -a --exclude-from=.rsyncignore --log-file=sync.log src/ web1:/srv/";
    assert_eq!(
        files(cmd),
        read_written(
            &["/home/me/proj/.rsyncignore", "/home/me/proj/src/"],
            &["/home/me/proj/sync.log"]
        )
    );
    assert_eq!(
        files("rsync -a --files-from list.txt --password-file pw.txt src/ web1::backup/"),
        read(&[
            "/home/me/proj/list.txt",
            "/home/me/proj/pw.txt",
            "/home/me/proj/src/"
        ])
    );
    assert_eq!(
        phrase("rsync -a --files-from=list.txt src/ backup/"),
        "copy the files listed in list.txt from src/ to backup/ (with everything inside)"
    );
    // A list on the other machine, or the input.
    assert_eq!(
        files("rsync -a --files-from=web1:/srv/list.txt web1:/srv/ backup/").read,
        Vec::<String>::new()
    );
    assert_eq!(
        inputs("rsync -a --files-from=- src/ web1:/srv/")[0],
        Target::Stdin
    );
    assert_eq!(
        files("rsync -a --include-from rules.txt --filter='merge more.rules' src/ dst/").read,
        [
            "/home/me/proj/rules.txt",
            "/home/me/proj/more.rules",
            "/home/me/proj/src/"
        ]
    );
    assert_eq!(
        files("rsync -a --write-batch=changes src/ dst/").written,
        [
            "/home/me/proj/changes",
            "/home/me/proj/changes.sh",
            "/home/me/proj/dst/"
        ]
    );
    // Folders of the receiving side: files here when it is this machine.
    let f = files("rsync -a --backup-dir=/var/backups/app --link-dest=/srv/prev src/ dst/");
    assert_eq!(f.read, ["/srv/prev", "/home/me/proj/src/"]);
    assert_eq!(f.written, ["/var/backups/app", "/home/me/proj/dst/"]);
    assert_eq!(
        files("rsync -a --backup-dir=/var/backups/app --link-dest=../prev src/ web1:/srv/"),
        read(&["/home/me/proj/src/"])
    );
    assert_eq!(
        files("rsync -a -T /tmp/rs --partial-dir=.partial src/ dst/").written,
        ["/tmp/rs", "/home/me/proj/dst/"]
    );
    // Relative to the destination folder, or where they can't be named: unknown.
    unknown("rsync -a --link-dest=../prev src/ dst/");
    unknown("rsync -a --temp-dir=tmp src/ dst/");
    // What `--delete` and `--remove-source-files` don't let a step say.
    unknown("rsync -a --delete --log-file=sync.log src/ dst/");
    unknown("rsync -a --remove-source-files --exclude-from=x src/ web1:/srv/");
    // Batches: the destination is not changed, or the source is the batch.
    unknown("rsync -a --only-write-batch=changes src/ dst/");
    unknown("rsync -a --read-batch=changes dst/");
}

// ------------------------------------------------------------------ options

#[test]
fn every_option_must_be_known() {
    unknown("rsync --bogus src/ dst/");
    // No abbreviations.
    unknown("rsync --dry src/ dst/");
    unknown("rsync -Z src/ dst/");
    // A value missing at the end.
    unknown("rsync src/ dst/ --exclude");
    // Options sent to the other side, daemon and server modes.
    unknown("rsync -M--fake-super src/ web1:/srv/");
    unknown("rsync --daemon");
    unknown("rsync --server --sender . src/");
    // A switch given a value.
    unknown("rsync --archive=1 src/ dst/");
    // Negations rsync doesn't have.
    unknown("rsync --no-delete src/ dst/");
}

#[test]
fn option_forms() {
    assert_eq!(
        phrase("rsync -avz --exclude __pycache__ --exclude=*.log src/ dst/"),
        "copy src/ to dst/ (with everything inside)"
    );
    // Options may follow the operands; `--` ends them.
    assert_eq!(
        category("rsync src/ web1:/srv/ --delete"),
        Some(Category::Send)
    );
    assert_eq!(phrase("rsync -- -a dst/"), "copy -a to dst/");
    // Short values attached, with or without `=`.
    assert_eq!(
        category("rsync -B1024 -@=5 src/ dst/"),
        Some(Category::Write)
    );
    // An unquoted glob as a word of its own may become several words.
    unknown("rsync --exclude *.pyc src/ dst/");
    unknown("rsync --exclude $PATTERNS src/ dst/");
    unknown("rsync --log-file=$LOG src/ dst/");
    assert_eq!(phrase("rsync --help"), "show the help of `rsync`");
    assert_eq!(phrase("rsync -h"), "show the help of `rsync`");
    // With more, `-h` is `--human-readable`.
    assert_eq!(
        phrase("rsync -ah src/ dst/"),
        "copy src/ to dst/ (with everything inside)"
    );
    assert_eq!(phrase("rsync --version"), "print the rsync version");
}

#[test]
fn operands_that_cant_be_told() {
    // Local or remote is not known.
    unknown("rsync $SRC dst/");
    unknown("rsync src/ \"$DEST\"");
    unknown("rsync src/ dst/{a,b}");
    unknown("rsync src/ *.d");
    // rsync refuses these.
    unknown("rsync web1:/a web2:/b");
    unknown("rsync src/ web1:/a web1:/b");
    unknown("rsync web1:/a web2:/b dst/");
    unknown("rsync web1:/a src dst/");
    unknown("rsync");
    // Operands added by xargs.
    let s = shlens::parse("ls | xargs -I{} rsync {} web1:/srv/").steps();
    assert!(s[1].op.is_none(), "{}", s[1].phrase);
}

#[test]
fn incomplete_commands_never_fail() {
    for cmd in [
        "rsync -e",
        "rsync --rsh",
        "rsync -e ''",
        "rsync -e ' '",
        "rsync --files-from",
        "rsync -a src/ web1:",
        "rsync -a src/ :",
        "rsync rsync://",
        "rsync ::",
        "rsync -T",
        "rsync --filter=",
        "rsync --filter='merge'",
    ] {
        let _ = shlens::parse(cmd).steps();
    }
}

// ------------------------------------------------------------------ review findings

#[test]
fn a_single_glob_may_be_several_operands() {
    // `dir/*` expanded to two paths copies one into the other: not a listing.
    unknown("rsync --delete dir/*");
    unknown("rsync *.txt");
    // With `--list-only` it lists whatever it expands to.
    assert_eq!(category("rsync --list-only *.txt"), Some(Category::Find));
    // Sources may be globs.
    assert_eq!(category("rsync *.txt web1:/srv/"), Some(Category::Send));
}

#[test]
fn an_empty_attached_value_takes_no_word() {
    // `-e=` is an empty remote shell; `ssh` is an operand then.
    unknown("rsync -e= ssh src/ web1:/srv/");
    // `-f=` is an empty rule (ignored): /etc/hosts stays a source.
    assert_eq!(
        phrase("rsync -f= /etc/hosts backup/"),
        "copy /etc/hosts to backup/"
    );
    // `=` after a short option is dropped (`-e=ssh` is `-e ssh`).
    assert_eq!(
        category("rsync -e=ssh src/ web1:/srv/"),
        Some(Category::Send)
    );
}

#[test]
fn partial_dir_outside_the_destination() {
    unknown("rsync -a --partial-dir=../staging src/ dst/");
    unknown("rsync -a --partial-dir=tmp/../../x src/ dst/");
    assert_eq!(
        category("rsync -a --partial-dir=.partial src/ dst/"),
        Some(Category::Write)
    );
}

#[test]
fn stdin_of_options() {
    // A merge file `-` is the input (rsync reads the rules from stdin).
    assert_eq!(inputs("rsync -a -f 'merge -' src/ dst/")[0], Target::Stdin);
    // `--write-batch=-` writes the files `-` and `-.sh` (checked with rsync 3.5.2).
    assert_eq!(
        files("rsync -a --write-batch=- src/ dst/").written,
        [
            "/home/me/proj/-",
            "/home/me/proj/-.sh",
            "/home/me/proj/dst/"
        ]
    );
    // A move keeps the input as an input.
    let i = inputs("rsync -a --remove-source-files --files-from=- src/ dst/");
    assert!(i.contains(&Target::Stdin), "{i:?}");
}

#[test]
fn remote_shell_with_other_whitespace() {
    // rsync keeps a tab inside the word (`-p` gets `2222<TAB>-oX`): not read here.
    unknown("rsync -e \"ssh -p 2222\t-oProxyCommand=sh\" src/ web1:/srv/");
    unknown(
        "rsync -e 'ssh -p 2222
-oProxyCommand=sh' src/ web1:/srv/",
    );
}
