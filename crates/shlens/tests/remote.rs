//! Commands that run on another machine: `ssh host '…'` runs its command string in a
//! shell on the host, described step by step as an inner flow whose steps carry an `ssh`
//! wrapper ("on `web1`"); `scp` copies between this machine and others. Paths on the
//! other machine are never files of this one: `files()` leaves them out, and they are not
//! resolved against the local working directory.

use shlens::{Block, Category, Files, Step};

fn steps(cmd: &str) -> Vec<Step> {
    shlens::parse(cmd).steps()
}

fn phrases(cmd: &str) -> Vec<String> {
    steps(cmd).into_iter().map(|s| s.phrase).collect()
}

fn phrase(cmd: &str) -> String {
    steps(cmd).remove(0).phrase
}

fn category(cmd: &str) -> Option<Category> {
    steps(cmd).remove(0).op.map(|o| o.category)
}

fn argvs(cmd: &str) -> Vec<Vec<String>> {
    steps(cmd).into_iter().map(|s| s.argv).collect()
}

fn files(cmd: &str) -> Files {
    shlens::parse_with(cmd, Some("/home/me/proj")).files()
}

fn none() -> Files {
    Files::default()
}

fn read(paths: &[&str]) -> Files {
    let mut f = Files::default();
    f.read = paths.iter().map(|p| p.to_string()).collect();
    f
}

fn written(paths: &[&str]) -> Files {
    let mut f = Files::default();
    f.written = paths.iter().map(|p| p.to_string()).collect();
    f
}

/// The ssh command is known but its command string is not parsed (no inner steps).
fn quoted(cmd: &str, expected: &str) {
    let s = steps(cmd);
    assert!(
        s.iter().all(|s| host(s).is_none()),
        "{cmd}: {:?}",
        phrases(cmd)
    );
    let ssh = s
        .iter()
        .find(|s| s.argv.first().is_some_and(|a| a == "ssh"))
        .unwrap();
    assert_eq!(ssh.phrase, expected, "{cmd}");
    assert_eq!(ssh.op.as_ref().map(|o| o.category), Some(Category::Send));
}

/// Unknown: no operation, no inner flow.
fn unknown(cmd: &str) {
    let s = steps(cmd);
    assert_eq!(s.len(), 1, "{cmd}: {:?}", phrases(cmd));
    assert!(s[0].op.is_none(), "{cmd}: {}", s[0].phrase);
}

fn host(s: &Step) -> Option<String> {
    s.wrappers
        .iter()
        .find(|w| w.name == "ssh")
        .and_then(|w| w.note.clone())
}

// ------------------------------------------------------------------ the inner flow

#[test]
fn the_command_string_is_a_flow_on_the_host() {
    let cmd = "ssh web1 'cd /srv/app && rm -rf cache'";
    assert_eq!(
        phrases(cmd),
        [
            "run on `web1`:",
            "go to /srv/app, on `web1`",
            "delete cache (with everything inside), on `web1`",
        ]
    );
    let s = steps(cmd);
    assert_eq!(s[0].argv, ["ssh", "web1", "cd /srv/app && rm -rf cache"]);
    assert!(s[0].wrappers.is_empty());
    assert_eq!(s[1].argv, ["cd", "/srv/app"]);
    assert_eq!(s[2].argv, ["rm", "-rf", "cache"]);
    for inner in &s[1..] {
        assert_eq!(inner.blocks.len(), 1);
        assert!(
            matches!(&inner.blocks[0], Block::Inner { of, each: None, span } if *of == s[0].id && *span == s[0].span),
            "{:?}",
            inner.blocks
        );
        assert_eq!(host(inner).as_deref(), Some("on `web1`"));
        let w = &inner.wrappers[0];
        assert_eq!(w.name, "ssh");
        let args: Vec<&str> = w.args.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(args, ["web1"]);
    }
    assert_eq!(s[2].op.as_ref().unwrap().category, Category::Delete);
    assert_eq!(s[2].cwd.as_deref(), Some("/srv/app"));
    assert_eq!(shlens::parse(cmd).summary(), "delete cache on `web1`");
}

#[test]
fn remote_steps_keep_their_categories_and_the_ssh_step_sends() {
    let s = steps("ssh web1 'rm -rf /tmp/x; touch /tmp/y; cat /etc/hosts'");
    let cats: Vec<Option<Category>> = s
        .iter()
        .map(|s| s.op.as_ref().map(|o| o.category))
        .collect();
    assert_eq!(
        cats,
        [
            Some(Category::Send),
            Some(Category::Delete),
            Some(Category::Write),
            Some(Category::Read),
        ]
    );
    // Something unknown runs there: it may change anything.
    assert_eq!(category("ssh web1 'mytool --apply'"), Some(Category::Send));
    assert_eq!(
        phrases("ssh web1 'mytool --apply'"),
        ["run on `web1`:", "run `mytool --apply`, on `web1`"]
    );
    assert_eq!(
        category("ssh web1 'systemctl restart app'"),
        Some(Category::Send)
    );
    assert_eq!(
        category("ssh web1 'python3 deploy.py'"),
        Some(Category::Send)
    );
}

#[test]
fn only_reading_there_is_fetching() {
    for cmd in [
        "ssh web1 'cat /etc/os-release'",
        "ssh web1 'df -h; free -m; uptime'",
        "ssh web1 'cd /srv/app && git log -3 && ls -la'",
        "ssh web1 'journalctl -u app -n 50 --no-pager | grep -i error'",
        "ssh -o BatchMode=yes deploy@build-host 'docker ps'",
    ] {
        assert_eq!(category(cmd), Some(Category::Fetch), "{cmd}");
    }
    // Writing a file there, also by a redirect, is no longer only reading.
    assert_eq!(category("ssh web1 'date > /tmp/now'"), Some(Category::Send));
    assert_eq!(
        category("ssh web1 'sort -o /tmp/s /tmp/u'"),
        Some(Category::Send)
    );
    // Data from here goes there: sending.
    assert_eq!(category("ssh web1 'cat' < notes.txt"), Some(Category::Send));
    let s = steps("echo x | ssh web1 'grep x'");
    assert_eq!(s[1].op.as_ref().map(|o| o.category), Some(Category::Send));
}

#[test]
fn the_tree_says_where_each_step_runs() {
    let flow = shlens::parse("ssh web1 'cd /srv/app && rm -rf cache'");
    assert_eq!(
        flow.render(),
        "① run on `web1`:\n   ② go to /srv/app, on `web1`\n   ③ then delete cache (with everything inside), on `web1`\n"
    );
}

#[test]
fn the_mermaid_chart_says_where_the_code_runs() {
    let m = shlens::parse("ssh web1 'rm -rf /tmp/x'").mermaid();
    assert!(m.contains(r#"s1 -->|"runs on #96;web1#96;"| s2"#), "{m}");
    let m = shlens::parse("sh -c 'rm -rf /tmp/x'").mermaid();
    assert!(m.contains(r#"s1 -->|"runs"| s2"#), "{m}");
}

// ------------------------------------------------------------------ files

#[test]
fn remote_paths_are_no_local_files() {
    assert_eq!(files("ssh web1 'cd /srv/app && rm -rf cache'"), none());
    assert_eq!(files("ssh web1 'cat /etc/hosts; echo x > /tmp/y'"), none());
    assert_eq!(files("ssh web1 'rm -rf /var/log/app/*.log'"), none());
    assert_eq!(
        files("ssh web1 'find /srv -name \"*.tmp\" -delete'"),
        none()
    );
    // Local redirects of the ssh command are local files.
    assert_eq!(
        files("ssh web1 'cd /srv && ls' > out.txt"),
        written(&["/home/me/proj/out.txt"])
    );
    assert_eq!(
        files("ssh web1 'cat > /srv/x' < local.txt"),
        read(&["/home/me/proj/local.txt"])
    );
    // A local `cd` before: the redirect is opened there, the remote path is not joined.
    assert_eq!(
        files("cd sub && ssh web1 'rm -rf cache' 2> err.log"),
        written(&["/home/me/proj/sub/err.log"])
    );
}

#[test]
fn remote_paths_are_not_resolved_against_the_local_directory() {
    let flow = shlens::parse_with(
        "cd sub && ssh web1 'rm -rf cache && cd /srv && rm x'",
        Some("/home/me/proj"),
    );
    let s = flow.steps();
    let resolved = |s: &Step| -> Vec<String> {
        s.op.as_ref()
            .unwrap()
            .outputs
            .iter()
            .filter_map(|t| match t {
                shlens::Target::Path { resolved, .. } => Some(resolved.clone()),
                _ => None,
            })
            .collect()
    };
    let rm = s
        .iter()
        .filter(|s| s.argv.first().is_some_and(|a| a == "rm"))
        .collect::<Vec<_>>();
    assert_eq!(resolved(rm[0]), ["cache"]);
    assert_eq!(rm[0].cwd, None);
    assert_eq!(resolved(rm[1]), ["/srv/x"]);
    assert_eq!(rm[1].cwd.as_deref(), Some("/srv"));
    // The remote `cd` doesn't move the local shell.
    let flow = shlens::parse_with("ssh web1 'cd /srv' && rm x", Some("/home/me/proj"));
    assert_eq!(flow.files().deleted, ["/home/me/proj/x"]);
}

#[test]
fn a_file_written_here_is_not_the_one_read_there() {
    let g = shlens::parse("echo x > a.txt; ssh web1 'cat a.txt'").graph();
    assert!(g.edges.is_empty(), "{:?}", g.edges);
    let g = shlens::parse("ssh web1 'echo x > /tmp/a'; cat /tmp/a").graph();
    assert!(g.edges.is_empty(), "{:?}", g.edges);
    // On the same host it is.
    let g = shlens::parse("ssh web1 'echo x > /tmp/a'; ssh web1 'cat /tmp/a'").graph();
    assert_eq!(g.edges.len(), 1, "{:?}", g.edges);
    assert_eq!(g.edges[0].label.as_deref(), Some("/tmp/a"));
    // Not on another one.
    let g = shlens::parse("ssh web1 'echo x > /tmp/a'; ssh web2 'cat /tmp/a'").graph();
    assert!(g.edges.is_empty(), "{:?}", g.edges);
}

// ------------------------------------------------------------------ joining and quoting

#[test]
fn the_arguments_are_joined_and_parsed_again_there() {
    // The local quotes are gone: two operands there.
    assert_eq!(argvs("ssh web1 rm -rf \"a b\"")[1], ["rm", "-rf", "a", "b"]);
    assert_eq!(
        phrases("ssh web1 rm -rf \"a b\"")[1],
        "delete a and b (with everything inside), on `web1`"
    );
    // Bare words: the remote command is the rest of the line.
    assert_eq!(argvs("ssh web1 ls -la /srv")[1], ["ls", "-la", "/srv"]);
    // Operators quoted here are operators there.
    assert_eq!(
        argvs("ssh web1 cd /srv '&&' ls"),
        [
            vec!["ssh", "web1", "cd", "/srv", "&&", "ls"],
            vec!["cd", "/srv"],
            vec!["ls"],
        ]
    );
    // Escaped quotes inside double quotes are quotes there.
    assert_eq!(
        argvs("ssh web1 \"echo \\\"a b\\\" > /tmp/t\"")[1],
        ["echo", "a b"]
    );
    // An empty command string is a login shell.
    assert_eq!(phrase("ssh web1 ''"), "open a shell on `web1`");
}

#[test]
fn globs_expand_where_they_are_unquoted() {
    // Quoted here: the remote shell globs.
    let s = steps("ssh web1 ls '/var/log/*.log'");
    assert_eq!(s.len(), 2);
    assert_eq!(s[1].argv, ["ls", "/var/log/*.log"]);
    // Unquoted here: the local shell globs first, against local files.
    quoted(
        "ssh web1 ls /var/log/*.log",
        "run `ls /var/log/*.log` on `web1`",
    );
}

#[test]
fn local_variables_are_expanded_here() {
    // Expanded by the local shell: the local value.
    assert_eq!(
        argvs("DIR=/srv/app; ssh web1 \"rm -rf $DIR/cache\"")[2],
        ["rm", "-rf", "/srv/app/cache"]
    );
    assert_eq!(
        argvs("DIR=/srv/app; ssh web1 rm -rf $DIR")[2],
        ["rm", "-rf", "/srv/app"]
    );
    // A value with blanks becomes several words there.
    assert_eq!(argvs("F='a b'; ssh web1 \"rm $F\"")[2], ["rm", "a", "b"]);
    // Unknown here: the command string is not known, it stays as written.
    quoted(
        "ssh web1 \"rm -rf $DIR/cache\"",
        "run `rm -rf $DIR/cache` on `web1`",
    );
    quoted("ssh web1 rm -rf $DIR", "run `rm -rf $DIR` on `web1`");
    quoted(
        "ssh web1 \"cat $(cat list.txt)\"",
        "run `cat $(cat list.txt)` on `web1`",
    );
    // The local `$(…)` runs here and reads a local file.
    assert_eq!(
        files("ssh web1 \"cat $(cat list.txt)\""),
        read(&["/home/me/proj/list.txt"])
    );
}

#[test]
fn remote_variables_are_expanded_there() {
    // Single-quoted: the remote shell expands `$DIR`, whose value there is not known.
    let s = steps("DIR=/srv/app; ssh web1 'rm -rf $DIR/cache'");
    assert_eq!(s[2].argv, ["rm", "-rf", "$DIR/cache"]);
    // Assignments there are followed there, and stay there.
    let s = steps("ssh web1 'D=/tmp/x; rm -rf $D'; rm -rf $D");
    let rms: Vec<&Step> = s
        .iter()
        .filter(|s| s.argv.first().is_some_and(|a| a == "rm"))
        .collect();
    assert_eq!(rms[0].argv, ["rm", "-rf", "/tmp/x"]);
    assert!(host(rms[0]).is_some());
    assert_eq!(rms[1].argv, ["rm", "-rf", "$D"]);
    assert!(host(rms[1]).is_none());
    // Escaped here: expanded there.
    assert_eq!(argvs("ssh web1 echo \\$HOME")[1], ["echo", "$HOME"]);
}

#[test]
fn a_tilde_expands_where_it_is_unquoted() {
    // Unquoted here: the local home folder.
    quoted("ssh web1 ls ~/logs", "run `ls ~/logs` on `web1`");
    // A known value with a `~`: bash expanded it when it was assigned.
    assert_eq!(steps("D=~/logs; ssh web1 ls \"$D\"").len(), 2);
    quoted("D=~/logs; ssh web1 \"ls $D\"", "run `ls $D` on `web1`");
    // Quoted or escaped here: the home folder there.
    assert_eq!(argvs("ssh web1 'ls ~/logs'")[1], ["ls", "~/logs"]);
    assert_eq!(argvs("ssh web1 ls \\~/logs")[1], ["ls", "~/logs"]);
    assert_eq!(argvs("ssh web1 \"ls ~/logs\"")[1], ["ls", "~/logs"]);
}

#[test]
fn ansi_c_quoting_is_decoded() {
    let remote = [vec!["echo", "a"], vec!["rm", "-rf", "/tmp/x"]];
    assert_eq!(argvs("ssh web1 $'echo a\\nrm -rf /tmp/x'")[1..], remote);
    // Also after a heredoc body (positions in the source past a body).
    let cmd = "cat <<'A'\nsome text\nA\nssh web1 $'echo a\\nrm -rf /tmp/x'";
    assert_eq!(argvs(cmd)[2..], remote);
    // Next to other text, or a character that depends on the locale: not known.
    for cmd in ["ssh web1 a$'\\n'rm", "ssh web1 $'rm \\u00e9'"] {
        assert_eq!(steps(cmd).len(), 1, "{cmd}");
        assert!(!shlens::parse(cmd).complete, "{cmd}");
    }
    let s = steps("cat <<'A'\nsome text\nA\nssh web1 rm -rf /srv/{a,b}");
    assert!(s.iter().all(|s| host(s).is_none()));
}

// ------------------------------------------------------------------ stdin and redirects

#[test]
fn redirects_of_the_ssh_command_stay_here() {
    assert_eq!(
        phrases("ssh web1 'ls /srv' > out.txt"),
        ["run on `web1`, save to out.txt:", "list /srv, on `web1`"]
    );
    assert_eq!(
        phrases("ssh web1 'cat > /srv/x' < local.txt"),
        [
            "run on `web1`, input from local.txt:",
            "pass the input through, save to /srv/x, on `web1`",
        ]
    );
    // A pipe into and out of it is local.
    let s = steps("ssh web1 'cat /etc/hosts' | grep web");
    assert_eq!(s.len(), 3);
    assert!(host(&s[2]).is_none());
    assert_eq!(s[2].argv, ["grep", "web"]);
}

#[test]
fn a_heredoc_for_a_shell_there_is_code_there() {
    let cmd = "ssh web1 'bash -s' <<'EOF'\ncd /srv/app\nrm -rf cache\nEOF";
    assert_eq!(
        phrases(cmd),
        [
            "run on `web1`:",
            "run in a new shell, on `web1`:",
            "go to /srv/app, on `web1`",
            "delete cache (with everything inside), on `web1`",
        ]
    );
    assert_eq!(files(cmd), none());
    // Without a command the login shell reads it.
    assert_eq!(
        phrases("ssh web1 <<'EOF'\nrm -rf /tmp/x\nEOF"),
        [
            "run on `web1`:",
            "delete /tmp/x (with everything inside), on `web1`"
        ]
    );
    // Expanded here, with an unknown value: the code is not known.
    assert_eq!(
        phrases("ssh web1 bash -s <<EOF\nrm -rf $X\nEOF"),
        ["run on `web1`:", "run shell code `rm -rf $X`, on `web1`"]
    );
    quoted(
        "ssh web1 <<EOF\nrm -rf $X\nEOF",
        "run shell code from the given text on `web1`",
    );
    // Python there reads its program from the heredoc.
    let s = steps("ssh web1 python3 - <<'EOF'\nprint(1)\nEOF");
    assert_eq!(s.len(), 2);
    assert_eq!(s[1].embedded.as_ref().unwrap().source, "print(1)\n");
    assert!(host(&s[1]).is_some());
    // `-n`: ssh doesn't send its stdin.
    let s = steps("ssh -n web1 'bash -s' <<'EOF'\nrm -rf /tmp/x\nEOF");
    assert_eq!(
        s.len(),
        2,
        "{:?}",
        s.iter().map(|s| &s.phrase).collect::<Vec<_>>()
    );
    // A heredoc after a list reaches the ssh command later.
    let cmd = "cd sub && ssh web1 'bash -s' <<'EOF'\nrm -rf /tmp/x\nEOF";
    let p = phrases(cmd);
    assert_eq!(
        p.last().unwrap(),
        "delete /tmp/x (with everything inside), on `web1`"
    );
}

#[test]
fn stdin_without_a_command() {
    assert_eq!(phrase("echo uptime | ssh web1"), "print `uptime`");
    assert_eq!(
        phrases("echo uptime | ssh web1")[1],
        "run shell code from the input on `web1`"
    );
    assert_eq!(
        phrase("ssh web1 < setup.sh"),
        "run the commands in setup.sh on `web1`"
    );
    assert_eq!(
        files("ssh web1 < setup.sh"),
        read(&["/home/me/proj/setup.sh"])
    );
    assert_eq!(category("ssh web1 < setup.sh"), Some(Category::Send));
}

// ------------------------------------------------------------------ options

#[test]
fn options_before_and_after_the_destination() {
    let cmd = "ssh -o StrictHostKeyChecking=no -o ConnectTimeout=5 deploy@build-host 'df -h'";
    let s = steps(cmd);
    assert_eq!(s[0].phrase, "run on `deploy@build-host`:");
    assert_eq!(
        s[1].phrase,
        "show the free disk space of all file systems, on `deploy@build-host`"
    );
    let args: Vec<&str> = s[1].wrappers[0]
        .args
        .iter()
        .map(|a| a.text.as_str())
        .collect();
    assert_eq!(
        args,
        [
            "-o",
            "StrictHostKeyChecking=no",
            "-o",
            "ConnectTimeout=5",
            "deploy@build-host"
        ]
    );
    for cmd in [
        "ssh -p 2222 -i ~/.ssh/deploy web1 'uptime'",
        "ssh -p2222 -oBatchMode=yes web1 uptime",
        "ssh -o 'ConnectTimeout 5' web1 uptime",
        "ssh -tt -q web1 uptime",
        "ssh -J bastion -l deploy web1 uptime",
        "ssh web1 -p 2222 uptime",
        "ssh -4 -A -C -T -v web1 -- uptime",
        "ssh ssh://deploy@web1:2222 uptime",
    ] {
        let s = steps(cmd);
        assert_eq!(s.len(), 2, "{cmd}: {:?}", phrases(cmd));
        assert_eq!(s[1].argv, ["uptime"], "{cmd}");
    }
    assert_eq!(
        phrases("ssh ssh://deploy@web1:2222 uptime")[1],
        "show how long the system has been up and its load, on `ssh://deploy@web1:2222`"
    );
    // After the destination, the first word that is no option starts the command.
    assert_eq!(argvs("ssh web1 ls -l")[1], ["ls", "-l"]);
    // `--` after the destination: what follows is the command.
    assert_eq!(argvs("ssh web1 -- -p 3")[1], ["-p", "3"]);
}

#[test]
fn unknown_options_leave_ssh_unknown() {
    unknown("ssh -Z web1 uptime");
    unknown("ssh --help");
    unknown("ssh -o Bogus=1 web1 uptime");
    // Options that run a command of their own here or there.
    unknown("ssh -o ProxyCommand='nc %h %p' web1 uptime");
    unknown("ssh -o LocalCommand=x -o PermitLocalCommand=yes web1 uptime");
    unknown("ssh -o RemoteCommand=uptime web1");
    unknown("ssh -o KnownHostsCommand=x web1 uptime");
    // A subsystem is no shell command.
    unknown("ssh -s web1 sftp");
    unknown("ssh -o SessionType=subsystem web1 sftp");
    // Forms not described.
    unknown("ssh -O exit web1");
    unknown("ssh -W db:5432 bastion");
    // A word that may be several: where the command starts is not known.
    unknown("ssh $SSH_OPTS web1 uptime");
    unknown("ssh $HOST uptime");
    unknown("ssh -p $PORT web1 uptime");
    // A missing value.
    unknown("ssh -p");
    // `-N` runs no command: one given with it is not run.
    unknown("ssh -N web1 'rm -rf /tmp/x'");
    // `-f` needs a command (or `-N`).
    unknown("ssh -f web1");
    // Not described: key tools.
    unknown("ssh-keygen -t ed25519 -f key");
}

#[test]
fn without_a_command() {
    assert_eq!(phrase("ssh web1"), "open a shell on `web1`");
    assert_eq!(category("ssh web1"), Some(Category::Send));
    assert_eq!(
        phrase("ssh -t deploy@web1"),
        "open a shell on `deploy@web1`"
    );
    assert_eq!(
        phrase("ssh -N -L 8080:localhost:80 web1"),
        "forward local port 8080 to `localhost:80` via `web1`"
    );
    assert_eq!(
        phrase("ssh -fN -L 127.0.0.1:8081:127.0.0.1:8080 web1"),
        "forward local port 8081 to `127.0.0.1:8080` via `web1`, in the background"
    );
    assert_eq!(
        phrase("ssh -N -R 9000:localhost:3000 web1"),
        "forward port 9000 of `web1` to `localhost:3000`"
    );
    assert_eq!(
        phrase("ssh -N -D 1080 web1"),
        "open a SOCKS proxy on local port 1080 via `web1`"
    );
    assert_eq!(
        phrase("ssh -L 5432:db:5432 bastion"),
        "open a shell on `bastion`, forwarding local port 5432 to `db:5432`"
    );
    assert_eq!(
        phrase("ssh -N web1"),
        "connect to `web1` without running a command"
    );
    assert_eq!(
        category("ssh -N -L 8080:localhost:80 web1"),
        Some(Category::Send)
    );
    // Forwarding with a command that only reads: still sending.
    assert_eq!(
        category("ssh -L 8080:localhost:80 web1 'cat /etc/hosts'"),
        Some(Category::Send)
    );
}

#[test]
fn ssh_itself() {
    assert_eq!(
        phrase("ssh -G web1"),
        "print the ssh configuration for `web1`"
    );
    assert_eq!(category("ssh -G web1"), Some(Category::Print));
    assert_eq!(steps("ssh -G web1 ls").len(), 1);
    assert_eq!(phrase("ssh -V"), "print the ssh version");
    assert_eq!(
        phrase("ssh -Q cipher"),
        "list the `cipher` values ssh supports"
    );
}

// ------------------------------------------------------------------ nesting

#[test]
fn nested_shells_and_hops() {
    let cmd = "ssh web1 \"sudo sh -c 'rm -rf /var/cache/app'\"";
    assert_eq!(
        phrases(cmd),
        [
            "run on `web1`:",
            "run in a new shell, on `web1`, as root:",
            "delete /var/cache/app (with everything inside), on `web1`",
        ]
    );
    let s = steps(cmd);
    let names: Vec<&str> = s[1].wrappers.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["ssh", "sudo"]);
    assert_eq!(files(cmd), none());

    // A second hop: the inner steps run on the last host.
    let cmd = "ssh bastion ssh web1 'rm -rf /tmp/x'";
    assert_eq!(
        phrases(cmd),
        [
            "run on `bastion`:",
            "run on `web1`, on `bastion`:",
            "delete /tmp/x (with everything inside), on `web1`",
        ]
    );
    let s = steps(cmd);
    let names: Vec<&str> = s[2].wrappers.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["ssh"]);
    assert_eq!(host(&s[2]).as_deref(), Some("on `web1`"));
    assert_eq!(files(cmd), none());

    let cmd = "ssh bastion \"ssh web1 'cat /etc/hosts'\"";
    assert_eq!(phrases(cmd).len(), 3);
    assert_eq!(category(cmd), Some(Category::Fetch));
    // A `$(…)` there runs there.
    let s = steps("ssh web1 'cat $(ls /srv/*.conf)'");
    assert!(
        s[1..].iter().all(|s| host(s).is_some()),
        "{:?}",
        phrases("ssh web1 'cat $(ls /srv/*.conf)'")
    );
    assert_eq!(files("ssh web1 'cat $(ls /srv/*.conf)'"), none());
}

#[test]
fn wrappers_around_ssh() {
    let s = steps("sshpass -p secret ssh web1 'rm -rf /tmp/x'");
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].wrappers[0].name, "sshpass");
    assert_eq!(s[0].argv[0], "ssh");
    assert_eq!(
        s[1].phrase,
        "delete /tmp/x (with everything inside), on `web1`"
    );
    let s = steps("timeout 10 ssh web1 uptime");
    assert_eq!(s[0].phrase, "run on `web1`, for at most 10 seconds:");
    assert_eq!(s.len(), 2);
}

#[test]
fn hops_past_the_budget_stay_as_written() {
    // Every hop parses the rest of the line again: past 64 KiB of command text, the
    // command is described, not its steps.
    let cmd = format!("{}uptime", "ssh host ".repeat(10_000));
    let s = steps(&cmd);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].op.as_ref().map(|o| o.category), Some(Category::Send));
    let cmd = format!("{}uptime", "ssh host ".repeat(3_000));
    let s = steps(&cmd);
    assert!(s.len() > 2 && s.len() < 10, "{}", s.len());
}

// ------------------------------------------------------------------ spans

#[test]
fn inner_spans_point_into_the_source() {
    let src = "ssh -o BatchMode=yes web1 'cd /srv && rm -rf cache' > out.txt";
    let s = steps(src);
    assert_eq!(s[1].text, "cd /srv");
    assert_eq!(&src[s[1].span.start..s[1].span.end], "cd /srv");
    assert_eq!(s[2].text, "rm -rf cache");
    // Bare words joined by single blanks appear as they are.
    let src = "ssh web1 rm -rf cache";
    let s = steps(src);
    assert_eq!(s[1].text, "rm -rf cache");
    // Otherwise the inner steps point at the whole command string.
    let src = "ssh web1 rm -rf \"a b\"";
    let s = steps(src);
    assert_eq!(s[1].text, "rm -rf \"a b\"");
    for src in [
        "ssh web1 'bash -s' <<'EOF'\ncd /srv\nrm -rf x\nEOF",
        "ssh a ssh b 'rm x; ls'",
        "ssh web1 \"sudo sh -c 'rm -rf /x'\"",
    ] {
        for s in steps(src) {
            assert_eq!(&src[s.span.start..s.span.end], s.text, "{src}");
        }
    }
}

// ------------------------------------------------------------------ scp

#[test]
fn scp_uploads_and_downloads() {
    let cmd = "scp app.tar.gz deploy@build-host:/srv/releases/";
    assert_eq!(
        phrase(cmd),
        "upload app.tar.gz to `deploy@build-host:/srv/releases/`"
    );
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(files(cmd), read(&["/home/me/proj/app.tar.gz"]));

    let cmd = "scp web1:/var/log/app.log logs/";
    assert_eq!(phrase(cmd), "download `web1:/var/log/app.log` to logs/");
    assert_eq!(category(cmd), Some(Category::Fetch));
    assert_eq!(files(cmd), written(&["/home/me/proj/logs/"]));

    let cmd = "scp -r -P 2222 web1:/srv/app/config .";
    assert_eq!(
        phrase(cmd),
        "download `web1:/srv/app/config` to the current folder (with everything inside)"
    );
    assert_eq!(files(cmd), written(&["/home/me/proj"]));

    let cmd = "scp -i key -o BatchMode=yes a.txt b.txt web1:";
    assert_eq!(phrase(cmd), "upload a.txt and b.txt to `web1:`");
    // The key is read here too.
    assert_eq!(
        files(cmd),
        read(&[
            "/home/me/proj/key",
            "/home/me/proj/a.txt",
            "/home/me/proj/b.txt"
        ])
    );

    let cmd = "scp -3 a:/x b:/y";
    assert_eq!(phrase(cmd), "copy `a:/x` to `b:/y`");
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(files(cmd), none());

    let cmd = "scp scp://deploy@web1:2222/etc/app.conf .";
    assert_eq!(category(cmd), Some(Category::Fetch));
    // A colon after a slash is part of a local name.
    let cmd = "scp ./a:b web1:/tmp/";
    assert_eq!(files(cmd), read(&["/home/me/proj/a:b"]));
    // Both local: a copy.
    let cmd = "scp a.txt b.txt";
    assert_eq!(phrase(cmd), "copy a.txt to b.txt");
    assert_eq!(category(cmd), Some(Category::Write));
}

#[test]
fn scp_unknown() {
    unknown("scp -Z a web1:");
    unknown("scp -S myssh a web1:");
    unknown("scp -o ProxyCommand=x a web1:");
    unknown("scp a");
    // Local or remote: not known.
    unknown("scp $SRC web1:/tmp/");
    unknown("scp a.txt $DEST");
}

// ------------------------------------------------------------------ review findings

fn summary(cmd: &str) -> String {
    shlens::parse(cmd).summary()
}

/// The paths of `files()`, each kind sorted.
fn sorted_files(cmd: &str) -> (Vec<String>, Vec<String>) {
    let f = files(cmd);
    let (mut r, mut w) = (f.read, f.written);
    r.sort();
    w.sort();
    (r, w)
}

#[test]
fn brace_expansion_here_makes_the_text_unknown() {
    // bash expands `{a,b}` and `{1..3}` here, into several words.
    quoted(
        "ssh web1 rm -rf /srv/{a,b}",
        "run `rm -rf /srv/{a,b}` on `web1`",
    );
    quoted("ssh web1 echo {1..3}", "run `echo {1..3}` on `web1`");
    let s = steps(r"ssh web1 echo \'{a,\;rm\ -rf\ /\ \#} \'");
    assert!(s.iter().all(|s| host(s).is_none()), "{:?}", phrases("x"));
    assert_eq!(s[0].op.as_ref().map(|o| o.category), Some(Category::Send));
    // Quoted, escaped, or no list: the text is as written.
    assert_eq!(argvs("ssh web1 'echo {a,b}'")[1], ["echo", "{a,b}"]);
    assert_eq!(argvs("ssh web1 echo \\{a,b\\}")[1], ["echo", "{a,b}"]);
    assert_eq!(argvs("ssh web1 echo {a} {}")[1], ["echo", "{a}", "{}"]);
}

#[test]
fn words_before_the_command_must_be_what_they_say() {
    // `$'…'` is decoded here: `\x2d` is a dash, so this is an option.
    unknown("ssh $'\\x2doProxyCommand=x' echo hi");
    assert_eq!(argvs("ssh web1 $'\\x2dp' 22 ls")[1], ["ls"]);
    // A glob or a brace list here may become several words, or an option.
    unknown("ssh -i *.pem web1 cat /etc/hostname");
    unknown("ssh web* uptime");
    unknown("ssh web{1,2} uptime");
    unknown("ssh web1 *.sh");
    unknown("ssh web1 {-p,22} uptime");
    unknown("scp $'\\x2dS' /tmp/evil.sh web1:/tmp/a ./");
    unknown("scp -i *.pem a.txt web1:");
    unknown("scp a.txt web1:/srv/{x,y}");
    unknown("scp web1:/var/log/app.log *.d");
}

#[test]
fn options_that_run_or_load_local_code_leave_ssh_unknown() {
    unknown("ssh -X -o XAuthLocation=/tmp/x web1 'cat /etc/hostname'");
    unknown("ssh -o PKCS11Provider=/tmp/lib.so web1 uptime");
    unknown("ssh -I /tmp/lib.so web1 uptime");
    unknown("ssh -o SecurityKeyProvider=/tmp/lib.so web1 uptime");
    unknown("scp -o XAuthLocation=/tmp/x a.txt web1:");
}

#[test]
fn the_first_value_of_an_o_option_counts() {
    // `ssh -G -o StdinNull=no -o StdinNull=yes web1`: `stdinnull no`.
    let cmd = "ssh -o StdinNull=no -o StdinNull=yes web1 cat < notes.txt";
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(files(cmd), read(&["/home/me/proj/notes.txt"]));
    let cmd = "ssh -o StdinNull=yes -o StdinNull=no web1 cat < notes.txt";
    assert_eq!(category(cmd), Some(Category::Fetch));
    // `-n` wins, before or after (`stdinnull yes` either way).
    let cmd = "ssh -o StdinNull=no -n web1 'bash -s' <<'EOF'\nrm -rf /tmp/x\nEOF";
    assert_eq!(steps(cmd).len(), 2);
    // `-N` after another session type is an error; before, it wins.
    unknown("ssh -o SessionType=default -N web1");
    assert_eq!(
        phrase("ssh -N -o SessionType=default web1"),
        "connect to `web1` without running a command"
    );
    assert_eq!(
        phrase("ssh -o SessionType=none -o SessionType=default web1"),
        "connect to `web1` without running a command"
    );
    // `-f` wins over `ForkAfterAuthentication=no`.
    assert_eq!(
        phrase("ssh -o ForkAfterAuthentication=no -f web1 uptime"),
        "run on `web1`, in the background:"
    );
}

#[test]
fn local_files_of_ssh_and_scp() {
    let cmd = "ssh -E /tmp/ssh.log -i ./deploy.key -F ./ssh.cfg web1 'cat /etc/hostname'";
    assert_eq!(
        sorted_files(cmd),
        (
            vec![
                "/home/me/proj/deploy.key".to_string(),
                "/home/me/proj/ssh.cfg".to_string()
            ],
            vec!["/tmp/ssh.log".to_string()]
        )
    );
    // Writing a log here: not only reading.
    assert_eq!(category(cmd), Some(Category::Send));
    assert_eq!(
        category("ssh -i ./deploy.key web1 'cat /etc/hostname'"),
        Some(Category::Fetch)
    );
    assert_eq!(
        files("ssh -o IdentityFile=k.pem web1 uptime"),
        read(&["/home/me/proj/k.pem"])
    );
    assert_eq!(
        files("ssh -G -F ssh.cfg web1"),
        read(&["/home/me/proj/ssh.cfg"])
    );
    assert_eq!(
        sorted_files("scp -i ./deploy.key -F ./ssh.cfg web1:/var/log/app.log ./"),
        (
            vec![
                "/home/me/proj/deploy.key".to_string(),
                "/home/me/proj/ssh.cfg".to_string()
            ],
            vec!["/home/me/proj/".to_string()]
        )
    );
}

#[test]
fn words_added_at_runtime_make_ssh_unknown() {
    // The words come from args.txt: the step reads it, nothing is known about the host.
    let s = steps("xargs -a args.txt ssh web1 echo");
    assert!(s.iter().all(|s| host(s).is_none()));
    assert_eq!(s[0].phrase, "run `ssh web1 echo`");
    assert_eq!(
        sorted_files("xargs -a args.txt ssh web1 echo").0,
        ["/home/me/proj/args.txt"]
    );
    unknown_step("echo x | xargs ssh web1 echo");
    unknown_step("cat hosts | xargs -I{} ssh {} uptime");
    unknown_step(r"find . -name '*.txt' -exec ssh web1 cat {} \;");
    // A placeholder the command doesn't use adds nothing.
    let s = steps("cat hosts | xargs -I{} ssh web1 uptime");
    assert!(s.iter().any(|s| host(s).is_some()), "{:?}", phrases("x"));
}

/// The ssh step (wherever it is) is unknown and nothing runs on the host.
fn unknown_step(cmd: &str) {
    let s = steps(cmd);
    assert!(s.iter().all(|s| host(s).is_none()), "{cmd}");
    let ssh = s
        .iter()
        .find(|s| s.argv.first().is_some_and(|a| a == "ssh"))
        .unwrap();
    assert!(ssh.op.is_none(), "{cmd}: {}", ssh.phrase);
}

#[test]
fn the_last_redirect_of_stdin_counts() {
    let cmd = "ssh web1 <<'A' < evil.sh\ncat /etc/hostname\nA";
    assert_eq!(phrase(cmd), "run the commands in evil.sh on `web1`");
    assert_eq!(files(cmd), read(&["/home/me/proj/evil.sh"]));
    assert!(steps(cmd).iter().all(|s| host(s).is_none()));
    // A file on another descriptor is no stdin.
    let cmd = "ssh web1 'cat' 3< notes.txt";
    assert_eq!(phrases(cmd)[1], "pass the input through, on `web1`");
    assert_eq!(category(cmd), Some(Category::Fetch));
    // The later heredoc is stdin.
    let cmd = "ssh web1 'bash -s' < local.sh <<'EOF'\nrm -rf /tmp/x\nEOF";
    assert_eq!(
        phrases(cmd).last().unwrap(),
        "delete /tmp/x (with everything inside), on `web1`"
    );
    // Of two heredocs the last one is stdin.
    let cmd = "ssh web1 <<'A' <<'B'\ncat /etc/hostname\nA\nrm -rf /tmp/x\nB";
    assert!(shlens::parse(cmd).complete);
    assert_eq!(
        phrases(cmd).last().unwrap(),
        "delete /tmp/x (with everything inside), on `web1`"
    );
    assert!(!phrases(cmd).iter().any(|p| p.contains("hostname")));
    // A heredoc on another descriptor is no stdin.
    let cmd = "ssh web1 3<<'A'\nrm -rf /tmp/x\nA";
    assert!(steps(cmd).iter().all(|s| host(s).is_none()));
    let cmd = "ssh web1 'bash -s' 3<<'A'\nrm -rf /tmp/x\nA";
    assert!(!phrases(cmd).iter().any(|p| p.contains("/tmp/x")));
}

#[test]
fn a_heredoc_there_starts_in_no_local_folder() {
    for cmd in [
        "cd /home/me && ssh web1 'bash -s' <<'EOF'\ncat config.yaml\nrm -rf build\nEOF",
        "ssh web1 'bash -s' <<'EOF'\ncat config.yaml\nrm -rf build\nEOF",
    ] {
        let flow = shlens::parse_with(cmd, Some("/home/me/proj"));
        let s = flow.steps();
        let rm = s
            .iter()
            .find(|s| s.argv.first().is_some_and(|a| a == "rm"))
            .unwrap();
        assert_eq!(rm.cwd, None, "{cmd}");
        let out = &rm.op.as_ref().unwrap().outputs[0];
        assert!(
            matches!(out, shlens::Target::Path { resolved, .. } if resolved == "build"),
            "{cmd}: {out:?}"
        );
    }
}

#[test]
fn the_summary_keeps_ssh_when_its_steps_say_nothing_or_it_does_more() {
    assert!(summary("ssh web1 'f() { rm -rf /tmp/x; }'").contains("ssh `web1`"));
    assert!(summary("ssh web1 'cd /srv/app'; ls").contains("ssh `web1`"));
    assert!(summary("ssh -L 8080:db:5432 web1 'sleep 60'").contains("ssh `web1`"));
    assert!(summary("ssh -f web1 'sleep 60'").contains("ssh `web1`"));
    assert_eq!(
        summary("ssh web1 'rm -rf /tmp/x'"),
        "delete /tmp/x on `web1`"
    );
}

#[test]
fn options_after_a_double_dash_and_the_destination_are_the_command() {
    // `ssh -G -- web1 -p 2222`: port 22 (OpenSSH 10.2 reads no options after `--`).
    assert_eq!(
        argvs("ssh -- web1 -p 2222 uptime")[1],
        ["-p", "2222", "uptime"]
    );
}

#[test]
fn ipv6_hosts_and_attached_query_values() {
    assert_eq!(
        steps("scp '[::1]:/var/log/app.log' ./")[0].short,
        "download from `[::1]`"
    );
    assert_eq!(
        steps("scp 'deploy@[2001:db8::1]:/x' ./")[0].short,
        "download from `deploy@[2001:db8::1]`"
    );
    assert_eq!(
        steps("scp scp://[::1]:2222/x .")[0].short,
        "download from `[::1]`"
    );
    assert_eq!(
        phrase("ssh -Qcipher"),
        "list the `cipher` values ssh supports"
    );
    assert_eq!(phrase("ssh -vQkey"), "list the `key` values ssh supports");
}
