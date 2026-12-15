# The views

--8<-- "README.md:views"

## A step

`steps()` returns one entry per command. The names are the same in Python, TypeScript, Rust and the JSON.

| Field | |
|---|---|
| `id` | the command's number, in source order; 0 for a part that could not be parsed |
| `group` | the numbered step it belongs to; the stages of a pipeline share it |
| `phrase`, `short` | the text to show, and a compact form for summaries |
| `op` | the [operation](operations.md); null for unparsed parts and for unknown commands (unless a redirect names a file they read or write) |
| `condition` | how it is reached, see below |
| `blocks` | enclosing blocks, outermost first: `loop`, `loop_condition`, `if_condition`, `if_body`, `else`, `case_arm`, `subshell`, `background`, `function`, `substitution` (`$(…)`), `inner` (`sh -c`, `find -exec`, `ssh host '…'`, the body a function call runs) |
| `argv`, `wrappers` | name and arguments, and the wrappers removed in front of them (`xargs`, `timeout 30`, `sudo`, `uv run`, `npx`, …), each with its `name`, its `args` and the `note` it adds to the phrase ("as root"); a step that runs on another machine (in the flow of `ssh host '…'`) has a wrapper named `ssh` first, with ssh's options and the destination as `args` and "on `host`" as `note` |
| `cwd` | the directory it runs in, as far as known: starts at the `cwd` given to `parse()`; null without one until a `cd`; on another machine null until a `cd` there |
| `embedded` | code in a heredoc or `-c` argument: `language` and `source` |
| `negated` | `! cmd`: the exit status is inverted |
| `opaque` | true for a part that could not be parsed |
| `text`, `span` | the source text and its range in the command: `source[span.start:span.end]` in Python, `source.slice(span.start, span.end)` in JavaScript, UTF-8 bytes in Rust and in the JSON of the command line |

`condition.kind` is one of:

| Kind | |
|---|---|
| `start` | the first step of its block |
| `next` | after the previous step, whatever its result (`;`, newline) |
| `on_success`, `on_failure` | only if the groups in `after` succeeded (`&&`) or failed (`||`) |
| `pipe` | reads the output of the step `from` |

## The data-flow graph

`graph()` has `nodes` (`id` of the step, `group`, `category`, `label`) and `edges` (`from`, `to`, `kind`,
`label`). An edge's `kind` is `pipe`, `file` (the label is the file), `substitution` (`$(…)`) or `each`
(`find -exec`, once for each result).

## Variables

--8<-- "README.md:variables"

## Functions

--8<-- "README.md:functions"
