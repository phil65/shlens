//! Adds an [`Operation`] to every command, knowing where its input comes from and where
//! its output goes.

use crate::ir::{Category, Command, Node, Operation, RedirectKind, Span, Target, Word};
use crate::ops::{self, Io, Stdin};
use crate::path;

/// `literal`: the arguments of each command (by id) that start with a `~` bash does not
/// expand (see `parse::Counters::literal_tildes`).
pub(crate) fn annotate(node: &mut Node, io: &Io, literal: &Literal) {
    walk(node, io, &Opened::default(), literal);
}

/// The arguments of each command (by id, as positions in its `argv`) that start with a
/// `~` that is no home folder.
pub(crate) type Literal = std::collections::HashMap<usize, Vec<usize>>;

/// Where the files a command inherits from the redirects around it were opened: in the
/// directory the shell was in then, not where a `cd` inside took it (`{ cd /x; ls; } >
/// out.txt` and `sh -c 'cd /x && ls' > out.txt` write `./out.txt`). `None` is the
/// directory the command starts in, as for [`Command::cwd`].
#[derive(Debug, Clone, Default)]
struct Opened {
    stdin: Option<String>,
    stdout: Option<String>,
    stderr: Option<String>,
    /// Files the redirects of the blocks around opened, by the id of the block's first
    /// command (`{ a; } > f > g` creates f too, before `a` runs). One entry per block
    /// around (shared: every command of a block gets a copy).
    created: Vec<(usize, std::rc::Rc<OpenedFiles>)>,
}

/// The files redirects open besides the ones the output and errors of a command go to and
/// its input comes from.
#[derive(Debug, Clone, Default)]
struct OpenedFiles {
    written: Vec<Target>,
    /// `3< f`.
    read: Vec<Target>,
    /// For the phrase: "opening f for writing (descriptor 3)".
    notes: Vec<String>,
}

impl OpenedFiles {
    fn is_empty(&self) -> bool {
        self.written.is_empty() && self.read.is_empty()
    }
}

fn walk(node: &mut Node, io: &Io, at: &Opened, lit: &Literal) {
    match node {
        Node::Seq { items, .. } => items.iter_mut().for_each(|n| walk(n, io, at, lit)),
        Node::And { .. } | Node::Or { .. } => {
            // A chain is a left-nested tree: walked in a loop, a long one costs no stack.
            let mut link = node;
            while let Node::And { left, right, .. } | Node::Or { left, right, .. } = link {
                walk(right, io, at, lit);
                link = &mut **left;
            }
            walk(link, io, at, lit);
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
                walk(stage, &stage_io, at, lit);
                // `find … | xargs rm`: the next stage gets the paths `find` lists.
                if let Node::Command(cmd) = stage {
                    found = ops::find_listed(cmd, &stage_io);
                }
            }
        }
        Node::Command(cmd) => command(cmd, io, at, lit),
        Node::Subshell { body, .. } | Node::Background { body, .. } => walk(body, io, at, lit),
        Node::FunctionDef { body, .. } => walk(body, &fresh(io), &Opened::default(), lit),
        Node::Group {
            body, redirects, ..
        } => {
            let (inner, at) = block_redirects(&[&**body], io, at, redirects);
            walk(body, &inner, &at, lit);
        }
        Node::Loop {
            condition,
            body,
            redirects,
            ..
        } => {
            // A condition without a command (`while f() { :; }; do …`): the body's
            // first one runs first.
            let first: Vec<&Node> = condition.iter().map(|c| &**c).chain([&**body]).collect();
            let (inner, at) = block_redirects(&first, io, at, redirects);
            if let Some(c) = condition {
                walk(c, &inner, &at, lit);
            }
            walk(body, &inner, &at, lit);
        }
        Node::If {
            branches,
            else_body,
            ..
        } => {
            for b in branches {
                walk(&mut b.condition, io, at, lit);
                walk(&mut b.body, io, at, lit);
            }
            if let Some(e) = else_body {
                walk(e, io, at, lit);
            }
        }
        Node::Case { arms, .. } => {
            for arm in arms.iter_mut().filter_map(|a| a.body.as_mut()) {
                walk(arm, io, at, lit);
            }
        }
        Node::Opaque { .. } => {}
    }
}

/// The io of a block or loop with redirects of its own. The shell opens them before the
/// first command of the block runs, in the directory it is in then: the one of that
/// command (`first` starts the block). Every file opened for writing is created, also
/// the ones its output doesn't go to in the end: they go to that first command.
fn block_redirects(
    first: &[&Node],
    io: &Io,
    at: &Opened,
    redirects: &[crate::ir::Redirect],
) -> (Io, Opened) {
    let Some(cmd) = first_command(first) else {
        // No command in there: nothing runs that the redirects could be shown with.
        return with_redirects(io, at, redirects, None);
    };
    let (inner, mut at) = with_redirects(io, at, redirects, cmd.cwd.as_deref());
    let created = opened_files(redirects, cmd.cwd.as_deref());
    if !created.is_empty() {
        at.created.push((cmd.id, std::rc::Rc::new(created)));
    }
    (inner, at)
}

/// The first command `nodes` run, in this order (not one in a function they define).
fn first_command<'n>(nodes: &[&'n Node]) -> Option<&'n Command> {
    let mut stack: Vec<&Node> = nodes.iter().rev().copied().collect();
    while let Some(n) = stack.pop() {
        match n {
            Node::Command(c) => return Some(c),
            Node::FunctionDef { .. } => {}
            n => stack.extend(n.children().into_iter().rev()),
        }
    }
    None
}

/// The files `redirects` open (not devices, not `>(…)`), in `cwd`: every one written, and
/// the ones read on another descriptor than stdin.
fn opened_files(redirects: &[crate::ir::Redirect], cwd: Option<&str>) -> OpenedFiles {
    let mut out = OpenedFiles::default();
    // The output a redirect sends to its file, if no later one does.
    let outputs = |r: &crate::ir::Redirect| match (r.kind, r.fd) {
        (RedirectKind::WriteAll | RedirectKind::AppendAll, _) => (true, true),
        (_, fd) => (fd.is_none_or(|fd| fd == 1), fd == Some(2)),
    };
    for (i, r) in redirects.iter().enumerate() {
        let Some(t) = &r.target else { continue };
        let process = t.text.starts_with("<(") || t.text.starts_with(">(");
        if process || is_null(t) || ops::is_device(t) {
            continue;
        }
        let other = r.fd.filter(|fd| *fd > 2);
        let how = match r.kind {
            RedirectKind::Write | RedirectKind::WriteAll => "writing",
            RedirectKind::Append | RedirectKind::AppendAll => "appending",
            RedirectKind::Read if other.is_some() => "reading",
            _ => continue,
        };
        if r.kind == RedirectKind::Read {
            out.read.push(file_target(cwd, t));
        } else {
            out.written.push(file_target(cwd, t));
        }
        if let Some(fd) = other {
            out.notes.push(format!(
                ", opening {} for {how} (descriptor {fd})",
                ops::file_name(t)
            ));
            continue;
        }
        // `> f > g`: f is emptied too.
        let (out_there, err_there) = outputs(r);
        let (out_later, err_later) = redirects[i + 1..]
            .iter()
            .filter(|l| {
                matches!(
                    l.kind,
                    RedirectKind::Write
                        | RedirectKind::Append
                        | RedirectKind::WriteAll
                        | RedirectKind::AppendAll
                        | RedirectKind::Dup
                )
            })
            .map(outputs)
            .fold((false, false), |a, b| (a.0 | b.0, a.1 | b.1));
        let replaced = (!out_there || out_later) && (!err_there || err_later);
        if replaced {
            let verb = match r.kind {
                RedirectKind::Append | RedirectKind::AppendAll => "opening",
                _ => "emptying",
            };
            out.notes
                .push(format!(", also {verb} {}", ops::file_name(t)));
        }
    }
    out
}

/// The io under `redirects` (`{ …; } > f`, `while …; done < f`, a command's own), opened
/// in `cwd`.
fn with_redirects(
    io: &Io,
    at: &Opened,
    redirects: &[crate::ir::Redirect],
    cwd: Option<&str>,
) -> (Io, Opened) {
    let mut inner = io.clone();
    let mut at = at.clone();
    let here = || cwd.map(str::to_string);
    for r in redirects {
        let Some(t) = &r.target else { continue };
        // `< <(cmd)` and `> >(cmd)` are pipes to that command, not files.
        let process = t.text.starts_with("<(") || t.text.starts_with(">(");
        // `3< f`, `3<<EOF`: another descriptor, not stdin.
        let stdin = r.fd.is_none_or(|fd| fd == 0);
        match r.kind {
            RedirectKind::Read | RedirectKind::Heredoc | RedirectKind::Herestring if !stdin => {}
            RedirectKind::Read if process => inner.stdin = Stdin::Pipe,
            RedirectKind::Write
            | RedirectKind::WriteAll
            | RedirectKind::Append
            | RedirectKind::AppendAll
                if process =>
            {
                match r.fd {
                    None | Some(1) => {
                        inner.stdout_to = None;
                        inner.piped_out = true;
                    }
                    Some(2) => inner.stderr_to = None,
                    _ => {}
                }
                if matches!(r.kind, RedirectKind::WriteAll | RedirectKind::AppendAll) {
                    inner.stderr_to = None;
                }
            }
            RedirectKind::Read => {
                inner.stdin = Stdin::File(t.clone());
                at.stdin = here();
            }
            RedirectKind::Heredoc | RedirectKind::Herestring => {
                inner.stdin = Stdin::Text(t.clone())
            }
            RedirectKind::Write if r.fd.is_none_or(|fd| fd == 1) => {
                inner.stdout_to = Some((t.clone(), false));
                at.stdout = here();
            }
            RedirectKind::Append if r.fd.is_none_or(|fd| fd == 1) => {
                inner.stdout_to = Some((t.clone(), true));
                at.stdout = here();
            }
            RedirectKind::WriteAll | RedirectKind::AppendAll if r.fd.is_none_or(|fd| fd == 1) => {
                inner.stdout_to = Some((t.clone(), r.kind == RedirectKind::AppendAll));
                at.stdout = here();
                inner.stderr_to = None;
            }
            RedirectKind::Write | RedirectKind::Append if r.fd == Some(2) => {
                inner.stderr_to = Some(t.clone());
                at.stderr = here();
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
                at.stdin = here();
            }
            _ => {}
        }
    }
    (inner, at)
}

fn command(cmd: &mut Command, io: &Io, at: &Opened, lit: &Literal) {
    // The command runs where its wrappers take it; its redirects stay with the shell.
    let shell_cwd = cmd.cwd.clone();
    let (mut io, at) = with_redirects(io, at, &cmd.redirects, shell_cwd.as_deref());
    cmd.cwd = crate::parse::run_cwd(cmd);
    let mut xargs_stdin_reads = Vec::new();
    for (k, w) in cmd.wrappers.iter().enumerate() {
        if w.name != "xargs" {
            continue;
        }
        let arg_file = crate::wrappers::xargs_input(&w.args);
        let open_tty = crate::wrappers::xargs_open_tty(&w.args);
        match w.placeholder() {
            Some(r) => io.placeholder = Some((r.to_string(), "each input")),
            None => io.args_from_stdin = true,
        }
        if let Some(mut f) = arg_file {
            // `xargs -a FILE`: the inputs come from the file (opened where xargs runs).
            // The command keeps xargs' stdin: only the words it is given come from the file.
            if io.args_from_stdin {
                if let Some(d) = crate::parse::wrapper_cwd(None, &cmd.wrappers[..k]) {
                    f.text = path::join(Some(&d), &f.text);
                }
                io.args_from_file = Some(f);
            }
            if open_tty {
                io.stdin = Stdin::Terminal;
            }
        } else {
            // Without `-a`, xargs reads its inputs from its own stdin and runs the child
            // with `/dev/null` as stdin (or `/dev/tty` with `-o`).
            if let Stdin::File(f) = &io.stdin {
                if !ops::is_device(f) {
                    xargs_stdin_reads.push(file_target(at.stdin.as_deref(), f));
                }
                if io.args_from_stdin {
                    io.args_from_file = Some(f.clone());
                }
            }
            io.stdin = if open_tty {
                Stdin::Terminal
            } else {
                Stdin::File(Word {
                    text: "/dev/null".into(),
                    dynamic: false,
                    glob: false,
                    braces: false,
                    quoted: false,
                    span: cmd.span,
                })
            };
        }
    }
    // The handlers resolve the file of stdin where the shell opened it.
    io.shell_cwd = if matches!(io.stdin, Stdin::File(_)) {
        at.stdin.clone()
    } else {
        shell_cwd.clone()
    };
    // A command with a word that doesn't parse: unknown (only its redirects are known).
    let unread = io.unread.contains(&cmd.id);
    let ssh = cmd.function_call.is_none()
        && !unread
        && cmd
            .argv
            .first()
            .is_some_and(|w| crate::program::runs(&w.text, "ssh"));
    if ssh {
        drop_stale_stdin_code(cmd);
    }
    let mut op = match cmd.function_call.as_ref() {
        // A function of the flow: its steps follow.
        Some(fc) if fc.followed => Some(ops::misc::function_call(cmd)),
        // Maybe a function, maybe the command of that name (or past a call limit).
        Some(_) => ops::unknown(cmd, &io),
        None if unread => ops::unknown(cmd, &io),
        None => {
            // The handlers read the variables the flow exported like the ones in front.
            let own = cmd.env.len();
            if let Some(e) = io.environs.get(&cmd.id)
                && !crate::program::is_builtin(cmd)
            {
                let exported: Vec<_> = e
                    .assignments()
                    .into_iter()
                    .filter(|a| a.name != "PATH" && cmd.env.iter().all(|o| o.name != a.name))
                    .collect();
                cmd.env.extend(exported);
            }
            let mut described = ops::describe(cmd, &io);
            if let (Some(o), Some(at)) = (described.as_mut(), lit.get(&cmd.id)) {
                literal_tildes(cmd, &io, at, o);
            }
            cmd.env.truncate(own);
            described.or_else(|| ops::unknown(cmd, &io))
        }
    };
    // Files the wrappers open themselves (`time -o FILE`, `flock FILE`, `nohup.out`).
    let (mut read, written) = wrapper_files(cmd, shell_cwd.as_deref(), &io);
    read.extend(xargs_stdin_reads);
    // Files its redirects open, and the ones of the blocks around it before it runs
    // (`{ a; } > f > g`: f).
    let mut created = opened_files(&cmd.redirects, shell_cwd.as_deref());
    for (_, block) in at.created.iter().filter(|(id, _)| *id == cmd.id) {
        created.written.extend(block.written.iter().cloned());
        created.read.extend(block.read.iter().cloned());
        created.notes.extend(block.notes.iter().cloned());
    }
    read.extend(created.read.iter().cloned());
    if op.is_none() && (!read.is_empty() || !written.is_empty() || !created.is_empty()) {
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
        let colon =
            (ssh || cmd.function_call.is_some() || cmd.inner.is_some()) && op.phrase.ends_with(':');
        if colon {
            op.phrase.pop();
        }
        brace_targets(cmd, op);
        apply_output(cmd, &io, &at, op);
        // `echo hi > f > g` writes to g, and creates (or empties) f too; so do the
        // redirects of the blocks it starts.
        // A set: a command can hold thousands of redirects.
        let key = |t: &Target| match t {
            Target::Path {
                path,
                resolved,
                glob,
                dynamic,
            } => Some((path.clone(), resolved.clone(), *glob, *dynamic)),
            _ => None,
        };
        let mut listed: std::collections::HashSet<_> = op.outputs.iter().filter_map(key).collect();
        for note in &created.notes {
            op.phrase.push_str(note);
        }
        for target in created.written {
            if key(&target).is_none_or(|k| listed.insert(k)) {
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
        walk(
            s,
            &Io {
                piped_out: true,
                ..fresh(&io)
            },
            &Opened::default(),
            lit,
        );
    }
    let each_found = cmd
        .inner
        .as_ref()
        .filter(|_| cmd.function_call.is_none())
        .and_then(|_| ops::find_each(cmd, &io));
    let ssh_io = (ssh && cmd.inner.is_some()).then(|| remote_io(cmd, &io));
    // `fd -x`: as `find -exec`.
    let runs_each = crate::views::runs_each(cmd);
    if let Some(inner) = cmd.inner.as_mut() {
        let name = cmd.argv.first().map_or("", |w| w.text.as_str());
        let mut shares_io = true;
        let inner_io = if cmd.function_call.is_some() {
            // The body runs in this shell, with the call's input and output.
            Io {
                stdin: io.stdin.clone(),
                piped_out: io.piped_out,
                stdout_to: io.stdout_to.clone(),
                stderr_to: io.stderr_to.clone(),
                ..fresh(&io)
            }
        } else if name == "find" || runs_each {
            shares_io = false;
            Io {
                placeholder: Some(("{}".into(), "each found file")),
                found: each_found,
                ..fresh(&io)
            }
        } else if let Some(remote) = ssh_io {
            shares_io = false;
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
        // The code gets the files of this command where they were opened.
        let inner_at = if shares_io {
            Opened {
                created: Vec::new(),
                ..at.clone()
            }
        } else {
            Opened::default()
        };
        walk(inner, &inner_io, &inner_at, lit);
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
                    .is_some_and(|w| crate::program::runs(&w.text, "ssh"));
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

/// `cat '~/notes.txt'`: bash expands no quoted `~`, the file is in a folder of that name.
/// The handlers resolve every `~` in front as the home folder: they describe the command
/// again with `./` in front of the arguments at `positions`, and its files are taken from
/// there (each resolved where that handler resolves it: `git -C DIR`, `fd
/// --base-directory DIR`). The phrase keeps the words as written.
fn literal_tildes(cmd: &Command, io: &Io, positions: &[usize], op: &mut Operation) {
    let mut moved = cmd.clone();
    for &i in positions {
        if let Some(w) = moved.argv.get_mut(i) {
            w.text.insert_str(0, "./");
        }
    }
    if let Some(again) = ops::describe(&moved, io) {
        op.inputs = again.inputs;
        op.outputs = again.outputs;
    }
}

/// `rm -rf {~/a,~/b}`, `rm {/etc/x,y}`: bash expands the braces before the `~` and
/// before the word is a path; a list in front whose words are not all relative is no
/// folder under the one the command runs in. Its targets get the folder in front of each
/// word of the list that is relative (`{~/a,/w/b}`), as a brace list again.
fn brace_targets(cmd: &Command, op: &mut Operation) {
    let expands = |path: &str| {
        cmd.argv
            .iter()
            .any(|w| w.braces && w.text.starts_with(path))
    };
    for t in op.inputs.iter_mut().chain(op.outputs.iter_mut()) {
        let (path, resolved) = match t {
            Target::Path {
                path,
                resolved,
                glob: true,
                ..
            } if expands(path) => (path.as_str(), resolved),
            Target::Matching(m) if expands(&m.path) => (m.path.as_str(), &mut m.resolved),
            _ => continue,
        };
        if let Some(list) = spread_braces(path, resolved, cmd.cwd.as_deref()) {
            *resolved = list;
        }
    }
}

/// `{A,B}REST` resolved as `resolved`: the folder put in front of each relative `AREST`
/// alone (`None` when every one is relative, or the path starts with no list).
fn spread_braces(path: &str, resolved: &str, cwd: Option<&str>) -> Option<String> {
    let (words, rest) = leading_brace_list(path)?;
    let full: Vec<String> = words.iter().map(|w| format!("{w}{rest}")).collect();
    let rooted = |w: &str| w.starts_with(['/', '~', '$']);
    if !full.iter().any(|w| rooted(w)) {
        return None;
    }
    // The folder the handler put in front: what is left of `resolved` before `path`.
    let folder = match resolved.strip_suffix(path) {
        Some("") => None,
        Some(f) => Some(f.trim_end_matches('/'))
            .filter(|f| !f.is_empty())
            .or(Some("/")),
        None => cwd,
    };
    let joined: Vec<String> = full
        .iter()
        .map(|w| {
            if rooted(w) {
                w.clone()
            } else {
                path::join(folder, w)
            }
        })
        .collect();
    Some(format!("{{{}}}", joined.join(",")))
}

/// The words of the brace list `path` starts with (split at its own commas) and what
/// follows it; `None` without one (`{a}`, `{1..3}` make no list of words with a `,`).
fn leading_brace_list(path: &str) -> Option<(Vec<&str>, &str)> {
    let body = path.strip_prefix('{')?;
    let mut depth = 0usize;
    let mut start = 0;
    let mut words = Vec::new();
    for (i, c) in body.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => {
                words.push(&body[start..i]);
                return (words.len() > 1).then(|| (words, &body[i + 1..]));
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                words.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    None
}

/// A default io that keeps what holds for the whole flow.
fn fresh(io: &Io) -> Io {
    Io {
        base_cwd: io.base_cwd.clone(),
        unread: std::rc::Rc::clone(&io.unread),
        environs: std::rc::Rc::clone(&io.environs),
        ..Io::default()
    }
}

fn is_null(w: &Word) -> bool {
    w.text == "/dev/null"
}

/// The files the wrappers of `cmd` open themselves, read and written, each resolved where
/// that wrapper runs.
fn wrapper_files(cmd: &Command, shell_cwd: Option<&str>, io: &Io) -> (Vec<Target>, Vec<Target>) {
    let (mut read, mut written) = (Vec::new(), Vec::new());
    let stdout_terminal = !io.piped_out
        && io
            .stdout_to
            .as_ref()
            .is_none_or(|(w, _)| w.text == "/dev/tty");
    for (k, w) in cmd.wrappers.iter().enumerate() {
        let mut f = crate::wrappers::files(&w.name, &w.args);
        if w.name == "xargs" {
            f.read.extend(crate::wrappers::xargs_input(&w.args));
        }
        if w.name == "nohup" && stdout_terminal {
            f.written.push((
                Word {
                    text: "nohup.out".into(),
                    dynamic: false,
                    glob: false,
                    braces: false,
                    quoted: false,
                    span: cmd.span,
                },
                true,
            ));
        }
        if f.read.is_empty() && f.written.is_empty() {
            continue;
        }
        let cwd = crate::parse::wrapper_cwd(shell_cwd.map(str::to_string), &cmd.wrappers[..k]);
        let target = |w: &Word| Target::Path {
            path: w.text.clone(),
            resolved: path::join(cwd.as_deref(), &w.text),
            glob: w.may_split(),
            dynamic: w.dynamic,
        };
        let file = |w: &&Word| !ops::is_device(w);
        read.extend(f.read.iter().filter(file).map(target));
        written.extend(f.written.iter().map(|(w, _)| w).filter(file).map(target));
    }
    (read, written)
}

/// The file of a redirect, opened in `cwd`.
fn file_target(cwd: Option<&str>, w: &Word) -> Target {
    Target::Path {
        path: w.text.clone(),
        resolved: path::join(cwd, &w.text),
        glob: false,
        dynamic: w.dynamic,
    }
}

/// Folds the redirects of stdout and stderr into the operation.
fn apply_output(cmd: &Command, io: &Io, at: &Opened, op: &mut Operation) {
    apply_stdout(cmd, io, at, op);
    // `2> file`; `2>&1` and `&> file` go where stdout goes.
    if let Some(err) = &io.stderr_to
        && !ops::is_device(err)
    {
        let target = file_target(at.stderr.as_deref(), err);
        if !op.outputs.contains(&target) {
            op.outputs.push(target);
            op.phrase
                .push_str(&format!(", errors to {}", ops::file_name(err)));
        }
    }
}

/// Folds `> file` / `>> file` into the operation.
fn apply_stdout(cmd: &Command, io: &Io, at: &Opened, op: &mut Operation) {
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
    op.outputs.push(file_target(at.stdout.as_deref(), &target));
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
