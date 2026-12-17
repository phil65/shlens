//! `ssh` and `scp`: commands that run or copy on another machine.
//!
//! `ssh host CMD…` joins its command words with blanks and the shell on the host parses
//! the result again: [`crate::parse`] lowers that text as an inner flow, and every command
//! in it carries an `ssh` wrapper (its args: ssh's options and the destination; its note:
//! "on `host`"). Paths there are not files of this machine: the files view leaves them
//! out. The option tables follow `man ssh` and `man scp` (OpenSSH 10.2); an option not in
//! them, or one that runs a command of its own (`-o ProxyCommand=…`), leaves the command
//! unknown.

use super::{Cx, OpExt, Stdin, list, op, q, trunc};
use crate::ir::{Category, Details, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "ssh" => ssh(cx),
        "scp" => scp(cx),
        _ => None,
    }
}

/// The options of `ssh` that take a value, and those that don't (`man ssh`). `-O`, `-W`,
/// `-w` (control commands, stdio and tunnel forwarding), `-s` (a subsystem instead of
/// a command) and `-I` (loads a PKCS#11 library here) are left out: not described.
const SSH_VALUE: &str = "BbcDEeFiJLlmopPQRS";
const SSH_SWITCHES: &str = "46AaCfGgKkMNnqTtVvXxYy";

/// `-o` keywords (`man ssh`) that change nothing about what runs where. Not in it: the
/// ones that run a program or load a library here, or run a command there
/// (`ProxyCommand`, `LocalCommand` and `PermitLocalCommand`, `KnownHostsCommand`,
/// `XAuthLocation`, `PKCS11Provider`, `SecurityKeyProvider`, `RemoteCommand`), `Include`
/// (a file of further options), `Tunnel`, and those read by [`SshArgs::config`].
const SSH_CONFIG: &[&str] = &[
    "addkeystoagent",
    "addressfamily",
    "batchmode",
    "bindaddress",
    "bindinterface",
    "casignaturealgorithms",
    "canonicaldomains",
    "canonicalizefallbacklocal",
    "canonicalizehostname",
    "canonicalizemaxdots",
    "canonicalizepermittedcnames",
    "certificatefile",
    "channeltimeout",
    "checkhostip",
    "ciphers",
    "clearallforwardings",
    "compression",
    "connecttimeout",
    "connectionattempts",
    "controlmaster",
    "controlpath",
    "controlpersist",
    "enableescapecommandline",
    "enablesshkeysign",
    "escapechar",
    "exitonforwardfailure",
    "fingerprinthash",
    "forwardagent",
    "forwardx11",
    "forwardx11timeout",
    "forwardx11trusted",
    "gssapiauthentication",
    "gssapikeyexchange",
    "gssapiclientidentity",
    "gssapidelegatecredentials",
    "gssapikexalgorithms",
    "gssapirenewalforcesrekey",
    "gssapiserveridentity",
    "gssapitrustdns",
    "gatewayports",
    "globalknownhostsfile",
    "hashknownhosts",
    "hostkeyalgorithms",
    "hostkeyalias",
    "hostbasedacceptedalgorithms",
    "hostbasedauthentication",
    "hostname",
    "ipqos",
    "identitiesonly",
    "identityagent",
    "ignoreunknown",
    "kbdinteractiveauthentication",
    "kbdinteractivedevices",
    "kexalgorithms",
    "loglevel",
    "logverbose",
    "macs",
    "nohostauthenticationforlocalhost",
    "numberofpasswordprompts",
    "obscurekeystroketiming",
    "passwordauthentication",
    "permitremoteopen",
    "port",
    "preferredauthentications",
    "proxyjump",
    "proxyusefdpass",
    "pubkeyacceptedalgorithms",
    "pubkeyauthentication",
    "rekeylimit",
    "requesttty",
    "requiredrsasize",
    "revokedhostkeys",
    "sendenv",
    "serveralivecountmax",
    "serveraliveinterval",
    "setenv",
    "streamlocalbindmask",
    "streamlocalbindunlink",
    "stricthostkeychecking",
    "syslogfacility",
    "tcpkeepalive",
    "tag",
    "tunneldevice",
    "updatehostkeys",
    "user",
    "userknownhostsfile",
    "verifyhostkeydns",
    "visualhostkey",
];

/// What ssh does besides connecting: print something and exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SshMode {
    Connect,
    /// `-G`: print the configuration for the destination.
    Config,
    /// `-V`
    Version,
    /// `-Q what`
    Query,
}

/// The arguments of `ssh`, read with its option table.
pub(crate) struct SshArgs<'a> {
    pub mode: SshMode,
    /// The words before the command: options and the destination (the wrapper's args).
    pub own: &'a [Word],
    pub destination: Option<&'a Word>,
    /// The words ssh joins into the command it runs there.
    pub command: &'a [Word],
    /// `-n`, `-f`, `StdinNull`: the command there doesn't get this command's stdin.
    pub no_stdin: bool,
    /// `-f`, `ForkAfterAuthentication`: ssh goes to the background.
    pub background: bool,
    /// `-N`, `SessionType=none`: no command, forwarding only.
    pub no_command: bool,
    /// The first value of `-o StdinNull`, `-o ForkAfterAuthentication` and
    /// `-o SessionType` (ssh keeps the first value of a keyword; `-n`, `-f` and `-N` set
    /// theirs whatever came before: `ssh -G` shows it).
    stdin_null: Option<bool>,
    fork: Option<bool>,
    session: Option<&'static str>,
    /// Keys read here: `-i`, `-o IdentityFile`.
    pub keys: Vec<Word>,
    /// `-F`: the configuration file read here.
    pub config_file: Option<Word>,
    /// `-E`: the log file written here.
    pub log: Option<Word>,
    /// `-L`, `-R`, `-D` with their values.
    pub forwards: Vec<(char, String)>,
    /// Forwarding set up by `-o LocalForward=…` & co.
    pub other_forwards: bool,
    /// `-Q`: what to list.
    pub query: Option<String>,
}

impl SshArgs<'_> {
    fn new() -> Self {
        SshArgs {
            mode: SshMode::Connect,
            own: &[],
            destination: None,
            command: &[],
            no_stdin: false,
            background: false,
            no_command: false,
            stdin_null: None,
            fork: None,
            session: None,
            keys: Vec::new(),
            config_file: None,
            log: None,
            forwards: Vec::new(),
            other_forwards: false,
            query: None,
        }
    }

    /// Reads an `-o` value (`word`: where it is written); `false` when it is not one
    /// shlens can describe.
    fn config(&mut self, value: &str, word: &Word) -> bool {
        let value = value.trim();
        let (key, rest) = value
            .split_once(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or((value, ""));
        let key = key.to_ascii_lowercase();
        let rest = rest.trim_start_matches(|c: char| c == '=' || c.is_whitespace());
        let yes = || match rest.to_ascii_lowercase().as_str() {
            "yes" | "true" => Some(true),
            "no" | "false" => Some(false),
            _ => None,
        };
        match key.as_str() {
            "stdinnull" => match yes() {
                Some(v) => {
                    self.stdin_null.get_or_insert(v);
                }
                None => return false,
            },
            "forkafterauthentication" => match yes() {
                Some(v) => {
                    self.fork.get_or_insert(v);
                }
                None => return false,
            },
            "sessiontype" => match rest.to_ascii_lowercase().as_str() {
                "none" => {
                    self.session.get_or_insert("none");
                }
                "default" => {
                    self.session.get_or_insert("default");
                }
                _ => return false,
            },
            "identityfile" if !rest.is_empty() => self.keys.push(Word {
                text: rest.to_string(),
                ..word.clone()
            }),
            "localforward" | "remoteforward" | "dynamicforward" => self.other_forwards = true,
            k => return SSH_CONFIG.contains(&k),
        }
        true
    }

    /// What the options amount to, once all are read.
    fn settle(&mut self) {
        // `ForkAfterAuthentication` implies `StdinNull` (`man ssh_config`).
        self.background |= self.fork == Some(true);
        self.no_stdin |= self.background || self.stdin_null == Some(true);
        self.no_command |= self.session == Some("none");
    }

    /// Whether ssh runs a command there (an empty command string is a login shell).
    pub(crate) fn has_command(&self) -> bool {
        self.command.iter().any(|w| !w.text.is_empty()) || self.command.len() > 1
    }

    /// The destination as shown: "`web1`".
    pub(crate) fn host(&self) -> String {
        q(self.destination.map_or("", |d| d.text.as_str()))
    }
}

/// Reads `ssh [options] destination [options] [command [argument …]]`; `None` for an
/// option shlens doesn't know, a missing value, a word before the command that is only
/// known at runtime (it may be several words, or an option), or no destination.
pub(crate) fn ssh_args(args: &[Word]) -> Option<SshArgs<'_>> {
    let mut out = SshArgs::new();
    let mut i = 0;
    let mut terminated = false;
    loop {
        // Options; after the destination ssh reads options again, up to the first word
        // that is none (or `--`).
        while let Some(w) = args.get(i) {
            let t = w.text.as_str();
            // A word only known at runtime may be an option, or several words; it is the
            // command when it starts with something written out that is none. So is a
            // glob, a brace list, or `$'…'` (whose escapes shlens doesn't decode: `\x2d`
            // is a dash).
            if out.destination.is_none() || (!terminated && t.starts_with('-')) {
                if !plain(w) {
                    return None;
                }
            } else if (w.dynamic && t.starts_with(['$', '`', '-', '<']))
                || (w.glob && t.starts_with(['*', '?', '[']))
                || t.starts_with(['\\', '{'])
            {
                return None;
            }
            if terminated || t == "-" || !t.starts_with('-') {
                break;
            }
            i += 1;
            if t == "--" {
                terminated = true;
                break;
            }
            let cluster = &t[1..];
            for (pos, c) in cluster.char_indices() {
                if SSH_SWITCHES.contains(c) {
                    match c {
                        'n' => out.no_stdin = true,
                        'f' => {
                            out.background = true;
                            out.no_stdin = true;
                        }
                        // After another session type, `-N` is an error.
                        'N' if out.session.is_some_and(|s| s != "none") => return None,
                        'N' => out.session = Some("none"),
                        'G' if out.mode == SshMode::Connect => out.mode = SshMode::Config,
                        'V' => out.mode = SshMode::Version,
                        _ => {}
                    }
                    continue;
                }
                if !SSH_VALUE.contains(c) {
                    return None;
                }
                let rest = &cluster[pos + c.len_utf8()..];
                let value = if rest.is_empty() {
                    i += 1;
                    let v = args.get(i - 1)?;
                    if !plain(v) {
                        return None;
                    }
                    v.clone()
                } else {
                    Word {
                        text: rest.to_string(),
                        ..w.clone()
                    }
                };
                match c {
                    'o' if !out.config(&value.text, &value) => return None,
                    'L' | 'R' | 'D' => out.forwards.push((c, value.text)),
                    'Q' => {
                        out.mode = SshMode::Query;
                        out.query = Some(value.text);
                    }
                    'i' => out.keys.push(value),
                    'F' => out.config_file = Some(value),
                    'E' => out.log = Some(value),
                    _ => {}
                }
                break;
            }
        }
        if out.destination.is_some() || matches!(out.mode, SshMode::Version | SshMode::Query) {
            break;
        }
        let d = args.get(i)?;
        if !plain(d) || d.text.is_empty() {
            return None;
        }
        out.destination = Some(d);
        i += 1;
        if terminated {
            break;
        }
    }
    out.own = &args[..i.min(args.len())];
    out.command = args.get(i..).unwrap_or(&[]);
    out.settle();
    // `-N` opens no session: a command given with it doesn't run. `-f` without a
    // command (or `-N`) is an error.
    if out.no_command && out.has_command()
        || out.background && !out.no_command && !out.has_command()
    {
        return None;
    }
    Some(out)
}

/// A word that is one word with this text when the local shell expands it: not only
/// known at runtime, no glob or brace list, no `$'…'` escapes (text with a backslash).
pub(super) fn plain(w: &Word) -> bool {
    !w.dynamic && !w.may_split() && !w.text.contains(['\\', '{'])
}

/// Words a runner adds at runtime: `xargs` appends its input, `find -exec` and
/// `xargs -I` put it in place of their placeholder.
pub(super) fn runtime_words(cx: &Cx) -> bool {
    cx.io.args_from_stdin
        || cx
            .io
            .placeholder
            .as_ref()
            .is_some_and(|(token, _)| cx.args.iter().any(|w| w.text.contains(token.as_str())))
}

/// The command text ssh sends: its command words joined with blanks.
pub(crate) fn joined(words: &[Word]) -> String {
    words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The note of a command that runs on the destination: "on `web1`".
pub(crate) fn note(s: &SshArgs) -> String {
    format!("on {}", s.host())
}

fn ssh(cx: &Cx) -> Option<Operation> {
    if runtime_words(cx) {
        return None;
    }
    let s = ssh_args(cx.args)?;
    let host = s.host();
    let config: Vec<Target> = s.config_file.iter().map(|w| cx.target(w)).collect();
    let log: Vec<Target> = s.log.iter().map(|w| cx.target(w)).collect();
    match s.mode {
        SshMode::Version => {
            return Some(
                op(Category::Print, "print the ssh version", "ssh version")
                    .outputs(vec![Target::Stdout]),
            );
        }
        SshMode::Query => {
            let what = s.query.as_deref().map_or(String::new(), q);
            return Some(
                op(
                    Category::Print,
                    &format!("list the {what} values ssh supports"),
                    "ssh query",
                )
                .outputs(vec![Target::Stdout]),
            );
        }
        SshMode::Config => {
            return Some(
                op(
                    Category::Print,
                    &format!("print the ssh configuration for {host}"),
                    "ssh config",
                )
                .inputs(config)
                .outputs([vec![Target::Stdout], log].concat()),
            );
        }
        SshMode::Connect => {}
    }
    let forwards = list(
        s.forwards
            .iter()
            .map(|(k, t)| forward(*k, t, &host, true))
            .collect(),
    );
    let stdin = !s.no_stdin;
    let mut inputs: Vec<Target> = s.keys.iter().map(|w| cx.target(w)).collect();
    inputs.extend(config);
    let command = joined(s.command);
    let short = format!("ssh {host}");
    let mut phrase = if s.has_command() {
        // The command string, parsed as an inner flow when its text is known.
        let mut p = match cx.cmd.inner {
            Some(_) => format!("run on {host}"),
            None => format!("run {} on {host}", q(&command)),
        };
        if !forwards.is_empty() {
            p.push_str(&format!(", {forwards}"));
        }
        if stdin && let Stdin::File(f) = &cx.io.stdin {
            p.push_str(&format!(", input from {}", super::file_name(f)));
            inputs.push(cx.redirect_target(f));
        }
        p
    } else if s.no_command {
        if forwards.is_empty() {
            format!("connect to {host} without running a command")
        } else {
            forwards_alone(&s, &host)
        }
    } else {
        // No command: the login shell there reads its commands from stdin.
        let mut p = match &cx.io.stdin {
            _ if !stdin => format!("open a shell on {host}"),
            Stdin::Text(_) if cx.cmd.inner.is_some() => format!("run on {host}"),
            Stdin::Text(_) => format!("run shell code from the given text on {host}"),
            Stdin::Pipe => format!("run shell code from the input on {host}"),
            Stdin::File(f) => {
                inputs.push(cx.redirect_target(f));
                format!("run the commands in {} on {host}", super::file_name(f))
            }
            Stdin::Terminal => format!("open a shell on {host}"),
        };
        if !forwards.is_empty() {
            p.push_str(&format!(", {forwards}"));
        }
        p
    };
    if s.background {
        phrase.push_str(", in the background");
    }
    // Followed by the steps that run there.
    if cx.cmd.inner.is_some() {
        phrase.push(':');
    }
    let source = match &cx.io.stdin {
        _ if s.has_command() => Some(command),
        Stdin::Text(t) if stdin => Some(t.text.clone()),
        _ => None,
    };
    let mut o = op(Category::Send, &phrase, &trunc(&short, 60))
        .inputs(inputs)
        .outputs(log);
    if source.is_some() {
        o = o.details(Details::Code {
            language: "bash".into(),
            source,
        });
    }
    Some(o)
}

/// `-N` with forwards: the forwards are what it does.
fn forwards_alone(s: &SshArgs, host: &str) -> String {
    let parts: Vec<String> = s
        .forwards
        .iter()
        .map(|(k, t)| forward(*k, t, host, false))
        .collect();
    // "forward local port 8080 to `x:80` via `web1`": the host is named once, at the end
    // of the local forwards (a remote forward names it itself).
    list(
        parts
            .into_iter()
            .zip(&s.forwards)
            .map(|(p, (k, _))| match k {
                'R' => p,
                _ => format!("{p} via {host}"),
            })
            .collect(),
    )
}

/// One forward as a phrase (without "via host" for `-L` / `-D`): "forward local port
/// 8080 to `localhost:80`", "forward port 9000 of `web1` to `localhost:3000`"; `along`:
/// as it reads after what ssh does besides ("forwarding …", "with a SOCKS proxy …").
fn forward(kind: char, text: &str, host: &str, along: bool) -> String {
    let verb = if along { "forwarding" } else { "forward" };
    let parts: Vec<&str> = text.split(':').collect();
    // `[bind:]port:host:hostport`; a port is digits.
    let port_at = |i: usize| {
        parts
            .get(i)
            .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    };
    let (port, target) = match parts.len() {
        3 if port_at(0) => (parts[0], format!("{}:{}", parts[1], parts[2])),
        4 if port_at(1) => (parts[1], format!("{}:{}", parts[2], parts[3])),
        1 if port_at(0) => (parts[0], String::new()),
        2 if port_at(1) => (parts[1], String::new()),
        _ => ("", String::new()),
    };
    match kind {
        'D' if !port.is_empty() && target.is_empty() => {
            let open = if along { "with" } else { "open" };
            format!("{open} a SOCKS proxy on local port {port}")
        }
        'L' if !port.is_empty() && !target.is_empty() => {
            format!("{verb} local port {port} to {}", q(&target))
        }
        'R' if !port.is_empty() && !target.is_empty() => {
            format!("{verb} port {port} of {host} to {}", q(&target))
        }
        'R' => format!("{verb} {} from {host}", q(text)),
        _ => format!("{verb} {}", q(text)),
    }
}

/// Options of `scp` with a value and without (`man scp`); `-S` and `-D` (another program
/// instead of ssh or the sftp server) are left out.
const SCP_VALUE: &str = "cFiJloPX";
const SCP_SWITCHES: &str = "346ABCOpqRrsTv";

/// A remote operand of scp: `[user@]host:[path]` or `scp://…`. As scp reads it: a colon
/// before any slash (not the first character; `[…]` around an IPv6 address).
pub(crate) fn scp_remote(text: &str) -> bool {
    if text.starts_with("scp://") {
        return true;
    }
    if text.starts_with(':') {
        return false;
    }
    let mut bracket = text.starts_with('[');
    let b = text.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'@' && b.get(i + 1) == Some(&b'[') {
            bracket = true;
        }
        if c == b']' && b.get(i + 1) == Some(&b':') && bracket {
            return true;
        }
        if c == b':' && !bracket {
            return true;
        }
        if c == b'/' {
            return false;
        }
    }
    false
}

/// The host of a remote operand: "`web1`" for `deploy@web1:/x`, the URI's host for
/// `scp://`.
fn scp_host(text: &str) -> String {
    let uri = text.starts_with("scp://");
    let rest = text.strip_prefix("scp://").unwrap_or(text);
    // An IPv6 address is in brackets: `[::1]:/x`, `user@[2001:db8::1]:/x`.
    let from = match rest.find('[') {
        Some(b) if b == 0 || rest[..b].ends_with('@') => rest[b..].find(']').map_or(b, |e| b + e),
        _ => 0,
    };
    let stops: &[char] = if uri { &['/', ':'] } else { &[':'] };
    let end = rest[from..].find(stops).map_or(rest.len(), |e| from + e);
    q(&rest[..end])
}

fn scp(cx: &Cx) -> Option<Operation> {
    // `xargs scp …` appends operands: the target is not known.
    if cx.io.args_from_stdin {
        return None;
    }
    let mut i = 0;
    let mut recursive = false;
    let mut reads = Vec::new();
    while let Some(w) = cx.args.get(i) {
        let t = w.text.as_str();
        if t.starts_with('-') && !plain(w) {
            return None;
        }
        if t == "-" || !t.starts_with('-') {
            break;
        }
        i += 1;
        if t == "--" {
            break;
        }
        for (pos, c) in t[1..].char_indices() {
            if SCP_SWITCHES.contains(c) {
                recursive |= c == 'r';
                continue;
            }
            if !SCP_VALUE.contains(c) {
                return None;
            }
            let rest = &t[1 + pos + c.len_utf8()..];
            let value = if rest.is_empty() {
                i += 1;
                let v = cx.args.get(i - 1)?;
                if !plain(v) {
                    return None;
                }
                v.clone()
            } else {
                Word {
                    text: rest.to_string(),
                    ..w.clone()
                }
            };
            match c {
                'o' => {
                    let mut s = SshArgs::new();
                    if !s.config(&value.text, &value) {
                        return None;
                    }
                    s.settle();
                    if s.no_command {
                        return None;
                    }
                    reads.extend(s.keys);
                }
                'i' | 'F' => reads.push(value),
                _ => {}
            }
            break;
        }
    }
    let operands = cx.args.get(i..)?;
    let (target, sources) = operands.split_last()?;
    // A word only known at runtime may name either side; `$'…'` escapes and a brace
    // list are not read; a glob as the target may be several words.
    if sources.is_empty()
        || target.glob
        || operands
            .iter()
            .any(|w| w.dynamic || w.text.contains(['\\', '{']))
    {
        return None;
    }
    let remote = |w: &Word| scp_remote(&w.text);
    let show = |w: &Word| {
        if remote(w) { q(&w.text) } else { cx.show(w) }
    };
    let rec = if recursive {
        " (with everything inside)"
    } else {
        ""
    };
    let src = list(sources.iter().map(show).collect());
    let dst = show(target);
    let local: Vec<&Word> = sources.iter().filter(|w| !remote(w)).collect();
    let mut inputs: Vec<Target> = reads.iter().map(|w| cx.target(w)).collect();
    inputs.extend(cx.targets(&local));
    let (category, phrase, short) = match (remote(target), sources.iter().any(remote)) {
        (true, false) => (
            Category::Send,
            format!("upload {src} to {dst}{rec}"),
            format!("upload to {}", scp_host(&target.text)),
        ),
        (true, true) => (
            Category::Send,
            format!("copy {src} to {dst}{rec}"),
            format!("copy to {}", scp_host(&target.text)),
        ),
        (false, true) => {
            let from = sources
                .iter()
                .find(|w| remote(w))
                .map_or(String::new(), |w| scp_host(&w.text));
            (
                Category::Fetch,
                format!("download {src} to {dst}{rec}"),
                format!("download from {from}"),
            )
        }
        (false, false) => (
            Category::Write,
            format!("copy {src} to {dst}{rec}"),
            format!("copy {src}"),
        ),
    };
    let outputs = if remote(target) {
        Vec::new()
    } else {
        vec![cx.target(target)]
    };
    Some(
        op(category, &phrase, &short)
            .inputs(inputs)
            .outputs(outputs),
    )
}
