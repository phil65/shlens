//! Which program a command runs: the only place that decides whether the last part of a
//! path or the word behind a package runner is the tool of that name.
//!
//! A handler describes the tool it knows. `./ls`, `/tmp/x/git` and `npx ls` run something
//! else that has the same name: where shlens can't tell, the command is unknown. Three
//! questions, each with one function:
//!
//! - [`usual_place`]: a path to a program that is the tool of its name: a folder of the
//!   system or of a tool installer, or, for the tools installed there, a project's
//!   `node_modules/.bin` or virtual environment.
//! - [`packaged`]: behind a runner that downloads (`npx`, `uvx`, …): the word names the
//!   package of the tool, at the registry, with nothing but a version.
//! - [`unusual_front`]: a value of `PATH` that puts other folders in front of the usual
//!   ones.

use crate::ir::{Command, Word};
use crate::parse::base_name;

/// Where a package runner downloads from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Registry {
    Npm,
    /// PyPI; the same names for `pixi exec` (conda-forge).
    Python,
}

/// The npm tools with a description: program, packages.
const NPM: &[(&str, &[&str])] = &[
    ("ast-grep", &["@ast-grep/cli"]),
    ("basedpyright", &["basedpyright"]),
    ("biome", &["@biomejs/biome"]),
    ("bun", &["bun"]),
    ("bunx", &["bun"]),
    ("changeset", &["@changesets/cli"]),
    ("corepack", &["corepack"]),
    ("cross-env", &["cross-env"]),
    ("deno", &["deno"]),
    ("dotenv", &["dotenv-cli"]),
    ("dprint", &["dprint"]),
    ("drizzle-kit", &["drizzle-kit"]),
    ("esbuild", &["esbuild"]),
    ("eslint", &["eslint"]),
    ("jest", &["jest"]),
    ("knip", &["knip"]),
    ("next", &["next"]),
    ("node", &["node"]),
    ("npm", &["npm"]),
    ("npx", &["npm"]),
    ("oxfmt", &["oxfmt"]),
    ("oxlint", &["oxlint"]),
    ("playwright", &["playwright", "@playwright/test"]),
    ("playwright-cli", &["@playwright/cli"]),
    ("pnpm", &["pnpm"]),
    ("pnpx", &["pnpm"]),
    ("prettier", &["prettier"]),
    ("pyright", &["pyright"]),
    ("taplo", &["@taplo/cli"]),
    ("tsc", &["typescript"]),
    ("tsdown", &["tsdown"]),
    ("tsgo", &["@typescript/native-preview"]),
    ("tsup", &["tsup"]),
    ("tsx", &["tsx"]),
    ("turbo", &["turbo"]),
    ("vite", &["vite"]),
    ("vitest", &["vitest"]),
    ("vue-tsc", &["vue-tsc"]),
    ("wasm-opt", &["binaryen"]),
    ("wasm-pack", &["wasm-pack"]),
    ("wrangler", &["wrangler"]),
    ("yarn", &["yarn"]),
    ("yarnpkg", &["yarn"]),
];

/// The same for PyPI (names as PyPI normalises them).
const PYTHON: &[(&str, &[&str])] = &[
    ("alembic", &["alembic"]),
    ("ast-grep", &["ast-grep-cli"]),
    ("bandit", &["bandit"]),
    ("basedpyright", &["basedpyright"]),
    ("black", &["black"]),
    ("cibuildwheel", &["cibuildwheel"]),
    ("cmake", &["cmake"]),
    ("codespell", &["codespell"]),
    ("cookiecutter", &["cookiecutter"]),
    ("copier", &["copier"]),
    ("coverage", &["coverage"]),
    (
        "datamodel-codegen",
        &["datamodel-code-generator", "datamodel-codegen"],
    ),
    ("deptry", &["deptry"]),
    ("duty", &["duty"]),
    ("fastapi", &["fastapi", "fastapi-cli"]),
    ("git-cliff", &["git-cliff"]),
    ("granian", &["granian"]),
    ("gunicorn", &["gunicorn"]),
    ("hatch", &["hatch"]),
    ("html-to-markdown", &["html-to-markdown"]),
    ("hypercorn", &["hypercorn"]),
    ("ipython", &["ipython"]),
    ("isort", &["isort"]),
    (
        "jupyter",
        &[
            "jupyter",
            "jupyter-core",
            "jupyterlab",
            "notebook",
            "nbconvert",
        ],
    ),
    ("jupyter-nbconvert", &["nbconvert"]),
    ("just", &["rust-just"]),
    ("marimo", &["marimo"]),
    ("maturin", &["maturin"]),
    ("memray", &["memray"]),
    ("mkdocs", &["mkdocs"]),
    ("mkdocs-mknodes", &["mkdocs-mknodes", "mknodes"]),
    ("mknodes", &["mknodes"]),
    ("mypy", &["mypy"]),
    ("nbstripout", &["nbstripout"]),
    ("ninja", &["ninja"]),
    ("nox", &["nox"]),
    ("pdm", &["pdm"]),
    ("pip", &["pip"]),
    ("pip-audit", &["pip-audit"]),
    ("pip3", &["pip"]),
    ("pipx", &["pipx"]),
    ("poetry", &["poetry"]),
    ("pre-commit", &["pre-commit"]),
    ("prek", &["prek"]),
    ("ptw", &["pytest-watch", "pytest-watcher"]),
    ("py-spy", &["py-spy"]),
    ("py.test", &["pytest"]),
    ("pyproject-build", &["build"]),
    ("pyrefly", &["pyrefly"]),
    ("pyright", &["pyright"]),
    ("pytest", &["pytest"]),
    ("pytest-watch", &["pytest-watch"]),
    ("python", &["python"]),
    ("python3", &["python"]),
    ("pyupgrade", &["pyupgrade"]),
    ("ruff", &["ruff"]),
    ("sphinx-build", &["sphinx"]),
    ("streamlit", &["streamlit"]),
    ("taplo", &["taplo"]),
    ("tombi", &["tombi"]),
    ("tox", &["tox"]),
    ("twine", &["twine"]),
    ("ty", &["ty"]),
    ("typos", &["typos"]),
    ("uv", &["uv"]),
    ("uvicorn", &["uvicorn"]),
    ("uvx", &["uv"]),
    ("vulture", &["vulture"]),
    ("zensical", &["zensical"]),
];

fn table(registry: Registry) -> &'static [(&'static str, &'static [&'static str])] {
    match registry {
        Registry::Npm => NPM,
        Registry::Python => PYTHON,
    }
}

fn packages(registry: Registry, program: &str) -> Option<&'static [&'static str]> {
    table(registry)
        .iter()
        .find(|(p, _)| *p == program)
        .map(|(_, packages)| *packages)
}

/// Whether `name` is one of the described tools npm installs, run by node.
pub(crate) fn is_node_tool(name: &str) -> bool {
    packages(Registry::Npm, name).is_some() && !matches!(name, "bun" | "bunx" | "deno")
}

/// Whether `name` is one of the described tools PyPI installs that run in Python (`ruff`,
/// `uv` and others are programs of their own).
pub(crate) fn is_python_tool(name: &str) -> bool {
    packages(Registry::Python, name).is_some()
        && !matches!(
            name,
            "ast-grep"
                | "cmake"
                | "git-cliff"
                | "just"
                | "maturin"
                | "ninja"
                | "prek"
                | "py-spy"
                | "pyrefly"
                | "ruff"
                | "taplo"
                | "tombi"
                | "ty"
                | "typos"
                | "uv"
                | "uvx"
        )
}

// ------------------------------------------------------------------ paths

/// Whether the program word `text` runs the tool of its name: a bare name, or a path in a
/// folder where that tool is installed. `./git`, `/tmp/x/ls`, `$DIR/rg` may be any program.
pub(crate) fn usual_place(text: &str) -> bool {
    let Some((dir, name)) = text.rsplit_once('/') else {
        return true;
    };
    match folder(dir) {
        Folder::Usual => true,
        Folder::Npm => packages(Registry::Npm, name).is_some(),
        Folder::Python => {
            packages(Registry::Python, name).is_some() || packages(Registry::Npm, name).is_some()
        }
        Folder::Other => false,
    }
}

/// Whether the program word `text` runs the tool `name`.
pub(crate) fn runs(text: &str, name: &str) -> bool {
    base_name(text) == name && usual_place(text)
}

enum Folder {
    /// Of the system, or where a user's tools are installed: what `PATH` holds.
    Usual,
    /// `node_modules/.bin`.
    Npm,
    /// The programs of a virtual or conda environment.
    Python,
    Other,
}

/// Variables that name the folder of a tool installer, in front of its `bin`.
pub(crate) const HOMES: &[&str] = &[
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "ASDF_DATA_DIR",
    "ASDF_DIR",
    "BUN_INSTALL",
    "CARGO_HOME",
    "DENO_INSTALL",
    "FNM_MULTISHELL_PATH",
    "GOBIN",
    "GOPATH",
    "GOROOT",
    "HOMEBREW_PREFIX",
    "JAVA_HOME",
    "NVM_BIN",
    "NVM_DIR",
    "PNPM_HOME",
    "PYENV_ROOT",
    "RBENV_ROOT",
    "VOLTA_HOME",
];

/// Folders of the home folder where installers put programs (the end of the path; `*`
/// stands for one part).
const HOME_FOLDERS: &[&str] = &[
    "bin",
    ".local/bin",
    ".cargo/bin",
    ".bun/bin",
    ".deno/bin",
    ".volta/bin",
    ".fzf/bin",
    ".yarn/bin",
    ".docker/bin",
    ".krew/bin",
    ".pixi/bin",
    ".juliaup/bin",
    ".dotnet",
    ".dotnet/tools",
    ".npm-global/bin",
    ".npm-packages/bin",
    ".nix-profile/bin",
    ".config/yarn/global/node_modules/.bin",
    ".local/share/pnpm",
    ".local/share/mise/shims",
    ".local/share/fnm",
    ".local/share/fnm/aliases/default/bin",
    ".local/share/fnm/node-versions/*/installation/bin",
    ".local/share/uv/python/*/bin",
    ".local/share/mise/installs/*/*/bin",
    ".rustup/toolchains/*/bin",
    ".nvm/versions/node/*/bin",
    ".pyenv/bin",
    ".pyenv/shims",
    ".rbenv/bin",
    ".rbenv/shims",
    ".asdf/bin",
    ".asdf/shims",
    ".sdkman/candidates/*/current/bin",
    "Library/pnpm",
    "go/bin",
    ".go/bin",
];

fn folder(dir: &str) -> Folder {
    let dir = dir.trim_end_matches('/');
    let parts: Vec<&str> = dir
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.contains(&"..") && !matches!(parts.last(), Some(&".bin" | &"bin")) {
        return Folder::Other;
    }
    if system_folder(dir, &parts) || home_folder(dir, &parts) {
        return Folder::Usual;
    }
    match parts.as_slice() {
        [.., "node_modules", ".bin"]
        | ["$(npm bin)" | "$(pnpm bin)" | "$(yarn bin)"]
        | ["$(npm root)", ".bin"] => Folder::Npm,
        // Where these tools say they install.
        [
            "$(go env GOPATH)" | "$(npm prefix -g)" | "$(npm config get prefix)",
            "bin",
        ] => Folder::Usual,
        [brew, .., "bin" | "sbin"] if brew.starts_with("$(brew --prefix") => Folder::Usual,
        // `.venv/bin`, `/tmp/test-venv/bin`, `$VIRTUAL_ENV/bin`, `.venv/Scripts`; conda's
        // environments; the ones of poetry, tox, nox, pipx, uv and hatch.
        [before @ .., env, "bin" | "Scripts"] => {
            let name = env.to_ascii_lowercase();
            let holds = |p: &str| before.contains(&p);
            let own = name.contains("venv")
                || name.ends_with("env")
                || name == "$conda_prefix"
                || matches!(
                    name.as_str(),
                    "miniconda3" | "anaconda3" | "miniforge3" | "mambaforge" | "micromamba"
                );
            let inside = ["envs", ".tox", ".nox", "virtualenvs", "venvs", "tools"]
                .into_iter()
                .any(holds)
                && (holds("envs") || before.iter().any(|p| p.starts_with('.') || *p == "share"));
            if own || inside {
                Folder::Python
            } else {
                Folder::Other
            }
        }
        _ => Folder::Other,
    }
}

/// Folders only root writes to (or Homebrew): `/usr/bin`, `/usr/local/go/bin`,
/// `/usr/lib/postgresql/16/bin`, `/opt/x/bin`.
fn system_folder(dir: &str, parts: &[&str]) -> bool {
    if !dir.starts_with('/') || parts.contains(&"..") || dir.contains(['$', '`', '*', '?', '[']) {
        return false;
    }
    match parts {
        ["bin" | "sbin"] => true,
        ["usr", "tmp" | "src" | "share", ..] => false,
        ["usr" | "opt", .., "bin" | "sbin" | "libexec" | "games"] => true,
        ["usr", "bin", _] => true,
        ["snap", "bin"] => true,
        ["home", "linuxbrew", ".linuxbrew", .., "bin" | "sbin"] => true,
        ["run", "current-system", "sw", "bin"] => true,
        ["nix", "var", "nix", "profiles", .., "bin"] => true,
        // `git`'s own programs, an app of macOS.
        ["usr", "lib", "git-core"] => true,
        ["Applications", app, .., "bin" | "MacOS"] => app.ends_with(".app"),
        ["Library", .., "bin"] => true,
        _ => false,
    }
}

/// Folders of the user's home folder where tool installers put programs (`~/.cargo/bin`,
/// `/home/u/.local/bin`, `$BUN_INSTALL/bin`).
fn home_folder(dir: &str, parts: &[&str]) -> bool {
    if parts.contains(&"..") {
        return false;
    }
    let rest = match parts {
        ["~" | "$HOME" | "${HOME}", rest @ ..] => rest,
        ["root", rest @ ..] if dir.starts_with('/') => rest,
        ["home" | "Users", _, rest @ ..] if dir.starts_with('/') => rest,
        [first, rest @ ..] => {
            let name = first
                .strip_prefix("${")
                .and_then(|n| n.strip_suffix('}'))
                .or_else(|| first.strip_prefix('$'));
            return name.is_some_and(|n| HOMES.contains(&n))
                && (rest.is_empty()
                    || matches!(rest, ["bin" | "shims" | "platform-tools"])
                    || matches!(rest, ["versions", "node", _, "bin"])
                    || matches!(rest, ["cmdline-tools", _, "bin"]));
        }
        _ => return false,
    };
    HOME_FOLDERS.iter().any(|pattern| {
        let mut want = pattern.split('/');
        rest.iter()
            .all(|p| want.next().is_some_and(|w| w == "*" || w == *p))
            && want.next().is_none()
    })
}

// ------------------------------------------------------------------ PATH

/// Whether the value of a variable `name` mentions `$name` itself.
fn is_self(entry: &str, name: &str) -> bool {
    entry
        .strip_prefix('$')
        .is_some_and(|e| e == name || e == format!("{{{name}}}"))
        || entry.starts_with(&format!("${{{name}:+"))
        || entry.starts_with(&format!("${{{name}:-"))
}

/// What a value of `PATH` puts in front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Front {
    /// The usual folders only: names mean what they mean.
    Usual,
    /// The usual folders in front of the `PATH` it had.
    Before,
    /// This folder first (as written): a program of any name may be in there.
    Other(String),
}

/// What `PATH=value` puts in front of the folders names are looked up in. Folders behind
/// `$PATH` only hold what the ones before them don't.
pub(crate) fn path_front(value: &str) -> Front {
    for entry in split_path(value) {
        if is_self(entry, "PATH") {
            return Front::Before;
        }
        // `/x${PATH:+:$PATH}`: `$PATH` with its `:`, when there is one.
        let (entry, more) = match entry.split_once("${PATH:+") {
            Some((entry, _)) => (entry, true),
            None => (entry, false),
        };
        // An empty entry is the current folder.
        if entry.is_empty() || matches!(folder(entry), Folder::Other) {
            let shown = if entry.is_empty() { "." } else { entry };
            return Front::Other(shown.to_string());
        }
        if more {
            return Front::Before;
        }
    }
    Front::Usual
}

/// The entries of a `PATH` value, `:` inside `${…}` and `$(…)` left alone.
fn split_path(value: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut depth) = (0, 0usize);
    let mut before = ' ';
    for (i, c) in value.char_indices() {
        match c {
            '{' | '(' if before == '$' || depth > 0 => depth += 1,
            '}' | ')' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => {
                out.push(&value[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        before = c;
    }
    out.push(&value[start..]);
    out
}

// ------------------------------------------------------------------ packages

/// The program a package runner runs for `word`, when it is one with a description that
/// comes from its own package: `tsc`, `prettier@3`, `@biomejs/biome@latest`, `ruff@0.16`.
/// `from`: the packages named by `-p` / `--from`. `None` for another package, scope,
/// address or folder, and for names that are no tool of that registry (`npx ls`).
pub(crate) fn packaged(registry: Registry, word: &Word, from: &[String]) -> Option<&'static str> {
    if word.dynamic || word.may_split() {
        return None;
    }
    let known = |package: &str, program: &str| {
        packages(registry, program).is_some_and(|p| p.contains(&package))
    };
    if from.is_empty() {
        let package = package_name(registry, &word.text, false)?;
        // The program (`tsc`), or the package of a scoped one (`@biomejs/biome`).
        return table(registry)
            .iter()
            .find(|(program, packages)| {
                *program == package || package.starts_with('@') && packages.contains(&&*package)
            })
            .map(|(program, _)| *program);
    }
    let (program, _) = table(registry).iter().find(|(p, _)| *p == word.text)?;
    let names: Option<Vec<String>> = from
        .iter()
        .map(|f| package_name(registry, f, true))
        .collect();
    let names = names?;
    let own = names.iter().any(|n| known(n, program));
    // Another package may bring a program of the same name.
    let all = names.iter().all(|n| {
        table(registry)
            .iter()
            .any(|(_, packages)| packages.contains(&&**n))
    });
    (own && all).then_some(*program)
}

/// The package a spec names, when it names one of the registry and at most a version:
/// `prettier@3`, `@scope/pkg@latest`, `ruff==0.4`, `mkdocs[i18n]>=1.6`. Not `x@npm:y`,
/// `github:o/r`, `./dir`, `x @ https://…`.
fn package_name(registry: Registry, spec: &str, requirement: bool) -> Option<String> {
    let version = |v: &str| {
        v.chars()
            .all(|c| c.is_ascii_alphanumeric() || ".^~*<>=!|, +-_".contains(c))
    };
    let plain = |n: &str| {
        n.starts_with(|c: char| c.is_ascii_alphanumeric())
            && n.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    match registry {
        Registry::Npm => {
            let (scope, rest) = match spec.strip_prefix('@') {
                Some(s) => {
                    let (scope, rest) = s.split_once('/')?;
                    (Some(scope), rest)
                }
                None => (None, spec),
            };
            let (name, v) = rest.split_once('@').unwrap_or((rest, ""));
            if !plain(name) || !version(v) || scope.is_some_and(|s| !plain(s)) {
                return None;
            }
            Some(match scope {
                Some(s) => format!("@{s}/{name}"),
                None => name.to_string(),
            })
        }
        Registry::Python => {
            let end = spec
                .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
                .unwrap_or(spec.len());
            let (name, rest) = spec.split_at(end);
            let rest = match rest.strip_prefix('[') {
                Some(extras) => extras.split_once(']')?.1,
                None => rest,
            };
            // `ruff@0.16` where a command stands; `ruff>=0.16` where a requirement does.
            let rest = rest.strip_prefix('@').unwrap_or(rest);
            let requirement = requirement || rest.is_empty() || !rest.starts_with([' ', '=', '<']);
            if !plain(name) || !version(rest) || !requirement {
                return None;
            }
            Some(name.to_ascii_lowercase().replace(['_', '.'], "-"))
                .map(|n| if n == "py-test" { "py.test".into() } else { n })
        }
    }
}

// ------------------------------------------------------------------ the command

/// Which program `cmd` runs, as far as its name tells.
pub(crate) struct Program<'a> {
    /// The name its handler is looked up by.
    pub name: &'a str,
    /// It is a program of that name in another place: only described when that says that
    /// code runs, with this note.
    pub doubt: Option<String>,
}

/// The program of a command whose wrappers are removed.
pub(crate) fn identify(cmd: &Command) -> Option<Program<'_>> {
    let first = cmd.argv.first()?;
    let known = |name| Some(Program { name, doubt: None });
    if let Some(w) = cmd.wrappers.last()
        && let Some(source) = crate::runner::source(&w.name, &w.args)
        && let Some(registry) = source.registry
    {
        return known(packaged(registry, first, &source.from)?);
    }
    // `corepack pnpm@9`: a version, not an address.
    if cmd.wrappers.last().is_some_and(|w| w.name == "corepack") {
        let name = package_name(Registry::Npm, &first.text, false)?;
        return known(packages(Registry::Npm, &name).and_then(|_| {
            table(Registry::Npm)
                .iter()
                .map(|(p, _)| *p)
                .find(|p| *p == name)
        })?);
    }
    let name = base_name(&first.text);
    Some(Program {
        name,
        doubt: (!usual_place(&first.text)).then(|| format!(", using `{}`", first.text)),
    })
}

/// Commands of the shell itself: no program of that name is looked up.
pub(crate) fn is_builtin(cmd: &Command) -> bool {
    cmd.argv.first().is_none_or(|w| {
        cmd.wrappers
            .iter()
            .all(|w| matches!(w.name.as_str(), "time" | "command" | "builtin"))
            && matches!(
                w.text.as_str(),
                "." | ":"
                    | "["
                    | "[["
                    | "alias"
                    | "bg"
                    | "bind"
                    | "break"
                    | "builtin"
                    | "caller"
                    | "cd"
                    | "command"
                    | "compgen"
                    | "complete"
                    | "continue"
                    | "coproc"
                    | "declare"
                    | "dirs"
                    | "disown"
                    | "echo"
                    | "enable"
                    | "eval"
                    | "exec"
                    | "exit"
                    | "export"
                    | "false"
                    | "fc"
                    | "fg"
                    | "getopts"
                    | "hash"
                    | "help"
                    | "history"
                    | "jobs"
                    | "kill"
                    | "let"
                    | "local"
                    | "logout"
                    | "mapfile"
                    | "popd"
                    | "printf"
                    | "pushd"
                    | "pwd"
                    | "read"
                    | "readarray"
                    | "readonly"
                    | "return"
                    | "set"
                    | "shift"
                    | "shopt"
                    | "source"
                    | "suspend"
                    | "test"
                    | "times"
                    | "trap"
                    | "true"
                    | "type"
                    | "typeset"
                    | "ulimit"
                    | "umask"
                    | "unalias"
                    | "unset"
                    | "wait"
            )
    })
}

/// A Rust toolchain given as a folder (`cargo +/tmp/x`, `RUSTUP_TOOLCHAIN=/tmp/x`): its
/// programs are whatever is in there.
pub(crate) fn toolchain_folder(name: &str) -> bool {
    name.contains(['/', '$', '`'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        for p in [
            "git",
            "/usr/bin/git",
            "/bin/ls",
            "/usr/local/bin/rg",
            "/opt/homebrew/bin/rg",
            "/usr/local/go/bin/go",
            "~/.cargo/bin/cargo",
            "$HOME/.local/bin/uv",
            "/home/me/.local/bin/uv",
            "/root/.bun/bin/bun",
            "$BUN_INSTALL/bin/bun",
            "~/.nvm/versions/node/v22.1.0/bin/node",
            "./node_modules/.bin/tsc",
            "../../node_modules/.bin/eslint",
            ".venv/bin/ruff",
            "../.venv/bin/python",
            "/tmp/test-venv/bin/pytest",
            "$VENV/bin/python",
            "$VIRTUAL_ENV/bin/pip",
            ".tox/py312/bin/pytest",
            "~/.local/share/uv/tools/ruff/bin/ruff",
        ] {
            assert!(usual_place(p), "{p}");
        }
        for p in [
            "./git",
            "/tmp/x/git",
            "bin/ls",
            "$DIR/ls",
            "$X/bin/git",
            "/usr/tmp/bin/ls",
            "/usr/bin/../../tmp/bin/ls",
            "/tmp/usr/bin/ls",
            "node_modules/.bin/ls",
            ".venv/bin/git",
            "~/x/git",
            "/home/me/x/bin/git",
            "/usr/src/app/bin/ls",
        ] {
            assert!(!usual_place(p), "{p}");
        }
    }

    #[test]
    fn path_values() {
        for v in [
            "$HOME/.cargo/bin:$PATH",
            "~/.local/bin:${PATH}",
            "$PATH:/tmp/x",
            "node_modules/.bin:$PATH",
            "$PWD/.venv/bin:$PATH",
            "$BUN_INSTALL/bin:/opt/homebrew/bin:$PATH",
            "/usr/local/bin${PATH:+:${PATH}}",
            "$(brew --prefix)/bin:$PATH",
            "$(npm bin):$PATH",
        ] {
            assert_eq!(path_front(v), Front::Before, "{v}");
        }
        assert_eq!(path_front("/usr/local/bin:/usr/bin:/bin"), Front::Usual);
        for (v, front) in [
            ("/tmp/x:$PATH", "/tmp/x"),
            ("~/.cargo/bin:/tmp/x:$PATH", "/tmp/x"),
            (":$PATH", "."),
            ("/tmp/x${PATH:+:$PATH}", "/tmp/x"),
            (".:$PATH", "."),
            ("$(cat f)", "$(cat f)"),
            ("$OLD", "$OLD"),
        ] {
            assert_eq!(path_front(v), Front::Other(front.into()), "{v}");
        }
    }
}
