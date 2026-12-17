//! `playwright-cli` (`@playwright/cli`): browser automation from the terminal, one
//! command per action on a browser session. Options and arguments follow the tool's
//! `help.json` (`playwright-cli --help <command>`; which options take a value comes from
//! its `flags` table) and are read the way its minimist parser reads them: anywhere on
//! the line, `--x v` and `--x=v`, booleans that take a following `true` / `false`,
//! `--no-x`, and everything after `--` as arguments. An unknown command or option, or a
//! wrong number of arguments (the tool refuses them) leaves the command unknown.
//!
//! Navigating to a URL is `fetch`; reading the page (snapshot, console, requests,
//! storage) is `read`; saving a screenshot, PDF, snapshot or state file is `write`;
//! running JavaScript in the page is `run_code`, the code quoted, not parsed. Page
//! interactions go by what they conventionally do, as a GET is `fetch` and a POST
//! `send`: what triggers or confirms something on the site (a click, Enter, typing with
//! submit, an upload, a drag, accepting a dialog) is `send`; what only changes the page in
//! front of you (filling a field, selecting, checking, hovering, other keys, dismissing a
//! dialog) is `other`; what can't be placed is `send`. File names are resolved against
//! the working directory, as the tool does.

use super::search::attached_value;
use super::system::{help_op, version_op};
use super::{Cx, OpExt, list, may_split, op, q, shell_changes};
use crate::ir::{Category, Details, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    if cx.name != "playwright-cli" || cx.io.args_from_stdin {
        return None;
    }
    let line = Line::parse(cx.args)?;
    if line.version {
        return Some(version_op("playwright-cli"));
    }
    let command_word = line.positional.first().copied();
    let command = command_word
        .filter(|w| !w.dynamic && !may_split(w))
        .map(|w| w.text.as_str());
    let spec = command.and_then(spec);
    if line.help || command_word.is_none() {
        let name = match (command, spec) {
            (Some(c), Some(_)) => format!("playwright-cli {c}"),
            _ => "playwright-cli".to_string(),
        };
        return line.help.then(|| help_op(&name));
    }
    let (command, spec) = (command?, spec?);
    let args = &line.positional[1..];
    if args.len() < spec.min || args.len() > spec.max {
        return None;
    }
    let mut session = None;
    let mut values: Vec<(&str, &Word)> = Vec::new();
    let mut switches: Vec<(&str, bool)> = Vec::new();
    for (key, value) in &line.options {
        let key = key.as_str();
        match (key, value) {
            ("session", Value::Text(w)) => session = Some(w),
            ("json" | "raw", Value::On | Value::Off) => {}
            (k, Value::Text(w)) if spec.values.contains(&k) => values.push((k, w)),
            (k, Value::On) if spec.switches.contains(&k) => switches.push((k, true)),
            (k, Value::Off) if spec.switches.contains(&k) => switches.push((k, false)),
            // `--no-shell` is read as `shell` turned off.
            (k, Value::Off) => {
                let negated = spec
                    .switches
                    .iter()
                    .find(|s| s.strip_prefix("no-") == Some(k))?;
                switches.push((negated, true));
            }
            _ => return None,
        }
    }
    let p = Pw {
        cx,
        args,
        values,
        switches,
    };
    let mut o = p.describe(command)?;
    o.short = format!("playwright-cli {command}");
    if let Some(s) = session {
        let name = q(&s.text);
        o.phrase = if o.phrase.ends_with(BROWSER) {
            format!("{} session {name}", o.phrase)
        } else {
            format!("{}, in the browser session {name}", o.phrase)
        };
    }
    Some(o)
}

/// What a command takes: how many arguments, which options with a value, which
/// switches (`help.json`).
struct Spec {
    min: usize,
    max: usize,
    values: &'static [&'static str],
    switches: &'static [&'static str],
}

const fn s(min: usize, max: usize) -> Spec {
    Spec {
        min,
        max,
        values: &[],
        switches: &[],
    }
}

const fn v(
    min: usize,
    max: usize,
    values: &'static [&'static str],
    switches: &'static [&'static str],
) -> Spec {
    Spec {
        min,
        max,
        values,
        switches,
    }
}

fn spec(command: &str) -> Option<Spec> {
    Some(match command {
        "open" => v(
            0,
            1,
            &["browser", "config", "device", "idle-timeout", "profile"],
            &["headed", "mobile", "persistent"],
        ),
        "close"
        | "detach"
        | "close-all"
        | "kill-all"
        | "delete-data"
        | "dialog-dismiss"
        | "go-back"
        | "go-forward"
        | "reload"
        | "tab-list"
        | "cookie-clear"
        | "localstorage-list"
        | "localstorage-clear"
        | "sessionstorage-list"
        | "sessionstorage-clear"
        | "route-list"
        | "config-print"
        | "webmcp-list"
        | "tracing-start"
        | "tracing-stop"
        | "recording-start"
        | "recording-stop"
        | "video-stop" => match command {
            "detach" => v(0, 0, &[], &["close-tabs"]),
            _ => s(0, 0),
        },
        "goto"
        | "hover"
        | "check"
        | "uncheck"
        | "press"
        | "keydown"
        | "keyup"
        | "tab-select"
        | "state-load"
        | "cookie-get"
        | "cookie-delete"
        | "localstorage-get"
        | "localstorage-delete"
        | "sessionstorage-get"
        | "sessionstorage-delete"
        | "network-state-set"
        | "generate-locator"
        | "set-color-scheme"
        | "set-reduced-motion"
        | "set-forced-colors"
        | "set-contrast"
        | "set-media" => s(1, 1),
        "clear-color-scheme"
        | "clear-reduced-motion"
        | "clear-forced-colors"
        | "clear-contrast"
        | "clear-media" => s(0, 0),
        "type" => v(1, 1, &[], &["submit"]),
        "fill" => v(2, 2, &[], &["submit"]),
        "click" | "dblclick" => v(1, 2, &["modifiers"], &[]),
        "drag" | "select" | "resize" | "mousemove" | "mousewheel" | "localstorage-set"
        | "sessionstorage-set" => s(2, 2),
        "drop" => v(1, 1, &["path", "data"], &[]),
        "upload" => s(1, usize::MAX),
        "snapshot" => v(0, 1, &["filename", "depth"], &["boxes"]),
        "find" => v(0, 1, &["regex", "filename", "max-results"], &[]),
        "eval" => v(1, 2, &["filename", "format"], &[]),
        "console" => v(0, 1, &[], &["all", "clear"]),
        "dialog-accept" | "mousedown" | "mouseup" | "tab-close" | "state-save" | "unroute" => {
            s(0, 1)
        }
        "tab-new" => v(0, 1, &["isolated-context"], &[]),
        "run-code" => v(0, 1, &["filename"], &[]),
        "screenshot" => v(
            0,
            1,
            &["filename", "type"],
            &["full-page", "hires", "omit-background"],
        ),
        "pdf" => v(0, 0, &["filename"], &[]),
        "cookie-list" => v(0, 0, &["domain", "path"], &[]),
        "cookie-set" => v(
            2,
            2,
            &["domain", "path", "expires", "sameSite"],
            &["httpOnly", "secure"],
        ),
        "requests" => v(0, 0, &["filter"], &["static", "all", "clear"]),
        "request" => v(1, 1, &["filename"], &[]),
        "route" => v(
            1,
            1,
            &[
                "resource-type",
                "abort",
                "status",
                "body",
                "body-file",
                "content-type",
                "header",
                "remove-header",
                "allow-origin",
                "upstream",
            ],
            &[],
        ),
        "list" => v(0, 0, &[], &["all"]),
        "install" => v(0, 0, &["skills"], &["global"]),
        "install-browser" => v(
            0,
            1,
            &[],
            &[
                "with-deps",
                "dry-run",
                "list",
                "force",
                "only-shell",
                "no-shell",
            ],
        ),
        "video-start" => v(0, 1, &["size", "fps"], &["cursor"]),
        "highlight" => v(0, 1, &["style"], &["hide"]),
        "webmcp-call" => v(1, 1, &["params", "frame"], &[]),
        _ => return None,
    })
}

/// The options minimist treats as booleans in every command (`help.json`'s
/// `booleanOptions` and the client's own): they never take the next word as a value.
const BOOLEANS: &[&str] = &[
    "headed",
    "mobile",
    "persistent",
    "no-tab-group",
    "close-tabs",
    "submit",
    "boxes",
    "all",
    "clear",
    "full-page",
    "hires",
    "omit-background",
    "httpOnly",
    "secure",
    "static",
    "global",
    "with-deps",
    "dry-run",
    "list",
    "force",
    "only-shell",
    "no-shell",
    "cursor",
    "annotate",
    "kill",
    "hide",
    "g",
    "help",
    "json",
    "raw",
    "version",
];

#[derive(Debug, Clone)]
enum Value {
    On,
    Off,
    Text(Word),
}

/// The command line as playwright-cli's minimist reads it.
struct Line<'a> {
    positional: Vec<&'a Word>,
    options: Vec<(String, Value)>,
    help: bool,
    version: bool,
}

impl<'a> Line<'a> {
    /// `None` for shapes it reads in ways not worth following (short option clusters,
    /// a value option without its value, a boolean given `=value`, which it refuses).
    fn parse(words: &'a [Word]) -> Option<Self> {
        let mut line = Line {
            positional: Vec::new(),
            options: Vec::new(),
            help: false,
            version: false,
        };
        // minimist takes the next word as a value unless it is `-x…` or `--x…`.
        let option_like = |w: &Word| {
            let t = w.text.as_bytes();
            t.first() == Some(&b'-') && t.get(1).is_some_and(|c| *c != b'-')
                || t.starts_with(b"--") && t.get(2).is_some_and(|c| *c != b'-')
        };
        // Everything after the first `--` is an argument, also where an option would
        // take it as its value.
        let (words, rest) = match words
            .iter()
            .position(|w| w.text == "--" && !w.dynamic && !w.may_split())
        {
            Some(end) => (&words[..end], &words[end + 1..]),
            None => (words, &[][..]),
        };
        let mut i = 0;
        while let Some(w) = words.get(i) {
            i += 1;
            let t = w.text.as_str();
            let (key, inline) = if let Some(long) = t.strip_prefix("--").filter(|l| !l.is_empty()) {
                match long.split_once('=') {
                    Some((k, v)) => (k, Some(v)),
                    None => match long.strip_prefix("no-") {
                        Some(k) => {
                            if shell_changes(w, k) || may_split(w) {
                                return None;
                            }
                            match k {
                                "help" => line.help = false,
                                "version" => line.version = false,
                                _ => line.options.push((k.to_string(), Value::Off)),
                            }
                            continue;
                        }
                        None => (long, None),
                    },
                }
            } else if let Some(short) = t
                .strip_prefix('-')
                .filter(|r| r.starts_with(|c: char| c.is_ascii_alphabetic()))
            {
                match short {
                    "s" | "h" | "v" | "g" => (short, None),
                    _ => (&short[..1], Some(short.strip_prefix("s=")?)),
                }
            } else {
                line.positional.push(w);
                continue;
            };
            if shell_changes(w, key) || (inline.is_none() && may_split(w)) {
                return None;
            }
            let boolean = BOOLEANS.contains(&key);
            let value = match inline {
                Some(_) if boolean => return None,
                Some(text) => Value::Text(attached_value(w, text)?),
                None => match words.get(i) {
                    Some(n) if !boolean && !option_like(n) => {
                        if may_split(n) {
                            return None;
                        }
                        i += 1;
                        Value::Text(n.clone())
                    }
                    Some(n)
                        if !n.dynamic
                            && !n.may_split()
                            && matches!(n.text.as_str(), "true" | "false") =>
                    {
                        i += 1;
                        if n.text == "true" {
                            Value::On
                        } else {
                            Value::Off
                        }
                    }
                    // `-h` and `-v` take a value, but ask for help or the version
                    // whatever it is.
                    _ if boolean || matches!(key, "h" | "v") => Value::On,
                    _ => return None,
                },
            };
            let key = match key {
                "s" => "session",
                "g" => "global",
                k => k,
            };
            match key {
                "help" | "h" => line.help = !matches!(value, Value::Off),
                "version" | "v" => line.version = !matches!(value, Value::Off),
                _ => line.options.push((key.to_string(), value)),
            }
        }
        line.positional.extend(rest);
        Some(line)
    }
}

/// A command with its arguments and the options it was given.
struct Pw<'a> {
    cx: &'a Cx<'a>,
    args: &'a [&'a Word],
    values: Vec<(&'a str, &'a Word)>,
    switches: Vec<(&'a str, bool)>,
}

impl Pw<'_> {
    fn value(&self, name: &str) -> Option<&Word> {
        self.values
            .iter()
            .rev()
            .find(|(k, _)| *k == name)
            .map(|(_, w)| *w)
    }

    fn values(&self, name: &str) -> Vec<&Word> {
        self.values
            .iter()
            .filter(|(k, _)| *k == name)
            .map(|(_, w)| *w)
            .collect()
    }

    /// A switch, the last one given counts.
    fn on(&self, name: &str) -> bool {
        self.switches
            .iter()
            .rev()
            .find(|(k, _)| *k == name)
            .is_some_and(|(_, on)| *on)
    }

    fn arg(&self, i: usize) -> Option<&Word> {
        self.args.get(i).copied()
    }

    fn arg_q(&self, i: usize) -> String {
        self.arg(i).map_or_else(String::new, |w| q(&w.text))
    }

    /// The file of `--filename`, written: " to F" and its target.
    fn saved(&self, o: Operation, prep: &str) -> Operation {
        match self.value("filename") {
            Some(f) => {
                let mut o = o.outputs(vec![self.cx.target(f)]);
                o.phrase = format!("{}{prep}{}", o.phrase, self.cx.show(f));
                // Saving the result of code that ran is still running code.
                if o.category != Category::RunCode {
                    o.category = Category::Write;
                }
                o
            }
            None => o,
        }
    }

    fn describe(&self, command: &str) -> Option<Operation> {
        let cx = self.cx;
        let read = |p: String| op(Category::Read, &p, "").outputs(vec![Target::Stdout]);
        let other = |p: String| op(Category::Other, &p, "");
        let send = |p: String| op(Category::Send, &p, "");
        let delete = |p: String| op(Category::Delete, &p, "");
        let a0 = self.arg_q(0);
        let a1 = self.arg_q(1);
        let element = |i: usize| self.arg(i).map(|w| format!("the element {}", q(&w.text)));
        let page_or = |i: usize| match self.arg(i) {
            Some(w) => format!("the element {}", q(&w.text)),
            None => "the page".to_string(),
        };
        Some(match command {
            "open" => {
                let mut notes = Vec::new();
                if self.on("headed") {
                    notes.push("headed");
                }
                if self.on("persistent") || self.value("profile").is_some() {
                    notes.push("persistent profile");
                }
                let notes = if notes.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", notes.join(", "))
                };
                let mut inputs = Vec::new();
                let mut outputs = Vec::new();
                if let Some(c) = self.value("config") {
                    inputs.push(cx.target(c));
                }
                if let Some(p) = self.value("profile") {
                    inputs.push(cx.target(p));
                    outputs.push(cx.target(p));
                }
                let o = match self.arg(0).filter(|w| !w.text.starts_with("about:")) {
                    Some(url) => {
                        inputs.push(Target::Url {
                            url: url.text.clone(),
                        });
                        op(
                            Category::Fetch,
                            &format!("open {} in the browser{notes}", url.text),
                            "",
                        )
                    }
                    None => other(format!("open the browser{notes}")),
                };
                o.inputs(inputs).outputs(outputs)
            }
            "goto" => {
                let url = self.arg(0)?;
                op(Category::Fetch, &format!("go to {}", url.text), "").inputs(vec![Target::Url {
                    url: url.text.clone(),
                }])
            }
            "tab-new" => match self.arg(0).filter(|w| !w.text.starts_with("about:")) {
                Some(url) => op(
                    Category::Fetch,
                    &format!("open {} in a new tab", url.text),
                    "",
                )
                .inputs(vec![Target::Url {
                    url: url.text.clone(),
                }]),
                None => other("open a new tab".into()),
            },
            "reload" => op(Category::Fetch, "reload the page", ""),
            "go-back" => op(Category::Fetch, "go back to the previous page", ""),
            "go-forward" => op(Category::Fetch, "go forward to the next page", ""),
            "close" => other("close the browser".into()),
            "detach" => other("detach from the browser".into()),
            "close-all" => other("close all browser sessions".into()),
            "kill-all" => other("kill all browser sessions".into()),
            "delete-data" => delete("delete the data of the browser session".into()),
            "list" => {
                let where_ = if self.on("all") {
                    " of all workspaces"
                } else {
                    ""
                };
                read(format!("list the browser sessions{where_}"))
            }
            "resize" => other(format!(
                "resize the browser window to {}×{}",
                self.arg(0)?.text,
                self.arg(1)?.text
            )),
            "tab-list" => read("list the browser tabs".into()),
            "tab-select" => other(format!("switch to tab {}", self.arg(0)?.text)),
            "tab-close" => match self.arg(0) {
                Some(i) => other(format!("close tab {}", i.text)),
                None => other("close the current tab".into()),
            },
            "snapshot" => {
                let of = page_or(0);
                match self.value("filename") {
                    Some(_) => self.saved(
                        op(
                            Category::Write,
                            &format!("save the accessibility snapshot of {of}"),
                            "",
                        ),
                        " to ",
                    ),
                    None => read(format!("show the accessibility snapshot of {of}")),
                }
            }
            "find" => {
                let what = match (self.arg(0), self.value("regex")) {
                    (Some(t), None) => q(&t.text),
                    (None, Some(r)) => format!("the pattern {}", q(&r.text)),
                    _ => return None,
                };
                let o = op(Category::Search, &format!("search the page for {what}"), "");
                match self.value("filename") {
                    Some(_) => self.saved(o, ", saving the matches to "),
                    None => o.outputs(vec![Target::Stdout]),
                }
            }
            "console" => {
                if self.on("clear") {
                    other("clear the console messages of the page".into())
                } else {
                    let level = self.arg(0).map_or(String::new(), |l| {
                        format!(" (level {} and above)", q(&l.text))
                    });
                    read(format!("show the console messages of the page{level}"))
                }
            }
            "requests" => {
                if self.on("clear") {
                    other("clear the list of network requests".into())
                } else {
                    let matching = self
                        .value("filter")
                        .map_or(String::new(), |f| format!(" matching {}", q(&f.text)));
                    read(format!("list the network requests of the page{matching}"))
                }
            }
            "request" => {
                let o = read(format!("show the network request {}", self.arg(0)?.text));
                self.saved(o, ", saving it to ")
            }
            "route-list" => read("list the network routes".into()),
            "route" => {
                let verb = if self.value("abort").is_some() {
                    "block"
                } else {
                    "mock"
                };
                let inputs = self
                    .value("body-file")
                    .map(|f| vec![cx.target(f)])
                    .unwrap_or_default();
                other(format!("{verb} the requests matching {a0}")).inputs(inputs)
            }
            "unroute" => match self.arg(0) {
                Some(p) => other(format!("stop mocking the requests matching {}", q(&p.text))),
                None => other("stop mocking network requests".into()),
            },
            "network-state-set" => other(format!("set the browser network state to {a0}")),
            "cookie-list" => {
                let of = self
                    .value("domain")
                    .map_or(String::new(), |d| format!(" of {}", d.text));
                read(format!("list the cookies{of}"))
            }
            "cookie-get" => read(format!("show the cookie {a0}")),
            "cookie-set" => other(format!("set the cookie {a0} to {a1}")),
            "cookie-delete" => delete(format!("delete the cookie {a0}")),
            "cookie-clear" => delete("delete all cookies".into()),
            "localstorage-list" | "sessionstorage-list" => {
                read(format!("list the {} items", storage(command)))
            }
            "localstorage-get" | "sessionstorage-get" => {
                read(format!("show the {} item {a0}", storage(command)))
            }
            "localstorage-set" | "sessionstorage-set" => {
                other(format!("set the {} item {a0} to {a1}", storage(command)))
            }
            "localstorage-delete" | "sessionstorage-delete" => {
                delete(format!("delete the {} item {a0}", storage(command)))
            }
            "localstorage-clear" | "sessionstorage-clear" => {
                delete(format!("clear the {}", storage(command)))
            }
            "state-save" => {
                let o = op(Category::Write, "save the browser storage state", "");
                match self.arg(0) {
                    Some(f) => {
                        let mut o = o.outputs(vec![cx.target(f)]);
                        o.phrase = format!("{} to {}", o.phrase, cx.show(f));
                        o
                    }
                    None => o,
                }
            }
            "state-load" => {
                let f = self.arg(0)?;
                other(format!(
                    "load the browser storage state from {}",
                    cx.show(f)
                ))
                .inputs(vec![cx.target(f)])
            }
            "screenshot" => {
                let of = match self.arg(0) {
                    Some(t) => format!("the element {}", q(&t.text)),
                    None if self.on("full-page") => "the full page".to_string(),
                    None => "the page".to_string(),
                };
                self.saved(
                    op(Category::Write, &format!("save a screenshot of {of}"), ""),
                    " to ",
                )
            }
            "pdf" => self.saved(op(Category::Write, "save the page as a PDF", ""), " to "),
            "eval" => {
                let code = self.arg(0)?;
                let on = match self.arg(1) {
                    Some(t) => format!("on the element {}", q(&t.text)),
                    None => "in the page".to_string(),
                };
                let o = javascript(&format!("run JavaScript {on}"), &code.text);
                self.saved(o, ", saving the result to ")
            }
            "run-code" => match (self.arg(0), self.value("filename")) {
                (Some(code), None) => javascript("run Playwright code", &code.text),
                (None, Some(f)) => op(
                    Category::RunCode,
                    &format!("run the Playwright code in {}", cx.show(f)),
                    "",
                )
                .inputs(vec![cx.target(f)])
                .details(Details::Code {
                    language: "javascript".into(),
                    source: None,
                }),
                _ => return None,
            },
            "click" | "dblclick" => {
                let verb = if command == "click" {
                    "click"
                } else {
                    "double-click"
                };
                let mut notes = Vec::new();
                if let Some(b) = self.arg(1) {
                    notes.push(format!("{} button", b.text));
                }
                let mods: Vec<String> = self
                    .values("modifiers")
                    .iter()
                    .map(|w| q(&w.text))
                    .collect();
                if !mods.is_empty() {
                    notes.push(format!("holding {}", list(mods)));
                }
                let notes = if notes.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", notes.join(", "))
                };
                send(format!("{verb} {}{notes} {BROWSER}", element(0)?))
            }
            "fill" => {
                let (submit, o): (&str, fn(String) -> Operation) = if self.on("submit") {
                    (" and submit", send)
                } else {
                    ("", other)
                };
                o(format!("fill {} with {a1}{submit} {BROWSER}", element(0)?))
            }
            "type" => {
                if self.on("submit") {
                    send(format!("type {a0} and press Enter {BROWSER}"))
                } else {
                    other(format!("type {a0} {BROWSER}"))
                }
            }
            "press" | "keydown" | "keyup" => {
                let key = self.arg(0)?;
                let phrase = match command {
                    "press" => format!("press {a0} {BROWSER}"),
                    "keydown" => format!("press {a0} down {BROWSER}"),
                    _ => format!("release {a0} {BROWSER}"),
                };
                if submits(key) {
                    send(phrase)
                } else {
                    other(phrase)
                }
            }
            "select" => other(format!("select {a1} in {} {BROWSER}", element(0)?)),
            "check" => other(format!("check {} {BROWSER}", element(0)?)),
            "uncheck" => other(format!("uncheck {} {BROWSER}", element(0)?)),
            "drag" => send(format!("drag {} to {} {BROWSER}", element(0)?, element(1)?)),
            "drop" => {
                let paths = self.values("path");
                let data = self.values("data");
                let what = match (paths.is_empty(), data.is_empty()) {
                    (false, true) => list(paths.iter().map(|w| cx.show(w)).collect()),
                    (true, false) => "data".to_string(),
                    (false, false) => format!(
                        "{} and data",
                        list(paths.iter().map(|w| cx.show(w)).collect())
                    ),
                    (true, true) => return None,
                };
                send(format!("drop {what} onto {} {BROWSER}", element(0)?))
                    .inputs(paths.iter().map(|w| cx.target(w)).collect())
            }
            "upload" => {
                let files: Vec<String> = self.args.iter().map(|w| cx.show(w)).collect();
                send(format!("upload {} {BROWSER}", list(files)))
                    .inputs(self.args.iter().map(|w| cx.target(w)).collect())
            }
            "hover" => other(format!("hover over {} {BROWSER}", element(0)?)),
            "mousemove" => other(format!(
                "move the mouse to {}, {} {BROWSER}",
                self.arg(0)?.text,
                self.arg(1)?.text
            )),
            "mousewheel" => other(format!(
                "scroll the page by {}, {} {BROWSER}",
                self.arg(0)?.text,
                self.arg(1)?.text
            )),
            // Half a click, or the end of one: where it lands is not known.
            "mousedown" | "mouseup" => {
                let verb = if command == "mousedown" {
                    "press"
                } else {
                    "release"
                };
                let button = self.arg(0).map_or("the mouse button".to_string(), |b| {
                    format!("the {} mouse button", b.text)
                });
                send(format!("{verb} {button} {BROWSER}"))
            }
            "dialog-accept" => match self.arg(0) {
                Some(t) => send(format!("accept the dialog with {} {BROWSER}", q(&t.text))),
                None => send(format!("accept the dialog {BROWSER}")),
            },
            "dialog-dismiss" => other(format!("dismiss the dialog {BROWSER}")),
            "set-color-scheme" | "set-reduced-motion" | "set-forced-colors" | "set-contrast"
            | "set-media" => other(format!("emulate the {} {a0}", emulated(command))),
            "clear-color-scheme"
            | "clear-reduced-motion"
            | "clear-forced-colors"
            | "clear-contrast"
            | "clear-media" => other(format!("stop emulating the {}", emulated(command))),
            "generate-locator" => op(
                Category::Print,
                &format!("print a Playwright locator for {}", element(0)?),
                "",
            )
            .outputs(vec![Target::Stdout]),
            "highlight" => {
                if self.on("hide") {
                    other(format!("remove the highlight of {}", page_or(0)))
                } else {
                    other(format!("highlight {} in the page", element(0)?))
                }
            }
            "config-print" => op(
                Category::Print,
                "print the playwright-cli configuration",
                "",
            )
            .outputs(vec![Target::Stdout]),
            "webmcp-list" => read("list the WebMCP tools of the page".into()),
            "webmcp-call" => send(format!("call the WebMCP tool {a0} of the page")),
            "install" => {
                let what = if self.value("skills").is_some() {
                    "install the playwright-cli skills"
                } else {
                    "set up the playwright-cli workspace"
                };
                op(Category::Write, what, "")
            }
            "install-browser" => {
                let what = match self.arg(0) {
                    Some(b) => format!("the browser {}", q(&b.text)),
                    None => "the browsers".to_string(),
                };
                if self.on("list") {
                    read("list the installed browsers".into())
                } else if self.on("dry-run") {
                    other(format!("check what installing {what} would do"))
                } else {
                    op(Category::Fetch, &format!("install {what}"), "")
                }
            }
            "tracing-start" => other("start recording a trace".into()),
            "tracing-stop" => op(Category::Write, "stop recording the trace and save it", ""),
            "recording-start" => other("start recording user actions".into()),
            "recording-stop" => op(
                Category::Print,
                "stop recording user actions and print them as Playwright code",
                "",
            )
            .outputs(vec![Target::Stdout]),
            "video-start" => match self.arg(0) {
                Some(f) => op(
                    Category::Write,
                    &format!("start recording a video to {}", cx.show(f)),
                    "",
                )
                .outputs(vec![cx.target(f)]),
                None => other("start recording a video".into()),
            },
            "video-stop" => op(Category::Write, "stop recording the video and save it", ""),
            _ => return None,
        })
    }
}

/// Where a page interaction happens; with a session, "in the browser session `x`".
const BROWSER: &str = "in the browser";

/// Whether pressing a key conventionally submits: Enter, alone or in a combination
/// (`Control+Enter`), or a key only known at runtime.
fn submits(key: &Word) -> bool {
    key.dynamic
        || key.text.contains('$')
        || key
            .text
            .split('+')
            .any(|k| k.eq_ignore_ascii_case("enter") || k.eq_ignore_ascii_case("numpadenter"))
}

/// "run JavaScript in the page: `code`", or the number of lines of longer code.
fn javascript(what: &str, code: &str) -> Operation {
    let n = super::line_count(code);
    let phrase = if n == 1 && code.trim().chars().count() <= 60 {
        format!("{what}: {}", q(code))
    } else {
        format!("{what} ({})", super::plural(n, "line", "lines"))
    };
    op(Category::RunCode, &phrase, "").details(Details::Code {
        language: "javascript".into(),
        source: Some(code.to_string()),
    })
}

fn storage(command: &str) -> &'static str {
    if command.starts_with("local") {
        "local storage"
    } else {
        "session storage"
    }
}

fn emulated(command: &str) -> &'static str {
    match command.split_once('-').map_or(command, |(_, rest)| rest) {
        "color-scheme" => "color scheme",
        "reduced-motion" => "reduced motion preference",
        "forced-colors" => "forced colors mode",
        "contrast" => "contrast preference",
        _ => "media type",
    }
}
