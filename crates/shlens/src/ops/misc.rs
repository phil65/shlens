//! Network, running code, shell state and small utilities.

use super::{Cx, OpExt, Stdin, Syntax, line_count, list, op, plural, q, sub_word, trunc};
use crate::ir::{Category, Command, Details, Operation, Target, Word};
use crate::parse::interpreter_args;

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    Some(match cx.name {
        "curl" | "wget" => fetch(cx)?,
        // One of bun's commands that its handler (`dev`) could not describe.
        "bun"
            if super::dev::bun_runs_command(cx.args)
                || !super::dev::js_runtime_ok("bun", cx.args) =>
        {
            return None;
        }
        // Options node doesn't have, or a script found elsewhere than node finds it.
        "node" if !super::dev::js_runtime_ok("node", cx.args) => return None,
        "python" | "python3" | "node" | "js-exec" | "bun" | "ruby" | "perl" => run_code(cx),
        "sh" | "bash" | "zsh" | "dash" => shell(cx),
        "sudo" | "sudoedit" if crate::wrappers::sudoedit(cx.name, cx.args).is_some() => {
            sudoedit(cx)?
        }
        "sudo" | "su" | "runuser" | "flock" | "script"
            if crate::wrappers::shell_code(cx.name, cx.args).is_some() =>
        {
            shell_runner(cx)?
        }
        "source" | "." => {
            let f = cx.args.first().map(|w| w.text.clone()).unwrap_or_default();
            op(
                Category::RunCode,
                &format!("load {f} into the current shell"),
                &format!("source {f}"),
            )
            .inputs(
                cx.args
                    .first()
                    .map(|w| vec![cx.target(w)])
                    .unwrap_or_default(),
            )
        }
        "cd" => {
            let phrase = match parse_cd(cx.args) {
                Cd::Home => "go to the home folder".to_string(),
                Cd::Previous => "go back to the previous folder".to_string(),
                Cd::Dir(d) => format!("go to {}", d.text),
                Cd::Unknown => return None,
            };
            op(Category::Navigate, &phrase, &phrase)
        }
        "pushd" => {
            let p = parse_pushd(cx.args)?;
            match p.action {
                PushdAction::Dir(d) if p.no_cd => op(
                    Category::Navigate,
                    &format!("add {} to the folder stack", d.text),
                    "add to folder stack",
                ),
                PushdAction::Dir(d) => {
                    let phrase = if d.text == "-" {
                        "go back to the previous folder".to_string()
                    } else {
                        format!("go to {}", d.text)
                    };
                    op(Category::Navigate, &phrase, &phrase)
                }
                PushdAction::Swap if p.no_cd => op(
                    Category::Navigate,
                    "swap the top two entries on the folder stack",
                    "swap folder stack",
                ),
                PushdAction::Swap => op(
                    Category::Navigate,
                    "swap the top two folders on the stack",
                    "swap folders",
                ),
                PushdAction::Rotate(_) => op(
                    Category::Navigate,
                    "rotate the folder stack",
                    "rotate folder stack",
                ),
            }
        }
        "popd" => {
            let p = parse_popd(cx.args)?;
            if !p.no_cd && matches!(p.offset, None | Some(StackOffset::FromLeft(0))) {
                op(
                    Category::Navigate,
                    "go back to the previous folder",
                    "go back",
                )
            } else {
                op(
                    Category::Navigate,
                    "remove an entry from the folder stack",
                    "pop folder stack",
                )
            }
        }
        "export" | "local" | "declare" | "typeset" | "readonly" => {
            let names = super::variables(cx.cmd, cx.io);
            let verb = if cx.name == "export" { "export" } else { "set" };
            let phrase = if names.is_empty() {
                format!("{verb} variables")
            } else {
                format!("{verb} {}", list(names))
            };
            op(Category::Navigate, &phrase, &phrase)
        }
        "unset" => {
            let names: Vec<String> = cx.cmd.env.iter().map(|a| a.name.clone()).collect();
            let phrase = format!("unset {}", list(names));
            op(Category::Navigate, &phrase, &phrase)
        }
        "set" => {
            // Options, then the arguments (`set -- a b`, `set a b`); each `o` of an
            // option takes a name.
            let mut opts: Vec<&str> = Vec::new();
            let mut args: Option<&[Word]> = None;
            let mut i = 0;
            while let Some(w) = cx.args.get(i) {
                let t = w.text.as_str();
                if t == "--" || (t == "-" && i + 1 < cx.args.len()) {
                    args = Some(&cx.args[i + 1..]);
                    break;
                }
                if !t.starts_with(['-', '+']) {
                    args = Some(&cx.args[i..]);
                    break;
                }
                let names = t[1..].matches(['o', 'O']).count();
                let end = (i + 1 + names).min(cx.args.len());
                opts.extend(cx.args[i..end].iter().map(|w| w.text.as_str()));
                i = end;
            }
            let options = if opts.is_empty() {
                None
            } else if opts
                .iter()
                .any(|o| o.starts_with('-') && (o.contains('e') || o.contains('u') || *o == "-o"))
            {
                Some(format!("set shell options {}", q(&opts.join(" "))))
            } else {
                Some("set shell options".to_string())
            };
            let arguments = args.map(|a| match a {
                [] => "clear the arguments".to_string(),
                a => format!(
                    "set the arguments to {}",
                    list(a.iter().map(|w| q(&w.text)).collect())
                ),
            });
            let phrase = match (options, arguments) {
                (Some(o), Some(a)) => format!("{o}, {a}"),
                (None, Some(a)) => a,
                (Some(o), None) => o,
                (None, None) => "set shell options".to_string(),
            };
            let short = if args.is_some() {
                "arguments"
            } else {
                "shell options"
            };
            op(Category::Navigate, &phrase, short)
        }
        "alias" | "unalias" => op(
            Category::Navigate,
            &format!(
                "{} an alias",
                if cx.name == "alias" {
                    "define"
                } else {
                    "remove"
                }
            ),
            cx.name,
        ),
        "env" if crate::wrappers::env_prints(cx.args) => {
            op(Category::Print, "print the environment", "environment")
                .outputs(vec![Target::Stdout])
        }
        "printenv" => {
            let what = cx.args.first().map_or("the environment".to_string(), |w| {
                format!("the variable {}", w.text)
            });
            op(Category::Print, &format!("print {what}"), "environment")
                .outputs(vec![Target::Stdout])
        }
        "history" => history(cx)?,
        "true" | ":" => op(Category::Other, "do nothing (succeed)", "succeed"),
        "false" => op(Category::Other, "fail", "fail"),
        "exit" | "return" => {
            let code = cx
                .args
                .first()
                .map(|w| w.text.clone())
                .unwrap_or_else(|| "0".into());
            let what = if cx.name == "exit" { "exit" } else { "return" };
            let phrase = if code == "0" {
                format!("{what} successfully")
            } else {
                format!("{what} with status {code}")
            };
            op(Category::Other, &phrase, what)
        }
        "yes" => {
            let w = cx.args.first().map_or("y".to_string(), |w| w.text.clone());
            op(
                Category::Print,
                &format!("repeat {} endlessly", q(&w)),
                "repeat",
            )
            .outputs(vec![Target::Stdout])
        }
        "clear" => op(Category::Other, "clear the screen", "clear"),
        "help" => op(Category::Print, "show shell help", "help").outputs(vec![Target::Stdout]),
        "hostname" => hostname(cx)?,
        "whoami" | "id" => op(Category::Print, "print the current user", "current user")
            .outputs(vec![Target::Stdout]),
        "date" => date(cx)?,
        "sleep" => {
            let d = cx.args.first().map_or(String::new(), |w| w.text.clone());
            op(
                Category::Other,
                &format!("wait {}", duration(&d)),
                &format!("wait {}", duration(&d)),
            )
        }
        "seq" => {
            let nums: Vec<&str> = cx
                .args
                .iter()
                .filter(|w| !w.text.starts_with('-') || w.text.parse::<f64>().is_ok())
                .map(|w| w.text.as_str())
                .collect();
            let range = match nums.as_slice() {
                [n] => format!("1 to {n}"),
                [a, b] => format!("{a} to {b}"),
                [a, s, b] => format!("{a} to {b} in steps of {s}"),
                _ => "a sequence".into(),
            };
            op(
                Category::Print,
                &format!("print the numbers {range}"),
                "numbers",
            )
            .outputs(vec![Target::Stdout])
        }
        // `(( … ))`: evaluated in the shell, nothing is printed.
        "((" => {
            let e: Vec<&str> = cx.args.iter().map(|w| w.text.as_str()).collect();
            op(
                Category::Other,
                &format!("calculate {}", q(&e.join(" "))),
                "calculate",
            )
        }
        "expr" | "let" | "bc" => {
            let e: Vec<&str> = cx.args.iter().map(|w| w.text.as_str()).collect();
            op(
                Category::Print,
                &format!("calculate {}", q(&e.join(" "))),
                "calculate",
            )
            .outputs(vec![Target::Stdout])
        }
        "read" => {
            // `help read` (bash 5.3): options stop at the first variable name.
            const READ: &str = "-E -e -r -s -a= -d= -i= -n= -N= -p= -t= -u=";
            const STOP: super::Syntax = super::Syntax {
                abbreviate: false,
                permute: false,
                negate: false,
            };
            let a = cx.strict_words(cx.args, READ, STOP)?;
            let mut vars: Vec<String> = a
                .value(&["-a"])
                .map(|w| format!("the array {}", w.text))
                .into_iter()
                .collect();
            vars.extend(a.operands.iter().map(|w| w.text.clone()));
            let src = match (a.value(&["-u"]), &cx.io.stdin) {
                (Some(fd), _) => format!(" from file descriptor {}", fd.text),
                (None, Stdin::File(f)) => format!(" from {}", f.text),
                (None, Stdin::Pipe) => " from the input".into(),
                _ => String::new(),
            };
            let into = if vars.is_empty() {
                String::new()
            } else {
                format!(" into {}", list(vars))
            };
            op(
                Category::Read,
                &format!("read a line{src}{into}"),
                "read a line",
            )
            .inputs(vec![Target::Stdin])
        }
        "test" | "[" | "[[" => test(cx),
        "wait" => op(Category::Other, "wait for background jobs", "wait"),
        "break" => op(Category::Other, "leave the loop", "break"),
        "continue" => op(
            Category::Other,
            "skip to the next round of the loop",
            "continue",
        ),
        "command" if crate::wrappers::command_lookup(cx.args).is_some() => {
            let names = list(
                crate::wrappers::command_lookup(cx.args)?
                    .iter()
                    .map(|w| q(&w.text))
                    .collect(),
            );
            op(
                Category::Find,
                &format!("locate the command {names}"),
                "locate command",
            )
            .outputs(vec![Target::Stdout])
        }
        "trap" if cx.cmd.inner.is_some() => op(
            Category::Other,
            "when the shell ends or gets a signal:",
            "trap",
        ),
        "trap" => trap(cx)?,
        "eval" if cx.cmd.inner.is_some() => op(Category::RunCode, "run in this shell:", "eval"),
        // The keyword in front of a block.
        "time" if cx.cmd.inner.is_some() => {
            op(Category::Other, "measure how long this takes:", "time")
        }
        "shift" => op(Category::Navigate, "shift the arguments", "shift"),
        "kill" => kill(cx)?,
        _ => return None,
    })
}

// ------------------------------------------------------------------ shell and system

/// `kill` (bash's own): `-s SIGNAL`, `-n NUMBER`, `-SIGNAL`, `-l`; a negative ID is a
/// process group.
fn kill(cx: &Cx) -> Option<Operation> {
    use super::system::{leading_signal, processes, signal, signal_verb};
    let first = cx.args.first();
    if first.is_some_and(|w| matches!(w.text.as_str(), "-l" | "-L")) {
        return Some(
            op(Category::Print, "list the signal names", "list signals")
                .outputs(vec![Target::Stdout]),
        );
    }
    let (sig, mut ids) = match first.map(|w| w.text.as_str()) {
        Some("-s" | "-n") => {
            let given = cx.args.get(1)?;
            let sig = if given.dynamic {
                given.text.clone()
            } else {
                signal(&given.text)?
            };
            (Some(sig), &cx.args[2..])
        }
        // `kill -$SIG`
        Some(t) if t.starts_with("-$") => (Some(t[1..].to_string()), &cx.args[1..]),
        _ => leading_signal(cx.args),
    };
    if ids.first().is_some_and(|w| w.text == "--") {
        ids = &ids[1..];
    } else if sig.is_none() && ids.first().is_some_and(|w| w.text.starts_with('-')) {
        // An unknown signal or option.
        return None;
    }
    let (mut pids, mut groups, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    for w in ids {
        match w.text.strip_prefix('-') {
            Some("1") => parts.push("every process".to_string()),
            Some(group) => groups.push(group.to_string()),
            None if w.text == "0" => parts.push("the processes of this group".to_string()),
            None => pids.push(w.text.clone()),
        }
    }
    if !groups.is_empty() {
        let noun = if groups.len() == 1 { "group" } else { "groups" };
        parts.push(format!("the process {noun} {}", list(groups)));
    }
    if !pids.is_empty() {
        parts.push(processes(&pids));
    }
    if cx.io.args_from_stdin {
        parts.push(match &cx.io.args_from_file {
            Some(f) => format!("each process listed in {}", f.text),
            None => "each listed process".into(),
        });
    }
    if parts.is_empty() {
        return None;
    }
    let what = list(parts);
    Some(if matches!(sig.as_deref(), Some("0")) {
        op(
            Category::Other,
            &format!("check whether a signal can be sent to {what}"),
            "check process",
        )
    } else {
        let verb = signal_verb(sig.as_deref());
        let short = if verb == "stop" || verb == "kill" {
            format!("{verb} process")
        } else {
            "send signal".into()
        };
        op(Category::Other, &format!("{verb} {what}"), &short)
    })
}

/// GNU date 9.5 (`date --help`).
const DATE: &str = "-d|--date= --debug -f|--file= -I|--iso-8601=? -r|--reference= --resolution \
    --rfc-3339= -R|--rfc-email|--rfc-822 -s|--set= -u|--utc|--universal --help --version";

fn date(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        // `xargs date`: a word it adds may be a new time.
        return None;
    }
    let print = |format: Option<&Word>| {
        let format = format.map_or(String::new(), |w| format!(" as {}", q(&w.text[1..])));
        op(Category::Print, &format!("print the date{format}"), "date")
            .outputs(vec![Target::Stdout])
    };
    // BSD date: `-j` never sets the clock, and with `-v` (a changed date) it prints.
    if cx
        .args
        .iter()
        .any(|w| w.text.starts_with("-j") || w.text.starts_with("-v"))
    {
        return Some(print(cx.args.iter().find(|w| w.text.starts_with('+'))));
    }
    let a = args!(cx, DATE, super::GNU);
    // `date MMDDhhmm`
    let given = a.value(&["--set"]).or_else(|| {
        a.operands
            .iter()
            .copied()
            .find(|w| !w.text.starts_with('+'))
    });
    // `date "$FMT"`: a format or a new time.
    if !a.has(&["--set"]) && given.is_some_and(|w| w.dynamic && w.text.starts_with(['$', '`'])) {
        return None;
    }
    Some(match given {
        Some(to) => op(
            Category::Other,
            &format!("set the system clock to {}", q(&to.text)),
            "set the clock",
        ),
        None => print(a.operands.first().copied()),
    })
}

/// hostname 3.23 (Debian).
const HOSTNAME: &str = "-a|--alias -A|--all-fqdns -b|--boot -d|--domain -f|--fqdn|--long \
    -F|--file= -i|--ip-address -I|--all-ip-addresses -s|--short -y|--yp|--nis -h|--help \
    -V|--version";

fn hostname(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        // `xargs hostname`: a word it adds is a new name.
        return None;
    }
    let a = args!(cx, HOSTNAME, super::GNU);
    let set = |to: String| {
        op(
            Category::Other,
            &format!("set the host name {to}"),
            "set host name",
        )
    };
    Some(if let Some(f) = a.value(&["--file"]) {
        set(format!("from {}", cx.show(f))).inputs(vec![cx.target(f)])
    } else if let Some(name) = a.operands.first() {
        set(format!("to {}", name.text))
    } else {
        op(Category::Print, "print the host name", "host name").outputs(vec![Target::Stdout])
    })
}

/// `history` (bash's): the last of `-anrw`, after `-c` and `-d`.
fn history(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, "-c -d= -a -n -r -w -p -s", super::EXACT);
    let whole = "the shell history";
    if a.has(&["-s"]) {
        let text: Vec<&str> = a.operands.iter().map(|w| w.text.as_str()).collect();
        let phrase = format!("add {} to {whole}", q(&text.join(" ")));
        return Some(op(Category::Other, &phrase, "history"));
    }
    if a.has(&["-p"]) {
        return Some(
            op(
                Category::Print,
                "print an expansion of the shell history",
                "history",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    let mut parts = Vec::new();
    if a.has(&["-c"]) {
        parts.push(format!("clear {whole}"));
    }
    if let Some(n) = a.value(&["-d"]) {
        parts.push(format!("delete {} from {whole}", q(&n.text)));
    }
    let deletes = !parts.is_empty();
    let file = a.operands.first().copied();
    let named = file.map_or("the history file".to_string(), |f| cx.show(f));
    let files: Vec<Target> = file.map(|f| vec![cx.target(f)]).unwrap_or_default();
    let writes = a.has(&["-a", "-w"]);
    let reads = a.has(&["-n", "-r"]);
    if a.has(&["-w"]) {
        parts.push(format!("write {whole} to {named}"));
    } else if a.has(&["-a"]) {
        parts.push(format!("append the new entries of {whole} to {named}"));
    } else if reads {
        parts.push(format!("add the entries of {named} to {whole}"));
    }
    if parts.is_empty() {
        return Some(
            op(Category::Print, "show the shell history", "history").outputs(vec![Target::Stdout]),
        );
    }
    let category = if deletes {
        Category::Delete
    } else if writes {
        Category::Write
    } else {
        Category::Read
    };
    let o = op(category, &parts.join(" and "), "history");
    Some(if writes {
        o.outputs(files)
    } else if reads {
        o.inputs(files)
    } else {
        o
    })
}

pub(crate) fn duration(d: &str) -> String {
    let (n, unit) = match d.char_indices().find(|(_, c)| c.is_alphabetic()) {
        Some((i, _)) => (&d[..i], &d[i..]),
        None => (d, "s"),
    };
    let unit = match unit {
        "s" => "second",
        "m" => "minute",
        "h" => "hour",
        "d" => "day",
        u => return format!("{n}{u}"),
    };
    if n == "1" {
        format!("1 {unit}")
    } else {
        format!("{n} {unit}s")
    }
}

/// `trap [-lp] [[arg] signal_spec ...]`.
fn trap(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let mut list_signals = false;
    let mut print = false;
    let mut i = 0;
    while let Some(w) = cx.args.get(i) {
        let t = w.text.as_str();
        if t == "--" && !w.dynamic && !super::may_split(w) {
            i += 1;
            break;
        }
        if t == "-" || !t.starts_with('-') {
            break;
        }
        if w.dynamic || super::may_split(w) {
            return None;
        }
        for c in t[1..].chars() {
            match c {
                'l' => list_signals = true,
                'p' => print = true,
                _ => return None,
            }
        }
        i += 1;
    }
    let operands = &cx.args[i..];
    if list_signals {
        if !operands.is_empty() {
            return None;
        }
        return Some(
            op(Category::Print, "list the signal names", "trap").outputs(vec![Target::Stdout]),
        );
    }
    let sigs = |words: &[Word]| list(words.iter().map(|w| w.text.clone()).collect());
    if print || operands.is_empty() {
        let phrase = if operands.is_empty() {
            "list the signal handlers".to_string()
        } else {
            let noun = if operands.len() == 1 {
                "handler"
            } else {
                "handlers"
            };
            format!("list the signal {noun} of {}", sigs(operands))
        };
        return Some(op(Category::Print, &phrase, "trap").outputs(vec![Target::Stdout]));
    }
    let first = &operands[0];
    let rest = &operands[1..];
    let reset = |targets: &[Word]| {
        let noun = if targets.len() == 1 {
            "handler"
        } else {
            "handlers"
        };
        op(
            Category::Navigate,
            &format!("reset the {noun} of {}", sigs(targets)),
            "trap",
        )
    };
    if rest.is_empty()
        || (!first.dynamic
            && !first.text.is_empty()
            && first.text.chars().all(|c| c.is_ascii_digit()))
    {
        return Some(reset(operands));
    }
    if first.text == "-" && !first.dynamic {
        return Some(reset(rest));
    }
    if first.text.is_empty() && !first.dynamic {
        return Some(op(
            Category::Navigate,
            &format!("ignore {}", sigs(rest)),
            "trap",
        ));
    }
    Some(op(
        Category::RunCode,
        &format!("run {} on {}", q(&first.text), sigs(rest)),
        "trap",
    ))
}

// ------------------------------------------------------------------ curl / wget

/// curl 8.23.0 (`curl --help all`; its own reader: exact long names, `--no-NAME` turns a
/// switch off, `--expand-NAME` expands `{{variables}}` in the value, short options
/// clustered, options anywhere; `-h` / `--help` with an optional category). Left out:
/// `-K` / `--config` (options from a file: outputs, uploads, other URLs). `--alpn`, …
/// at the end turn on the switches listed as `--no-alpn`, ….
const CURL: &str = "--abstract-unix-socket= --alt-svc= --anyauth -a|--append --aws-sigv4= --basic \
    --ca-native --cacert= --capath= -E|--cert= --cert-status --cert-type= --ciphers= \
    --compressed --compressed-ssh --connect-timeout= --connect-to= \
    -C|--continue-at= -b|--cookie= -c|--cookie-jar= --create-dirs --create-file-mode= \
    --crlf --crlfile= --curves= -d|--data= --data-ascii= --data-binary= --data-raw= \
    --data-urlencode= --delegation= --digest -q|--disable --disable-eprt --disable-epsv \
    --disallow-username-in-url --dns-interface= --dns-ipv4-addr= --dns-ipv6-addr= \
    --dns-servers= --doh-cert-status --doh-insecure --doh-url= --dump-ca-embed \
    -D|--dump-header= --ech= --egd-file= --engine= --etag-compare= --etag-save= \
    --expect100-timeout= -f|--fail --fail-early --fail-with-body --false-start --follow \
    -F|--form= --form-escape --form-string= --ftp-account= --ftp-alternative-to-user= \
    --ftp-create-dirs --ftp-method= --ftp-pasv -P|--ftp-port= --ftp-pret \
    --ftp-skip-pasv-ip --ftp-ssl-ccc --ftp-ssl-ccc-mode= --ftp-ssl-control -G|--get \
    -g|--globoff --happy-eyeballs-timeout-ms= --haproxy-clientip= --haproxy-protocol \
    -I|--head -H|--header= -h|--help --hostpubmd5= --hostpubsha256= --hsts= --http0.9 \
    -0|--http1.0 --http1.1 --http2 --http2-prior-knowledge --http3 --http3-only \
    --ignore-content-length -k|--insecure --interface= --ip-tos= --ipfs-gateway= \
    -4|--ipv4 -6|--ipv6 --json= -j|--junk-session-cookies --keepalive-cnt= \
    --keepalive-time= --key= --key-type= --knownhosts= --krb= --libcurl= --limit-rate= \
    -l|--list-only --local-port= -L|--location --location-trusted --login-options= \
    --mail-auth= --mail-from= --mail-rcpt= --mail-rcpt-allowfails -M|--manual \
    --max-filesize= --max-redirs= -m|--max-time= --metalink --mptcp --negotiate \
    -n|--netrc --netrc-file= --netrc-optional -:|--next --no-alpn -N|--no-buffer \
    --no-clobber --no-keepalive --no-npn --no-progress-meter --no-sessionid --noproxy= \
    --ntlm --ntlm-wb --oauth2-bearer= --out-null -o|--output= --output-dir= \
    -Z|--parallel --parallel-immediate --parallel-max= --parallel-max-host= --pass= \
    --path-as-is --pinnedpubkey= --post301 --post302 --post303 --preproxy= \
    -#|--progress-bar --proto= --proto-default= --proto-redir= -x|--proxy= \
    --proxy-anyauth --proxy-basic --proxy-ca-native --proxy-cacert= --proxy-capath= \
    --proxy-cert= --proxy-cert-type= --proxy-ciphers= --proxy-crlfile= --proxy-digest \
    --proxy-header= --proxy-http2 --proxy-http3 --proxy-insecure --proxy-key= \
    --proxy-key-type= --proxy-negotiate --proxy-ntlm --proxy-pass= --proxy-pinnedpubkey= \
    --proxy-service-name= --proxy-ssl-allow-beast --proxy-ssl-auto-client-cert \
    --proxy-tls13-ciphers= --proxy-tlsauthtype= --proxy-tlspassword= --proxy-tlsuser= \
    --proxy-tlsv1 -U|--proxy-user= --proxy1.0= -p|--proxytunnel --pubkey= -Q|--quote= \
    --random-file= -r|--range= --rate= --raw -e|--referer= -J|--remote-header-name \
    -O|--remote-name --remote-name-all -R|--remote-time --remove-on-error -X|--request= \
    --request-target= --resolve= --retry= --retry-all-errors --retry-connrefused \
    --retry-delay= --retry-max-time= --sasl-authzid= --sasl-ir --service-name= \
    -S|--show-error -i|--show-headers --sigalgs= -s|--silent --skip-existing --socks4= \
    --socks4a= --socks5= --socks5-basic --socks5-gssapi --socks5-gssapi-nec \
    --socks5-gssapi-service= --socks5-hostname= -Y|--speed-limit= -y|--speed-time= --ssl \
    --ssl-allow-beast --ssl-auto-client-cert --ssl-no-revoke --ssl-reqd \
    --ssl-revoke-best-effort --ssl-sessions= -2|--sslv2 -3|--sslv3 --stderr= \
    --styled-output --suppress-connect-headers --tcp-fastopen --tcp-nodelay \
    -t|--telnet-option= --tftp-blksize= --tftp-no-options -z|--time-cond= \
    --tls-earlydata --tls-max= --tls13-ciphers= --tlsauthtype= --tlspassword= --tlsuser= \
    -1|--tlsv1 --tlsv1.0 --tlsv1.1 --tlsv1.2 --tlsv1.3 --tr-encoding --trace= \
    --trace-ascii= --trace-config= --trace-ids --trace-time --unix-socket= \
    -T|--upload-file= --upload-flags= --url= --url-query= -B|--use-ascii -u|--user= \
    -A|--user-agent= --variable= -v|--verbose -V|--version --vlan-priority= \
    -w|--write-out= --xattr --alpn --buffer --clobber --keepalive --npn --progress-meter \
    --sessionid";

const CURL_SYNTAX: Syntax = Syntax {
    abbreviate: false,
    permute: true,
    negate: true,
};

/// GNU Wget 1.25.0 (`wget --help`; getopt_long: abbreviated long names, options anywhere,
/// `--no-NAME` for every switch, and `--NAME` for those listed as `--no-NAME` that are
/// switches (not `--config`, which takes a file); `-nv`, `-nc`, … are `-n` with letters).
/// Left out: `--use-askpass` (runs a program), `--config` (options from a file),
/// `-b` / `--background` (goes on after the command, logging to `wget-log`), the WARC
/// options (write archives next to the download).
const WGET: &str = "-V|--version -h|--help -e|--execute= -o|--output-file= \
    -a|--append-output= -d|--debug -q|--quiet -v|--verbose -n= --no-verbose \
    --report-speed= -i|--input-file= -F|--force-html -B|--base= --no-config \
    --rejected-log= -t|--tries= --retry-connrefused --retry-on-host-error \
    --retry-on-http-error= -O|--output-document= --no-clobber --no-netrc -c|--continue \
    --start-pos= --progress= --show-progress -N|--timestamping --no-if-modified-since \
    --no-use-server-timestamps -S|--server-response --spider -T|--timeout= \
    --dns-timeout= --connect-timeout= --read-timeout= -w|--wait= --waitretry= \
    --random-wait --no-proxy -Q|--quota= --bind-address= --limit-rate= --no-dns-cache \
    --restrict-file-names= --ignore-case -4|--inet4-only -6|--inet6-only \
    --prefer-family= --user= --password= --ask-password --no-iri --local-encoding= \
    --remote-encoding= --unlink --xattr --no-directories -x|--force-directories \
    --no-host-directories --protocol-directories -P|--directory-prefix= --cut-dirs= \
    --http-user= --http-password= --no-cache --default-page= -E|--adjust-extension \
    --ignore-length --header= --compression= --max-redirect= --proxy-user= \
    --proxy-password= --referer= --save-headers -U|--user-agent= --no-http-keep-alive \
    --no-cookies --load-cookies= --save-cookies= --keep-session-cookies --post-data= \
    --post-file= --method= --body-data= --body-file= --content-disposition \
    --content-on-error --auth-no-challenge --secure-protocol= --https-only \
    --no-check-certificate --certificate= --certificate-type= --private-key= \
    --private-key-type= --ca-certificate= --ca-directory= --crl-file= --pinnedpubkey= \
    --ciphers= --no-hsts --hsts-file= --ftp-user= --ftp-password= --no-remove-listing \
    --no-glob --no-passive-ftp --preserve-permissions --retr-symlinks --ftps-implicit \
    --ftps-resume-ssl --ftps-clear-data-connection --ftps-fallback-to-ftp \
    -r|--recursive -l|--level= --delete-after -k|--convert-links --convert-file-only \
    --backups= -K|--backup-converted -m|--mirror -p|--page-requisites --strict-comments \
    -A|--accept= -R|--reject= --accept-regex= --reject-regex= --regex-type= \
    -D|--domains= --exclude-domains= --follow-ftp --follow-tags= --ignore-tags= \
    -H|--span-hosts -L|--relative -I|--include-directories= --trust-server-names \
    -X|--exclude-directories= --no-parent --clobber --netrc --if-modified-since \
    --use-server-timestamps --proxy --dns-cache --iri --directories --host-directories \
    --cache --http-keep-alive --cookies --check-certificate --hsts --remove-listing --glob \
    --passive-ftp --parent";

const WGET_SYNTAX: Syntax = Syntax {
    abbreviate: true,
    permute: true,
    negate: true,
};

/// The settings of `wget -e` that only change how it talks to the server; others may
/// change where it writes (`-e output_document=x`).
const WGET_SETTINGS: &[&str] = &[
    "robots",
    "use_proxy",
    "http_proxy",
    "https_proxy",
    "ftp_proxy",
    "no_proxy",
    "check_certificate",
    "tries",
    "timeout",
    "wait",
    "user_agent",
];

/// `--expand-NAME` written as `--NAME`, its value (expanded from `{{variables}}` at
/// runtime) dynamic. `None` for an option that takes no value.
fn curl_words(args: &[Word]) -> Option<Vec<Word>> {
    let mut words = Vec::new();
    let mut it = args.iter();
    while let Some(w) = it.next() {
        let Some(rest) = w.text.strip_prefix("--expand-") else {
            words.push(w.clone());
            continue;
        };
        let name = rest.split_once('=').map_or(rest, |(n, _)| n);
        let o = super::modern::lookup(CURL, &format!("--{name}"))?;
        if o.takes != super::modern::Takes::Value {
            return None;
        }
        let mut option = sub_word(w, &format!("--{rest}"));
        if rest.contains('=') {
            option.dynamic = true;
            words.push(option);
        } else {
            words.push(option);
            let mut value = it.next()?.clone();
            value.dynamic = true;
            words.push(value);
        }
    }
    Some(words)
}

/// Where a download goes.
enum Saved {
    /// Printed, or thrown away (`/dev/null`).
    No,
    File(Word),
    /// To a file whose name the command does not tell.
    Unnamed,
}

/// `curl` and `wget`; curl's requests separated by `--next` one after the other.
fn fetch(cx: &Cx) -> Option<Operation> {
    if cx.name != "curl" {
        return request(cx, cx.args);
    }
    let words = curl_words(cx.args)?;
    let parts: Vec<&[Word]> = words
        .split(|w| matches!(w.text.as_str(), "--next" | "-:"))
        .collect();
    let a = args!(cx, &words, CURL, CURL_SYNTAX);
    let next = a.flags.iter().filter(|(f, _)| f == "--next").count();
    if parts.len() != next + 1 {
        // One in a group of short options, or the value of an option.
        return if next == 0 { request(cx, &words) } else { None };
    }
    let mut requests = parts
        .into_iter()
        // Nothing after the last `--next`.
        .filter(|part| !part.is_empty())
        .map(|part| request(cx, part))
        .collect::<Option<Vec<_>>>()?
        .into_iter();
    let mut all = requests.next()?;
    for o in requests {
        all.phrase = format!("{}, then {}", all.phrase, o.phrase);
        all.short = format!("{}, {}", all.short, o.short);
        if o.category == Category::Send {
            all.category = o.category;
        }
        all.inputs.extend(o.inputs);
        all.outputs.extend(o.outputs);
    }
    Some(all)
}

fn request(cx: &Cx, words: &[Word]) -> Option<Operation> {
    let curl = cx.name == "curl";
    let a = if curl {
        args!(cx, words, CURL, CURL_SYNTAX)
    } else {
        args!(cx, words, WGET, WGET_SYNTAX)
    };
    if a.has(&["--manual", "--dump-ca-embed"]) {
        return Some(super::system::help_op(cx.name));
    }
    // A configuration from the environment adds options.
    if curl && super::modern::env_set(cx, &["CURL_HOME"])
        || !curl && super::modern::env_set(cx, &["WGETRC"])
    {
        return None;
    }
    // `wget -e SETTING` beyond those that only change how it talks to the server.
    if a.values(&["--execute"]).iter().any(|v| {
        let name = v.text.split('=').next().unwrap_or("").trim();
        v.dynamic || !WGET_SETTINGS.contains(&name.replace('-', "_").to_lowercase().as_str())
    }) {
        return None;
    }
    // `--write-out` may write files (`%output{file}`): also a format from a file
    // (`@file`) or one known only at runtime. A variable next to one of curl's own
    // `%{…}` is a label (`"$name %{http_code}"`): a value like any other.
    if a.values(&["--write-out"]).iter().any(|w| {
        (w.dynamic && !w.text.contains("%{"))
            || w.text.starts_with('@')
            || w.text.contains("%output{")
    }) {
        return None;
    }
    let urls: Vec<&Word> = a
        .values(&["--url"])
        .into_iter()
        .chain(a.operands.iter().copied())
        .collect();
    let url_list = if curl {
        None
    } else {
        a.value(&["--input-file"])
    };
    let url = match (urls.first(), url_list) {
        (Some(w), _) => w.text.clone(),
        (None, Some(l)) => format!("the URLs listed in {}", cx.show(l)),
        (None, None) => String::new(),
    };
    // All of them, for the phrase.
    let shown: Vec<String> = if urls.is_empty() {
        vec![trunc(&url, 60)]
    } else {
        urls.iter().map(|w| trunc(&w.text, 60)).collect()
    };
    let method_word = if curl {
        a.value(&["--request"])
    } else {
        a.value(&["--method"])
    };
    // `-G` puts the `-d` data into the URL's query string: no body, and the method stays
    // GET. A form is posted all the same.
    let get = curl && a.on(&["--get"], "--no-get");
    let data = a.has(CURL_DATA) && !get || curl && a.has(CURL_FORM);
    let method = if curl {
        if let Some(m) = method_word {
            m.text.to_uppercase()
        } else if data {
            "POST".into()
        } else if a.has(&["--upload-file"]) {
            "PUT".into()
        } else if a.on(&["--head"], "--no-head") {
            "HEAD".into()
        } else {
            "GET".into()
        }
    } else if let Some(m) = method_word {
        m.text.to_uppercase()
    } else if a.has(&["--post-data", "--post-file"]) {
        "POST".into()
    } else {
        "GET".into()
    };
    // Where downloads go: `--output-dir` (curl) / `-P` (wget) for names that are
    // relative.
    let out_dir = a.value(&[if curl {
        "--output-dir"
    } else {
        "--directory-prefix"
    }]);
    let in_dir = |w: &Word| -> Word {
        match out_dir {
            Some(d) if !w.text.starts_with('/') => {
                let mut joined =
                    sub_word(w, &format!("{}/{}", d.text.trim_end_matches('/'), w.text));
                joined.dynamic |= d.dynamic;
                joined
            }
            _ => w.clone(),
        }
    };
    // The last of a switch and its `--no-` form counts.
    let on = |name: &str| a.on(&[name], &format!("--no-{}", &name[2..]));
    // `-o` and `-O` go to the URLs in the order given; URLs without one are printed.
    let mut given: Vec<Option<&Word>> = Vec::new();
    if curl {
        for (f, value) in &a.flags {
            match f.as_str() {
                "--output" => given.push(value.as_ref()),
                "--remote-name" if on("--remote-name") => given.push(None),
                _ => {}
            }
        }
    }
    let by_name = !curl || on("--remote-name-all");
    let document = if curl {
        None
    } else {
        a.value(&["--output-document"])
    };
    // The name of a download is not the URL's last segment: the server's
    // (`-J`, `--content-disposition`), with an extension added (`-E`), in folders of the
    // site (`-r`, `-x`), or there are several (`-i`); `--spider` and `--delete-after`
    // keep none.
    let named_elsewhere = if curl {
        on("--remote-header-name")
    } else {
        a.has(&["--input-file"])
            || [
                "--content-disposition",
                "--trust-server-names",
                "--adjust-extension",
                "--recursive",
                "--mirror",
                "--page-requisites",
                "--force-directories",
                "--protocol-directories",
                "--spider",
                "--delete-after",
            ]
            .into_iter()
            .any(on)
    };
    let recursive = !curl && (on("--recursive") || on("--mirror"));
    let spider = !curl && on("--spider");
    let saved: Vec<Saved> = (0..shown.len())
        .map(|i| {
            // With wget's `-O` all downloads go to one file.
            let file = document.or_else(|| given.get(i).copied().flatten());
            if let Some(f) = file {
                return if f.text == "-" || super::is_device(f) {
                    Saved::No
                } else if curl {
                    Saved::File(in_dir(f))
                } else {
                    Saved::File(f.clone())
                };
            }
            if spider || !by_name && given.get(i).is_none() {
                return Saved::No;
            }
            let name = urls
                .get(i)
                .filter(|_| !named_elsewhere)
                .and_then(|u| Some((u, download_name(curl, u)?)));
            match name {
                Some((u, name)) => Saved::File(in_dir(&Word {
                    text: name,
                    dynamic: u.dynamic,
                    glob: false,
                    braces: false,
                    quoted: false,
                    span: cx.cmd.span,
                })),
                None => Saved::Unnamed,
            }
        })
        .collect();
    let mut outputs = Vec::new();
    for s in &saved {
        match s {
            Saved::No => outputs.push(Target::Stdout),
            Saved::File(f) => outputs.push(cx.target(f)),
            Saved::Unnamed => outputs.extend(out_dir.map(|d| cx.target(d))),
        }
    }
    outputs.dedup();
    let what = list(shown.clone());
    let mut phrase = if method == "GET" {
        if spider {
            let exist = if shown.len() > 1 { "exist" } else { "exists" };
            format!("check that {what} {exist}")
        } else {
            downloads(
                &shown,
                &saved,
                if recursive { " recursively" } else { "" },
                out_dir,
            )
        }
    } else {
        let files: Vec<String> = saved
            .iter()
            .filter_map(|s| match s {
                Saved::No => None,
                Saved::File(f) => Some(format!("to {}", f.text)),
                Saved::Unnamed => Some(match out_dir {
                    Some(d) => format!("into {}", d.text),
                    None => "to a file".into(),
                }),
            })
            .collect();
        let several = files.len() > 1;
        let files = list(distinct(files));
        if method == "HEAD" {
            let kept = if files.is_empty() {
                String::new()
            } else {
                format!(", saving them {files}")
            };
            format!("fetch the headers of {what}{kept}")
        } else {
            let body = a
                .value(&["--data", "--data-binary", "--json", "--data-ascii"])
                .and_then(|d| d.text.strip_prefix('@'))
                .map(|f| format!(" with the contents of {f}"))
                .unwrap_or_default();
            let kept = match (files.is_empty(), several) {
                (true, _) => String::new(),
                (_, false) => format!(", saving the response {files}"),
                (_, true) => format!(", saving the responses {files}"),
            };
            format!("send a {method} request to {what}{body}{kept}")
        }
    };
    if curl {
        if let Some(sock) = a.value(&["--unix-socket"]) {
            phrase.push_str(&format!(" through {}", cx.show(sock)));
        } else if let Some(sock) = a.value(&["--abstract-unix-socket"]) {
            phrase.push_str(&format!(" through abstract socket {}", q(&sock.text)));
        }
        let connect_to = a.values(&["--connect-to"]);
        if !connect_to.is_empty() {
            phrase.push_str(&format!(
                " (connecting via {})",
                list(connect_to.iter().map(|w| q(&w.text)).collect())
            ));
        }
    }
    let mut inputs = match url_list {
        Some(l) if urls.is_empty() => vec![file_or_stdin(cx, l)],
        _ if urls.len() > 1 => urls
            .iter()
            .map(|w| Target::Url {
                url: w.text.clone(),
            })
            .collect(),
        _ => vec![Target::Url { url: url.clone() }],
    };
    let (read, written) = if curl {
        curl_files(cx, &a)
    } else {
        wget_files(cx, &a)
    };
    inputs.extend(read);
    outputs.extend(written);
    let host = |url: &str| {
        let rest = url.split("://").nth(1).unwrap_or(url);
        rest.split('/').next().unwrap_or("").to_string()
    };
    let host = if urls.is_empty() {
        host(&url)
    } else {
        list(distinct(urls.iter().map(|w| host(&w.text)).collect()))
    };
    let short = if method == "GET" {
        format!("fetch {host}")
    } else {
        format!("{method} {host}")
    };
    // A body or an upload counts as a change whatever the method (`-X GET -d x`), and so
    // does a method known only at runtime (`-X "$M"`).
    let body = if curl {
        data || a.has(&["--upload-file"])
    } else {
        a.has(&["--post-data", "--post-file", "--body-data", "--body-file"])
    };
    // Every method given has to be a reading one.
    let reads = matches!(method.as_str(), "GET" | "HEAD")
        && a.values(if curl { &["--request"] } else { &["--method"] })
            .iter()
            .all(|m| !m.dynamic && matches!(m.text.to_uppercase().as_str(), "GET" | "HEAD"));
    // Commands for the FTP server (`-Q`) can do anything (options from a file, curl's
    // `-K` and wget's `--config`, and wget settings beyond the allowed ones leave the
    // command unknown).
    let hidden = curl && a.has(&["--quote"]);
    let category = if reads && !body && !hidden {
        Category::Fetch
    } else {
        Category::Send
    };
    Some(
        op(category, &phrase, &short)
            .inputs(inputs)
            .outputs(outputs)
            .details(Details::Fetch { url, method }),
    )
}

fn distinct(items: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// "download A to a and fetch B": what happens to each URL.
fn downloads(urls: &[String], saved: &[Saved], how: &str, dir: Option<&Word>) -> String {
    let (mut to_file, mut elsewhere, mut printed) = (Vec::new(), Vec::new(), Vec::new());
    let mut files = Vec::new();
    for (url, s) in urls.iter().zip(saved) {
        match s {
            Saved::No => printed.push(url.clone()),
            Saved::File(f) => {
                files.push(f.text.clone());
                to_file.push(url.clone());
            }
            Saved::Unnamed => elsewhere.push(url.clone()),
        }
    }
    let mut parts = Vec::new();
    if let Some(first) = files.first() {
        // All in one file (wget's `-O`).
        let what = if files.iter().all(|f| f == first) {
            format!("{} to {first}", list(to_file))
        } else {
            let each = to_file.iter().zip(&files);
            list(each.map(|(url, f)| format!("{url} to {f}")).collect())
        };
        parts.push(format!("download {what}"));
    }
    if !elsewhere.is_empty() {
        let into = super::suffix("into", dir.map(|d| d.text.clone()));
        parts.push(format!("download {}{how}{into}", list(elsewhere)));
    }
    if !printed.is_empty() {
        parts.push(format!("fetch {}", list(printed)));
    }
    parts.join(" and ")
}

/// The name a download gets from its URL: the last part of the path. Without one wget
/// takes `index.html`; curl has none (`None`).
fn download_name(curl: bool, url: &Word) -> Option<String> {
    let t = url.text.split(['?', '#']).next().unwrap_or("");
    let rest = t.split_once("://").map_or(t, |(_, rest)| rest);
    let name = match rest.rsplit_once('/') {
        Some((_, name)) => name,
        // `wget "$URL"`
        None if url.dynamic => rest,
        None => "",
    };
    if name.is_empty() {
        return (!curl).then(|| "index.html".to_string());
    }
    Some(name.to_string())
}

/// The options that give curl a request body (and make the method POST), unless `-G`
/// moves it into the URL.
const CURL_DATA: &[&str] = &[
    "--data",
    "--data-raw",
    "--data-binary",
    "--data-urlencode",
    "--data-ascii",
    "--json",
];

/// A multipart form: posted with or without `-G`.
const CURL_FORM: &[&str] = &["--form", "--form-string"];

/// A file an option names, `-` being the standard input.
fn file_or_stdin(cx: &Cx, w: &Word) -> Target {
    if w.text == "-" && !w.dynamic {
        cx.stdin_target()
    } else {
        cx.target(w)
    }
}

/// The file in part of an option's value (`@data.json` → `data.json`).
fn part_file(cx: &Cx, w: &Word, path: &str) -> Target {
    file_or_stdin(cx, &sub_word(w, path))
}

/// The files curl's options read and write, besides the URL and the download.
fn curl_files(cx: &Cx, a: &super::Args) -> (Vec<Target>, Vec<Target>) {
    let (mut read, mut written) = (Vec::new(), Vec::new());
    // `@file` (`-` the standard input) for the request body and headers.
    for name in [
        "--data",
        "--data-binary",
        "--data-ascii",
        "--json",
        "--header",
        "--proxy-header",
    ] {
        for v in a.values(&[name]) {
            if let Some(f) = v.text.strip_prefix('@') {
                read.push(part_file(cx, v, f));
            }
        }
    }
    // `--data-urlencode [name]@file` (no `=` before it), `--url-query` the same with an
    // optional `+`, `--variable [%]name@file`.
    for name in ["--data-urlencode", "--url-query", "--variable"] {
        for v in a.values(&[name]) {
            let t = v.text.trim_start_matches(['+', '%']);
            let at = t.find('@');
            let eq = t.find('=');
            if let Some(i) = at
                && eq.is_none_or(|e| e > i)
            {
                read.push(part_file(cx, v, &t[i + 1..]));
            }
        }
    }
    // `-F name=@file;type=…` and `name=<file`: the file up to a `;`.
    for v in a.values(&["--form"]) {
        if let Some((_, rest)) = v.text.split_once('=')
            && let Some(f) = rest.strip_prefix(['@', '<'])
        {
            let f = f.split(';').next().unwrap_or(f);
            read.push(part_file(cx, v, f.trim_matches('"')));
        }
    }
    // A cookie value without `=` is a file of cookies.
    for v in a.values(&["--cookie"]) {
        if !v.text.contains('=') && !v.dynamic {
            read.push(file_or_stdin(cx, v));
        }
    }
    for name in [
        "--upload-file",
        "--netrc-file",
        "--cacert",
        "--capath",
        "--crlfile",
        "--etag-compare",
        "--proxy-cacert",
        "--knownhosts",
    ] {
        read.extend(a.values(&[name]).iter().map(|w| file_or_stdin(cx, w)));
    }
    // Files written; `-` is stdout.
    for name in [
        "--cookie-jar",
        "--dump-header",
        "--trace",
        "--trace-ascii",
        "--stderr",
        "--libcurl",
        "--etag-save",
        "--hsts",
        "--alt-svc",
        "--ssl-sessions",
    ] {
        for w in a.values(&[name]) {
            if w.text == "-" || w.text == "%" || super::is_device(w) {
                continue;
            }
            if matches!(name, "--hsts" | "--alt-svc" | "--ssl-sessions") {
                read.push(cx.target(w));
            }
            written.push(cx.target(w));
        }
    }
    (read, written)
}

/// The files wget's options read and write, besides the URL and the download.
fn wget_files(cx: &Cx, a: &super::Args) -> (Vec<Target>, Vec<Target>) {
    let (mut read, mut written) = (Vec::new(), Vec::new());
    for name in [
        "--post-file",
        "--body-file",
        "--load-cookies",
        "--ca-certificate",
        "--certificate",
        "--private-key",
        "--crl-file",
        "--hsts-file",
    ] {
        read.extend(a.values(&[name]).iter().map(|w| file_or_stdin(cx, w)));
    }
    if let Some(l) = a.value(&["--input-file"])
        && !a.operands.is_empty()
    {
        read.push(file_or_stdin(cx, l));
    }
    for name in [
        "--output-file",
        "--append-output",
        "--save-cookies",
        "--rejected-log",
        "--hsts-file",
    ] {
        written.extend(
            a.values(&[name])
                .iter()
                .filter(|w| !super::is_device(w))
                .map(|w| cx.target(w)),
        );
    }
    (read, written)
}

fn language(name: &str) -> &'static str {
    match name {
        "python" | "python3" => "Python",
        "ruby" => "Ruby",
        "perl" => "Perl",
        _ => "JavaScript",
    }
}

/// perl and ruby with `-n`, `-p` or `-i`: the code works on the lines of the files named
/// after it.
struct LineArgs<'a> {
    /// `-i` edits the files in place; the suffix of the backups (`-i.bak`), if any.
    in_place: Option<Word>,
    /// Code given with `-e`: there is no script among the words.
    has_code: bool,
    files: Vec<&'a Word>,
}

impl<'a> LineArgs<'a> {
    fn parse(cx: &'a Cx) -> Option<Self> {
        // Options that take the rest of the word, and those that take the next word when
        // there is none.
        let (rest, next) = match cx.name {
            "perl" => ("iIMmFCDxdV", "I"),
            "ruby" => ("iIrFCxKEW", "IrC"),
            _ => return None,
        };
        let mut out = Self {
            in_place: None,
            has_code: false,
            files: Vec::new(),
        };
        let mut loops = false;
        let mut i = 0;
        while let Some(w) = cx.args.get(i) {
            let Some(cluster) = w.text.strip_prefix('-').filter(|c| !c.is_empty()) else {
                break;
            };
            i += 1;
            if cluster == "-" {
                break;
            }
            if cluster.starts_with('-') {
                continue;
            }
            for (at, c) in cluster.char_indices() {
                let value = &cluster[at + c.len_utf8()..];
                match c {
                    'n' | 'p' => loops = true,
                    'i' => out.in_place = Some(sub_word(w, value)),
                    'e' | 'E' if c == 'e' || cx.name == "perl" => {
                        out.has_code = true;
                        // perl takes the next word also when more letters follow.
                        i += usize::from(value.is_empty());
                        break;
                    }
                    _ => {}
                }
                if rest.contains(c) {
                    i += usize::from(value.is_empty() && next.contains(c));
                    break;
                }
            }
        }
        if !loops && out.in_place.is_none() {
            return None;
        }
        out.files = cx.args.get(i..).unwrap_or_default().iter().collect();
        if !out.has_code && !out.files.is_empty() {
            out.files.remove(0);
        }
        Some(out)
    }

    fn suffix(&self) -> Option<&Word> {
        self.in_place.as_ref().filter(|s| !s.text.is_empty())
    }

    fn backup_note(&self) -> String {
        self.suffix().map_or(String::new(), |s| {
            format!(", keeping backups with the suffix {}", q(&s.text))
        })
    }

    /// The files edited in place and their backups.
    fn written(&self, cx: &Cx) -> Vec<Target> {
        if self.in_place.is_none() {
            return Vec::new();
        }
        let mut out = cx.targets(&self.files);
        if let Some(s) = self
            .suffix()
            .filter(|s| !s.dynamic && !s.text.contains(['*', '/']))
        {
            for w in &self.files {
                out.push(cx.target(&sub_word(w, &format!("{}{}", w.text, s.text))));
            }
        }
        out
    }
}

pub(super) fn run_code(cx: &Cx) -> Operation {
    let lang = language(cx.name);
    let lang_id = lang.to_lowercase();
    let lines = LineArgs::parse(cx);
    if let Some(e) = &cx.cmd.embedded {
        let n = line_count(&e.source);
        let code = if n == 1 && e.source.trim().chars().count() <= 60 {
            format!(": {}", q(&e.source))
        } else {
            format!(" code ({})", plural(n, "line", "lines"))
        };
        let files = lines.as_ref().filter(|l| l.has_code);
        let named = files.and_then(|l| Some((l, cx.files_phrase(&l.files)?)));
        let phrase = match &named {
            Some((l, f)) if l.in_place.is_some() => {
                format!("edit {f} in place with {lang}{code}{}", l.backup_note())
            }
            Some((_, f)) => format!("run {lang} on {f}{code}"),
            None => format!("run {lang}{code}"),
        };
        return op(Category::RunCode, &phrase, &format!("run {lang}"))
            .inputs(files.map(|l| cx.targets(&l.files)).unwrap_or_default())
            .outputs(files.map(|l| l.written(cx)).unwrap_or_default())
            .details(Details::Code {
                language: lang_id,
                source: Some(e.source.clone()),
            });
    }
    // `python -m module args`, `python script.py args`
    let args = cx.args;
    let program = interpreter_args(cx.name, args);
    let words = |ws: &[Word]| -> Vec<String> { ws.iter().map(|w| w.text.clone()).collect() };
    if let Some(module) = program.module {
        // A tool or a module with an operation of its own (`python -m pytest`, `-m venv`).
        if let Some(o) = super::dev::python_module(cx, &module, program.rest)
            && lang == "Python"
        {
            return o;
        }
        let rest = words(program.rest);
        let what = if rest.is_empty() {
            q(&module.text)
        } else {
            q(&format!("{} {}", module.text, rest.join(" ")))
        };
        return op(
            Category::RunCode,
            &format!("run the {lang} module {what}"),
            &format!("run {}", module.text),
        )
        .details(Details::Code {
            language: lang_id,
            source: None,
        });
    }
    if let Some(script) = program.script {
        let rest = words(program.rest);
        let with = if rest.is_empty() {
            String::new()
        } else {
            format!(" with {}", q(&rest.join(" ")))
        };
        let script_name = cx.show(script);
        let edits = lines
            .as_ref()
            .filter(|l| !l.has_code && l.in_place.is_some());
        let phrase = match edits.and_then(|l| Some((l, cx.files_phrase(&l.files)?))) {
            Some((l, f)) => format!(
                "edit {f} in place with the {lang} script {script_name}{}",
                l.backup_note()
            ),
            None => format!("run the {lang} script {script_name}{with}"),
        };
        return op(Category::RunCode, &phrase, &format!("run {}", script.text))
            .inputs(
                std::iter::once(cx.target(script))
                    .chain(edits.map(|l| cx.targets(&l.files)).unwrap_or_default())
                    .collect(),
            )
            .outputs(edits.map(|l| l.written(cx)).unwrap_or_default())
            .details(Details::Code {
                language: lang_id,
                source: None,
            });
    }
    if args.iter().any(|w| w.text == "--version" || w.text == "-V") {
        return op(
            Category::Print,
            &format!("print the {lang} version"),
            "version",
        )
        .outputs(vec![Target::Stdout]);
    }
    let phrase = match &cx.io.stdin {
        Stdin::Pipe => format!("run {lang} code from the input"),
        // `python3 < job.py`: the file is the program.
        Stdin::File(file) => format!("run {lang} code from {}", cx.show(file)),
        _ => format!("start {lang}"),
    };
    op(Category::RunCode, &phrase, &format!("run {lang}"))
        .inputs(code_file(cx))
        .details(Details::Code {
            language: lang_id,
            source: None,
        })
}

/// The `< file` an interpreter or shell without code of its own reads its program from.
fn code_file(cx: &Cx) -> Vec<Target> {
    match &cx.io.stdin {
        Stdin::File(file) => vec![cx.redirect_target(file)],
        _ => Vec::new(),
    }
}

/// A call of a function the flow defines; the steps of its body follow.
pub(crate) fn function_call(cmd: &Command) -> Operation {
    let name = cmd.name().unwrap_or_default();
    let args: Vec<String> = cmd.argv[1..].iter().map(|w| q(&w.text)).collect();
    let phrase = if args.is_empty() {
        format!("call the function {}:", q(name))
    } else {
        format!("call the function {} with {}:", q(name), list(args))
    };
    op(Category::RunCode, &phrase, &format!("call {}", q(name)))
}

fn shell(cx: &Cx) -> Operation {
    let args = crate::parse::shell_args(cx.args);
    if let Some(script) = args.script {
        return op(
            Category::RunCode,
            &format!("run the shell script {}", cx.show(script)),
            &format!("run {}", script.text),
        )
        .inputs(vec![cx.target(script)])
        .details(Details::Code {
            language: "bash".into(),
            source: None,
        });
    }
    let source = args
        .code
        .map(|w| w.text.clone())
        .or_else(|| match &cx.io.stdin {
            Stdin::Text(t) => Some(t.text.clone()),
            _ => None,
        });
    let phrase = match (&source, cx.cmd.inner.is_some()) {
        (Some(_), true) => "run in a new shell:".to_string(),
        // `xargs -I{} sh -c '{}'`: the inputs are the code.
        (Some(s), false)
            if cx
                .io
                .placeholder
                .as_ref()
                .is_some_and(|(token, _)| s.trim() == token) =>
        {
            let label = cx.io.placeholder.as_ref().map_or("", |(_, label)| label);
            format!("run {label} as shell code")
        }
        (Some(s), false) => format!("run shell code {}", q(s)),
        (None, _) if matches!(cx.io.stdin, Stdin::Pipe) => {
            "run shell code from the input".to_string()
        }
        // `bash < deploy.sh`: the file is the script.
        (None, _) => match &cx.io.stdin {
            Stdin::File(file) => format!("run shell code from {}", cx.show(file)),
            _ => "start a shell".to_string(),
        },
    };
    let inputs = if source.is_none() {
        code_file(cx)
    } else {
        Vec::new()
    };
    op(Category::RunCode, &phrase, "run shell")
        .inputs(inputs)
        .details(Details::Code {
            language: "bash".into(),
            source,
        })
}

/// `sudo -e FILE…`, `sudoedit FILE…`: the files are copied, edited as the invoking user
/// (with `SUDO_EDITOR`, `VISUAL` or `EDITOR`, whichever it is) and written back as the
/// target user.
fn sudoedit(cx: &Cx) -> Option<Operation> {
    let (files, user) = crate::wrappers::sudoedit(cx.name, cx.args)?;
    let names = list(files.iter().map(|f| cx.show(f)).collect());
    Some(
        op(
            Category::Edit,
            &format!("edit {names}, as {user}"),
            &format!("edit {names}"),
        )
        .inputs(cx.targets(&files))
        .outputs(cx.targets(&files)),
    )
}

/// `sudo -s CMD`, `su -c CODE`, `flock FILE -c CODE`, `script -c CODE`: shell code run by
/// another shell (its steps follow when they could be read).
fn shell_runner(cx: &Cx) -> Option<Operation> {
    let sc = crate::wrappers::shell_code(cx.name, cx.args)?;
    let shell = if sc.login { "a login shell" } else { "a shell" };
    let phrase = if cx.cmd.inner.is_some() {
        format!("run in {shell}, {}:", sc.note)
    } else {
        format!(
            "run shell code {} in {shell}, {}",
            q(&sc.code.text),
            sc.note
        )
    };
    let outputs = sc.written.iter().map(|(w, _)| cx.target(w)).collect();
    Some(
        op(Category::RunCode, &phrase, "run shell")
            .outputs(outputs)
            .details(Details::Code {
                language: "bash".into(),
                source: Some(sc.code.text),
            }),
    )
}

fn test(cx: &Cx) -> Operation {
    let mut words: Vec<&str> = cx.args.iter().map(|w| w.text.as_str()).collect();
    if matches!(words.last(), Some(&"]") | Some(&"]]")) {
        words.pop();
    }
    let negate = words.first() == Some(&"!");
    if negate {
        words.remove(0);
    }
    let phrase = match words.as_slice() {
        [flag, x] => {
            let x = x.to_string();
            match *flag {
                "-f" => format!("{x} is a file"),
                "-d" => format!("{x} is a folder"),
                "-e" | "-a" => format!("{x} exists"),
                "-s" => format!("{x} is not empty"),
                "-x" => format!("{x} is executable"),
                "-r" => format!("{x} is readable"),
                "-w" => format!("{x} is writable"),
                "-L" | "-h" => format!("{x} is a symlink"),
                "-z" => format!("{} is empty", q(&x)),
                "-n" => format!("{} is not empty", q(&x)),
                _ => q(&words.join(" ")),
            }
        }
        [x] => format!("{} is not empty", q(x)),
        [a, opr, b] => {
            let rel = match *opr {
                "=" | "==" => "equals",
                "!=" => "differs from",
                "-eq" => "=",
                "-ne" => "≠",
                "-lt" => "<",
                "-le" => "≤",
                "-gt" => ">",
                "-ge" => "≥",
                "=~" => "matches",
                "-nt" => "is newer than",
                "-ot" => "is older than",
                _ => opr,
            };
            format!("{} {rel} {}", q(a), q(b))
        }
        _ => q(&words.join(" ")),
    };
    let phrase = if negate {
        format!("not ({phrase})")
    } else {
        phrase
    };
    op(
        Category::Other,
        &format!("check: {phrase}"),
        &format!("check {phrase}"),
    )
}

// ------------------------------------------------------------------ cd / pushd / popd

pub(crate) enum Cd<'a> {
    Home,
    Previous,
    Dir(&'a Word),
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StackOffset {
    /// `+N`: Nth entry from the left (top), 0-indexed.
    FromLeft(usize),
    /// `-N`: Nth entry from the right (bottom), 0-indexed.
    FromRight(usize),
}

impl StackOffset {
    /// Position in the conceptual `[cwd, top, ..., bottom]` stack (`0..=stack_len`), or
    /// `None` when it refers to an entry not known to this flow.
    pub(crate) fn index(self, stack_len: usize) -> Option<usize> {
        match self {
            Self::FromLeft(n) => (n <= stack_len).then_some(n),
            Self::FromRight(n) => (stack_len > 0 && n <= stack_len).then(|| stack_len - n),
        }
    }
}

pub(crate) enum PushdAction<'a> {
    Swap,
    Rotate(StackOffset),
    Dir(&'a Word),
}

pub(crate) struct Pushd<'a> {
    pub(crate) no_cd: bool,
    pub(crate) action: PushdAction<'a>,
}

pub(crate) struct Popd {
    pub(crate) no_cd: bool,
    pub(crate) offset: Option<StackOffset>,
}

fn parse_stack_offset(s: &str) -> Option<StackOffset> {
    let (from_left, rest) = if let Some(r) = s.strip_prefix('+') {
        (true, r)
    } else {
        (false, s.strip_prefix('-')?)
    };
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = rest.parse::<usize>().unwrap_or(usize::MAX);
    Some(if from_left {
        StackOffset::FromLeft(n)
    } else {
        StackOffset::FromRight(n)
    })
}

/// Parses bash's `cd [-L|[-P [-e]]] [-@] [--] [dir]`.
pub(crate) fn parse_cd(args: &[Word]) -> Cd<'_> {
    let mut i = 0;
    let mut end_opts = false;
    while let Some(w) = args.get(i) {
        let t = w.text.as_str();
        if t == "--" {
            i += 1;
            end_opts = true;
            break;
        }
        if t.len() > 1
            && t.starts_with('-')
            && t[1..]
                .bytes()
                .all(|b| matches!(b, b'L' | b'P' | b'e' | b'@'))
        {
            i += 1;
            continue;
        }
        break;
    }
    match args.get(i) {
        None => Cd::Home,
        Some(w) if w.text == "-" => Cd::Previous,
        Some(w) if !end_opts && w.text.starts_with('-') => Cd::Unknown,
        Some(w) => Cd::Dir(w),
    }
}

/// Parses bash's `pushd [-n] [--] [+N | -N | dir]`.
pub(crate) fn parse_pushd(args: &[Word]) -> Option<Pushd<'_>> {
    let mut no_cd = false;
    let mut i = 0;
    let mut end_opts = false;
    while let Some(w) = args.get(i) {
        match w.text.as_str() {
            "-n" => {
                no_cd = true;
                i += 1;
            }
            "--" => {
                i += 1;
                end_opts = true;
                break;
            }
            _ => break,
        }
    }
    let Some(w) = args.get(i) else {
        return Some(Pushd {
            no_cd,
            action: PushdAction::Swap,
        });
    };
    if !end_opts {
        if let Some(off) = parse_stack_offset(&w.text) {
            return Some(Pushd {
                no_cd,
                action: PushdAction::Rotate(off),
            });
        }
        if w.text != "-" && w.text.starts_with(['-', '+']) {
            return None;
        }
    }
    Some(Pushd {
        no_cd,
        action: PushdAction::Dir(w),
    })
}

/// Parses bash's `popd [-n] [+N | -N]`.
pub(crate) fn parse_popd(args: &[Word]) -> Option<Popd> {
    let mut no_cd = false;
    let mut i = 0;
    while let Some(w) = args.get(i) {
        match w.text.as_str() {
            "-n" => {
                no_cd = true;
                i += 1;
            }
            "--" => {
                i += 1;
                break;
            }
            _ => break,
        }
    }
    let Some(w) = args.get(i) else {
        return Some(Popd {
            no_cd,
            offset: None,
        });
    };
    let offset = parse_stack_offset(&w.text)?;
    Some(Popd {
        no_cd,
        offset: Some(offset),
    })
}
