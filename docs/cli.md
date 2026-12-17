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

## `shlens hook`

A ready-made hook for agent CLIs (Claude Code `PreToolUse`, Gemini CLI `BeforeTool`, and
Codex `PreToolUse`). Reads the hook JSON payload from stdin, parses `tool_input.command`,
and writes `{"systemMessage": "..."}` to stdout so the described flow is shown before the
command runs.

`shlens hook` only describes: it never emits allow or deny decisions, and it fails open
(prints nothing and exits with 0) for non-shell tools, empty or comment-only commands,
missing fields, and malformed JSON.

Add it to `~/.claude/settings.json` (or run `shlens hook --print-config` to print the
snippet for `claude`, `gemini`, or `codex`):

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "shlens hook"
          }
        ]
      }
    ]
  }
}
```

| Option | |
|---|---|
| `-f`, `--format FORMAT` | `tree` (default), `summary`, or `mermaid` |
| `--direction DIRECTION` | the layout of the Mermaid flowchart: `td` (default, top to bottom) or `lr` (left to right) |
| `--print-config [CLIENT]` | print a hook configuration snippet for `claude` (default), `gemini`, or `codex` instead of reading stdin |
