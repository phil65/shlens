//! Finding, listing, creating, moving and packing files.
//!
//! The option tables follow `--help` of GNU coreutils 9.7 and uutils coreutils 0.10.0 (the
//! two `ls`, `cp`, … of Linux), checked against both binaries: both read long options
//! abbreviated to an unambiguous prefix and options after operands. An option only one of
//! them has is in a table when the other doesn't give it another meaning (uutils' `cp -g`;
//! BSD's `ls -T`, a switch there and a value option here, is left out). Options the two
//! read differently are taken only with an attached value (`--context` of mkdir, cp and
//! mv, cp's `--no-preserve`: uutils takes the next word as the value, GNU as an operand).
//! An option not in a table leaves the command unknown, and so do options that run a
//! program (`split --filter`, `tar --to-command`) or whose effect on files shlens doesn't
//! describe (`tree -R`, `tar -g`). The other tools name their implementation and version
//! at their table.

use super::{Cx, EXACT, GNU, OpExt, Stdin, Syntax, list, op, q, sub_word, suffix};
use crate::ir::{Category, Details, Matching, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "find" => find(cx),
        "echo" => Some(echo(cx)),
        "pwd" => Some(
            op(
                Category::Print,
                "print the current folder",
                "current folder",
            )
            .outputs(vec![Target::Stdout]),
        ),
        "ls" => ls(cx),
        "tree" => tree(cx),
        "du" => du(cx),
        "stat" => info(cx, STAT, "show file details of", "file details"),
        "file" => file(cx),
        "readlink" => info(cx, READLINK, "resolve the path of", "resolve path"),
        "realpath" => info(cx, REALPATH, "resolve the path of", "resolve path"),
        "which" | "type" | "whereis" => locate(cx),
        "basename" | "dirname" => base_dir_name(cx),
        "printf" => printf(cx),
        "mkdir" => mkdir(cx),
        "mktemp" => mktemp(cx),
        "touch" => touch(cx),
        "rm" | "unlink" => rm(cx),
        "rmdir" => rmdir(cx),
        "cp" | "mv" | "ln" => copy_move(cx),
        "install" => install(cx),
        "dd" => dd(cx),
        "truncate" => truncate(cx),
        "shred" => shred(cx),
        "chmod" | "chown" | "chgrp" => chmod(cx),
        "tee" => tee(cx),
        "split" => split(cx),
        "tar" => tar(cx),
        "gzip" | "gunzip" | "bzip2" | "bunzip2" | "xz" | "unxz" | "zstd" | "unzstd" => compress(cx),
        "zip" => zip(cx),
        "unzip" => unzip(cx),
        "base64" | "base32" => base64(cx),
        _ => None,
    }
}

// ------------------------------------------------------------------ listing

/// `ls` of GNU coreutils 9.7 and uutils 0.10.0 (`--long` is uutils'; `-F` is a switch,
/// only `--classify` takes a value). Left out: `-T` (the tab size there, a switch in BSD
/// `ls` that leaves the next word an operand).
const LS: &str = "-a|--all -A|--almost-all --author -b|--escape --block-size= \
    -B|--ignore-backups -c -C --color=? -d|--directory -D|--dired -f -F --classify=? \
    --file-type --format= --full-time -g --group-directories-first -G|--no-group \
    -h|--human-readable --si -H|--dereference-command-line \
    --dereference-command-line-symlink-to-dir --hide= --hyperlink=? --indicator-style= \
    -i|--inode -I|--ignore= -k|--kibibytes -l|--long -L|--dereference -m \
    -n|--numeric-uid-gid -N|--literal -o -p -q|--hide-control-chars --show-control-chars \
    -Q|--quote-name --quoting-style= -r|--reverse -R|--recursive -s|--size -S --sort= \
    --time= --time-style= -t --tabsize= -u -U -v -w|--width= -x -X -Z|--context --zero -1 \
    --help --version";

fn ls(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, LS, GNU);
    let what = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
    let mut notes = Vec::new();
    if a.has(&["--long", "-g", "-o"]) {
        notes.push("with details");
    }
    if a.has(&["--all", "--almost-all", "-f"]) {
        notes.push("including hidden files");
    }
    if a.has(&["--recursive"]) {
        notes.push("recursively");
    }
    if a.has(&["-t"]) {
        notes.push("newest first");
    }
    if a.has(&["-S"]) {
        notes.push("largest first");
    }
    if a.has(&["--directory"]) {
        return Some(
            op(
                Category::Find,
                &format!("show the entry for {what}"),
                "list",
            )
            .inputs(cx.targets(&a.operands))
            .outputs(vec![Target::Stdout]),
        );
    }
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    Some(
        op(
            Category::Find,
            &format!("list {what}{notes}"),
            &format!("list {what}"),
        )
        .inputs(cx.targets(&a.operands))
        .outputs(vec![Target::Stdout]),
    )
}

/// tree 2.3.1 (`tree --help`; its own reader: exact long names, `--opt=v` or `--opt v`,
/// clusters, options anywhere). Left out: `-R` (writes a `00Tree.html` into folders),
/// `--fromfile` / `--fromtabfile` / `--fflinks` (the operands become listings to read),
/// `--opt-toggle` (options turn each other off).
const TREE: &str = "-a -d -l -f -x -L= -P= -I= --gitignore --gitfile= --ignore-case \
    --matchdirs --metafirst --prune --info --infofile= --noreport --charset= --filelimit= \
    --condense -o= -q -N -Q -p -u -g -s -h --si --du -D --timefmt= -F --inodes --device \
    --acl --selinux -v -t -c -U -r --dirsfirst --filesfirst --sort= -i -A -S -n -C \
    --compress= -X -J -H= -T= --nolinks --hintro= --houtro= --hyperlink --scheme= \
    --authority= --version --help";

fn tree(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, TREE, EXACT);
    let dir = cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here());
    let depth = a
        .value(&["-L"])
        .map(|d| format!(" ({} levels deep)", d.text))
        .unwrap_or_default();
    let mut phrase = format!("show the folder tree of {dir}{depth}");
    let mut outputs = vec![Target::Stdout];
    if let Some(f) = a.value(&["-o"]) {
        phrase = format!("write the folder tree of {dir}{depth} to {}", cx.show(f));
        outputs = vec![cx.target(f)];
    }
    Some(
        op(Category::Find, &phrase, "show tree")
            .inputs(cx.targets(&a.operands))
            .outputs(outputs),
    )
}

/// `du` of GNU coreutils 9.7 and uutils 0.10.0 (`-A` and `-v` are uutils').
const DU: &str = "-0|--null -a|--all -A|--apparent-size -B|--block-size= -b|--bytes \
    -c|--total -D|--dereference-args -d|--max-depth= --files0-from= -H \
    -h|--human-readable --inodes -k -L|--dereference -l|--count-links -m \
    -P|--no-dereference -S|--separate-dirs --si -s|--summarize -t|--threshold= --time=? \
    --time-style= -X|--exclude-from= --exclude= -x|--one-file-system -v|--verbose --help \
    --version";

fn du(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, DU, GNU);
    let (what, mut inputs) = match a.value(&["--files0-from"]) {
        Some(list) => (listed_phrase(cx, list), vec![listed(cx, list)]),
        None => (
            cx.files_phrase(&a.operands).unwrap_or_else(|| cx.here()),
            cx.targets(&a.operands),
        ),
    };
    if let Some(f) = a.value(&["--exclude-from"]) {
        inputs.push(cx.target(f));
    }
    let each = if a.has(&["--summarize"]) {
        ""
    } else {
        " and everything inside"
    };
    Some(
        op(
            Category::Find,
            &format!("measure the size of {what}{each}"),
            "disk usage",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

/// A file that lists names (`--files0-from=F`; `-` is the standard input).
/// "the files listed in F" (`-`: the input).
fn listed_phrase(cx: &Cx, w: &Word) -> String {
    if w.text == "-" && !w.dynamic {
        "the files listed in the input".into()
    } else {
        format!("the files listed in {}", cx.show(w))
    }
}

fn listed(cx: &Cx, w: &Word) -> Target {
    if w.text == "-" && !w.dynamic {
        cx.stdin_target()
    } else {
        cx.target(w)
    }
}

/// `stat` of GNU coreutils 9.7 and uutils 0.10.0.
const STAT: &str = "-L|--dereference -f|--file-system --cached= -c|--format= --printf= \
    -t|--terse --help --version";

/// `readlink` of GNU coreutils 9.7 and uutils 0.10.0.
const READLINK: &str = "-f|--canonicalize -e|--canonicalize-existing \
    -m|--canonicalize-missing -n|--no-newline -q|--quiet -s|--silent -v|--verbose \
    -z|--zero --help --version";

/// `realpath` of GNU coreutils 9.7 and uutils 0.10.0 (`-E` is uutils').
const REALPATH: &str = "-E|--canonicalize -e|--canonicalize-existing \
    -m|--canonicalize-missing -L|--logical -P|--physical -q|--quiet --relative-to= \
    --relative-base= -s|--strip|--no-symlinks -z|--zero --help --version";

fn info(cx: &Cx, table: &'static str, verb: &str, short: &str) -> Option<Operation> {
    let a = args!(cx, table, GNU);
    let what = cx
        .files_phrase(&a.operands)
        .unwrap_or_else(|| "the input".into());
    Some(
        op(Category::Find, &format!("{verb} {what}"), short)
            .inputs(cx.targets(&a.operands))
            .outputs(vec![Target::Stdout]),
    )
}

/// file 5.46 (getopt_long). Left out: `-C` (compiles the magic file into `*.mgc`).
const FILE: &str = "--help -v|--version -m|--magic-file= -z|--uncompress \
    -Z|--uncompress-noreport -b|--brief -c|--checking-printout -e|--exclude= \
    --exclude-quiet= -f|--files-from= -F|--separator= -i|--mime --apple --extension \
    --mime-type --mime-encoding -k|--keep-going -l|--list -L|--dereference \
    -h|--no-dereference -n|--no-buffer -N|--no-pad -0|--print0 -p|--preserve-date \
    -P|--parameter= -r|--raw -s|--special-files -S|--no-sandbox -d|--debug";

fn file(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, FILE, GNU);
    let mut what = cx.files_phrase(&a.operands);
    let mut inputs = cx.targets(&a.operands);
    if let Some(list) = a.value(&["--files-from"]) {
        let listed_phrase = listed_phrase(cx, list);
        what = Some(match what {
            Some(w) => format!("{w} and {listed_phrase}"),
            None => listed_phrase,
        });
        inputs.push(listed(cx, list));
    }
    let what = what.unwrap_or_else(|| "the input".into());
    Some(
        op(
            Category::Find,
            &format!("detect the file type of {what}"),
            "file type",
        )
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

/// `which` of debianutils (`-a`, `-s`) and of GNU which 2.21 (the long options, from its
/// documentation); bash's `type` (a builtin: short options before the names); `whereis`
/// of util-linux 2.42 (left out: `-B`, `-M`, `-S`, which take folders up to `-f`).
const WHICH: &str = "-a|--all -s --skip-alias --skip-functions --skip-dot --skip-tilde \
    --show-dot --show-tilde --tty-only -i|--read-alias --read-functions -v|-V|--version \
    --help";
const TYPE: &str = "-a -f -p -P -t --help";
const WHEREIS: &str = "-b -m -s -u -l -g -h|--help -V|--version";

/// A bash builtin: short options only, up to the first word that is none.
const BUILTIN: Syntax = Syntax {
    abbreviate: false,
    permute: false,
    negate: false,
};

fn locate(cx: &Cx) -> Option<Operation> {
    let a = match cx.name {
        "which" => args!(cx, WHICH, GNU),
        "type" => args!(cx, TYPE, BUILTIN),
        _ => args!(cx, WHEREIS, GNU),
    };
    let names = list(a.operands.iter().map(|w| q(&w.text)).collect());
    Some(
        op(
            Category::Find,
            &format!("locate the command {names}"),
            "locate command",
        )
        .outputs(vec![Target::Stdout]),
    )
}

/// `basename` / `dirname` of GNU coreutils 9.7 and uutils 0.10.0.
const BASENAME: &str = "-a|--multiple -s|--suffix= -z|--zero --help --version";
const DIRNAME: &str = "-z|--zero --help --version";

fn base_dir_name(cx: &Cx) -> Option<Operation> {
    let basename = cx.name == "basename";
    let a = args!(cx, if basename { BASENAME } else { DIRNAME }, GNU);
    // `basename NAME [SUFFIX]`: without `-a` / `-s` the second operand is a suffix.
    let names: &[&Word] = if basename && !a.has(&["--multiple", "--suffix"]) {
        &a.operands[..a.operands.len().min(1)]
    } else {
        &a.operands
    };
    let what = cx.files_phrase(names).unwrap_or_else(|| "the input".into());
    let (phrase, short) = if basename {
        (format!("get the file name of {what}"), "file name")
    } else {
        (format!("get the parent folder of {what}"), "parent folder")
    };
    Some(op(Category::Transform, &phrase, short).outputs(vec![Target::Stdout]))
}

/// bash's `printf` builtin (`-v VAR`); coreutils' `printf` takes no options but `--help`
/// and `--version`.
const PRINTF: &str = "-v= --help";

fn printf(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, PRINTF, BUILTIN);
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
    Some(op(Category::Print, &phrase, "print").outputs(outputs))
}

// ------------------------------------------------------------------ creating and deleting

/// `mkdir` of GNU coreutils 9.7 and uutils 0.10.0.
const MKDIR: &str = "-m|--mode= -p|--parents -v|--verbose -Z --context=? --help --version";

fn mkdir(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, MKDIR, GNU);
    if a.detached(&["--context"]) {
        return None;
    }
    let dirs = list(a.operands.iter().map(|w| cx.show(w)).collect());
    let noun = if a.operands.len() > 1 {
        "folders"
    } else {
        "folder"
    };
    Some(
        op(
            Category::Write,
            &format!("create {noun} {dirs}"),
            &format!("create {dirs}"),
        )
        .outputs(cx.targets(&a.operands)),
    )
}

/// `mktemp` of GNU coreutils 9.7 and uutils 0.10.0 (`-p DIR`, but `--tmpdir[=DIR]`).
const MKTEMP: &str = "-d|--directory -u|--dry-run -q|--quiet --suffix= -p= --tmpdir=? -t \
    --help --version";

fn mktemp(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, MKTEMP, GNU);
    let what = if a.has(&["--directory"]) {
        "folder"
    } else {
        "file"
    };
    Some(
        op(
            Category::Write,
            &format!("create a temporary {what}"),
            &format!("temp {what}"),
        )
        .outputs(vec![Target::Stdout]),
    )
}

/// `touch` of GNU coreutils 9.7 and uutils 0.10.0.
const TOUCH: &str = "-a -c|--no-create -d|--date= -f -h|--no-dereference -m \
    -r|--reference= -t= --time= --help --version";

fn touch(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, TOUCH, GNU);
    let files = cx.files_phrase(&a.operands).unwrap_or_default();
    let inputs = a
        .value(&["--reference"])
        .map(|r| vec![cx.target(r)])
        .unwrap_or_default();
    Some(
        op(
            Category::Write,
            &format!("create {files} or update its timestamp"),
            &format!("touch {files}"),
        )
        .inputs(inputs)
        .outputs(cx.targets(&a.operands)),
    )
}

/// `rm` / `unlink` of GNU coreutils 9.7 and uutils 0.10.0 (`-g` is uutils').
const RM: &str = "-f|--force -i -I --interactive=? --one-file-system --no-preserve-root \
    --preserve-root=? -r|-R|--recursive -d|--dir -v|--verbose -g|--progress --help --version";
const UNLINK: &str = "--help --version";

fn rm(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, if cx.name == "rm" { RM } else { UNLINK }, GNU);
    let files = cx.files_phrase(&a.operands).unwrap_or_default();
    let rec = if a.has(&["--recursive"]) {
        " (with everything inside)"
    } else {
        ""
    };
    Some(
        op(
            Category::Delete,
            &format!("delete {files}{rec}"),
            &format!("delete {files}"),
        )
        .inputs(Vec::new())
        .outputs(cx.deleted_targets(&a.operands)),
    )
}

/// `rmdir` of GNU coreutils 9.7 and uutils 0.10.0.
const RMDIR: &str = "--ignore-fail-on-non-empty -p|--parents -v|--verbose --help --version";

fn rmdir(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, RMDIR, GNU);
    let files = cx.files_phrase(&a.operands).unwrap_or_default();
    let mut outputs = cx.deleted_targets(&a.operands);
    let mut phrase = format!("delete the empty folder {files}");
    // `-p a/b/c` also deletes `a/b` and `a` when they are left empty.
    if a.has(&["--parents"]) {
        phrase.push_str(" and its empty parents");
        for w in &a.operands {
            if w.may_split() || w.dynamic {
                continue;
            }
            let mut p = w.text.trim_end_matches('/');
            while let Some((parent, _)) = p.rsplit_once('/') {
                let parent = parent.trim_end_matches('/');
                if parent.is_empty() || parent == "." {
                    break;
                }
                outputs.push(cx.target(&sub_word(w, parent)));
                p = parent;
            }
        }
    }
    Some(op(Category::Delete, &phrase, &format!("delete {files}")).outputs(outputs))
}

/// `chmod` / `chown` / `chgrp` of GNU coreutils 9.7 and uutils 0.10.0.
const CHMOD: &str = "-c|--changes -f|--silent|--quiet -v|--verbose --dereference \
    -h|--no-dereference --no-preserve-root --preserve-root --reference= -R|--recursive -H \
    -L -P --help --version";
const CHOWN: &str = "-c|--changes -f|--silent|--quiet -v|--verbose --dereference \
    -h|--no-dereference --from= --no-preserve-root --preserve-root --reference= \
    -R|--recursive -H -L -P --help --version";

/// A symbolic mode that starts with a dash (`chmod -x f`, `chmod -w,o+r f`): both
/// implementations take it as the mode, not as options.
fn dash_mode(t: &str) -> bool {
    t.strip_prefix('-').is_some_and(|m| {
        !m.is_empty()
            && !m.starts_with('-')
            && m.chars().all(|c| "rwxXstugoa+-=,01234567".contains(c))
    })
}

fn chmod(cx: &Cx) -> Option<Operation> {
    // The first word before `--` that is a mode with a dash is the mode (also after an
    // operand: both chmods read `chmod 644 -x f` as the mode `-x` for 644 and f); the
    // options are read from the others.
    let mode_at = (cx.name == "chmod")
        .then(|| {
            cx.args
                .iter()
                .take_while(|w| w.text != "--" || w.dynamic)
                .position(|w| !w.dynamic && !w.may_split() && dash_mode(&w.text))
        })
        .flatten();
    let words: Vec<Word> = cx
        .args
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != mode_at)
        .map(|(_, w)| w.clone())
        .collect();
    let table = if cx.name == "chmod" { CHMOD } else { CHOWN };
    let a = args!(cx, &words, table, GNU);
    let mut files = a.operands.clone();
    let reference = a.value(&["--reference"]);
    let mode = match (mode_at, reference) {
        (Some(i), None) => Some(cx.args[i].text.clone()),
        (Some(_), Some(_)) => return None,
        (None, Some(_)) => None,
        (None, None) if files.is_empty() => return None,
        (None, None) => Some(files.remove(0).text.clone()),
    };
    let names = cx.files_phrase(&files).unwrap_or_default();
    let rec = if a.has(&["--recursive"]) {
        " (with everything inside)"
    } else {
        ""
    };
    let phrase = match (cx.name, mode.as_deref(), reference) {
        (_, _, Some(r)) if cx.name == "chmod" => {
            format!("copy the permissions of {} to {names}{rec}", cx.show(r))
        }
        (_, _, Some(r)) => format!("copy the owner of {} to {names}{rec}", cx.show(r)),
        ("chmod", Some("+x" | "u+x" | "a+x"), None) => format!("make {names} executable{rec}"),
        ("chmod", Some(m), None) => format!("set permissions of {names} to {}{rec}", q(m)),
        (_, Some(m), None) => format!("change the owner of {names} to {}{rec}", q(m)),
        (_, None, None) => return None,
    };
    let inputs = reference.map(|r| vec![cx.target(r)]).unwrap_or_default();
    Some(
        op(Category::Write, &phrase, "permissions")
            .inputs(inputs)
            .outputs(cx.targets(&files)),
    )
}

/// `install` of GNU coreutils 9.7 and uutils 0.10.0 (`-U` / `--unprivileged` is uutils').
/// Left out: `--strip-program` (runs an arbitrary program).
const INSTALL: &str = "--backup=? -b -c -C|--compare -d|--directory -D --debug -g|--group= \
    -m|--mode= -o|--owner= -p|--preserve-timestamps -s|--strip -S|--suffix= \
    -t|--target-directory= -T|--no-target-directory -v|--verbose -P|--preserve-context \
    -Z --context=? -U|--unprivileged --help --version";

fn install(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, INSTALL, GNU);
    if a.detached(&["--context"]) {
        return None;
    }
    let mut notes = Vec::new();
    if let Some(m) = a.value(&["--mode"]) {
        notes.push(format!("mode {}", q(&m.text)));
    }
    if let Some(o) = a.value(&["--owner"]) {
        notes.push(format!("owner {}", q(&o.text)));
    }
    if let Some(g) = a.value(&["--group"]) {
        notes.push(format!("group {}", q(&g.text)));
    }
    if a.has(&["--strip"]) {
        notes.push("stripped".into());
    }
    let note = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    if a.has(&["--directory"]) {
        if a.has(&["--target-directory", "--no-target-directory"]) {
            return None;
        }
        let dirs = cx.files_phrase(&a.operands)?;
        let noun = if a.operands.len() > 1 {
            "folders"
        } else {
            "folder"
        };
        let outputs = if a.operands.is_empty() && cx.io.args_from_stdin {
            vec![Target::Stdin]
        } else {
            cx.targets(&a.operands)
        };
        return Some(
            op(
                Category::Write,
                &format!("create {noun} {dirs}{note}"),
                &format!("create {dirs}"),
            )
            .outputs(outputs),
        );
    }
    let target_dir = a.value(&["--target-directory"]);
    if target_dir.is_some() && a.has(&["--no-target-directory"]) {
        return None;
    }
    if target_dir.is_none() && a.operands.last().is_some_and(|w| super::may_split(w)) {
        return None;
    }
    let (sources, dest): (Vec<&Word>, &Word) = match target_dir {
        Some(t) => {
            if a.operands.is_empty() && !cx.io.args_from_stdin {
                return None;
            }
            (a.operands.clone(), t)
        }
        None => {
            if a.operands.len() < 2 || (a.has(&["--no-target-directory"]) && a.operands.len() != 2)
            {
                return None;
            }
            let (last, rest) = a.operands.split_last()?;
            (rest.to_vec(), *last)
        }
    };
    let backup = a.has(&["-b", "--suffix"])
        || a.flags.iter().any(|(f, v)| {
            f == "--backup"
                && v.as_ref()
                    .is_none_or(|v| v.dynamic || !matches!(v.text.as_str(), "none" | "off"))
        });
    let backup = if backup {
        ", keeping backups of replaced files"
    } else {
        ""
    };
    let src = cx.files_phrase(&sources).unwrap_or_default();
    let dst = cx.show(dest);
    let inputs = if sources.is_empty() && cx.io.args_from_stdin {
        vec![Target::Stdin]
    } else {
        cx.targets(&sources)
    };
    Some(
        op(
            Category::Write,
            &format!("install {src} to {dst}{note}{backup}"),
            &format!("install {src}"),
        )
        .inputs(inputs)
        .outputs(vec![cx.target(dest)]),
    )
}

/// `dd` of GNU coreutils 9.7 and uutils 0.10.0 (`KEY=VALUE` operands).
const DD_KEYS: &[&str] = &[
    "bs", "cbs", "conv", "count", "ibs", "if", "iflag", "iseek", "obs", "of", "oflag", "oseek",
    "seek", "skip", "status",
];

fn dd(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let mut input: Option<Word> = None;
    let mut output: Option<Word> = None;
    let mut bs: Option<Word> = None;
    let mut count: Option<Word> = None;
    let mut has_conv = false;
    for w in cx.args {
        if w.text == "--help" && !w.dynamic && !w.may_split() {
            return Some(super::system::help_op(cx.name));
        }
        if w.text == "--version" && !w.dynamic && !w.may_split() {
            return Some(super::system::version_op(cx.name));
        }
        if super::may_split(w) {
            return None;
        }
        let (key, val) = w.text.split_once('=')?;
        if (w.dynamic && key.contains(['$', '`']))
            || cx
                .io
                .placeholder
                .as_ref()
                .is_some_and(|(tok, _)| key.contains(tok.as_str()))
        {
            return None;
        }
        if !DD_KEYS.contains(&key) {
            return None;
        }
        let v = sub_word(w, val);
        match key {
            "if" => input = Some(v),
            "of" => output = Some(v),
            "bs" => bs = Some(v),
            "count" => count = Some(v),
            "conv" => has_conv = true,
            _ => {}
        }
    }
    let src = match &input {
        Some(w) => cx.show(w),
        None => cx.source_phrase(&[]).unwrap_or_else(|| "the input".into()),
    };
    let inputs = match &input {
        Some(w) if super::is_device(w) => Vec::new(),
        Some(w) => vec![cx.target(w)],
        None => vec![cx.stdin_target()],
    };
    let (category, dst, outputs) = match &output {
        Some(w) if super::is_device(w) => {
            (Category::Read, format!(" to {}", cx.show(w)), Vec::new())
        }
        Some(w) => (
            Category::Write,
            format!(" to {}", cx.show(w)),
            vec![cx.target(w)],
        ),
        None => (
            if has_conv {
                Category::Transform
            } else {
                Category::Read
            },
            String::new(),
            vec![Target::Stdout],
        ),
    };
    let size = match (count.as_ref(), bs.as_ref()) {
        (Some(c), Some(b)) => {
            let blocks = if c.text == "1" { "block" } else { "blocks" };
            format!(" ({} {blocks} of {})", c.text, b.text)
        }
        (Some(c), None) => {
            let blocks = if c.text == "1" { "block" } else { "blocks" };
            format!(" ({} {blocks})", c.text)
        }
        (None, Some(b)) => format!(" (block size {})", b.text),
        (None, None) => String::new(),
    };
    Some(
        op(
            category,
            &format!("copy {src}{dst}{size}"),
            &format!("copy {src}"),
        )
        .inputs(inputs)
        .outputs(outputs),
    )
}

/// `truncate` of GNU coreutils 9.7 and uutils 0.10.0.
const TRUNCATE: &str = "-c|--no-create -o|--io-blocks -r|--reference= -s|--size= \
    --help --version";

fn truncate(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, TRUNCATE, GNU);
    let size = a.value(&["--size"]);
    let reference = a.value(&["--reference"]);
    if size.is_none() && reference.is_none() {
        return None;
    }
    let files = cx.files_phrase(&a.operands)?;
    let phrase = match (size, reference) {
        (Some(s), None) if s.text == "0" && !s.dynamic => format!("empty {files}"),
        (Some(s), None) if s.text.starts_with(['+', '-', '<', '>', '/', '%']) => {
            format!("resize {files} ({})", s.text)
        }
        (Some(s), None) => format!("set the size of {files} to {}", s.text),
        (None, Some(r)) => format!("set the size of {files} to match {}", cx.show(r)),
        (Some(s), Some(r)) => {
            format!(
                "set the size of {files} to match {} ({})",
                cx.show(r),
                s.text
            )
        }
        (None, None) => return None,
    };
    let inputs = reference.map(|r| vec![cx.target(r)]).unwrap_or_default();
    let outputs = if a.operands.is_empty() && cx.io.args_from_stdin {
        vec![Target::Stdin]
    } else {
        cx.targets(&a.operands)
    };
    Some(
        op(Category::Write, &phrase, &format!("truncate {files}"))
            .inputs(inputs)
            .outputs(outputs),
    )
}

/// `shred` of GNU coreutils 9.7 and uutils 0.10.0.
const SHRED: &str = "-f|--force -n|--iterations= --random-source= -s|--size= -u --remove=? \
    -v|--verbose -x|--exact -z|--zero --help --version";

fn shred(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, SHRED, GNU);
    if let Some(how) = a.value(&["--remove"])
        && !how.dynamic
        && !matches!(how.text.as_str(), "unlink" | "wipe" | "wipesync")
    {
        return None;
    }
    let files = cx.files_phrase(&a.operands)?;
    let mut notes = Vec::new();
    if let Some(n) = a.value(&["--iterations"]) {
        let passes = if n.text == "1" { "pass" } else { "passes" };
        notes.push(format!("{} {passes}", n.text));
    }
    if a.has(&["--zero"]) {
        notes.push("then zeros".into());
    }
    let note = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let inputs = a
        .value(&["--random-source"])
        .map(|r| vec![cx.target(r)])
        .unwrap_or_default();
    let remove = a.has(&["-u", "--remove"]);
    if remove {
        Some(
            op(
                Category::Delete,
                &format!("overwrite and delete {files}{note}"),
                &format!("shred {files}"),
            )
            .inputs(inputs)
            .outputs(cx.deleted_targets(&a.operands)),
        )
    } else {
        let outputs = if a.operands.is_empty() && cx.io.args_from_stdin {
            vec![Target::Stdin]
        } else {
            cx.targets(&a.operands)
        };
        Some(
            op(
                Category::Edit,
                &format!("overwrite {files} with random data{note}"),
                &format!("shred {files}"),
            )
            .inputs(inputs)
            .outputs(outputs),
        )
    }
}

/// `tee` of GNU coreutils 9.7 and uutils 0.10.0.
const TEE: &str = "-a|--append -i|--ignore-interrupts -p --output-error=? --help --version";

fn tee(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, TEE, GNU);
    let files = cx.files_phrase(&a.operands).unwrap_or_default();
    let verb = if a.has(&["--append"]) {
        "append"
    } else {
        "write"
    };
    let mut outputs = cx.targets(&a.operands);
    outputs.push(Target::Stdout);
    Some(
        op(
            Category::Write,
            &format!("{verb} the input to {files} and pass it on"),
            &format!("{verb} {files}"),
        )
        .inputs(vec![cx.stdin_target()])
        .outputs(outputs),
    )
}

/// `split` of GNU coreutils 9.7 and uutils 0.10.0. Left out: `--filter` (runs a command
/// for each piece).
const SPLIT: &str = "-a|--suffix-length= --additional-suffix= -b|--bytes= \
    -C|--line-bytes= -d --numeric-suffixes=? -x --hex-suffixes=? -e|--elide-empty-files \
    -l|--lines= -n|--number= -t|--separator= -u|--unbuffered --verbose --help --version";

fn split(cx: &Cx) -> Option<Operation> {
    let a = args!(cx, SPLIT, GNU);
    // `split [FILE [PREFIX]]`
    if a.operands.len() > 2 {
        return None;
    }
    let mut input: Vec<&Word> = a.operands.iter().take(1).copied().collect();
    super::dash_files(&mut input, 0);
    let src = cx
        .source_phrase(&input)
        .unwrap_or_else(|| "the input".into());
    let by = if let Some(l) = a.value(&["--lines"]) {
        format!(" of {} lines", l.text)
    } else if let Some(b) = a.value(&["--bytes"]) {
        format!(" of {}", b.text)
    } else if let Some(n) = a.value(&["--number"]) {
        format!(" ({} parts)", n.text)
    } else {
        String::new()
    };
    let chunk_to_stdout = a.value(&["--number"]).is_some_and(|n| {
        if n.dynamic {
            return false;
        }
        let parts: Vec<&str> = n.text.split('/').collect();
        parts.len() == 3 || (parts.len() == 2 && !matches!(parts[0], "l" | "r"))
    });
    let outputs = if chunk_to_stdout {
        vec![Target::Stdout]
    } else {
        let extra = a.value(&["--additional-suffix"]);
        let suffix = extra.map_or("", |w| w.text.as_str());
        let pattern = match a.operands.get(1).copied() {
            Some(p) => Word {
                text: format!("{}*{suffix}", p.text),
                dynamic: p.dynamic || extra.is_some_and(|w| w.dynamic),
                glob: true,
                braces: false,
                quoted: false,
                span: p.span,
            },
            None => Word {
                text: format!("x*{suffix}"),
                dynamic: extra.is_some_and(|w| w.dynamic),
                glob: true,
                braces: false,
                quoted: false,
                span: cx.cmd.span,
            },
        };
        vec![cx.target(&pattern)]
    };
    Some(
        op(
            Category::Write,
            &format!("split {src} into pieces{by}"),
            "split",
        )
        .inputs(cx.inputs(&input))
        .outputs(outputs),
    )
}

fn base64(cx: &Cx) -> Option<Operation> {
    /// `base64` / `base32` of GNU coreutils 9.7 and uutils 0.10.0 (`-D` is uutils' and
    /// BSD's decode).
    const BASE64: &str = "-d|-D|--decode -i|--ignore-garbage -w|--wrap= --help --version";
    let a = args!(cx, BASE64, GNU);
    let what = cx
        .source_phrase(&a.operands)
        .unwrap_or_else(|| "the input".into());
    let enc = cx.name.trim_start_matches("base");
    let phrase = if a.has(&["--decode"]) {
        format!("decode {what} from base{enc}")
    } else {
        format!("encode {what} as base{enc}")
    };
    Some(
        op(Category::Archive, &phrase, &format!("base{enc}"))
            .inputs(cx.inputs(&a.operands))
            .outputs(vec![Target::Stdout]),
    )
}

fn echo(cx: &Cx) -> Operation {
    // External `/bin/echo` (or `env echo`, `sudo echo`, …) answers a lone `--help` /
    // `--version`; bash's builtin (`echo`, `builtin echo`, `command echo`) prints them.
    let external = cx.cmd.argv.first().is_some_and(|w| w.text.contains('/'))
        || cx
            .cmd
            .wrappers
            .iter()
            .any(|w| !matches!(w.name.as_str(), "builtin" | "command" | "time"));
    if external
        && let [w] = cx.args
        && !w.dynamic
        && !w.may_split()
    {
        if w.text == "--help" {
            return super::system::help_op(cx.name);
        }
        if w.text == "--version" {
            return super::system::version_op(cx.name);
        }
    }
    let mut no_newline = false;
    let mut i = 0;
    while let Some(w) = cx.args.get(i) {
        let Some(flags) = w.text.strip_prefix('-') else {
            break;
        };
        if w.dynamic
            || super::may_split(w)
            || flags.is_empty()
            || !flags.chars().all(|c| matches!(c, 'n' | 'e' | 'E'))
        {
            break;
        }
        if flags.contains('n') {
            no_newline = true;
        }
        i += 1;
    }
    let words: Vec<String> = cx.args[i..]
        .iter()
        .map(|w| {
            if cx.holds_placeholder(w) {
                cx.show(w)
            } else {
                w.text.clone()
            }
        })
        .collect();
    let text = words.join(" ");
    let phrase = if text.is_empty() && cx.io.args_from_stdin {
        "join the input into one line".to_string()
    } else if text.is_empty() && no_newline {
        "print nothing".to_string()
    } else if text.is_empty() {
        "print an empty line".to_string()
    } else {
        format!("print {}", q(&text))
    };
    op(Category::Print, &phrase, "print").outputs(vec![Target::Stdout])
}

/// One command run by `find -exec` / `-execdir` / `-ok` / `-okdir`.
pub(crate) struct FindExec {
    pub argv: Vec<Word>,
    /// `-execdir` / `-okdir` run in each matched file's folder, not in `find`'s cwd.
    pub in_match_dir: bool,
}

/// A parsed `find` command line (GNU findutils 4.10.0).
struct FindExpr<'a> {
    paths: Vec<&'a Word>,
    files0_from: Option<&'a Word>,
    names: Vec<String>,
    file_type: Option<String>,
    max_depth: Option<String>,
    /// `-mindepth N` with N ≥ 1: the start folder itself never matches.
    skips_start: bool,
    /// Time, size, permission and emptiness conditions, as phrases.
    extra: Vec<String>,
    excluded: Vec<String>,
    /// A filter shlens doesn't put in the phrase (so the command is still filtered).
    other_filter: bool,
    delete: bool,
    /// Files written by `-fprint`, `-fprint0`, `-fprintf`, `-fls`.
    writes: Vec<&'a Word>,
    /// Commands run by `-exec`, `-execdir`, `-ok`, `-okdir`.
    execs: Vec<FindExec>,
    /// Explicit stdout-printing action (`-print`, `-print0`, `-printf`, `-ls`).
    explicit_stdout: bool,
    /// The output is the list of found paths (no `-exec`, `-printf`, `-ls`, `-fprint*`, …).
    lists_paths: bool,
    help: bool,
    version: bool,
    shape: FindShape,
}

/// What the flat lists of tests in [`FindExpr`] leave out.
#[derive(Default)]
struct FindShape {
    /// The words between the `-o` outside parentheses.
    branches: Vec<std::ops::Range<usize>>,
    /// The lists can't say which entries the action gets: it stands under a `!` or next
    /// to an `-o` in parentheses, tests other than names are joined by one, or a `,`.
    unclear: bool,
    /// The only test is one name (or a list of them, `\( -name a -o -name b \)`).
    one_name: bool,
    /// The same, with any `-type`.
    one_name_typed: bool,
    prunes: bool,
    quits: bool,
    /// `-name '*.py' -o -delete`: everything the branch in front does not match.
    unfiltered: bool,
}

/// Parentheses of a `find` expression, or the whole of it.
#[derive(Default)]
struct FindGroup {
    negated: bool,
    or: bool,
    /// An action other than `-prune`.
    action: bool,
    /// Tests joined by "and" since the last `-o`, and the most of them.
    tests: usize,
    most: usize,
    /// Tests that are no name (or a negated one), `-type` left out; and those.
    others: usize,
    types: usize,
}

impl FindGroup {
    fn test(&mut self) {
        self.tests += 1;
        self.most = self.most.max(self.tests);
    }

    /// Only names, each on its own.
    fn names(&self) -> bool {
        self.most == 1 && self.others == 0 && self.types == 0
    }

    fn unclear(&self) -> bool {
        self.or && (self.action || self.most > 1 || self.others + self.types > 0)
            || self.negated && (self.action || self.most > 1)
    }
}

impl<'a> FindExpr<'a> {
    fn parse(args: &'a [Word]) -> Option<Self> {
        Self::parse_inner(args).ok()
    }

    /// The command line, with the tests that hold for what its action gets (see
    /// [`FindExpr::parse_flat`] for the errors).
    fn parse_inner(args: &'a [Word]) -> Result<Self, bool> {
        let mut e = Self::parse_flat(args)?;
        if e.shape.unfiltered {
            return Ok(e);
        }
        if e.shape.branches.len() < 2 {
            if e.shape.unclear {
                e.unfilter();
            }
            return Ok(e);
        }
        let branches = e
            .shape
            .branches
            .iter()
            .map(|r| Self::parse_flat(&args[r.clone()]))
            .collect::<Result<Vec<_>, _>>()?;
        // The branches whose entries are described: with the action, without one (find
        // then prints what matches) all that do not prune.
        let acts = |f: &dyn Fn(&Self) -> bool| branches.iter().any(f);
        let deletes = |b: &Self| b.delete;
        let runs = |b: &Self| b.delete || !b.execs.is_empty();
        let any = |b: &Self| runs(b) || !b.writes.is_empty() || b.explicit_stdout || b.shape.quits;
        let none = |b: &Self| !b.shape.prunes;
        let of: &dyn Fn(&Self) -> bool = if e.execs.is_empty() && acts(&deletes) {
            &deletes
        } else if acts(&runs) {
            &runs
        } else if acts(&any) {
            &any
        } else {
            &none
        };
        // `-prune` does nothing with `-depth`.
        let depth = args
            .iter()
            .any(|w| matches!(w.text.as_str(), "-depth" | "-d"));
        let chosen: Vec<usize> = (0..branches.len()).filter(|i| of(&branches[*i])).collect();
        e.unfilter();
        match chosen.as_slice() {
            [] => {}
            [at] => {
                let mut unclear = branches[*at].shape.unclear;
                // It gets what no branch in front of it matched.
                let mut skipped = Vec::new();
                for b in &branches[..*at] {
                    let clear = if b.shape.prunes {
                        b.shape.one_name_typed && !depth
                    } else {
                        b.shape.one_name && !any(b)
                    };
                    if clear {
                        skipped.extend(b.names.iter().cloned());
                    } else {
                        unclear = true;
                    }
                }
                let b = &branches[*at];
                e.excluded = skipped;
                if !b.shape.unclear {
                    e.names = b.names.clone();
                    e.file_type = b.file_type.clone();
                    e.extra = b.extra.clone();
                    e.excluded.extend(b.excluded.iter().cloned());
                    e.other_filter = b.other_filter || unclear;
                }
            }
            several => {
                // Names only: any of them.
                let skips = branches[..several[0]]
                    .iter()
                    .all(|b| b.shape.prunes && b.shape.one_name_typed && !depth);
                if skips && several.iter().all(|i| branches[*i].shape.one_name) {
                    for b in &branches[..several[0]] {
                        e.excluded.extend(b.names.iter().cloned());
                    }
                    for i in several {
                        e.names.extend(branches[*i].names.iter().cloned());
                    }
                    e.other_filter = false;
                }
            }
        }
        Ok(e)
    }

    /// Forgets the tests: some entries match, not known which.
    fn unfilter(&mut self) {
        self.names.clear();
        self.file_type = None;
        self.extra.clear();
        self.excluded.clear();
        self.other_filter = true;
    }

    /// `Err(true)` when an `-exec`/`-execdir`/`-ok`/`-okdir` is missing its `;`/`+`
    /// terminator; `Err(false)` for any other unknown or malformed predicate.
    ///
    /// The tests are collected in flat lists, also of several `-o` branches.
    fn parse_flat(args: &'a [Word]) -> Result<Self, bool> {
        use super::search::next_value;
        let next = |args: &'a [Word], i: &mut usize| next_value(args, i).ok_or(false);
        // Leading global options (`-H`, `-L`, `-P`, `-Olevel`, `-D debugopts`), up to `--`
        // or the first non-global word.
        let mut i = 0;
        while let Some(w) = args.get(i) {
            let t = w.text.as_str();
            if t == "--" && !w.dynamic && !w.may_split() {
                i += 1;
                break;
            }
            if matches!(t, "-L" | "-H" | "-P")
                || t.strip_prefix("-O")
                    .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
            {
                if super::shell_changes(w, t) || super::may_split(w) {
                    return Err(false);
                }
                i += 1;
                continue;
            }
            if t == "-D" {
                if super::shell_changes(w, t) || super::may_split(w) {
                    return Err(false);
                }
                i += 1;
                let _ = next(args, &mut i)?;
                continue;
            }
            break;
        }
        let mut e = FindExpr {
            paths: Vec::new(),
            files0_from: None,
            names: Vec::new(),
            file_type: None,
            max_depth: None,
            skips_start: false,
            extra: Vec::new(),
            excluded: Vec::new(),
            other_filter: false,
            delete: false,
            writes: Vec::new(),
            execs: Vec::new(),
            explicit_stdout: false,
            lists_paths: true,
            help: false,
            version: false,
            shape: FindShape::default(),
        };
        while let Some(w) = args.get(i) {
            if is_find_expr(&w.text) {
                break;
            }
            // A dynamic or globbing start path could expand to `-delete` or `-exec`
            // (e.g. `find . $EXPR`, `find *`, `find {.,-delete}`).
            if find_path_could_start_expr(w) {
                return Err(false);
            }
            e.paths.push(w);
            i += 1;
        }
        let mut depth: usize = 0;
        let mut negate = false;
        let mut negated_depths: Vec<usize> = Vec::new();
        let mut branch_filtered = false;
        let mut prev_was_prune = false;
        let mut unfiltered_delete = false;
        let mut branch = i;
        let mut groups = vec![FindGroup::default()];
        while let Some(w) = args.get(i) {
            let t = w.text.as_str();
            if super::shell_changes(w, t) || super::may_split(w) {
                return Err(false);
            }
            i += 1;
            let eff_neg = negate || !negated_depths.is_empty();
            let was_prune = prev_was_prune;
            prev_was_prune = false;
            let nested = groups.len() > 1;
            let group = groups.last_mut().ok_or(false)?;
            match t {
                "-name" | "-iname" | "-path" | "-ipath" | "-wholename" | "-iwholename"
                | "-regex" | "-iregex" => {
                    group.test();
                    group.others += usize::from(negate);
                }
                "-type" | "-xtype" => {
                    group.types += 1;
                    group.others += usize::from(negate);
                }
                "-mtime" | "-mmin" | "-newer" | "-newermt" | "-size" | "-perm" | "-amin"
                | "-anewer" | "-atime" | "-cmin" | "-cnewer" | "-context" | "-ctime"
                | "-fstype" | "-gid" | "-group" | "-ilname" | "-inum" | "-links" | "-lname"
                | "-samefile" | "-uid" | "-used" | "-user" | "-empty" | "-false" | "-true"
                | "-nogroup" | "-nouser" | "-readable" | "-writable" | "-executable" => {
                    group.test();
                    group.others += 1;
                }
                t if is_newer_xy(t) => {
                    group.test();
                    group.others += 1;
                }
                "-print" | "-print0" | "-ls" | "-printf" | "-fprint" | "-fprint0" | "-fls"
                | "-fprintf" | "-quit" | "-delete" | "-exec" | "-execdir" | "-ok" | "-okdir" => {
                    group.action = true;
                    e.shape.quits |= t == "-quit";
                }
                "-prune" => {
                    e.shape.prunes = true;
                    // `! -prune`, `! \( … -prune \)`: what it skips is not what is named.
                    e.shape.unclear |= eff_neg;
                }
                "(" => groups.push(FindGroup {
                    negated: negate,
                    ..FindGroup::default()
                }),
                ")" if nested => {
                    let inner = groups.pop().unwrap_or_default();
                    e.shape.unclear |= inner.unclear();
                    let group = groups.last_mut().ok_or(false)?;
                    group.action |= inner.action;
                    if inner.most > 0 || inner.types > 0 {
                        group.test();
                        group.others += usize::from(!inner.names() || inner.negated);
                    }
                }
                "-o" | "-or" => {
                    group.or = true;
                    group.tests = 0;
                    if depth == 0 {
                        e.shape.branches.push(branch..i - 1);
                        branch = i;
                    }
                }
                "," => e.shape.unclear = true,
                _ => {}
            }
            match t {
                "(" => {
                    if negate {
                        negated_depths.push(depth);
                        negate = false;
                    }
                    depth += 1;
                }
                ")" => {
                    if depth == 0 || negate {
                        return Err(false);
                    }
                    depth -= 1;
                    if negated_depths.last() == Some(&depth) {
                        negated_depths.pop();
                    }
                }
                "!" | "-not" => {
                    negate = !negate;
                }
                "-a" | "-and" => {
                    if negate {
                        return Err(false);
                    }
                }
                "-o" | "-or" | "," => {
                    if negate {
                        return Err(false);
                    }
                    // After `-prune -o`, the rest is still filtered by the excluded
                    // branch; after an ordinary `-o` at top level, a bare `-delete` on
                    // the right runs on everything the left did not match.
                    if depth == 0 && !was_prune {
                        branch_filtered = false;
                    }
                }
                "--help" | "-help" => {
                    e.help = true;
                    negate = false;
                }
                "--version" | "-version" => {
                    e.version = true;
                    negate = false;
                }
                "-daystart"
                | "-follow"
                | "-nowarn"
                | "-warn"
                | "-d"
                | "-depth"
                | "-mount"
                | "-noleaf"
                | "-xdev"
                | "-ignore_readdir_race"
                | "-noignore_readdir_race" => {
                    negate = false;
                }
                "-regextype" => {
                    let _ = next(args, &mut i)?;
                    negate = false;
                }
                "-maxdepth" => {
                    let v = next(args, &mut i)?;
                    e.max_depth = Some(v.text.clone());
                    negate = false;
                }
                "-mindepth" => {
                    let v = next(args, &mut i)?;
                    e.skips_start |= !v.dynamic && v.text != "0";
                    negate = false;
                }
                "-files0-from" => {
                    let f = next(args, &mut i)?;
                    if !e.paths.is_empty() || e.files0_from.is_some() {
                        return Err(false);
                    }
                    e.files0_from = Some(f);
                    negate = false;
                }
                "-name" | "-iname" | "-path" | "-ipath" | "-wholename" | "-iwholename"
                | "-regex" | "-iregex" => {
                    let v = next(args, &mut i)?;
                    if eff_neg {
                        e.excluded.push(v.text.clone());
                    } else {
                        e.names.push(v.text.clone());
                    }
                    branch_filtered = true;
                    negate = false;
                }
                "-type" | "-xtype" => {
                    let v = next(args, &mut i)?;
                    if !eff_neg && e.file_type.is_none() && !v.dynamic && !v.text.contains(',') {
                        e.file_type = Some(match v.text.as_str() {
                            "f" => "file".to_string(),
                            "d" => "dir".to_string(),
                            "l" => "link".to_string(),
                            o => o.to_string(),
                        });
                    } else {
                        e.other_filter = true;
                    }
                    branch_filtered = true;
                    negate = false;
                }
                "-mtime" | "-mmin" | "-newer" | "-newermt" | "-size" | "-perm" => {
                    let v = next(args, &mut i)?;
                    if !eff_neg {
                        let note = match t {
                            "-mtime" | "-mmin" | "-newer" | "-newermt" => {
                                format!("modified {}", find_time(t, &v.text))
                            }
                            "-size" => format!("size {}", v.text),
                            "-perm" => format!("permissions {}", v.text),
                            _ => unreachable!(),
                        };
                        e.extra.push(note);
                    } else {
                        e.other_filter = true;
                    }
                    branch_filtered = true;
                    negate = false;
                }
                "-amin" | "-anewer" | "-atime" | "-cmin" | "-cnewer" | "-context" | "-ctime"
                | "-fstype" | "-gid" | "-group" | "-ilname" | "-inum" | "-links" | "-lname"
                | "-samefile" | "-uid" | "-used" | "-user" => {
                    let _ = next(args, &mut i)?;
                    e.other_filter = true;
                    branch_filtered = true;
                    negate = false;
                }
                t if is_newer_xy(t) => {
                    let _ = next(args, &mut i)?;
                    e.other_filter = true;
                    branch_filtered = true;
                    negate = false;
                }
                "-empty" => {
                    if !eff_neg {
                        e.extra.push("empty".into());
                    } else {
                        e.other_filter = true;
                    }
                    branch_filtered = true;
                    negate = false;
                }
                "-false" | "-true" | "-nogroup" | "-nouser" | "-readable" | "-writable"
                | "-executable" => {
                    e.other_filter = true;
                    branch_filtered = true;
                    negate = false;
                }
                "-print" | "-print0" => {
                    e.explicit_stdout = true;
                    negate = false;
                }
                "-ls" => {
                    e.lists_paths = false;
                    e.explicit_stdout = true;
                    negate = false;
                }
                "-printf" => {
                    let _ = next(args, &mut i)?;
                    e.lists_paths = false;
                    e.explicit_stdout = true;
                    negate = false;
                }
                "-fprint" | "-fprint0" | "-fls" => {
                    let f = next(args, &mut i)?;
                    e.writes.push(f);
                    e.lists_paths = false;
                    negate = false;
                }
                "-fprintf" => {
                    let f = next(args, &mut i)?;
                    let _fmt = next(args, &mut i)?;
                    e.writes.push(f);
                    e.lists_paths = false;
                    negate = false;
                }
                "-prune" => {
                    prev_was_prune = true;
                    negate = false;
                }
                "-quit" => {
                    e.lists_paths = false;
                    negate = false;
                }
                "-delete" => {
                    e.delete = true;
                    e.lists_paths = false;
                    if !branch_filtered {
                        unfiltered_delete = true;
                    }
                    negate = false;
                }
                "-exec" | "-execdir" | "-ok" | "-okdir" => {
                    e.lists_paths = false;
                    let allow_plus = matches!(t, "-exec" | "-execdir");
                    let start = i;
                    let mut term = None;
                    while let Some(w) = args.get(i) {
                        if !w.dynamic
                            && !super::may_split(w)
                            && (w.text == ";" || (allow_plus && w.text == "+"))
                        {
                            term = Some(w.text.as_str());
                            i += 1;
                            break;
                        }
                        i += 1;
                    }
                    let Some(term) = term else {
                        return Err(true);
                    };
                    let cmd_words = &args[start..i - 1];
                    if cmd_words.is_empty() {
                        return Err(false);
                    }
                    if term == "+"
                        && cmd_words
                            .last()
                            .is_none_or(|w| w.text != "{}" || w.dynamic || w.may_split())
                    {
                        return Err(false);
                    }
                    e.execs.push(FindExec {
                        argv: cmd_words.to_vec(),
                        in_match_dir: matches!(t, "-execdir" | "-okdir"),
                    });
                    negate = false;
                }
                _ => return Err(false),
            }
        }
        if depth != 0 || negate {
            return Err(false);
        }
        // `find . -name '*.py' -o -delete` deletes everything that did NOT match the
        // earlier branch: don't claim only the earlier branch is deleted.
        if unfiltered_delete {
            e.names.clear();
            e.file_type = None;
            e.extra.clear();
            e.excluded.clear();
            e.other_filter = false;
        }
        e.shape.branches.push(branch..args.len());
        e.shape.unfiltered = unfiltered_delete;
        if let [all] = groups.as_slice() {
            // The branches of the whole expression are looked at one by one.
            e.shape.unclear |= all.negated;
            e.shape.one_name = all.names() && !e.shape.unclear;
            e.shape.one_name_typed = all.most == 1 && all.others == 0 && !e.shape.unclear;
        }
        Ok(e)
    }

    /// Conditions besides names and type, as phrases. `one_level`: include "not in
    /// subfolders" for `-maxdepth 1` (a [`Matching`] says that with `recursive`).
    fn notes(&self, one_level: bool) -> Vec<String> {
        let mut notes = self.extra.clone();
        match self.max_depth.as_deref() {
            Some("1") if one_level => notes.push("not in subfolders".into()),
            Some("1") | None => {}
            Some(d) => notes.push(format!("at most {d} levels deep")),
        }
        if !self.excluded.is_empty() {
            notes.push(format!(
                "skipping {}",
                list(self.excluded.iter().map(|e| q(e)).collect())
            ));
        }
        notes
    }

    /// True when only some entries match: without any filter, `find DIR` finds DIR itself
    /// and everything inside.
    fn filtered(&self) -> bool {
        !self.names.is_empty()
            || self.file_type.is_some()
            || self.max_depth.is_some()
            || self.skips_start
            || !self.extra.is_empty()
            || !self.excluded.is_empty()
            || self.other_filter
    }

    /// The start paths as words (`.` when none are given).
    fn start_paths(&self, cx: &Cx) -> Vec<Word> {
        if self.files0_from.is_some() {
            return Vec::new();
        }
        if self.paths.is_empty() {
            return vec![Word {
                text: ".".into(),
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: cx.cmd.span,
            }];
        }
        self.paths.iter().map(|w| (*w).clone()).collect()
    }

    /// What it finds: per start path, the matching entries inside it, or the path itself
    /// (with everything inside) when nothing is filtered.
    fn found(&self, cx: &Cx) -> Vec<Target> {
        self.start_paths(cx)
            .iter()
            .map(|w| match cx.target(w) {
                Target::Path {
                    path,
                    resolved,
                    dynamic,
                    ..
                } if self.filtered() => Target::Matching(Matching {
                    path,
                    resolved,
                    dynamic,
                    patterns: self.names.clone(),
                    file_type: self.file_type.clone(),
                    recursive: self.max_depth.as_deref() != Some("1"),
                    conditions: self.notes(false),
                }),
                t => t,
            })
            .collect()
    }
}

/// `-newerXY` where X is in `[aBcm]` and Y is in `[aBcmt]` (GNU findutils).
fn is_newer_xy(t: &str) -> bool {
    let Some(xy) = t.strip_prefix("-newer") else {
        return false;
    };
    let mut chars = xy.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (
            Some('a' | 'B' | 'c' | 'm'),
            Some('a' | 'B' | 'c' | 'm' | 't'),
            None
        )
    )
}

/// Whether a start path word of `find` could expand into a predicate or action (`-delete`,
/// `-exec`, `(`, `!`).
fn find_path_could_start_expr(w: &Word) -> bool {
    if w.dynamic && w.text.starts_with(['$', '`']) {
        return true;
    }
    if w.glob && w.text.starts_with(['*', '?', '[']) {
        return true;
    }
    if w.braces && w.text.starts_with('{') {
        return w
            .text
            .split([',', '{'])
            .any(|part| part.starts_with(['-', '!', '(', ')']));
    }
    false
}

/// The `-exec` / `-execdir` / `-ok` / `-okdir` actions of a `find` command line.
pub(crate) enum FindExecs {
    None,
    Execs(Vec<FindExec>),
    /// An `-exec` / `-execdir` / `-ok` / `-okdir` without its `;` or `+` terminator.
    Unterminated,
}

/// The `-exec` / `-execdir` / `-ok` / `-okdir` commands of a `find` command line.
pub(crate) fn find_execs(args: &[Word]) -> FindExecs {
    match FindExpr::parse_inner(args) {
        Ok(e) if !e.help && !e.version && !e.execs.is_empty() => FindExecs::Execs(e.execs),
        Ok(_) => FindExecs::None,
        Err(true) => FindExecs::Unterminated,
        Err(false) => FindExecs::None,
    }
}

/// What a `find` command lists on stdout, for the command that takes the list as
/// arguments (`| xargs rm`); `None` when its output is not a list of paths.
pub(super) fn find_listed(cx: &Cx) -> Option<Vec<Target>> {
    let e = FindExpr::parse(cx.args)?;
    (!e.delete && e.lists_paths && !e.help && !e.version && e.writes.is_empty())
        .then(|| e.found(cx))
}

/// What `{}` stands for in `find … -exec`.
pub(super) fn find_each(cx: &Cx) -> Option<Vec<Target>> {
    let e = FindExpr::parse(cx.args)?;
    Some(e.found(cx))
}

fn find(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let e = FindExpr::parse(cx.args)?;
    if e.help {
        return Some(super::system::help_op("find"));
    }
    if e.version {
        return Some(super::system::version_op("find"));
    }
    let noun = match e.file_type.as_deref() {
        Some("dir") => "folders",
        Some("link") => "links",
        _ => "files",
    };
    let named = if e.names.is_empty() {
        noun.to_string()
    } else {
        format!("{} {noun}", list(e.names.iter().map(|n| q(n)).collect()))
    };
    let under = if let Some(f0) = e.files0_from {
        listed_phrase(cx, f0)
    } else if e.paths.is_empty() {
        cx.here()
    } else {
        list(e.paths.iter().map(|w| cx.show(w)).collect())
    };
    let notes = e.notes(true);
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let details = Details::Find {
        names: e.names.clone(),
        file_type: e.file_type.clone(),
    };
    let inputs: Vec<Target> = match e.files0_from {
        Some(f0) => vec![listed(cx, f0)],
        None => e.start_paths(cx).iter().map(|w| cx.target(w)).collect(),
    };
    let write_targets: Vec<Target> = e.writes.iter().map(|w| cx.target(w)).collect();
    let write_names = list(e.writes.iter().map(|w| cx.show(w)).collect());
    if e.delete {
        // A single `Delete` step can't separate deleted targets from written files in
        // `outputs`: leave `-delete` combined with `-fprint*` / `-fls` unknown.
        if !write_targets.is_empty() {
            return None;
        }
        // Without a filter, `find DIR -delete` removes DIR with everything inside.
        let only_inside = e.skips_start
            && e.names.is_empty()
            && e.file_type.is_none()
            && e.max_depth.is_none()
            && e.extra.is_empty()
            && e.excluded.is_empty()
            && !e.other_filter;
        let (phrase, short) = if only_inside {
            (
                format!("delete everything inside {under}"),
                format!("empty {under}"),
            )
        } else if e.filtered() {
            (
                format!("delete {named} under {under}{notes}"),
                format!("delete {named}"),
            )
        } else {
            (
                format!("delete {under} (with everything inside)"),
                format!("delete {under}"),
            )
        };
        let mut o = op(Category::Delete, &phrase, &short)
            .details(details)
            .outputs(e.found(cx));
        if e.files0_from.is_some() {
            o = o.inputs(inputs);
        }
        return Some(o);
    }
    if !write_targets.is_empty() {
        let mut outputs = write_targets;
        if e.explicit_stdout {
            outputs.push(Target::Stdout);
        }
        return Some(
            op(
                Category::Write,
                &format!("find {named} under {under}{notes} and write to {write_names}"),
                &format!("find {named}"),
            )
            .details(details)
            .inputs(inputs)
            .outputs(outputs),
        );
    }
    Some(
        op(
            Category::Find,
            &format!("find {named} under {under}{notes}"),
            &format!("find {named}"),
        )
        .details(details)
        .inputs(inputs)
        .outputs(vec![Target::Stdout]),
    )
}

fn is_find_expr(t: &str) -> bool {
    (t.starts_with('-') && t.len() > 1) || t == "!" || t == "(" || t == ")"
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

// ------------------------------------------------------------------ copying and moving

/// `cp` of GNU coreutils 9.7 and uutils 0.10.0 (`-g` and `--preserve-default-attributes`
/// are uutils').
const CP: &str = "-a|--archive --attributes-only --backup=? -b --copy-contents -d --debug \
    -f|--force -i|--interactive -H -l|--link -L|--dereference -n|--no-clobber \
    -P|--no-dereference -p|--preserve-default-attributes --preserve=? --no-preserve=? \
    --parents -R|-r|--recursive --reflink=? --remove-destination --sparse= \
    --strip-trailing-slashes -s|--symbolic-link -S|--suffix= -t|--target-directory= \
    -T|--no-target-directory --update=? -u -v|--verbose --keep-directory-symlink \
    -x|--one-file-system -Z --context=? -g|--progress --help --version";

/// `mv` of GNU coreutils 9.7 and uutils 0.10.0 (`-g` is uutils'; GNU's `--context` takes
/// no value).
const MV: &str = "--backup=? -b --debug --exchange -f|--force -i|--interactive \
    -n|--no-clobber --no-copy --strip-trailing-slashes -S|--suffix= -t|--target-directory= \
    -T|--no-target-directory --update=? -u -v|--verbose -Z --context=? -g|--progress --help \
    --version";

/// `ln` of GNU coreutils 9.7 and uutils 0.10.0 (`-d` / `-F` are GNU's).
const LN: &str = "--backup=? -b -d|-F|--directory -f|--force -i|--interactive \
    -L|--logical -n|--no-dereference -P|--physical -r|--relative -s|--symbolic \
    -S|--suffix= -t|--target-directory= -T|--no-target-directory -v|--verbose --help \
    --version";

fn copy_move(cx: &Cx) -> Option<Operation> {
    let table = match cx.name {
        "cp" => CP,
        "mv" => MV,
        _ => LN,
    };
    let a = args!(cx, table, GNU);
    if cx.name == "cp" && a.detached(&["--no-preserve"]) {
        return None;
    }
    let target_dir = a.value(&["--target-directory"]);
    if target_dir.is_some() && a.has(&["--no-target-directory"]) {
        return None;
    }
    // Without `-t` the last word is the destination: one the shell may make several
    // (`mv file.{txt,bak}`, `cp a *.bak`) moves it among the sources.
    if target_dir.is_none() && a.operands.last().is_some_and(|w| super::may_split(w)) {
        return None;
    }
    // `xargs mv a b`: the destination is the last word added.
    if target_dir.is_none() && cx.io.args_from_stdin {
        return None;
    }
    let (sources, dest): (Vec<&Word>, Option<&Word>) = match target_dir {
        Some(t) => (a.operands.clone(), Some(t)),
        None if a.operands.len() >= 2 => {
            let (last, rest) = a.operands.split_last()?;
            (rest.to_vec(), Some(*last))
        }
        None => (a.operands.clone(), None),
    };
    // `-b`, `-S SUFFIX` or `--backup` (but `--backup=none`/`off`): a destination that is
    // replaced is kept as a backup next to it.
    let backup = a.has(&["-b", "--suffix"])
        || a.flags.iter().any(|(f, v)| {
            f == "--backup"
                && v.as_ref()
                    .is_none_or(|v| v.dynamic || !matches!(v.text.as_str(), "none" | "off"))
        });
    let backup = if backup {
        ", keeping backups of replaced files"
    } else {
        ""
    };
    let src = cx.files_phrase(&sources).unwrap_or_default();
    let dst = dest.map(|d| cx.show(d)).unwrap_or_else(|| cx.here());
    let mut inputs = cx.targets(&sources);
    if cx.io.args_from_stdin {
        inputs.push(Target::Stdin);
    }
    let mut outputs: Vec<Target> = dest.map(|d| vec![cx.target(d)]).unwrap_or_default();
    let (category, phrase, short, inputs) = match cx.name {
        "cp" => {
            let rec = if a.has(&["--recursive", "--archive"]) {
                " (with everything inside)"
            } else {
                ""
            };
            let (verb, short) = if a.has(&["--symbolic-link"]) {
                ("create symlinks to", "link")
            } else if a.has(&["--link"]) {
                ("create hard links to", "link")
            } else {
                ("copy", "copy")
            };
            let into = if verb == "copy" { "to" } else { "in" };
            (
                Category::Write,
                format!("{verb} {src} {into} {dst}{rec}{backup}"),
                format!("{short} {src}"),
                inputs,
            )
        }
        "mv" if a.has(&["--exchange"]) => {
            // `mv --exchange a b` swaps the two.
            let [x, y] = a.operands.as_slice() else {
                return None;
            };
            if target_dir.is_some() {
                return None;
            }
            outputs = cx.targets(&[x, y]);
            (
                Category::Write,
                format!("swap {} and {}", cx.show(x), cx.show(y)),
                format!("swap {}", cx.show(x)),
                cx.targets(&[x, y]),
            )
        }
        "mv" => {
            let same_dir = target_dir.is_none()
                && sources.len() == 1
                && dest.is_some_and(|d| {
                    parent(&d.text) == parent(&sources[0].text) && !d.text.ends_with('/')
                });
            outputs.extend(inputs.iter().cloned());
            let verb = if same_dir { "rename" } else { "move" };
            (
                Category::Move,
                format!("{verb} {src} to {dst}{backup}"),
                format!("{verb} {src}"),
                inputs,
            )
        }
        _ => {
            let symbolic = a.has(&["--symbolic"]);
            let kind = if symbolic { "symlink" } else { "hard link" };
            // One operand without `-t` creates a link with its basename in the current folder.
            // Not known when the shell expands the last part (`"$X"`, `~`), or when xargs
            // adds more operands.
            if target_dir.is_none()
                && dest.is_none()
                && !cx.io.args_from_stdin
                && let [only] = sources.as_slice()
                && let Some(base) = only
                    .text
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .filter(|s| {
                        !matches!(*s, "" | "." | "..")
                            && !s.starts_with('~')
                            && !s.contains(['$', '`'])
                    })
            {
                outputs.push(cx.target(&sub_word(only, base)));
            }
            // The text of a symlink is read from the link's folder, not from here: shlens
            // names what it points to only when that is the same (`-r`, an absolute path).
            let inputs = if symbolic && !a.has(&["--relative"]) {
                sources
                    .iter()
                    .filter(|w| w.text.starts_with('/'))
                    .map(|w| cx.target(w))
                    .collect()
            } else {
                inputs
            };
            let phrase = if target_dir.is_some() || dest.is_none() {
                format!("create a {kind} in {dst} pointing to {src}{backup}")
            } else {
                format!("create a {kind} {dst} pointing to {src}{backup}")
            };
            (Category::Write, phrase, format!("link {dst}"), inputs)
        }
    };
    Some(
        op(category, &phrase, &short)
            .inputs(inputs)
            .outputs(outputs),
    )
}

fn parent(p: &str) -> &str {
    p.trim_end_matches('/')
        .rsplit_once('/')
        .map_or("", |(d, _)| d)
}

// ------------------------------------------------------------------ archives

/// GNU tar 1.35 (`tar --help`, getopt_long), without what bsdtar 3.8 reads otherwise: `-s`
/// (a switch here, bsdtar's substitution takes a value), `-H` and `-L` (value options
/// here, switches there), `-n` (`--seek` here, `--no-recursion` there), `-W`. Left out:
/// the options that run programs (`--to-command`, `-I` / `--use-compress-program`,
/// `--rsh-command`, `--rmt-command`, `-F` / `--info-script`, `--checkpoint-action`) and
/// those that write files besides the archive (`-g` / `--listed-incremental`,
/// `--index-file`, `--volno-file`) or delete what is on disk (`--recursive-unlink`: a
/// folder of the archive with all that is in it).
const TAR: &str = "-A|--catenate|--concatenate -c|--create --delete -d|--diff|--compare \
    -r|--append --test-label -t|--list -u|--update -x|--extract|--get --show-defaults \
    --check-device -G|--incremental --hole-detection= --ignore-failed-read --level= \
    --no-check-device --no-seek --seek --occurrence=? --sparse-version= -S|--sparse \
    --add-file= -C|--directory= --exclude= --exclude-backups --exclude-caches \
    --exclude-caches-all --exclude-caches-under --exclude-ignore= \
    --exclude-ignore-recursive= --exclude-tag= --exclude-tag-all= --exclude-tag-under= \
    --exclude-vcs --exclude-vcs-ignores --no-null --no-recursion --no-unquote \
    --no-verbatim-files-from --null --recursion -T|--files-from= --unquote \
    --verbatim-files-from -X|--exclude-from= --anchored --ignore-case --no-anchored \
    --no-ignore-case --no-wildcards --no-wildcards-match-slash --wildcards \
    --wildcards-match-slash --keep-directory-symlink --keep-newer-files \
    -k|--keep-old-files --no-overwrite-dir --one-top-level=? --overwrite --overwrite-dir \
    --remove-files --skip-old-files -U|--unlink-first \
    --ignore-command-error --no-ignore-command-error -O|--to-stdout --atime-preserve=? \
    --clamp-mtime --delay-directory-restore --group= --group-map= --mode= --mtime= \
    -m|--touch --no-delay-directory-restore --no-same-owner --no-same-permissions \
    --numeric-owner --owner= --owner-map= -p|--preserve-permissions|--same-permissions \
    --same-owner --sort= --preserve-order|--same-order --acls --no-acls --no-selinux \
    --no-xattrs --selinux --xattrs --xattrs-exclude= --xattrs-include= --force-local \
    -f|--file= --tape-length= -M|--multi-volume -b|--blocking-factor= \
    -B|--read-full-records -i|--ignore-zeros --record-size= --format= \
    --old-archive|--portability --pax-option= --posix -V|--label= -a|--auto-compress \
    -j|--bzip2 -J|--xz --lzip --lzma --lzop --no-auto-compress --zstd \
    -z|--gzip|--gunzip|--ungzip -Z|--compress|--uncompress --backup=? --hard-dereference \
    -h|--dereference -K|--starting-file= --newer-mtime= -N|--newer|--after-date= \
    --one-file-system -P|--absolute-names --suffix= --strip-components= \
    --transform|--xform= --checkpoint=? --full-time --no-quote-chars= --quote-chars= \
    --quoting-style= -l|--check-links -R|--block-number --show-omitted-dirs \
    --show-snapshot-field-ranges --show-transformed-names|--show-stored-names --totals=? \
    --utc -v|--verbose --warning= -w|--interactive|--confirmation -o --verify --restrict \
    -?|--help --usage --version";

/// The words of a tar command with old-style options (`tar czf a.tgz dir`: the first word
/// is a cluster of letters, the values follow in order) written as options. `None` for a
/// letter tar doesn't know.
fn tar_words(args: &[Word]) -> Option<Vec<Word>> {
    let Some(first) = args.first() else {
        return Some(Vec::new());
    };
    if first.text.starts_with('-') {
        return Some(args.to_vec());
    }
    // Letters the shell may change (`tar ?f`, `tar $OPTS`).
    if super::shell_changes(first, &first.text) {
        return None;
    }
    let mut words = Vec::new();
    let mut rest = args[1..].iter();
    for c in first.text.chars() {
        let name = format!("-{c}");
        let o = super::modern::lookup(TAR, &name)?;
        words.push(sub_word(first, &name));
        if o.takes == super::modern::Takes::Value {
            words.push(rest.next()?.clone());
        }
    }
    words.extend(rest.cloned());
    Some(words)
}

/// Strip a tar archive's compression and `.tar` suffixes for `--one-top-level`.
fn tar_archive_stem(name: &str) -> Option<&str> {
    const SUFFIXES: &[&str] = &[
        ".tar.gz",
        ".tar.bz2",
        ".tar.xz",
        ".tar.zst",
        ".tar.lz",
        ".tar.lzma",
        ".tar.lzo",
        ".tar.Z",
        ".tgz",
        ".tbz2",
        ".tbz",
        ".txz",
        ".tzst",
        ".tlz",
        ".tar",
        ".taz",
        ".taZ",
        ".tz2",
        ".gz",
        ".bz2",
        ".xz",
        ".zst",
        ".lz",
        ".lzma",
        ".lzo",
        ".Z",
    ];
    // tar asks for a folder when there is no such suffix.
    SUFFIXES
        .iter()
        .find_map(|s| name.strip_suffix(s))
        .filter(|stem| !stem.is_empty())
}

fn tar(cx: &Cx) -> Option<Operation> {
    // Options from the environment shlens can't see.
    if super::modern::env_set(cx, &["TAR_OPTIONS"]) {
        return None;
    }
    let words = tar_words(cx.args)?;
    // `tar xzf *.tgz`: an archive the shell may make several words is read as one when
    // tar only reads it (the other matches would name entries to unpack or list: it
    // does less than the phrase says, never more).
    let unglobbed: Vec<Word> = words
        .iter()
        .map(|w| Word {
            glob: false,
            braces: false,
            ..w.clone()
        })
        .collect();
    let (a, globbed) = match cx.strict_words(&words, TAR, GNU) {
        Some(a) => (a, None),
        None => {
            let a = cx.strict_words(&unglobbed, TAR, GNU)?;
            let glob_at = |w: &Word| words.iter().any(|o| o.span == w.span && o.may_split());
            // Only the archive may be such a word among the values.
            let archive = a.value(&["--file"]).filter(|w| glob_at(w))?.clone();
            let others = a
                .flags
                .iter()
                .filter_map(|(f, v)| v.as_ref().map(|v| (f, v)))
                .any(|(f, v)| f != "--file" && glob_at(v));
            if others || !a.has(&["--extract", "--list", "--diff", "--test-label"]) {
                return None;
            }
            (a, Some(archive))
        }
    };
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    if a.has(&["--usage", "--show-defaults"]) {
        return Some(super::system::help_op(cx.name));
    }
    const MODES: &[&str] = &[
        "--catenate",
        "--create",
        "--delete",
        "--diff",
        "--append",
        "--test-label",
        "--list",
        "--update",
        "--extract",
    ];
    let modes: Vec<&str> = MODES.iter().copied().filter(|m| a.has(&[m])).collect();
    let [mode] = modes.as_slice() else {
        return None;
    };
    // Several archives (`-M -f a -f b`) are not described.
    let files = a.values(&["--file"]);
    if files.windows(2).any(|w| w[0].text != w[1].text) {
        return None;
    }
    // Without `-f`, or with `-f -`, the archive is stdin or stdout (GNU tar 1.35
    // `--show-defaults`: `-f-`).
    let file = a
        .value(&["--file"])
        .filter(|w| !(w.text == "-" && !w.dynamic));
    let archive = match file {
        Some(w) => w.text.clone(),
        None => match &cx.io.stdin {
            Stdin::File(w) => w.text.clone(),
            Stdin::Pipe => "the input".into(),
            Stdin::Text(_) => "the given text".into(),
            Stdin::Terminal => "stdin".into(),
        },
    };
    let archive_target = file.map(|w| match &globbed {
        Some(g) if g.span == w.span => cx.target(&Word {
            glob: true,
            ..w.clone()
        }),
        _ => cx.target(w),
    });
    let archive_input = || match &archive_target {
        Some(t) => vec![t.clone()],
        None => vec![cx.stdin_target()],
    };
    // `-C DIR` applies to the names after it (and to those of `-T`), each one relative
    // to the one before; the archive is opened where tar starts.
    let dirs: Vec<&Word> = a.values(&["--directory"]);
    let dir_before = |w: &Word| -> Option<Word> {
        let mut d: Option<Word> = None;
        for v in dirs.iter().filter(|v| v.span.start < w.span.start) {
            d = Some(match d {
                Some(prev) if !v.text.starts_with('/') => {
                    let mut joined = sub_word(v, &format!("{}/{}", prev.text, v.text));
                    joined.dynamic |= prev.dynamic;
                    joined
                }
                _ => (*v).clone(),
            });
        }
        d
    };
    let on_disk = |w: &Word| -> Target {
        match dir_before(w) {
            Some(d) => {
                let base = crate::path::join(cx.cwd(), &d.text);
                Target::Path {
                    path: w.text.clone(),
                    resolved: crate::path::join(Some(&base), &w.text),
                    glob: w.may_split(),
                    dynamic: w.dynamic || d.dynamic,
                }
            }
            None => cx.target(w),
        }
    };
    // As shown: relative to the `-C` before them (`-C src .` packs src).
    let shown = |w: &Word| match dir_before(w) {
        Some(d) if *mode != "--extract" && *mode != "--list" && *mode != "--delete" => {
            crate::path::join(Some(&d.text), &w.text)
        }
        _ => cx.show(w),
    };
    // `--add-file=NAME` names one more, also one starting with `-`.
    let mut members: Vec<&Word> = a.operands.clone();
    members.extend(a.values(&["--add-file"]));
    members.sort_by_key(|w| w.span.start);
    let names = list(members.iter().map(|w| shown(w)).collect());
    let lists = a.values(&["--files-from"]);
    let mut inputs_on_disk: Vec<Target> = members.iter().map(|w| on_disk(w)).collect();
    // With `--remove-files` what is packed goes: the lists are no inputs then (they
    // would read as moved).
    let remove = a.has(&["--remove-files"]);
    let mut packed = names.clone();
    for l in &lists {
        if !remove {
            inputs_on_disk.push(listed(cx, l));
        }
        let listed_phrase = listed_phrase(cx, l);
        packed = if packed.is_empty() {
            listed_phrase
        } else {
            format!("{packed} and {listed_phrase}")
        };
    }
    for f in a
        .values(&["--exclude-from"])
        .into_iter()
        .filter(|_| !remove)
    {
        inputs_on_disk.push(cx.target(f));
    }
    let (category, phrase, short, inputs, outputs) = match *mode {
        "--create" => {
            // bsdtar adds the entries of `@archive`; GNU tar a file of that name.
            if a.operands.iter().any(|w| w.text.starts_with('@')) {
                return None;
            }
            let (verb, category) = if remove {
                ("move", Category::Move)
            } else {
                ("pack", Category::Archive)
            };
            match archive_target {
                Some(t) => (
                    category,
                    format!("{verb} {packed} into {archive}"),
                    format!("pack {archive}"),
                    inputs_on_disk,
                    vec![t],
                ),
                None => (
                    category,
                    format!("{verb} {packed} to stdout"),
                    "pack to stdout".into(),
                    inputs_on_disk,
                    vec![Target::Stdout],
                ),
            }
        }
        "--extract" => {
            let only = if names.is_empty() {
                String::new()
            } else {
                format!(" (only {names})")
            };
            let absolute = if a.has(&["--absolute-names"]) {
                ", keeping absolute paths"
            } else {
                ""
            };
            if a.has(&["--to-stdout"]) {
                (
                    Category::Archive,
                    format!("unpack {archive}{only} to stdout"),
                    format!("unpack {archive}"),
                    archive_input(),
                    vec![Target::Stdout],
                )
            } else {
                // The last `-C` before the end is where it unpacks; `--one-top-level`
                // extracts into a subdirectory below it (named explicitly, or derived
                // from the archive name).
                let mut into = dirs.last().map(|d| {
                    let mut end = (*d).clone();
                    end.span.start = usize::MAX;
                    dir_before(&end).unwrap_or_else(|| (*d).clone())
                });
                let top_level = a.value(&["--one-top-level"]).cloned().or_else(|| {
                    a.has(&["--one-top-level"]).then(|| {
                        file.filter(|f| !f.dynamic).and_then(|f| {
                            let base = f.text.rsplit('/').next().unwrap_or(&f.text);
                            let stem = tar_archive_stem(base)?;
                            Some(sub_word(f, stem))
                        })
                    })?
                });
                if let Some(top) = top_level {
                    into = Some(match into {
                        Some(prev) if !top.text.starts_with('/') => {
                            let mut joined = sub_word(&top, &format!("{}/{}", prev.text, top.text));
                            joined.dynamic |= prev.dynamic;
                            joined
                        }
                        _ => top,
                    });
                }
                let into_phrase = into
                    .as_ref()
                    .map(|d| format!(" into {}", d.text))
                    .unwrap_or_default();
                (
                    Category::Archive,
                    format!("unpack {archive}{into_phrase}{only}{absolute}"),
                    format!("unpack {archive}"),
                    archive_input(),
                    vec![match into {
                        Some(d) => cx.target(&d),
                        None => cx.target(&super::search::here_word(cx)),
                    }],
                )
            }
        }
        "--list" | "--test-label" => (
            Category::Archive,
            format!("list the contents of {archive}"),
            format!("list {archive}"),
            archive_input(),
            vec![Target::Stdout],
        ),
        "--diff" => {
            let mut ins = archive_input();
            ins.extend(inputs_on_disk);
            (
                Category::Compare,
                format!("compare {archive} with the files on disk"),
                format!("compare {archive}"),
                ins,
                vec![Target::Stdout],
            )
        }
        "--delete" => (
            Category::Archive,
            format!("delete {names} from {archive}"),
            format!("delete from {archive}"),
            Vec::new(),
            archive_target.into_iter().collect(),
        ),
        // `--append`, `--update`, `--catenate` (the operands are archives); with
        // `--remove-files` what is added goes.
        _ if remove => (
            Category::Move,
            format!("move {packed} into {archive}"),
            format!("add to {archive}"),
            inputs_on_disk,
            archive_target.into_iter().collect(),
        ),
        _ => (
            Category::Archive,
            format!("add {packed} to {archive}"),
            format!("add to {archive}"),
            inputs_on_disk,
            archive_target.into_iter().collect(),
        ),
    };
    Some(
        op(category, &phrase, &short)
            .inputs(inputs)
            .outputs(outputs),
    )
}

/// gzip 1.14 (getopt_long; `gunzip` is `gzip -d`). Left out: `-b` / `--bits` and `-Z` /
/// `--lzw` (refused by this build).
pub(super) const GZIP: &str = "-a|--ascii -c|--stdout|--to-stdout -d|--decompress|--uncompress \
    -f|--force -h|--help -k|--keep -l|--list -L|--license -n|--no-name -N|--name \
    -q|--quiet|--silent -r|--recursive --rsyncable -S|--suffix= --synchronous -t|--test \
    -v|--verbose -V|--version -1|--fast -2 -3 -4 -5 -6 -7 -8 -9|--best";

/// bzip2 1.0.8 (its own reader: exact long names, options anywhere).
const BZIP2: &str = "-h|--help -d|--decompress -z|--compress -k|--keep -f|--force \
    -t|--test -c|--stdout -q|--quiet -v|--verbose -L|--license -V|--version -s|--small \
    -1|--fast -2 -3 -4 -5 -6 -7 -8 -9|--best --repetitive-fast --repetitive-best \
    --exponential";

/// xz 5.8.4 (`xz --long-help`, getopt_long). Left out: `--files` / `--files0` (the names
/// to work on come from a file).
const XZ: &str = "-z|--compress -d|--decompress|--uncompress -t|--test -l|--list \
    -k|--keep -f|--force -c|--stdout|--to-stdout --no-sync --single-stream --no-sparse \
    -S|--suffix= -F|--format= -C|--check= --ignore-check -0|--fast -1 -2 -3 -4 -5 -6 -7 -8 \
    -9|--best -e|--extreme -T|--threads= --block-size= --block-list= --flush-timeout= \
    --memlimit-compress= --memlimit-decompress= --memlimit-mt-decompress= \
    -M|--memlimit|--memory= --no-adjust --filters= --filters1= --filters2= --filters3= \
    --filters4= --filters5= --filters6= --filters7= --filters8= --filters9= \
    --filters-help --lzma1=? --lzma2=? --x86=? --arm=? --armthumb=? --arm64=? --powerpc=? \
    --ia64=? --sparc=? --riscv=? --delta=? -q|--quiet -v|--verbose -Q|--no-warn --robot \
    --info-memory -h|--help -H|--long-help -V|--version";

/// zstd 1.6.0 (`zstd -H`; its own reader: exact long names, values attached with `=`,
/// levels and numbers attached to their letter: `-19`, `-T4`). Left out: the dictionary
/// builder (`--train…`), the benchmark (`-b`, `-e`, `-i`, `-S`), `--trace` (writes a
/// log), `--filelist`, `--output-dir-flat`, `--output-dir-mirror`, `--patch-from`.
const ZSTD: &str = "-o= -c|--stdout -k|--keep --rm -0=? -1=? -2=? -3=? -4=? -5=? -6=? -7=? \
    -8=? -9=? -d|--decompress|--uncompress -z|--compress -D= -f|--force -h -H|--help \
    -V|--version -v|--verbose -q|--quiet --progress --no-progress -r --asyncio \
    --no-asyncio --check --no-check --ultra --max --fast=? --adapt=? --long=? -T=? \
    --single-thread --auto-threads= --jobsize= --rsyncable --exclude-compressed \
    --stream-size= --size-hint= --target-compressed-block-size= --no-dictID \
    --compress-literals --no-compress-literals --row-match-finder --no-row-match-finder \
    --format= --mmap-dict --no-mmap-dict -l|--list -t|--test -M=? --memory= --sparse \
    --no-sparse --pass-through --no-pass-through";

fn compress(cx: &Cx) -> Option<Operation> {
    let (table, syntax, env): (&'static str, Syntax, &[&str]) = match cx.name {
        "gzip" | "gunzip" => (GZIP, GNU, &["GZIP"]),
        "bzip2" | "bunzip2" => (BZIP2, EXACT, &["BZIP2", "BZIP"]),
        "xz" | "unxz" => (XZ, GNU, &["XZ_OPT", "XZ_DEFAULTS"]),
        _ => (ZSTD, EXACT, &[]),
    };
    // Options from the environment.
    if super::modern::env_set(cx, env) {
        return None;
    }
    let words = if cx.name.ends_with("zstd") {
        zstd_words(cx.args)?
    } else {
        cx.args.to_vec()
    };
    let a = args!(cx, &words, table, syntax);
    if a.has(&[
        "--license",
        "--long-help",
        "--filters-help",
        "--info-memory",
        "-h",
    ]) {
        return Some(super::system::help_op(cx.name));
    }
    let decompress = cx.name.starts_with("gun")
        || cx.name.starts_with("bun")
        || cx.name.starts_with("un")
        || a.has(&["--decompress"]);
    let list_only = a.has(&["--list"]);
    let test = a.has(&["--test"]);
    let to_stdout = a.has(&["--stdout"]);
    let out_file = a.value(&["-o"]);
    let what = cx
        .source_phrase(&a.operands)
        .unwrap_or_else(|| "the input".into());
    let recursive = a.has(&["--recursive", "-r"]);
    let rec = if recursive { " (recursively)" } else { "" };
    if list_only || test {
        let phrase = if list_only {
            format!("show compression details of {what}{rec}")
        } else {
            format!("test the integrity of {what}{rec}")
        };
        return Some(
            op(
                Category::Archive,
                &phrase,
                if test { "test" } else { "list" },
            )
            .inputs(cx.inputs(&a.operands))
            .outputs(if list_only {
                vec![Target::Stdout]
            } else {
                Vec::new()
            }),
        );
    }
    let verb = if decompress { "decompress" } else { "compress" };
    let tool = match cx.name {
        "gzip" | "gunzip" => "gzip",
        "bzip2" | "bunzip2" => "bzip2",
        "xz" | "unxz" => "xz",
        _ => "zstd",
    };
    let zstd = tool == "zstd";
    let stored_name = tool == "gzip" && decompress && a.has(&["--name"]);
    // zstd keeps what it reads unless `--rm`, the others unless `-k`.
    let keep = if zstd {
        !a.has(&["--rm"])
    } else {
        a.has(&["--keep"])
    };
    let inputs = cx.inputs(&a.operands);
    let stdin_only = a.operands.iter().all(|w| w.text == "-" && !w.dynamic);
    if let Some(o) = out_file {
        let replacing = if keep { "" } else { " (deleting the original)" };
        return Some(
            op(
                if keep {
                    Category::Archive
                } else {
                    Category::Move
                },
                &format!("{verb} {what} into {}{replacing}", cx.show(o)),
                verb,
            )
            .inputs(inputs)
            .outputs(vec![cx.target(o)]),
        );
    }
    if to_stdout || stdin_only {
        let mut phrase = format!("{verb} {what}{rec}");
        if to_stdout && !cx.in_pipe() {
            phrase.push_str(" to stdout");
        }
        return Some(
            op(Category::Archive, &phrase, verb)
                .inputs(inputs)
                .outputs(vec![Target::Stdout]),
        );
    }
    // Each file becomes one with the suffix added or taken off, where that name is
    // certain: not under a folder (`-r`), for a glob, with another format, or with the
    // name stored in a gzip file (`-N`).
    let suffix = a.value(&["--suffix"]);
    let uncertain = recursive
        || a.has(&["--format"])
        || stored_name
        || suffix.is_some_and(|s| s.dynamic || s.may_split());

    let names: Vec<Option<Word>> = a
        .operands
        .iter()
        .map(|w| {
            if uncertain
                || w.may_split()
                || (w.text == "-" && !w.dynamic)
                || cx.holds_placeholder(w)
            {
                return None;
            }
            let name = compressed_name(tool, decompress, &w.text, suffix.map(|s| s.text.as_str()))?;
            Some(sub_word(w, &name))
        })
        .collect();
    let certain = names.iter().all(Option::is_some);
    let outputs: Vec<Target> = names.iter().flatten().map(|n| cx.target(n)).collect();
    let several = a.operands.len() > 1 || a.operands.iter().any(|w| w.may_split()) || recursive;
    let into = match names.as_slice() {
        [Some(n)] => format!(" into {}", cx.show(n)),
        _ => String::new(),
    };
    let how = match (keep, several) {
        _ if stored_name && !keep => " (under the name stored in it, replacing it)",
        _ if stored_name => " (under the name stored in it, keeping the original)",
        (true, _) if zstd && !a.has(&["--keep"]) => "",
        (true, false) => " (keeping the original)",
        (true, true) => " (keeping the originals)",
        (false, false) => " (replacing it)",
        (false, true) => " (each replaced by its compressed file)",
    };
    let how = if recursive {
        how.replacen(" (", " (recursively, ", 1)
            .replace("(recursively, each", "(recursively, each file")
    } else {
        how.to_string()
    };
    let how = if decompress {
        how.replace("its compressed file", "the file it holds")
    } else {
        how
    };
    let phrase = format!("{verb} {what}{into}{how}");
    // What it reads goes, where each name is certain: a move.
    let category = if !keep && certain {
        Category::Move
    } else {
        Category::Archive
    };
    Some(op(category, &phrase, verb).inputs(inputs).outputs(outputs))
}

/// The file `gzip`, `bzip2`, `xz` or `zstd` makes of `name` (checked with gzip 1.14,
/// bzip2 1.0.8, xz 5.8.4 and zstd 1.6.0): the suffix added, or on decompressing taken off
/// (`.tgz` / `.txz` / `.tbz2` / `.tzst` give `.tar`). `None` where the tool skips the
/// file (a compressed suffix it already has, an unknown one) or the name is not certain.
fn compressed_name(
    tool: &str,
    decompress: bool,
    name: &str,
    suffix: Option<&str>,
) -> Option<String> {
    let base = name.rsplit('/').next().unwrap_or(name);
    let (add, known): (&str, &[(&str, &str)]) = match tool {
        "gzip" => (
            ".gz",
            &[
                (".gz", ""),
                ("-gz", ""),
                (".z", ""),
                ("-z", ""),
                ("_z", ""),
                (".Z", ""),
                (".tgz", ".tar"),
                (".taz", ".tar"),
            ],
        ),
        "bzip2" => (
            ".bz2",
            &[
                (".bz2", ""),
                (".bz", ""),
                (".tbz2", ".tar"),
                (".tbz", ".tar"),
            ],
        ),
        "xz" => (
            ".xz",
            &[
                (".xz", ""),
                (".lzma", ""),
                (".txz", ".tar"),
                (".tlz", ".tar"),
            ],
        ),
        _ => (".zst", &[(".zst", ""), (".tzst", ".tar")]),
    };
    let add = suffix.unwrap_or(add);
    if add.is_empty() || add.contains('/') {
        return None;
    }
    if !decompress {
        // gzip, bzip2 and xz skip a file that has the suffix already.
        return (!name.ends_with(add) || tool == "zstd").then(|| format!("{name}{add}"));
    }
    let custom = suffix.map(|s| (s, ""));
    for (end, then) in custom.iter().copied().chain(known.iter().copied()) {
        if let Some(stem) = name.strip_suffix(end)
            && base.len() > end.len()
        {
            return Some(format!("{stem}{then}"));
        }
    }
    // bzip2 names what it can't guess `NAME.out`.
    (tool == "bzip2").then(|| format!("{name}.out"))
}

/// zstd's clusters as separate options (`-19dk` is `-19 -d -k`, `-T4` keeps its digits,
/// `-3o out` gives `-o` the next word). `None` for `-o` or `-D` inside a cluster.
fn zstd_words(args: &[Word]) -> Option<Vec<Word>> {
    let mut words = Vec::new();
    let mut options = true;
    for w in args {
        let t = w.text.as_str();
        if t == "--" {
            options = false;
        }
        if !options
            || !t.starts_with('-')
            || t.starts_with("--")
            || t == "-"
            || w.dynamic
            || w.may_split()
        {
            words.push(w.clone());
            continue;
        }
        let chars: Vec<char> = t[1..].chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            let start = i;
            i += 1;
            if c.is_ascii_digit() || "TMBbei".contains(c) {
                while chars.get(i).is_some_and(char::is_ascii_digit) {
                    i += 1;
                }
            } else if matches!(c, 'o' | 'D') && i < chars.len() {
                return None;
            }
            let part: String = chars[start..i].iter().collect();
            words.push(sub_word(w, &format!("-{part}")));
        }
    }
    Some(words)
}

/// The options of Info-ZIP's zip 3.0 that shlens reads (`zip -h2`; its own reader:
/// options anywhere, single letters clustered, `-x` / `-i` take the names up to the next
/// option). Others leave the command unknown: those that run a command (`-TT`), write a
/// log or another archive (`-lf`, `-O`, `--out`), split archives, read a password or
/// comments from the terminal, or are made of several letters.
const ZIP_SWITCHES: &str = "rRjqvoyXDTgk0123456789mfud@";

fn zip(cx: &Cx) -> Option<Operation> {
    if super::modern::env_set(cx, &["ZIPOPT", "ZIP"]) {
        return None;
    }
    let mut flags: Vec<char> = Vec::new();
    let mut operands: Vec<&Word> = Vec::new();
    let mut words = cx.args.iter().peekable();
    let mut only_operands = false;
    while let Some(w) = words.next() {
        let t = w.text.as_str();
        // A lone `@` only ends a list.
        if t == "@" && !w.dynamic && !only_operands {
            return None;
        }
        if only_operands || t == "-" || !t.starts_with('-') {
            operands.push(w);
            continue;
        }
        if t == "--" {
            only_operands = true;
            continue;
        }
        if super::shell_changes(w, t) {
            return None;
        }
        if t == "-x" || t == "-i" {
            // Patterns of names inside the archive, up to the next option or a lone `@`
            // (`zip -h2`), which ends the list.
            while let Some(n) = words.next_if(|n| !n.text.starts_with('-')) {
                if n.dynamic && n.text.starts_with(['$', '`']) {
                    return None;
                }
                if n.text == "@" && !n.dynamic {
                    break;
                }
            }
            continue;
        }
        let cluster = &t[1..];
        // `T` and `d` start options of two letters (`-TT CMD`, `-db`, …).
        if cluster.is_empty()
            || !cluster.chars().all(|c| ZIP_SWITCHES.contains(c))
            || (cluster.len() > 1 && cluster.contains(['T', 'd']))
        {
            return None;
        }
        flags.extend(cluster.chars());
    }
    let has = |c: char| flags.contains(&c);
    let (archive, files) = operands.split_first()?;
    if archive.text == "-" && !archive.dynamic {
        return None;
    }
    let names = list(files.iter().map(|w| cx.show(w)).collect());
    let archive_target = cx.target(archive);
    let from_stdin = has('@');
    let mut inputs = cx.targets(files);
    if from_stdin {
        inputs.push(cx.stdin_target());
    }
    let listed_too = if from_stdin {
        if names.is_empty() {
            "the files listed in the input".to_string()
        } else {
            format!("{names} and the files listed in the input")
        }
    } else {
        names.clone()
    };
    let rec = if has('r') || has('R') {
        " (with everything inside)"
    } else {
        ""
    };
    let (category, phrase, inputs) = if has('d') {
        (
            Category::Archive,
            format!("delete {names} from {}", cx.show(archive)),
            Vec::new(),
        )
    } else if has('m') {
        (
            Category::Move,
            format!("move {listed_too} into {}{rec}", cx.show(archive)),
            inputs,
        )
    } else {
        (
            Category::Archive,
            format!(
                "pack {listed_too} into the zip archive {}{rec}",
                cx.show(archive)
            ),
            inputs,
        )
    };
    Some(
        op(category, &phrase, "zip")
            .inputs(inputs)
            .outputs(vec![archive_target]),
    )
}

/// The options of Info-ZIP's UnZip 6.0 that shlens reads (`unzip -h`, `unzip -hh`; its
/// own reader: options before the archive, single letters clustered, then the names
/// inside it, `-x NAMES…` and `-d DIR` also after them). Left out: `-Z` (zipinfo), `-P`
/// (a password), the character sets (`-O`, `-I`).
const UNZIP_SWITCHES: &str = "lvtzpcfuaAbBCDjKLMnNoqsSTUVWX$:^2";

fn unzip(cx: &Cx) -> Option<Operation> {
    if super::modern::env_set(cx, &["UNZIP", "UNZIPOPT"]) {
        return None;
    }
    let mut flags: Vec<char> = Vec::new();
    let mut dir: Option<Word> = None;
    let mut archive: Option<&Word> = None;
    let mut members: Vec<&Word> = Vec::new();
    let mut i = 0;
    let mut excluding = false;
    while let Some(w) = cx.args.get(i) {
        i += 1;
        let t = w.text.as_str();
        if let Some(d) = t.strip_prefix("-d") {
            // `-d DIR` / `-dDIR`, before or after the names.
            dir = Some(if d.is_empty() {
                super::search::next_value(cx.args, &mut i)?.clone()
            } else {
                super::search::attached_value(w, d)?
            });
            excluding = false;
            continue;
        }
        if archive.is_none() {
            if t.starts_with('-') && t != "-" {
                if super::shell_changes(w, t) {
                    return None;
                }
                let cluster = &t[1..];
                if cluster.is_empty() || !cluster.chars().all(|c| UNZIP_SWITCHES.contains(c)) {
                    return None;
                }
                flags.extend(cluster.chars());
                continue;
            }
            archive = Some(w);
            continue;
        }
        if t == "-x" {
            excluding = true;
            continue;
        }
        if !excluding {
            members.push(w);
        }
    }
    let archive = archive?;
    let has = |c: char| flags.contains(&c);
    let files = cx.show(archive);
    let only = if members.is_empty() {
        String::new()
    } else {
        format!(
            " (only {})",
            list(members.iter().map(|w| cx.show(w)).collect())
        )
    };
    let input = vec![cx.target(archive)];
    let (phrase, outputs) = if has('l') || has('v') || has('z') {
        (
            format!("list the contents of {files}"),
            vec![Target::Stdout],
        )
    } else if has('t') {
        (
            format!("test the integrity of {files}"),
            vec![Target::Stdout],
        )
    } else if has('p') || has('c') {
        (
            format!("unpack {files}{only} to stdout"),
            vec![Target::Stdout],
        )
    } else {
        (
            format!(
                "unpack {files}{}{only}",
                suffix("into", dir.as_ref().map(|d| cx.show(d)))
            ),
            vec![match dir.as_ref() {
                Some(d) => cx.target(d),
                None => cx.target(&super::search::here_word(cx)),
            }],
        )
    };
    Some(
        op(Category::Archive, &phrase, "unzip")
            .inputs(input)
            .outputs(outputs),
    )
}
