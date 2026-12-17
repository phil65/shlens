//! Wrappers: commands that run another command (`sudo`, `env`, `timeout`, `xargs`, …).
//! A wrapper is taken off the front of the command and recorded in `Command.wrappers`;
//! the command behind it is described as usual.
//!
//! Every wrapper's options are read the way the tool reads them, from tables checked
//! against the tools: GNU coreutils 9.7 (`env`, `timeout`, `nice`, `nohup`, `stdbuf`),
//! GNU time 1.9, GNU findutils 4.10 (`xargs`), util-linux 2.42 (`setsid`, `flock`,
//! `ionice`, `taskset`, `chrt`, `su`, `runuser`, `script`), sudo 1.9.17 and sudo-rs 0.2.13,
//! systemd 259 (`systemd-run`), polkit 127 (`pkexec`), bash 5.3 (`exec`, `command`,
//! `builtin`, the `time` keyword), and the sources of OpenDoas and sshpass 1.10 (not
//! installed here). The getopt tools read clusters (`-fp`), attached values (`-k5`,
//! `--signal=KILL`), long options abbreviated to an unambiguous prefix, `--`, and stop at
//! the first word that is no option (`su`, `runuser` and `script` read options anywhere).
//! An option not in a table, a missing value, an option word only known at runtime or a
//! value the shell may split into several words leave the whole command unknown: the
//! wrapper stays and nothing behind it is described. So do the forms that don't run the
//! command here: `sudo -l` / `-v` / `-K` / `-h HOST` / `-R DIR`, `chroot`, `ionice -p`,
//! `taskset -p`, a `systemd-run` service (only `--scope` runs the command in place).
//!
//! What a wrapper changes about its command: the directory (`env -C`, `sudo -D`, `pkexec`
//! without `--keep-cwd` runs in the home folder), the environment (`env A=1`, `sudo A=1`),
//! files it opens itself (`time -o`, `xargs -a`, `flock FILE`, `sshpass -f`), and the
//! notes ("as root", "for at most 30 seconds"). Wrappers that run shell code (`sudo -s`,
//! `sudo -i`, `su -c`, `runuser -c`, `flock FILE -c`, `script -c`) stay in `argv`: their
//! code is parsed as a nested flow ([`shell_code`]).

use crate::ir::{Assignment, Span, Word};

// ------------------------------------------------------------------ option tables

/// The options of a tool: each word names one option, its names joined with `|` (the
/// first long name is the one the code uses); `=` after it: it takes a value, `=?`: a
/// value only when attached (`-hX`, `--eof=X`); `!` at the end: a known option that
/// leaves the command unknown (it doesn't run the command here, or runs it elsewhere).
const SUDO: &str = "-A|--askpass -a|--auth-type=! -B|--bell -b|--background -C|--close-from= \
    -c|--login-class=! -D|--chdir= -E --preserve-env=? -e|--edit -g|--group= -H|--set-home \
    -h=?! --help! --host=! -i|--login -K|--remove-timestamp! -k|--reset-timestamp -l|--list! \
    -N|--no-update -n|--non-interactive -P|--preserve-groups -p|--prompt= -R|--chroot=! \
    -r|--role= -S|--stdin -s|--shell -T|--command-timeout= -t|--type= -U|--other-user=! \
    -u|--user= -V|--version! -v|--validate!";

/// `sudoedit` (sudo's `edit_short_opts` and the long options from `askpass` on).
const SUDOEDIT: &str = "-A|--askpass -a|--auth-type=! -B|--bell -C|--close-from= \
    -c|--login-class=! -D|--chdir=! -g|--group= -h=?! --help! --host=! -k|--reset-timestamp \
    -K! -N|--no-update -n|--non-interactive -p|--prompt= -R|--chroot=! -r|--role= -S|--stdin \
    -T|--command-timeout= -t|--type= -u|--user= -V|--version!";

/// OpenDoas (`getopt(argc, argv, "+C:Lnsu:")`): `-C` checks a config, `-L` clears the
/// persisted login, `-s` runs a shell.
const DOAS: &str = "-C=! -L! -n -s! -u=";

/// GNU env (`+a:C:iS:u:v0`); uutils adds `-f FILE`, which GNU rejects.
const ENV: &str = "-a|--argv0= -C|--chdir= -i|--ignore-environment -S|--split-string= \
    -u|--unset= -v|--debug -0|--null --block-signal=? --default-signal=? --ignore-signal=? \
    --list-signal-handling --help! --version!";

/// GNU timeout (`+fk:ps:v`).
const TIMEOUT: &str = "-f|--foreground -k|--kill-after= -p|--preserve-status -s|--signal= \
    -v|--verbose --help! --version!";

/// GNU time (`+af:o:pqvV`), the program (not the bash keyword).
const TIME: &str = "-a|--append -f|--format= -o|--output= -p|--portability -q|--quiet \
    -v|--verbose -V|--version! --help!";

/// GNU nice (`+n:`; `-NUM` is read before getopt sees the word).
const NICE: &str = "-n|--adjustment= --help! --version!";

const NOHUP: &str = "--help! --version!";

/// GNU xargs (`+0a:E:e::i::I:l::L:n:oprs:txP:d:`; `--max-lines` is `-l`, its value optional).
const XARGS: &str = "-0|--null -a|--arg-file= -d|--delimiter= -E= -e|--eof=? -I= \
    -i|--replace=? -L= -l|--max-lines=? -n|--max-args= -o|--open-tty -P|--max-procs= \
    -p|--interactive --process-slot-var= -r|--no-run-if-empty -s|--max-chars= --show-limits \
    -t|--verbose -x|--exit --help! --version!";

/// sshpass 1.10 (`+f:d:p:P:he::Vv`).
const SSHPASS: &str = "-f= -d= -p= -P= -h! -e=? -V! -v";

/// bash's `exec [-cl] [-a name]`, `command [-pVv]`, `builtin` (no options).
const EXEC: &str = "-c -l -a=";
const COMMAND: &str = "-p -v -V";
const BUILTIN: &str = "";

/// GNU stdbuf (`+i:o:e:`).
const STDBUF: &str = "-i|--input= -o|--output= -e|--error= --help! --version!";

/// util-linux setsid (`+Vhcfw`).
const SETSID: &str = "-c|--ctty -f|--fork -w|--wait -h|--help! -V|--version!";

/// util-linux flock (`+sexnoFuw:E:hV?`); `-c CODE` after the file is read by [`shell_code`].
const FLOCK: &str = "-s|--shared -x|-e|--exclusive -u|--unlock -n|--nb|--nonblocking \
    -w|--timeout|--wait= -E|--conflict-exit-code= -o|--close -F|--no-fork --fcntl --start= \
    --length= --verbose -h|--help! -V|--version!";

/// util-linux ionice (`+n:c:p:P:u:tVh`): `-p`, `-P`, `-u` change running processes.
const IONICE: &str = "-c|--class= -n|--classdata= -p|--pid=! -P|--pgid=! -t|--ignore \
    -u|--uid=! -h|--help! -V|--version!";

/// util-linux taskset (`+apchV`): `-p` changes a running process.
const TASKSET: &str = "-a|--all-tasks -p|--pid! -c|--cpu-list -h|--help! -V|--version!";

/// util-linux chrt (`+abdD:efiphmoP:T:rRvV`): `-p` changes a running process, `-m` only
/// shows the priority ranges.
const CHRT: &str = "-a|--all-tasks -b|--batch -d|--deadline -D|--sched-deadline= -e|--ext \
    -f|--fifo -i|--idle -p|--pid! -h|--help! -m|--max! -o|--other -P|--sched-period= \
    -T|--sched-runtime= -r|--rr -R|--reset-on-fork -v|--verbose -V|--version!";

/// systemd-run 259: every option (for abbreviations), those other than the plain
/// `--scope` forms refused (a service runs elsewhere, in a clean environment).
const SYSTEMD_RUN: &str = "-h|--help! --version! --no-ask-password --user --system \
    -C|--capsule=! -H|--host=! -M|--machine=! --scope -u|--unit= -p|--property= \
    --description= --slice= --slice-inherit --expand-environment=! --no-block! \
    -r|--remain-after-exit! --wait! --send-sighup! --service-type=! --uid=! --gid=! --nice=! \
    --working-directory=! -d|--same-dir! --root-directory=! -R|--same-root-dir! -E|--setenv=! \
    -t|--pty! -T|--pty-late! -P|--pipe! -q|--quiet -v|--verbose --json=! -G|--collect \
    -S|--shell! --job-mode=! --ignore-failure! --background=! --no-pager --path-property=! \
    --socket-property=! --on-active=! --on-boot=! --on-startup=! --on-unit-active=! \
    --on-unit-inactive=! --on-calendar=! --on-timezone-change! --on-clock-change! \
    --timer-property=!";

/// util-linux su (options anywhere, `c:fg:G:lmpPTs:hVw:`): a command only through `-c`.
const SU: &str = "-c|--command= --session-command= -f|--fast -g|--group= -G|--supp-group= \
    -l|--login -m|-p|--preserve-environment -P|--pty -T|--no-pty -s|--shell= \
    -w|--whitelist-environment= -h|--help! -V|--version!";

/// util-linux runuser: su's options and `-u USER` (a command without a shell).
const RUNUSER: &str = "-c|--command= --session-command= -f|--fast -g|--group= \
    -G|--supp-group= -l|--login -m|-p|--preserve-environment -P|--pty -T|--no-pty \
    -s|--shell= -u|--user= -w|--whitelist-environment= -h|--help! -V|--version!";

/// util-linux script (options anywhere, `aB:c:eE:fI:O:o:qm:T:t::Vh`).
const SCRIPT: &str = "-a|--append -B|--log-io= -c|--command= -e|--return -E|--echo= \
    -f|--flush --force -I|--log-in= -O|--log-out= -o|--output-limit= -q|--quiet \
    -m|--logging-format= -T|--log-timing= -t|--timing=? -V|--version! -h|--help!";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    Nothing,
    Value,
    /// Only when attached (`-hX`, `--eof=X`).
    Optional,
}

/// One option of a table.
#[derive(Clone, Copy)]
struct Entry {
    canonical: &'static str,
    names: &'static str,
    takes: Takes,
    refused: bool,
}

fn entries(table: &'static str) -> impl Iterator<Item = Entry> {
    table.split_ascii_whitespace().map(|word| {
        let (word, refused) = match word.strip_suffix('!') {
            Some(w) => (w, true),
            None => (word, false),
        };
        let (names, takes) = if let Some(n) = word.strip_suffix("=?") {
            (n, Takes::Optional)
        } else if let Some(n) = word.strip_suffix('=') {
            (n, Takes::Value)
        } else {
            (word, Takes::Nothing)
        };
        let canonical = names
            .split('|')
            .find(|n| n.starts_with("--"))
            .unwrap_or_else(|| names.split('|').next().unwrap_or(names));
        Entry {
            canonical,
            names,
            takes,
            refused,
        }
    })
}

/// The option of `table` named exactly `name`.
fn lookup(table: &'static str, name: &str) -> Option<Entry> {
    entries(table).find(|e| e.names.split('|').any(|n| n == name))
}

/// A long option as glibc's getopt_long finds it: its exact name, else the one option
/// whose long names `name` starts (several names of one option count once).
fn lookup_long(table: &'static str, name: &str) -> Option<Entry> {
    if let Some(e) = lookup(table, name) {
        return Some(e);
    }
    let mut found = entries(table).filter(|e| {
        e.names
            .split('|')
            .any(|n| n.starts_with("--") && n.starts_with(name))
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// How a tool reads its options.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    /// glibc getopt_long with `+`: up to the first word that is no option.
    Getopt,
    /// glibc getopt_long without `+`: options anywhere before `--`.
    Permute,
    /// bash's builtins: short options only, clusters and attached values.
    Builtin,
}

/// One option read: the name the code uses, its value, and where the value stands (the
/// index of its word and where it starts in the word's text).
struct Flag {
    name: &'static str,
    value: Option<Word>,
    at: (usize, usize),
}

/// The options read, in order.
pub(crate) struct Opts {
    flags: Vec<Flag>,
    /// The index of the first word after the options (after `--`); with
    /// [`Style::Permute`] the number of words.
    end: usize,
    /// Whether `--` ended the options.
    dashdash: bool,
    /// With [`Style::Permute`]: the indices of the words that are no options.
    operands: Vec<usize>,
}

impl Opts {
    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f.name == name)
    }

    fn count(&self, name: &str) -> usize {
        self.flags.iter().filter(|f| f.name == name).count()
    }

    /// The last value given for `name`.
    fn value(&self, name: &str) -> Option<&Word> {
        self.flags
            .iter()
            .rev()
            .find(|f| f.name == name)
            .and_then(|f| f.value.as_ref())
    }
}

/// Whether the shell may make several words of `w` (an unquoted glob or brace list).
fn may_split(w: &Word) -> bool {
    w.may_split()
}

fn sub_word(w: &Word, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: w.dynamic,
        glob: w.glob,
        braces: w.braces,
        quoted: w.quoted,
        span: w.span,
    }
}

/// Reads the options of `words` from `start` as `style` does. `None` for an option not
/// in the table or refused, an ambiguous abbreviation, a value given to a switch, a
/// missing value, an option word only known at runtime, a value the shell may split.
fn read(table: &'static str, style: Style, words: &[Word], start: usize) -> Option<Opts> {
    let mut opts = Opts {
        flags: Vec::new(),
        end: start,
        dashdash: false,
        operands: Vec::new(),
    };
    let mut i = start;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            i += 1;
            opts.dashdash = true;
            if style == Style::Permute {
                opts.operands.extend(i..words.len());
                i = words.len();
            }
            break;
        }
        if t == "-" || !t.starts_with('-') {
            if style == Style::Permute {
                opts.operands.push(i);
                i += 1;
                continue;
            }
            break;
        }
        if w.dynamic || may_split(w) {
            return None;
        }
        i += 1;
        if let Some(long) = t.strip_prefix("--") {
            if style == Style::Builtin {
                return None;
            }
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            let e = lookup_long(table, &format!("--{name}"))?;
            if e.refused {
                return None;
            }
            let mut at = (i - 1, t.len() - attached.map_or(0, str::len));
            let v = match (e.takes, attached) {
                (Takes::Nothing, Some(_)) => return None,
                (Takes::Nothing, None) | (Takes::Optional, None) => None,
                (_, Some(v)) => Some(sub_word(w, v)),
                (Takes::Value, None) => {
                    let v = words.get(i).filter(|v| !may_split(v))?;
                    at = (i, 0);
                    i += 1;
                    Some(v.clone())
                }
            };
            opts.flags.push(Flag {
                name: e.canonical,
                value: v,
                at,
            });
            continue;
        }
        let cluster = &t[1..];
        for (pos, c) in cluster.char_indices() {
            let e = lookup(table, &format!("-{c}"))?;
            if e.refused {
                return None;
            }
            let offset = 1 + pos + c.len_utf8();
            let rest = &t[offset..];
            let mut flag = Flag {
                name: e.canonical,
                value: None,
                at: (i - 1, offset),
            };
            match e.takes {
                Takes::Nothing => opts.flags.push(flag),
                Takes::Optional => {
                    flag.value = (!rest.is_empty()).then(|| sub_word(w, rest));
                    opts.flags.push(flag);
                    break;
                }
                Takes::Value => {
                    flag.value = Some(if rest.is_empty() {
                        let v = words.get(i).filter(|v| !may_split(v))?;
                        flag.at = (i, 0);
                        i += 1;
                        v.clone()
                    } else {
                        sub_word(w, rest)
                    });
                    opts.flags.push(flag);
                    break;
                }
            }
        }
    }
    opts.end = i;
    Some(opts)
}

// ------------------------------------------------------------------ reading wrappers

/// What a wrapper's words are.
pub(crate) struct Parsed {
    opts: Opts,
    /// Where the command starts among the words.
    pub start: usize,
    /// The `VAR=value` words among the wrapper's own: the command's environment.
    pub env: Vec<usize>,
    /// Words that stand in front of the command (`env -S 'python3 -u'`).
    pub prefix: Vec<Word>,
    /// The wrapper's own operands (`timeout`'s duration, `flock`'s file, …).
    own: Vec<usize>,
}

impl Parsed {
    fn new(opts: Opts) -> Self {
        let start = opts.end;
        Parsed {
            opts,
            start,
            env: Vec::new(),
            prefix: Vec::new(),
            own: Vec::new(),
        }
    }
}

/// What the parser knows around a wrapper.
#[derive(Default)]
pub(crate) struct Context<'a> {
    /// Whether `time` is the bash keyword (written as `time` at the start of the
    /// command), `None` when that is not known.
    pub time_keyword: Option<bool>,
    /// The names the shell assigns for the command (`SUDO_ASKPASS=x sudo -A …`).
    pub assigned: &'a [&'a str],
}

/// Whether `name` is a wrapper this module reads.
pub(crate) fn is_wrapper(name: &str) -> bool {
    matches!(
        name,
        "sudo"
            | "doas"
            | "env"
            | "timeout"
            | "time"
            | "nice"
            | "nohup"
            | "xargs"
            | "sshpass"
            | "exec"
            | "command"
            | "builtin"
            | "stdbuf"
            | "setsid"
            | "flock"
            | "ionice"
            | "taskset"
            | "chrt"
            | "systemd-run"
            | "pkexec"
            | "runuser"
    )
}

/// The words of the wrapper `name` with the arguments `args` (the words after the name):
/// where the command starts, the environment among them. `None` when `name` is no
/// wrapper, its options can't be read, or the form runs no command here.
pub(crate) fn parse(name: &str, args: &[Word], cx: &Context) -> Option<Parsed> {
    let p = match name {
        "sudo" => sudo(args, cx)?,
        "doas" => Parsed::new(read(DOAS, Style::Getopt, args, 0)?),
        "env" => env(args)?,
        "timeout" => timeout(args)?,
        "time" => time(args, cx.time_keyword)?,
        "nice" => nice(args)?,
        "nohup" => Parsed::new(read(NOHUP, Style::Getopt, args, 0)?),
        "xargs" => Parsed::new(read(XARGS, Style::Getopt, args, 0)?),
        "sshpass" => Parsed::new(read(SSHPASS, Style::Getopt, args, 0)?),
        "exec" => Parsed::new(read(EXEC, Style::Builtin, args, 0)?),
        "command" => {
            let p = Parsed::new(read(COMMAND, Style::Builtin, args, 0)?);
            // `command -v` / `-V` only look the name up.
            if p.opts.has("-v") || p.opts.has("-V") {
                return None;
            }
            p
        }
        "builtin" => Parsed::new(read(BUILTIN, Style::Builtin, args, 0)?),
        "stdbuf" => {
            let p = Parsed::new(read(STDBUF, Style::Getopt, args, 0)?);
            // A mode is required.
            if p.opts.flags.is_empty() {
                return None;
            }
            p
        }
        "setsid" => Parsed::new(read(SETSID, Style::Getopt, args, 0)?),
        "flock" => flock(args)?,
        "ionice" => Parsed::new(read(IONICE, Style::Getopt, args, 0)?),
        "taskset" => {
            let mut p = Parsed::new(read(TASKSET, Style::Getopt, args, 0)?);
            // The mask (or CPU list) comes first.
            let mask = args.get(p.start)?;
            if mask.dynamic || may_split(mask) {
                return None;
            }
            p.own.push(p.start);
            p.start += 1;
            p
        }
        "chrt" => {
            let mut p = Parsed::new(read(CHRT, Style::Getopt, args, 0)?);
            // A number first is the priority (it may be left out for some policies).
            let first = args.get(p.start)?;
            if first.dynamic || may_split(first) {
                return None;
            }
            if !first.text.is_empty() && first.text.bytes().all(|b| b.is_ascii_digit()) {
                p.own.push(p.start);
                p.start += 1;
            }
            p
        }
        "systemd-run" => {
            let p = Parsed::new(read(SYSTEMD_RUN, Style::Getopt, args, 0)?);
            // Only a scope runs the command here (in this environment and directory); the
            // service manager expands `$` in the command of a service.
            if !p.opts.has("--scope")
                || args[p.start.min(args.len())..]
                    .iter()
                    .any(|w| w.text.contains('$'))
            {
                return None;
            }
            p
        }
        "pkexec" => pkexec(args)?,
        "runuser" => runuser(args)?,
        _ => return None,
    };
    // A command must follow (`xargs` alone runs `echo`).
    if p.start >= args.len() && p.prefix.is_empty() && name != "xargs" {
        return None;
    }
    Some(p)
}

/// sudo, read as both sudo 1.9 and sudo-rs read it where they agree: `VAR=value` words
/// between the options set the command's environment.
fn sudo(args: &[Word], cx: &Context) -> Option<Parsed> {
    let mut opts = read(SUDO, Style::Getopt, args, 0)?;
    let mut env = Vec::new();
    while !opts.dashdash
        && let Some(w) = args.get(opts.end)
        && sudo_assignment(w)?
    {
        env.push(opts.end);
        let more = read(SUDO, Style::Getopt, args, opts.end + 1)?;
        opts.flags.extend(more.flags);
        opts.end = more.end;
        opts.dashdash = more.dashdash;
    }
    // Modes that don't run the command (`-e` edits files: an operation of its own) and
    // a shell (`-s`, `-i`: [`shell_code`]).
    if ["--edit", "--shell", "--login"].iter().any(|f| opts.has(f)) {
        return None;
    }
    // sudo refuses an option given twice (sudo-rs takes the last).
    for f in [
        "--user",
        "--group",
        "--chdir",
        "--prompt",
        "--close-from",
        "--command-timeout",
        "--role",
        "--type",
    ] {
        if opts.count(f) > 1 {
            return None;
        }
    }
    if opts.value("--user").is_some_and(|u| u.text.is_empty())
        || opts.value("--chdir").is_some_and(|d| d.text.is_empty())
    {
        return None;
    }
    // `SUDO_ASKPASS=prog sudo -A …` runs `prog` too.
    if opts.has("--askpass") && cx.assigned.contains(&"SUDO_ASKPASS") {
        return None;
    }
    // `sudo - x`: sudo 1.9 runs `-`, sudo-rs skips it.
    if args.get(opts.end).is_some_and(|w| w.text == "-") {
        return None;
    }
    let mut p = Parsed::new(opts);
    p.env = env;
    Some(p)
}

/// Whether a word after sudo's options is a `VAR=value` (`false`: the command); `None`
/// where sudo 1.9 and sudo-rs read it differently (`=x`, `a-b=c`: one sets a variable,
/// the other runs a command of that name).
fn sudo_assignment(w: &Word) -> Option<bool> {
    let Some((name, _)) = w.text.split_once('=') else {
        return Some(false);
    };
    // `{A=1,rm}`: an assignment and a command.
    if may_split(w) {
        return None;
    }
    if !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Some(true);
    }
    w.text.starts_with('/').then_some(false)
}

/// GNU env: options, a `-`, `NAME=VALUE` words, the command. `-S STRING` is read when
/// it is plain words starting with the command (no quotes, escapes, `$`, `#`; no options
/// or assignments before the command).
fn env(args: &[Word]) -> Option<Parsed> {
    let opts = read(ENV, Style::Getopt, args, 0)?;
    let mut i = opts.end;
    let mut prefix = Vec::new();
    if let Some(s) = opts.value("--split-string") {
        // Only as the last option: its words come before the rest.
        let last = opts
            .flags
            .last()
            .is_some_and(|f| f.name == "--split-string");
        if !last || opts.count("--split-string") > 1 {
            return None;
        }
        if s.dynamic || may_split(s) || s.text.contains(['\'', '"', '\\', '$', '#']) {
            return None;
        }
        for part in s.text.split([' ', '\t', '\n', '\x0b', '\x0c', '\r']) {
            if part.is_empty() {
                continue;
            }
            // Options and assignments in the string come before the command.
            if prefix.is_empty() && (part.starts_with('-') || part.contains('=')) {
                return None;
            }
            prefix.push(Word {
                text: part.to_string(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: s.span,
            });
        }
    }
    let mut env = Vec::new();
    if let Some(split) = opts.flags.last().filter(|_| !prefix.is_empty()) {
        // env reads its options again from the split words: the first is the command, and
        // every word after the string is an argument (a `--` too).
        i = split.at.0 + 1;
    } else {
        // A mere `-` is `-i`.
        if !opts.dashdash && args.get(i).is_some_and(|w| w.text == "-") {
            i += 1;
        }
        while let Some(w) = args.get(i) {
            if !w.text.contains('=') {
                break;
            }
            // `{A=1,rm}` is two words: an assignment and the command.
            if may_split(w) {
                return None;
            }
            env.push(i);
            i += 1;
        }
    }
    // `-0` only prints the environment; `-C ''` fails.
    if opts.has("--null") || opts.value("--chdir").is_some_and(|d| d.text.is_empty()) {
        return None;
    }
    let mut p = Parsed::new(opts);
    p.start = i;
    p.env = env;
    p.prefix = prefix;
    Some(p)
}

/// GNU timeout: options, the duration, the command. uutils' timeout reads options after
/// the duration too: a word starting with `-` there leaves the command unknown.
fn timeout(args: &[Word]) -> Option<Parsed> {
    let mut p = Parsed::new(read(TIMEOUT, Style::Getopt, args, 0)?);
    let duration = args.get(p.start)?;
    if may_split(duration) || (!duration.dynamic && !is_duration(&duration.text)) {
        return None;
    }
    if let Some(k) = p.opts.value("--kill-after")
        && !k.dynamic
        && !is_duration(&k.text)
    {
        return None;
    }
    p.own.push(p.start);
    p.start += 1;
    if args.get(p.start).is_some_and(|w| w.text.starts_with('-')) {
        return None;
    }
    Some(p)
}

/// A duration as `timeout` takes it, in its plain forms: a number with an optional unit
/// (`30`, `1.5m`, `2h`, `.5d`). Others it takes too (`1e3`, `0x10`, `inf`) are left
/// unknown.
fn is_duration(t: &str) -> bool {
    let n = t.strip_suffix(['s', 'm', 'h', 'd']).unwrap_or(t);
    let (int, frac) = n.split_once('.').unwrap_or((n, ""));
    (!int.is_empty() || !frac.is_empty())
        && int.bytes().all(|b| b.is_ascii_digit())
        && frac.bytes().all(|b| b.is_ascii_digit())
}

/// `time`: the bash keyword takes `-p` and `--` (`time -o f cmd` runs `-o`); the program
/// `/usr/bin/time` (any `time` not at the start of the command) its own options.
fn time(args: &[Word], keyword: Option<bool>) -> Option<Parsed> {
    let keyword_words = || {
        let mut i = 0;
        if args.first().is_some_and(|w| w.text == "-p") {
            i += 1;
        }
        if args.get(i).is_some_and(|w| w.text == "--") {
            i += 1;
        }
        i
    };
    match keyword {
        Some(true) => {
            let opts = Opts {
                flags: Vec::new(),
                end: keyword_words(),
                dashdash: false,
                operands: Vec::new(),
            };
            Some(Parsed::new(opts))
        }
        Some(false) => Some(Parsed::new(read(TIME, Style::Getopt, args, 0)?)),
        None => {
            // Both read `-p` and `--` alike; anything else depends on which one runs.
            let p = Parsed::new(read(TIME, Style::Getopt, args, 0)?);
            (p.start == keyword_words()).then_some(p)
        }
    }
}

/// GNU nice: `-NUM`, `--NUM`, `-+NUM` set the adjustment before getopt reads `-n`, one
/// word at a time.
fn nice(args: &[Word]) -> Option<Parsed> {
    let mut i = 0;
    let mut flags = Vec::new();
    while let Some(w) = args.get(i) {
        let t = w.text.as_str();
        let b = t.as_bytes();
        let sign = usize::from(matches!(b.get(1), Some(b'-' | b'+')));
        let legacy = b.first() == Some(&b'-') && b.get(1 + sign).is_some_and(u8::is_ascii_digit);
        if t == "--" {
            i += 1;
            break;
        }
        if !t.starts_with('-') || t == "-" {
            break;
        }
        if w.dynamic || may_split(w) {
            return None;
        }
        let (value, at) = if legacy {
            (sub_word(w, &t[1..]), (i, 1))
        } else if let Some(v) = t.strip_prefix("-n") {
            if v.is_empty() {
                (
                    args.get(i + 1).filter(|v| !may_split(v))?.clone(),
                    (i + 1, 0),
                )
            } else {
                (sub_word(w, v), (i, 2))
            }
        } else {
            let long = t.strip_prefix("--")?;
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (long, None),
            };
            let e = lookup_long(NICE, &format!("--{name}"))?;
            if e.refused {
                return None;
            }
            match attached {
                Some(v) => (sub_word(w, v), (i, t.len() - v.len())),
                None => (
                    args.get(i + 1).filter(|v| !may_split(v))?.clone(),
                    (i + 1, 0),
                ),
            }
        };
        i = at.0 + 1;
        flags.push(Flag {
            name: "--adjustment",
            value: Some(value),
            at,
        });
    }
    if flags.iter().any(|f| {
        f.value
            .as_ref()
            .is_some_and(|v| !v.dynamic && adjustment(&v.text).is_none())
    }) {
        return None;
    }
    let opts = Opts {
        flags,
        end: i,
        dashdash: false,
        operands: Vec::new(),
    };
    Some(Parsed::new(opts))
}

/// A niceness adjustment as nice takes it: an integer with an optional sign.
fn adjustment(t: &str) -> Option<i64> {
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse().ok().or(Some(if t.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    }))
}

/// util-linux flock: options, the lock file, the command (`-c CODE` is [`shell_code`]'s;
/// a number alone is a descriptor).
fn flock(args: &[Word]) -> Option<Parsed> {
    let mut p = Parsed::new(read(FLOCK, Style::Getopt, args, 0)?);
    let file = args.get(p.start)?;
    if may_split(file) {
        return None;
    }
    if args
        .get(p.start + 1)
        .is_some_and(|w| w.text == "-c" || w.text == "--command")
    {
        return None;
    }
    p.own.push(p.start);
    p.start += 1;
    Some(p)
}

/// pkexec reads exact words (`--user NAME`, `-u NAME`, `--keep-cwd`,
/// `--disable-internal-agent`) up to the first other word, the program.
fn pkexec(args: &[Word]) -> Option<Parsed> {
    let mut flags = Vec::new();
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if w.dynamic {
            return None;
        }
        match w.text.as_str() {
            "--help" | "--version" => return None,
            "--user" | "-u" => {
                let v = args.get(i + 1).filter(|v| !may_split(v))?;
                // A second `--user` is an error.
                if flags.iter().any(|f: &Flag| f.name == "--user") {
                    return None;
                }
                flags.push(Flag {
                    name: "--user",
                    value: Some(v.clone()),
                    at: (i + 1, 0),
                });
                i += 2;
            }
            t @ ("--keep-cwd" | "--disable-internal-agent") => {
                let name = if t == "--keep-cwd" {
                    "--keep-cwd"
                } else {
                    "--disable-internal-agent"
                };
                flags.push(Flag {
                    name,
                    value: None,
                    at: (i, 0),
                });
                i += 1;
            }
            _ => break,
        }
    }
    // No `--`: a word starting with `-` is the program.
    if args.get(i).is_some_and(|w| w.text.starts_with('-')) {
        return None;
    }
    let opts = Opts {
        flags,
        end: i,
        dashdash: false,
        operands: Vec::new(),
    };
    Some(Parsed::new(opts))
}

/// `runuser -u USER [--] CMD…` runs the command without a shell; the other forms are
/// su's (a shell). Options are read anywhere before `--`: a word of the command starting
/// with `-` before a `--` would be runuser's.
fn runuser(args: &[Word]) -> Option<Parsed> {
    let opts = read(RUNUSER, Style::Permute, args, 0)?;
    opts.value("--user")?;
    if [
        "--command",
        "--session-command",
        "--login",
        "--shell",
        "--fast",
    ]
    .iter()
    .any(|f| opts.has(f))
    {
        return None;
    }
    let first = *opts.operands.first()?;
    // Everything from the first operand on must be the command, in order.
    if (first..args.len()).any(|i| !opts.operands.contains(&i)) {
        return None;
    }
    let mut p = Parsed::new(opts);
    p.start = first;
    Some(p)
}

/// The placeholder `xargs` replaces with each input (`-I R`, `-i`, `--replace[=R]`; the
/// last one given counts), read from its recorded words.
pub(crate) fn xargs_placeholder(args: &[Word]) -> Option<&str> {
    let opts = read(XARGS, Style::Getopt, args, 0)?;
    let flag = opts
        .flags
        .iter()
        .rev()
        .find(|f| matches!(f.name, "-I" | "--replace"))?;
    match &flag.value {
        // Without a value (`-i`, `--replace`, `--replace=`) it is `{}`.
        Some(v) if !v.text.is_empty() => args.get(flag.at.0)?.text.get(flag.at.1..),
        _ => Some("{}"),
    }
}

/// A recorded wrapper's words read again (the command itself is not among them: any word
/// stands for it).
fn own(name: &str, args: &[Word]) -> Option<(Parsed, Vec<Word>)> {
    let mut words = args.to_vec();
    words.push(Word {
        text: "cmd".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: Span { start: 0, end: 0 },
    });
    let cx = Context {
        time_keyword: Some(false),
        ..Context::default()
    };
    let p = if name == "time" && args.iter().all(|w| w.text == "-p" || w.text == "--") {
        time(&words, Some(true))?
    } else {
        parse(name, &words, &cx)?
    };
    Some((p, words))
}

/// Environment variables a wrapper sets for its command that stay in `Wrapper.args`
/// (`cross-env FOO=1`; `env` and `sudo` assignments are already in `Command.env`).
pub(crate) fn env_assignments(name: &str, args: &[Word]) -> Vec<Assignment> {
    if name != "cross-env" {
        return Vec::new();
    }
    args.iter()
        .filter_map(|w| {
            let (var, val) = w.text.split_once('=')?;
            Some(Assignment {
                name: var.to_string(),
                value: Some(Word {
                    text: val.to_string(),
                    dynamic: w.dynamic,
                    glob: w.glob,
                    braces: w.braces,
                    quoted: w.quoted,
                    span: w.span,
                }),
            })
        })
        .collect()
}

/// The directory a wrapper runs its command in, as written (`env -C DIR`, `sudo -D DIR`;
/// `pkexec` runs it in the home folder of its user unless `--keep-cwd`).
pub(crate) fn dir(name: &str, args: &[Word]) -> Option<String> {
    match name {
        "env" | "sudo" => {
            let (p, _) = own(name, args)?;
            let d = p.opts.value("--chdir")?;
            (!d.text.is_empty()).then(|| d.text.clone())
        }
        "pkexec" => {
            let (p, _) = own(name, args)?;
            if p.opts.has("--keep-cwd") {
                return None;
            }
            let user = p.opts.value("--user").map_or("root", |u| u.text.as_str());
            Some(format!("~{user}"))
        }
        _ => None,
    }
}

/// Files a wrapper opens itself.
#[derive(Default)]
pub(crate) struct Files {
    /// Read (`sshpass -f FILE`).
    pub read: Vec<Word>,
    /// Written: the file and whether it is appended to (`time -o FILE`, `time -a -o
    /// FILE`); `flock`'s lock file is created when it is missing.
    pub written: Vec<(Word, bool)>,
}

pub(crate) fn files(name: &str, args: &[Word]) -> Files {
    let mut f = Files::default();
    // A runner's own output files (`py-spy record -o FILE`).
    f.written.extend(
        crate::runner::written(name, args)
            .into_iter()
            .map(|w| (w, false)),
    );
    f.read.extend(crate::runner::read(name, args));
    let Some((p, words)) = own(name, args) else {
        return f;
    };
    match name {
        "time" => {
            if let Some(o) = p.opts.value("--output") {
                f.written.push((o.clone(), p.opts.has("--append")));
            }
        }
        "sshpass" => f.read.extend(p.opts.value("-f").cloned()),
        "flock" => {
            if let Some(&i) = p.own.first()
                && let Some(w) = words.get(i)
            {
                f.written.push((w.clone(), true));
            }
        }
        _ => {}
    }
    f
}

/// The files the wrappers of a command open themselves, as written: read (`xargs -a`,
/// `sshpass -f`) and written (`time -o`, `flock`).
pub(crate) fn file_paths(wrappers: &[crate::ir::Wrapper]) -> (Vec<String>, Vec<String>) {
    let (mut read, mut written) = (Vec::new(), Vec::new());
    for w in wrappers {
        let f = files(&w.name, &w.args);
        read.extend(f.read.into_iter().map(|w| w.text));
        if w.name == "xargs" {
            read.extend(xargs_input(&w.args).map(|w| w.text));
        }
        written.extend(f.written.into_iter().map(|(w, _)| w.text));
    }
    (read, written)
}

/// `xargs -a FILE`: the file its inputs come from (instead of stdin).
pub(crate) fn xargs_input(args: &[Word]) -> Option<Word> {
    let (p, _) = own("xargs", args)?;
    p.opts.value("--arg-file").cloned()
}

/// `xargs -o` / `--open-tty`: the command gets `/dev/tty` as stdin instead of `/dev/null`.
pub(crate) fn xargs_open_tty(args: &[Word]) -> bool {
    own("xargs", args).is_some_and(|(p, _)| p.opts.has("--open-tty"))
}

/// What a wrapper changes about its command, for the phrase: "as root", "for at most 30
/// seconds", "in sub". `None` for a wrapper with nothing to say.
pub(crate) fn note(name: &str, args: &[Word]) -> Option<String> {
    let (p, words) = own(name, args)?;
    let mut notes: Vec<String> = Vec::new();
    match name {
        "sudo" | "doas" => {
            let user = p
                .opts
                .value("--user")
                .or_else(|| p.opts.value("-u"))
                .map_or("root", |u| u.text.as_str());
            notes.push(format!("as {user}"));
            if p.opts.has("--background") {
                notes.push("in the background".into());
            }
            if let Some(d) = p.opts.value("--chdir") {
                notes.push(format!("in {}", d.text));
            }
        }
        "pkexec" => {
            let user = p.opts.value("--user").map_or("root", |u| u.text.as_str());
            notes.push(format!("as {user}"));
            if !p.opts.has("--keep-cwd") {
                notes.push(format!("in the home folder of {user}"));
            }
        }
        "runuser" => {
            let user = p.opts.value("--user")?;
            notes.push(format!("as {}", user.text));
        }
        "timeout" => {
            let limit = &words[*p.own.first()?];
            let zero = !limit.dynamic
                && limit
                    .text
                    .trim_end_matches(['s', 'm', 'h', 'd'])
                    .bytes()
                    .all(|b| b == b'0' || b == b'.');
            if zero {
                return None;
            }
            notes.push(format!(
                "for at most {}",
                crate::ops::misc::duration(&limit.text)
            ));
        }
        "nohup" => notes.push("keeps running when the shell exits".into()),
        "time" => notes.push(match p.opts.value("--output") {
            Some(o) if crate::ops::is_device(o) => "timed".into(),
            Some(o) if p.opts.has("--append") => format!("timed (appended to {})", o.text),
            Some(o) => format!("timed (written to {})", o.text),
            None => "timed".into(),
        }),
        "nice" => {
            let adj = match p.opts.value("--adjustment") {
                None => Some(10),
                Some(v) if v.dynamic => None,
                Some(v) => adjustment(&v.text),
            };
            notes.push(match adj {
                Some(0) => return None,
                Some(n) if n > 0 => "with lower priority".into(),
                Some(_) => "with higher priority".into(),
                None => "with another priority".into(),
            });
        }
        "ionice" => {
            let class = p.opts.value("--class").map(|c| c.text.as_str());
            if matches!(class, Some("3" | "idle")) {
                notes.push("with idle I/O priority".into());
            }
        }
        "exec" => {
            notes.push("in place of the shell".into());
            if p.opts.has("-c") {
                notes.push("with an empty environment".into());
            }
        }
        "env" => {
            if p.opts.has("--ignore-environment")
                || args.get(p.opts.end).is_some_and(|w| w.text == "-")
            {
                notes.push("with an empty environment".into());
            }
            if let Some(d) = p.opts.value("--chdir") {
                notes.push(format!("in {}", d.text));
            }
        }
        "xargs" => {
            if p.opts.has("--interactive") {
                notes.push("asking before each run".into());
            }
        }
        "flock" => {
            let file = &words[*p.own.first()?];
            notes.push(format!("holding a lock on {}", file.text));
        }
        "systemd-run" => notes.push("in a systemd scope".into()),
        _ => {}
    }
    (!notes.is_empty()).then(|| notes.join(", "))
}

// ------------------------------------------------------------------ shell code

/// A command that runs shell code: `sudo -s`/`-i`, `su -c`, `runuser -c`, `flock FILE -c`,
/// `script -c`.
pub(crate) struct ShellCode {
    /// The code; `sudo -s` joins its words, escaping every character but letters, digits,
    /// `_`, `-` and `$` (so only `$NAME` expands there). Dynamic when a word is.
    pub code: Word,
    /// The words sudo joins (for checks against the source).
    pub words: Vec<Word>,
    /// "as root", "holding a lock on lk".
    pub note: String,
    /// A login shell: it starts in the home folder when it can go there (unless `dir`).
    pub login: bool,
    /// The directory it runs in, as written (`sudo -D DIR`).
    pub dir: Option<String>,
    /// Files the command itself writes (`flock`'s lock file, `script`'s log), and
    /// whether it appends to them.
    pub written: Vec<(Word, bool)>,
}

/// The shell code `name` with the arguments `args` runs; `None` for other commands and
/// forms not read.
pub(crate) fn shell_code(name: &str, args: &[Word]) -> Option<ShellCode> {
    // Code the shell makes several words of (`flock lk -c *`, `-c echo\ {a,b}`) is not
    // the code that runs.
    shell_code_of(name, args).filter(|sc| !may_split(&sc.code))
}

fn shell_code_of(name: &str, args: &[Word]) -> Option<ShellCode> {
    match name {
        "sudo" => sudo_shell(args),
        "su" => su(args, SU),
        "runuser" => {
            let opts = read(RUNUSER, Style::Permute, args, 0)?;
            if opts.has("--user") {
                return None;
            }
            su(args, RUNUSER)
        }
        "flock" => {
            let opts = read(FLOCK, Style::Getopt, args, 0)?;
            let file = args.get(opts.end)?;
            let flag = args.get(opts.end + 1)?;
            if !(flag.text == "-c" || flag.text == "--command") || may_split(file) {
                return None;
            }
            // Exactly one word of code.
            if args.len() != opts.end + 3 {
                return None;
            }
            let code = args[opts.end + 2].clone();
            Some(ShellCode {
                code,
                words: Vec::new(),
                note: format!("holding a lock on {}", file.text),
                login: false,
                dir: None,
                written: vec![(file.clone(), true)],
            })
        }
        "script" => {
            let opts = read(SCRIPT, Style::Permute, args, 0)?;
            let code = opts.value("--command")?.clone();
            // `script -c CODE [FILE]`; `-- CMD` with `-c` is an error.
            if opts.dashdash || opts.operands.len() > 1 {
                return None;
            }
            let append = opts.has("--append");
            let mut written = Vec::new();
            for f in ["--log-io", "--log-in", "--log-out", "--log-timing"] {
                if let Some(w) = opts.value(f) {
                    written.push((w.clone(), append && f != "--log-timing"));
                }
            }
            if let Some(w) = opts.value("--timing") {
                written.push((w.clone(), false));
            }
            match opts.operands.first() {
                Some(&i) => written.push((args[i].clone(), append)),
                None if !["--log-io", "--log-out"].iter().any(|f| opts.has(f)) => {
                    let span = code.span;
                    written.push((
                        Word {
                            text: "typescript".into(),
                            dynamic: false,
                            glob: false,
                            braces: false,
                            quoted: false,
                            span,
                        },
                        append,
                    ));
                }
                None => {}
            }
            if written.iter().any(|(w, _)| may_split(w)) {
                return None;
            }
            let files: Vec<&str> = written
                .iter()
                .filter(|(w, _)| !crate::ops::is_device(w))
                .map(|(w, _)| w.text.as_str())
                .collect();
            let note = if files.is_empty() {
                "in a new terminal".to_string()
            } else {
                format!("recording the session to {}", files.join(", "))
            };
            Some(ShellCode {
                code,
                words: Vec::new(),
                note,
                login: false,
                dir: None,
                written,
            })
        }
        _ => None,
    }
}

/// `sudo -s CMD…` / `sudo -i CMD…`: the target user's shell runs the words joined
/// (sudo's `parse_args`).
fn sudo_shell(args: &[Word]) -> Option<ShellCode> {
    let mut opts = read(SUDO, Style::Getopt, args, 0)?;
    while !opts.dashdash
        && let Some(w) = args.get(opts.end)
        && sudo_assignment(w)?
    {
        let more = read(SUDO, Style::Getopt, args, opts.end + 1)?;
        opts.flags.extend(more.flags);
        opts.end = more.end;
        opts.dashdash = more.dashdash;
    }
    let login = opts.has("--login");
    if !(login || opts.has("--shell")) || opts.has("--edit") {
        return None;
    }
    if login && (opts.has("--shell") || opts.has("-E")) {
        return None;
    }
    let words = args.get(opts.end..).filter(|w| !w.is_empty())?.to_vec();
    if words.first().is_some_and(|w| w.text == "-") {
        return None;
    }
    let dynamic = words.iter().any(|w| w.dynamic);
    let glob = words.iter().any(|w| w.glob);
    let braces = words.iter().any(|w| w.braces);
    let quoted = words.iter().any(|w| w.quoted);
    // An empty word disappears, a line break is a line continuation.
    if words
        .iter()
        .any(|w| w.text.is_empty() || w.text.contains('\n'))
    {
        return None;
    }
    let mut text = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        for c in w.text.chars() {
            if !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '$')) {
                text.push('\\');
            }
            text.push(c);
        }
    }
    let span = Span {
        start: words[0].span.start,
        end: words[words.len() - 1].span.end.max(words[0].span.start),
    };
    let user = opts.value("--user").map_or("root", |u| u.text.as_str());
    let dir = opts.value("--chdir").map(|d| d.text.clone());
    Some(ShellCode {
        code: Word {
            text,
            dynamic,
            glob,
            braces,
            quoted,
            span,
        },
        words,
        note: format!("as {user}"),
        login,
        dir,
        written: Vec::new(),
    })
}

/// `su [-] [USER] -c CODE` (and runuser's su form): the user's shell runs the code.
fn su(args: &[Word], table: &'static str) -> Option<ShellCode> {
    let opts = read(table, Style::Permute, args, 0)?;
    let code = opts
        .value("--command")
        .or_else(|| opts.value("--session-command"))?
        .clone();
    if opts.count("--command") + opts.count("--session-command") > 1 {
        return None;
    }
    // A shell of the user's choosing (or `-s`) runs the code: only the usual shells.
    if let Some(s) = opts.value("--shell")
        && !matches!(
            crate::parse::base_name(&s.text),
            "sh" | "bash" | "dash" | "zsh"
        )
    {
        return None;
    }
    let mut operands = opts.operands.iter().map(|&i| &args[i]);
    let mut login = opts.has("--login");
    let mut user = operands.next();
    if user.is_some_and(|u| u.text == "-") {
        login = true;
        user = operands.next();
    }
    // Words after the user are the shell's `$0`, `$1`, …: not read.
    if operands.next().is_some() || user.is_some_and(|u| u.dynamic || may_split(u)) {
        return None;
    }
    let user = user.map_or("root", |u| u.text.as_str());
    Some(ShellCode {
        code,
        words: Vec::new(),
        note: format!("as {user}"),
        login,
        dir: None,
        written: Vec::new(),
    })
}

/// Whether `sudo` / `sudoedit` with these words edits files (`sudo -e FILE…`,
/// `sudoedit FILE…`): the files, the user. `None` for other forms and options that leave
/// it unknown (`-D`, `-R`, `-h`, environment assignments).
pub(crate) fn sudoedit<'a>(name: &str, args: &'a [Word]) -> Option<(Vec<&'a Word>, String)> {
    let opts = if name == "sudoedit" {
        read(SUDOEDIT, Style::Getopt, args, 0)?
    } else {
        let o = read(SUDO, Style::Getopt, args, 0)?;
        // Edit mode allows `-n` only among the mode flags.
        let flags = [
            "--background",
            "--preserve-env",
            "-E",
            "--set-home",
            "--login",
            "--preserve-groups",
            "--shell",
            "--chdir",
        ];
        if !o.has("--edit") || flags.iter().any(|f| o.has(f)) {
            return None;
        }
        o
    };
    let files: Vec<&Word> = args.get(opts.end..)?.iter().collect();
    if files.is_empty() || files.iter().any(|f| may_split(f)) {
        return None;
    }
    // Environment assignments are refused in edit mode; with `--` they are file names.
    if !opts.dashdash
        && files
            .first()
            .is_some_and(|f| sudo_assignment(f) != Some(false))
    {
        return None;
    }
    let user = opts
        .value("--user")
        .map_or("root".to_string(), |u| u.text.clone());
    Some((files, user))
}

/// Whether `env` with these words only prints the environment (no command): the options
/// and assignments read.
pub(crate) fn env_prints(args: &[Word]) -> bool {
    let Some(opts) = read(ENV, Style::Getopt, args, 0) else {
        return false;
    };
    if opts.has("--split-string") || opts.value("--chdir").is_some() {
        return false;
    }
    let mut i = opts.end;
    if !opts.dashdash && args.get(i).is_some_and(|w| w.text == "-") {
        i += 1;
    }
    args[i.min(args.len())..]
        .iter()
        .all(|w| w.text.contains('=') && !may_split(w))
}

/// `command -v NAME…` / `-V`: the names looked up; `None` for other forms.
pub(crate) fn command_lookup(args: &[Word]) -> Option<Vec<&Word>> {
    let opts = read(COMMAND, Style::Builtin, args, 0)?;
    if !(opts.has("-v") || opts.has("-V")) {
        return None;
    }
    Some(args[opts.end..].iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<Word> {
        s.split_whitespace()
            .map(|t| Word {
                text: t.into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: Span { start: 0, end: 0 },
            })
            .collect()
    }

    #[test]
    fn getopt_reads_clusters_attached_values_and_abbreviations() {
        let o = read(TIMEOUT, Style::Getopt, &words("-fk5 --sig=KILL 3 x"), 0).unwrap();
        assert_eq!(o.end, 2);
        assert_eq!(o.value("--kill-after").unwrap().text, "5");
        assert_eq!(o.value("--signal").unwrap().text, "KILL");
        assert!(read(TIMEOUT, Style::Getopt, &words("-x 3 y"), 0).is_none());
        // `--s` is `--signal` only: `--preserve-status`'s long name starts with `--p`.
        assert!(read(TIMEOUT, Style::Getopt, &words("--s HUP 3 y"), 0).is_some());
        // Ambiguous: `--fo` is only `--foreground`, `--v` `--verbose` and `--version`.
        assert!(read(TIMEOUT, Style::Getopt, &words("--v 3 y"), 0).is_none());
    }

    #[test]
    fn durations() {
        for d in ["30", "1.5m", "2h", ".5d", "0", "10s"] {
            assert!(is_duration(d), "{d}");
        }
        for d in ["abc", "5S", "1e3", "", "s", "1.2.3", "-1"] {
            assert!(!is_duration(d), "{d}");
        }
    }
}
