# Command line

```bash
cargo install shlens-cli   # or, without Rust: uv tool install shlens
```

--8<-- "README.md:cli"

## `shlens explain`

Explains the command given as an argument, or read from stdin when it is missing or `-`.
Quote it, so that your shell passes it on as one argument.

| Option | |
|---|---|
| `-f`, `--format FORMAT` | `tree` (default), `summary`, `json` (the full tree), `steps`, `graph`, `files` or `mermaid` |
| `--direction DIRECTION` | the layout of the Mermaid flowchart: `td` (default, top to bottom) or `lr` (left to right) |
| `--cwd DIR` | the directory the command starts in; resolves the paths in `files` |

A command that can't be parsed completely still prints its flow, ends the `tree` output with
`(incomplete)`, and exits with 0. Wrong options exit with 2.

[The views](views.md) explains the formats.
