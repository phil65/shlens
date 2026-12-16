//! Cargo plugins (`cargo-NAME` on PATH, run as `cargo NAME`).

use super::*;

/// `cargo SUB …` for a subcommand cargo doesn't have built in.
pub(super) fn plugin(_cx: &Cx, _sub: &str) -> Option<Operation> {
    None
}
