//! System information and control: sockets (ss, netstat, lsof), processes (ps, pgrep,
//! pkill, killall, top), the machine (uptime, free, df, nproc, uname, lscpu, lsblk), the
//! network (ip, dig, host, nslookup, ping), services and logs (systemctl, journalctl) and
//! tmux. Option tables follow each tool's `--help`.

use super::modern::{self, Takes};
use super::search::{attached_value, next_value};
use super::{
    Args, Cx, EXACT, GNU, OpExt, Syntax, list, long_option, may_split, op, q, shell_changes,
};
use crate::ir::{Category, Operation, Target, Word};

const STOP_OPT: Syntax = Syntax {
    abbreviate: false,
    permute: false,
    negate: false,
};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    // Version checks for the custom-parsed tools (`strict` tools check version in their tables).
    if let [w] = cx.args {
        let is_ver = match cx.name {
            "ps" => matches!(w.text.as_str(), "--version" | "-V" | "V"),
            "lsof" | "dig" => w.text == "-v",
            "ip" => matches!(w.text.as_str(), "-V" | "-Version"),
            "nslookup" => w.text == "-version",
            _ => false,
        };
        if is_ver {
            return Some(version_op(cx.name));
        }
    }
    match cx.name {
        "ss" => ss(cx),
        "netstat" => netstat(cx),
        "lsof" => lsof(cx),
        "ps" => ps(cx),
        "pgrep" => pgrep(cx),
        "pkill" => pkill(cx),
        "killall" => killall(cx),
        "top" => top(cx),
        "uptime" => uptime(cx),
        "free" => free(cx),
        "nproc" => nproc(cx),
        "uname" => uname(cx),
        "lscpu" => lscpu(cx),
        "lsblk" => lsblk(cx),
        "df" => df(cx),
        "ip" => ip(cx),
        "dig" => dig(cx),
        "host" => host(cx),
        "nslookup" => nslookup(cx),
        "ping" => ping(cx),
        "journalctl" => journalctl(cx),
        "systemctl" => systemctl(cx),
        "tmux" => tmux(cx),
        _ => None,
    }
}

/// Parse `words` strictly against `table` (`cx.strict_words`), returning `Err(op)` when a
/// help or version flag appears among the parsed options.
fn parse_strict<'a>(
    cx: &'a Cx<'a>,
    words: &'a [Word],
    table: &'static str,
    syntax: Syntax,
    help: &[&str],
    version: &[&str],
) -> Option<Result<Args<'a>, Operation>> {
    let a = cx.strict_words(words, table, syntax)?;
    check_special(cx.name, a, help, version)
}

fn check_special<'a>(
    name: &str,
    a: Args<'a>,
    help: &[&str],
    version: &[&str],
) -> Option<Result<Args<'a>, Operation>> {
    for (f, _) in &a.flags {
        if help.contains(&f.as_str()) {
            return Some(Err(help_op(name)));
        }
        if version.contains(&f.as_str()) {
            return Some(Err(version_op(name)));
        }
    }
    Some(Ok(a))
}

/// Like `ops::strict` (`GNU` rules), except options marked `=?` may also consume the next
/// word when `takes_next(canonical, next)` holds (used by `top -w 120` and `journalctl -n
/// 50` / `-b -1`).
fn strict_optional_next<'a>(
    words: &'a [Word],
    table: &'static str,
    takes_next: impl Fn(&str, &Word) -> bool,
) -> Option<Args<'a>> {
    let mut flags: Vec<(String, Option<Word>)> = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" {
            operands.extend(&words[i..]);
            break;
        }
        if t == "-" || !t.starts_with('-') {
            operands.push(w);
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            if shell_changes(w, name) {
                return None;
            }
            let o = long_option(table, name, true)?;
            let canonical = o.canonical.to_string();
            match (o.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing, None) => flags.push((canonical, None)),
                (Takes::Value | Takes::Attached, Some(v)) => {
                    flags.push((canonical, Some(attached_value(w, v)?)));
                }
                (Takes::Value, None) => {
                    flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                }
                (Takes::Attached, None) => {
                    if let Some(next) = words.get(i)
                        && takes_next(&canonical, next)
                    {
                        if may_split(next) {
                            return None;
                        }
                        i += 1;
                        flags.push((canonical, Some(next.clone())));
                    } else {
                        flags.push((canonical, None));
                    }
                }
                _ => return None,
            }
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            if shell_changes(w, &c.to_string()) {
                return None;
            }
            let o = modern::lookup(table, &format!("-{c}"))?;
            let canonical = o.canonical.to_string();
            let rest = &cluster[pos + c.len_utf8()..];
            match o.takes {
                Takes::Nothing => {
                    flags.push((canonical, None));
                    continue;
                }
                Takes::Value | Takes::Attached if !rest.is_empty() => {
                    flags.push((canonical, Some(attached_value(w, rest)?)));
                }
                Takes::Value => {
                    flags.push((canonical, Some(next_value(words, &mut i)?.clone())));
                }
                Takes::Attached => {
                    if let Some(next) = words.get(i)
                        && takes_next(&canonical, next)
                    {
                        if may_split(next) {
                            return None;
                        }
                        i += 1;
                        flags.push((canonical, Some(next.clone())));
                    } else {
                        flags.push((canonical, None));
                    }
                }
                _ => return None,
            }
            break;
        }
    }
    Some(Args { flags, operands })
}

macro_rules! sys_args {
    ($cx:expr, $words:expr, $table:expr, $syntax:expr, $help:expr, $ver:expr) => {
        match parse_strict($cx, $words, $table, $syntax, $help, $ver)? {
            Ok(a) => a,
            Err(op) => return Some(op),
        }
    };
}

pub(super) fn help_op(name: &str) -> Operation {
    op(
        Category::Print,
        &format!("show the help of {}", q(name)),
        "help",
    )
    .outputs(vec![Target::Stdout])
}

pub(super) fn version_op(name: &str) -> Operation {
    op(
        Category::Print,
        &format!("print the {name} version"),
        "version",
    )
    .outputs(vec![Target::Stdout])
}

/// An operation whose result goes to stdout.
pub(super) fn shown(category: Category, phrase: String, short: &str) -> Operation {
    op(category, &phrase, short).outputs(vec![Target::Stdout])
}

fn printed(phrase: &str, short: &str) -> Operation {
    shown(Category::Print, phrase.to_string(), short)
}

fn texts(words: &[&Word]) -> Vec<String> {
    words.iter().map(|w| w.text.clone()).collect()
}

fn joined(words: &[&Word]) -> String {
    texts(words).join(" ")
}

/// `" (a, b)"`, or nothing.
fn notes(notes: &[&str]) -> String {
    if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    }
}

/// The values of a list option, split at commas: `-p 1,2 -p 3`.
fn items(a: &Args, names: &[&str]) -> Vec<String> {
    a.values(names)
        .iter()
        .flat_map(|w| split_list(&w.text, w.dynamic))
        .collect()
}

/// A list value (`1,2`, `1 2`) as its items; a value known only at runtime stays whole
/// (`$p,$(…)` would split inside the substitution).
fn split_list(v: &str, dynamic: bool) -> Vec<String> {
    if dynamic {
        return vec![v.to_string()];
    }
    v.split([',', ' '])
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// "the process 1", "the processes 1 and 2".
pub(super) fn processes(ids: &[String]) -> String {
    let noun = if ids.len() == 1 {
        "the process"
    } else {
        "the processes"
    };
    format!("{noun} {}", list(ids.to_vec()))
}

/// "the user `a`", "the users `a` and `b`".
fn users(names: &[String]) -> String {
    let noun = if names.len() == 1 {
        "the user"
    } else {
        "the users"
    };
    format!("{noun} {}", list(names.iter().map(|n| q(n)).collect()))
}

// ------------------------------------------------------------------ sockets

const SS_TABLE: &str = "\
    -h|--help -V|--version -n|--numeric -r|--resolve -a|--all -l|--listening \
    -B|--bound-inactive -o|--options -e|--extended -m|--memory -p|--processes \
    -T|--threads -i|--info --tipcinfo -s|--summary --tos --cgroup -b|--bpf \
    --bpf-maps --bpf-map-id= -E|--events -Z|--context -z|--contexts -N|--net= \
    -4|--ipv4 -6|--ipv6 -0|--packet -t|--tcp -M|--mptcp -S|--sctp -u|--udp \
    -d|--dccp -w|--raw -x|--unix --tipc --vsock --xdp -f|--family= -K|--kill \
    -H|--no-header -Q|--no-queues -O|--oneline --inet-sockopt \
    -A|--query|--socket= -D|--diag= -F|--filter=";

/// The socket types a listing is limited to, in the order of `ss --help`.
fn socket_types(a: &Args, table: &[(&[&str], &'static str)]) -> Vec<&'static str> {
    table
        .iter()
        .filter(|(names, _)| a.has(names))
        .map(|(_, label)| *label)
        .collect()
}

/// "list the listening TCP sockets": what both ss and netstat list.
struct Sockets {
    verb: &'static str,
    all: bool,
    listening: bool,
    types: Vec<&'static str>,
    filter: String,
    notes: Vec<&'static str>,
}

impl Sockets {
    fn phrase(&self) -> String {
        let mut words = vec![self.verb];
        if self.all {
            words.push("all");
        } else {
            words.push("the");
            words.push(if self.listening {
                "listening"
            } else {
                "connected"
            });
        }
        let types = list(self.types.iter().map(|t| t.to_string()).collect());
        if !types.is_empty() {
            words.push(&types);
        }
        let mut phrase = format!("{} sockets", words.join(" "));
        if !self.filter.is_empty() {
            phrase.push_str(&format!(" matching {}", q(&self.filter)));
        }
        phrase + &notes(&self.notes)
    }
}

fn ss(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, SS_TABLE, GNU, &["--help"], &["--version"]);
    let mut inputs = Vec::new();
    let mut outputs = vec![Target::Stdout];
    if let Some(f) = a.value(&["--filter"]) {
        inputs.push(cx.target(f));
    }
    if let Some(f) = a.value(&["--diag"]) {
        outputs.push(cx.target(f));
    }
    if a.has(&["--summary"]) {
        return Some(
            shown(Category::Read, "show the socket summary".into(), "ss")
                .inputs(inputs)
                .outputs(outputs),
        );
    }
    let mut types = socket_types(
        &a,
        &[
            (&["--packet"], "packet"),
            (&["--tcp"], "TCP"),
            (&["--mptcp"], "MPTCP"),
            (&["--sctp"], "SCTP"),
            (&["--udp"], "UDP"),
            (&["--dccp"], "DCCP"),
            (&["--raw"], "raw"),
            (&["--unix"], "Unix"),
            (&["--tipc"], "TIPC"),
            (&["--vsock"], "vsock"),
            (&["--xdp"], "XDP"),
        ],
    );
    let mut notes = Vec::new();
    match a
        .value(&["--family"])
        .map(|w| w.text.as_str())
        .or_else(|| a.has(&["--ipv4"]).then_some("inet"))
        .or_else(|| a.has(&["--ipv6"]).then_some("inet6"))
    {
        Some("inet") => notes.push("IPv4"),
        Some("inet6") => notes.push("IPv6"),
        Some("unix") if !types.contains(&"Unix") => types.push("Unix"),
        _ => {}
    }
    let kill = a.has(&["--kill"]);
    if a.has(&["--processes"]) && !kill {
        notes.insert(0, "with processes");
    }
    let sockets = Sockets {
        verb: if kill { "close" } else { "list" },
        all: a.has(&["--all"]),
        listening: a.has(&["--listening"]),
        types,
        filter: joined(&a.operands),
        notes,
    };
    let phrase = if a.has(&["--events"]) && !kill {
        let types = list(sockets.types.iter().map(|t| t.to_string()).collect());
        let types = if types.is_empty() {
            String::new()
        } else {
            format!("{types} ")
        };
        format!("show the {types}sockets as they are closed")
    } else {
        sockets.phrase()
    };
    let category = if kill {
        Category::Other
    } else if a.has(&["--events"]) {
        Category::Read
    } else {
        Category::Find
    };
    Some(op(category, &phrase, "ss").inputs(inputs).outputs(outputs))
}

const NETSTAT_TABLE: &str = "\
    -h|--help -V|--version -r|--route -i|--interfaces -g|--groups -s|--statistics \
    -M|--masquerade -v|--verbose -W|--wide -n|--numeric --numeric-hosts \
    --numeric-ports --numeric-users -N|--symbolic -e|--extend -p|--programs \
    -o|--timers -c|--continuous -l|--listening -a|--all -F|--fib -C|--cache \
    -Z|--context -t|--tcp -u|--udp -U|--udplite -S|--sctp -w|--raw -x|--unix \
    --ax25 --ipx --netrom --inet --inet6 --rose --ddp --x25 -4 -6 -A=";

fn netstat(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, NETSTAT_TABLE, GNU, &["--help"], &["--version"]);
    if !a.operands.is_empty() {
        return None;
    }
    let read = |phrase: &str| Some(shown(Category::Read, phrase.into(), "netstat"));
    if a.has(&["--route"]) {
        return read("show the routing table");
    }
    if a.has(&["--interfaces"]) {
        return read("show the network interfaces");
    }
    if a.has(&["--statistics"]) {
        return read("show the network statistics");
    }
    if a.has(&["--groups"]) {
        return read("show the multicast group memberships");
    }
    if a.has(&["--masquerade"]) {
        return read("show the masqueraded connections");
    }
    let types = socket_types(
        &a,
        &[
            (&["--tcp"], "TCP"),
            (&["--udp"], "UDP"),
            (&["--udplite"], "UDP-Lite"),
            (&["--sctp"], "SCTP"),
            (&["--raw"], "raw"),
            (&["--unix"], "Unix"),
        ],
    );
    let mut notes = Vec::new();
    if a.has(&["--programs"]) {
        notes.push("with processes");
    }
    if a.has(&["-4"]) {
        notes.push("IPv4");
    } else if a.has(&["-6"]) {
        notes.push("IPv6");
    }
    let sockets = Sockets {
        verb: "list",
        all: a.has(&["--all"]),
        listening: a.has(&["--listening"]),
        types,
        filter: String::new(),
        notes,
    };
    Some(shown(Category::Find, sockets.phrase(), "netstat"))
}

/// What `lsof -i SPEC` selects: `[46][protocol][@host][:port]`.
fn inet_spec(spec: &str) -> String {
    let spec = spec.trim_start_matches(['4', '6']);
    let (rest, port) = match spec.rsplit_once(':') {
        Some((r, p)) if !p.contains(']') => (r, Some(p)),
        _ => (spec, None),
    };
    let (proto, host) = match rest.split_once('@') {
        Some((p, h)) => (p, Some(h)),
        None => (rest, None),
    };
    let proto = proto.to_uppercase();
    let mut out = String::new();
    if let Some(p) = port.filter(|p| !p.is_empty()) {
        if !proto.is_empty() {
            out.push_str(&format!("{proto} "));
        }
        out.push_str(&format!("port {p}"));
        if let Some(h) = host {
            out.push_str(&format!(" of {h}"));
        }
    } else if let Some(h) = host {
        out.push_str(h);
        if !proto.is_empty() {
            out.push_str(&format!(" over {proto}"));
        }
    } else if !proto.is_empty() {
        out.push_str(&format!("{proto} connections"));
    }
    out
}

/// A word after a bare `-i` that is its value: `:3000`, `@host`, `TCP:80`, `4`.
fn looks_like_inet(t: &str) -> bool {
    let lower = t.to_ascii_lowercase();
    let rest = lower.trim_start_matches(['4', '6']);
    t.starts_with([':', '@'])
        || (rest.len() < lower.len() && (rest.is_empty() || rest.starts_with([':', '@'])))
        || ["tcp", "udp"].iter().any(|p| {
            rest.strip_prefix(p)
                .is_some_and(|r| r.is_empty() || r.starts_with([':', '@']))
        })
}

fn lsof(cx: &Cx) -> Option<Operation> {
    let mut terse = false;
    let mut inet: Vec<String> = Vec::new();
    let mut listen = false;
    let mut pids = Vec::new();
    let mut user_names = Vec::new();
    let mut commands = Vec::new();
    let mut dirs: Vec<&Word> = Vec::new();
    let mut names: Vec<&Word> = Vec::new();
    let words = cx.args;
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t == "--" {
            names.extend(words.get(i..).unwrap_or_default());
            break;
        }
        let Some(sign) = t.chars().next().filter(|c| matches!(c, '-' | '+')) else {
            names.push(w);
            continue;
        };
        if t.len() == 1 {
            names.push(w);
            continue;
        }
        let chars: Vec<char> = t[1..].chars().collect();
        let mut j = 0;
        while let Some(&c) = chars.get(j) {
            let rest: String = chars[j + 1..].iter().collect();
            // A value: the rest of the word, else the next word.
            let mut value = || -> Option<String> {
                if rest.is_empty() {
                    let v = words.get(i)?.text.clone();
                    i += 1;
                    Some(v)
                } else {
                    Some(rest.clone())
                }
            };
            match (sign, c) {
                ('-', 'a' | 'b' | 'l' | 'n' | 'N' | 'O' | 'P' | 'R' | 'U' | 'V' | 'X' | 'H') => {}
                ('-', 'Q' | 'E' | 'w') | ('+', 'w' | 'E') => {}
                ('-', 't') => terse = true,
                ('-', 'h' | '?') => return Some(help_op("lsof")),
                ('-', 'i') => {
                    let spec = if !rest.is_empty() {
                        rest
                    } else if let Some(next) = words.get(i).filter(|n| looks_like_inet(&n.text)) {
                        i += 1;
                        next.text.clone()
                    } else {
                        String::new()
                    };
                    inet.push(spec);
                    break;
                }
                ('-', 's') => {
                    // `-sTCP:LISTEN` selects by state; a bare `-s` adds the size column.
                    if !rest.is_empty() {
                        listen |= rest.to_ascii_uppercase().contains("LISTEN");
                        if rest.starts_with('^') || rest.contains(":^") {
                            return None;
                        }
                    }
                    break;
                }
                ('-', 'p') => pids.push(value()?),
                ('-', 'u') => user_names.push(value()?),
                ('-', 'c') => commands.push(value()?),
                ('-', 'd') | ('+', 'c') => {
                    value()?;
                    break;
                }
                ('+', 'D' | 'd') => {
                    if rest.is_empty() {
                        dirs.push(words.get(i)?);
                        i += 1;
                    } else {
                        return None;
                    }
                    break;
                }
                // Optional values, attached only.
                ('-', 'g' | 'F' | 'r' | 'S' | 'T' | 'o') => break,
                _ => return None,
            }
            j += 1;
        }
    }
    // An excluded set (`-p ^123`) is no selection of these.
    if pids
        .iter()
        .chain(&user_names)
        .chain(&commands)
        .any(|v| v.starts_with('^'))
    {
        return None;
    }
    let who = if terse {
        "the IDs of the processes"
    } else {
        "the processes"
    };
    let kinds = [
        !inet.is_empty(),
        !pids.is_empty(),
        !user_names.is_empty(),
        !commands.is_empty(),
        !dirs.is_empty(),
        !names.is_empty(),
    ]
    .iter()
    .filter(|k| **k)
    .count();
    let phrase = if kinds == 0 {
        if terse {
            "list the IDs of the processes with open files".to_string()
        } else {
            "list all open files".to_string()
        }
    } else if kinds > 1 {
        format!("list the open files of {who} selected")
    } else if !inet.is_empty() {
        let specs: Vec<String> = inet
            .iter()
            .map(|s| inet_spec(s))
            .filter(|s| !s.is_empty())
            .collect();
        if specs.is_empty() {
            format!("list {who} with network connections")
        } else {
            let verb = if listen { "listening on" } else { "using" };
            format!("list {who} {verb} {}", list(specs))
        }
    } else if !pids.is_empty() {
        let ids: Vec<String> = pids
            .iter()
            .flat_map(|p| p.split(','))
            .map(str::to_string)
            .collect();
        format!("list the files opened by {}", processes(&ids))
    } else if !user_names.is_empty() {
        let names: Vec<String> = user_names
            .iter()
            .flat_map(|p| p.split(','))
            .map(str::to_string)
            .collect();
        format!("list the files opened by {}", users(&names))
    } else if !commands.is_empty() {
        format!(
            "list the files opened by processes whose name starts with {}",
            list(commands.iter().map(|c| q(c)).collect())
        )
    } else if !dirs.is_empty() {
        format!(
            "list {who} with files open under {}",
            list(dirs.iter().map(|w| cx.show(w)).collect())
        )
    } else {
        format!(
            "list {who} that have {} open",
            list(names.iter().map(|w| cx.show(w)).collect())
        )
    };
    Some(shown(Category::Find, phrase, "lsof"))
}

// ------------------------------------------------------------------ processes

/// What `ps` selects.
#[derive(Default)]
struct PsSelection {
    all: bool,
    with_tty: bool,
    own: bool,
    running: bool,
    deselect: bool,
    tree: bool,
    pids: Vec<String>,
    /// `xargs ps -p`
    pids_from_input: bool,
    ppids: Vec<String>,
    names: Vec<String>,
    users: Vec<String>,
    other: bool,
    format: Option<String>,
    sort: Option<String>,
}

fn ps(cx: &Cx) -> Option<Operation> {
    let mut s = PsSelection::default();
    let words = cx.args;
    let mut i = 0;
    let split = |(v, dynamic): (String, bool)| split_list(&v, dynamic);
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some((v.to_string(), w.dynamic))),
                None => (long, None),
            };
            let mut value = || -> Option<(String, bool)> {
                attached.clone().or_else(|| {
                    let v = words.get(i)?;
                    i += 1;
                    Some((v.text.clone(), v.dynamic))
                })
            };
            match name {
                "pid" | "quick-pid" => s.pids.extend(split(value()?)),
                "ppid" => s.ppids.extend(split(value()?)),
                "user" | "User" => s.users.extend(split(value()?)),
                "group" | "Group" | "sid" | "tty" => {
                    value()?;
                    s.other = true;
                }
                "format" => s.format = Some(value()?.0),
                "sort" => s.sort = Some(value()?.0),
                "cols" | "columns" | "width" | "rows" | "lines" => {
                    value()?;
                }
                "help" => return Some(help_op("ps")),
                "deselect" => s.deselect = true,
                "forest" => s.tree = true,
                "context" | "headers" | "no-headers" | "signames" | "cumulative" | "info" => {}
                _ => return None,
            }
            continue;
        }
        let unix = t.starts_with('-');
        let chars: Vec<char> = t.trim_start_matches('-').chars().collect();
        if chars.is_empty() {
            return None;
        }
        // `ps 1234`: process IDs.
        if !unix && chars.iter().all(|c| c.is_ascii_digit() || *c == ',') {
            s.pids.extend(split((t.to_string(), w.dynamic)));
            continue;
        }
        let mut j = 0;
        while let Some(&c) = chars.get(j) {
            let rest: String = chars[j + 1..].iter().collect();
            let mut value = || -> Option<(String, bool)> {
                if rest.is_empty() {
                    let v = words.get(i)?;
                    i += 1;
                    Some((v.text.clone(), v.dynamic))
                } else {
                    Some((rest.clone(), w.dynamic))
                }
            };
            match (unix, c) {
                (true, 'A' | 'e' | 'd') => s.all = true,
                (true, 'a') => s.with_tty = true,
                (true, 'N') => s.deselect = true,
                (true, 'H') => s.tree = true,
                (true, 'C') => {
                    s.names.extend(split(value()?));
                    break;
                }
                (_, 'p' | 'q') => {
                    // `xargs ps -p`: the IDs are the inputs.
                    match value() {
                        Some(v) => s.pids.extend(split(v)),
                        None if cx.io.args_from_stdin => s.pids_from_input = true,
                        None => return None,
                    }
                    break;
                }
                (true, 'u' | 'U') | (false, 'U') => {
                    s.users.extend(split(value()?));
                    break;
                }
                (true, 'G' | 'g' | 's' | 't') | (false, 't') => {
                    value()?;
                    s.other = true;
                    break;
                }
                (_, 'o') => {
                    s.format = Some(value()?.0);
                    break;
                }
                (_, 'O') | (true, 'D') => {
                    value()?;
                    break;
                }
                (false, 'k') => {
                    s.sort = Some(value()?.0);
                    break;
                }
                (
                    true,
                    'f' | 'F' | 'l' | 'j' | 'y' | 'c' | 'P' | 'M' | 'Z' | 'w' | 'L' | 'T' | 'm',
                ) => {}
                (false, 'a') => s.with_tty = true,
                (false, 'x') => s.own = true,
                (false, 'r') => s.running = true,
                (false, 'f') => s.tree = true,
                (false, 'T') => s.other = true,
                (
                    false,
                    'u' | 'e' | 'w' | 'c' | 'n' | 'S' | 'h' | 'j' | 'l' | 's' | 'v' | 'X' | 'H'
                    | 'm' | 'L' | 'Z',
                ) => {}
                _ => return None,
            }
            j += 1;
        }
    }
    let selection = if s.deselect {
        None
    } else if s.all || (s.with_tty && s.own) {
        Some("all processes".to_string())
    } else {
        let mut parts = Vec::new();
        if !s.pids.is_empty() {
            parts.push(processes(&s.pids));
        }
        if s.pids_from_input {
            parts.push("the processes given as input".to_string());
        }
        if !s.ppids.is_empty() {
            parts.push(format!("the children of {}", processes(&s.ppids)));
        }
        if !s.names.is_empty() {
            parts.push(format!(
                "the processes named {}",
                list(s.names.iter().map(|n| q(n)).collect())
            ));
        }
        if !s.users.is_empty() {
            parts.push(format!("the processes of {}", users(&s.users)));
        }
        if s.other {
            None
        } else if !parts.is_empty() {
            Some(list(parts))
        } else if s.with_tty {
            Some("the processes with a terminal".to_string())
        } else if s.own {
            Some("the processes of the current user".to_string())
        } else {
            Some("the processes of this terminal".to_string())
        }
    };
    let mut phrase = match (&s.format, selection) {
        (Some(f), Some(sel)) => format!("show {} of {sel}", q(f)),
        (None, Some(sel)) => format!("list {sel}"),
        (_, None) => "list processes".to_string(),
    };
    if s.running && !s.deselect {
        phrase.push_str(" (running only)");
    }
    if s.tree {
        phrase.push_str(" as a tree");
    }
    if let Some(sort) = &s.sort {
        phrase.push_str(&format!(", sorted by {}", q(sort)));
    }
    Some(shown(Category::Find, phrase, "ps"))
}

const PGREP_TABLE: &str = "\
    -h|--help -V|--version -d|--delimiter= -l|--list-name -a|--list-full \
    -v|--inverse -w|--lightweight -c|--count -f|--full -g|--pgroup= -G|--group= \
    -i|--ignore-case -n|--newest -o|--oldest -O|--older= -P|--parent= \
    -s|--session= --signal= -t|--terminal= -u|--euid= -U|--uid= -x|--exact \
    -F|--pidfile= -L|--logpidfile -r|--runstates= -A|--ignore-ancestors \
    --cgroup= --ns= --nslist=";

const PKILL_TABLE: &str = "\
    -h|--help -V|--version -H|--require-handler -q|--queue= -e|--echo -c|--count \
    -f|--full -g|--pgroup= -G|--group= -i|--ignore-case -n|--newest -o|--oldest \
    -O|--older= -P|--parent= -s|--session= --signal= -t|--terminal= -u|--euid= \
    -U|--uid= -x|--exact -F|--pidfile= -L|--logpidfile -r|--runstates= \
    -A|--ignore-ancestors --cgroup= --ns= --nslist= --inverse";

const SIGNALS: &[&str] = &[
    "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "IOT", "BUS", "FPE", "KILL", "USR1", "SEGV",
    "USR2", "PIPE", "ALRM", "TERM", "STKFLT", "CHLD", "CONT", "STOP", "TSTP", "TTIN", "TTOU",
    "URG", "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "IO", "POLL", "PWR", "SYS",
];

/// A signal name or number (`KILL`, `SIGKILL`, `9`), normalized: `KILL`, `9`.
pub(super) fn signal(s: &str) -> Option<String> {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        return Some(s.to_string());
    }
    let upper = s.to_ascii_uppercase();
    let name = upper.strip_prefix("SIG").unwrap_or(&upper);
    (SIGNALS.contains(&name) || name.starts_with("RTMIN") || name.starts_with("RTMAX"))
        .then(|| name.to_string())
}

/// A leading `-KILL` / `-9`: the signal of kill, pkill and killall.
pub(super) fn leading_signal(args: &[Word]) -> (Option<String>, &[Word]) {
    if let Some(first) = args.first()
        && !first.dynamic
        && !may_split(first)
        && let Some(sig) = first.text.strip_prefix('-').and_then(signal)
    {
        return (Some(sig), &args[1..]);
    }
    (None, args)
}

/// "stop", "kill" or "send the signal `HUP` to": what a signal does to a process.
pub(super) fn signal_verb(sig: Option<&str>) -> String {
    match sig {
        None | Some("TERM" | "15" | "INT" | "2" | "QUIT" | "3") => "stop".into(),
        Some("KILL" | "9") => "kill".into(),
        Some(s) => format!("send the signal {} to", q(s)),
    }
}

/// The selection of pgrep / pkill: " whose command line matches `x`", " of the user `u`".
fn pattern_clause(a: &Args) -> Option<String> {
    if a.operands.len() > 1 {
        return None;
    }
    let mut clause = String::new();
    let owners = items(a, &["--euid", "--uid"]);
    if !owners.is_empty() {
        clause.push_str(&format!(" of {}", users(&owners)));
    }
    let parents = items(a, &["--parent"]);
    if !parents.is_empty() {
        clause.push_str(&format!(" started by {}", processes(&parents)));
    }
    if let Some(p) = a.operands.first() {
        let p = q(&p.text);
        let full = a.has(&["--full"]);
        let exact = a.has(&["--exact"]);
        clause.push_str(&match (full, exact) {
            (true, true) => format!(" whose command line is {p}"),
            (true, false) => format!(" whose command line matches {p}"),
            (false, true) => format!(" named {p}"),
            (false, false) => format!(" whose name matches {p}"),
        });
        if a.has(&["--ignore-case"]) {
            clause.push_str(" (ignoring case)");
        }
    }
    let selects = !clause.is_empty()
        || a.has(&[
            "--pgroup",
            "--group",
            "--session",
            "--terminal",
            "--pidfile",
            "--runstates",
            "--cgroup",
            "--ns",
            "--older",
        ]);
    selects.then_some(clause)
}

/// "processes", "the newest process"; with `--inverse` (which negates every selection
/// criterion) "all processes except those".
fn which_processes(a: &Args) -> &'static str {
    if a.has(&["--inverse"]) {
        "all processes except those"
    } else if a.has(&["--newest"]) {
        "the newest process"
    } else if a.has(&["--oldest"]) {
        "the oldest process"
    } else {
        "processes"
    }
}

fn pidfile(cx: &Cx, a: &Args) -> Vec<Target> {
    a.value(&["--pidfile"])
        .map(|f| vec![cx.target(f)])
        .unwrap_or_default()
}

fn pgrep(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, PGREP_TABLE, GNU, &["--help"], &["--version"]);
    let clause = pattern_clause(&a)?;
    let head = if a.has(&["--count"]) {
        format!("count {}", which_processes(&a))
    } else {
        format!("find {}", which_processes(&a))
    };
    let note = if a.has(&["--list-full"]) {
        " (with command lines)"
    } else if a.has(&["--list-name"]) {
        " (with names)"
    } else {
        ""
    };
    Some(shown(Category::Find, format!("{head}{clause}{note}"), "pgrep").inputs(pidfile(cx, &a)))
}

fn pkill(cx: &Cx) -> Option<Operation> {
    let (sig, rest) = leading_signal(cx.args);
    let a = sys_args!(cx, rest, PKILL_TABLE, GNU, &["--help"], &["--version"]);
    let sig = a.value(&["--signal"]).and_then(|w| signal(&w.text)).or(sig);
    if a.value(&["--signal"])
        .is_some_and(|w| signal(&w.text).is_none())
    {
        return None;
    }
    let clause = pattern_clause(&a)?;
    let phrase = format!(
        "{} {}{clause}",
        signal_verb(sig.as_deref()),
        which_processes(&a)
    );
    Some(op(Category::Other, &phrase, "pkill").inputs(pidfile(cx, &a)))
}

const KILLALL_TABLE: &str = "\
    --help -V|--version -e|--exact -I|--ignore-case -g|--process-group \
    -y|--younger-than= -o|--older-than= -i|--interactive -l|--list -q|--quiet \
    -r|--regexp -s|--signal= -u|--user= -v|--verbose -w|--wait -n|--ns= \
    -Z|--context=";

fn killall(cx: &Cx) -> Option<Operation> {
    let (sig, rest) = leading_signal(cx.args);
    let a = sys_args!(cx, rest, KILLALL_TABLE, GNU, &["--help"], &["--version"]);
    if a.has(&["--list"]) {
        return Some(shown(
            Category::Find,
            "list the signal names".into(),
            "killall",
        ));
    }
    let given = a.value(&["--signal"]);
    if given.is_some_and(|w| signal(&w.text).is_none()) {
        return None;
    }
    let sig = given.and_then(|w| signal(&w.text)).or(sig);
    let owners = items(&a, &["--user"]);
    let names = list(a.operands.iter().map(|w| q(&w.text)).collect());
    let mut phrase = format!("{} the processes", signal_verb(sig.as_deref()));
    if !a.operands.is_empty() {
        if a.has(&["--regexp"]) {
            phrase.push_str(&format!(" whose name matches {names}"));
        } else {
            phrase.push_str(&format!(" named {names}"));
        }
    } else if owners.is_empty() {
        return None;
    }
    if !owners.is_empty() {
        phrase.push_str(&format!(" of {}", users(&owners)));
    }
    Some(op(Category::Other, &phrase, "killall"))
}

const TOP_TABLE: &str = "\
    -h|--help -V|--version -b|--batch-mode -c|--cmdline-toggle -d|--delay= \
    -E|--scale-summary-mem= -e|--scale-task-mem= -H|--threads-show \
    -i|--idle-toggle -n|--iterations= -O|--list-fields -o|--sort-override= \
    -p|--pid= -S|--accum-time-toggle -s|--secure-mode -U|--filter-any-user= \
    -u|--filter-only-euser= -w|--width=? -1|--single-cpu-toggle";

fn top(cx: &Cx) -> Option<Operation> {
    let a = strict_optional_next(cx.args, TOP_TABLE, |opt, next| {
        opt == "--width" && !next.text.is_empty() && next.text.chars().all(|c| c.is_ascii_digit())
    })?;
    let a = match check_special(cx.name, a, &["--help"], &["--version"])? {
        Ok(a) => a,
        Err(op) => return Some(op),
    };
    if a.has(&["--list-fields"]) || !a.operands.is_empty() {
        return None;
    }
    let pids = items(&a, &["--pid"]);
    let owners = items(&a, &["--filter-only-euser", "--filter-any-user"]);
    let subject = if !pids.is_empty() {
        processes(&pids)
    } else if !owners.is_empty() {
        format!("the processes of {}", users(&owners))
    } else {
        "the processes".to_string()
    };
    let mut phrase = format!("show {subject} and the system load");
    match a.value(&["--iterations"]).map(|w| w.text.as_str()) {
        Some("1") => phrase.push_str(" once"),
        Some(n) => phrase.push_str(&format!(" {n} times")),
        None => {}
    }
    if let Some(field) = a.value(&["--sort-override"]) {
        phrase.push_str(&format!(", sorted by {}", q(&field.text)));
    }
    Some(shown(Category::Read, phrase, "top"))
}

// ------------------------------------------------------------------ the machine

const UPTIME_TABLE: &str = "-h|--help -V|--version -p|--pretty -s|--since -c|--container -r|--raw";

fn uptime(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, UPTIME_TABLE, GNU, &["--help"], &["--version"]);
    if !a.operands.is_empty() {
        return None;
    }
    if a.has(&["--since"]) {
        return Some(printed("print when the system was started", "uptime"));
    }
    let phrase = if a.has(&["--pretty"]) {
        "show how long the system has been up"
    } else {
        "show how long the system has been up and its load"
    };
    Some(shown(Category::Read, phrase.into(), "uptime"))
}

const FREE_TABLE: &str = "\
    --help -V|--version -b|--bytes --kilo --mega --giga --tera --peta \
    -k|--kibi -m|--mebi -g|--gibi --tebi --pebi -h|--human --si -l|--lohi \
    -L|--line -t|--total -v|--committed -s|--seconds= -c|--count= -w|--wide";

fn free(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, FREE_TABLE, GNU, &["--help"], &["--version"]);
    if !a.operands.is_empty() {
        return None;
    }
    let mut phrase = "show the memory usage".to_string();
    if let Some(s) = a.value(&["--seconds"]) {
        phrase.push_str(&format!(" every {} seconds", s.text));
    }
    if let Some(c) = a.value(&["--count"]) {
        phrase.push_str(&format!(" ({} times)", c.text));
    }
    Some(shown(Category::Read, phrase, "free"))
}

const NPROC_TABLE: &str = "-h|--help -V|--version --all --ignore=";

fn nproc(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, NPROC_TABLE, GNU, &["--help"], &["--version"]);
    if !a.operands.is_empty() {
        return None;
    }
    Some(printed("print the number of CPUs", "nproc"))
}

const UNAME_TABLE: &str = "\
    -h|--help -V|--version -a|--all -s|--kernel-name -n|--nodename \
    -r|--kernel-release -v|--kernel-version -m|--machine -p|--processor \
    -i|--hardware-platform -o|--operating-system";

fn uname(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, UNAME_TABLE, GNU, &["--help"], &["--version"]);
    if !a.operands.is_empty() {
        return None;
    }
    if a.has(&["--all"]) {
        return Some(printed("print the system information", "uname"));
    }
    let fields: &[(&str, &str)] = &[
        ("--kernel-name", "the kernel name"),
        ("--nodename", "the host name"),
        ("--kernel-release", "the kernel release"),
        ("--kernel-version", "the kernel version"),
        ("--machine", "the machine hardware name"),
        ("--processor", "the processor type"),
        ("--hardware-platform", "the hardware platform"),
        ("--operating-system", "the operating system"),
    ];
    let mut names: Vec<String> = fields
        .iter()
        .filter(|(n, _)| a.has(&[*n]))
        .map(|(_, label)| (*label).to_string())
        .collect();
    if names.is_empty() {
        names.push("the kernel name".into());
    }
    Some(printed(&format!("print {}", list(names)), "uname"))
}

const LSCPU_TABLE: &str = "\
    -h|--help -V|--version -a|--all -b|--online -B|--bytes -C|--caches=? \
    -c|--offline -J|--json -e|--extended=? -p|--parse=? -r|--raw -s|--sysroot= \
    -x|--hex --annotate=? -y|--physical --hierarchic=? --output-all \
    --arm-id=? --arm-model= -H|--list-columns";

fn lscpu(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, LSCPU_TABLE, GNU, &["--help"], &["--version"]);
    if !a.operands.is_empty() {
        return None;
    }
    Some(shown(
        Category::Read,
        "show the CPU details".into(),
        "lscpu",
    ))
}

const LSBLK_TABLE: &str = "\
    -h|--help -V|--version -A|--noempty -D|--discard -E|--dedup= -I|--include= \
    -J|--json -M|--merge -O|--output-all -P|--pairs -Q|--filter= --highlight= \
    --ct-filter= --ct= -S|--scsi -N|--nvme -v|--virtio -T|--tree=? -a|--all \
    -b|--bytes -d|--nodeps -e|--exclude= -f|--fs --hyperlink=? -i|--ascii \
    -l|--list -m|--perms -n|--noheadings -o|--output= -p|--paths -r|--raw \
    -s|--inverse -t|--topology -w|--width= -x|--sort= -y|--shell -z|--zoned \
    --sysroot= --properties-by= -H|--list-columns";

fn lsblk(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, LSBLK_TABLE, GNU, &["--help"], &["--version"]);
    let phrase = match a.operands.as_slice() {
        [] => "list the block devices".to_string(),
        [one] => format!("list the block device {}", one.text),
        many => format!(
            "list the block devices {}",
            list(many.iter().map(|w| w.text.clone()).collect())
        ),
    };
    Some(shown(Category::Find, phrase, "lsblk"))
}

const DF_TABLE: &str = "\
    --help --version -a|--all -B|--block-size= -h|--human-readable -H|--si \
    -i|--inodes -k -m -l|--local --no-sync --output=? -P|--portability --sync \
    --total -t|--type= -T|--print-type -x|--exclude-type= -v";

fn df(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, DF_TABLE, GNU, &["--help"], &["--version"]);
    let what = if a.has(&["--inodes"]) {
        "the free inodes"
    } else {
        "the free disk space"
    };
    let place = cx
        .files_phrase(&a.operands)
        .unwrap_or_else(|| "all file systems".into());
    Some(shown(
        Category::Read,
        format!("show {what} of {place}"),
        "df",
    ))
}

// ------------------------------------------------------------------ network

/// The object of an `ip` command, as `ip` resolves an abbreviation (the first name in
/// its table that the word starts).
fn ip_object(word: &str) -> Option<&'static str> {
    const OBJECTS: &[&str] = &[
        "address",
        "addrlabel",
        "maddress",
        "route",
        "rule",
        "neighbor",
        "neighbour",
        "ntable",
        "ntbl",
        "link",
        "l2tp",
        "fou",
        "ila",
        "macsec",
        "tunnel",
        "tunl",
        "tuntap",
        "tap",
        "token",
        "tcpmetrics",
        "tcp_metrics",
        "monitor",
        "xfrm",
        "mroute",
        "mrule",
        "netns",
        "netconf",
        "vrf",
        "sr",
        "nexthop",
        "mptcp",
        "ioam",
        "stats",
    ];
    OBJECTS.iter().copied().find(|o| o.starts_with(word))
}

fn ip(cx: &Cx) -> Option<Operation> {
    let mut words = cx.args;
    let mut family = None;
    while let Some(w) = words.first().filter(|w| w.text.starts_with('-')) {
        let opt = w.text.trim_start_matches('-');
        words = &words[1..];
        let is = |name: &str, min: usize| opt.len() >= min && name.starts_with(opt);
        if opt.is_empty() || is("batch", 1) || is("force", 3) {
            return None;
        } else if is("netns", 1) || is("family", 1) || is("loops", 1) || is("rcvbuf", 2) {
            words = words.get(1..)?;
        } else if opt == "4" || opt == "6" {
            family = Some(if opt == "4" { "IPv4" } else { "IPv6" });
        }
    }
    // `ip help`, `ip address help`: help only as the object or its command.
    if words.first().is_some_and(|w| w.text == "help")
        || words.get(1).is_some_and(|w| w.text == "help")
    {
        return Some(help_op("ip"));
    }
    let object = ip_object(&words.first()?.text)?;
    let rest: Vec<&Word> = words[1..].iter().collect();
    let action = rest.first().map(|w| w.text.as_str());
    const CHANGES: &[&str] = &[
        "add", "del", "delete", "change", "chg", "replace", "set", "flush", "append", "prepend",
        "restore", "save", "exec",
    ];
    if action.is_some_and(|a| CHANGES.contains(&a)) {
        if action == Some("exec") || action == Some("save") {
            return None;
        }
        let all: Vec<&Word> = words.iter().collect();
        return Some(op(
            Category::Other,
            &format!("change the network configuration: {}", q(&joined(&all))),
            "ip",
        ));
    }
    let shows = matches!(action, None | Some("show" | "list" | "lst" | "sh" | "ls"));
    let args: &[&Word] = if action.is_some() && shows {
        &rest[1..]
    } else {
        &rest
    };
    let device = || -> Option<String> {
        match args {
            [] => None,
            [one] if one.text != "dev" => Some(one.text.clone()),
            _ => args
                .iter()
                .position(|w| w.text == "dev")
                .and_then(|i| args.get(i + 1))
                .map(|w| w.text.clone()),
        }
    };
    let of = |noun: &str| -> String {
        let mut p = format!("show {noun}");
        if let Some(d) = device() {
            p.push_str(&format!(" of {}", q(&d)));
        }
        if let Some(f) = family {
            p.push_str(&format!(" ({f})"));
        }
        p
    };
    let phrase = match (object, action) {
        ("route", Some("get")) => {
            let to = rest
                .get(1)
                .filter(|w| w.text != "to")
                .or_else(|| rest.get(2))?;
            format!("show the route to {}", to.text)
        }
        ("route", _) if shows => "show the routing table".to_string(),
        ("rule", _) if shows => "show the routing rules".to_string(),
        ("address", _) if shows => of("the network addresses"),
        ("link", _) if shows => of("the network interfaces"),
        ("neighbor" | "neighbour", _) if shows => "show the neighbour table".to_string(),
        ("netns", _) if shows => "list the network namespaces".to_string(),
        _ => return None,
    };
    Some(shown(Category::Read, phrase, "ip"))
}

/// The DNS record types dig and host know by name.
fn record_type(t: &str) -> Option<String> {
    const TYPES: &[&str] = &[
        "A", "AAAA", "ANY", "AXFR", "CAA", "CNAME", "DNSKEY", "DS", "HINFO", "HTTPS", "IXFR", "MX",
        "NAPTR", "NS", "NSEC", "PTR", "RRSIG", "SOA", "SPF", "SRV", "SSHFP", "SVCB", "TLSA", "TXT",
    ];
    let upper = t.to_ascii_uppercase();
    TYPES.contains(&upper.as_str()).then_some(upper)
}

fn is_ip_address(t: &str) -> bool {
    let v4 = t.split('.').count() == 4 && t.split('.').all(|p| p.parse::<u8>().is_ok());
    let v6 = t.contains(':')
        && t.chars()
            .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.');
    v4 || v6
}

/// "look up the MX records of example.com at 192.0.2.53".
fn lookup(types: &[String], names: &[String], server: Option<&str>, default: &str) -> String {
    let what = if types.is_empty() {
        default.to_string()
    } else {
        format!("the {} records", list(types.to_vec()))
    };
    let mut phrase = format!("look up {what} of {}", list(names.to_vec()));
    if let Some(s) = server {
        phrase.push_str(&format!(" at {s}"));
    }
    phrase
}

fn dig(cx: &Cx) -> Option<Operation> {
    let mut server = None;
    let mut types = Vec::new();
    let mut names = Vec::new();
    let mut reverse = None;
    let mut batch = None;
    let words = cx.args;
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        i += 1;
        if t.starts_with('+') {
            continue;
        }
        if let Some(s) = t.strip_prefix('@') {
            server = Some(s.to_string());
            continue;
        }
        if let Some(opt) = t.strip_prefix('-') {
            let mut chars = opt.chars();
            let c = chars.next()?;
            if "bcfkpqtxy".contains(c) {
                let attached = chars.as_str();
                let value = if attached.is_empty() {
                    i += 1;
                    words.get(i - 1)?
                } else {
                    &Word {
                        text: attached.to_string(),
                        ..w.clone()
                    }
                };
                match c {
                    't' => types.push(record_type(&value.text).unwrap_or(value.text.clone())),
                    'q' => names.push(value.text.clone()),
                    'x' => reverse = Some(value.text.clone()),
                    'f' => batch = Some(value.clone()),
                    _ => {}
                }
            } else if c == 'h' {
                return Some(help_op("dig"));
            } else if !"46mru".contains(c) {
                return None;
            }
            continue;
        }
        if let Some(rt) = record_type(t) {
            types.push(rt);
        } else if !matches!(t.to_ascii_uppercase().as_str(), "IN" | "CH" | "HS") {
            names.push(t.to_string());
        }
    }
    let phrase = if let Some(f) = &batch {
        return Some(
            shown(
                Category::Fetch,
                format!("look up the DNS names listed in {}", cx.show(f)),
                "dig",
            )
            .inputs(vec![cx.target(f)]),
        );
    } else if let Some(r) = reverse {
        format!("look up the name of {r}")
    } else if names.is_empty() {
        "look up the root name servers".to_string()
    } else {
        lookup(&types, &names, server.as_deref(), "the A records")
    };
    let phrase = match (&server, phrase.starts_with("look up the name")) {
        (Some(s), true) => format!("{phrase} at {s}"),
        _ => phrase,
    };
    Some(shown(Category::Fetch, phrase, "dig"))
}

const HOST_TABLE: &str = "\
    -a -A -c= -C -d -i -l -m= -N= -p= -r -R= -s -t= -T -U -v -V -w -W= -4 -6";

fn host(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, HOST_TABLE, STOP_OPT, &[], &["-V"]);
    if a.operands.len() > 2 {
        return None;
    }
    let name = a.operands.first()?;
    let server = a.operands.get(1).map(|w| w.text.as_str());
    let mut types: Vec<String> = a
        .values(&["-t"])
        .iter()
        .map(|w| record_type(&w.text).unwrap_or(w.text.clone()))
        .collect();
    if a.has(&["-a", "-A"]) {
        types = vec!["ANY".into()];
    }
    let mut phrase = if a.has(&["-l"]) {
        format!("list the hosts of {}", name.text)
    } else if is_ip_address(&name.text) && types.is_empty() {
        format!("look up the name of {}", name.text)
    } else {
        return Some(shown(
            Category::Fetch,
            lookup(
                &types,
                std::slice::from_ref(&name.text),
                server,
                "the addresses",
            ),
            "host",
        ));
    };
    if let Some(s) = server {
        phrase.push_str(&format!(" at {s}"));
    }
    Some(shown(Category::Fetch, phrase, "host"))
}

fn nslookup(cx: &Cx) -> Option<Operation> {
    let mut types = Vec::new();
    let mut operands = Vec::new();
    for w in cx.args {
        let t = w.text.as_str();
        if let Some(opt) = t.strip_prefix('-').filter(|o| !o.is_empty()) {
            if let Some((k, v)) = opt.split_once('=')
                && matches!(k, "type" | "query" | "querytype" | "q" | "t" | "ty")
            {
                types.push(record_type(v).unwrap_or(v.to_string()));
            }
            continue;
        }
        operands.push(t);
    }
    let name = *operands.first().filter(|n| **n != "-")?;
    let server = operands.get(1).copied();
    let mut phrase = if is_ip_address(name) && types.is_empty() {
        format!("look up the name of {name}")
    } else {
        return Some(shown(
            Category::Fetch,
            lookup(&types, &[name.to_string()], server, "the addresses"),
            "nslookup",
        ));
    };
    if let Some(s) = server {
        phrase.push_str(&format!(" at {s}"));
    }
    Some(shown(Category::Fetch, phrase, "nslookup"))
}

const PING_TABLE: &str = "\
    -3 -a -A -B -c= -C -D -d -e= -f -h -H -I= -i= -L -l= -m= -M= -n -O -p= -q \
    -Q= -s= -S= -t= -U -v -V -w= -W= -4 -b -R -T= -6 -F= -N=";

fn ping(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(cx, cx.args, PING_TABLE, EXACT, &["-h"], &["-V"]);
    let target = a.operands.last()?;
    let mut phrase = format!("ping {}", target.text);
    match a.value(&["-c"]).map(|w| w.text.as_str()) {
        Some("1") => phrase.push_str(" once"),
        Some(n) => phrase.push_str(&format!(" {n} times")),
        None => {}
    }
    Some(shown(Category::Fetch, phrase, "ping"))
}

// ------------------------------------------------------------------ services and logs

const JOURNAL_TABLE: &str = "\
    -h|--help --version --system --user -M|--machine= -m|--merge -D|--directory= \
    -i|--file= --root= --image= --image-policy= --namespace= -S|--since= \
    -U|--until= -c|--cursor= --after-cursor= --cursor-file= -b|--boot=? \
    -u|--unit= --user-unit= --invocation= -I -t|--identifier= \
    -T|--exclude-identifier= -p|--priority= --facility= -g|--grep= \
    --case-sensitive=? -k|--dmesg -o|--output= --output-fields= -n|--lines=? \
    -r|--reverse --show-cursor --utc -x|--catalog -W|--no-hostname --no-full \
    -l|--full -a|--all -f|--follow --no-tail --truncate-newline -q|--quiet \
    --synchronize-on-exit= --no-pager -e|--pager-end --interval= --verify-key= \
    --force -N|--fields -F|--field= --list-boots --list-invocations \
    --list-namespaces --disk-usage --vacuum-size= --vacuum-files= --vacuum-time= \
    --verify --sync --relinquish-var --smart-relinquish-var --flush --rotate \
    --header --list-catalog --dump-catalog --update-catalog --setup-keys \
    --new-id128";

fn units_phrase(kind: &str, units: &[String]) -> String {
    let noun = if units.len() == 1 {
        kind.to_string()
    } else {
        format!("{kind}s")
    };
    format!("the {noun} {}", list(units.iter().map(|u| q(u)).collect()))
}

/// Whether `s` is a valid separate argument to `journalctl -n` / `--lines`: `all` or `[+]N`.
fn looks_like_lines(s: &str) -> bool {
    let digits = s.strip_prefix('+').unwrap_or(s);
    s == "all" || (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
}

/// Whether `s` is a valid separate argument to `journalctl -b` / `--boot`: `all`, an
/// offset (`0`, `-1`, `+2`), or a 32-hex-char boot ID (with optional `[+-]offset`).
fn looks_like_boot(s: &str) -> bool {
    if s == "all" {
        return true;
    }
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let id = s.split(['+', '-']).next().unwrap_or(s);
    id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit())
}

fn journalctl(cx: &Cx) -> Option<Operation> {
    let a = strict_optional_next(cx.args, JOURNAL_TABLE, |opt, next| match opt {
        "--lines" => looks_like_lines(&next.text),
        "--boot" => looks_like_boot(&next.text),
        _ => false,
    })?;
    let a = match check_special(cx.name, a, &["--help"], &["--version"])? {
        Ok(a) => a,
        Err(op) => return Some(op),
    };
    if let Some(t) = a.value(&["--vacuum-time"]) {
        return Some(op(
            Category::Delete,
            &format!("delete journal files older than {}", q(&t.text)),
            "journalctl",
        ));
    }
    if let Some(s) = a.value(&["--vacuum-size"]) {
        return Some(op(
            Category::Delete,
            &format!(
                "delete old journal files until they take at most {}",
                q(&s.text)
            ),
            "journalctl",
        ));
    }
    if let Some(n) = a.value(&["--vacuum-files"]) {
        return Some(op(
            Category::Delete,
            &format!("delete all but the newest {} journal files", q(&n.text)),
            "journalctl",
        ));
    }
    if a.has(&["--disk-usage"]) {
        return Some(shown(
            Category::Read,
            "show the disk usage of the journal".into(),
            "journalctl",
        ));
    }
    if a.has(&["--list-boots"]) {
        return Some(shown(
            Category::Find,
            "list the recorded boots".into(),
            "journalctl",
        ));
    }
    const OTHER_MODES: &[&str] = &[
        "--rotate",
        "--flush",
        "--sync",
        "--relinquish-var",
        "--smart-relinquish-var",
        "--setup-keys",
        "--update-catalog",
        "--list-catalog",
        "--dump-catalog",
        "--verify",
        "--header",
        "--fields",
        "--field",
        "--list-invocations",
        "--list-namespaces",
        "--cursor-file",
        "--new-id128",
    ];
    if a.has(OTHER_MODES) {
        return None;
    }
    let kernel = a.has(&["--dmesg"]);
    let noun = if kernel {
        "kernel messages"
    } else {
        "log entries"
    };
    let mut phrase = match a.value(&["--lines"]) {
        Some(n) => format!("the last {} {noun}", n.text.trim_start_matches('+')),
        None if a.has(&["--lines"]) => format!("the latest {noun}"),
        None => format!("the {noun}"),
    };
    let user_units = items(&a, &["--user-unit"]);
    let units = items(&a, &["--unit"]);
    if !user_units.is_empty() || (!units.is_empty() && a.has(&["--user"])) {
        let all: Vec<String> = user_units.into_iter().chain(units).collect();
        phrase.push_str(&format!(" of {}", units_phrase("user unit", &all)));
    } else if !units.is_empty() {
        phrase.push_str(&format!(" of {}", units_phrase("unit", &units)));
    } else if a.has(&["--user"]) {
        phrase.push_str(" of the user journal");
    }
    if a.has(&["--boot"]) && !kernel {
        match a.value(&["--boot"]) {
            Some(b) => phrase.push_str(&format!(" of the boot {}", q(&b.text))),
            None => phrase.push_str(" of the current boot"),
        }
    }
    for (name, prep) in [
        ("--identifier", "from"),
        ("--since", "since"),
        ("--until", "until"),
        ("--grep", "matching"),
        ("--priority", "with priority"),
    ] {
        if let Some(v) = a.value(&[name]) {
            phrase.push_str(&format!(" {prep} {}", q(&v.text)));
        }
    }
    if !a.operands.is_empty() {
        phrase.push_str(&format!(" for {}", q(&joined(&a.operands))));
    }
    let verb = if a.has(&["--follow"]) {
        "follow"
    } else {
        "show"
    };
    let inputs = a
        .values(&["--file", "--directory"])
        .into_iter()
        .map(|w| cx.target(w))
        .collect();
    Some(shown(Category::Read, format!("{verb} {phrase}"), "journalctl").inputs(inputs))
}

const SYSTEMCTL_TABLE: &str = "\
    -h|--help --version --system --user -C|--capsule= -H|--host= -M|--machine= \
    -t|--type= --state= --failed -p|--property= -P= -a|--all -l|--full \
    -r|--recursive --reverse --before --after --with-dependencies --job-mode= \
    -T|--show-transaction --show-types --value --check-inhibitors= -i \
    -s|--signal= --kill-whom= --kill-value= --kill-subgroup= --what= --now \
    --dry-run -q|--quiet -v|--verbose --no-warn --wait --no-block --no-wall \
    --message= --no-reload --legend= --no-legend --no-pager --no-ask-password \
    --global --runtime -f|--force --preset-mode= --root= --image= \
    --image-policy= -n|--lines= -o|--output= --firmware-setup \
    --boot-loader-menu= --boot-loader-entry= --reboot-argument= --plain \
    --timestamp= --read-only --mkdir --marked --drop-in= --when= --stdin";

fn systemctl(cx: &Cx) -> Option<Operation> {
    let a = sys_args!(
        cx,
        cx.args,
        SYSTEMCTL_TABLE,
        GNU,
        &["--help"],
        &["--version"]
    );
    let user = a.has(&["--user"]);
    let verb = a.operands.first().map(|w| w.text.as_str());
    let units: Vec<String> = a.operands.iter().skip(1).map(|w| w.text.clone()).collect();
    // "the service `app`", "the units `a.timer` and `b`".
    let named = || -> String {
        let services = units
            .iter()
            .all(|u| !u.contains('.') || u.ends_with(".service"));
        let kind = match (user, services) {
            (true, true) => "user service",
            (true, false) => "user unit",
            (false, true) => "service",
            (false, false) => "unit",
        };
        units_phrase(kind, &units)
    };
    let mut place = String::new();
    if let Some(h) = a.value(&["--host"]) {
        place.push_str(&format!(" on {}", h.text));
    }
    if let Some(m) = a.value(&["--machine"]) {
        place.push_str(&format!(" in the container {}", q(&m.text)));
    }
    if let Some(r) = a.value(&["--root"]) {
        place.push_str(&format!(" in {}", cx.show(r)));
    }
    let short = match verb {
        Some(v) => format!("systemctl {v}"),
        None => "systemctl".into(),
    };
    let read = |category: Category, phrase: String| {
        Some(shown(category, format!("{phrase}{place}"), &short))
    };
    let Some(verb) = verb else {
        return read(Category::Find, "list the units".into());
    };
    match verb {
        "list-units" => return read(Category::Find, "list the units".into()),
        "list-unit-files" => return read(Category::Find, "list the unit files".into()),
        "list-timers" => return read(Category::Find, "list the timers".into()),
        "list-sockets" => return read(Category::Find, "list the socket units".into()),
        "list-jobs" => return read(Category::Find, "list the queued jobs".into()),
        "list-dependencies" if units.is_empty() => {
            return read(
                Category::Find,
                "list the dependencies of the default target".into(),
            );
        }
        "list-dependencies" => {
            return read(
                Category::Find,
                format!("list the dependencies of {}", named()),
            );
        }
        "status" if units.is_empty() => {
            return read(Category::Read, "show the system status".into());
        }
        "status" => return read(Category::Read, format!("show the status of {}", named())),
        "show" => {
            let what = match a.values(&["--property", "-P"]).as_slice() {
                [] => "the properties".to_string(),
                props => list(props.iter().map(|w| q(&w.text)).collect()),
            };
            let of = if units.is_empty() {
                "the service manager".to_string()
            } else {
                named()
            };
            return read(Category::Read, format!("show {what} of {of}"));
        }
        "cat" if !units.is_empty() => {
            let noun = if units.len() == 1 {
                "the unit file"
            } else {
                "the unit files"
            };
            return read(Category::Read, format!("show {noun} of {}", named()));
        }
        "is-active" | "is-enabled" | "is-failed" if !units.is_empty() => {
            let state = verb.trim_start_matches("is-");
            let be = if units.len() == 1 { "is" } else { "are" };
            return read(
                Category::Read,
                format!("show whether {} {be} {state}", named()),
            );
        }
        "is-system-running" => {
            return read(Category::Read, "show whether the system is running".into());
        }
        "get-default" => return read(Category::Print, "print the default target".into()),
        "show-environment" => {
            return read(
                Category::Print,
                "print the environment of the service manager".into(),
            );
        }
        _ => {}
    }
    let now = a.has(&["--now"]);
    let manager = if user { " (user)" } else { "" };
    let phrase = match verb {
        "start"
        | "stop"
        | "restart"
        | "reload"
        | "mask"
        | "unmask"
        | "enable"
        | "disable"
        | "reenable"
        | "try-restart"
        | "reload-or-restart"
        | "try-reload-or-restart"
        | "kill"
        | "reset-failed" => {
            if units.is_empty() {
                if verb == "reset-failed" {
                    format!("reset the failed state of all units{manager}")
                } else {
                    return None;
                }
            } else if verb == "start"
                && a.value(&["--job-mode"])
                    .is_some_and(|m| m.text == "isolate")
            {
                if units.len() == 1 {
                    format!("switch to the target {}", q(&units[0]))
                } else {
                    format!("switch to {} (stopping other units)", named())
                }
            } else {
                let action = match (verb, now) {
                    ("enable", true) => "enable and start",
                    ("disable", true) => "disable and stop",
                    ("mask", true) => "mask and stop",
                    ("reenable", _) => "re-enable",
                    ("try-restart", _) => "restart if running",
                    ("reload-or-restart", _) => "reload or restart",
                    ("try-reload-or-restart", _) => "reload or restart if running",
                    ("kill", _) => "send a signal to",
                    ("reset-failed", _) => "reset the failed state of",
                    (v, _) => v,
                };
                match action.strip_suffix(" if running") {
                    Some(base) => format!("{base} {} if running", named()),
                    None => format!("{action} {}", named()),
                }
            }
        }
        "daemon-reload" => format!("reload the systemd configuration{manager}"),
        "daemon-reexec" => format!("restart the service manager{manager}"),
        "set-default" => format!("set the default target to {}", q(units.first()?)),
        "isolate" => format!("switch to the target {}", q(units.first()?)),
        "reboot" => "reboot the machine".into(),
        "poweroff" => "power off the machine".into(),
        "halt" => "halt the machine".into(),
        "suspend" => "suspend the machine".into(),
        "hibernate" => "hibernate the machine".into(),
        _ => return None,
    };
    // Only these verbs honour --dry-run (`man systemctl`); the others run for real.
    if a.has(&["--dry-run"])
        && matches!(
            verb,
            "halt"
                | "poweroff"
                | "reboot"
                | "kexec"
                | "soft-reboot"
                | "suspend"
                | "hibernate"
                | "hybrid-sleep"
                | "suspend-then-hibernate"
                | "default"
                | "rescue"
                | "emergency"
                | "exit"
        )
    {
        let words: Vec<&Word> = a.operands.clone();
        return Some(op(
            Category::Other,
            &format!(
                "show what {} would do{place}",
                q(&format!("systemctl {}", joined(&words)))
            ),
            &short,
        ));
    }
    Some(op(Category::Other, &format!("{phrase}{place}"), &short))
}

// ------------------------------------------------------------------ tmux

/// A key name tmux knows (`Enter`, `C-c`, `F5`), not text to type.
fn is_key(k: &str) -> bool {
    const KEYS: &[&str] = &[
        "Enter", "Escape", "Tab", "BTab", "BSpace", "Space", "Up", "Down", "Left", "Right", "Home",
        "End", "PageUp", "PgUp", "PPage", "PageDown", "PgDn", "NPage", "IC", "Insert", "DC",
        "Delete",
    ];
    KEYS.contains(&k)
        || (k.len() > 2 && ["C-", "M-", "S-"].iter().any(|p| k.starts_with(p)))
        || (k.len() > 1 && k.starts_with('^'))
        || k.strip_prefix('F')
            .is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)))
}

/// Whether a tmux format holds a command: `#(cmd)`, but not `##(…)` (`##` is a `#`).
fn tmux_runs(format: &str) -> bool {
    format.match_indices("#(").any(|(i, _)| {
        let before = format[..i].bytes().rev().take_while(|b| *b == b'#').count();
        before % 2 == 0
    })
}

const TMUX_GLOBAL: &str = "-2 -C -D -h -l -N -u -V -v -c= -f= -L= -S= -T=";

fn tmux(cx: &Cx) -> Option<Operation> {
    let mut o = tmux_command(cx)?;
    // `-f FILE`: the commands in it run when this starts the server.
    let config = cx
        .strict_words(cx.args, TMUX_GLOBAL, STOP_OPT)
        .and_then(|a| a.value(&["-f"]).cloned())
        .filter(|f| f.text != "/dev/null" && !f.text.is_empty());
    if let Some(f) = config
        && (o.short == "tmux" || o.short == "tmux new-session")
        && o.category != Category::Print
    {
        o.phrase
            .push_str(&format!(", with the configuration {}", cx.show(&f)));
        o.category = Category::RunCode;
    }
    Some(o)
}

fn tmux_command(cx: &Cx) -> Option<Operation> {
    if cx
        .args
        .iter()
        .any(|w| w.text == ";" || w.text.ends_with("\\;"))
    {
        return None;
    }
    let globals = cx.strict_words(cx.args, TMUX_GLOBAL, STOP_OPT)?;
    if globals.has(&["-V"]) && globals.operands.is_empty() {
        return Some(version_op("tmux"));
    }
    if globals.has(&["-c"]) {
        return None;
    }
    let mut inputs = Vec::new();
    for f in globals.values(&["-f"]) {
        inputs.push(cx.target(f));
    }
    let Some(first) = globals.operands.first().copied() else {
        return Some(op(Category::Other, "start a tmux session", "tmux").inputs(inputs));
    };
    let rest_offset = cx.args.len() - (globals.operands.len() - 1);
    let sub_args = &cx.args[rest_offset..];
    let command = match first.text.as_str() {
        "new-session" | "new" => "new-session",
        "new-window" | "neww" => "new-window",
        "send-keys" | "send" => "send-keys",
        "capture-pane" | "capturep" => "capture-pane",
        "kill-session" => "kill-session",
        "kill-server" => "kill-server",
        "kill-window" | "killw" => "kill-window",
        "kill-pane" | "killp" => "kill-pane",
        "list-sessions" | "ls" => "list-sessions",
        "list-windows" | "lsw" => "list-windows",
        "list-panes" | "lsp" => "list-panes",
        "has-session" | "has" => "has-session",
        "attach-session" | "attach" => "attach-session",
        "display-message" | "display" => "display-message",
        _ => return None,
    };
    // From `tmux list-commands`: exact short options, stopping at the first operand.
    let table: &'static str = match command {
        "new-session" => "-A -d -D -E -P -X -c= -e= -F= -f= -n= -s= -t= -x= -y=",
        "new-window" => "-a -b -d -k -P -S -c= -e= -F= -n= -t=",
        "send-keys" => "-F -H -K -l -M -R -X -c= -N= -t=",
        "capture-pane" => "-a -C -e -J -M -N -p -P -q -T -b= -E= -S= -t=",
        "list-sessions" => "-F= -f=",
        "list-windows" => "-a -F= -f= -t=",
        "list-panes" => "-a -s -F= -f= -t=",
        "attach-session" => "-d -E -r -x -c= -f= -t=",
        "display-message" => "-a -C -I -l -N -p -v -c= -d= -F= -t=",
        "kill-session" => "-a -C -t=",
        "kill-window" | "kill-pane" => "-a -t=",
        "has-session" => "-t=",
        _ => "",
    };
    let a = cx.strict_words(sub_args, table, STOP_OPT)?;
    let operands = &a.operands;
    // Formats: tmux runs the command in `#(…)`.
    let mut formats = a.values(&["-F", "-f", "-c", "-n", "-s"]);
    if command == "display-message" {
        formats.extend(operands);
        // One only known at runtime may have some.
        if formats.iter().any(|w| w.dynamic) {
            return None;
        }
    }
    if formats.iter().any(|w| tmux_runs(&w.text)) {
        return None;
    }
    let target = a.value(&["-t"]).map(|w| q(&w.text));
    let short = format!("tmux {command}");
    let other = |phrase: String| Some(op(Category::Other, &phrase, &short).inputs(inputs.clone()));
    let joined_words = || {
        operands
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    match command {
        "new-session" | "new-window" => {
            let (noun, name_flag) = if command == "new-session" {
                ("session", "-s")
            } else {
                ("window", "-n")
            };
            let mut phrase = match a.value(&[name_flag]) {
                Some(n) => format!("start the tmux {noun} {}", q(&n.text)),
                None => format!("start a tmux {noun}"),
            };
            if command == "new-window" {
                phrase = phrase.replacen("start", "open", 1);
            }
            if let Some(dir) = a.value(&["-c"]) {
                phrase.push_str(&format!(" in {}", cx.show(dir)));
            }
            let runs = !operands.is_empty();
            if runs {
                phrase.push_str(&format!(" running {}", q(&joined_words())));
            }
            if a.has(&["-d"]) {
                phrase.push_str(" (detached)");
            }
            let category = if runs {
                Category::RunCode
            } else {
                Category::Other
            };
            Some(op(category, &phrase, &short).inputs(inputs))
        }
        "send-keys" => {
            if a.has(&["-X", "-M", "-K"]) || operands.is_empty() {
                return None;
            }
            let literal = a.has(&["-l"]);
            let keys: Vec<String> = operands
                .iter()
                .map(|w| {
                    if !literal && is_key(&w.text) {
                        w.text.clone()
                    } else {
                        q(&w.text)
                    }
                })
                .collect();
            let pane = target
                .map(|t| format!("the tmux pane {t}"))
                .unwrap_or_else(|| "the current tmux pane".into());
            Some(
                op(
                    Category::RunCode,
                    &format!("send {} to {pane}", list(keys)),
                    &short,
                )
                .inputs(inputs),
            )
        }
        "capture-pane" => {
            let pane = target
                .map(|t| format!("the tmux pane {t}"))
                .unwrap_or_else(|| "the current tmux pane".into());
            let mut phrase = format!("the contents of {pane}");
            match a.value(&["-S"]).map(|w| w.text.as_str()) {
                Some("-") => phrase.push_str(" with its whole history"),
                Some(s) if s.starts_with('-') && s[1..].parse::<u64>().is_ok() => {
                    phrase.push_str(&format!(" with {} lines of history", &s[1..]));
                }
                _ => {}
            }
            if a.has(&["-p"]) {
                Some(shown(Category::Read, format!("show {phrase}"), &short).inputs(inputs))
            } else {
                other(format!("copy {phrase} into a tmux buffer"))
            }
        }
        "kill-session" => match (target, a.has(&["-a"])) {
            (Some(t), true) => other(format!("stop all tmux sessions except {t}")),
            (Some(t), false) => other(format!("stop the tmux session {t}")),
            (None, true) => other("stop all other tmux sessions".into()),
            (None, false) => other("stop the current tmux session".into()),
        },
        "kill-server" => other("stop the tmux server and all its sessions".into()),
        "kill-window" | "kill-pane" => {
            let noun = command.trim_start_matches("kill-");
            match (target, a.has(&["-a"])) {
                (Some(t), true) => other(format!("close all tmux {noun}s except {t}")),
                (Some(t), false) => other(format!("close the tmux {noun} {t}")),
                (None, true) => other(format!("close all other tmux {noun}s")),
                (None, false) => other(format!("close the current tmux {noun}")),
            }
        }
        "list-sessions" => {
            Some(shown(Category::Find, "list the tmux sessions".into(), &short).inputs(inputs))
        }
        "list-windows" | "list-panes" => {
            let noun = command.trim_start_matches("list-");
            let mut phrase = format!("list the tmux {noun}");
            if a.has(&["-a"]) {
                phrase.push_str(" of all sessions");
            } else if let Some(t) = target {
                phrase.push_str(&format!(" of {t}"));
            }
            Some(shown(Category::Find, phrase, &short).inputs(inputs))
        }
        "has-session" => {
            let session = target
                .map(|t| format!("the tmux session {t}"))
                .unwrap_or_else(|| "a tmux session".into());
            other(format!("check whether {session} exists"))
        }
        "attach-session" => match target {
            Some(t) => other(format!("attach to the tmux session {t}")),
            None => other("attach to a tmux session".into()),
        },
        "display-message" if a.has(&["-p"]) && !operands.is_empty() => Some(
            shown(
                Category::Print,
                format!("print {}", q(&joined_words())),
                &short,
            )
            .inputs(inputs),
        ),
        _ => None,
    }
}
