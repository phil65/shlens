//! Options that name code: a program a tool starts (`mypy --python-executable X`) or a
//! configuration that is a script (`eslint -c x.cjs`). Behind every handler, in one place:
//! a tool that loads one runs code, whatever else it does.
//!
//! The configuration a tool finds by itself is not said: `eslint .` and `vite build` load
//! the project's own (see `docs/operations.md`).

use super::Cx;
use crate::ir::Word;
use crate::program;

/// What an option names.
#[derive(Clone, Copy)]
enum Names {
    /// Python: "with the Python X".
    Python,
    /// The shell of a package manager's scripts: "running scripts with X".
    Scripts,
    /// The shell the given commands run in: what runs then is not known.
    Shell,
    /// A configuration: code when its extension says so.
    Config,
}

/// Tool, its options, what they name.
const OPTIONS: &[(&str, &[&str], Names)] = &[
    ("mypy", &["--python-executable"], Names::Python),
    ("pyright", &["--pythonpath"], Names::Python),
    ("basedpyright", &["--pythonpath"], Names::Python),
    ("uv", &["--python", "-p"], Names::Python),
    ("npm", &["--script-shell"], Names::Scripts),
    ("pnpm", &["--script-shell"], Names::Scripts),
    ("hyperfine", &["--shell", "-S"], Names::Shell),
    ("watchexec", &["--shell"], Names::Shell),
    ("eslint", &["--config", "-c"], Names::Config),
    ("prettier", &["--config"], Names::Config),
    ("jest", &["--config", "-c"], Names::Config),
    ("vitest", &["--config", "-c"], Names::Config),
    ("playwright", &["--config", "-c"], Names::Config),
    ("vite", &["--config", "-c"], Names::Config),
    ("tsup", &["--config"], Names::Config),
    ("tsdown", &["--config", "-c"], Names::Config),
    ("knip", &["--config", "-c"], Names::Config),
    ("drizzle-kit", &["--config"], Names::Config),
    ("oxlint", &["--config", "-c"], Names::Config),
    ("oxfmt", &["--config", "-c"], Names::Config),
];

/// Code an option of the command names.
pub(super) struct Loaded {
    /// For the phrase.
    pub note: String,
    /// The command does something else with it than its words say.
    pub other: bool,
    /// The tool loads it besides: no news for a command that runs code anyway.
    pub config: bool,
}

pub(super) fn loaded(cx: &Cx) -> Vec<Loaded> {
    let mut out = Vec::new();
    for (tool, options, names) in OPTIONS {
        if cx.name != *tool {
            continue;
        }
        for v in values(cx.args, options) {
            let shown = cx.show(&v);
            let run = match names {
                Names::Config => is_code(&v.text) && !is_default(tool, &v.text),
                // `3.12`, `python3`, `.venv/bin/python`, `.venv`, `none`
                _ => {
                    v.text.contains(['/', '$', '`'])
                        && !program::usual_place(&v.text)
                        && !program::usual_place(&format!("{}/bin/python", v.text))
                }
            };
            if !run {
                continue;
            }
            out.push(Loaded {
                note: match names {
                    Names::Python => format!(", with the Python {shown}"),
                    Names::Scripts => format!(", running scripts with {shown}"),
                    Names::Shell => format!(", in the shell {shown}"),
                    Names::Config => format!(", with the configuration {shown}"),
                },
                other: matches!(names, Names::Shell),
                config: matches!(names, Names::Config),
            });
        }
    }
    out
}

/// The values given for `options`: `--config x`, `--config=x`, `-c x`, `-cx`. Up to `--`.
fn values(args: &[Word], options: &[&str]) -> Vec<Word> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(w) = args.get(i).filter(|w| w.text != "--") {
        i += 1;
        for o in options {
            let Some(rest) = w.text.strip_prefix(o) else {
                continue;
            };
            if rest.is_empty() {
                out.extend(args.get(i).cloned());
                i += 1;
                break;
            }
            let attached = rest
                .strip_prefix('=')
                .or((!o.starts_with("--")).then_some(rest));
            if let Some(v) = attached {
                out.push(super::sub_word(w, v));
                break;
            }
        }
    }
    out
}

/// The file the tool takes by itself in the folder it runs in: `eslint.config.js`,
/// `.prettierrc.cjs`, `knip.ts`.
fn is_default(tool: &str, file: &str) -> bool {
    file.strip_prefix(tool)
        .is_some_and(|rest| rest.starts_with(".config.") || rest.matches('.').count() == 1)
        || file
            .strip_prefix('.')
            .and_then(|f| f.strip_prefix(tool))
            .is_some_and(|rest| rest.starts_with("rc."))
}

/// A configuration file that is a script.
fn is_code(file: &str) -> bool {
    [
        ".js", ".cjs", ".mjs", ".jsx", ".ts", ".cts", ".mts", ".tsx", ".py",
    ]
    .iter()
    .any(|e| file.ends_with(e))
}
