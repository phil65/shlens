//! Strict option parsing for `ops/system.rs` and `read` in `ops/misc.rs`: every tool reads
//! only its documented option set; unknown options, ambiguous abbreviations, missing or
//! unexpected values, and splittable option values leave the command unknown.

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
    shlens::parse_with(cmd, Some("/srv/app")).files()
}

// ------------------------------------------------------------------ sockets & processes

#[test]
fn ss_and_netstat_are_strict() {
    assert_eq!(
        phrase("ss --listen --tcp"),
        "list the listening TCP sockets"
    );
    assert_eq!(phrase("ss -h"), "show the help of `ss`");
    assert_eq!(phrase("netstat --help"), "show the help of `netstat`");
    assert_eq!(phrase("netstat -V"), "print the netstat version");

    unknown("ss --frobnicate");
    unknown("ss -Y");
    unknown("ss -f");
    unknown("ss -f {inet,inet6}");
    unknown("ss --f"); // ambiguous: --family / --filter
    unknown("netstat --frobnicate");
    unknown("netstat -Y");
    unknown("netstat -A");
    unknown("netstat extra_arg");
}

#[test]
fn pgrep_pkill_killall_and_top_are_strict() {
    // Valid abbreviations and options.
    assert_eq!(
        phrase("pgrep --full --count server"),
        "count processes whose command line matches `server`"
    );
    assert_eq!(
        phrase("pkill --inv sshd"),
        "stop all processes except those whose name matches `sshd`"
    );
    assert_eq!(
        phrase("top -b -n 1 -w 120"),
        "show the processes and the system load once"
    );
    assert_eq!(
        phrase("top -b -n 1 -w120"),
        "show the processes and the system load once"
    );
    assert_eq!(
        phrase("top -b -n 1 -w"),
        "show the processes and the system load once"
    );
    assert_eq!(phrase("top -h"), "show the help of `top`");
    assert_eq!(phrase("killall --help"), "show the help of `killall`");

    // Unknown options, missing values, `-v` on pkill, `-h` on killall, non-digits after `top -w`.
    unknown("pgrep --frobnicate server");
    unknown("pgrep -Z server");
    unknown("pgrep -u");
    unknown("pgrep -u {a,b} server");
    unknown("pkill -v sshd");
    unknown("pkill --frobnicate sshd");
    unknown("pkill -9 --frobnicate sshd");
    unknown("pkill --frob --help");
    unknown("killall -h");
    unknown("killall --frobnicate node");
    unknown("killall -s");
    unknown("top --frobnicate");
    unknown("top -w abc");
    unknown("top -n");
    unknown("top -p {1,2}");
}

// ------------------------------------------------------------------ machine info

#[test]
fn machine_tools_are_strict() {
    assert_eq!(phrase("nproc --all"), "print the number of CPUs");
    assert_eq!(phrase("nproc --ignore 2"), "print the number of CPUs");
    assert_eq!(phrase("nproc --help"), "show the help of `nproc`");
    assert_eq!(phrase("nproc -V"), "print the nproc version");

    assert_eq!(phrase("lscpu -J"), "show the CPU details");
    assert_eq!(phrase("lscpu -e=CPU,NODE"), "show the CPU details");
    assert_eq!(phrase("lscpu -eCPU"), "show the CPU details");
    assert_eq!(phrase("lscpu --help"), "show the help of `lscpu`");

    assert_eq!(
        phrase("lsblk -T=NAME /dev/sda"),
        "list the block device /dev/sda"
    );
    assert_eq!(
        phrase("lsblk -T /dev/sda"),
        "list the block device /dev/sda"
    );
    assert_eq!(
        phrase("df --output=avail /srv"),
        "show the free disk space of /srv"
    );
    // `--output` is attached-only in GNU df, so `source` is a file operand.
    assert_eq!(
        phrase("df --output source"),
        "show the free disk space of source"
    );
    assert_eq!(phrase("df -m /srv"), "show the free disk space of /srv");
    assert_eq!(phrase("uptime -V"), "print the uptime version");
    assert_eq!(phrase("uname --help"), "show the help of `uname`");

    for cmd in [
        "uptime --frobnicate",
        "uptime extra",
        "free --frobnicate",
        "free -s",
        "free extra",
        "nproc --frobnicate",
        "nproc --ignore",
        "nproc extra",
        "uname --frobnicate",
        "uname -Z",
        "uname extra",
        "lscpu --frobnicate",
        "lscpu --output CPU",
        "lscpu -e CPU",
        "lscpu extra",
        "lsblk --frobnicate",
        "lsblk -o",
        "df --frobnicate",
        "df -B",
        "df -t {ext4,xfs}",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ network

#[test]
fn host_and_ping_are_strict() {
    assert_eq!(phrase("host -V"), "print the host version");
    assert_eq!(phrase("ping -h"), "show the help of `ping`");
    assert_eq!(phrase("ping -V"), "print the ping version");
    assert_eq!(phrase("ping example.com -c 2"), "ping example.com 2 times");

    // `host` has no `-h`, no long options, and stops options at the first operand.
    unknown("host -h");
    unknown("host --help");
    unknown("host -Z example.com");
    unknown("host -t");
    unknown("host example.com -t A");
    unknown("host a b c");

    unknown("ping --frobnicate example.com");
    unknown("ping -Z example.com");
    unknown("ping -c");
    unknown("ping -c {1,2} example.com");
}

// ------------------------------------------------------------------ journalctl & systemctl

#[test]
fn journalctl_and_systemctl_are_strict() {
    // `journalctl -b` only consumes boot IDs/offsets, not paths or match expressions.
    assert_eq!(
        phrase("journalctl -b /usr/bin/bash -n 5"),
        "show the last 5 log entries of the current boot for `/usr/bin/bash`"
    );
    assert_eq!(
        phrase("journalctl -b UNIT=app.service"),
        "show the log entries of the current boot for `UNIT=app.service`"
    );
    assert_eq!(
        phrase("journalctl -b -2 -n all --no-pager"),
        "show the last all log entries of the boot `-2`"
    );
    assert_eq!(
        phrase("journalctl -l --full --case-sensitive=false -n 10"),
        "show the last 10 log entries"
    );
    assert_eq!(
        phrase("journalctl --version"),
        "print the journalctl version"
    );

    // `systemctl --no-legend` (hidden flag) works; unknown flags fail.
    assert_eq!(
        phrase("systemctl --no-legend --no-pager list-units -t service"),
        "list the units"
    );
    assert_eq!(phrase("systemctl --help"), "show the help of `systemctl`");

    for cmd in [
        "journalctl --frobnicate",
        "journalctl -Z",
        "journalctl -u",
        "journalctl -u {a,b}",
        "journalctl --frob --help",
        "systemctl --frobnicate status",
        "systemctl -Z status",
        "systemctl -p",
        "systemctl --host {a,b} status",
        "systemctl --frob --help",
    ] {
        unknown(cmd);
    }
}

// ------------------------------------------------------------------ tmux & bash read

#[test]
fn tmux_and_read_are_strict() {
    assert_eq!(phrase("tmux -f custom.conf ls"), "list the tmux sessions");
    assert_eq!(
        files("tmux -f custom.conf ls").read,
        ["/srv/app/custom.conf"]
    );
    unknown("tmux -Z ls");
    unknown("tmux -L");
    unknown("tmux new-session -Z");
    unknown("tmux capture-pane -t");
    unknown("tmux new-session -s {a,b}");

    assert_eq!(phrase("read -r -p 'name: ' user"), "read a line into user");
    assert_eq!(
        phrase("read -a items -d ''"),
        "read a line into the array items"
    );
    assert_eq!(category("read -r line"), Some(Category::Read));
    unknown("read -z line");
    unknown("read --raw line");
    unknown("read -u");
    unknown("read -a {x,y}");
}

#[test]
fn odd_system_argv_never_panics() {
    for cmd in [
        "ss -",
        "ss --",
        "netstat -",
        "pgrep --",
        "pkill --",
        "pkill -9",
        "killall -9",
        "top --",
        "uptime --",
        "free --",
        "nproc --",
        "uname --",
        "lscpu --",
        "lsblk --",
        "df --",
        "host --",
        "ping --",
        "journalctl --",
        "journalctl -b --",
        "journalctl -n --",
        "systemctl --",
        "tmux --",
        "tmux -",
        "read --",
        "read -",
    ] {
        let f = shlens::parse(cmd);
        let _ = (f.render(), f.summary(), f.files(), f.graph());
    }
}
