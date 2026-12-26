//! Variables with a value the command sets itself (`P=.venv/bin/python; $P -m pytest`).
//!
//! [`crate::parse`] keeps a table of the values it is sure of while it lowers the flow, and
//! puts a value in place of `$P` / `${P}` in a later word. The rule everywhere: when in
//! doubt, the value is not known (a wrong value would make shlens state something false
//! about a command). The table lives in [`Vars`] (what is known at this point of the flow;
//! saved and restored around subshells like the working directory) and [`VarFlags`] (what
//! holds for the rest of the flow: functions, attributes, a changed `IFS`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::environ::{Change, Environ};
use crate::ir::{Span, Word};

/// Longer values are not kept (`A=$A$A` doubles the length each time).
pub(crate) const MAX_VALUE: usize = 4096;

/// More variables than this are not kept.
const MAX_NAMES: usize = 128;

/// Bytes of values put into words in one parse, nested code included; after that the
/// words stay as written (a word can repeat `$A` as often as the input is long).
pub(crate) const SUBSTITUTION_BUDGET: usize = 256 << 10;

/// A function the flow defined: its definition as written, parsed again at each call.
#[derive(Debug)]
pub(crate) struct Function {
    /// The whole definition (`name() { …; } > f`).
    pub text: String,
    /// Span of the [`Node::FunctionDef`] in the outer source.
    pub span: Span,
    /// Where `text` starts in the outer source.
    pub offset: usize,
    /// The span every node of nested code gets when its text doesn't map onto the
    /// source (see `Lower::fixed_span`).
    pub fixed_span: Option<Span>,
    /// Its body defines or unsets functions itself (see `Lower::function_changes`), and
    /// the commands it runs (functions among them may).
    pub defines: bool,
    pub calls: Vec<String>,
}

/// What a name means as a command, as far as the flow defines it.
#[derive(Debug, Clone)]
pub(crate) enum Defined {
    /// This function, for certain.
    Known(Rc<Function>),
    /// Maybe a function of the flow (defined or unset under a condition, by code shlens
    /// doesn't read, …), maybe not.
    Uncertain,
}

/// The positional parameters (`$1`, `$#`, `"$@"`), `$0` and the function running.
#[derive(Debug, Default, Clone)]
pub(crate) struct Params {
    /// `$0`.
    pub zero: Option<Rc<str>>,
    /// `$FUNCNAME`: the function being called.
    pub function: Option<Rc<str>>,
    /// `$1`, `$2`, ….
    pub args: Vec<Arg>,
    /// `args` are all of them (`$#` is their count); otherwise only the first ones.
    pub exact: bool,
}

/// An argument of a call.
#[derive(Debug, Clone)]
pub(crate) enum Arg {
    Value(Rc<str>),
    /// One word whose value is not known, as the caller wrote it (`$d` for `f "$d"`),
    /// shown in its place, when that reads right.
    Unknown(Option<Rc<str>>),
}

impl Arg {
    pub(crate) fn value(&self) -> Option<&Rc<str>> {
        match self {
            Arg::Value(v) => Some(v),
            Arg::Unknown(_) => None,
        }
    }
}

/// One positional parameter.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Param {
    Set(Rc<str>),
    /// Beyond `$#`.
    Unset,
    Unknown,
}

impl Params {
    /// The parameters of a call (`$0` stays the caller's).
    pub(crate) fn call(&self, function: &str, args: Vec<Arg>, exact: bool) -> Self {
        Self {
            zero: self.zero.clone(),
            function: Some(function.into()),
            args,
            exact,
        }
    }

    /// `$n` (n ≥ 1).
    pub(crate) fn get(&self, n: usize) -> Param {
        match self.args.get(n.wrapping_sub(1)) {
            Some(Arg::Value(v)) => Param::Set(Rc::clone(v)),
            Some(Arg::Unknown(_)) => Param::Unknown,
            None if self.exact && n > 0 => Param::Unset,
            None => Param::Unknown,
        }
    }

    /// `$#`.
    pub(crate) fn count(&self) -> Option<usize> {
        self.exact.then_some(self.args.len())
    }

    /// Every argument, when all of them are known.
    pub(crate) fn all(&self) -> Option<Vec<Rc<str>>> {
        if !self.exact {
            return None;
        }
        self.args.iter().map(|a| a.value().cloned()).collect()
    }

    fn forget_args(&mut self) {
        self.args.clear();
        self.exact = false;
    }
}

/// The log entry of a change to the function `name` (no variable name starts so).
fn function_entry(name: &str) -> String {
    format!("(){name}")
}

/// The log entry of a change to the positional parameters.
const PARAMS_ENTRY: &str = "@";

/// What is known at one point of the flow.
#[derive(Debug, Default, Clone)]
pub(crate) struct Vars {
    /// Shared between snapshots; copied when changed.
    known: Rc<HashMap<String, Rc<str>>>,
    /// The functions the flow defined (or may have), by name.
    functions: Rc<HashMap<String, Defined>>,
    /// The positional parameters.
    params: Rc<Params>,
    /// Every name that was set or forgotten, in order: what a construct may have changed
    /// is what was logged since it started.
    log: Vec<String>,
    /// Counts the times every value was forgotten.
    cleared: usize,
    /// `IFS` may have changed: an unquoted value may split differently.
    ifs_changed: bool,
    /// The exported variables, with every value they may have.
    environ: Rc<Environ>,
    /// Their changes, in order, as `log`.
    changes: Vec<Change>,
}

/// The state before a subshell, restored after it.
pub(crate) struct Snapshot {
    known: Rc<HashMap<String, Rc<str>>>,
    functions: Rc<HashMap<String, Defined>>,
    params: Rc<Params>,
    log: usize,
    cleared: usize,
    ifs_changed: bool,
    environ: Rc<Environ>,
    changes: usize,
}

/// A position in the log (see [`Vars::forget_since`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    log: usize,
    cleared: usize,
    changes: usize,
}

impl Vars {
    /// A new shell with these parameters.
    pub(crate) fn with_params(params: Params) -> Self {
        Self {
            params: Rc::new(params),
            ..Self::default()
        }
    }

    /// The exported variables of now.
    pub(crate) fn environ(&self) -> &Rc<Environ> {
        &self.environ
    }

    /// For what doesn't depend on values (`set -a`, `alias`, a new shell's variables).
    pub(crate) fn environ_mut(&mut self) -> &mut Environ {
        Rc::make_mut(&mut self.environ)
    }

    /// Whether the flow set, unset or changed a variable of this name.
    pub(crate) fn was_set(&self, name: &str) -> bool {
        self.log.iter().any(|n| n == name)
    }

    /// The exported variable `name` holds `value` from now on (`None`: unset).
    pub(crate) fn export(&mut self, name: &str, value: Option<Word>) {
        let log = &self.log;
        let changes =
            Rc::make_mut(&mut self.environ).set(name, value, |n| log.iter().any(|l| l == n));
        self.changes.extend(changes);
    }

    /// The exported variables of now, to go back to.
    pub(crate) fn keep_environ(&self) -> (Rc<Environ>, usize) {
        (Rc::clone(&self.environ), self.changes.len())
    }

    pub(crate) fn restore_environ(&mut self, (environ, changes): &(Rc<Environ>, usize)) {
        self.environ = Rc::clone(environ);
        self.changes.truncate(*changes);
    }

    pub(crate) fn clear_environ(&mut self) {
        self.environ = Rc::default();
    }

    /// `name` back to what it was in `before` (after `NAME=x f`).
    pub(crate) fn restore_exported(&mut self, before: &(Rc<Environ>, usize), name: &str) {
        if self.environ.exports(name) {
            let changes = Rc::make_mut(&mut self.environ).back_to(&before.0, name);
            self.changes.extend(changes);
        }
    }

    /// The variables of `environ` from now on: code read as its own shell ran in this one.
    pub(crate) fn adopt_environ(&mut self, environ: Rc<Environ>) {
        let changes = Rc::make_mut(&mut self.environ).adopt(&environ);
        self.changes.extend(changes);
    }

    /// What was exported since `mark` may or may not have been.
    pub(crate) fn may_have_exported(&mut self, mark: &mut Mark) {
        let since = mark.changes.min(self.changes.len());
        if since < self.changes.len() {
            let environ = Rc::make_mut(&mut self.environ);
            for change in &self.changes[since..] {
                environ.maybe(change);
            }
        }
        mark.changes = self.changes.len();
    }

    /// A new shell with these parameters, started where `environ` is exported.
    pub(crate) fn for_shell(params: Params, environ: &Environ) -> Self {
        let mut vars = Self::with_params(params);
        for f in environ.functions() {
            vars.maybe_function(f);
        }
        if !environ.is_empty() || environ.has_functions() {
            vars.environ = Rc::new(environ.inherited());
        }
        vars
    }

    pub(crate) fn ifs_changed(&self) -> bool {
        self.ifs_changed
    }

    /// Stays set in this shell (a subshell restores it).
    pub(crate) fn set_ifs_changed(&mut self) {
        self.ifs_changed = true;
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Rc<str>> {
        self.known.get(name)
    }

    /// What `name` means as a command name, if the flow defines a function of that name.
    pub(crate) fn function(&self, name: &str) -> Option<&Defined> {
        self.functions.get(name)
    }

    pub(crate) fn has_functions(&self) -> bool {
        !self.functions.is_empty()
    }

    /// `name() { …; }` ran.
    pub(crate) fn define(&mut self, name: &str, f: Rc<Function>) {
        Rc::make_mut(&mut self.functions).insert(name.to_string(), Defined::Known(f));
        self.log.push(function_entry(name));
    }

    /// `unset -f name` ran.
    pub(crate) fn undefine(&mut self, name: &str) {
        if self.functions.contains_key(name) {
            Rc::make_mut(&mut self.functions).remove(name);
        }
        self.log.push(function_entry(name));
    }

    /// `name` may or may not be a function of the flow now.
    pub(crate) fn function_uncertain(&mut self, name: &str) {
        if self.functions.contains_key(name) {
            Rc::make_mut(&mut self.functions).insert(name.to_string(), Defined::Uncertain);
        }
        self.log.push(function_entry(name));
    }

    /// `name` may be a function now (one shlens couldn't read).
    pub(crate) fn maybe_function(&mut self, name: &str) {
        Rc::make_mut(&mut self.functions).insert(name.to_string(), Defined::Uncertain);
        self.log.push(function_entry(name));
    }

    /// Any function may have been defined, changed or unset.
    pub(crate) fn functions_uncertain(&mut self) {
        if self
            .functions
            .values()
            .any(|d| matches!(d, Defined::Known(_)))
        {
            let all = Rc::make_mut(&mut self.functions);
            for d in all.values_mut() {
                *d = Defined::Uncertain;
            }
        }
    }

    pub(crate) fn params(&self) -> &Params {
        &self.params
    }

    /// Replaces the positional parameters (`set --`, `shift`), returning the old ones.
    pub(crate) fn set_params(&mut self, p: Params) -> Rc<Params> {
        self.log.push(PARAMS_ENTRY.to_string());
        std::mem::replace(&mut self.params, Rc::new(p))
    }

    /// The parameters of a call, returning the caller's (not logged: the caller's are
    /// back when the call returns).
    pub(crate) fn swap_params(&mut self, p: Params) -> Rc<Params> {
        std::mem::replace(&mut self.params, Rc::new(p))
    }

    /// Back to the parameters of the caller after a call.
    pub(crate) fn restore_params(&mut self, p: Rc<Params>) {
        self.params = p;
    }

    /// The arguments may have changed.
    pub(crate) fn forget_params(&mut self) {
        if !self.params.args.is_empty() || self.params.exact {
            Rc::make_mut(&mut self.params).forget_args();
        }
        self.log.push(PARAMS_ENTRY.to_string());
    }

    /// Sets a known value (too long a value, or too many names: forgotten instead).
    pub(crate) fn set(&mut self, name: &str, value: String) {
        if value.len() > MAX_VALUE
            || (self.known.len() >= MAX_NAMES && !self.known.contains_key(name))
        {
            self.forget(name);
            return;
        }
        Rc::make_mut(&mut self.known).insert(name.to_string(), value.into());
        self.log.push(name.to_string());
    }

    /// The value of `name` may have changed.
    pub(crate) fn forget(&mut self, name: &str) {
        if self.known.contains_key(name) {
            Rc::make_mut(&mut self.known).remove(name);
        }
        self.log.push(name.to_string());
    }

    /// Any value may have changed (the arguments too: `eval 'set -- x'`).
    pub(crate) fn clear(&mut self) {
        if !self.known.is_empty() {
            self.known = Rc::default();
        }
        if !self.params.args.is_empty() || self.params.exact {
            Rc::make_mut(&mut self.params).forget_args();
        }
        self.cleared += 1;
    }

    pub(crate) fn mark(&self) -> Mark {
        Mark {
            log: self.log.len(),
            cleared: self.cleared,
            changes: self.changes.len(),
        }
    }

    /// Whether a value may have changed since `mark` that `uses` says is read (set,
    /// forgotten, all of them forgotten, `IFS` changed).
    pub(crate) fn changed_since(
        &self,
        mark: &Mark,
        ifs: bool,
        uses: impl Fn(&str) -> bool,
    ) -> bool {
        self.cleared != mark.cleared
            || self.ifs_changed != ifs
            || self.log[mark.log.min(self.log.len())..]
                .iter()
                .any(|n| uses(n))
    }

    /// Forgets every value set or forgotten since `mark`, and moves `mark` to now (what
    /// was forgotten stays forgotten until it is set again, which logs it again). The
    /// functions defined or unset since are uncertain, and changed arguments unknown.
    pub(crate) fn forget_since(&mut self, mark: &mut Mark) {
        // What an exported variable held before may still be there.
        self.may_have_exported(mark);
        let from = mark.log.min(self.log.len());
        let mut functions: Vec<String> = Vec::new();
        let mut params = false;
        for n in &self.log[from..] {
            if let Some(f) = n.strip_prefix("()") {
                functions.push(f.to_string());
            } else if n == PARAMS_ENTRY {
                params = true;
            }
        }
        for f in functions {
            Rc::make_mut(&mut self.functions).insert(f, Defined::Uncertain);
        }
        if params && (!self.params.args.is_empty() || self.params.exact) {
            Rc::make_mut(&mut self.params).forget_args();
        }
        if self.cleared != mark.cleared {
            self.clear();
        } else if !self.known.is_empty() {
            let from = mark.log.min(self.log.len());
            if self.log[from..]
                .iter()
                .any(|n| self.known.contains_key(n.as_str()))
            {
                let known = Rc::make_mut(&mut self.known);
                for n in &self.log[from..] {
                    known.remove(n.as_str());
                }
            }
        }
        *mark = self.mark();
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot {
            known: Rc::clone(&self.known),
            functions: Rc::clone(&self.functions),
            params: Rc::clone(&self.params),
            log: self.log.len(),
            cleared: self.cleared,
            ifs_changed: self.ifs_changed,
            environ: Rc::clone(&self.environ),
            changes: self.changes.len(),
        }
    }

    /// Back to `s`: what happened since did not happen in this shell (a subshell).
    pub(crate) fn restore(&mut self, s: &Snapshot) {
        self.known = Rc::clone(&s.known);
        self.functions = Rc::clone(&s.functions);
        self.params = Rc::clone(&s.params);
        self.log.truncate(s.log);
        self.cleared = s.cleared;
        self.ifs_changed = s.ifs_changed;
        self.environ = Rc::clone(&s.environ);
        self.changes.truncate(s.changes);
    }

    /// Back to the values of `s`, keeping the log (a pipeline stage: with `lastpipe` the
    /// last one runs in this shell, so what it sets is forgotten after the pipeline).
    pub(crate) fn restore_values(&mut self, s: &Snapshot) {
        self.known = Rc::clone(&s.known);
        self.functions = Rc::clone(&s.functions);
        self.params = Rc::clone(&s.params);
        self.environ = Rc::clone(&s.environ);
    }

    /// No values, the log kept (a function body: it runs when called, with the values
    /// and arguments of that time).
    pub(crate) fn empty_scope(&mut self) {
        self.known = Rc::default();
        self.params = Rc::default();
    }
}

/// What holds from its point to the end of the flow.
#[derive(Debug, Default, Clone)]
pub(crate) struct VarFlags {
    /// A nameref (`declare -n`) or a declaration shlens can't read: an assignment may set
    /// another variable than it names, so no value is known anymore.
    pub disabled: bool,
    /// Loops being lowered whose text mentions `IFS` (a later round may split
    /// differently).
    pub ifs_loops: usize,
    /// Loops being lowered that may change how a later round reads a value (a function
    /// defined in them, an attribute, `trap`, a builtin assigning a name only known at
    /// runtime, …): no value is used inside.
    pub suspended: usize,
    /// Variables that may hold an arithmetic expression (set from something dynamic, by
    /// `read`, a loop, …): arithmetic naming one evaluates it, and it may assign.
    pub expressions: HashSet<String>,
    /// After `eval`, `source` and the like, any variable may hold an expression.
    pub all_expressions: bool,
    /// Variables with an attribute that changes what an assignment stores (`-i`, `-l`,
    /// arrays, …).
    pub poisoned: HashSet<String>,
    /// Read-only variables: assigning fails, the old value stays.
    pub readonly: HashSet<String>,
}

/// A name shlens may track: a plain identifier, not one bash sets or uses itself.
pub(crate) fn trackable(name: &str) -> bool {
    is_identifier(name) && !special(name)
}

pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Variables bash sets, changes on its own, or reads to decide how it works.
fn special(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "_",
        "PATH",
        "HOME",
        "IFS",
        "PWD",
        "OLDPWD",
        "CDPATH",
        "RANDOM",
        "SRANDOM",
        "SECONDS",
        "LINENO",
        "EPOCHSECONDS",
        "EPOCHREALTIME",
        "HOSTNAME",
        "HOSTTYPE",
        "OSTYPE",
        "MACHTYPE",
        "UID",
        "EUID",
        "PPID",
        "GROUPS",
        "SHELLOPTS",
        "SHLVL",
        "SHELL",
        "REPLY",
        "OPTARG",
        "OPTIND",
        "OPTERR",
        "FUNCNAME",
        "DIRSTACK",
        "PIPESTATUS",
        "COLUMNS",
        "LINES",
        "TMOUT",
        "GLOBIGNORE",
        "GLOBSORT",
        "PS1",
        "PS2",
        "PS3",
        "PS4",
        "PROMPT_COMMAND",
        "MAIL",
        "MAILPATH",
        "MAILCHECK",
        "TIMEFORMAT",
        "ENV",
        "POSIXLY_CORRECT",
        "COPROC",
        "MAPFILE",
    ];
    NAMES.contains(&name)
        || [
            "BASH", "COMP", "READLINE", "HIST", "LC_", "LANG", "TERM", "INPUTRC",
        ]
        .iter()
        .any(|p| name.starts_with(p))
}

/// Whether arithmetic text assigns: `=` (not `==`, `!=`, `<=`, `>=`), `op=`, `++`, `--`.
pub(crate) fn assigns(text: &str) -> bool {
    let b = text.as_bytes();
    if text.contains("++") || text.contains("--") {
        return true;
    }
    for (i, &c) in b.iter().enumerate() {
        if c != b'=' {
            continue;
        }
        let prev = i.checked_sub(1).map(|p| b[p]);
        let next = b.get(i + 1).copied();
        if next == Some(b'=') || matches!(prev, Some(b'=' | b'!')) {
            continue;
        }
        if let Some(p @ (b'<' | b'>')) = prev {
            // `<<=` and `>>=` assign, `<=` and `>=` compare.
            if i >= 2 && b[i - 2] == p {
                return true;
            }
            continue;
        }
        return true;
    }
    false
}

/// The identifiers in `text` with their byte positions.
pub(crate) fn identifiers(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let b = text.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() {
            let c = b[i];
            let start_ok = c.is_ascii_alphabetic() || c == b'_';
            let after_ident = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
            if !start_ok || after_ident {
                i += 1;
                continue;
            }
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            return Some((start, &text[start..i]));
        }
        None
    })
}

/// Whether an unquoted value stays one word as it is: no splitting, no globbing, not
/// empty (an empty unquoted expansion removes the word).
pub(crate) fn safe_unquoted(value: &str) -> bool {
    !value.is_empty() && !value.contains([' ', '\t', '\n', '*', '?', '['])
}

/// A plain decimal number: arithmetic reads it as that number, nothing else.
pub(crate) fn is_integer(value: &str) -> bool {
    let digits = value.strip_prefix(['-', '+']).unwrap_or(value);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_operators() {
        for t in ["P=1", "P += 1", "P++", "--P", "P <<= 1", "P>>=2", "a[i=1]"] {
            assert!(assigns(t), "{t}");
        }
        for t in ["P == 1", "P != 1", "P <= 1", "P >= 1", "P + 1", "P < 1"] {
            assert!(!assigns(t), "{t}");
        }
    }

    #[test]
    fn identifier_tokens() {
        let ids: Vec<&str> = identifiers("$P + x1 9a ${Q_2}").map(|(_, s)| s).collect();
        assert_eq!(ids, ["P", "x1", "Q_2"]);
    }

    #[test]
    fn forgetting_since_a_mark() {
        let mut v = Vars::default();
        v.set("A", "1".into());
        let mut m = v.mark();
        v.set("B", "2".into());
        v.forget_since(&mut m);
        assert!(v.get("A").is_some() && v.get("B").is_none());
        v.set("B", "3".into());
        v.forget_since(&mut m);
        assert!(v.get("B").is_none());
    }
}
