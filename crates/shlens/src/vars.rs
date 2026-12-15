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

/// Longer values are not kept (`A=$A$A` doubles the length each time).
pub(crate) const MAX_VALUE: usize = 4096;

/// More variables than this are not kept.
const MAX_NAMES: usize = 128;

/// Bytes of values put into words in one parse, nested code included; after that the
/// words stay as written (a word can repeat `$A` as often as the input is long).
pub(crate) const SUBSTITUTION_BUDGET: usize = 256 << 10;

/// What is known at one point of the flow.
#[derive(Debug, Default, Clone)]
pub(crate) struct Vars {
    /// Shared between snapshots; copied when changed.
    known: Rc<HashMap<String, Rc<str>>>,
    /// Every name that was set or forgotten, in order: what a construct may have changed
    /// is what was logged since it started.
    log: Vec<String>,
    /// Counts the times every value was forgotten.
    cleared: usize,
    /// `IFS` may have changed: an unquoted value may split differently.
    ifs_changed: bool,
}

/// The state before a subshell, restored after it.
pub(crate) struct Snapshot {
    known: Rc<HashMap<String, Rc<str>>>,
    log: usize,
    cleared: usize,
    ifs_changed: bool,
}

/// A position in the log (see [`Vars::forget_since`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    log: usize,
    cleared: usize,
}

impl Vars {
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

    /// Any value may have changed.
    pub(crate) fn clear(&mut self) {
        if !self.known.is_empty() {
            self.known = Rc::default();
        }
        self.cleared += 1;
    }

    pub(crate) fn mark(&self) -> Mark {
        Mark {
            log: self.log.len(),
            cleared: self.cleared,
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
    /// was forgotten stays forgotten until it is set again, which logs it again).
    pub(crate) fn forget_since(&mut self, mark: &mut Mark) {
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
            log: self.log.len(),
            cleared: self.cleared,
            ifs_changed: self.ifs_changed,
        }
    }

    /// Back to `s`: what happened since did not happen in this shell (a subshell).
    pub(crate) fn restore(&mut self, s: &Snapshot) {
        self.known = Rc::clone(&s.known);
        self.log.truncate(s.log);
        self.cleared = s.cleared;
        self.ifs_changed = s.ifs_changed;
    }

    /// Back to the values of `s`, keeping the log (a pipeline stage: with `lastpipe` the
    /// last one runs in this shell, so what it sets is forgotten after the pipeline).
    pub(crate) fn restore_values(&mut self, s: &Snapshot) {
        self.known = Rc::clone(&s.known);
    }

    /// No values, the log kept (a function body: it runs when called, with the values
    /// of that time).
    pub(crate) fn empty_scope(&mut self) {
        self.known = Rc::default();
    }
}

/// What holds from its point to the end of the flow.
#[derive(Debug, Default)]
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
    /// Functions defined in the flow: a call may change any variable.
    pub functions: HashSet<String>,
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
