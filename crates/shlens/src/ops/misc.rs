//! Network, running code, shell state and small utilities.

use super::{Cx, OpExt, Stdin, line_count, list, op, plural, q, trunc};
use crate::ir::{Category, Command, Details, Operation, Target, Word};
use crate::parse::interpreter_args;

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    Some(match cx.name {
        "curl" | "wget" => fetch(cx),
        "python" | "python3" | "node" | "js-exec" | "deno" | "bun" | "ruby" | "perl" => {
            run_code(cx)
        }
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
        "cd" | "pushd" => {
            let dir = cx
                .args
                .iter()
                .find(|w| !w.text.starts_with('-') || w.text == "-");
            let phrase = match dir {
                Some(d) if d.text == "-" => "go back to the previous folder".to_string(),
                Some(d) => format!("go to {}", d.text),
                None => "go to the home folder".to_string(),
            };
            op(Category::Navigate, &phrase, &phrase)
        }
        "popd" => op(
            Category::Navigate,
            "go back to the previous folder",
            "go back",
        ),
        "export" | "local" | "declare" | "typeset" | "readonly" => {
            let names: Vec<String> = cx.cmd.env.iter().map(|a| a.name.clone()).collect();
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
        "history" => {
            op(Category::Print, "show the shell history", "history").outputs(vec![Target::Stdout])
        }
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
        "hostname" => {
            op(Category::Print, "print the host name", "host name").outputs(vec![Target::Stdout])
        }
        "whoami" | "id" => op(Category::Print, "print the current user", "current user")
            .outputs(vec![Target::Stdout]),
        "date" => {
            let fmt = cx
                .args
                .iter()
                .find(|w| w.text.starts_with('+'))
                .map(|w| format!(" as {}", q(&w.text[1..])));
            op(
                Category::Print,
                &format!("print the date{}", fmt.unwrap_or_default()),
                "date",
            )
            .outputs(vec![Target::Stdout])
        }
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
            // `help read`: the options that take a value.
            let a = cx.parse(&["-a", "-d", "-i", "-n", "-N", "-p", "-t", "-u"]);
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
        "trap" => op(Category::Navigate, "set a signal handler", "trap"),
        "shift" => op(Category::Navigate, "shift the arguments", "shift"),
        "kill" | "pkill" | "killall" => {
            let names: Vec<String> = cx
                .args
                .iter()
                .filter(|w| !w.text.starts_with('-'))
                .map(|w| w.text.clone())
                .collect();
            let phrase = match &cx.io.stdin {
                // `… | xargs kill`: the processes come from the input.
                _ if !names.is_empty() => format!("stop the process {}", list(names)),
                Stdin::File(f) if cx.io.args_from_stdin => {
                    format!("stop each process listed in {}", f.text)
                }
                _ if cx.io.args_from_stdin => "stop each listed process".into(),
                _ => "stop a process".into(),
            };
            op(Category::Other, &phrase, "stop process")
        }
        _ => return None,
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

fn fetch(cx: &Cx) -> Operation {
    let curl = cx.name == "curl";
    let value_flags: &[&str] = if curl {
        &[
            "-o",
            "-X",
            "-d",
            "-H",
            "-u",
            "-A",
            "-e",
            "-F",
            "-T",
            "-w",
            "-m",
            "-x",
            "-b",
            "-c",
            "-K",
            "-Q",
            "-r",
            "-E",
            "-U",
            "--output",
            "--request",
            "--data",
            "--data-raw",
            "--data-binary",
            "--data-urlencode",
            "--data-ascii",
            "--form-string",
            "--quote",
            "--json",
            "--header",
            "--user",
            "--user-agent",
            "--referer",
            "--form",
            "--upload-file",
            "--write-out",
            "--max-time",
            "--connect-timeout",
            "--proxy",
            "--cookie",
            "--cookie-jar",
            "--retry",
            "--config",
            "--range",
            "--cert",
            "--cacert",
            "--resolve",
            "--url",
            "--output-dir",
            "--variable",
            "--expand-url",
        ]
    } else {
        &[
            "-O",
            "-o",
            "-P",
            "-U",
            "-T",
            "-t",
            "--output-document",
            "--directory-prefix",
            "--header",
            "--user-agent",
            "--post-data",
            "--post-file",
            "--method",
            "--body-data",
            "--body-file",
            "--config",
            "-e",
            "--execute",
            "--timeout",
            "--tries",
            "--user",
            "--password",
        ]
    };
    let a = cx.parse(value_flags);
    let urls: Vec<&Word> = a
        .values(&["--url"])
        .into_iter()
        .chain(a.operands.iter().copied())
        .collect();
    let url = urls.first().map_or(String::new(), |w| w.text.clone());
    let short_url = trunc(&url, 60);
    let method_word = if curl {
        a.value(&["-X", "--request"])
    } else {
        a.value(&["--method"])
    };
    // `-G` puts the `-d` data into the URL's query string: no body, and the method stays
    // GET. A form is posted all the same, and with `--next` the options count per transfer,
    // which isn't followed here.
    let several = curl && a.has(&["-:", "--next"]);
    let get = curl && a.on(&["-G", "--get"], "--no-get") && !several;
    let data = a.has(CURL_DATA) && !get || curl && a.has(CURL_FORM);
    let method = if curl {
        if let Some(m) = method_word {
            m.text.to_uppercase()
        } else if data {
            "POST".into()
        } else if a.has(&["-T", "--upload-file"]) {
            "PUT".into()
        } else if a.has(&["-I", "--head"]) {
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
    let out_file: Option<&Word> = if curl {
        a.value(&["-o", "--output"])
    } else {
        a.value(&["-O", "--output-document"])
            .filter(|w| w.text != "-")
    };
    let remote_name = curl && a.has(&["-O", "--remote-name", "--remote-name-all"]);
    let wget_stdout = !curl
        && a.value(&["-O", "--output-document"])
            .is_some_and(|w| w.text == "-");
    let mut outputs = Vec::new();
    let phrase = if method == "GET" {
        if let Some(f) = out_file.filter(|f| f.text != "-" && f.text != "/dev/null") {
            outputs.push(cx.target(f));
            format!("download {short_url} to {}", f.text)
        } else if remote_name || (!curl && !wget_stdout) {
            let name = url
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("a file");
            let name = name.split('?').next().unwrap_or(name);
            outputs.push(cx.target(&Word {
                text: name.to_string(),
                dynamic: false,
                glob: false,
                span: cx.cmd.span,
            }));
            format!("download {short_url} to {name}")
        } else {
            outputs.push(Target::Stdout);
            format!("fetch {short_url}")
        }
    } else if method == "HEAD" {
        outputs.push(Target::Stdout);
        format!("fetch the headers of {short_url}")
    } else {
        outputs.push(Target::Stdout);
        let body = a
            .value(&["-d", "--data", "--data-raw", "--data-binary", "--json"])
            .map(|d| {
                if let Some(f) = d.text.strip_prefix('@') {
                    format!(" with the contents of {f}")
                } else {
                    String::new()
                }
            })
            .unwrap_or_default();
        format!("send a {method} request to {short_url}{body}")
    };
    let mut inputs = vec![Target::Url { url: url.clone() }];
    for d in a.values(&[
        "-d",
        "--data",
        "--data-binary",
        "-T",
        "--upload-file",
        "--post-file",
        "-F",
        "--form",
    ]) {
        if let Some(f) = d.text.strip_prefix('@') {
            inputs.push(cx.target(&Word {
                text: f.to_string(),
                dynamic: d.dynamic,
                glob: false,
                span: d.span,
            }));
        } else if cx.name == "wget" || d.text.contains('@') && d.text.contains('=') {
            // form fields `name=@file`
            if let Some((_, f)) = d.text.split_once("=@") {
                inputs.push(cx.target(&Word {
                    text: f.to_string(),
                    dynamic: d.dynamic,
                    glob: false,
                    span: d.span,
                }));
            }
        }
    }
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or(&url)
        .split('/')
        .next()
        .unwrap_or("")
        .to_string();
    let short = if method == "GET" {
        format!("fetch {host}")
    } else {
        format!("{method} {host}")
    };
    // A body or an upload counts as a change whatever the method (`-X GET -d x`), and so
    // does a method known only at runtime (`-X "$M"`).
    let body = if curl {
        data || a.has(&["-T", "--upload-file"])
    } else {
        a.has(&["--post-data", "--post-file", "--body-data", "--body-file"])
    };
    // Every method given has to be a reading one (`--next` starts another request).
    let reads = matches!(method.as_str(), "GET" | "HEAD")
        && a.values(if curl {
            &["-X", "--request"]
        } else {
            &["--method"]
        })
        .iter()
        .all(|m| !m.dynamic && matches!(m.text.to_uppercase().as_str(), "GET" | "HEAD"));
    // Options from a file (`-K`, wget's `--config` and `-e`) and commands for the FTP
    // server (`-Q`) can do anything.
    let hidden = if curl {
        a.has(&["-K", "--config", "-Q", "--quote"])
    } else {
        a.has(&["--config", "-e", "--execute"])
    };
    let category = if reads && !body && !hidden {
        Category::Fetch
    } else {
        Category::Send
    };
    op(category, &phrase, &short)
        .inputs(inputs)
        .outputs(outputs)
        .details(Details::Fetch { url, method })
}

/// The options that give curl a request body (and make the method POST), unless `-G`
/// moves it into the URL.
const CURL_DATA: &[&str] = &[
    "-d",
    "--data",
    "--data-raw",
    "--data-binary",
    "--data-urlencode",
    "--data-ascii",
    "--json",
];

/// A multipart form: posted with or without `-G`.
const CURL_FORM: &[&str] = &["-F", "--form", "--form-string"];

fn language(name: &str) -> &'static str {
    match name {
        "python" | "python3" => "Python",
        "ruby" => "Ruby",
        "perl" => "Perl",
        _ => "JavaScript",
    }
}

pub(super) fn run_code(cx: &Cx) -> Operation {
    let lang = language(cx.name);
    let lang_id = lang.to_lowercase();
    if let Some(e) = &cx.cmd.embedded {
        let n = line_count(&e.source);
        let phrase = if n == 1 && e.source.trim().chars().count() <= 60 {
            format!("run {lang}: {}", q(&e.source))
        } else {
            format!("run {lang} code ({})", plural(n, "line", "lines"))
        };
        return op(Category::RunCode, &phrase, &format!("run {lang}"))
            .inputs(Vec::new())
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
        return op(
            Category::RunCode,
            &format!("run the {lang} script {}{with}", cx.show(script)),
            &format!("run {}", script.text),
        )
        .inputs(vec![cx.target(script)])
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
