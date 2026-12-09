//! Finding, listing, creating, moving and packing files.

use super::{Cx, OpExt, list, op, q, suffix};
use crate::ir::{Category, Details, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    Some(match cx.name {
        "find" => find(cx),
        "ls" => ls(cx),
        "tree" => {
            let a = cx.parse(&["-L", "-I", "-P", "--filelimit"]);
            let dir = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
            let depth = a
                .value(&["-L"])
                .map(|d| format!(" ({} levels deep)", d.text))
                .unwrap_or_default();
            op(
                Category::Find,
                &format!("show the folder tree of {dir}{depth}"),
                "show tree",
            )
            .inputs(cx.targets(&a.operands))
            .outputs(vec![Target::Stdout])
        }
        "du" => {
            let a = cx.parse(&[
                "-d",
                "--max-depth",
                "-B",
                "--block-size",
                "-t",
                "--threshold",
                "--exclude",
            ]);
            let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
            let each = if a.has(&["-s", "--summarize"]) {
                ""
            } else {
                " and everything inside"
            };
            op(
                Category::Find,
                &format!("measure the size of {what}{each}"),
                "disk usage",
            )
            .inputs(cx.targets(&a.operands))
            .outputs(vec![Target::Stdout])
        }
        "stat" => info(
            cx,
            &["-c", "-f", "--format", "--printf"],
            "show file details of",
            "file details",
        ),
        "file" => info(cx, &["-m", "-F"], "detect the file type of", "file type"),
        "readlink" | "realpath" => info(cx, &[], "resolve the path of", "resolve path"),
        "which" | "type" | "whereis" => {
            let a = cx.parse(&[]);
            let names = list(a.operands.iter().map(|w| q(&w.text)).collect());
            op(
                Category::Find,
                &format!("locate the command {names}"),
                "locate command",
            )
            .outputs(vec![Target::Stdout])
        }
        "pwd" => op(
            Category::Print,
            "print the current folder",
            "current folder",
        )
        .outputs(vec![Target::Stdout]),
        "basename" | "dirname" => {
            let a = cx.parse(&["-s", "--suffix"]);
            let what = cx
                .files_phrase(&a.operands)
                .unwrap_or_else(|| "the input".into());
            let phrase = if cx.name == "basename" {
                format!("get the file name of {what}")
            } else {
                format!("get the parent folder of {what}")
            };
            op(
                Category::Transform,
                &phrase,
                if cx.name == "basename" {
                    "file name"
                } else {
                    "parent folder"
                },
            )
            .outputs(vec![Target::Stdout])
        }
        "echo" => echo(cx),
        "printf" => {
            let a = cx.parse(&["-v"]);
            let fmt = a
                .operands
                .first()
                .map(|w| w.text.clone())
                .unwrap_or_default();
            let values: Vec<String> = a.operands.iter().skip(1).map(|w| w.text.clone()).collect();
            let phrase = if values.is_empty() {
                format!("print {}", q(&fmt))
            } else {
                format!("print {} formatted as {}", q(&values.join(" ")), q(&fmt))
            };
            let outputs = match a.value(&["-v"]) {
                Some(_) => Vec::new(),
                None => vec![Target::Stdout],
            };
            op(Category::Print, &phrase, "print").outputs(outputs)
        }
        "mkdir" => {
            let a = cx.parse(&["-m", "--mode"]);
            let dirs = list(a.operands.iter().map(|w| cx.show(w)).collect());
            let noun = if a.operands.len() > 1 {
                "folders"
            } else {
                "folder"
            };
            op(
                Category::Write,
                &format!("create {noun} {dirs}"),
                &format!("create {dirs}"),
            )
            .outputs(cx.targets(&a.operands))
        }
        "mktemp" => {
            let a = cx.parse(&["-p", "--tmpdir", "--suffix", "-t"]);
            let what = if a.has(&["-d", "--directory"]) {
                "folder"
            } else {
                "file"
            };
            op(
                Category::Write,
                &format!("create a temporary {what}"),
                &format!("temp {what}"),
            )
            .outputs(vec![Target::Stdout])
        }
        "touch" => {
            let a = cx.parse(&["-d", "-t", "-r", "--date", "--reference"]);
            let files = cx.files_phrase(&a.operands).unwrap_or_default();
            op(
                Category::Write,
                &format!("create {files} or update its timestamp"),
                &format!("touch {files}"),
            )
            .outputs(cx.targets(&a.operands))
        }
        "rm" | "unlink" => {
            let a = cx.parse(&[]);
            let files = cx.files_phrase(&a.operands).unwrap_or_default();
            let rec = if a.has(&["-r", "-R", "--recursive"]) {
                " (with everything inside)"
            } else {
                ""
            };
            op(
                Category::Delete,
                &format!("delete {files}{rec}"),
                &format!("delete {files}"),
            )
            .inputs(Vec::new())
            .outputs(cx.targets_or_stdin(&a.operands))
        }
        "rmdir" => {
            let a = cx.parse(&[]);
            let files = cx.files_phrase(&a.operands).unwrap_or_default();
            op(
                Category::Delete,
                &format!("delete the empty folder {files}"),
                &format!("delete {files}"),
            )
            .outputs(cx.targets_or_stdin(&a.operands))
        }
        "cp" | "mv" | "ln" => copy_move(cx),
        "chmod" | "chown" | "chgrp" => {
            let a = cx.parse(&["--reference"]);
            let mut ops = a.operands.clone();
            let mode = if ops.is_empty() {
                String::new()
            } else {
                ops.remove(0).text.clone()
            };
            let files = cx.files_phrase(&ops).unwrap_or_default();
            let phrase = match cx.name {
                "chmod" if mode == "+x" || mode == "u+x" || mode == "a+x" => {
                    format!("make {files} executable")
                }
                "chmod" => format!("set permissions of {files} to {}", q(&mode)),
                _ => format!("change the owner of {files} to {}", q(&mode)),
            };
            op(Category::Write, &phrase, "permissions").outputs(cx.targets(&ops))
        }
        "tee" => {
            let a = cx.parse(&[]);
            let files = cx.files_phrase(&a.operands).unwrap_or_default();
            let verb = if a.has(&["-a", "--append"]) {
                "append"
            } else {
                "write"
            };
            let mut outputs = cx.targets(&a.operands);
            outputs.push(Target::Stdout);
            op(
                Category::Write,
                &format!("{verb} the input to {files} and pass it on"),
                &format!("{verb} {files}"),
            )
            .inputs(vec![Target::Stdin])
            .outputs(outputs)
        }
        "split" => {
            let a = cx.parse(&[
                "-l",
                "-b",
                "-n",
                "-C",
                "-a",
                "--lines",
                "--bytes",
                "--number",
                "--additional-suffix",
            ]);
            let src = cx
                .source_phrase(&a.operands.iter().take(1).copied().collect::<Vec<_>>())
                .unwrap_or_else(|| "the input".into());
            let by = if let Some(l) = a.value(&["-l", "--lines"]) {
                format!(" of {} lines", l.text)
            } else if let Some(b) = a.value(&["-b", "--bytes"]) {
                format!(" of {}", b.text)
            } else if let Some(n) = a.value(&["-n", "--number"]) {
                format!(" ({} parts)", n.text)
            } else {
                String::new()
            };
            op(
                Category::Write,
                &format!("split {src} into pieces{by}"),
                "split",
            )
            .inputs(cx.inputs(&a.operands.iter().take(1).copied().collect::<Vec<_>>()))
        }
        "tar" => tar(cx),
        "gzip" | "gunzip" | "bzip2" | "bunzip2" | "xz" | "unxz" | "zstd" | "unzstd" => compress(cx),
        "zip" | "unzip" => {
            let a = cx.parse(&["-d", "-x"]);
            let files = list(a.operands.iter().map(|w| cx.show(w)).collect());
            let phrase = if cx.name == "zip" {
                format!("pack into the zip archive {files}")
            } else if a.has(&["-l"]) {
                format!("list the contents of {files}")
            } else {
                format!(
                    "unpack {files}{}",
                    suffix("into", a.value(&["-d"]).map(|d| d.text.clone()))
                )
            };
            op(Category::Archive, &phrase, cx.name).inputs(cx.targets(&a.operands))
        }
        "base64" | "base32" => {
            let a = cx.parse(&["-w", "--wrap"]);
            let what = cx
                .source_phrase(&a.operands)
                .unwrap_or_else(|| "the input".into());
            let enc = cx.name.trim_start_matches("base");
            let phrase = if a.has(&["-d", "--decode", "-D"]) {
                format!("decode {what} from base{enc}")
            } else {
                format!("encode {what} as base{enc}")
            };
            op(Category::Archive, &phrase, &format!("base{enc}"))
                .inputs(cx.inputs(&a.operands))
                .outputs(vec![Target::Stdout])
        }
        _ => return None,
    })
}

impl Cx<'_> {
    fn targets_or_stdin(&self, operands: &[&Word]) -> Vec<Target> {
        if operands.is_empty() && self.io.args_from_stdin {
            vec![Target::Stdin]
        } else {
            self.targets(operands)
        }
    }
}

fn info(cx: &Cx, value_flags: &[&str], verb: &str, short: &str) -> Operation {
    let a = cx.parse(value_flags);
    let what = cx
        .files_phrase(&a.operands)
        .unwrap_or_else(|| "the input".into());
    op(Category::Find, &format!("{verb} {what}"), short)
        .inputs(cx.targets(&a.operands))
        .outputs(vec![Target::Stdout])
}

fn echo(cx: &Cx) -> Operation {
    let words: Vec<&str> = cx
        .args
        .iter()
        .skip_while(|w| matches!(w.text.as_str(), "-n" | "-e" | "-E" | "-ne" | "-en"))
        .map(|w| w.text.as_str())
        .collect();
    let text = words.join(" ");
    let phrase = if text.is_empty() && cx.io.args_from_stdin {
        "join the input into one line".to_string()
    } else if text.is_empty() {
        "print an empty line".to_string()
    } else {
        format!("print {}", q(&text))
    };
    op(Category::Print, &phrase, "print").outputs(vec![Target::Stdout])
}

fn ls(cx: &Cx) -> Operation {
    let a = cx.parse(&[
        "-I",
        "--ignore",
        "--sort",
        "--color",
        "--format",
        "-w",
        "--width",
        "--time-style",
    ]);
    let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
    let mut notes = Vec::new();
    if a.has(&["-l", "-g", "-o"]) {
        notes.push("with details");
    }
    if a.has(&["-a", "-A", "--all", "--almost-all"]) {
        notes.push("including hidden files");
    }
    if a.has(&["-R", "--recursive"]) {
        notes.push("recursively");
    }
    if a.has(&["-t"]) {
        notes.push("newest first");
    }
    if a.has(&["-S"]) {
        notes.push("largest first");
    }
    if a.has(&["-d", "--directory"]) {
        return op(
            Category::Find,
            &format!("show the entry for {what}"),
            "list",
        )
        .inputs(cx.targets(&a.operands))
        .outputs(vec![Target::Stdout]);
    }
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    op(
        Category::Find,
        &format!("list {what}{notes}"),
        &format!("list {what}"),
    )
    .inputs(cx.targets(&a.operands))
    .outputs(vec![Target::Stdout])
}

fn find(cx: &Cx) -> Operation {
    let args = cx.args;
    // Leading options (-L, -H, -P), then start paths, then the expression.
    let mut i = 0;
    while i < args.len()
        && matches!(
            args[i].text.as_str(),
            "-L" | "-H" | "-P" | "-O0" | "-O1" | "-O2" | "-O3"
        )
    {
        i += 1;
    }
    let mut paths: Vec<&Word> = Vec::new();
    while i < args.len() && !is_find_expr(&args[i].text) {
        paths.push(&args[i]);
        i += 1;
    }
    let mut names = Vec::new();
    let mut file_type: Option<String> = None;
    let mut depth = None;
    let mut extra = Vec::new();
    let mut delete = false;
    let mut excluded = Vec::new();
    let mut negate = false;
    while i < args.len() {
        let t = args[i].text.as_str();
        let val = args.get(i + 1).map(|w| w.text.clone());
        match t {
            "-name" | "-iname" | "-path" | "-ipath" | "-wholename" | "-regex" | "-iregex" => {
                if let Some(v) = val {
                    if negate || t.ends_with("path") && is_prune_next(args, i + 2) {
                        excluded.push(v);
                    } else {
                        names.push(v);
                    }
                }
                negate = false;
                i += 2;
            }
            "-type" => {
                file_type = val.map(|v| match v.as_str() {
                    "f" => "file".to_string(),
                    "d" => "dir".to_string(),
                    "l" => "link".to_string(),
                    o => o.to_string(),
                });
                i += 2;
            }
            "-maxdepth" => {
                depth = val;
                i += 2;
            }
            "-mtime" | "-mmin" | "-newer" | "-size" | "-user" | "-perm" | "-mindepth"
            | "-atime" | "-ctime" | "-cmin" | "-amin" | "-links" | "-group" | "-printf"
            | "-fprint" | "-newermt" => {
                if let Some(v) = &val {
                    let note = match t {
                        "-mtime" | "-mmin" | "-newer" | "-newermt" => {
                            Some(format!("modified {}", find_time(t, v)))
                        }
                        "-size" => Some(format!("size {v}")),
                        "-perm" => Some(format!("permissions {v}")),
                        _ => None,
                    };
                    if let Some(n) = note {
                        extra.push(n);
                    }
                }
                i += 2;
            }
            "-empty" => {
                extra.push("empty".into());
                i += 1;
            }
            "-delete" => {
                delete = true;
                i += 1;
            }
            "-exec" | "-execdir" | "-ok" | "-okdir" => {
                i += 1;
                while i < args.len() && args[i].text != ";" && args[i].text != "+" {
                    i += 1;
                }
                i += 1;
            }
            "!" | "-not" => {
                negate = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    let noun = match file_type.as_deref() {
        Some("file") => "files",
        Some("dir") => "folders",
        Some("link") => "links",
        _ => "files",
    };
    let named = if names.is_empty() {
        noun.to_string()
    } else {
        format!("{} {noun}", list(names.iter().map(|n| q(n)).collect()))
    };
    let under = if paths.is_empty() {
        cx.here()
    } else {
        list(paths.iter().map(|w| cx.show(w)).collect())
    };
    let mut notes = extra;
    if let Some(d) = depth {
        notes.push(if d == "1" {
            "not in subfolders".into()
        } else {
            format!("at most {d} levels deep")
        });
    }
    if !excluded.is_empty() {
        notes.push(format!(
            "skipping {}",
            list(excluded.iter().map(|e| q(e)).collect())
        ));
    }
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let (category, verb) = if delete {
        (Category::Delete, "delete")
    } else {
        (Category::Find, "find")
    };
    let phrase = format!("{verb} {named} under {under}{notes}");
    let short = format!("{verb} {named}");
    let mut targets: Vec<Target> = paths.iter().map(|w| cx.target(w)).collect();
    if targets.is_empty() {
        let dot = Word {
            text: ".".into(),
            dynamic: false,
            glob: false,
            span: cx.cmd.span,
        };
        targets.push(cx.target(&dot));
    }
    let o = op(category, &phrase, &short).details(Details::Find { names, file_type });
    if delete {
        o.outputs(targets)
    } else {
        o.inputs(targets).outputs(vec![Target::Stdout])
    }
}

fn is_find_expr(t: &str) -> bool {
    (t.starts_with('-') && t.len() > 1) || t == "!" || t == "(" || t == ")"
}

fn is_prune_next(args: &[Word], i: usize) -> bool {
    args.get(i).is_some_and(|w| w.text == "-prune")
}

fn find_time(flag: &str, v: &str) -> String {
    match flag {
        "-newer" => format!("after {v}"),
        "-newermt" => format!("after {v}"),
        _ => {
            let unit = if flag == "-mmin" { "minutes" } else { "days" };
            if let Some(n) = v.strip_prefix('-') {
                format!("in the last {n} {unit}")
            } else if let Some(n) = v.strip_prefix('+') {
                format!("more than {n} {unit} ago")
            } else {
                format!("{v} {unit} ago")
            }
        }
    }
}

fn copy_move(cx: &Cx) -> Operation {
    let a = cx.parse(&["-t", "--target-directory", "-S", "--suffix", "--backup"]);
    let target_dir = a.value(&["-t", "--target-directory"]);
    let (sources, dest): (Vec<&Word>, Option<&Word>) = match target_dir {
        Some(t) => (a.operands.clone(), Some(t)),
        None if a.operands.len() >= 2 => {
            let (last, rest) = a.operands.split_last().unwrap();
            (rest.to_vec(), Some(*last))
        }
        None => (a.operands.clone(), None),
    };
    let src = cx.files_phrase(&sources).unwrap_or_default();
    let dst = dest.map(|d| cx.show(d)).unwrap_or_else(|| cx.here());
    let (category, phrase, short) = match cx.name {
        "cp" => {
            let rec = if a.has(&["-r", "-R", "-a", "--recursive", "--archive"]) {
                " (with everything inside)"
            } else {
                ""
            };
            (
                Category::Write,
                format!("copy {src} to {dst}{rec}"),
                format!("copy {src}"),
            )
        }
        "mv" => {
            let same_dir = sources.len() == 1
                && dest.is_some_and(|d| {
                    parent(&d.text) == parent(&sources[0].text) && !d.text.ends_with('/')
                });
            if same_dir {
                (
                    Category::Move,
                    format!("rename {src} to {dst}"),
                    format!("rename {src}"),
                )
            } else {
                (
                    Category::Move,
                    format!("move {src} to {dst}"),
                    format!("move {src}"),
                )
            }
        }
        _ => {
            let kind = if a.has(&["-s", "--symbolic"]) {
                "symlink"
            } else {
                "hard link"
            };
            (
                Category::Write,
                format!("create a {kind} {dst} pointing to {src}"),
                format!("link {dst}"),
            )
        }
    };
    let inputs = if sources.is_empty() && cx.io.args_from_stdin {
        vec![Target::Stdin]
    } else {
        cx.targets(&sources)
    };
    let mut outputs: Vec<Target> = dest.map(|d| vec![cx.target(d)]).unwrap_or_default();
    if cx.name == "mv" {
        outputs.extend(inputs.iter().cloned());
    }
    op(category, &phrase, &short)
        .inputs(inputs)
        .outputs(outputs)
}

fn parent(p: &str) -> &str {
    p.trim_end_matches('/')
        .rsplit_once('/')
        .map_or("", |(d, _)| d)
}

fn tar(cx: &Cx) -> Operation {
    // Old style: `tar czf x.tar.gz dir` (first word without a dash is a flag cluster).
    let mut words: Vec<Word> = cx.args.to_vec();
    if let Some(first) = words.first_mut()
        && !first.text.starts_with('-')
        && first.text.chars().all(|c| "cxtrufvzjJapkhwO".contains(c))
    {
        first.text = format!("-{}", first.text);
    }
    let a = super::Args::parse(
        &words,
        &[
            "-f",
            "-C",
            "--file",
            "--directory",
            "-T",
            "-X",
            "--exclude",
            "--files-from",
            "--exclude-from",
        ],
    );
    let archive = a
        .value(&["-f", "--file"])
        .map(|w| w.text.clone())
        .unwrap_or_else(|| "stdin".into());
    let dir = a.value(&["-C", "--directory"]).map(|w| w.text.clone());
    let files = list(a.operands.iter().map(|w| cx.show(w)).collect());
    let archive_target = a.value(&["-f", "--file"]).map(|w| cx.target(w));
    let (phrase, short, inputs, outputs) = if a.has(&["-c", "--create"]) {
        let ins = a.operands.iter().map(|w| cx.target(w)).collect();
        (
            format!("pack {files} into {archive}"),
            format!("pack {archive}"),
            ins,
            archive_target.into_iter().collect(),
        )
    } else if a.has(&["-x", "--extract", "--get"]) {
        let into = dir
            .as_deref()
            .map(|d| format!(" into {d}"))
            .unwrap_or_default();
        let only = if files.is_empty() {
            String::new()
        } else {
            format!(" (only {files})")
        };
        (
            format!("unpack {archive}{into}{only}"),
            format!("unpack {archive}"),
            archive_target.into_iter().collect(),
            dir.map(|d| {
                vec![cx.target(&Word {
                    text: d,
                    dynamic: false,
                    glob: false,
                    span: cx.cmd.span,
                })]
            })
            .unwrap_or_default(),
        )
    } else if a.has(&["-t", "--list"]) {
        (
            format!("list the contents of {archive}"),
            format!("list {archive}"),
            archive_target.into_iter().collect(),
            vec![Target::Stdout],
        )
    } else if a.has(&["-r", "--append", "-u", "--update"]) {
        (
            format!("add {files} to {archive}"),
            format!("add to {archive}"),
            Vec::new(),
            archive_target.into_iter().collect(),
        )
    } else {
        (
            format!("work with the archive {archive}"),
            "tar".into(),
            Vec::new(),
            Vec::new(),
        )
    };
    op(Category::Archive, &phrase, &short)
        .inputs(inputs)
        .outputs(outputs)
}

fn compress(cx: &Cx) -> Operation {
    let a = cx.parse(&["-S", "--suffix", "-T", "--threads"]);
    let decompress = cx.name.starts_with("gun")
        || cx.name.starts_with("bun")
        || cx.name.starts_with("un")
        || a.has(&["-d", "--decompress", "--uncompress"]);
    let list_only = a.has(&["-l", "--list"]);
    let to_stdout = a.has(&["-c", "--stdout", "--to-stdout"]);
    let what = cx
        .source_phrase(&a.operands)
        .unwrap_or_else(|| "the input".into());
    let phrase = if list_only {
        format!("show compression details of {what}")
    } else if decompress {
        format!("decompress {what}")
    } else {
        format!("compress {what}")
    };
    let phrase = if to_stdout && !cx.in_pipe() {
        format!("{phrase} to stdout")
    } else {
        phrase
    };
    let keep = if a.has(&["-k", "--keep"]) {
        " (keeping the original)"
    } else {
        ""
    };
    op(
        Category::Archive,
        &format!("{phrase}{keep}"),
        if decompress { "decompress" } else { "compress" },
    )
    .inputs(cx.inputs(&a.operands))
    .outputs(if to_stdout || a.operands.is_empty() {
        vec![Target::Stdout]
    } else {
        Vec::new()
    })
}
