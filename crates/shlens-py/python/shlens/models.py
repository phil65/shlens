"""Pydantic models of the shlens flow (generated from the Rust JSON Schema: do not edit).

Regenerate with `uv run python scripts/generate_models.py`.
"""

from enum import StrEnum
from typing import Annotated, Literal
from pydantic import BaseModel, Field


class Category(StrEnum):
    """
    - `read`: Show file contents (cat, head, tail, …).
    - `search`: Search text (grep, rg).
    - `find`: Find or list files (find, ls, tree, …).
    - `edit`: Change files in place (sed -i, yq -i).
    - `transform`: Transform a text stream (sort, cut, awk, sed without -i, …).
    - `query`: Query structured data (jq, yq, xan, sqlite3).
    - `compare`: Compare or checksum (diff, comm, sha256sum).
    - `write`: Create or write files (> file, tee, touch, mkdir, cp).
    - `print`: Print text (echo, printf, date, …).
    - `archive`: Pack, unpack, encode (tar, gzip, base64).
    - `fetch`: Get something from the network (curl, wget, git fetch, installs).
    - `send`: Change something outside this machine (git push, gh pr merge, curl -X POST, npm publish).
    - `run_code`: Run code (python, node, sh scripts).
    - `navigate`: Change directory or shell state (cd, export).
    """

    move = "move"
    delete = "delete"
    other = "other"
    read = "read"
    search = "search"
    find_ = "find"
    edit = "edit"
    transform = "transform"
    query = "query"
    compare = "compare"
    write = "write"
    print = "print"
    archive = "archive"
    fetch = "fetch"
    send = "send"
    run_code = "run_code"
    navigate = "navigate"


class StartCondition(BaseModel):
    """
    The first step of its block.
    """

    kind: Literal["start"]


class NextCondition(BaseModel):
    """
    After the previous step, whatever its result (`;`, newline).
    """

    kind: Literal["next"]


class OnSuccessCondition(BaseModel):
    """
    Only if the given steps (groups) succeeded (`&&`).
    """

    after: list[int]
    kind: Literal["on_success"]


class OnFailureCondition(BaseModel):
    """
    Only if the given steps (groups) failed (`||`).
    """

    after: list[int]
    kind: Literal["on_failure"]


class PipeCondition(BaseModel):
    """
    Reads the output of the given step (by id) (`|`).
    """

    from_: Annotated[int, Field(alias="from")]
    kind: Literal["pipe"]


class SearchDetails(BaseModel):
    """
    Per-category details of an operation.
    """

    fixed: bool
    ignore_case: bool
    invert: bool
    kind: Literal["search"]
    pattern: str


class ReplaceDetails(BaseModel):
    """
    Per-category details of an operation.
    """

    global_: Annotated[bool, Field(alias="global")]
    kind: Literal["replace"]
    pattern: str
    replacement: str


class QueryDetails(BaseModel):
    """
    Per-category details of an operation.
    """

    expression: str
    kind: Literal["query"]
    language: str
    """
    `jq`, `yq`, `xan`, `sql`.
    """


class FindDetails(BaseModel):
    """
    Per-category details of an operation.
    """

    file_type: str | None = None
    """
    `file`, `dir`, or `None` for any.
    """
    kind: Literal["find"]
    names: list[str]


class CodeDetails(BaseModel):
    """
    Per-category details of an operation.
    """

    kind: Literal["code"]
    language: str
    source: str | None = None


class FetchDetails(BaseModel):
    """
    Per-category details of an operation.
    """

    kind: Literal["fetch"]
    method: str
    url: str


class EdgeKind(StrEnum):
    """
    - `pipe`: stdout → stdin (`|`).
    - `file`: One step writes a file a later step reads.
    - `substitution`: The output of `$(…)` becomes part of a command.
    - `each`: `find -exec`: runs once for each result.
    """

    pipe = "pipe"
    file = "file"
    substitution = "substitution"
    each = "each"


class GraphNode(BaseModel):
    category: Category | None = None
    group: int
    id: int
    """
    The step id.
    """
    label: str


class LoopKind(StrEnum):
    for_ = "for"
    while_ = "while"
    until = "until"


class Matching(BaseModel):
    """
    Entries inside a folder, selected by name, type or other conditions.
    """

    conditions: list[str]
    """
    Further conditions, as phrases: "modified more than 7 days ago", "skipping `.git`".
    """
    dynamic: bool
    """
    True when the folder is only known at runtime (contains an expansion).
    """
    file_type: str | None = None
    """
    `file`, `dir`, `link`, or `None` for any.
    """
    path: str
    """
    The folder as written.
    """
    patterns: list[str]
    """
    Name or path patterns as given (`-name`, `-path`, `-regex`, the last segment of a
    glob); empty: any name.
    """
    recursive: bool
    """
    True when entries in subfolders match too (`find`), false for the folder's direct
    entries (`DIR/*.log`).
    """
    resolved: str
    """
    The folder, resolved against the command's working directory when that is known.
    """


class RedirectKind(StrEnum):
    """
    - `read`: `<`
    - `write`: `>`, `>|`
    - `append`: `>>`
    - `write_all`: `&>`, `&>>`: stdout and stderr to a file
    - `dup`: `>&`, `<&`: duplicate a descriptor (`2>&1`)
    - `heredoc`: `<<`, `<<-`
    - `herestring`: `<<<`
    """

    read = "read"
    write = "write"
    append = "append"
    write_all = "write_all"
    dup = "dup"
    heredoc = "heredoc"
    herestring = "herestring"


class Span(BaseModel):
    """
    A range in the source command. Positions count in what the language indexes strings
    by, so `source[start..end]` is the text: UTF-8 bytes in Rust and in the JSON of the
    command line, code points in Python, UTF-16 code units in JavaScript.
    """

    end: int
    start: int


class PathTarget(BaseModel):
    """
    A file or directory path (possibly a glob or dynamic), resolved against the
    command's working directory when that is known.
    """

    dynamic: bool
    glob: bool
    kind: Literal["path"]
    path: str
    resolved: str


class StdinTarget(BaseModel):
    """
    Data from the previous pipeline stage, a heredoc or the terminal.
    """

    kind: Literal["stdin"]


class StdoutTarget(BaseModel):
    """
    Something an operation reads or writes.
    """

    kind: Literal["stdout"]


class UrlTarget(BaseModel):
    """
    Something an operation reads or writes.
    """

    kind: Literal["url"]
    url: str


class MatchingTarget(Matching):
    """
    The entries inside a folder that match a filter (`find DIR -name '*.png'`,
    `rm DIR/*.log`); the folder itself is not one of them.
    """

    kind: Literal["matching"]


class Word(BaseModel):
    """
    A shell word.
    """

    braces: bool
    """
    True when bash's brace expansion splits it into several words (`{a,b}`, `{1..3}`).
    """
    dynamic: bool
    """
    True when the value is only known at runtime (contains an expansion).
    """
    glob: bool
    """
    True when it contains an unquoted glob pattern (`*.py`, `?`, `[a-z]`).
    """
    quoted: bool
    """
    True when any part of the word was quoted (`'…'`, `"…"`, `$'…'`, `\\x`).
    """
    span: Span
    text: str
    """
    The word with quotes removed; expansions (`$x`, `$(…)`) stay as written.
    """


class Wrapper(BaseModel):
    """
    A command that runs another one: `xargs`, `timeout 30`, `sudo -u www`, `env`, `nohup`,
    `time`, `nice`, `exec`, `command`, `builtin`.
    """

    args: list[Word]
    """
    Its own options and arguments (`30` for `timeout 30`, `-u` and `www` for
    `sudo -u www`).
    """
    name: str
    """
    `xargs`, `timeout`, `sudo`, …
    """
    note: str | None = None
    """
    What it changes about the command, as the phrases say it: "as root", "for at most
    30 seconds". `None` when there is nothing to add (`command`, `env FOO=1`), and for
    `xargs`, which the operation's own phrase covers ("each listed file").
    """


class Assignment(BaseModel):
    name: str
    value: Word | None = None


class LoopBlock(BaseModel):
    """
    Body of a `for` / `while` / `until` loop.
    """

    items: list[str] | None = None
    kind: Literal["loop"]
    loop_kind: LoopKind
    span: Span
    variable: str | None = None


class LoopConditionBlock(BaseModel):
    """
    The condition of a `while` / `until` loop.
    """

    kind: Literal["loop_condition"]
    loop_kind: LoopKind
    span: Span


class IfConditionBlock(BaseModel):
    """
    The condition of an `if` (branch 0) or `elif` (branch 1, 2, …).
    """

    branch: int
    kind: Literal["if_condition"]
    span: Span


class IfBodyBlock(BaseModel):
    """
    The body run when that condition succeeded.
    """

    branch: int
    kind: Literal["if_body"]
    span: Span


class ElseBlock(BaseModel):
    """
    A block enclosing steps.
    """

    kind: Literal["else"]
    span: Span


class CaseArmBlock(BaseModel):
    """
    A block enclosing steps.
    """

    kind: Literal["case_arm"]
    patterns: list[str]
    span: Span
    subject: str


class SubshellBlock(BaseModel):
    """
    A block enclosing steps.
    """

    kind: Literal["subshell"]
    span: Span


class BackgroundBlock(BaseModel):
    """
    A block enclosing steps.
    """

    kind: Literal["background"]
    span: Span


class FunctionBlock(BaseModel):
    """
    A function body (runs when called).
    """

    kind: Literal["function"]
    name: str
    span: Span


class SubstitutionBlock(BaseModel):
    """
    `$(…)` / `<(…)` whose output the command `of` uses.
    """

    kind: Literal["substitution"]
    of: int
    span: Span


class InnerBlock(BaseModel):
    """
    Code a command runs: `sh -c`, `bash <<EOF`, `find -exec`.
    """

    each: str | None = None
    """
    "each found file" for `find -exec`.
    """
    kind: Literal["inner"]
    of: int
    span: Span


class ChangeTarget(BaseModel):
    """
    A local path that a step may change. This is a candidate for before/after capture,
    not an observed file change. The same target may appear for several steps.
    """

    step_id: int
    """
    The id of the step that names this target.
    """
    target: Annotated[
        PathTarget | StdinTarget | StdoutTarget | UrlTarget | MatchingTarget,
        Field(discriminator="kind"),
    ]
    """
    A path or matching entries inside a folder. Dynamic targets need resolution at
    execution time; an unknown command may change paths not listed here.
    """


class Edge(BaseModel):
    from_: Annotated[int, Field(alias="from")]
    kind: EdgeKind
    label: str | None = None
    """
    The file for `file` edges.
    """
    to: int


class Embedded(BaseModel):
    language: str
    """
    `python`, `javascript`, `bash`, `jq`, `awk`, `sql`, or `text`.
    """
    source: str
    span: Span


class Files(BaseModel):
    """
    Paths touched by the flow, resolved against each command's working directory.
    """

    deleted: list[str]
    """
    Files and folders deleted as a whole (a folder with everything inside).
    """
    deleted_matching: list[Matching]
    """
    Entries deleted inside a folder that stays: `find DIR -name '*.png' -delete`,
    `find … -exec rm {} +`, `find … | xargs rm`, `rm DIR/*.log`.
    """
    read: list[str]
    written: list[str]


class FunctionCall(BaseModel):
    """
    Marker on a command that calls (or may call) a function defined in this flow.
    """

    definition: Span | None = None
    """
    Span of the [`Node::FunctionDef`] being called, when a single definition is known.
    """
    followed: bool
    """
    True when the function's body was lowered as this command's `inner` flow.
    """
    name: str | None = None
    """
    Function name when known; `None` when a dynamic command word may match any
    function defined so far.
    """


class Graph(BaseModel):
    """
    Data flow between steps.
    """

    edges: list[Edge]
    nodes: list[GraphNode]


class OpaqueNode(BaseModel):
    """
    Something shlens could not parse (unfinished input, unsupported syntax).
    """

    span: Span
    text: str
    type: Literal["opaque"]


class Operation(BaseModel):
    """
    What a command does, in plain terms.
    """

    category: Category
    details: (
        SearchDetails
        | ReplaceDetails
        | QueryDetails
        | FindDetails
        | CodeDetails
        | FetchDetails
        | None
    ) = None
    inputs: list[
        Annotated[
            PathTarget | StdinTarget | StdoutTarget | UrlTarget | MatchingTarget,
            Field(discriminator="kind"),
        ]
    ]
    outputs: list[
        Annotated[
            PathTarget | StdinTarget | StdoutTarget | UrlTarget | MatchingTarget,
            Field(discriminator="kind"),
        ]
    ]
    phrase: str
    """
    Full description: "replace `a` with `b` in main.rs".
    """
    short: str
    """
    Compact form for one-line summaries: "replace `a`".
    """


class Redirect(BaseModel):
    fd: int | None = None
    """
    File descriptor if given (`2>`).
    """
    kind: RedirectKind
    span: Span
    target: Word | None = None
    """
    File name, fd number (for `>&`), or herestring value.
    """


class Step(BaseModel):
    """
    One command of the flow, flattened.
    """

    argv: list[str]
    """
    The command name and arguments (after wrappers); empty for unparsed parts.
    """
    blocks: list[
        Annotated[
            LoopBlock
            | LoopConditionBlock
            | IfConditionBlock
            | IfBodyBlock
            | ElseBlock
            | CaseArmBlock
            | SubshellBlock
            | BackgroundBlock
            | FunctionBlock
            | SubstitutionBlock
            | InnerBlock,
            Field(discriminator="kind"),
        ]
    ]
    """
    Enclosing blocks, outermost first (loops, branches, subshells, …).
    """
    condition: Annotated[
        StartCondition
        | NextCondition
        | OnSuccessCondition
        | OnFailureCondition
        | PipeCondition,
        Field(discriminator="kind"),
    ]
    """
    How this step is reached from the step before it in the same block.
    """
    cwd: str | None = None
    """
    Working directory, relative to where the command starts (`None`: unchanged).
    """
    embedded: Embedded | None = None
    """
    Embedded code (heredoc, `python -c`).
    """
    env: list[Assignment]
    """
    Environment variables set for this command (`NODE_ENV=production cmd`, `env FOO=1`,
    `sudo FOO=1`, `cross-env FOO=1`).
    """
    function_call: FunctionCall | None = None
    """
    Present when this step calls (or may call) a function defined in the flow.
    """
    group: int
    """
    The numbered step it belongs to (pipeline stages share it).
    """
    id: int
    """
    The command id (unique, source order); 0 for unparsed parts.
    """
    negated: bool
    """
    `! cmd`: the exit status of this step (the last of its pipeline) is inverted.
    """
    op: Operation | None = None
    """
    What it does; `None` for unknown commands and unparsed parts.
    """
    opaque: bool
    """
    True for a part shlens could not parse.
    """
    phrase: str
    """
    The text to show: the operation's phrase, or "run `cmd`" for unknown commands.
    """
    short: str
    """
    Compact form for one-line summaries.
    """
    span: Span
    text: str
    """
    The source text of the step.
    """
    wrappers: list[Wrapper]
    """
    Wrappers removed from the front (`xargs`, `timeout`, …).
    """


class Analysis(BaseModel):
    change_targets: list[ChangeTarget]
    files: Files
    flow: Flow
    graph: Graph
    steps: list[Step]


class CaseArm(BaseModel):
    body: (
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode
        | None
    ) = None
    patterns: list[str]


class Command(BaseModel):
    """
    A simple command, with what it does.
    """

    argv: list[Word]
    """
    Name and arguments, after wrappers (`xargs`, `timeout`, `env`, …) are removed.
    """
    cwd: str | None = None
    """
    Where the command runs.
    """
    embedded: Embedded | None = None
    """
    Code in another language passed in a heredoc or `-c`/`-e` argument.
    """
    env: list[Assignment]
    """
    `VAR=value` assignments in front of the command (or a bare assignment).
    """
    function_call: FunctionCall | None = None
    """
    Present when the command calls (or may call) a function defined in this flow.
    """
    group: int
    """
    The numbered step this command belongs to (all stages of a pipeline share it).
    """
    id: int
    """
    Unique per flow, in source order (the step id).
    """
    inner: (
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode
        | None
    ) = None
    """
    A nested flow the command runs: `sh -c '…'`, `bash <<EOF`, `find -exec …`.
    """
    op: Operation | None = None
    """
    What it does; `None` for unknown commands.
    """
    redirects: list[Redirect]
    span: Span
    substitutions: list[
        Annotated[
            SeqNode
            | AndNode
            | OrNode
            | PipelineNode
            | CommandNode
            | SubshellNode
            | GroupNode
            | LoopNode
            | IfNode
            | CaseNode
            | FunctionDefNode
            | BackgroundNode
            | OpaqueNode,
            Field(discriminator="type"),
        ]
    ]
    """
    `$(…)` and `<(…)` inside the arguments, as nested flows.
    """
    wrappers: list[Wrapper]
    """
    Wrappers in front of the command, outermost first (`sudo`, `timeout 30`, `xargs`).
    """


class Flow(BaseModel):
    """
    The result of [`crate::parse`].
    """

    complete: bool
    """
    False when the input is unfinished or has syntax errors (e.g. a tool call still
    streaming in); the unparsable parts are `opaque` nodes.
    """
    cwd: str | None = None
    """
    Working directory the command starts in, if given to the parser.
    """
    root: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    source: str
    """
    The command as given.
    """


class IfBranch(BaseModel):
    body: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    condition: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """


class SeqNode(BaseModel):
    """
    Runs one after the other, regardless of success (`a; b`, newlines).
    """

    items: list[
        Annotated[
            SeqNode
            | AndNode
            | OrNode
            | PipelineNode
            | CommandNode
            | SubshellNode
            | GroupNode
            | LoopNode
            | IfNode
            | CaseNode
            | FunctionDefNode
            | BackgroundNode
            | OpaqueNode,
            Field(discriminator="type"),
        ]
    ]
    span: Span
    type: Literal["seq"]


class AndNode(BaseModel):
    """
    `right` runs only if `left` succeeds (`a && b`).
    """

    left: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    right: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    span: Span
    type: Literal["and"]


class OrNode(BaseModel):
    """
    `right` runs only if `left` fails (`a || b`).
    """

    left: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    right: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    span: Span
    type: Literal["or"]


class PipelineNode(BaseModel):
    """
    Output of each stage is the input of the next (`a | b | c`).
    """

    group: int
    negated: bool
    span: Span
    stages: list[
        Annotated[
            SeqNode
            | AndNode
            | OrNode
            | PipelineNode
            | CommandNode
            | SubshellNode
            | GroupNode
            | LoopNode
            | IfNode
            | CaseNode
            | FunctionDefNode
            | BackgroundNode
            | OpaqueNode,
            Field(discriminator="type"),
        ]
    ]
    type: Literal["pipeline"]


class SubshellNode(BaseModel):
    """
    `( … )`: runs in a subshell, directory changes inside don't leak out.
    """

    body: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    span: Span
    type: Literal["subshell"]


class GroupNode(BaseModel):
    """
    `{ …; }`: grouping only (usually for a shared redirect).
    """

    body: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    redirects: list[Redirect]
    span: Span
    type: Literal["group"]


class LoopNode(BaseModel):
    """
    `for`, `while`, `until`.
    """

    body: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    condition: (
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode
        | None
    ) = None
    """
    The condition of a `while`/`until` loop.
    """
    items: list[Word] | None = None
    """
    The items of a `for … in` loop; `None` for `while`/`until` and `for (( ))`.
    """
    kind: LoopKind
    redirects: list[Redirect]
    span: Span
    type: Literal["loop"]
    variable: str | None = None
    """
    Loop variable (`for f in …`).
    """


class IfNode(BaseModel):
    """
    One node of the flow tree.
    """

    branches: list[IfBranch]
    else_body: (
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode
        | None
    ) = None
    span: Span
    type: Literal["if"]


class CaseNode(BaseModel):
    """
    One node of the flow tree.
    """

    arms: list[CaseArm]
    span: Span
    subject: Word
    type: Literal["case"]


class FunctionDefNode(BaseModel):
    """
    One node of the flow tree.
    """

    body: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    name: str
    span: Span
    type: Literal["function_def"]


class BackgroundNode(BaseModel):
    """
    `a &`: runs in the background.
    """

    body: Annotated[
        SeqNode
        | AndNode
        | OrNode
        | PipelineNode
        | CommandNode
        | SubshellNode
        | GroupNode
        | LoopNode
        | IfNode
        | CaseNode
        | FunctionDefNode
        | BackgroundNode
        | OpaqueNode,
        Field(discriminator="type"),
    ]
    """
    One node of the flow tree.
    """
    span: Span
    type: Literal["background"]


class CommandNode(Command):
    """
    One node of the flow tree.
    """

    type: Literal["command"]


Analysis.model_rebuild()
CaseArm.model_rebuild()
Command.model_rebuild()
Flow.model_rebuild()
IfBranch.model_rebuild()
SeqNode.model_rebuild()
AndNode.model_rebuild()
OrNode.model_rebuild()
PipelineNode.model_rebuild()
SubshellNode.model_rebuild()
GroupNode.model_rebuild()
LoopNode.model_rebuild()
IfNode.model_rebuild()
FunctionDefNode.model_rebuild()
BackgroundNode.model_rebuild()
CommandNode.model_rebuild()
