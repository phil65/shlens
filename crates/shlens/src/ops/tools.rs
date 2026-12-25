//! Project tools: copier (project templates), docs builders (mkdocs, mknodes /
//! mkdocs-mknodes, zensical), tombi (TOML), deptry and knip (unused dependencies and
//! code), esbuild, dpkg-deb, tsx, poppler (pdfinfo, pdftotext, pdftoppm) and rustfmt.
//! maturin is with the Python tools (`dev/pycheck.rs`), rustc with the Rust tools
//! (`dev/rustup.rs`). Option tables follow each tool's `--help`; an
//! option not in the table, or a wrong number of operands, leaves the command unknown.

use super::dev::{format, lint};
use super::search::{attached_value, next_value};
use super::system::{help_op, version_op};
use super::{Cx, OpExt, list, may_split, op, q, shell_changes};
use crate::ir::{Category, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    let tool = Tool::of(cx.name)?;
    // A help flag counts only as an option among the options (`mkdocs gh-deploy -m
    // --help` deploys with that message): first on the line here, elsewhere where the
    // handler's own option table reads it as one. esbuild's values always follow `=`.
    let help = tool.help_flags();
    let first_is_help = cx
        .args
        .first()
        .is_some_and(|w| !w.dynamic && !may_split(w) && help.contains(&w.text.as_str()));
    let esbuild_help = matches!(tool, Tool::Esbuild)
        && cx
            .args
            .iter()
            .take_while(|w| w.text != "--" || w.dynamic || may_split(w))
            .any(|w| !w.dynamic && !may_split(w) && help.contains(&w.text.as_str()));
    if first_is_help || esbuild_help {
        return Some(help_op(cx.name));
    }
    if let [w] = cx.args
        && !w.dynamic
        && !may_split(w)
        && tool.version_flags().contains(&w.text.as_str())
    {
        return Some(version_op(cx.name));
    }
    match tool {
        Tool::Copier => copier(cx, help),
        Tool::Mkdocs => mkdocs(cx, help),
        Tool::Mknodes => mknodes(cx, help),
        Tool::Zensical => zensical(cx, help),
        Tool::Tombi => tombi(cx, help),
        Tool::Deptry => deptry(cx, help),
        Tool::Knip => knip(cx, help),
        Tool::Esbuild => esbuild(cx),
        Tool::DpkgDeb => dpkg_deb(cx, help),
        Tool::Tsx => tsx(cx),
        Tool::Pdfinfo | Tool::Pdftotext | Tool::Pdftoppm => poppler(cx, tool, help),
        Tool::Rustfmt => rustfmt(cx, help),
    }
}

#[derive(Clone, Copy)]
enum Tool {
    Copier,
    Mkdocs,
    Mknodes,
    Zensical,
    Tombi,
    Deptry,
    Knip,
    Esbuild,
    DpkgDeb,
    Tsx,
    Pdfinfo,
    Pdftotext,
    Pdftoppm,
    Rustfmt,
}

impl Tool {
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "copier" => Self::Copier,
            "mkdocs" => Self::Mkdocs,
            "mknodes" | "mkdocs-mknodes" => Self::Mknodes,
            "zensical" => Self::Zensical,
            "tombi" => Self::Tombi,
            "deptry" => Self::Deptry,
            "knip" => Self::Knip,
            "esbuild" => Self::Esbuild,
            "dpkg-deb" => Self::DpkgDeb,
            "tsx" => Self::Tsx,
            "pdfinfo" => Self::Pdfinfo,
            "pdftotext" => Self::Pdftotext,
            "pdftoppm" => Self::Pdftoppm,
            "rustfmt" => Self::Rustfmt,
            _ => return None,
        })
    }

    fn help_flags(self) -> &'static [&'static str] {
        match self {
            Self::Copier | Self::Mkdocs | Self::Tombi | Self::Knip | Self::Esbuild => {
                &["--help", "-h"]
            }
            Self::DpkgDeb => &["--help", "-?"],
            Self::Pdfinfo | Self::Pdftotext | Self::Pdftoppm => &["-h", "-help", "--help", "-?"],
            Self::Rustfmt => &["--help", "-h"],
            // `-h` is the script's after its name; before it, tsx's.
            Self::Tsx => &[],
            Self::Mknodes | Self::Zensical | Self::Deptry => &["--help"],
        }
    }

    fn version_flags(self) -> &'static [&'static str] {
        match self {
            Self::Copier | Self::Tsx => &["--version", "-v"],
            Self::Mkdocs | Self::Tombi | Self::Knip => &["--version", "-V"],
            Self::Zensical | Self::Deptry | Self::Esbuild | Self::DpkgDeb => &["--version"],
            Self::Mknodes => &[],
            Self::Pdfinfo | Self::Pdftotext | Self::Pdftoppm => &["-v"],
            Self::Rustfmt => &["--version", "-V"],
        }
    }

    fn subcommands(self) -> &'static [&'static str] {
        match self {
            Self::Copier => &["copy", "update", "recopy", "check-update"],
            Self::Mkdocs => &["build", "serve", "gh-deploy", "new", "get-deps"],
            Self::Mknodes => &["build", "serve", "generate", "render", "render-folder"],
            Self::Zensical => &["build", "serve", "new"],
            Self::Tombi => &["format", "lint", "lsp", "cache", "completion"],
            _ => &[],
        }
    }
}

/// Options and operands, the way click, plumbum and getopt read them: `--x=v`, `--x v`,
/// `-x v`, `-xv`, clusters of switches (`-qv`), a whole word for multi-letter short
/// options (`-ddg`), and everything after `--` as operands. `None` for an option not in
/// `values` or `switches`, or a value option without its value.
struct Opts<'a> {
    flags: Vec<(&'static str, Option<Word>)>,
    operands: Vec<&'a Word>,
    /// A help flag of the tool among the options (not as an option's value).
    help: bool,
}

/// "show the help of `mkdocs build`": the tool and the subcommand it was given.
fn help_of(cx: &Cx) -> Operation {
    let sub = Tool::of(cx.name)
        .zip(cx.args.first())
        .filter(|(t, w)| t.subcommands().contains(&w.text.as_str()))
        .map(|(_, w)| w.text.as_str());
    match sub {
        Some(s) => help_op(&format!("{} {s}", cx.name)),
        None => help_op(cx.name),
    }
}

/// The words that ask a tool for help.
type Help = &'static [&'static str];

impl<'a> Opts<'a> {
    fn parse(
        help: Help,
        words: &'a [Word],
        values: &[&'static str],
        switches: &[&'static str],
    ) -> Option<Self> {
        let find = |name: &str, table: &[&'static str]| table.iter().copied().find(|t| *t == name);
        let mut o = Opts {
            flags: Vec::new(),
            operands: Vec::new(),
            help: false,
        };
        let mut i = 0;
        while let Some(w) = words.get(i) {
            i += 1;
            let t = w.text.as_str();
            if t == "--" && !w.dynamic && !may_split(w) {
                o.operands.extend(&words[i..]);
                break;
            }
            if t == "-" || !t.starts_with('-') {
                o.operands.push(w);
                continue;
            }
            if !w.dynamic && !may_split(w) && help.contains(&t) {
                o.help = true;
                continue;
            }
            if t.starts_with("--") {
                let (name, inline) = match t.split_once('=') {
                    Some((n, v)) => (n, Some(v)),
                    None => (t, None),
                };
                if shell_changes(w, &name[2..]) || (inline.is_none() && may_split(w)) {
                    return None;
                }
                if let Some(v) = find(name, values) {
                    let value = match inline {
                        Some(text) => attached_value(w, text)?,
                        None => next_value(words, &mut i)?.clone(),
                    };
                    o.flags.push((v, Some(value)));
                } else {
                    let s = find(name, switches)?;
                    if inline.is_some() {
                        return None;
                    }
                    o.flags.push((s, None));
                }
                continue;
            }
            // A multi-letter short option as a whole (`-ddg`).
            if t.len() > 2 && !shell_changes(w, &t[1..]) && !may_split(w) {
                if let Some(v) = find(t, values) {
                    o.flags.push((v, Some(next_value(words, &mut i)?.clone())));
                    continue;
                }
                if let Some(s) = find(t, switches) {
                    o.flags.push((s, None));
                    continue;
                }
            }
            let chars: Vec<char> = t[1..].chars().collect();
            for (j, c) in chars.iter().enumerate() {
                if shell_changes(w, &c.to_string()) {
                    return None;
                }
                let flag = format!("-{c}");
                if let Some(v) = find(&flag, values) {
                    let rest: String = chars[j + 1..].iter().collect();
                    // `-d=site`: click and getopt keep the `=` (the folder `=site`),
                    // plumbum may not: left unknown.
                    if rest.starts_with('=') {
                        return None;
                    }
                    let value = if rest.is_empty() {
                        next_value(words, &mut i)?.clone()
                    } else {
                        attached_value(w, &rest)?
                    };
                    o.flags.push((v, Some(value)));
                    break;
                }
                if may_split(w) {
                    return None;
                }
                o.flags.push((find(&flag, switches)?, None));
            }
        }
        Some(o)
    }

    fn has(&self, names: &[&str]) -> bool {
        self.flags.iter().any(|(f, _)| names.contains(f))
    }

    fn value(&self, names: &[&str]) -> Option<&Word> {
        self.flags
            .iter()
            .rev()
            .find(|(f, _)| names.contains(f))
            .and_then(|(_, v)| v.as_ref())
    }

    fn values(&self, names: &[&str]) -> Vec<&Word> {
        self.flags
            .iter()
            .filter(|(f, _)| names.contains(f))
            .filter_map(|(_, v)| v.as_ref())
            .collect()
    }
}

/// `" (a, b)"`, or nothing.
fn notes(notes: &[String]) -> String {
    if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    }
}

// ------------------------------------------------------------------ copier

const COPIER_COMMON_VALUE: &[&str] = &[
    "-a",
    "--answers-file",
    "--ask",
    "-d",
    "--data",
    "--data-file",
    "-r",
    "--vcs-ref",
    "-s",
    "--skip",
    "-x",
    "--exclude",
];

const COPIER_COMMON_SWITCHES: &[&str] = &[
    "-T",
    "--skip-tasks",
    "--UNSAFE",
    "--trust",
    "-g",
    "--prereleases",
    "-l",
    "--defaults",
    "-n",
    "--pretend",
    "-q",
    "--quiet",
];

/// A template given as a remote (`gh:org/repo`, a git URL) rather than a folder.
fn is_remote(t: &str) -> bool {
    t.contains("://") || t.starts_with("gh:") || t.starts_with("gl:") || t.starts_with("git@")
}

/// `copier copy SRC DEST`, `copier update [DEST]`, `copier recopy [DEST]`: they render a
/// template into DEST. A trusted template (`--trust`) runs its own code (tasks,
/// migrations, Jinja extensions); `--pretend` changes nothing.
fn copier(cx: &Cx, h: Help) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let sub = cx.args.first()?.text.as_str();
    let (values, switches): (Vec<&'static str>, Vec<&'static str>) = match sub {
        "copy" => (
            COPIER_COMMON_VALUE.to_vec(),
            COPIER_COMMON_SWITCHES
                .iter()
                .copied()
                .chain(["-C", "--no-cleanup", "-f", "--force", "-w", "--overwrite"])
                .collect(),
        ),
        "update" => (
            COPIER_COMMON_VALUE
                .iter()
                .copied()
                .chain(["-c", "--context-lines", "-o", "--conflict"])
                .collect(),
            COPIER_COMMON_SWITCHES
                .iter()
                .copied()
                .chain(["-A", "--skip-answered", "-f"])
                .collect(),
        ),
        "recopy" => (
            COPIER_COMMON_VALUE.to_vec(),
            COPIER_COMMON_SWITCHES
                .iter()
                .copied()
                .chain([
                    "-A",
                    "--skip-answered",
                    "-f",
                    "--force",
                    "-w",
                    "--overwrite",
                ])
                .collect(),
        ),
        _ => return None,
    };
    let o = Opts::parse(h, &cx.args[1..], &values, &switches)?;
    if o.help {
        return Some(help_of(cx));
    }
    let mut inputs: Vec<Target> = o
        .values(&["--data-file"])
        .iter()
        .map(|w| cx.target(w))
        .collect();
    if o.operands.iter().any(|w| may_split(w)) {
        return None;
    }
    let (phrase, dest) = match (sub, o.operands.as_slice()) {
        ("copy", [src, dest]) => {
            inputs.insert(
                0,
                if is_remote(&src.text) {
                    Target::Url {
                        url: src.text.clone(),
                    }
                } else {
                    cx.target(src)
                },
            );
            (
                format!(
                    "render the template {} into {}",
                    cx.show(src),
                    cx.show(dest)
                ),
                Some(*dest),
            )
        }
        ("update", [dest]) => (
            format!("update {} from its template", cx.show(dest)),
            Some(*dest),
        ),
        ("update", []) => (format!("update {} from its template", cx.here()), None),
        ("recopy", [dest]) => (
            format!("render {} again from its template", cx.show(dest)),
            Some(*dest),
        ),
        ("recopy", []) => (
            format!("render {} again from its template", cx.here()),
            None,
        ),
        _ => return None,
    };
    let short = format!("copier {sub}");
    // A trusted template's Jinja extensions run while rendering, also in a dry run.
    let trusted = o.has(&["--trust", "--UNSAFE"]);
    if o.has(&["-n", "--pretend"]) {
        let (verb, rest) = phrase.split_once(' ').unwrap_or((&phrase, ""));
        let gerund = match verb {
            "render" => "rendering",
            _ => "updating",
        };
        let check = format!("check what {gerund} {rest} would do");
        let (category, check) = if trusted {
            (Category::RunCode, format!("{check}, trusting its code"))
        } else {
            (Category::Other, check)
        };
        return Some(op(category, &check, &short).inputs(inputs));
    }
    let outputs: Vec<Target> = dest.map(|d| cx.target(d)).into_iter().collect();
    let (category, phrase) = if trusted {
        (Category::RunCode, format!("{phrase}, trusting its code"))
    } else if sub == "copy" {
        (Category::Write, phrase)
    } else {
        (Category::Edit, phrase)
    };
    Some(
        op(category, &phrase, &short)
            .inputs(inputs)
            .outputs(outputs),
    )
}

// ------------------------------------------------------------------ docs builders

const MKDOCS_COMMON_VALUE: &[&str] = &["-f", "--config-file", "-t", "--theme"];
const MKDOCS_COMMON_SWITCHES: &[&str] = &[
    "-s",
    "--strict",
    "--no-strict",
    "--use-directory-urls",
    "--no-directory-urls",
    "-q",
    "--quiet",
    "-v",
    "--verbose",
];

/// `mkdocs build|serve|gh-deploy|new` (`mkdocs SUB --help`). The site folder of `-d` is
/// resolved against the folder of the config, so it is a target only without `-f`.
fn mkdocs(cx: &Cx, h: Help) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let sub = cx.args.first()?.text.as_str();
    let rest = &cx.args[1..];
    let short = format!("mkdocs {sub}");
    let opts = |values: &[&'static str], switches: &[&'static str]| {
        let v: Vec<&'static str> = MKDOCS_COMMON_VALUE.iter().chain(values).copied().collect();
        let s: Vec<&'static str> = MKDOCS_COMMON_SWITCHES
            .iter()
            .chain(switches)
            .copied()
            .collect();
        Opts::parse(h, rest, &v, &s).filter(|o| o.operands.is_empty())
    };
    let config = |o: &Opts| o.value(&["-f", "--config-file"]).cloned();
    let strict = |o: &Opts| {
        let on = o
            .flags
            .iter()
            .rev()
            .find(|(f, _)| matches!(*f, "-s" | "--strict" | "--no-strict"))
            .is_some_and(|(f, _)| *f != "--no-strict");
        if on {
            vec!["strict".to_string()]
        } else {
            Vec::new()
        }
    };
    let config_inputs = |c: &Option<Word>| -> Vec<Target> {
        c.iter()
            .filter(|w| w.text != "-")
            .map(|w| cx.target(w))
            .collect()
    };
    Some(match sub {
        "build" | "gh-deploy" => {
            let switches: &[&'static str] = &["-c", "--clean", "--dirty"];
            let o = if sub == "build" {
                opts(&["-d", "--site-dir"], switches)?
            } else {
                opts(
                    &[
                        "-d",
                        "--site-dir",
                        "-m",
                        "--message",
                        "-b",
                        "--remote-branch",
                        "-r",
                        "--remote-name",
                    ],
                    &[
                        "-c",
                        "--clean",
                        "--dirty",
                        "--force",
                        "--no-history",
                        "--ignore-version",
                        "--shell",
                    ],
                )?
            };
            if o.help {
                return Some(help_of(cx));
            }
            let c = config(&o);
            let of = c
                .as_ref()
                .map_or(String::new(), |w| format!(" of {}", cx.show(w)));
            let site = o.value(&["-d", "--site-dir"]);
            // The last of `--clean` (the default) and `--dirty` counts.
            let empties = o
                .flags
                .iter()
                .rev()
                .find(|(f, _)| matches!(*f, "-c" | "--clean" | "--dirty"))
                .is_none_or(|(f, _)| *f != "--dirty");
            let outputs = match (site, &c) {
                (Some(d), None) if empties => vec![cx.target(d), cx.emptied(d)],
                (Some(d), None) => vec![cx.target(d)],
                _ => Vec::new(),
            };
            let mut into = site.map_or(String::new(), |d| format!(" into {}", cx.show(d)));
            let mut n = strict(&o);
            // `gh-deploy` builds first, into the same folder.
            if empties && sub == "gh-deploy" {
                into.push_str(" (emptied first)");
            } else if empties {
                n.push("emptied first".into());
            }
            if sub == "gh-deploy" {
                if o.has(&["--force"]) {
                    n.push("force".into());
                }
                return Some(
                    op(
                        Category::Send,
                        &format!(
                            "build the MkDocs site{of}{into} and push it to GitHub Pages{}",
                            notes(&n)
                        ),
                        &short,
                    )
                    .inputs(config_inputs(&c))
                    .outputs(outputs),
                );
            }
            op(
                Category::Write,
                &format!("build the MkDocs site{of}{into}{}", notes(&n)),
                &short,
            )
            .inputs(config_inputs(&c))
            .outputs(outputs)
        }
        "serve" => {
            let o = opts(
                &["-a", "--dev-addr", "-w", "--watch"],
                &[
                    "-o",
                    "--open",
                    "--no-livereload",
                    "--livereload",
                    "--dirty",
                    "-c",
                    "--clean",
                    "--watch-theme",
                ],
            )?;
            if o.help {
                return Some(help_of(cx));
            }
            let at = o
                .value(&["-a", "--dev-addr"])
                .map_or(String::new(), |a| format!(" at {}", a.text));
            op(
                Category::RunCode,
                &format!("start the MkDocs development server{at}"),
                &short,
            )
            .inputs(config_inputs(&config(&o)))
        }
        "new" => {
            let o = Opts::parse(h, rest, &[], &["-q", "--quiet", "-v", "--verbose"])?;
            if o.help {
                return Some(help_of(cx));
            }
            let [dir] = o.operands[..] else { return None };
            if may_split(dir) {
                return None;
            }
            op(
                Category::Write,
                &format!("create a MkDocs project in {}", cx.show(dir)),
                &short,
            )
            .outputs(vec![cx.target(dir)])
        }
        _ => return None,
    })
}

/// `mknodes build|generate|serve` (also the former `mkdocs-mknodes`), from `mknodes SUB
/// --help` (mknodes 4).
fn mknodes(cx: &Cx, h: Help) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let sub = cx.args.first()?.text.as_str();
    let short = format!("{} {sub}", cx.name);
    const VALUE: &[&str] = &[
        "-r",
        "--repo-url",
        "-b",
        "--build-fn",
        "-c",
        "--clone-depth",
        "-p",
        "--config-path",
        "-e",
        "--engine",
        "--flavor",
        "--jinja-engine",
    ];
    const SWITCHES: &[&str] = &[
        "--offline",
        "--refresh-inputs",
        "-v",
        "--verbose",
        "-q",
        "--quiet",
    ];
    let (values, switches): (Vec<&'static str>, Vec<&'static str>) = match sub {
        "build" => (
            VALUE.iter().copied().chain(["-d", "--site-dir"]).collect(),
            SWITCHES.iter().copied().chain(["-s", "--strict"]).collect(),
        ),
        "generate" => (
            VALUE.iter().copied().chain(["--generated-dir"]).collect(),
            SWITCHES
                .iter()
                .copied()
                .chain(["-w", "--watch", "-s", "--strict"])
                .collect(),
        ),
        "serve" => (VALUE.to_vec(), SWITCHES.to_vec()),
        _ => return None,
    };
    let o = Opts::parse(h, &cx.args[1..], &values, &switches)?;
    if o.help {
        return Some(help_of(cx));
    }
    if !o.operands.is_empty() {
        return None;
    }
    let of = o
        .value(&["-r", "--repo-url"])
        .map_or(String::new(), |r| format!(" of {}", r.text));
    let mut n = Vec::new();
    if let Some(e) = o.value(&["-e", "--engine"]) {
        n.push(format!("engine {}", q(&e.text)));
    }
    if o.has(&["-s", "--strict"]) {
        n.push("strict".into());
    }
    let inputs: Vec<Target> = o
        .value(&["-p", "--config-path"])
        .map(|c| cx.target(c))
        .into_iter()
        .collect();
    let folder = |names: &[&str]| -> (String, Vec<Target>) {
        match o.value(names) {
            Some(d) => (format!(" into {}", cx.show(d)), vec![cx.target(d)]),
            None => (String::new(), Vec::new()),
        }
    };
    Some(match sub {
        "build" => {
            let (into, outputs) = folder(&["-d", "--site-dir"]);
            op(
                Category::Write,
                &format!("build the MkNodes site{of}{into}{}", notes(&n)),
                &short,
            )
            .inputs(inputs)
            .outputs(outputs)
        }
        "generate" => {
            let (into, outputs) = folder(&["--generated-dir"]);
            let watch = if o.has(&["-w", "--watch"]) {
                ", regenerating them on changes"
            } else {
                ""
            };
            op(
                Category::Write,
                &format!("generate the MkNodes pages{of}{into}{}{watch}", notes(&n)),
                &short,
            )
            .inputs(inputs)
            .outputs(outputs)
        }
        _ => op(
            Category::RunCode,
            &format!("start the MkNodes development server{of}"),
            &short,
        )
        .inputs(inputs),
    })
}

/// `zensical build|serve|new` (`zensical SUB --help`).
fn zensical(cx: &Cx, h: Help) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let sub = cx.args.first()?.text.as_str();
    let short = format!("zensical {sub}");
    let rest = &cx.args[1..];
    let config_inputs = |o: &Opts| -> Vec<Target> {
        o.value(&["-f", "--config-file"])
            .map(|c| cx.target(c))
            .into_iter()
            .collect()
    };
    Some(match sub {
        "build" => {
            let o = Opts::parse(
                h,
                rest,
                &["-f", "--config-file"],
                &["-c", "--clean", "-s", "--strict"],
            )?;
            if o.help {
                return Some(help_of(cx));
            }
            if !o.operands.is_empty() {
                return None;
            }
            let n: Vec<String> = if o.has(&["-s", "--strict"]) {
                vec!["strict".into()]
            } else {
                Vec::new()
            };
            op(
                Category::Write,
                &format!("build the Zensical site{}", notes(&n)),
                &short,
            )
            .inputs(config_inputs(&o))
        }
        "serve" => {
            let o = Opts::parse(
                h,
                rest,
                &[
                    "-f",
                    "--config-file",
                    "-a",
                    "--dev-addr",
                    "--external-origin",
                ],
                &["-o", "--open", "-s", "--strict"],
            )?;
            if o.help {
                return Some(help_of(cx));
            }
            if !o.operands.is_empty() {
                return None;
            }
            let at = o
                .value(&["-a", "--dev-addr"])
                .map_or(String::new(), |a| format!(" at {}", a.text));
            op(
                Category::RunCode,
                &format!("start the Zensical development server{at}"),
                &short,
            )
            .inputs(config_inputs(&o))
        }
        "new" => {
            let o = Opts::parse(h, rest, &[], &[])?;
            if o.help {
                return Some(help_of(cx));
            }
            match o.operands[..] {
                [dir] => {
                    if may_split(dir) {
                        return None;
                    }
                    op(
                        Category::Write,
                        &format!("create a Zensical project in {}", cx.show(dir)),
                        &short,
                    )
                    .outputs(vec![cx.target(dir)])
                }
                [] => op(
                    Category::Write,
                    &format!("create a Zensical project in {}", cx.here()),
                    &short,
                ),
                _ => return None,
            }
        }
        _ => return None,
    })
}

// ------------------------------------------------------------------ checkers

/// `tombi format|lint [FILES]` (`tombi SUB --help`, tombi 1.12). `format --diff` without
/// `--check` is left unknown (its help doesn't say whether it still writes).
fn tombi(cx: &Cx, h: Help) -> Option<Operation> {
    const GLOBAL: &[&str] = &["-v", "--verbose", "-q", "--quiet"];
    let sub = cx.args.first()?.text.as_str();
    const VALUE: &[&str] = &["--stdin-filename", "--diagnostics-format", "--cache-ttl"];
    const SWITCHES: &[&str] = &["--error-on-warnings", "--offline", "--no-cache"];
    let switches: Vec<&'static str> = match sub {
        "format" => SWITCHES
            .iter()
            .chain(GLOBAL)
            .copied()
            .chain(["--check", "--diff"])
            .collect(),
        "lint" => SWITCHES.iter().chain(GLOBAL).copied().collect(),
        _ => return None,
    };
    let o = Opts::parse(h, &cx.args[1..], VALUE, &switches)?;
    if o.help {
        return Some(help_of(cx));
    }
    // `-` alone: the standard input, printed formatted (or checked, or linted).
    if let [w] = o.operands.as_slice()
        && w.text == "-"
    {
        let check = o.has(&["--check"]);
        let (category, phrase, outputs) = match sub {
            "format" if check => (
                Category::Other,
                "check the formatting of the input with tombi",
                Vec::new(),
            ),
            "format" if o.has(&["--diff"]) => return None,
            "format" => (
                Category::Transform,
                "format the input with tombi",
                vec![Target::Stdout],
            ),
            _ => (Category::Other, "lint the input with tombi", Vec::new()),
        };
        return Some(
            op(category, phrase, &format!("tombi {sub}"))
                .inputs(vec![cx.stdin_target()])
                .outputs(outputs),
        );
    }
    let files: Vec<&Word> = o.operands.clone();
    if files.iter().any(|w| w.text == "-" && !w.dynamic) {
        return None;
    }
    let mut result = if sub == "format" {
        let check = o.has(&["--check"]);
        if o.has(&["--diff"]) && !check {
            return None;
        }
        format(cx, "tombi", &files, check)
    } else {
        lint(cx, "tombi", &files, false)
    };
    result.short = format!("tombi {sub}");
    Some(result)
}

/// `deptry ROOT…`: checks the imports of the code against the declared dependencies.
fn deptry(cx: &Cx, h: Help) -> Option<Operation> {
    let o = Opts::parse(
        h,
        cx.args,
        &[
            "--config",
            "-i",
            "--ignore",
            "-pri",
            "--per-rule-ignores",
            "-e",
            "--exclude",
            "-ee",
            "--extend-exclude",
            "-rf",
            "--requirements-files",
            "-rfd",
            "--requirements-files-dev",
            "-kf",
            "--known-first-party",
            "-o",
            "--json-output",
            "-gwe",
            "--github-warning-errors",
            "-pmnm",
            "--package-module-name-map",
            "-oddg",
            "--optional-dependencies-dev-groups",
            "-ddg",
            "--pep621-dev-dependency-groups",
            "-nddg",
            "--non-dev-dependency-groups",
        ],
        &[
            "-v",
            "--verbose",
            "--no-ansi",
            "-nb",
            "--ignore-notebooks",
            "-go",
            "--github-output",
            "--experimental-namespace-package",
        ],
    )?;
    if o.help {
        return Some(help_of(cx));
    }
    if o.operands.is_empty() {
        return None;
    }
    let roots = list(o.operands.iter().map(|w| cx.show(w)).collect());
    let mut inputs = cx.targets(&o.operands);
    inputs.extend(o.value(&["--config"]).map(|c| cx.target(c)));
    let (to, outputs, category) = match o.value(&["-o", "--json-output"]) {
        Some(f) => (
            format!(", writing the report to {}", cx.show(f)),
            vec![cx.target(f)],
            Category::Write,
        ),
        None => (String::new(), Vec::new(), Category::Other),
    };
    Some(
        op(
            category,
            &format!("check the dependencies of {roots} with deptry{to}"),
            "check dependencies",
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

/// `knip`: unused files, dependencies and exports of a JavaScript project; `--fix`
/// changes the code, `--allow-remove-files` also deletes files.
fn knip(cx: &Cx, h: Help) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let o = Opts::parse(
        h,
        cx.args,
        &[
            "-c",
            "--config",
            "-t",
            "--tsConfig",
            "--cache-location",
            "-W",
            "--workspace",
            "-D",
            "--directory",
            "--include",
            "--exclude",
            "--tags",
            "--fix-type",
            "--suppressions-location",
            "--preprocessor",
            "--preprocessor-options",
            "--reporter",
            "--reporter-options",
            "--max-issues",
            "--max-show-issues",
            "--performance-fn",
            "--trace-dependency",
            "--trace-export",
            "--trace-file",
        ],
        &[
            "-n",
            "--no-progress",
            "--use-tsconfig-files",
            "--cache",
            "--include-entry-exports",
            "--include-subpath-exports",
            "--no-gitignore",
            "-p",
            "--production",
            "-s",
            "--strict",
            "--dependencies",
            "--exports",
            "--files",
            "--cycles",
            "-f",
            "--fix",
            "--allow-remove-files",
            "-F",
            "--format",
            "--no-config-hints",
            "--no-tag-hints",
            "--treat-config-hints-as-errors",
            "--treat-tag-hints-as-errors",
            "--no-exit-code",
            "-d",
            "--debug",
            "--memory",
            "--memory-realtime",
            "--performance",
            "-u",
            "--duration",
            "--trace",
        ],
    )?;
    if o.help {
        return Some(help_of(cx));
    }
    // No operands; watch mode and the suppression files are left out.
    if !o.operands.is_empty() {
        return None;
    }
    let place = o
        .value(&["-D", "--directory"])
        .map_or(String::new(), |d| format!(" in {}", cx.show(d)));
    // knip fixes with `--fix`, and also when given `--fix-type` or `--allow-remove-files`
    // (`isFix = fix ?? isFixFiles ?? fixTypes.length > 0`); it removes files with
    // `--allow-remove-files` unless the fixed types leave `files` out.
    let fix_types = o.values(&["--fix-type"]);
    let removes_files = o.has(&["--allow-remove-files"])
        && (fix_types.is_empty()
            || fix_types
                .iter()
                .any(|w| w.dynamic || w.text.split(',').any(|t| t == "files")));
    let fix = o.has(&["-f", "--fix", "--allow-remove-files"]) || !fix_types.is_empty();
    let types: Vec<&Word> = if fix {
        fix_types
    } else {
        o.values(&["--include"])
    };
    let types = if types.is_empty() {
        String::new()
    } else {
        format!(" ({})", list(types.iter().map(|w| q(&w.text)).collect()))
    };
    // Looked up in the folder of `-D`.
    let dir = o.value(&["-D", "--directory"]);
    let inputs: Vec<Target> = o
        .values(&["-c", "--config", "-t", "--tsConfig"])
        .into_iter()
        .map(|w| match dir {
            Some(d) => {
                let mut file = super::sub_word(w, &crate::path::join(Some(&d.text), &w.text));
                file.dynamic |= d.dynamic;
                cx.target(&file)
            }
            None => cx.target(w),
        })
        .collect();
    Some(
        if fix {
            if removes_files {
                op(
                    Category::Delete,
                    &format!("remove unused code and files found by knip{place}{types}"),
                    "knip --fix",
                )
            } else {
                op(
                    Category::Edit,
                    &format!("remove unused code found by knip{place}{types}"),
                    "knip --fix",
                )
            }
        } else {
            let what = if types.is_empty() {
                "unused files, dependencies and exports"
            } else {
                "unused code"
            };
            op(
                Category::Other,
                &format!("find {what} with knip{place}{types}"),
                "knip",
            )
        }
        .inputs(inputs),
    )
}

// ------------------------------------------------------------------ builds

/// esbuild's options all take their value after `=` (or `:`); the rest are entry points.
const ESBUILD_SWITCHES: &[&str] = &[
    "--bundle",
    "--minify",
    "--sourcemap",
    "--splitting",
    "--watch",
    "--allow-overwrite",
    "--analyze",
    "--charset",
    "--drop",
    "--ignore-annotations",
    "--jsx-dev",
    "--jsx-side-effects",
    "--keep-names",
    "--minify-whitespace",
    "--minify-identifiers",
    "--minify-syntax",
    "--preserve-symlinks",
    "--sources-content",
    "--serve",
];

const ESBUILD_VALUE: &[&str] = &[
    "--define",
    "--external",
    "--format",
    "--loader",
    "--outdir",
    "--outfile",
    "--packages",
    "--platform",
    "--serve",
    "--sourcemap",
    "--target",
    "--watch",
    "--abs-paths",
    "--analyze",
    "--asset-names",
    "--banner",
    "--certfile",
    "--charset",
    "--chunk-names",
    "--color",
    "--cors-origin",
    "--drop",
    "--drop-labels",
    "--entry-names",
    "--footer",
    "--global-name",
    "--inject",
    "--jsx-factory",
    "--jsx-fragment",
    "--jsx-import-source",
    "--jsx",
    "--keyfile",
    "--legal-comments",
    "--line-limit",
    "--log-level",
    "--log-limit",
    "--log-override",
    "--main-fields",
    "--mangle-cache",
    "--mangle-props",
    "--mangle-quoted",
    "--metafile",
    "--out-extension",
    "--outbase",
    "--public-path",
    "--pure",
    "--reserve-props",
    "--resolve-extensions",
    "--serve-fallback",
    "--servedir",
    "--source-root",
    "--sourcefile",
    "--supported",
    "--tree-shaking",
    "--tsconfig",
    "--tsconfig-raw",
    "--watch-delay",
];

/// `esbuild ENTRY… [--bundle] [--outfile=F | --outdir=D]` (`esbuild --help`).
fn esbuild(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let mut entries: Vec<&Word> = Vec::new();
    let mut opts: Vec<(&str, Option<Word>)> = Vec::new();
    for w in cx.args {
        let t = w.text.as_str();
        if !t.starts_with("--") {
            // `out=in` entry points name their output: not followed here.
            if t.starts_with('-') || t.contains('=') {
                return None;
            }
            entries.push(w);
            continue;
        }
        let end = t.find(['=', ':']).unwrap_or(t.len());
        let name = &t[..end];
        if shell_changes(w, &name[2..]) {
            return None;
        }
        if end == t.len() {
            if may_split(w) || !ESBUILD_SWITCHES.contains(&name) {
                return None;
            }
            opts.push((name, None));
        } else {
            if !ESBUILD_VALUE.contains(&name) {
                return None;
            }
            opts.push((name, Some(attached_value(w, &t[end + 1..])?)));
        }
    }
    let value = |n: &str| {
        opts.iter()
            .rev()
            .find(|(k, v)| *k == n && v.is_some())
            .and_then(|(_, v)| v.as_ref())
    };
    let values = |n: &str| -> Vec<&Word> {
        opts.iter()
            .filter(|(k, _)| *k == n)
            .filter_map(|(_, v)| v.as_ref())
            .collect()
    };
    let has = |n: &str| opts.iter().any(|(k, _)| *k == n);
    let bundle = has("--bundle");
    let verb = if bundle { "bundle" } else { "transpile" };
    let what = if entries.is_empty() {
        "the input".to_string()
    } else {
        list(entries.iter().map(|w| cx.show(w)).collect())
    };
    let mut inputs: Vec<Target> = if entries.is_empty() {
        vec![cx.stdin_target()]
    } else {
        cx.targets(&entries)
    };
    inputs.extend(value("--tsconfig").map(|w| cx.target(w)));
    for f in values("--inject") {
        inputs.push(cx.target(f));
    }
    for flag in ["--certfile", "--keyfile", "--serve-fallback"] {
        inputs.extend(value(flag).map(|w| cx.target(w)));
    }
    // The mangle cache is read and written again.
    let mangle_cache = value("--mangle-cache");
    inputs.extend(mangle_cache.map(|w| cx.target(w)));
    if has("--serve") {
        let at = value("--serve").map_or(String::new(), |a| format!(" at {}", a.text));
        let of = if bundle { "the bundle of " } else { "" };
        return Some(
            op(
                Category::RunCode,
                &format!("serve {of}{what}{at}"),
                "esbuild --serve",
            )
            .inputs(inputs),
        );
    }
    let mut n = Vec::new();
    if has("--minify") {
        n.push("minified".to_string());
    }
    if has("--watch") {
        n.push("watch mode".to_string());
    }
    let mut outputs: Vec<Target> = Vec::new();
    let out = value("--outfile").or_else(|| value("--outdir"));
    outputs.extend(out.map(|w| cx.target(w)));
    let metafile = value("--metafile");
    outputs.extend(metafile.map(|w| cx.target(w)));
    outputs.extend(mangle_cache.map(|w| cx.target(w)));
    Some(match out {
        Some(o) => op(
            Category::Write,
            &format!("{verb} {what} into {}{}", cx.show(o), notes(&n)),
            "esbuild",
        )
        .inputs(inputs)
        .outputs(outputs),
        None => {
            // The metafile and the mangle cache are written also when the result is
            // printed.
            let category = if outputs.is_empty() {
                Category::Transform
            } else {
                Category::Write
            };
            let meta = metafile.map_or(String::new(), |m| {
                format!(", writing the metafile to {}", cx.show(m))
            });
            outputs.insert(0, Target::Stdout);
            op(
                category,
                &format!("{verb} {what} and print the result{}{meta}", notes(&n)),
                "esbuild",
            )
            .inputs(inputs)
            .outputs(outputs)
        }
    })
}

/// `dpkg-deb -b|-c|-I|-f|-W|-e|-x|-X|-R …` (`dpkg-deb --help`).
fn dpkg_deb(cx: &Cx, h: Help) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    const COMMANDS: &[&str] = &[
        "-b",
        "--build",
        "-c",
        "--contents",
        "-I",
        "--info",
        "-W",
        "--show",
        "-f",
        "--field",
        "-e",
        "--control",
        "-x",
        "--extract",
        "-X",
        "--vextract",
        "-R",
        "--raw-extract",
        "--ctrl-tarfile",
        "--fsys-tarfile",
    ];
    let switches: Vec<&'static str> = COMMANDS
        .iter()
        .copied()
        .chain([
            "-v",
            "--verbose",
            "-D",
            "--debug",
            "--no-check",
            "--nocheck",
            "--root-owner-group",
            "--uniform-compression",
            "--no-uniform-compression",
        ])
        .collect();
    let o = Opts::parse(
        h,
        cx.args,
        &[
            "--showformat",
            "--deb-format",
            "--threads-max",
            "-Z",
            "--compression",
            "-z",
            "--compression-level",
            "-S",
            "--compression-strategy",
        ],
        &switches,
    )?;
    if o.help {
        return Some(help_of(cx));
    }
    let commands: Vec<&str> = o
        .flags
        .iter()
        .map(|(f, _)| *f)
        .filter(|f| COMMANDS.contains(f))
        .collect();
    let [command] = commands[..] else {
        return None;
    };
    let ops = &o.operands;
    if ops.iter().any(|w| may_split(w)) {
        return None;
    }
    let deb = ops.first()?;
    let name = cx.show(deb);
    let short = format!("dpkg-deb {command}");
    let read = |phrase: String| {
        op(Category::Read, &phrase, &short)
            .inputs(vec![cx.target(deb)])
            .outputs(vec![Target::Stdout])
    };
    Some(match (command, ops.len()) {
        ("-c" | "--contents", 1) => read(format!("list the contents of {name}")),
        ("-I" | "--info", 1) => read(format!("show the package information of {name}")),
        ("-I" | "--info", _) => read(format!(
            "show the control files {} of {name}",
            list(ops[1..].iter().map(|w| w.text.clone()).collect())
        )),
        ("-W" | "--show", 1) => read(format!("show the package of {name}")),
        ("-f" | "--field", 1) => read(format!("show the control fields of {name}")),
        ("-f" | "--field", _) => read(format!(
            "show the fields {} of {name}",
            list(ops[1..].iter().map(|w| w.text.clone()).collect())
        )),
        ("--ctrl-tarfile" | "--fsys-tarfile", 1) => {
            let part = if command == "--ctrl-tarfile" {
                "control"
            } else {
                "filesystem"
            };
            read(format!("print the {part} tar archive of {name}"))
        }
        ("-e" | "--control", 1 | 2) => {
            let (into, outputs) = match ops.get(1) {
                Some(d) => (cx.show(d), vec![cx.target(d)]),
                None => ("DEBIAN".to_string(), Vec::new()),
            };
            op(
                Category::Archive,
                &format!("extract the control files of {name} into {into}"),
                &short,
            )
            .inputs(vec![cx.target(deb)])
            .outputs(outputs)
        }
        ("-x" | "--extract" | "-X" | "--vextract" | "-R" | "--raw-extract", 2) => {
            let dir = ops[1];
            let what = if matches!(command, "-R" | "--raw-extract") {
                format!("the files and control files of {name}")
            } else {
                name.clone()
            };
            op(
                Category::Archive,
                &format!("extract {what} into {}", cx.show(dir)),
                &short,
            )
            .inputs(vec![cx.target(deb)])
            .outputs(vec![cx.target(dir)])
        }
        ("-b" | "--build", 1 | 2) => {
            let (phrase, outputs) = match ops.get(1) {
                Some(out) => (
                    format!("build the package {} from {name}", cx.show(out)),
                    vec![cx.target(out)],
                ),
                None => (format!("build a package from {name}"), Vec::new()),
            };
            op(Category::Archive, &phrase, &short)
                .inputs(vec![cx.target(deb)])
                .outputs(outputs)
        }
        _ => return None,
    })
}

/// `tsx [--tsconfig F] [--no-cache] SCRIPT ARGS…`, `tsx watch SCRIPT`, `tsx -e CODE`.
/// Node's own options are left unknown.
fn tsx(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let mut words = cx.args;
    if words
        .first()
        .is_some_and(|w| !w.dynamic && !may_split(w) && matches!(w.text.as_str(), "--help" | "-h"))
    {
        return Some(help_op("tsx"));
    }
    let watch = words
        .first()
        .is_some_and(|w| !w.dynamic && !may_split(w) && w.text == "watch");
    if watch {
        words = &words[1..];
    }
    let mut i = 0;
    // `tsx --test`: node's test runner (tsx passes node's options on).
    let mut test = false;
    let mut code: Option<&Word> = None;
    let mut tsconfig: Option<Word> = None;
    while let Some(w) = words.get(i) {
        let t = w.text.as_str();
        if t.starts_with('-') && (shell_changes(w, t) || (!t.contains('=') && may_split(w))) {
            return None;
        }
        match t {
            "--no-cache" => i += 1,
            // `tsx -e CODE ARGS…`: the code, then its arguments.
            "-e" | "--eval" | "-p" | "--print" if code.is_none() && !watch => {
                i += 1;
                code = Some(next_value(words, &mut i)?);
                break;
            }
            "--test" => {
                test = true;
                i += 1;
            }
            "--tsconfig" => {
                i += 1;
                tsconfig = Some(next_value(words, &mut i)?.clone());
            }
            t if let Some(val) = t.strip_prefix("--tsconfig=") => {
                tsconfig = Some(attached_value(w, val)?);
                i += 1;
            }
            t if t.starts_with('-') => return None,
            _ => break,
        }
    }
    if let Some(c) = code {
        if test || c.dynamic || may_split(c) {
            return None;
        }
        // Node / tsx still parses flags after `-e CODE` (up to `--`), such as `-r` or
        // another `-e`: leave those unknown.
        if words[i..]
            .iter()
            .take_while(|w| w.text != "--" || w.dynamic || may_split(w))
            .any(|w| w.text.starts_with('-'))
        {
            return None;
        }
        let lines = c.text.lines().count().max(1);
        let phrase = if lines == 1 && c.text.trim().chars().count() <= 60 {
            format!("run TypeScript: {}", q(&c.text))
        } else {
            let n = if lines == 1 {
                "1 line".to_string()
            } else {
                format!("{lines} lines")
            };
            format!("run TypeScript code ({n})")
        };
        let mut o =
            op(Category::RunCode, &phrase, "run TypeScript").details(crate::ir::Details::Code {
                language: "typescript".into(),
                source: Some(c.text.clone()),
            });
        if let Some(cfg) = tsconfig.as_ref() {
            o = o.inputs(vec![cx.target(cfg)]);
        }
        return Some(o);
    }
    if test {
        let files = words.get(i..).unwrap_or_default();
        if files.iter().any(|w| w.text.starts_with('-')) {
            return None;
        }
        let mut phrase = "run the tests".to_string();
        if !files.is_empty() {
            let shown: Vec<String> = files.iter().map(|w| cx.show(w)).collect();
            phrase.push_str(&format!(" in {}", list(shown)));
        }
        if watch {
            phrase.push_str(" in watch mode");
        }
        return Some(op(Category::RunCode, &phrase, "run tests"));
    }
    let script = words.get(i)?;
    let args = words.get(i + 1..).unwrap_or_default();
    let with = if args.is_empty() {
        String::new()
    } else {
        let joined: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
        format!(" with {}", q(&joined.join(" ")))
    };
    let mode = if watch { " in watch mode" } else { "" };
    let mut inputs = vec![cx.target(script)];
    if let Some(cfg) = tsconfig.as_ref() {
        inputs.push(cx.target(cfg));
    }
    Some(
        op(
            Category::RunCode,
            &format!("run the TypeScript script {}{with}{mode}", cx.show(script)),
            &format!("run {}", script.text),
        )
        .inputs(inputs)
        .details(crate::ir::Details::Code {
            language: "typescript".into(),
            source: None,
        }),
    )
}

// ------------------------------------------------------------------ PDF (poppler)

/// Poppler's options are whole words with one dash; a value option takes the next word
/// (`-f 2`, not `-f2`). `None` for any other option, dynamic/splittable option words, or
/// missing/splittable option values.
fn whole_words<'a>(
    help: Help,
    words: &'a [Word],
    values: &[&'static str],
    switches: &[&'static str],
) -> Option<Opts<'a>> {
    let mut o = Opts {
        flags: Vec::new(),
        operands: Vec::new(),
        help: false,
    };
    let mut i = 0;
    while let Some(w) = words.get(i) {
        i += 1;
        let t = w.text.as_str();
        if t == "-" || !t.starts_with('-') {
            o.operands.push(w);
        } else if shell_changes(w, t) || may_split(w) {
            return None;
        } else if !w.dynamic && !may_split(w) && help.contains(&t) {
            o.help = true;
        } else if let Some(v) = values.iter().copied().find(|v| *v == t) {
            o.flags.push((v, Some(next_value(words, &mut i)?.clone())));
        } else {
            o.flags
                .push((switches.iter().copied().find(|s| *s == t)?, None));
        }
    }
    Some(o)
}

/// " (pages 2 to 3)", " (page 2)", " (from page 2)", "".
fn pages(o: &Opts) -> (Option<String>, Option<String>) {
    (
        o.value(&["-f"]).map(|w| w.text.clone()),
        o.value(&["-l"]).map(|w| w.text.clone()),
    )
}

/// The file next to `input` with another extension (`a.pdf` → `a.txt`), as poppler names
/// it when no output is given; `None` when the name doesn't end in `.pdf`.
fn sibling(input: &Word, ext: &str) -> Option<Word> {
    if input.dynamic {
        return None;
    }
    let stem = input
        .text
        .strip_suffix(".pdf")
        .or_else(|| input.text.strip_suffix(".PDF"))?;
    Some(super::sub_word(input, &format!("{stem}.{ext}")))
}

fn poppler(cx: &Cx, tool: Tool, h: Help) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    const COMMON_VALUE: &[&str] = &["-f", "-l", "-opw", "-upw"];
    let short = cx.name.to_string();
    match tool {
        Tool::Pdfinfo => {
            let values: Vec<&'static str> = COMMON_VALUE.iter().copied().chain(["-enc"]).collect();
            let o = whole_words(
                h,
                cx.args,
                &values,
                &[
                    "-box",
                    "-meta",
                    "-custom",
                    "-js",
                    "-struct",
                    "-struct-text",
                    "-isodates",
                    "-rawdates",
                    "-dests",
                    "-url",
                ],
            )?;
            if o.help {
                return Some(help_of(cx));
            }
            let [pdf] = o.operands[..] else { return None };
            if pdf.text == "-" || may_split(pdf) {
                return None;
            }
            let what = if o.has(&["-meta"]) {
                "the XML metadata"
            } else if o.has(&["-js"]) {
                "the JavaScript"
            } else if o.has(&["-url"]) {
                "the URLs"
            } else if o.has(&["-dests"]) {
                "the named destinations"
            } else if o.has(&["-struct", "-struct-text"]) {
                "the document structure"
            } else {
                "the information"
            };
            let n: Vec<String> = if o.has(&["-box"]) {
                vec!["page boxes".into()]
            } else {
                Vec::new()
            };
            Some(
                op(
                    Category::Read,
                    &format!("show {what} of {}{}", cx.show(pdf), notes(&n)),
                    &short,
                )
                .inputs(vec![cx.target(pdf)])
                .outputs(vec![Target::Stdout]),
            )
        }
        Tool::Pdftotext => {
            let values: Vec<&'static str> = COMMON_VALUE
                .iter()
                .copied()
                .chain([
                    "-r",
                    "-x",
                    "-y",
                    "-W",
                    "-H",
                    "-fixed",
                    "-enc",
                    "-eol",
                    "-colspacing",
                ])
                .collect();
            let o = whole_words(
                h,
                cx.args,
                &values,
                &[
                    "-layout",
                    "-raw",
                    "-nodiag",
                    "-htmlmeta",
                    "-tsv",
                    "-nopgbrk",
                    "-bbox",
                    "-bbox-layout",
                    "-cropbox",
                    "-q",
                ],
            )?;
            if o.help {
                return Some(help_of(cx));
            }
            let (pdf, out) = match o.operands[..] {
                [pdf] => (pdf, None),
                [pdf, out] => (pdf, Some(out)),
                _ => return None,
            };
            if pdf.text == "-" || may_split(pdf) || out.is_some_and(may_split) {
                return None;
            }
            let mut n = Vec::new();
            match pages(&o) {
                (Some(f), Some(l)) if f == l => n.push(format!("page {f}")),
                (Some(f), Some(l)) => n.push(format!("pages {f} to {l}")),
                (Some(f), None) => n.push(format!("from page {f}")),
                (None, Some(l)) => n.push(format!("up to page {l}")),
                (None, None) => {}
            }
            if o.has(&["-layout"]) {
                n.push("keeping the layout".into());
            }
            let ext = if o.has(&["-tsv"]) {
                "tsv"
            } else if o.has(&["-htmlmeta", "-bbox", "-bbox-layout"]) {
                "html"
            } else {
                "txt"
            };
            let input = vec![cx.target(pdf)];
            let name = cx.show(pdf);
            Some(match out {
                Some(o) if o.text == "-" => op(
                    Category::Read,
                    &format!("print the text of {name}{}", notes(&n)),
                    &short,
                )
                .inputs(input)
                .outputs(vec![Target::Stdout]),
                Some(file) => op(
                    Category::Write,
                    &format!(
                        "extract the text of {name} to {}{}",
                        cx.show(file),
                        notes(&n)
                    ),
                    &short,
                )
                .inputs(input)
                .outputs(vec![cx.target(file)]),
                None => match sibling(pdf, ext) {
                    Some(file) => op(
                        Category::Write,
                        &format!("extract the text of {name} to {}{}", file.text, notes(&n)),
                        &short,
                    )
                    .inputs(input)
                    .outputs(vec![cx.target(&file)]),
                    None => op(
                        Category::Write,
                        &format!(
                            "extract the text of {name} to a file next to it{}",
                            notes(&n)
                        ),
                        &short,
                    )
                    .inputs(input),
                },
            })
        }
        _ => {
            let values: Vec<&'static str> = COMMON_VALUE
                .iter()
                .copied()
                .chain([
                    "-r",
                    "-rx",
                    "-ry",
                    "-scale-to",
                    "-scale-to-x",
                    "-scale-to-y",
                    "-x",
                    "-y",
                    "-W",
                    "-H",
                    "-sz",
                    "-displayprofile",
                    "-defaultgrayprofile",
                    "-defaultrgbprofile",
                    "-defaultcmykprofile",
                    "-sep",
                    "-jpegopt",
                    "-tiffcompression",
                    "-freetype",
                    "-thinlinemode",
                    "-aa",
                    "-aaVector",
                ])
                .collect();
            let o = whole_words(
                h,
                cx.args,
                &values,
                &[
                    "-o",
                    "-e",
                    "-singlefile",
                    "-scale-dimension-before-rotation",
                    "-cropbox",
                    "-hide-annotations",
                    "-mono",
                    "-gray",
                    "-forcenum",
                    "-png",
                    "-jpeg",
                    "-jpegcmyk",
                    "-overprint",
                    "-tiff",
                    "-q",
                    "-progress",
                ],
            )?;
            if o.help {
                return Some(help_of(cx));
            }
            let [pdf, prefix] = o.operands[..] else {
                return None;
            };
            if pdf.text == "-" || prefix.text == "-" || may_split(pdf) || may_split(prefix) {
                return None;
            }
            let (ext, kind) = if o.has(&["-png"]) {
                ("png", "PNG")
            } else if o.has(&["-jpeg", "-jpegcmyk"]) {
                ("jpg", "JPEG")
            } else if o.has(&["-tiff"]) {
                ("tif", "TIFF")
            } else if o.has(&["-mono"]) {
                ("pbm", "PBM")
            } else if o.has(&["-gray"]) {
                ("pgm", "PGM")
            } else {
                ("ppm", "PPM")
            };
            let name = cx.show(pdf);
            let mut input = vec![cx.target(pdf)];
            for flag in [
                "-displayprofile",
                "-defaultgrayprofile",
                "-defaultrgbprofile",
                "-defaultcmykprofile",
            ] {
                input.extend(o.value(&[flag]).map(|p| cx.target(p)));
            }
            if o.has(&["-singlefile"]) {
                let first = pages(&o).0.unwrap_or_else(|| "1".to_string());
                let file = super::sub_word(prefix, &format!("{}.{ext}", prefix.text));
                return Some(
                    op(
                        Category::Write,
                        &format!("render page {first} of {name} to {}", file.text),
                        &short,
                    )
                    .inputs(input)
                    .outputs(vec![cx.target(&file)]),
                );
            }
            let sep = o.value(&["-sep"]).map_or("-", |w| w.text.as_str());
            let mut glob = super::sub_word(prefix, &format!("{}{sep}*.{ext}", prefix.text));
            glob.glob = true;
            Some(
                op(
                    Category::Write,
                    &format!(
                        "render the pages of {name} to {kind} images named {}-…",
                        prefix.text
                    ),
                    &short,
                )
                .inputs(input)
                .outputs(vec![cx.target(&glob)]),
            )
        }
    }
}

// ------------------------------------------------------------------ Rust

/// `rustfmt [FILES]` (`rustfmt --help`): formats the files in place; without files it
/// formats stdin to stdout.
fn rustfmt(cx: &Cx, h: Help) -> Option<Operation> {
    // rustup's proxy takes a toolchain (`rustfmt +nightly …`) as the first word.
    let args = match cx.args.first() {
        Some(w) if w.text.starts_with('+') => &cx.args[1..],
        _ => cx.args,
    };
    let o = Opts::parse(
        h,
        args,
        &[
            "--emit",
            "--config-path",
            "--edition",
            "--color",
            "--config",
            "--style-edition",
        ],
        &[
            "--check",
            "--backup",
            "-l",
            "--files-with-diff",
            "-v",
            "--verbose",
            "-q",
            "--quiet",
        ],
    )?;
    if o.help {
        return Some(help_of(cx));
    }
    let files = &o.operands;
    // Elsewhere `+x` would be a file of that name: not followed.
    if files.iter().any(|w| w.text.starts_with('+')) {
        return None;
    }
    let mut inputs = cx.targets(files);
    inputs.extend(o.value(&["--config-path"]).map(|c| cx.target(c)));
    let check = o.has(&["--check"]);
    let emit_word = o.value(&["--emit"]);
    if emit_word.is_some_and(|w| w.dynamic) {
        return None;
    }
    let emit = emit_word.map(|e| e.text.as_str());
    if files.is_empty() {
        inputs.insert(0, cx.stdin_target());
    }
    let mut result = if check {
        let mut r = format(cx, "rustfmt", files, true);
        if files.is_empty() {
            r.phrase = "check the formatting of stdin with rustfmt".into();
        }
        r
    } else if files.is_empty() || emit == Some("stdout") {
        let what = cx
            .files_phrase(files)
            .unwrap_or_else(|| "the input".to_string());
        op(
            Category::Transform,
            &format!("print {what} formatted with rustfmt"),
            "format",
        )
        .outputs(vec![Target::Stdout])
    } else if emit.is_some_and(|e| e != "files") {
        return None;
    } else {
        let mut r = format(cx, "rustfmt", files, false);
        if o.has(&["--backup"]) {
            r.phrase.push_str(", keeping backups");
            for f in files {
                if !f.dynamic && !may_split(f) {
                    r.outputs
                        .push(cx.target(&super::sub_word(f, &format!("{}.bk", f.text))));
                }
            }
        }
        r
    };
    result.inputs = inputs;
    Some(result)
}
