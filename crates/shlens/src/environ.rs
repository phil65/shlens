//! The variables of the flow that reach the commands it runs, and what some of them make
//! those commands run.
//!
//! [`Environ`] is kept by `parse.rs` next to the values of `vars.rs`, with the opposite
//! rule: `vars.rs` forgets a value that is not certain, this keeps every value a variable
//! may have (a branch that sets `GIT_SSH_COMMAND` may have run). A command gets the one of
//! its time; [`effects`] says what its variables change.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::ir::{Assignment, Command, Span, Word};
use crate::ops::q;
use crate::parse::base_name;
use crate::program::{self, Front};

/// More names than this are not kept: then any variable may be set.
const MAX_NAMES: usize = 128;

/// More values of one variable than this: not known.
const MAX_VALUES: usize = 8;

/// Longer values are not kept.
const MAX_VALUE: usize = 4096;

/// Variables every shell starts with as exported: setting one is enough. `PS4` is read by
/// the shell itself.
const EXPORTED: &[&str] = &[
    "EDITOR",
    "HOME",
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "PAGER",
    "PATH",
    "PS4",
    "SHELL",
    "VISUAL",
];

/// What a variable may hold; `None`: not set (by this flow).
type Setting = Option<Word>;

/// Every value it may have. Shared: each command keeps the variables of its time.
type Settings = Rc<Vec<Setting>>;

/// Folders in front of `PATH` that are kept: one is enough to know that programs may be
/// others.
const MAX_FRONTS: usize = 4;

/// The exported variables of the flow at one point, by name.
#[derive(Debug, Default, Clone)]
pub(crate) struct Environ {
    vars: BTreeMap<Rc<str>, Settings>,
    /// The unusual folders `PATH` may start with, as written.
    fronts: BTreeSet<String>,
    /// Names an `alias` or `hash -p` of the flow gives another command.
    renamed: BTreeSet<String>,
    /// Functions a shell started from here has (`export -f`).
    functions: BTreeSet<String>,
    /// `set -a`: every assignment exports.
    all: bool,
    /// Past [`MAX_NAMES`].
    more: bool,
}

/// One change, with what was there before.
#[derive(Debug, Clone)]
pub(crate) enum Change {
    Var(Rc<str>, Settings),
    Fronts(BTreeSet<String>),
}

impl Environ {
    pub(crate) fn is_empty(&self) -> bool {
        self.vars.is_empty() && self.fronts.is_empty() && !self.more
    }

    /// Whether an assignment of `name` reaches the commands after it.
    pub(crate) fn exports(&self, name: &str) -> bool {
        self.all
            || EXPORTED.contains(&name)
            // Read where they stand in a `PATH`.
            || program::HOMES.contains(&name)
            || self.vars.contains_key(name)
    }

    pub(crate) fn export_all(&mut self, on: bool) {
        self.all = on;
    }

    pub(crate) fn rename(&mut self, name: &str) {
        self.renamed.insert(name.to_string());
    }

    /// (`*`: a name only known at runtime.)
    pub(crate) fn is_renamed(&self, name: &str) -> bool {
        self.renamed.contains(name) || self.renamed.contains("*")
    }

    pub(crate) fn has_renamed(&self) -> bool {
        !self.renamed.is_empty()
    }

    pub(crate) fn export_function(&mut self, name: &str) {
        self.functions.insert(name.to_string());
    }

    pub(crate) fn functions(&self) -> impl Iterator<Item = &str> {
        self.functions.iter().map(String::as_str)
    }

    pub(crate) fn has_functions(&self) -> bool {
        !self.functions.is_empty()
    }

    /// `name` as it is in `before`.
    pub(crate) fn back_to(&mut self, before: &Self, name: &str) -> Vec<Change> {
        let mut log = Vec::new();
        if name == "PATH" {
            log.push(Change::Fronts(self.fronts.clone()));
            self.fronts = before.fronts.clone();
        }
        let old = match before.vars.get(name) {
            Some(values) => self.vars.insert(name.into(), Rc::clone(values)),
            None => self.vars.remove(name),
        };
        log.extend(old.map(|old| Change::Var(name.into(), old)));
        log
    }

    /// All of `other`, whose code ran in this shell.
    pub(crate) fn adopt(&mut self, other: &Self) -> Vec<Change> {
        let mut log = vec![Change::Fronts(std::mem::replace(
            &mut self.fronts,
            other.fronts.clone(),
        ))];
        for (name, values) in &other.vars {
            let old = self.vars.insert(Rc::clone(name), Rc::clone(values));
            log.push(Change::Var(Rc::clone(name), old.unwrap_or_else(not_set)));
        }
        self.renamed.extend(other.renamed.iter().cloned());
        self.functions.extend(other.functions.iter().cloned());
        self.all |= other.all;
        self.more |= other.more;
        log
    }

    /// What a new shell gets: no aliases, no `set -a`.
    pub(crate) fn inherited(&self) -> Self {
        Self {
            renamed: BTreeSet::new(),
            all: false,
            ..self.clone()
        }
    }

    /// `name` now holds `value` (`None`: unset). `was_set`: whether the flow set a variable
    /// of that name before, whose value a folder in `PATH` would use.
    pub(crate) fn set(
        &mut self,
        name: &str,
        value: Setting,
        was_set: impl Fn(&str) -> bool,
    ) -> Vec<Change> {
        let mut log = Vec::new();
        if name == "PATH" {
            let old = self.fronts.clone();
            match value.as_ref().map(|w| self.front(&w.text, was_set)) {
                // The folders it had stay behind the new ones: `PATH=~/.cargo/bin:$PATH`.
                Some(Front::Before) => {}
                Some(Front::Usual) | None => self.fronts.clear(),
                Some(Front::Other(dir)) => {
                    self.fronts = BTreeSet::from([dir]);
                }
            }
            log.push(Change::Fronts(old));
        }
        if !self.vars.contains_key(name) && self.vars.len() >= MAX_NAMES {
            self.more = true;
            return log;
        }
        let value = value.map(|mut w| {
            if w.text.len() > MAX_VALUE {
                w.text = format!("${name}");
                w.dynamic = true;
            }
            w
        });
        let old = self
            .vars
            .insert(name.into(), Rc::new(vec![value]))
            .unwrap_or_else(not_set);
        log.push(Change::Var(name.into(), old));
        log
    }

    /// [`program::path_front`], also for a folder named by a variable the flow set
    /// (`NVM_DIR=/tmp/x; PATH=$NVM_DIR/bin:$PATH`): its value counts, not its name.
    fn front(&self, value: &str, was_set: impl Fn(&str) -> bool) -> Front {
        let front = program::path_front(value);
        let before = value.split("$PATH").next().unwrap_or(value);
        let before = before.split("${PATH").next().unwrap_or(before);
        if matches!(front, Front::Other(_)) || !before.contains('$') {
            return front;
        }
        for entry in before.split(':').filter(|e| e.contains('$')) {
            let mut names = crate::vars::identifiers(entry)
                .map(|(_, n)| n)
                .filter(|n| was_set(n));
            let Some(name) = names.next() else { continue };
            let values = self.vars.get(name).map(|v| v.as_slice());
            let known = match values {
                Some([Some(w)]) if names.next().is_none() => {
                    let entry = entry
                        .replace(&format!("${{{name}}}"), &w.text)
                        .replace(&format!("${name}"), &w.text);
                    // Only what is left of the environment (`$HOME`).
                    let set = crate::vars::identifiers(&entry).any(|(_, n)| was_set(n));
                    !set && program::path_front(&entry) == Front::Usual
                }
                _ => false,
            };
            if !known {
                return Front::Other(entry.to_string());
            }
        }
        front
    }

    /// What was before `change` may still be so.
    pub(crate) fn maybe(&mut self, change: &Change) {
        match change {
            Change::Fronts(old) => {
                let room = MAX_FRONTS.saturating_sub(self.fronts.len());
                self.fronts.extend(old.iter().take(room).cloned());
            }
            Change::Var(name, old) => {
                let now = self.vars.entry(Rc::clone(name)).or_insert_with(not_set);
                let now = Rc::make_mut(now);
                for value in old.iter() {
                    let same = |a: &Setting, b: &Setting| match (a, b) {
                        (Some(a), Some(b)) => a.text == b.text && a.dynamic == b.dynamic,
                        (None, None) => true,
                        _ => false,
                    };
                    if now.iter().any(|v| same(v, value)) {
                        continue;
                    }
                    if now.len() >= MAX_VALUES {
                        *now = vec![Some(unknown(name))];
                        break;
                    }
                    now.push(value.clone());
                }
            }
        }
    }

    /// The variables as assignments in front of a command: one that may hold several values
    /// has the value `$NAME`, only known at runtime.
    pub(crate) fn assignments(&self) -> Vec<Assignment> {
        self.vars
            .iter()
            .filter_map(|(name, values)| {
                let value = match values.as_slice() {
                    [None] | [] => return None,
                    [Some(w)] => w.clone(),
                    _ => unknown(name),
                };
                Some(Assignment {
                    name: name.to_string(),
                    value: Some(value),
                })
            })
            .collect()
    }
}

fn not_set() -> Settings {
    Rc::new(vec![None])
}

/// `$NAME`: a value not known here.
pub(crate) fn unknown(name: &str) -> Word {
    Word {
        text: format!("${name}"),
        dynamic: true,
        glob: false,
        braces: false,
        quoted: true,
        span: Span { start: 0, end: 0 },
    }
}

// ------------------------------------------------------------------ what they do

/// What a variable changes about a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Effect {
    /// It may do something else than its words say.
    Other(String),
    /// It runs the given code besides. Both with the note for the phrase: "with
    /// GIT_SSH_COMMAND=`x`".
    Runs(String),
}

/// What a variable is read by, what it does, and which values change nothing.
struct Rule {
    reads: fn(&str) -> bool,
    /// Another program or configuration, rather than code run besides.
    other: bool,
    harmless: fn(&Word) -> bool,
    /// The handler of the tool leaves the command unknown itself.
    by_handler: bool,
}

/// What the variables of `cmd` (its own and the exported ones of the flow) make it run.
/// `terminal`: whether the output goes there, and so through a pager.
pub(crate) fn effects(
    cmd: &Command,
    exported: Option<&Rc<Environ>>,
    terminal: bool,
) -> Vec<Effect> {
    if cmd.env.is_empty() && exported.is_none() || program::is_builtin(cmd) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let own = own_assignments(cmd);
    // With the front of `PATH=… cmd` too (see `Lower::environ_of`).
    if let Some(e) = exported {
        out.extend(
            e.fronts
                .iter()
                .map(|dir| Effect::Other(format!("with {} in front of PATH", folder(dir)))),
        );
        if e.more {
            out.push(Effect::Other("with many variables".to_string()));
        }
        for (name, values) in &e.vars {
            // An assignment in front of the command replaces it.
            if own.iter().any(|a| a.name == **name) {
                continue;
            }
            let reads = |r: &Rule| !r.by_handler && (terminal || !name.ends_with("PAGER"));
            let Some(rule) = rule(name).filter(reads) else {
                continue;
            };
            for value in values.iter().flatten() {
                out.extend(effect(cmd, name, value, &rule));
            }
        }
    }
    for a in &own {
        if let Some(rule) = rule(&a.name)
            && let Some(value) = &a.value
            && !rule.by_handler
            && (terminal || !a.name.ends_with("PAGER"))
        {
            out.extend(effect(cmd, &a.name, value, &rule));
        }
    }
    out.dedup();
    out
}

/// The assignments of the command and its wrappers.
fn own_assignments(cmd: &Command) -> Vec<Assignment> {
    let mut own = cmd.env.clone();
    for w in &cmd.wrappers {
        own.extend(crate::wrappers::env_assignments(&w.name, &w.args));
    }
    own
}

fn effect(cmd: &Command, name: &str, value: &Word, rule: &Rule) -> Option<Effect> {
    let names = cmd
        .argv
        .first()
        .into_iter()
        .map(|w| base_name(&w.text))
        .chain(cmd.wrappers.iter().map(|w| w.name.as_str()));
    let read = names
        .map(|n| n.split('@').next().filter(|n| !n.is_empty()).unwrap_or(n))
        .any(|n| (rule.reads)(n));
    if !read || (rule.harmless)(value) || only_in_some(cmd, name) {
        return None;
    }
    let note = shown(name, value);
    Some(if rule.other {
        Effect::Other(note)
    } else {
        Effect::Runs(note)
    })
}

/// A folder in a phrase: longer than other values, for its end tells which it is.
fn folder(dir: &str) -> String {
    format!("`{}`", crate::ops::trunc(dir, 100))
}

fn shown(name: &str, value: &Word) -> String {
    // Only that it is set: `$NAME` says nothing.
    if value.text == format!("${name}") {
        return format!("with {name}");
    }
    format!("with {name}={}", q(&value.text))
}

/// The assignments `X=… cmd` that make `cmd` run something, as notes: for the phrase of a
/// command shlens doesn't describe.
pub(crate) fn notes(
    argv: &[String],
    wrappers: &[crate::ir::Wrapper],
    env: &[Assignment],
) -> String {
    if env.is_empty() {
        return String::new();
    }
    let word = |text: &String| Word {
        text: text.clone(),
        dynamic: false,
        ..unknown("")
    };
    let cmd = Command {
        id: 0,
        group: 0,
        argv: argv.iter().map(word).collect(),
        wrappers: wrappers.to_vec(),
        env: env.to_vec(),
        redirects: Vec::new(),
        substitutions: Vec::new(),
        embedded: None,
        inner: None,
        function_call: None,
        cwd: None,
        op: None,
        span: Span { start: 0, end: 0 },
    };
    if program::is_builtin(&cmd) {
        return String::new();
    }
    let mut out = String::new();
    for a in env {
        let Some(value) = &a.value else { continue };
        if a.name == "PATH" {
            if let Front::Other(dir) = program::path_front(&value.text) {
                out.push_str(&format!(", with {} in front of PATH", folder(&dir)));
            }
            continue;
        }
        if let Some(rule) = rule(&a.name)
            && let Some(Effect::Other(note) | Effect::Runs(note)) =
                effect(&cmd, &a.name, value, &rule)
        {
            out.push_str(&format!(", {note}"));
        }
    }
    out
}

/// A variable as `export` and an assignment show it: with its value when that makes a
/// command run something. `after`: the variables the assignment leaves.
pub(crate) fn assigned(a: &Assignment, after: Option<&Rc<Environ>>) -> Option<String> {
    let value = a.value.as_ref()?;
    if a.name == "PATH" {
        // `PATH+=:/x` puts nothing in front.
        return match program::path_front(&value.text) {
            Front::Other(dir) if after.is_some_and(|e| e.fronts.contains(&dir)) => {
                Some(format!("PATH (with {} in front)", folder(&dir)))
            }
            _ => None,
        };
    }
    let rule = rule(&a.name)?;
    (!(rule.harmless)(value)).then(|| format!("{} ({})", a.name, q(&value.text)))
}

/// Editors only open for the subcommands of git that take a message or a list.
fn only_in_some(cmd: &Command, name: &str) -> bool {
    if !matches!(
        name,
        "EDITOR" | "VISUAL" | "GIT_EDITOR" | "GIT_SEQUENCE_EDITOR"
    ) || cmd.name().map(base_name) != Some("git")
    {
        return false;
    }
    const EDITS: &[&str] = &[
        "add",
        "am",
        "branch",
        "cherry-pick",
        "commit",
        "config",
        "merge",
        "notes",
        "pull",
        "rebase",
        "replace",
        "revert",
        "send-email",
        "tag",
        "var",
    ];
    !cmd.argv
        .iter()
        .skip(1)
        .any(|w| EDITS.contains(&w.text.as_str()) || w.dynamic)
}

fn any(_: &str) -> bool {
    true
}

/// `npm_config_NAME`, in any case.
fn npm_setting(name: &str) -> Option<&str> {
    name.strip_prefix("npm_config_")
        .or_else(|| name.strip_prefix("NPM_CONFIG_"))
}

/// `GIT_CONFIG_KEY_0=… GIT_CONFIG_VALUE_0=…`: settings as `git -c` takes them.
fn git_setting(name: &str) -> bool {
    name.starts_with("GIT_CONFIG_KEY_") || name.starts_with("GIT_CONFIG_VALUE_")
}

fn git(name: &str) -> bool {
    matches!(name, "git" | "gh" | "git-cliff" | "pre-commit" | "prek")
}

fn cargo(name: &str) -> bool {
    matches!(
        name,
        "cargo" | "mbx" | "rustc" | "rustfmt" | "rustdoc" | "rustup" | "maturin" | "wasm-pack"
    ) || name.starts_with("cargo-")
}

fn shell(name: &str) -> bool {
    matches!(name, "sh" | "bash" | "zsh" | "dash")
}

fn node_tool(name: &str) -> bool {
    program::is_node_tool(name)
}

fn python_tool(name: &str) -> bool {
    program::is_python_tool(name)
}

/// The runners that download what they run.
fn downloads(names: &'static [&'static str], name: &str) -> bool {
    names.contains(&name)
}

fn rule(name: &str) -> Option<Rule> {
    let rule = |reads, other, harmless| {
        Some(Rule {
            reads,
            other,
            harmless,
            by_handler: matches!(
                name,
                "TAR_OPTIONS" | "RIPGREP_CONFIG_PATH" | "LESSOPEN" | "LESSCLOSE"
            ) || git_setting(name),
        })
    };
    match name {
        // Code every program loads.
        "LD_PRELOAD"
        | "LD_AUDIT"
        | "DYLD_INSERT_LIBRARIES"
        | "GCONV_PATH"
        | "OPENSSL_MODULES"
        | "OPENSSL_ENGINES" => rule(any, true, empty),
        "LD_LIBRARY_PATH"
        | "DYLD_LIBRARY_PATH"
        | "DYLD_FRAMEWORK_PATH"
        | "DYLD_FALLBACK_LIBRARY_PATH"
        | "DYLD_FALLBACK_FRAMEWORK_PATH" => rule(any, true, system_libraries),
        "OPENSSL_CONF" => rule(any, true, system_file),
        // `set -x` expands it before every command.
        "PS4" => rule(any, true, |w| {
            !w.text.contains("$(") && !w.text.contains('`')
        }),
        // What a shell runs before its code.
        "BASH_ENV" | "ENV" | "ZDOTDIR" => rule(shell, true, system_file),

        "GIT_EXTERNAL_DIFF" | "GIT_PROXY_COMMAND" => rule(git, false, empty),
        "GIT_SSH" => rule(git, false, |w| w.text == "ssh" || system_file(w)),
        "GIT_SSH_COMMAND" => rule(git, false, plain_ssh),
        "GIT_ASKPASS" | "SSH_ASKPASS" => rule(git, false, no_answer),
        "GIT_EXEC_PATH" => rule(git, true, |w| usual_folder(&w.text)),
        "GIT_TEMPLATE_DIR" => rule(git, false, system_file),
        _ if git_setting(name) => rule(git, true, empty),
        "GIT_CONFIG_PARAMETERS" => rule(git, true, empty),
        "GIT_CONFIG" | "GIT_CONFIG_GLOBAL" | "GIT_CONFIG_SYSTEM" => rule(git, true, system_file),
        "GIT_EDITOR" | "GIT_SEQUENCE_EDITOR" => rule(git, false, plain_editor),
        "EDITOR" | "VISUAL" => rule(|n| git(n) || EDITS.contains(&n), false, plain_editor),
        "GIT_PAGER" => rule(git, false, plain_pager),
        "PAGER" => rule(|n| git(n) || PAGES.contains(&n), false, plain_pager),
        "GH_PAGER" | "GH_EDITOR" => {
            rule(|n| n == "gh", false, |w| plain_pager(w) || plain_editor(w))
        }
        "GH_BROWSER" | "BROWSER" => rule(|n| n == "gh", false, plain_browser),

        "NODE_OPTIONS" => rule(node_tool, false, |w| !loads_code(w)),
        "BIOME_BINARY" => rule(|n| n == "biome", true, empty),
        "TURBO_BINARY_PATH" => rule(|n| n == "turbo", true, empty),
        "ESBUILD_BINARY_PATH" => rule(node_tool, false, empty),

        "RUSTC"
        | "RUSTDOC"
        | "RUSTFMT"
        | "RUSTC_WRAPPER"
        | "RUSTC_WORKSPACE_WRAPPER"
        | "CARGO_BUILD_RUSTC"
        | "CARGO_BUILD_RUSTDOC"
        | "CARGO_BUILD_RUSTC_WRAPPER"
        | "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER" => rule(cargo, false, rust_tool),
        "RUSTFLAGS"
        | "RUSTDOCFLAGS"
        | "CARGO_ENCODED_RUSTFLAGS"
        | "CARGO_BUILD_RUSTFLAGS"
        | "CARGO_BUILD_RUSTDOCFLAGS" => rule(cargo, false, |w| !names_linker(w)),
        "RUSTUP_TOOLCHAIN" => rule(cargo, true, |w| {
            !w.dynamic && !program::toolchain_folder(&w.text)
        }),
        _ if name.starts_with("CARGO_TARGET_") && name.ends_with("_RUNNER")
            || name.starts_with("CARGO_TARGET_") && name.ends_with("_LINKER") =>
        {
            rule(cargo, false, build_tool)
        }
        _ if name.starts_with("CARGO_TARGET_") && name.ends_with("_RUSTFLAGS") => {
            rule(cargo, false, |w| !names_linker(w))
        }

        "PYTHONPATH" => rule(python_tool, false, project_folders),
        "PYTHONHOME" | "PYTHONSTARTUP" => rule(python_tool, false, empty),
        "UV_PYTHON" => rule(
            |n| matches!(n, "uv" | "uvx"),
            false,
            |w| !w.dynamic && (!w.text.contains('/') || program::usual_place(&w.text)),
        ),

        // Another place to take packages from.
        _ if npm_setting(name).is_some_and(|s| {
            ["registry", "userconfig", "globalconfig"]
                .iter()
                .any(|n| s.eq_ignore_ascii_case(n))
        }) =>
        {
            rule(
                |n| downloads(&["npx", "bunx", "npm", "bun", "pnpm", "yarn"], n),
                false,
                own_registry,
            )
        }
        _ if npm_setting(name).is_some_and(|s| {
            ["script_shell", "node_options", "git"]
                .iter()
                .any(|n| s.eq_ignore_ascii_case(n))
        }) =>
        {
            rule(|n| downloads(&["npx", "npm", "pnpm"], n), false, empty)
        }
        "UV_INDEX" | "UV_INDEX_URL" | "UV_DEFAULT_INDEX" | "UV_EXTRA_INDEX_URL"
        | "UV_FIND_LINKS" | "UV_CONFIG_FILE" | "UV_OVERRIDE" => {
            rule(|n| n == "uvx", true, own_registry)
        }
        "PIP_INDEX_URL" | "PIP_EXTRA_INDEX_URL" | "PIP_FIND_LINKS" | "PIP_CONFIG_FILE" => {
            rule(|n| n == "pipx", true, own_registry)
        }

        // Options or a configuration of the tool's own (see `Rule::by_handler`).
        "TAR_OPTIONS" => rule(|n| n == "tar", true, empty),
        "RIPGREP_CONFIG_PATH" => rule(|n| matches!(n, "rg" | "rga"), true, empty),
        "LESSOPEN" | "LESSCLOSE" => rule(|n| matches!(n, "less" | "zcat" | "bat"), true, empty),
        _ => None,
    }
}

/// Tools besides git that open `EDITOR` / a `PAGER`.
const EDITS: &[&str] = &["sudoedit", "crontab", "systemctl"];
const PAGES: &[&str] = &["systemctl", "journalctl"];

fn empty(w: &Word) -> bool {
    w.text.trim().is_empty() && !w.dynamic
}

/// No file (`/dev/null`, empty) or one of the system's.
fn system_file(w: &Word) -> bool {
    empty(w)
        || !w.dynamic
            && !w.text.contains("..")
            && (w.text == "/dev/null"
                || ["/etc/", "/usr/bin/", "/usr/lib/", "/usr/share/", "/bin/"]
                    .iter()
                    .any(|p| w.text.starts_with(p)))
}

fn usual_folder(dir: &str) -> bool {
    !dir.is_empty() && program::usual_place(&format!("{dir}/git"))
}

/// Only folders of the system (`/usr/lib/x`, `/opt/homebrew/lib`) and what the variable
/// held before.
fn system_libraries(w: &Word) -> bool {
    w.text.split(':').all(|p| {
        p.starts_with("$LD_LIBRARY_PATH")
            || p.starts_with("${LD_LIBRARY_PATH")
            || p.starts_with("$DYLD_")
            || p.starts_with("${DYLD_")
            || !p.contains("..")
                && !p.contains('$')
                && !p.starts_with("/usr/tmp")
                && ["/usr/", "/lib/", "/lib64/", "/opt/"]
                    .iter()
                    .any(|s| p.starts_with(s))
    })
}

/// Characters that make a value code for a shell rather than words.
fn is_code(text: &str) -> bool {
    text.contains([';', '|', '&', '$', '`', '<', '>', '(', '\n'])
}

/// The first word of a plain command line, as a program at a usual place.
fn command_word(w: &Word) -> Option<&str> {
    if w.dynamic || is_code(&w.text) {
        return None;
    }
    let first = w.text.split_whitespace().next()?;
    let first = first.trim_matches(['"', '\'']);
    program::usual_place(first).then(|| base_name(first))
}

/// `ssh -i ~/.ssh/key -o BatchMode=yes`: ssh with options that run nothing else. A key in
/// a variable (`ssh -i $KEY`) is no code by itself.
fn plain_ssh(w: &Word) -> bool {
    if w.text.contains([';', '|', '&', '`', '<', '>', '(', '\n']) {
        return false;
    }
    let mut words = w.text.split_whitespace();
    if !words
        .next()
        .is_some_and(|f| base_name(f) == "ssh" && program::usual_place(f))
    {
        return false;
    }
    let words: Vec<&str> = words.map(|t| t.trim_matches(['"', '\''])).collect();
    words.iter().enumerate().all(|(i, t)| {
        let option = t.to_ascii_lowercase();
        // `-F FILE` is a configuration, `-I` a library; so are these for `-o`.
        let runs = [
            "command",
            "include",
            "match",
            "pkcs11",
            "securitykeyprovider",
        ]
        .iter()
        .any(|o| option.contains(o))
            || t.starts_with("-I");
        let other_config = t.starts_with("-F")
            && *t != "-F/dev/null"
            && !(*t == "-F" && words.get(i + 1) == Some(&"/dev/null"));
        let value = i > 0 && words[i - 1].starts_with('-') && words[i - 1].len() == 2;
        !runs && !other_config && (value || !t.starts_with('$'))
    })
}

/// What answers no question for a password.
fn no_answer(w: &Word) -> bool {
    empty(w) || matches!(command_word(w), Some("true" | "false" | "echo" | ":"))
}

fn plain_editor(w: &Word) -> bool {
    empty(w)
        || matches!(
            command_word(w),
            Some(
                "true"
                    | ":"
                    | "false"
                    | "cat"
                    | "echo"
                    | "vi"
                    | "vim"
                    | "nvim"
                    | "view"
                    | "nano"
                    | "emacs"
                    | "emacsclient"
                    | "code"
                    | "cursor"
                    | "zed"
                    | "subl"
                    | "micro"
                    | "hx"
                    | "ed"
                    | "less"
            )
        ) && !w.text.contains("-c ")
            && !w.text.contains("--cmd")
            && !w.text.contains("--eval")
            && !w.text.contains(" +")
}

fn plain_pager(w: &Word) -> bool {
    empty(w)
        || matches!(
            command_word(w),
            Some(
                "cat"
                    | "less"
                    | "more"
                    | "most"
                    | "delta"
                    | "bat"
                    | "true"
                    | "false"
                    | "head"
                    | "diff-so-fancy"
                    | "ov"
            )
        )
}

fn plain_browser(w: &Word) -> bool {
    empty(w)
        || matches!(
            command_word(w),
            Some(
                "true"
                    | "false"
                    | "echo"
                    | "cat"
                    | "open"
                    | "xdg-open"
                    | "firefox"
                    | "chrome"
                    | "chromium"
                    | "google-chrome"
                    | "safari"
                    | "none"
            )
        )
}

/// `--require ./x.js` and the other options of node that load a module first.
fn loads_code(w: &Word) -> bool {
    w.text.split_whitespace().any(|t| {
        let t = t.trim_matches(['"', '\'']);
        let name = t.split_once('=').map_or(t, |(n, _)| n);
        matches!(
            name,
            "-r" | "--require" | "--import" | "--loader" | "--experimental-loader" | "--env-file"
                | "--env-file-if-exists" | "--experimental-config-file" | "--openssl-config"
        ) || t.starts_with("-r") && !t.starts_with("--")
            // `$NODE_OPTIONS --max-old-space-size=…` adds to what was there.
            || t.starts_with('$') && !t.starts_with("$NODE_OPTIONS") && !t.starts_with("${NODE_OPTIONS")
    })
}

fn rust_tool(w: &Word) -> bool {
    const TOOLS: &[&str] = &[
        "sccache",
        "ccache",
        "cachepot",
        "mbx",
        "rustc",
        "rustdoc",
        "rustfmt",
        "clippy-driver",
    ];
    empty(w)
        || !w.text.contains(char::is_whitespace)
            && command_word(w).is_some_and(|n| TOOLS.contains(&n))
        // `$(which sccache)`, `$(command -v sccache)`
        || ["$(which ", "$(command -v "].iter().any(|p| {
            w.text
                .strip_prefix(p)
                .and_then(|t| t.strip_suffix(')'))
                .is_some_and(|t| TOOLS.contains(&t))
        })
}

/// A linker or an emulator: a program found by its name.
fn build_tool(w: &Word) -> bool {
    empty(w)
        || command_word(w).is_some_and(|n| {
            [
                "gcc", "clang", "cc", "ld", "lld", "g++", "clang++", "c++", "ar",
            ]
            .iter()
            .any(|t| n == *t || n.ends_with(&format!("-{t}")) || n.starts_with(&format!("{t}-")))
                || n.starts_with("qemu-")
                || matches!(
                    n,
                    "wine"
                        | "wine64"
                        | "wasmtime"
                        | "wasmer"
                        | "rust-lld"
                        | "mold"
                        | "wasm-bindgen-test-runner"
                        | "probe-rs"
                        | "node"
                        | "echo"
                )
        })
}

/// `-C linker=./x`, `-Clinker=/tmp/x`: a program rustc starts.
fn names_linker(w: &Word) -> bool {
    w.text
        .split([' ', '\t', '\n', '\u{1f}'])
        .filter_map(|t| {
            let t = t.strip_prefix("-C").unwrap_or(t);
            t.strip_prefix("linker=")
                .or_else(|| t.strip_prefix("--codegen=linker="))
        })
        .any(|v| {
            let mut linker = w.clone();
            linker.dynamic = v.contains('$');
            linker.text = v.to_string();
            !build_tool(&linker)
        })
        || w.text.contains("codegen-backend=") && w.text.contains('/')
}

/// `PYTHONPATH=src`: folders of the project.
fn project_folders(w: &Word) -> bool {
    w.text.split(':').all(|p| {
        !p.starts_with(['/', '~'])
            && !p.contains("..")
            && (!p.contains('$')
                || ["$PWD", "${PWD}", "$(pwd)", "$PYTHONPATH", "${PYTHONPATH"]
                    .iter()
                    .any(|v| p.starts_with(v)))
    })
}

/// The registry the names are known from.
pub(crate) fn own_registry(w: &Word) -> bool {
    empty(w) || !w.dynamic && official_registry(&w.text) || w.text == "/dev/null"
}

pub(crate) fn official_registry(url: &str) -> bool {
    matches!(
        url.trim_end_matches('/'),
        "https://registry.npmjs.org"
            | "https://registry.yarnpkg.com"
            | "https://pypi.org/simple"
            | "conda-forge"
    )
}
