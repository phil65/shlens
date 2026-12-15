//! System information and control: sockets, processes, disks, memory, DNS, services,
//! logs and tmux.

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

fn short(cmd: &str) -> String {
    step(cmd).short
}

fn files(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/srv/app")).files()
}

fn unknown(cmd: &str) {
    assert_eq!(category(cmd), None, "{cmd}: {}", phrase(cmd));
}

// ------------------------------------------------------------------ sockets

#[test]
fn ss() {
    assert_eq!(
        phrase("ss -tlnp"),
        "list the listening TCP sockets (with processes)"
    );
    assert_eq!(phrase("ss -ltn"), "list the listening TCP sockets");
    assert_eq!(
        phrase("ss -tulpn"),
        "list the listening TCP and UDP sockets (with processes)"
    );
    assert_eq!(
        phrase("ss -ltnpH 'sport = :8080'"),
        "list the listening TCP sockets matching `sport = :8080` (with processes)"
    );
    assert_eq!(
        phrase("ss -ltn state listening '( sport = :443 )'"),
        "list the listening TCP sockets matching `state listening ( sport = :443 )`"
    );
    assert_eq!(phrase("ss -t"), "list the connected TCP sockets");
    assert_eq!(phrase("ss"), "list the connected sockets");
    assert_eq!(phrase("ss -ax"), "list all Unix sockets");
    assert_eq!(phrase("ss -at4"), "list all TCP sockets (IPv4)");
    assert_eq!(phrase("ss -s"), "show the socket summary");
    assert_eq!(category("ss -tlnp"), Some(Category::Find));
    assert_eq!(short("ss -tlnp"), "ss");
    // Option values are no filter.
    assert_eq!(
        phrase("ss -N blue -f inet -tl"),
        "list the listening TCP sockets (IPv4)"
    );
    assert_eq!(
        phrase("ss --family=inet6 -l"),
        "list the listening sockets (IPv6)"
    );
    assert_eq!(phrase("ss -V"), "print the ss version");
    assert_eq!(phrase("ss --help"), "show the help of `ss`");
}

#[test]
fn ss_that_closes_sockets_is_no_listing() {
    assert_eq!(
        phrase("ss -K dst 10.0.0.9"),
        "close the connected sockets matching `dst 10.0.0.9`"
    );
    assert_eq!(category("ss -tK dport = :8080"), Some(Category::Other));
    assert_eq!(phrase("ss --kill -t"), "close the connected TCP sockets");
}

#[test]
fn ss_filter_and_dump_files() {
    let f = files("ss -F filter.txt -D dump.bin");
    assert_eq!(f.read, ["/srv/app/filter.txt"]);
    assert_eq!(f.written, ["/srv/app/dump.bin"]);
}

#[test]
fn netstat() {
    assert_eq!(
        phrase("netstat -tlnp"),
        "list the listening TCP sockets (with processes)"
    );
    assert_eq!(phrase("netstat -an"), "list all sockets");
    assert_eq!(phrase("netstat -rn"), "show the routing table");
    assert_eq!(phrase("netstat -i"), "show the network interfaces");
    assert_eq!(phrase("netstat -s"), "show the network statistics");
    assert_eq!(category("netstat -tlnp"), Some(Category::Find));
    assert_eq!(category("netstat -rn"), Some(Category::Read));
}

#[test]
fn lsof() {
    assert_eq!(
        phrase("lsof -i :3000"),
        "list the processes using port 3000"
    );
    assert_eq!(
        phrase("lsof -ti:3000"),
        "list the IDs of the processes using port 3000"
    );
    assert_eq!(
        phrase("lsof -t -i :3000"),
        "list the IDs of the processes using port 3000"
    );
    assert_eq!(
        phrase("lsof -nP -iTCP:4199 -sTCP:LISTEN"),
        "list the processes listening on TCP port 4199"
    );
    assert_eq!(
        phrase("lsof -i @example.com"),
        "list the processes using example.com"
    );
    assert_eq!(
        phrase("lsof -i"),
        "list the processes with network connections"
    );
    assert_eq!(
        phrase("lsof -p 1234"),
        "list the files opened by the process 1234"
    );
    assert_eq!(
        phrase("lsof -u app"),
        "list the files opened by the user `app`"
    );
    assert_eq!(
        phrase("lsof -c nginx"),
        "list the files opened by processes whose name starts with `nginx`"
    );
    assert_eq!(
        phrase("lsof data.db"),
        "list the processes that have data.db open"
    );
    assert_eq!(
        phrase("lsof +D /srv/data"),
        "list the processes with files open under /srv/data"
    );
    assert_eq!(phrase("lsof"), "list all open files");
    assert_eq!(category("lsof -i :3000"), Some(Category::Find));
    // The files are not read.
    assert_eq!(files("lsof data.db"), shlens::Files::default());
    // Options not understood: no description.
    unknown("lsof -K -i");
}

// ------------------------------------------------------------------ processes

#[test]
fn ps() {
    assert_eq!(phrase("ps aux"), "list all processes");
    assert_eq!(phrase("ps -ef"), "list all processes");
    assert_eq!(phrase("ps ax"), "list all processes");
    assert_eq!(phrase("ps"), "list the processes of this terminal");
    assert_eq!(phrase("ps x"), "list the processes of the current user");
    assert_eq!(
        phrase("ps -o pid,etime,cmd -p 1234"),
        "show `pid,etime,cmd` of the process 1234"
    );
    assert_eq!(
        phrase("ps -p 12,34 -o pid="),
        "show `pid=` of the processes 12 and 34"
    );
    assert_eq!(
        phrase("ps -eo pid,rss,cmd --sort=-rss"),
        "show `pid,rss,cmd` of all processes, sorted by `-rss`"
    );
    assert_eq!(
        phrase("ps -u app -o pid,cmd"),
        "show `pid,cmd` of the processes of the user `app`"
    );
    assert_eq!(phrase("ps -C nginx"), "list the processes named `nginx`");
    assert_eq!(
        phrase("ps -o pid= --ppid 1234"),
        "show `pid=` of the children of the process 1234"
    );
    assert_eq!(phrase("ps -ef --forest"), "list all processes as a tree");
    assert_eq!(phrase("ps axf"), "list all processes as a tree");
    assert_eq!(
        phrase("ps axo pid,comm"),
        "show `pid,comm` of all processes"
    );
    assert_eq!(phrase("ps 1234"), "list the process 1234");
    assert_eq!(category("ps aux"), Some(Category::Find));
    assert_eq!(short("ps aux"), "ps");
    // A negated selection is only described vaguely.
    assert_eq!(phrase("ps -N -C nginx"), "list processes");
    assert_eq!(phrase("ps --version"), "print the ps version");
}

#[test]
fn pgrep() {
    assert_eq!(
        phrase("pgrep -f 'vite dev'"),
        "find processes whose command line matches `vite dev`"
    );
    assert_eq!(
        phrase("pgrep -af uvicorn"),
        "find processes whose command line matches `uvicorn` (with command lines)"
    );
    assert_eq!(phrase("pgrep -x nginx"), "find processes named `nginx`");
    assert_eq!(
        phrase("pgrep nginx"),
        "find processes whose name matches `nginx`"
    );
    assert_eq!(
        phrase("pgrep -c rustc"),
        "count processes whose name matches `rustc`"
    );
    assert_eq!(
        phrase("pgrep -l -u app"),
        "find processes of the user `app` (with names)"
    );
    assert_eq!(
        phrase("pgrep -nf server"),
        "find the newest process whose command line matches `server`"
    );
    assert_eq!(
        phrase("pgrep -P 123"),
        "find processes started by the process 123"
    );
    assert_eq!(
        phrase("pgrep -v -x bash"),
        "find all processes except those named `bash`"
    );
    assert_eq!(category("pgrep -f x"), Some(Category::Find));
    assert_eq!(short("pgrep -f x"), "pgrep");
}

#[test]
fn pkill_and_killall_stop_processes() {
    assert_eq!(
        phrase("pkill -f 'vite dev'"),
        "stop processes whose command line matches `vite dev`"
    );
    assert_eq!(
        phrase("pkill -9 -f server"),
        "kill processes whose command line matches `server`"
    );
    assert_eq!(phrase("pkill -KILL -x node"), "kill processes named `node`");
    assert_eq!(
        phrase("pkill -HUP -x nginx"),
        "send the signal `HUP` to processes named `nginx`"
    );
    assert_eq!(
        phrase("pkill --signal USR1 -u app"),
        "send the signal `USR1` to processes of the user `app`"
    );
    assert_eq!(phrase("killall node"), "stop the processes named `node`");
    assert_eq!(
        phrase("killall -9 node python3"),
        "kill the processes named `node` and `python3`"
    );
    assert_eq!(
        phrase("killall -s HUP -u app nginx"),
        "send the signal `HUP` to the processes named `nginx` of the user `app`"
    );
    assert_eq!(
        phrase("killall -r '^vite'"),
        "stop the processes whose name matches `^vite`"
    );
    assert_eq!(phrase("killall -l"), "list the signal names");
    for cmd in ["pkill -f x", "killall x", "pkill -9 x"] {
        assert_eq!(category(cmd), Some(Category::Other), "{cmd}");
    }
    assert_eq!(short("pkill -f x"), "pkill");
}

#[test]
fn top() {
    assert_eq!(
        phrase("top -b -n 1"),
        "show the processes and the system load once"
    );
    assert_eq!(
        phrase("top -bn1 -o %MEM | head -20"),
        "show the processes and the system load once, sorted by `%MEM`"
    );
    assert_eq!(
        phrase("top -b -n 3 -d 2 -p 1234"),
        "show the process 1234 and the system load 3 times"
    );
    assert_eq!(phrase("top"), "show the processes and the system load");
    assert_eq!(category("top -b -n 1"), Some(Category::Read));
}

// ------------------------------------------------------------------ the machine

#[test]
fn machine_information() {
    assert_eq!(
        phrase("uptime"),
        "show how long the system has been up and its load"
    );
    assert_eq!(phrase("uptime -p"), "show how long the system has been up");
    assert_eq!(phrase("uptime -s"), "print when the system was started");
    assert_eq!(phrase("free -h"), "show the memory usage");
    assert_eq!(
        phrase("free -m -s 5"),
        "show the memory usage every 5 seconds"
    );
    assert_eq!(phrase("nproc"), "print the number of CPUs");
    assert_eq!(phrase("uname -a"), "print the system information");
    assert_eq!(phrase("uname -r"), "print the kernel release");
    assert_eq!(phrase("uname -m"), "print the machine hardware name");
    assert_eq!(phrase("uname"), "print the kernel name");
    assert_eq!(
        phrase("uname -sr"),
        "print the kernel name and the kernel release"
    );
    assert_eq!(phrase("lscpu"), "show the CPU details");
    assert_eq!(phrase("lsblk"), "list the block devices");
    assert_eq!(
        phrase("lsblk -f /dev/sda"),
        "list the block device /dev/sda"
    );
    assert_eq!(category("uptime"), Some(Category::Read));
    assert_eq!(category("free -g"), Some(Category::Read));
    assert_eq!(category("nproc"), Some(Category::Print));
    assert_eq!(category("lsblk"), Some(Category::Find));
    assert_eq!(phrase("free -V"), "print the free version");
    // Printed values written to a file.
    assert_eq!(
        phrase("nproc > cpus.txt"),
        "write the number of CPUs to cpus.txt"
    );
}

#[test]
fn df() {
    assert_eq!(phrase("df -h /srv"), "show the free disk space of /srv");
    assert_eq!(
        phrase("df -h"),
        "show the free disk space of all file systems"
    );
    assert_eq!(
        phrase("df -h /srv /var"),
        "show the free disk space of /srv and /var"
    );
    assert_eq!(
        phrase("df -i ."),
        "show the free inodes of the current folder"
    );
    assert_eq!(
        phrase("df --output=avail -m /srv"),
        "show the free disk space of /srv"
    );
    assert_eq!(
        phrase("df -t ext4 -x tmpfs"),
        "show the free disk space of all file systems"
    );
    assert_eq!(category("df -h"), Some(Category::Read));
    // `-h` is not help here.
    assert_eq!(short("df -h"), "df");
    assert_eq!(phrase("df --help"), "show the help of `df`");
}

// ------------------------------------------------------------------ network

#[test]
fn ip() {
    assert_eq!(phrase("ip a"), "show the network addresses");
    assert_eq!(phrase("ip -br addr"), "show the network addresses");
    assert_eq!(
        phrase("ip -4 addr show dev eth0"),
        "show the network addresses of `eth0` (IPv4)"
    );
    assert_eq!(phrase("ip route"), "show the routing table");
    assert_eq!(phrase("ip r show"), "show the routing table");
    assert_eq!(
        phrase("ip route get 192.0.2.1"),
        "show the route to 192.0.2.1"
    );
    assert_eq!(phrase("ip link"), "show the network interfaces");
    assert_eq!(
        phrase("ip -s link show eth0"),
        "show the network interfaces of `eth0`"
    );
    assert_eq!(phrase("ip neigh"), "show the neighbour table");
    assert_eq!(category("ip a"), Some(Category::Read));
    // Changes are no listing.
    assert_eq!(
        phrase("ip link set eth0 up"),
        "change the network configuration: `link set eth0 up`"
    );
    assert_eq!(
        category("ip addr add 192.0.2.5/24 dev eth0"),
        Some(Category::Other)
    );
    assert_eq!(category("ip route del default"), Some(Category::Other));
    // Commands run elsewhere and batch files: not described.
    unknown("ip netns exec blue ip a");
    unknown("ip -batch cmds.txt");
    unknown("ip xfrm state");
    assert_eq!(phrase("ip -V"), "print the ip version");
}

#[test]
fn dns_lookups_and_ping_go_to_the_network() {
    assert_eq!(
        phrase("dig +short example.com MX"),
        "look up the MX records of example.com"
    );
    assert_eq!(
        phrase("dig example.com"),
        "look up the A records of example.com"
    );
    assert_eq!(
        phrase("dig @192.0.2.53 example.com AAAA +noall +answer"),
        "look up the AAAA records of example.com at 192.0.2.53"
    );
    assert_eq!(
        phrase("dig -t txt example.com"),
        "look up the TXT records of example.com"
    );
    assert_eq!(phrase("dig -x 192.0.2.1"), "look up the name of 192.0.2.1");
    assert_eq!(
        phrase("host example.com"),
        "look up the addresses of example.com"
    );
    assert_eq!(
        phrase("host -t MX example.com 192.0.2.53"),
        "look up the MX records of example.com at 192.0.2.53"
    );
    assert_eq!(phrase("host 192.0.2.1"), "look up the name of 192.0.2.1");
    assert_eq!(
        phrase("nslookup example.com"),
        "look up the addresses of example.com"
    );
    assert_eq!(
        phrase("nslookup -type=NS example.com 192.0.2.53"),
        "look up the NS records of example.com at 192.0.2.53"
    );
    assert_eq!(phrase("ping -c 3 example.com"), "ping example.com 3 times");
    assert_eq!(phrase("ping -c1 -W 2 example.com"), "ping example.com once");
    assert_eq!(phrase("ping example.com"), "ping example.com");
    for cmd in [
        "dig example.com",
        "host example.com",
        "nslookup example.com",
        "ping x",
    ] {
        assert_eq!(category(cmd), Some(Category::Fetch), "{cmd}");
    }
    assert_eq!(short("dig +short example.com"), "dig");
    // Interactive nslookup reads its commands from stdin.
    unknown("nslookup");
    assert_eq!(phrase("dig -v"), "print the dig version");
}

// ------------------------------------------------------------------ services and logs

#[test]
fn journalctl() {
    assert_eq!(
        phrase("journalctl -u app --no-pager -n 50"),
        "show the last 50 log entries of the unit `app`"
    );
    assert_eq!(
        phrase("journalctl -u app --since '10 min ago'"),
        "show the log entries of the unit `app` since `10 min ago`"
    );
    assert_eq!(
        phrase("journalctl -fu app"),
        "follow the log entries of the unit `app`"
    );
    assert_eq!(
        phrase("journalctl -k --since today"),
        "show the kernel messages since `today`"
    );
    assert_eq!(
        phrase("journalctl --user -u app -g error"),
        "show the log entries of the user unit `app` matching `error`"
    );
    assert_eq!(
        phrase("journalctl -b -1 -p err"),
        "show the log entries of the boot `-1` with priority `err`"
    );
    assert_eq!(
        phrase("journalctl -b"),
        "show the log entries of the current boot"
    );
    assert_eq!(phrase("journalctl"), "show the log entries");
    assert_eq!(
        phrase("journalctl --disk-usage"),
        "show the disk usage of the journal"
    );
    assert_eq!(category("journalctl -u app"), Some(Category::Read));
    assert_eq!(
        phrase("journalctl --vacuum-time=2d"),
        "delete journal files older than `2d`"
    );
    assert_eq!(
        phrase("journalctl --vacuum-size=500M"),
        "delete old journal files until they take at most `500M`"
    );
    assert_eq!(
        category("journalctl --vacuum-files=3"),
        Some(Category::Delete)
    );
    unknown("journalctl --rotate");
    unknown("journalctl --flush");
    let f = files("journalctl --file system.journal");
    assert_eq!(f.read, ["/srv/app/system.journal"]);
}

#[test]
fn systemctl_reads() {
    assert_eq!(
        phrase("systemctl status app --no-pager"),
        "show the status of the service `app`"
    );
    assert_eq!(
        phrase("systemctl status app.timer"),
        "show the status of the unit `app.timer`"
    );
    assert_eq!(phrase("systemctl status"), "show the system status");
    assert_eq!(
        phrase("systemctl --user status app"),
        "show the status of the user service `app`"
    );
    assert_eq!(
        phrase("systemctl is-active app"),
        "show whether the service `app` is active"
    );
    assert_eq!(
        phrase("systemctl is-enabled app"),
        "show whether the service `app` is enabled"
    );
    assert_eq!(
        phrase("systemctl list-units --type=service --state=running"),
        "list the units"
    );
    assert_eq!(phrase("systemctl list-timers"), "list the timers");
    assert_eq!(phrase("systemctl"), "list the units");
    assert_eq!(
        phrase("systemctl show app -p ActiveState"),
        "show `ActiveState` of the service `app`"
    );
    assert_eq!(
        phrase("systemctl cat app"),
        "show the unit file of the service `app`"
    );
    assert_eq!(category("systemctl status app"), Some(Category::Read));
    assert_eq!(category("systemctl list-units"), Some(Category::Find));
    assert_eq!(short("systemctl status app"), "systemctl status");
}

#[test]
fn systemctl_changes() {
    assert_eq!(phrase("systemctl restart app"), "restart the service `app`");
    assert_eq!(
        phrase("sudo systemctl stop app worker"),
        "stop the services `app` and `worker`, as root"
    );
    assert_eq!(
        phrase("systemctl enable --now app"),
        "enable and start the service `app`"
    );
    assert_eq!(
        phrase("systemctl disable --now app"),
        "disable and stop the service `app`"
    );
    assert_eq!(phrase("systemctl enable app"), "enable the service `app`");
    assert_eq!(
        phrase("systemctl reload caddy"),
        "reload the service `caddy`"
    );
    assert_eq!(
        phrase("systemctl --user daemon-reload"),
        "reload the systemd configuration (user)"
    );
    assert_eq!(
        phrase("systemctl daemon-reload"),
        "reload the systemd configuration"
    );
    assert_eq!(phrase("systemctl mask app"), "mask the service `app`");
    assert_eq!(
        phrase("systemctl kill -s HUP app"),
        "send a signal to the service `app`"
    );
    assert_eq!(phrase("systemctl reboot"), "reboot the machine");
    assert_eq!(phrase("systemctl poweroff"), "power off the machine");
    assert_eq!(
        phrase("systemctl -H host.example.com restart app"),
        "restart the service `app` on host.example.com"
    );
    for cmd in [
        "systemctl restart app",
        "systemctl stop app",
        "systemctl daemon-reload",
        "systemctl reboot",
        "systemctl enable --now app",
    ] {
        assert_eq!(category(cmd), Some(Category::Other), "{cmd}");
    }
    assert_eq!(
        phrase("systemctl --dry-run reboot"),
        "show what `systemctl reboot` would do"
    );
    unknown("systemctl frobnicate app");
    unknown("systemctl edit app");
    assert_eq!(phrase("systemctl --version"), "print the systemctl version");
}

// ------------------------------------------------------------------ tmux

#[test]
fn tmux() {
    assert_eq!(
        phrase("tmux new-session -d -s web 'npm run dev'"),
        "start the tmux session `web` running `npm run dev` (detached)"
    );
    assert_eq!(
        phrase("tmux new -d -s web -c /srv/app"),
        "start the tmux session `web` in /srv/app (detached)"
    );
    assert_eq!(phrase("tmux"), "start a tmux session");
    assert_eq!(
        phrase("tmux send-keys -t web 'npm test' Enter"),
        "send `npm test` and Enter to the tmux pane `web`"
    );
    assert_eq!(
        phrase("tmux send -t web:0 C-c"),
        "send C-c to the tmux pane `web:0`"
    );
    assert_eq!(
        phrase("tmux capture-pane -p -t web"),
        "show the contents of the tmux pane `web`"
    );
    assert_eq!(
        phrase("tmux capture-pane -pt web -S -200"),
        "show the contents of the tmux pane `web` with 200 lines of history"
    );
    assert_eq!(
        phrase("tmux kill-session -t web"),
        "stop the tmux session `web`"
    );
    assert_eq!(
        phrase("tmux kill-server"),
        "stop the tmux server and all its sessions"
    );
    assert_eq!(phrase("tmux ls"), "list the tmux sessions");
    assert_eq!(phrase("tmux list-sessions"), "list the tmux sessions");
    assert_eq!(
        phrase("tmux has-session -t web"),
        "check whether the tmux session `web` exists"
    );
    assert_eq!(
        phrase("tmux list-panes -t web"),
        "list the tmux panes of `web`"
    );
    assert_eq!(phrase("tmux -L test ls"), "list the tmux sessions");
    assert_eq!(phrase("tmux -V"), "print the tmux version");
    assert_eq!(
        category("tmux new-session -d -s web 'npm run dev'"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("tmux send-keys -t web ls Enter"),
        Some(Category::RunCode)
    );
    assert_eq!(
        category("tmux capture-pane -p -t web"),
        Some(Category::Read)
    );
    assert_eq!(category("tmux kill-session -t web"), Some(Category::Other));
    assert_eq!(category("tmux ls"), Some(Category::Find));
    assert_eq!(short("tmux send-keys -t web ls Enter"), "tmux send-keys");
    assert_eq!(short("tmux send -t web ls Enter"), "tmux send-keys");
    // Several tmux commands at once, a shell command for the server, and commands not
    // described stay unknown.
    unknown("tmux new -d -s web \\; send-keys -t web ls Enter");
    unknown("tmux -c 'ls'");
    unknown("tmux run-shell 'ls'");
    // The command a pane runs names no files of this flow.
    assert_eq!(
        files("tmux new -d -s w 'cat notes.txt'"),
        shlens::Files::default()
    );
}

// ------------------------------------------------------------------ robustness

#[test]
fn incomplete_commands_never_fail() {
    for cmd in [
        "ss -",
        "ps -o",
        "ps p",
        "pgrep -",
        "pkill -",
        "killall",
        "lsof -i",
        "lsof -p",
        "ip",
        "ip -n",
        "dig @",
        "dig -x",
        "host",
        "ping",
        "ping -c",
        "journalctl -u",
        "systemctl",
        "systemctl -H",
        "tmux send-keys",
        "tmux new -s",
        "top -n",
        "df --output",
        "uname -",
    ] {
        let _ = step(cmd);
    }
}

#[test]
fn ps_lists_of_values() {
    // A value known only at runtime is not split.
    assert_eq!(
        phrase("ps -o pid= -p \"$a,$(cat pids.txt)\""),
        "show `pid=` of the process $a,$(cat pids.txt)"
    );
    assert_eq!(
        phrase("pgrep -f server | xargs ps -o pid,etime -p"),
        "find processes whose command line matches `server`"
    );
    assert_eq!(
        shlens::parse("pgrep -f server | xargs ps -o pid,etime -p").steps()[1].phrase,
        "show `pid,etime` of the processes given as input"
    );
}

// ------------------------------------------------------------------ review findings

#[test]
fn help_is_an_option_not_a_word_or_a_value() {
    // `help` as a name of a namespace or interface, and `-h` as an option's value.
    unknown("ip netns exec help ls");
    assert_eq!(
        phrase("ip link del help"),
        "change the network configuration: `link del help`"
    );
    assert_eq!(
        phrase("systemctl poweroff --message -h"),
        "power off the machine"
    );
    assert_eq!(
        phrase("journalctl -u app -g --help"),
        "show the log entries of the unit `app` matching `--help`"
    );
    assert_eq!(
        phrase("pgrep -f -- --help"),
        "find processes whose command line matches `--help`"
    );
    // Real help requests.
    assert_eq!(phrase("ip help"), "show the help of `ip`");
    assert_eq!(phrase("ip addr help"), "show the help of `ip`");
    assert_eq!(phrase("systemctl -h"), "show the help of `systemctl`");
    assert_eq!(phrase("ps --help all"), "show the help of `ps`");
    assert_eq!(phrase("dig -h"), "show the help of `dig`");
    assert_eq!(phrase("lsof -h"), "show the help of `lsof`");
}

#[test]
fn inverse_matching_negates_the_whole_selection() {
    assert_eq!(
        phrase("pkill --inverse sshd"),
        "stop all processes except those whose name matches `sshd`"
    );
    assert_eq!(
        phrase("pkill --inverse -u root"),
        "stop all processes except those of the user `root`"
    );
    assert_eq!(
        phrase("pgrep -v -u root"),
        "find all processes except those of the user `root`"
    );
    // pkill has no short `-v`.
    unknown_or_not_inverse("pkill -v sshd");
}

/// `pkill -v` is refused by pkill: it may stay unknown, but must not read as a match.
fn unknown_or_not_inverse(cmd: &str) {
    if let Some(op) = step(cmd).op {
        assert_eq!(op.category, Category::Other, "{cmd}");
        assert!(!step(cmd).phrase.contains("except"), "{cmd}");
    }
}

#[test]
fn dry_run_only_where_systemctl_supports_it() {
    // systemctl only honours --dry-run for the power and special target verbs.
    assert_eq!(
        phrase("systemctl --dry-run stop app"),
        "stop the service `app`"
    );
    assert_eq!(
        phrase("systemctl --dry-run disable --now app"),
        "disable and stop the service `app`"
    );
    assert_eq!(
        phrase("systemctl --dry-run poweroff"),
        "show what `systemctl poweroff` would do"
    );
}
