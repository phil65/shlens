//! Options that change what a command does to processes, the machine or the host:
//! `kill`, `date`, `hostname`, `history` and the containers of docker.

use shlens::Category;

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

fn check(cases: &[(&str, &str)]) {
    for (cmd, expected) in cases {
        assert_eq!(step(cmd).phrase, *expected, "{cmd}");
    }
}

#[test]
fn kill_names_the_signal_and_the_processes() {
    check(&[
        ("kill 1234", "stop the process 1234"),
        ("kill -9 1234", "kill the process 1234"),
        ("kill -s KILL 1234 5", "kill the processes 1234 and 5"),
        ("kill -n 9 1234", "kill the process 1234"),
        ("kill -SIGTERM %1", "stop the process %1"),
        (
            "kill -HUP 1234",
            "send the signal `HUP` to the process 1234",
        ),
        (
            "kill -s \"$S\" 12",
            "send the signal `$S` to the process 12",
        ),
        ("kill -$S 12", "send the signal `$S` to the process 12"),
        ("kill -9 -1", "kill every process"),
        ("kill -- -1234", "stop the process group 1234"),
        (
            "kill -KILL -$PG 7",
            "kill the process group $PG and the process 7",
        ),
        ("kill 0", "stop the processes of this group"),
        (
            "kill -0 1234",
            "check whether a signal can be sent to the process 1234",
        ),
        ("kill -l", "list the signal names"),
        ("kill -Q 1234", "run `kill -Q 1234`"),
    ]);
    assert_eq!(step("kill -l").op.unwrap().category, Category::Print);
    let steps = shlens::parse("pgrep x | xargs kill -9").steps();
    assert_eq!(steps[1].phrase, "kill each listed process");
}

#[test]
fn setting_the_clock_or_the_host_name_is_no_printing() {
    check(&[
        ("date -s 2020-01-01", "set the system clock to `2020-01-01`"),
        (
            "date -us '1 hour ago'",
            "set the system clock to `1 hour ago`",
        ),
        (
            "date 010100002020",
            "set the system clock to `010100002020`",
        ),
        ("date", "print the date"),
        ("date -u +%F", "print the date as `%F`"),
        ("date -d '1 day ago' +%F", "print the date as `%F`"),
        ("date -v-1d +%F", "print the date as `%F`"),
        ("date -j 0101", "print the date"),
        ("hostname web1", "set the host name to web1"),
        ("hostname -F f", "set the host name from f"),
        ("hostname -f", "print the host name"),
    ]);
    // A format or a time, a name: unknown.
    check(&[
        ("date \"$FMT\"", "run `date $FMT`"),
        ("date $OPTS +%s", "run `date $OPTS +%s`"),
        ("date -s \"$T\"", "set the system clock to `$T`"),
        ("date \"+$FMT\"", "print the date as `$FMT`"),
    ]);
    for cmd in ["date", "date +%s", "hostname", "hostname -f"] {
        let steps = shlens::parse(&format!("cat list | xargs {cmd}")).steps();
        assert_eq!(steps[1].phrase, format!("run `{cmd}`"));
        assert!(steps[1].op.is_none(), "{cmd}");
    }
    let steps = shlens::parse("cat list | xargs -I{} hostname {}").steps();
    assert_eq!(steps[1].phrase, "set the host name to {}");
    for cmd in ["date -s 2020-01-01", "date 0101", "hostname web1"] {
        assert_eq!(step(cmd).op.unwrap().category, Category::Other, "{cmd}");
    }
    assert_eq!(shlens::parse("hostname -F f").files().read, ["f"]);
}

#[test]
fn history_options_change_it() {
    check(&[
        ("history", "show the shell history"),
        ("history 5", "show the shell history"),
        ("history -c", "clear the shell history"),
        ("history -d 5", "delete `5` from the shell history"),
        ("history -w out.txt", "write the shell history to out.txt"),
        (
            "history -cw",
            "clear the shell history and write the shell history to the history file",
        ),
        (
            "history -a",
            "append the new entries of the shell history to the history file",
        ),
        (
            "history -r in.txt",
            "add the entries of in.txt to the shell history",
        ),
    ]);
    assert_eq!(step("history -c").op.unwrap().category, Category::Delete);
    assert_eq!(
        shlens::parse("history -w out.txt").files().written,
        ["out.txt"]
    );
    assert_eq!(shlens::parse("history -r in.txt").files().read, ["in.txt"]);
}

#[test]
fn containers_with_access_to_the_host_say_so() {
    check(&[
        (
            "docker run --privileged --pid=host alpine nsenter -t 1 -m sh",
            "run `nsenter -t 1 -m sh` in a new container from `alpine`, privileged, in the host's PID namespace",
        ),
        (
            "docker run --device=/dev/sda:/dev/x --device /dev/kvm alpine sh",
            "run `sh` in a new container from `alpine`, with the devices /dev/sda and /dev/kvm",
        ),
        (
            "docker run --cap-add=ALL --security-opt seccomp=unconfined -v /:/host alpine sh",
            "run `sh` in a new container from `alpine`, with the capability ALL, with the security option seccomp=unconfined, with / mounted",
        ),
        (
            "docker create --ipc host --userns host alpine",
            "create a container from `alpine`, in the host's IPC namespace, in the host's user namespace",
        ),
        (
            "docker exec --privileged web sh",
            "run `sh` in the container `web`, privileged",
        ),
        (
            "docker compose exec --privileged web sh",
            "run `sh` in the service `web`, privileged",
        ),
        (
            "docker compose run --cap-add SYS_ADMIN web sh",
            "run `sh` in a new container of the service `web`, with the capability SYS_ADMIN",
        ),
        // Nothing more than usual.
        (
            "docker run --privileged=false --pid container:x --security-opt no-new-privileges alpine sh",
            "run `sh` in a new container from `alpine`",
        ),
    ]);
}
