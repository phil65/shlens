//! Adds an [`Operation`] to every command, knowing where its input comes from and where
//! its output goes.

use crate::ir::{Category, Command, Node, Operation, RedirectKind, Span, Target, Word};
use crate::ops::{self, Io, Stdin};
use crate::parse::Call;
use crate::path;

pub(crate) fn annotate(node: &mut Node, io: &Io) {
    match node {
        Node::Seq { items, .. } => items.iter_mut().for_each(|n| annotate(n, io)),
        Node::And { .. } | Node::Or { .. } => {
            // A chain is a left-nested tree: walked in a loop, a long one costs no stack.
            let mut link = node;
            while let Node::And { left, right, .. } | Node::Or { left, right, .. } = link {
                annotate(right, io);
                link = &mut **left;
            }
            annotate(link, io);
        }
        Node::Pipeline { stages, .. } => {
            let last = stages.len().saturating_sub(1);
            let mut found = None;
            for (i, stage) in stages.iter_mut().enumerate() {
                let stage_io = Io {
                    stdin: if i == 0 {
                        io.stdin.clone()
                    } else {
                        Stdin::Pipe
                    },
                    piped_out: i < last || io.piped_out,
                    stdout_to: if i < last { None } else { io.stdout_to.clone() },
                    stderr_to: io.stderr_to.clone(),
                    found: found.take(),
                    ..fresh(io)
                };
                annotate(stage, &stage_io);
                // `find … | xargs rm`: the next stage gets the paths `find` lists.
                if let Node::Command(cmd) = stage {
                    found = ops::find_listed(cmd, &stage_io);
                }
            }
        }
        Node::Command(cmd) => command(cmd, io),
        Node::Subshell { body, .. } | Node::Background { body, .. } => annotate(body, io),
        Node::FunctionDef { body, .. } => annotate(body, &fresh(io)),
        Node::Group {
            body, redirects, ..
        } => {
            let inner = with_redirects(io, redirects);
            annotate(body, &inner);
        }
        Node::Loop {
            condition,
            body,
            redirects,
            ..
        } => {
            let inner = with_redirects(io, redirects);
            if let Some(c) = condition {
                annotate(c, &inner);
            }
            annotate(body, &inner);
        }
        Node::If {
            branches,
            else_body,
            ..
        } => {
            for b in branches {
                annotate(&mut b.condition, io);
                annotate(&mut b.body, io);
            }
            if let Some(e) = else_body {
                annotate(e, io);
            }
        }
        Node::Case { arms, .. } => {
            for arm in arms.iter_mut().filter_map(|a| a.body.as_mut()) {
                annotate(arm, io);
            }
        }
        Node::Opaque { .. } => {}
    }
}

/// The io of a block with its own redirects (`{ …; } > f`, `while …; done < f`).
fn with_redirects(io: &Io, redirects: &[crate::ir::Redirect]) -> Io {
    let mut inner = io.clone();
    for r in redirects {
        let Some(t) = &r.target else { continue };
        // `< <(cmd)` and `> >(cmd)` are pipes to that command, not files.
        let process = t.text.starts_with("<(") || t.text.starts_with(">(");
        // `3< f`, `3<<EOF`: another descriptor, not stdin.
        let stdin = r.fd.is_none_or(|fd| fd == 0);
        match r.kind {
            RedirectKind::Read | RedirectKind::Heredoc | RedirectKind::Herestring if !stdin => {}
            RedirectKind::Read if process => inner.stdin = Stdin::Pipe,
            RedirectKind::Write | RedirectKind::WriteAll | RedirectKind::Append if process => {
                match r.fd {
                    None | Some(1) => {
                        inner.stdout_to = None;
                        inner.piped_out = true;
                    }
                    Some(2) => inner.stderr_to = None,
                    _ => {}
                }
                if r.kind == RedirectKind::WriteAll {
                    inner.stderr_to = None;
                }
            }
            RedirectKind::Read => inner.stdin = Stdin::File(t.clone()),
            RedirectKind::Heredoc | RedirectKind::Herestring => {
                inner.stdin = Stdin::Text(t.clone())
            }
            RedirectKind::Write | RedirectKind::WriteAll if r.fd.is_none_or(|fd| fd == 1) => {
                inner.stdout_to = Some((t.clone(), false));
            }
            RedirectKind::Append if r.fd.is_none_or(|fd| fd == 1) => {
                inner.stdout_to = Some((t.clone(), true));
            }
            RedirectKind::Write | RedirectKind::Append if r.fd == Some(2) => {
                inner.stderr_to = Some(t.clone());
            }
            // `<&3`: stdin is descriptor 3, what it is not known (`/dev/fd/3` is no file
            // and no stream shlens can tell: ripgrep's rule can't be applied). `<&-` closes it.
            RedirectKind::Dup
                if r.fd == Some(0)
                    && t.text != "0"
                    && !t.text.is_empty()
                    && t.text.bytes().all(|b| b.is_ascii_digit()) =>
            {
                let mut fd = t.clone();
                fd.text = format!("/dev/fd/{}", t.text);
                inner.stdin = Stdin::File(fd);
            }
            _ => {}
        }
    }
    inner
}

fn command(cmd: &mut Command, io: &Io) {
    let mut io = with_redirects(io, &cmd.redirects);
    // The command runs where its wrappers take it; its redirects stay with the shell.
    io.shell_cwd = cmd.cwd.clone();
    cmd.cwd = crate::parse::run_cwd(cmd);
    for (k, w) in cmd.wrappers.iter().enumerate() {
        if w.name != "xargs" {
            continue;
        }
        match w.placeholder() {
            Some(r) => io.placeholder = Some((r.to_string(), "each input")),
            None => io.args_from_stdin = true,
        }
        // `xargs -a FILE`: the inputs come from the file (opened where xargs runs). The
        // command keeps xargs' stdin: only the words it is given come from the file.
        if let Some(mut f) = crate::wrappers::xargs_input(&w.args).filter(|_| io.args_from_stdin) {
            if let Some(d) = crate::parse::wrapper_cwd(None, &cmd.wrappers[..k]) {
                f.text = path::join(Some(&d), &f.text);
            }
            io.stdin = Stdin::File(f);
        }
    }
    let call = io.calls.get(&cmd.id).copied();
    let ssh = call.is_none()
        && cmd
            .argv
            .first()
            .is_some_and(|w| crate::parse::base_name(&w.text) == "ssh");
    if ssh {
        drop_stale_stdin_code(cmd);
    }
    let mut op = match call {
        // A function of the flow: its steps follow.
        Some(Call::Followed) => Some(ops::misc::function_call(cmd)),
        // Maybe a function, maybe the command of that name.
        Some(Call::Uncertain) => ops::unknown(cmd, &io),
        None => ops::describe(cmd, &io).or_else(|| ops::unknown(cmd, &io)),
    };
    // Files the wrappers open themselves (`time -o FILE`, `flock FILE`).
    let (read, written) = wrapper_files(cmd, &io);
    if op.is_none() && (!read.is_empty() || !written.is_empty()) {
        let argv: Vec<&str> = cmd.argv.iter().map(|w| w.text.as_str()).collect();
        op = Some(ops::op(
            Category::Other,
            &ops::unknown_phrase(&argv),
            &ops::unknown_short(&argv),
        ));
    }
    if let Some(op) = op.as_mut() {
        // The inputs of a move are what it moves: a file it moves is read first all the
        // same (`xargs -a list mv list dst`).
        for t in read {
            if op.category == Category::Move || !op.inputs.contains(&t) {
                op.inputs.push(t);
            }
        }
        // The outputs of a deletion are what it deletes: a file it deletes is written
        // first all the same (`flock lk rm lk`).
        for t in written {
            if op.category == Category::Delete || !op.outputs.contains(&t) {
                op.outputs.push(t);
            }
        }
    }
    if let Some(op) = op.as_mut() {
        // "run on `web1`:" is followed by the steps there: what is added comes first.
        let colon = (ssh || call.is_some() || cmd.inner.is_some()) && op.phrase.ends_with(':');
        if colon {
            op.phrase.pop();
        }
        apply_output(cmd, &io, op);
        // `echo hi > f > g` writes to g, and creates (or empties) f too.
        for r in &cmd.redirects {
            let Some(t) = &r.target else { continue };
            let opened = matches!(
                r.kind,
                RedirectKind::Write | RedirectKind::WriteAll | RedirectKind::Append
            );
            let process = t.text.starts_with("<(") || t.text.starts_with(">(");
            let target = file_target(&io, t);
            if opened
                && !process
                && !is_null(t)
                && !ops::is_device(t)
                && !op.outputs.contains(&target)
            {
                op.outputs.push(target);
            }
        }
        op.phrase = ops::with_notes(std::mem::take(&mut op.phrase), &cmd.wrappers);
        if colon {
            op.phrase.push(':');
        }
        // A step on another machine says so in its short form too.
        if let Some(note) = remote_note(cmd) {
            op.short = format!("{} {note}", op.short);
        }
        // An argument of several lines (a quoted string) must not break the phrase.
        for text in [&mut op.phrase, &mut op.short] {
            if text.contains('\n') {
                *text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
    }
    cmd.op = op;

    for s in &mut cmd.substitutions {
        annotate(
            s,
            &Io {
                piped_out: true,
                ..fresh(&io)
            },
        );
    }
    let each_found = cmd
        .inner
        .as_ref()
        .filter(|_| call.is_none())
        .and_then(|_| ops::find_each(cmd, &io));
    let ssh_io = (ssh && cmd.inner.is_some()).then(|| remote_io(cmd, &io));
    // `fd -x`: as `find -exec`.
    let runs_each = crate::views::runs_each(cmd);
    if let Some(inner) = cmd.inner.as_mut() {
        let name = cmd.argv.first().map_or("", |w| w.text.as_str());
        let inner_io = if call.is_some() {
            // The body runs in this shell, with the call's input and output.
            Io {
                stdin: io.stdin.clone(),
                piped_out: io.piped_out,
                stdout_to: io.stdout_to.clone(),
                stderr_to: io.stderr_to.clone(),
                ..fresh(&io)
            }
        } else if name == "find" || runs_each {
            Io {
                placeholder: Some(("{}".into(), "each found file")),
                found: each_found,
                ..fresh(&io)
            }
        } else if let Some(remote) = ssh_io {
            remote
        } else {
            Io {
                stdin: if matches!(io.stdin, Stdin::Text(_)) {
                    Stdin::Terminal
                } else {
                    io.stdin.clone()
                },
                piped_out: io.piped_out,
                stdout_to: io.stdout_to.clone(),
                stderr_to: io.stderr_to.clone(),
                // `find -exec sh -c 'rm {}'`, `xargs -I{} sh -c '… {}'`: the code gets
                // the placeholder replaced too (and `sh -c '…' _ {}` passes it on).
                placeholder: io.placeholder.clone(),
                found: io.found.clone(),
                ..fresh(&io)
            }
        };
        annotate(inner, &inner_io);
    }
    if ssh
        && cmd
            .op
            .as_ref()
            .is_some_and(|o| o.category == Category::Send)
        && let Some(inner) = cmd.inner.as_deref()
        && only_reads_there(cmd, &io, inner)
        && let Some(op) = cmd.op.as_mut()
    {
        op.category = Category::Fetch;
    }
}

/// Code read from a heredoc of `ssh` that is not its stdin after all: a redirect of stdin
/// later on the line (`ssh host <<EOF < file`) arrives after the command was built.
fn drop_stale_stdin_code(cmd: &mut Command) {
    let Some(s) = ops::remote::ssh_args(cmd.argv.get(1..).unwrap_or(&[])) else {
        return;
    };
    let stdin = crate::parse::stdin_text(&cmd.redirects).filter(|_| !s.no_stdin);
    // The heredocs of the command that are not its stdin.
    let stale: Vec<Span> = cmd
        .redirects
        .iter()
        .filter(|r| matches!(r.kind, RedirectKind::Heredoc | RedirectKind::Herestring))
        .filter_map(|r| r.target.as_ref())
        .filter(|t| stdin.as_ref().is_none_or(|w| w.span != t.span))
        .map(|t| t.span)
        .collect();
    let from_stale = |sp: Span| stale.iter().any(|h| h.start <= sp.start && sp.end <= h.end);
    let has_command = s.has_command();
    match cmd.inner.as_deref_mut() {
        Some(n) if !has_command && from_stale(n.span()) => cmd.inner = None,
        Some(Node::Command(c)) if has_command => {
            if c.inner.as_deref().is_some_and(|n| from_stale(n.span())) {
                c.inner = None;
            }
            if c.embedded.as_ref().is_some_and(|e| from_stale(e.span)) {
                c.embedded = None;
            }
        }
        _ => {}
    }
}

/// The note of the `ssh` wrapper of a command that runs on another machine ("on
/// `web1`").
fn remote_note(cmd: &Command) -> Option<&str> {
    cmd.wrappers
        .iter()
        .find(|w| w.name == "ssh")
        .and_then(|w| w.note.as_deref())
}

/// The io of the flow ssh runs there: its stdin is what ssh sends (a local file arrives
/// as a stream; a heredoc that is the code, without a command, is not its input), and
/// its output comes back through ssh: the local files of the ssh command are no files
/// there.
fn remote_io(cmd: &Command, io: &Io) -> Io {
    let args = ops::remote::ssh_args(cmd.argv.get(1..).unwrap_or(&[]));
    let stdin = match (&args, &io.stdin) {
        (None, _) => Stdin::Terminal,
        (Some(s), _) if s.no_stdin => Stdin::Terminal,
        (Some(s), Stdin::Text(_)) if !s.has_command() => Stdin::Terminal,
        (Some(_), Stdin::File(_)) => Stdin::Pipe,
        (Some(_), other) => other.clone(),
    };
    Io {
        stdin,
        piped_out: io.piped_out,
        ..fresh(io)
    }
}

/// Whether ssh only reads there: no forwarding, nothing of this machine sent but the
/// command, and every step there is known and reads only (no file written, also by a
/// redirect).
fn only_reads_there(cmd: &Command, io: &Io, inner: &Node) -> bool {
    let Some(s) = ops::remote::ssh_args(cmd.argv.get(1..).unwrap_or(&[])) else {
        return false;
    };
    let sends_input = !s.no_stdin
        && match &io.stdin {
            Stdin::Terminal => false,
            Stdin::Text(_) => s.has_command(),
            Stdin::Pipe | Stdin::File(_) => true,
        };
    // `-E`: a log written here.
    if sends_input || !s.forwards.is_empty() || s.other_forwards || s.log.is_some() {
        return false;
    }
    let mut stack = vec![inner];
    while let Some(n) = stack.pop() {
        match n {
            Node::Opaque { .. } => return false,
            Node::Command(c) => {
                // A further `ssh` that only reads there is `fetch`.
                let hop = c
                    .argv
                    .first()
                    .is_some_and(|w| crate::parse::base_name(&w.text) == "ssh");
                let reads = c.op.as_ref().is_some_and(|o| {
                    (hop && o.category == Category::Fetch
                        || matches!(
                            o.category,
                            Category::Read
                                | Category::Search
                                | Category::Find
                                | Category::Transform
                                | Category::Query
                                | Category::Compare
                                | Category::Print
                                | Category::Navigate
                        ))
                        && !o
                            .outputs
                            .iter()
                            .any(|t| matches!(t, Target::Path { .. } | Target::Matching(_)))
                });
                if !reads {
                    return false;
                }
                stack.extend(n.children());
            }
            n => stack.extend(n.children()),
        }
    }
    true
}

/// A default io that keeps what holds for the whole flow.
fn fresh(io: &Io) -> Io {
    Io {
        base_cwd: io.base_cwd.clone(),
        calls: std::rc::Rc::clone(&io.calls),
        ..Io::default()
    }
}

fn is_null(w: &Word) -> bool {
    w.text == "/dev/null"
}

/// The file of a redirect, opened where the shell is.
/// The files the wrappers of `cmd` open themselves, read and written, each resolved where
/// that wrapper runs.
fn wrapper_files(cmd: &Command, io: &Io) -> (Vec<Target>, Vec<Target>) {
    let (mut read, mut written) = (Vec::new(), Vec::new());
    for (k, w) in cmd.wrappers.iter().enumerate() {
        let mut f = crate::wrappers::files(&w.name, &w.args);
        if w.name == "xargs" {
            f.read.extend(crate::wrappers::xargs_input(&w.args));
        }
        if f.read.is_empty() && f.written.is_empty() {
            continue;
        }
        let cwd = crate::parse::wrapper_cwd(io.shell_cwd.clone(), &cmd.wrappers[..k]);
        let target = |w: &Word| Target::Path {
            path: w.text.clone(),
            resolved: path::join(cwd.as_deref(), &w.text),
            glob: w.glob,
            dynamic: w.dynamic,
        };
        let file = |w: &&Word| !ops::is_device(w);
        read.extend(f.read.iter().filter(file).map(target));
        written.extend(f.written.iter().map(|(w, _)| w).filter(file).map(target));
    }
    (read, written)
}

fn file_target(io: &Io, w: &Word) -> Target {
    Target::Path {
        path: w.text.clone(),
        resolved: path::join(io.shell_cwd.as_deref(), &w.text),
        glob: false,
        dynamic: w.dynamic,
    }
}

/// Folds the redirects of stdout and stderr into the operation.
fn apply_output(cmd: &Command, io: &Io, op: &mut Operation) {
    apply_stdout(cmd, io, op);
    // `2> file`; `2>&1` and `&> file` go where stdout goes.
    if let Some(err) = &io.stderr_to
        && !ops::is_device(err)
    {
        let target = file_target(io, err);
        if !op.outputs.contains(&target) {
            op.outputs.push(target);
            op.phrase
                .push_str(&format!(", errors to {}", ops::file_name(err)));
        }
    }
}

/// Folds `> file` / `>> file` into the operation.
fn apply_stdout(cmd: &Command, io: &Io, op: &mut Operation) {
    let Some((target, append)) = io.stdout_to.clone() else {
        return;
    };
    if is_null(&target) {
        op.phrase.push_str(" (output discarded)");
        op.outputs.retain(|t| *t != Target::Stdout);
        return;
    }
    // `> /dev/stderr`, `> /dev/tty`: still printed, no file.
    if ops::is_device(&target) {
        return;
    }
    let file = ops::file_name(&target);
    op.outputs.retain(|t| *t != Target::Stdout);
    op.outputs.push(file_target(io, &target));
    if op.category == Category::Print {
        op.category = Category::Write;
        let verb = if append { "append" } else { "write" };
        op.phrase = match op.phrase.strip_prefix("print ") {
            Some(rest) => format!("{verb} {rest} to {file}"),
            // "show the help of …", "list the hooks": not "write show …".
            None => {
                let verb = if append { "append to" } else { "save to" };
                format!("{}, {verb} {file}", op.phrase)
            }
        };
        op.short = format!("{verb} {file}");
    } else if op.category == Category::Other && cmd.argv.is_empty() && cmd.env.is_empty() {
        // A bare redirect: `> file`.
        op.category = Category::Write;
        op.phrase = format!("empty {file}");
        op.short = op.phrase.clone();
    } else {
        let verb = if append { "append to" } else { "save to" };
        op.phrase = format!("{}, {verb} {file}", op.phrase);
    }
}
