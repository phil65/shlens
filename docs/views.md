# The views

--8<-- "README.md:views"

## A step

`steps()` returns one entry per command. The names are the same in Python, TypeScript, Rust and the JSON.

| Field | |
|---|---|
| `id` | the command's number, in source order; 0 for a part that could not be parsed |
| `group` | the numbered step it belongs to; the stages of a pipeline share it |
| `phrase`, `short` | the text to show, and a compact form for summaries |
| `op` | the [operation](operations.md); null for unknown commands and unparsed parts |
| `condition` | how it is reached, see below |
| `blocks` | enclosing blocks, outermost first: `loop`, `loop_condition`, `if_condition`, `if_body`, `else`, `case_arm`, `subshell`, `background`, `function`, `substitution` (`$(…)`), `inner` (`sh -c`, `find -exec`) |
| `argv`, `wrappers` | name and arguments, and the wrappers removed in front of them (`xargs`, `timeout`, …) |
| `cwd` | the directory it runs in, as far as known: starts at the `cwd` given to `parse()`; null without one until a `cd` |
| `embedded` | code in a heredoc or `-c` argument: `language` and `source` |
| `negated` | `! cmd`: the exit status is inverted |
| `opaque` | true for a part that could not be parsed |
| `text`, `span` | the source text and its byte range |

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
