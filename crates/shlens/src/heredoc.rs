//! Heredocs, found the way bash finds them, before tree-sitter-bash reads the source.
//!
//! bash's rule is line-based: a `<<` / `<<-` outside quotes, comments and arithmetic
//! opens a heredoc; its body starts after the line the opener is on (after the line
//! break that ends the command line, not one inside quotes or a `$(…)`), heredocs of one
//! line in order, and ends at the first line that *is* the delimiter (leading tabs
//! stripped for `<<-`; in an unquoted body a line continued with `\` is joined first).
//! tree-sitter-bash's scanner ends a body at a line that only starts with the delimiter
//! (also after blanks), and its grammar allows little after the opener on its line
//! (`cat <<EOF; next` is an error).
//!
//! [`prepare`] finds the heredocs and gives tree-sitter a text in which every opener
//! (`<<'EOF'`) is a plain input redirect (`<______`) and every body with its closing
//! line is cut out (the line breaks around stay). The lowering maps positions back to
//! the source ([`start`], [`end`]) and takes a body and what it expands from
//! [`Heredoc`].

use std::borrow::Cow;
use std::ops::Range;

/// A heredoc of the source; positions are bytes of the source given to [`prepare`].
#[derive(Debug, Clone)]
pub(crate) struct Heredoc<'s> {
    /// Where `<<` starts.
    pub op: usize,
    /// The end of the delimiter word.
    pub opener_end: usize,
    /// Where the body starts.
    pub body_start: usize,
    /// The body as written, without the closing line.
    pub body: &'s str,
    /// The end of the closing delimiter (of the body when it never comes).
    pub end: usize,
    /// The closing delimiter came.
    pub terminated: bool,
    /// What the shell expands in the body, in order (nothing when the delimiter is
    /// quoted).
    pub expansions: Vec<Expansion>,
}

impl Heredoc<'_> {
    /// The same heredoc in a source that starts `by` bytes later.
    pub(crate) fn shifted_back(&self, by: usize) -> Self {
        let mut h = self.clone();
        h.op -= by;
        h.opener_end -= by;
        h.body_start -= by;
        h.end -= by;
        for e in &mut h.expansions {
            e.range = e.range.start - by..e.range.end - by;
        }
        h
    }

    /// The text of an expansion of this body.
    pub(crate) fn text_of(&self, range: &Range<usize>) -> &str {
        self.body
            .get(range.start - self.body_start..range.end - self.body_start)
            .unwrap_or("")
    }

    /// The code of a command substitution of this body (`None` for other expansions).
    pub(crate) fn code_of(&self, e: &Expansion) -> Option<Range<usize>> {
        let Range { start, end } = e.range.clone();
        let text = self.text_of(&e.range).as_bytes();
        let (open, close) = match e.kind {
            ExpansionKind::Command => (2, b')'),
            ExpansionKind::Backtick => (1, b'`'),
            _ => return None,
        };
        let closed = text.len() > open && text.last() == Some(&close);
        Some(start + open..end - usize::from(closed))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExpansionKind {
    /// `$x`, `${…}`.
    Variable,
    /// `$((…))`, `$[…]`.
    Arithmetic,
    /// `$(…)`.
    Command,
    /// `` `…` ``.
    Backtick,
}

#[derive(Debug, Clone)]
pub(crate) struct Expansion {
    pub kind: ExpansionKind,
    /// The whole expansion (`$(…)` with `$(` and `)`).
    pub range: Range<usize>,
}

/// A source for tree-sitter-bash without the heredoc bodies (see the module docs).
pub(crate) struct Prepared<'s> {
    pub text: Cow<'s, str>,
    /// Where bodies were cut out of `text`.
    pub cuts: Vec<Cut>,
    /// In source order.
    pub heredocs: Vec<Heredoc<'s>>,
}

impl Prepared<'_> {
    /// Every heredoc found its delimiter.
    pub(crate) fn complete(&self) -> bool {
        self.heredocs.iter().all(|h| h.terminated)
    }
}

/// A body (with its closing line) cut out of the parsed text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cut {
    /// The position in the parsed text.
    at: usize,
    /// Bytes cut out here and before.
    shift: usize,
}

/// The source position of a node starting at `p` of the parsed text (after a body cut
/// out right there).
pub(crate) fn start(cuts: &[Cut], p: usize) -> usize {
    match cuts.partition_point(|c| c.at <= p) {
        0 => p,
        i => p + cuts[i - 1].shift,
    }
}

/// The source position of a node ending at `p` of the parsed text (before a body cut
/// out right there).
pub(crate) fn end(cuts: &[Cut], p: usize) -> usize {
    match cuts.partition_point(|c| c.at < p) {
        0 => p,
        i => p + cuts[i - 1].shift,
    }
}

pub(crate) fn prepare(src: &str) -> Prepared<'_> {
    fn plain(src: &str) -> Prepared<'_> {
        Prepared {
            text: Cow::Borrowed(src),
            cuts: Vec::new(),
            heredocs: Vec::new(),
        }
    }
    if !src.contains("<<") {
        return plain(src);
    }
    let heredocs = Scanner::new(src.as_bytes(), src.len()).heredocs(src);
    if heredocs.is_empty() {
        return plain(src);
    }
    // The text without the bodies: tree-sitter-bash takes time for every token, and
    // blanks of the same length are many tokens (a run of spaces takes quadratic time).
    let mut bodies: Vec<Range<usize>> = heredocs
        .iter()
        .map(|h| h.body_start..h.end)
        .filter(|r| !r.is_empty())
        .collect();
    bodies.sort_by_key(|r| r.start);
    let b = src.as_bytes();
    let mut text = Vec::with_capacity(src.len());
    let mut cuts: Vec<Cut> = Vec::with_capacity(bodies.len());
    let mut pos = 0;
    for body in &bodies {
        if body.start < pos {
            // Bodies don't overlap; if they did, nothing is cut.
            return plain(src);
        }
        text.extend_from_slice(&b[pos..body.start]);
        let shift = cuts.last().map_or(0, |c| c.shift) + body.len();
        cuts.push(Cut {
            at: text.len(),
            shift,
        });
        pos = body.end;
    }
    text.extend_from_slice(&b[pos..]);
    // Every opener a plain input redirect (`<____`), at its position in the text.
    for h in &heredocs {
        let before = bodies.partition_point(|r| r.start < h.op);
        let at = h.op - before.checked_sub(1).map_or(0, |i| cuts[i].shift);
        text[at] = b'<';
        text[at + 1..at + h.opener_end - h.op].fill(b'_');
    }
    // Whole lines were cut and whole characters replaced by ASCII: still UTF-8.
    match String::from_utf8(text) {
        Ok(text) => Prepared {
            text: Cow::Owned(text),
            cuts,
            heredocs,
        },
        Err(_) => plain(src),
    }
}

/// How a frame of code ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Close {
    /// The end of the input.
    End,
    /// `)`: `$(…)`, `<(…)`, `>(…)`.
    Paren,
    /// `))`: `$((…))`, `((…))`.
    Arithmetic,
    /// `]`: `$[…]`.
    Bracket,
    /// `` ` ``: `` `…` ``.
    Backtick,
}

#[derive(Debug)]
struct Code {
    close: Close,
    /// Open `(` (and `[` in `$[…]`).
    parens: usize,
    /// Heredocs opened on the current line, waiting for its end.
    pending: Vec<Pending>,
    /// At the start of a command (where `((`, `[[` and `case` are keywords).
    at_command: bool,
    /// Inside `[[ … ]]`.
    test: bool,
    /// Open `case … esac`: a `)` ends a pattern.
    cases: usize,
}

impl Code {
    fn new(close: Close) -> Self {
        Self {
            close,
            parens: 0,
            pending: Vec::new(),
            at_command: true,
            test: false,
            cases: 0,
        }
    }

    fn arithmetic(&self) -> bool {
        matches!(self.close, Close::Arithmetic | Close::Bracket)
    }
}

#[derive(Debug)]
enum Frame {
    Code(Code),
    DoubleQuote,
    /// `${…}`.
    Parameter,
}

fn backtick() -> Frame {
    Frame::Code(Code::new(Close::Backtick))
}

#[derive(Debug)]
struct Pending {
    op: usize,
    opener_end: usize,
    delimiter: Vec<u8>,
    quoted: bool,
    dash: bool,
}

/// How a body ended.
enum BodyEnd {
    /// At its delimiter line: the body, the end of the delimiter, where reading goes on.
    Line(usize, usize, usize),
    /// At `EOF)` inside `$(…)`: the `)` is code again (`` ` `` inside `` `…` ``).
    Paren(usize, usize),
    /// Never.
    Missing,
}

/// A lexer that knows just enough of bash to find heredocs: quotes, escapes, comments,
/// `$(…)` / `` `…` `` / `${…}` / arithmetic nesting and the line breaks that end a
/// command line.
/// Iterative (a stack of frames): input nests as deep as it likes.
struct Scanner<'b> {
    b: &'b [u8],
    /// Where the input ends for this scanner.
    limit: usize,
    i: usize,
    frames: Vec<Frame>,
    /// Heredocs as their bodies are read.
    found: Vec<(Pending, Range<usize>, usize, bool)>,
}

const META: &[u8] = b" \t\n;&|()<>";

impl<'b> Scanner<'b> {
    fn new(b: &'b [u8], limit: usize) -> Self {
        Self {
            b,
            limit,
            i: 0,
            frames: Vec::new(),
            found: Vec::new(),
        }
    }

    fn at(&self, i: usize) -> Option<u8> {
        (i < self.limit).then(|| self.b[i])
    }

    fn heredocs<'s>(mut self, src: &'s str) -> Vec<Heredoc<'s>> {
        self.frames.push(Frame::Code(Code::new(Close::End)));
        while self.i < self.limit {
            self.step();
        }
        // Openers whose line never ended: no body at all.
        let limit = self.limit;
        for f in std::mem::take(&mut self.frames) {
            if let Frame::Code(c) = f {
                for p in c.pending {
                    self.found.push((p, limit..limit, limit, false));
                }
            }
        }
        let mut out: Vec<Heredoc> = self
            .found
            .into_iter()
            .map(|(p, body, end, terminated)| Heredoc {
                op: p.op,
                opener_end: p.opener_end,
                body_start: body.start,
                expansions: if p.quoted {
                    Vec::new()
                } else {
                    expansions(src.as_bytes(), body.clone())
                },
                body: &src[body],
                end,
                terminated,
            })
            .collect();
        out.sort_by_key(|h| h.op);
        out
    }

    /// Runs from `from` inside `frame` until it closes; where it closed.
    fn skip(b: &[u8], frame: Frame, from: usize, limit: usize) -> usize {
        let mut s = Scanner::new(b, limit);
        s.i = from;
        s.frames.push(frame);
        while s.i < s.limit && !s.frames.is_empty() {
            s.step();
        }
        s.i.min(limit)
    }

    fn step(&mut self) {
        let c = self.b[self.i];
        let next = self.at(self.i + 1);
        let in_quotes = self.frames.len() >= 2
            && matches!(self.frames[self.frames.len() - 2], Frame::DoubleQuote);
        match self.frames.last() {
            Some(Frame::Code(_)) => self.code(c, next),
            Some(Frame::DoubleQuote) => match c {
                b'\\' => self.i += 2,
                b'"' => self.pop(1),
                b'$' => self.dollar(false),
                b'`' => self.push(backtick(), 1),
                _ => self.i += 1,
            },
            Some(Frame::Parameter) => match c {
                b'\\' => self.i += 2,
                // Inside `"${…}"` a single quote is text.
                b'\'' if !in_quotes => self.single_quote(),
                b'"' => self.push(Frame::DoubleQuote, 1),
                b'$' => self.dollar(false),
                b'`' => self.push(backtick(), 1),
                b'}' => self.pop(1),
                _ => self.i += 1,
            },
            None => self.i = self.limit,
        }
    }

    fn push(&mut self, f: Frame, len: usize) {
        self.i += len;
        self.frames.push(f);
    }

    /// Closes the innermost frame; heredocs still waiting go to the code around it.
    fn pop(&mut self, len: usize) {
        self.i += len;
        if let Some(Frame::Code(c)) = self.frames.pop()
            && !c.pending.is_empty()
            && let Some(outer) = self.frames.iter_mut().rev().find_map(|f| match f {
                Frame::Code(o) => Some(o),
                _ => None,
            })
        {
            outer.pending.extend(c.pending);
        }
        if let Some(Frame::Code(c)) = self.frames.last_mut() {
            c.at_command = false;
        }
    }

    fn single_quote(&mut self) {
        let from = self.i + 1;
        self.i = match self.b[from.min(self.limit)..self.limit]
            .iter()
            .position(|&c| c == b'\'')
        {
            Some(p) => from + p + 1,
            None => self.limit,
        };
    }

    /// At a `$`.
    fn dollar(&mut self, in_code: bool) {
        match (self.at(self.i + 1), self.at(self.i + 2)) {
            (Some(b'('), Some(b'(')) => self.push(Frame::Code(Code::new(Close::Arithmetic)), 3),
            (Some(b'('), _) => self.push(Frame::Code(Code::new(Close::Paren)), 2),
            (Some(b'{'), _) => self.push(Frame::Parameter, 2),
            (Some(b'['), _) => self.push(Frame::Code(Code::new(Close::Bracket)), 2),
            (Some(b'"'), _) if in_code => self.push(Frame::DoubleQuote, 2),
            (Some(b'\''), _) if in_code => {
                // `$'…'`: backslash escapes inside.
                let mut i = self.i + 2;
                while let Some(c) = self.at(i) {
                    match c {
                        b'\\' => i += 2,
                        b'\'' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
                self.i = i.min(self.limit);
            }
            _ => self.i += 1,
        }
    }

    fn word_start(&self, i: usize) -> bool {
        i == 0 || META.contains(&self.b[i - 1])
    }

    fn code(&mut self, c: u8, next: Option<u8>) {
        let word_start = self.word_start(self.i);
        let third = self.at(self.i + 2);
        let Some(Frame::Code(code)) = self.frames.last_mut() else {
            return;
        };
        let arithmetic = code.arithmetic();
        match c {
            b'\\' => {
                if next != Some(b'\n') {
                    code.at_command = false;
                }
                self.i += 2;
            }
            b'\'' if !arithmetic => {
                code.at_command = false;
                self.single_quote();
            }
            b'"' => {
                code.at_command = false;
                self.push(Frame::DoubleQuote, 1);
            }
            b'`' if code.close == Close::Backtick => self.pop(1),
            b'`' => {
                code.at_command = false;
                self.push(backtick(), 1);
            }
            b'$' => {
                code.at_command = false;
                self.dollar(true);
            }
            b'#' if !arithmetic && word_start => {
                self.i = match self.b[self.i..self.limit].iter().position(|&c| c == b'\n') {
                    Some(p) => self.i + p,
                    None => self.limit,
                };
            }
            b'<' | b'>' if next == Some(b'(') && !arithmetic => {
                code.at_command = false;
                self.push(Frame::Code(Code::new(Close::Paren)), 2);
            }
            b'<' if next == Some(b'<') => {
                code.at_command = false;
                if third == Some(b'<') {
                    self.i += 3;
                } else if arithmetic || code.test {
                    self.i += 2;
                } else {
                    self.opener();
                }
            }
            b'(' if !arithmetic && code.at_command && next == Some(b'(') => {
                self.push(Frame::Code(Code::new(Close::Arithmetic)), 2);
            }
            b'(' | b'[' if c == b'(' || code.close == Close::Bracket => {
                code.parens += 1;
                code.at_command = true;
                self.i += 1;
            }
            b')' if code.close == Close::Arithmetic && code.parens == 0 && next == Some(b')') => {
                self.pop(2);
            }
            b')' if code.parens > 0 => {
                code.parens -= 1;
                code.at_command = false;
                self.i += 1;
            }
            b')' if code.close == Close::Paren && code.cases == 0 => self.pop(1),
            b')' => {
                // The end of a `case` pattern.
                code.at_command = true;
                self.i += 1;
            }
            b']' if code.close == Close::Bracket => {
                if code.parens == 0 {
                    self.pop(1);
                } else {
                    code.parens -= 1;
                    self.i += 1;
                }
            }
            b'\n' => {
                self.i += 1;
                code.at_command = true;
                if !code.pending.is_empty() {
                    let pending = std::mem::take(&mut code.pending);
                    let closer = match code.close {
                        Close::Paren => Some(b')'),
                        Close::Backtick => Some(b'`'),
                        _ => None,
                    };
                    self.bodies(pending, closer);
                }
            }
            b';' | b'&' | b'|' => {
                code.at_command = true;
                self.i += 1;
            }
            b' ' | b'\t' | b'\r' => self.i += 1,
            _ if word_start
                && !arithmetic
                && (c.is_ascii_alphabetic()
                    || c == b'['
                    || c == b']'
                    || c == b'{'
                    || c == b'!') =>
            {
                let len = self.b[self.i..self.limit]
                    .iter()
                    .take_while(|c| {
                        c.is_ascii_alphabetic() || matches!(c, b'[' | b']' | b'{' | b'!')
                    })
                    .count();
                let end = self.i + len;
                let whole = self.at(end).is_none_or(|c| META.contains(&c));
                let Some(Frame::Code(code)) = self.frames.last_mut() else {
                    return;
                };
                let word = &self.b[self.i..end];
                if !whole {
                    code.at_command = false;
                    self.i += 1;
                    return;
                }
                let command = code.at_command;
                code.at_command = false;
                match word {
                    b"case" if command => code.cases += 1,
                    b"esac" => code.cases = code.cases.saturating_sub(1),
                    b"[[" if command => code.test = true,
                    b"]]" => code.test = false,
                    b"if" | b"then" | b"else" | b"elif" | b"do" | b"while" | b"until" | b"time"
                    | b"for" | b"select" | b"{" | b"!"
                        if command =>
                    {
                        code.at_command = true;
                    }
                    _ => {}
                }
                self.i = end;
            }
            _ => {
                code.at_command = false;
                self.i += 1;
            }
        }
    }

    /// At `<<` (not `<<<`): reads the delimiter, and the heredoc waits for the end of
    /// the line.
    fn opener(&mut self) {
        let op = self.i;
        let mut j = op + 2;
        let dash = self.at(j) == Some(b'-');
        j += usize::from(dash);
        while matches!(self.at(j), Some(b' ' | b'\t')) {
            j += 1;
        }
        let mut delimiter = Vec::new();
        let mut quoted = false;
        while let Some(c) = self.at(j) {
            match c {
                _ if META.contains(&c) => break,
                b'\'' => {
                    quoted = true;
                    let Some(p) = self.b[j + 1..self.limit].iter().position(|&c| c == b'\'') else {
                        // An unfinished quote: not read here.
                        self.i = op + 2;
                        return;
                    };
                    delimiter.extend_from_slice(&self.b[j + 1..j + 1 + p]);
                    j += p + 2;
                }
                b'"' => {
                    quoted = true;
                    let mut k = j + 1;
                    loop {
                        match self.at(k) {
                            None => {
                                self.i = op + 2;
                                return;
                            }
                            Some(b'"') => break,
                            Some(b'\\')
                                if matches!(
                                    self.at(k + 1),
                                    Some(b'$' | b'`' | b'"' | b'\\' | b'\n')
                                ) =>
                            {
                                delimiter.push(self.b[k + 1]);
                                k += 2;
                            }
                            Some(c) => {
                                delimiter.push(c);
                                k += 1;
                            }
                        }
                    }
                    j = k + 1;
                }
                b'\\' => {
                    quoted = true;
                    if let Some(n) = self.at(j + 1) {
                        delimiter.push(n);
                    }
                    j += 2;
                }
                b'$' if matches!(self.at(j + 1), Some(b'\'' | b'"')) => {
                    quoted = true;
                    j += 1;
                }
                _ => {
                    delimiter.push(c);
                    j += 1;
                }
            }
        }
        let j = j.min(self.limit);
        if delimiter.is_empty() && !quoted {
            // `<<` without a word: a syntax error, left to the grammar.
            self.i = op + 2;
            return;
        }
        if let Some(Frame::Code(code)) = self.frames.last_mut() {
            code.pending.push(Pending {
                op,
                opener_end: j,
                delimiter,
                quoted,
                dash,
            });
        }
        self.i = j;
    }

    /// Reads the bodies of the heredocs of the line that just ended.
    /// `closer`: what ends the substitution the heredocs are in (`)`, `` ` ``).
    fn bodies(&mut self, pending: Vec<Pending>, closer: Option<u8>) {
        let mut pos = self.i;
        let mut waiting = pending.into_iter();
        while let Some(p) = waiting.next() {
            match self.body(&p, pos, closer) {
                BodyEnd::Line(body_end, end, next) => {
                    self.found.push((p, pos..body_end, end, true));
                    pos = next;
                }
                BodyEnd::Paren(body_end, end) => {
                    self.found.push((p, pos..body_end, end, true));
                    pos = end;
                    // The rest wait for the next line break.
                    if let Some(Frame::Code(code)) = self.frames.last_mut() {
                        code.pending.extend(waiting);
                    }
                    break;
                }
                BodyEnd::Missing => {
                    let limit = self.limit;
                    self.found.push((p, pos.min(limit)..limit, limit, false));
                    for p in waiting.by_ref() {
                        self.found.push((p, limit..limit, limit, false));
                    }
                    pos = limit;
                }
            }
        }
        self.i = pos;
    }

    fn line_end(&self, from: usize) -> usize {
        match self.b[from..self.limit].iter().position(|&c| c == b'\n') {
            Some(p) => from + p,
            None => self.limit,
        }
    }

    fn body(&self, p: &Pending, start: usize, closer: Option<u8>) -> BodyEnd {
        let mut pos = start;
        while pos < self.limit {
            let line_start = pos;
            let mut line_end = self.line_end(pos);
            // An unquoted body joins a line ending in `\` with the next one.
            let mut joined: Option<Vec<u8>> = None;
            if !p.quoted {
                let mut seg = line_start;
                while line_end < self.limit && odd_backslashes(&self.b[seg..line_end]) {
                    let j = joined.get_or_insert_with(Vec::new);
                    j.extend_from_slice(&self.b[seg..line_end - 1]);
                    seg = line_end + 1;
                    line_end = self.line_end(seg);
                }
                if let Some(j) = &mut joined {
                    j.extend_from_slice(&self.b[seg..line_end]);
                }
            }
            let line: &[u8] = joined.as_deref().unwrap_or(&self.b[line_start..line_end]);
            let tabs = if p.dash {
                line.iter().take_while(|&&c| c == b'\t').count()
            } else {
                0
            };
            let text = &line[tabs..];
            if text == p.delimiter.as_slice() {
                return BodyEnd::Line(line_start, line_end, (line_end + 1).min(self.limit));
            }
            // bash also ends a heredoc in `$(…)` at `EOF)` (in `` `…` `` at ``EOF` ``).
            if closer.is_some()
                && joined.is_none()
                && text.starts_with(&p.delimiter)
                && text.get(p.delimiter.len()) == closer.as_ref()
            {
                return BodyEnd::Paren(line_start, line_start + tabs + p.delimiter.len());
            }
            pos = line_end + 1;
        }
        BodyEnd::Missing
    }
}

fn odd_backslashes(line: &[u8]) -> bool {
    line.iter().rev().take_while(|&&c| c == b'\\').count() % 2 == 1
}

/// What an unquoted body expands, in order of their start: `$x`, `${…}`, `$((…))`,
/// `$[…]`, `$(…)`, `` `…` `` (also the ones inside `${…}` and arithmetic). One pass
/// with a stack of its own: `${a:-${b:-…}}` nests as deep as it likes.
fn expansions(b: &[u8], body: Range<usize>) -> Vec<Expansion> {
    /// An open `${…}` or arithmetic expansion: its kind, start and open `(` / `[`.
    struct Open {
        kind: ExpansionKind,
        start: usize,
        close: u8,
        depth: usize,
    }
    let mut out = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let end = body.end;
    let mut i = body.start;
    while i < end {
        let next = (i + 1 < end).then(|| b[i + 1]);
        let after = (i + 2 < end).then(|| b[i + 2]);
        match (b[i], next) {
            (b'\\', _) => i += 2,
            (b'`', _) => {
                let to = Scanner::skip(b, backtick(), i + 1, end);
                out.push(Expansion {
                    kind: ExpansionKind::Backtick,
                    range: i..to,
                });
                i = to;
            }
            (b'$', Some(b'(')) if after != Some(b'(') => {
                let to = Scanner::skip(b, Frame::Code(Code::new(Close::Paren)), i + 2, end);
                out.push(Expansion {
                    kind: ExpansionKind::Command,
                    range: i..to,
                });
                i = to;
            }
            (b'$', Some(c @ (b'(' | b'{' | b'['))) => {
                let (kind, close, len) = match c {
                    b'(' => (ExpansionKind::Arithmetic, b')', 3),
                    b'[' => (ExpansionKind::Arithmetic, b']', 2),
                    _ => (ExpansionKind::Variable, b'}', 2),
                };
                open.push(Open {
                    kind,
                    start: i,
                    close,
                    depth: 0,
                });
                i += len;
            }
            (b'$', Some(c)) if c.is_ascii_alphabetic() || c == b'_' => {
                let len = b[i + 1..end]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                    .count();
                out.push(Expansion {
                    kind: ExpansionKind::Variable,
                    range: i..i + 1 + len,
                });
                i += 1 + len;
            }
            (b'$', Some(c)) if c.is_ascii_digit() || b"@*#?$!-".contains(&c) => {
                out.push(Expansion {
                    kind: ExpansionKind::Variable,
                    range: i..i + 2,
                });
                i += 2;
            }
            (c @ (b'(' | b'['), _)
                if open
                    .last()
                    .is_some_and(|o| (c == b'(') == (o.close == b')') && o.close != b'}') =>
            {
                if let Some(o) = open.last_mut() {
                    o.depth += 1;
                }
                i += 1;
            }
            (c, _) if open.last().is_some_and(|o| o.close == c) => {
                let Some(mut o) = open.pop() else { break };
                if o.depth > 0 {
                    o.depth -= 1;
                    open.push(o);
                    i += 1;
                    continue;
                }
                // `$((…))` ends at `))`.
                let len = if c == b')' && next == Some(b')') {
                    2
                } else {
                    1
                };
                if c == b')' && len == 1 {
                    o.depth = 0;
                    open.push(o);
                    i += 1;
                    continue;
                }
                out.push(Expansion {
                    kind: o.kind,
                    range: o.start..i + len,
                });
                i += len;
            }
            _ => i += 1,
        }
    }
    // Unfinished ones reach to the end.
    out.extend(open.into_iter().map(|o| Expansion {
        kind: o.kind,
        range: o.start..end,
    }));
    out.sort_by_key(|e| e.range.start);
    out
}
