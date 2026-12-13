# Operations

--8<-- "README.md:operations"

## Details

Some operations have `details`, told apart by `details.kind`:

| Kind | Fields | From |
|---|---|---|
| `search` | `pattern`, `fixed`, `ignore_case`, `invert` | grep, rg |
| `replace` | `pattern`, `replacement`, `global` (of the first `s` command) | sed |
| `query` | `language` (`jq`, `yq`, `xan`, `sql`), `expression` | jq, yq, xan, sqlite3 |
| `find` | `names`, `file_type` (`file`, `dir` or null) | find |
| `code` | `language`, `source` (null when it runs a file) | python, node, ruby, perl, sh |
| `fetch` | `url`, `method` | curl, wget |

## Inputs and outputs

Each entry of `inputs` and `outputs` has a `kind`:

| Kind | |
|---|---|
| `path` | a file or folder: `path` as written, `resolved` against the working directory, `glob`, and `dynamic` when the value is only known at runtime (`$x`) |
| `matching` | the entries of a folder that match a filter (`find out -name '*.png'`, `rm build/*.log`): `path`, `resolved`, `patterns`, `file_type`, `recursive`, `conditions` |
| `url` | `url` |
| `stdin`, `stdout` | the pipeline, a heredoc or the terminal |
