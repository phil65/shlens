/** Types of the shlens flow (generated from the Rust JSON Schema by scripts/build.ts: do not edit). */

/**
 * The entries inside a folder that match a filter (`find DIR -name '*.png'`,
 * `rm DIR/*.log`); the folder itself is not one of them.
 */
export type MatchingTarget = Matching & {
  kind: "matching";
};
/**
 * One node of the flow tree.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Node".
 */
export type Node =
  | SeqNode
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
  | OpaqueNode;
export type CommandNode = Command & {
  type: "command";
};
/**
 * - `read`: Show file contents (cat, head, tail, …).
 * - `search`: Search text (grep, rg).
 * - `find`: Find or list files (find, ls, tree, …).
 * - `edit`: Change files in place (sed -i, yq -i).
 * - `transform`: Transform a text stream (sort, cut, awk, sed without -i, …).
 * - `query`: Query structured data (jq, yq, xan, sqlite3).
 * - `compare`: Compare or checksum (diff, comm, sha256sum).
 * - `write`: Create or write files (> file, tee, touch, mkdir, cp).
 * - `print`: Print text (echo, printf, date, …).
 * - `archive`: Pack, unpack, encode (tar, gzip, base64).
 * - `fetch`: Get something from the network (curl, wget, git fetch, installs).
 * - `send`: Change something outside this machine (git push, gh pr merge, curl -X POST, npm publish).
 * - `run_code`: Run code (python, node, sh scripts).
 * - `navigate`: Change directory or shell state (cd, export).
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Category".
 */
export type Category =
  | "move"
  | "delete"
  | "other"
  | "read"
  | "search"
  | "find"
  | "edit"
  | "transform"
  | "query"
  | "compare"
  | "write"
  | "print"
  | "archive"
  | "fetch"
  | "send"
  | "run_code"
  | "navigate";
/**
 * Per-category details of an operation.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Details".
 */
export type Details =
  SearchDetails | ReplaceDetails | QueryDetails | FindDetails | CodeDetails | FetchDetails;
/**
 * Something an operation reads or writes.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Target".
 */
export type Target = PathTarget | StdinTarget | StdoutTarget | UrlTarget | MatchingTarget;
/**
 * - `read`: `<`
 * - `write`: `>`, `>|`
 * - `append`: `>>`
 * - `write_all`: `&>`, `&>>`: stdout and stderr to a file
 * - `dup`: `>&`, `<&`: duplicate a descriptor (`2>&1`)
 * - `heredoc`: `<<`, `<<-`
 * - `herestring`: `<<<`
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "RedirectKind".
 */
export type RedirectKind =
  "read" | "write" | "append" | "write_all" | "dup" | "heredoc" | "herestring";
/**
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "LoopKind".
 */
export type LoopKind = "for" | "while" | "until";
/**
 * - `pipe`: stdout → stdin (`|`).
 * - `file`: One step writes a file a later step reads.
 * - `substitution`: The output of `$(…)` becomes part of a command.
 * - `each`: `find -exec`: runs once for each result.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "EdgeKind".
 */
export type EdgeKind = "pipe" | "file" | "substitution" | "each";
/**
 * A block enclosing steps.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Block".
 */
export type Block =
  | LoopBlock
  | LoopConditionBlock
  | IfConditionBlock
  | IfBodyBlock
  | ElseBlock
  | CaseArmBlock
  | SubshellBlock
  | BackgroundBlock
  | FunctionBlock
  | SubstitutionBlock
  | InnerBlock;
/**
 * What follows an arm of a `case` that ran.
 * - `break`: `;;`: the `case` is over.
 * - `next_arm`: `;&`: the next arm runs, whatever its patterns.
 * - `next_match`: `;;&`: the next arm with a pattern that matches runs too.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "ArmEnd".
 */
export type ArmEnd = "break" | "next_arm" | "next_match";
/**
 * How a step is reached.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Condition".
 */
export type Condition =
  StartCondition | NextCondition | OnSuccessCondition | OnFailureCondition | PipeCondition;

export interface Analysis {
  change_targets: ChangeTarget[];
  files: Files;
  flow: Flow;
  graph: Graph;
  steps: Step[];
}
/**
 * A local path that a step may change. This is a candidate for before/after capture,
 * not an observed file change. The same target may appear for several steps.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "ChangeTarget".
 */
export interface ChangeTarget {
  /**
   * The id of the step that names this target.
   */
  step_id: number;
  /**
   * Something an operation reads or writes.
   */
  target: PathTarget | StdinTarget | StdoutTarget | UrlTarget | MatchingTarget;
}
/**
 * A file or directory path (possibly a glob or dynamic), resolved against the
 * command's working directory when that is known.
 */
export interface PathTarget {
  dynamic: boolean;
  glob: boolean;
  kind: "path";
  path: string;
  resolved: string;
}
/**
 * Data from the previous pipeline stage, a heredoc or the terminal.
 */
export interface StdinTarget {
  kind: "stdin";
}
export interface StdoutTarget {
  kind: "stdout";
}
export interface UrlTarget {
  kind: "url";
  url: string;
}
/**
 * Entries inside a folder, selected by name, type or other conditions.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Matching".
 */
export interface Matching {
  /**
   * Further conditions, as phrases: "modified more than 7 days ago", "skipping `.git`".
   */
  conditions: string[];
  /**
   * True when the folder is only known at runtime (contains an expansion).
   */
  dynamic: boolean;
  /**
   * `file`, `dir`, `link`, or `None` for any.
   */
  file_type?: string | null;
  /**
   * The folder as written.
   */
  path: string;
  /**
   * Name or path patterns as given (`-name`, `-path`, `-regex`, the last segment of a
   * glob); empty: any name.
   */
  patterns: string[];
  /**
   * True when entries in subfolders match too (`find`), false for the folder's direct
   * entries (`DIR/*.log`).
   */
  recursive: boolean;
  /**
   * The folder, resolved against the command's working directory when that is known.
   */
  resolved: string;
}
/**
 * Paths touched by the flow, resolved against each command's working directory.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Files".
 */
export interface Files {
  /**
   * Files and folders deleted as a whole (a folder with everything inside).
   */
  deleted: string[];
  /**
   * Entries deleted inside a folder that stays: `find DIR -name '*.png' -delete`,
   * `find … -exec rm {} +`, `find … | xargs rm`, `rm DIR/*.log`.
   */
  deleted_matching: Matching[];
  read: string[];
  written: string[];
}
/**
 * The result of [`crate::parse`].
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Flow".
 */
export interface Flow {
  /**
   * False when the input is unfinished or has syntax errors (e.g. a tool call still
   * streaming in); the unparsable parts are `opaque` nodes. Also when code runs that is
   * only known at runtime (`bash -c "$X"`).
   */
  complete: boolean;
  /**
   * Working directory the command starts in, if given to the parser.
   */
  cwd?: string | null;
  root: Node;
  /**
   * The command as given.
   */
  source: string;
}
/**
 * Runs one after the other, regardless of success (`a; b`, newlines).
 */
export interface SeqNode {
  items: Node[];
  span: Span;
  type: "seq";
}
/**
 * A range in the source command. Positions count in what the language indexes strings
 * by, so `source[start..end]` is the text: UTF-8 bytes in Rust and in the JSON of the
 * command line, code points in Python, UTF-16 code units in JavaScript.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Span".
 */
export interface Span {
  end: number;
  start: number;
}
/**
 * `right` runs only if `left` succeeds (`a && b`).
 */
export interface AndNode {
  left: Node;
  right: Node;
  span: Span;
  type: "and";
}
/**
 * `right` runs only if `left` fails (`a || b`).
 */
export interface OrNode {
  left: Node;
  right: Node;
  span: Span;
  type: "or";
}
/**
 * Output of each stage is the input of the next (`a | b | c`).
 */
export interface PipelineNode {
  group: number;
  negated: boolean;
  span: Span;
  stages: Node[];
  type: "pipeline";
}
/**
 * A simple command, with what it does.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Command".
 */
export interface Command {
  /**
   * Name and arguments, after wrappers (`xargs`, `timeout`, `env`, …) are removed.
   */
  argv: Word[];
  /**
   * Where the command runs.
   */
  cwd?: string | null;
  /**
   * Code in another language passed in a heredoc or `-c`/`-e` argument.
   */
  embedded?: Embedded | null;
  /**
   * `VAR=value` assignments in front of the command (or a bare assignment).
   */
  env: Assignment[];
  /**
   * Present when the command calls (or may call) a function defined in this flow.
   */
  function_call?: FunctionCall | null;
  /**
   * The numbered step this command belongs to (all stages of a pipeline share it).
   */
  group: number;
  /**
   * Unique per flow, in source order (the step id).
   */
  id: number;
  /**
   * A nested flow the command runs: `sh -c '…'`, `bash <<EOF`, `find -exec …`.
   */
  inner?: Node | null;
  /**
   * What it does; `None` for unknown commands.
   */
  op?: Operation | null;
  redirects: Redirect[];
  span: Span;
  /**
   * `$(…)` and `<(…)` inside the arguments, as nested flows.
   */
  substitutions: Node[];
  /**
   * Wrappers in front of the command, outermost first (`sudo`, `timeout 30`, `xargs`).
   */
  wrappers: Wrapper[];
}
/**
 * A shell word.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Word".
 */
export interface Word {
  /**
   * True when bash's brace expansion splits it into several words (`{a,b}`, `{1..3}`).
   */
  braces: boolean;
  /**
   * True when the value is only known at runtime (contains an expansion).
   */
  dynamic: boolean;
  /**
   * True when it contains an unquoted glob pattern (`*.py`, `?`, `[a-z]`).
   */
  glob: boolean;
  /**
   * True when any part of the word was quoted (`'…'`, `"…"`, `$'…'`, `\x`).
   */
  quoted: boolean;
  span: Span;
  /**
   * The word with quotes removed; expansions (`$x`, `$(…)`) stay as written.
   */
  text: string;
}
/**
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Embedded".
 */
export interface Embedded {
  /**
   * `python`, `javascript`, `bash`, `jq`, `awk`, `sql`, or `text`.
   */
  language: string;
  source: string;
  span: Span;
}
/**
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Assignment".
 */
export interface Assignment {
  name: string;
  value?: Word | null;
}
/**
 * Marker on a command that calls (or may call) a function defined in this flow.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "FunctionCall".
 */
export interface FunctionCall {
  /**
   * Span of the [`Node::FunctionDef`] being called, when a single definition is known.
   */
  definition?: Span | null;
  /**
   * True when the function's body was lowered as this command's `inner` flow.
   */
  followed: boolean;
  /**
   * Function name when known; `None` when a dynamic command word may match any
   * function defined so far.
   */
  name?: string | null;
}
/**
 * What a command does, in plain terms.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Operation".
 */
export interface Operation {
  category: Category;
  details?: Details | null;
  inputs: Target[];
  outputs: Target[];
  /**
   * Full description: "replace `a` with `b` in main.rs".
   */
  phrase: string;
  /**
   * Compact form for one-line summaries: "replace `a`".
   */
  short: string;
}
export interface SearchDetails {
  fixed: boolean;
  ignore_case: boolean;
  invert: boolean;
  kind: "search";
  pattern: string;
}
export interface ReplaceDetails {
  global: boolean;
  kind: "replace";
  pattern: string;
  replacement: string;
}
export interface QueryDetails {
  expression: string;
  kind: "query";
  /**
   * `jq`, `yq`, `xan`, `sql`.
   */
  language: string;
}
export interface FindDetails {
  /**
   * `file`, `dir`, or `None` for any.
   */
  file_type?: string | null;
  kind: "find";
  names: string[];
}
export interface CodeDetails {
  kind: "code";
  language: string;
  source?: string | null;
}
export interface FetchDetails {
  kind: "fetch";
  method: string;
  url: string;
}
/**
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Redirect".
 */
export interface Redirect {
  /**
   * File descriptor if given (`2>`).
   */
  fd?: number | null;
  kind: RedirectKind;
  span: Span;
  /**
   * File name, fd number (for `>&`), or herestring value.
   */
  target?: Word | null;
}
/**
 * A command that runs another one: `xargs`, `timeout 30`, `sudo -u www`, `env`, `nohup`,
 * `time`, `nice`, `exec`, `command`, `builtin`.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Wrapper".
 */
export interface Wrapper {
  /**
   * Its own options and arguments (`30` for `timeout 30`, `-u` and `www` for
   * `sudo -u www`).
   */
  args: Word[];
  /**
   * `xargs`, `timeout`, `sudo`, …
   */
  name: string;
  /**
   * What it changes about the command, as the phrases say it: "as root", "for at most
   * 30 seconds". `None` when there is nothing to add (`command`, `env FOO=1`), and for
   * `xargs`, which the operation's own phrase covers ("each listed file").
   */
  note?: string | null;
}
/**
 * `( … )`: runs in a subshell, directory changes inside don't leak out.
 */
export interface SubshellNode {
  body: Node;
  span: Span;
  type: "subshell";
}
/**
 * `{ …; }`: grouping only (usually for a shared redirect).
 */
export interface GroupNode {
  body: Node;
  redirects: Redirect[];
  span: Span;
  type: "group";
}
/**
 * `for`, `while`, `until`.
 */
export interface LoopNode {
  body: Node;
  /**
   * The condition of a `while`/`until` loop.
   */
  condition?: Node | null;
  /**
   * The items of a `for … in` loop; `None` for `while`/`until` and `for (( ))`.
   */
  items?: Word[] | null;
  kind: LoopKind;
  redirects: Redirect[];
  span: Span;
  type: "loop";
  /**
   * Loop variable (`for f in …`).
   */
  variable?: string | null;
}
export interface IfNode {
  branches: IfBranch[];
  else_body?: Node | null;
  span: Span;
  type: "if";
}
/**
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "IfBranch".
 */
export interface IfBranch {
  body: Node;
  condition: Node;
}
export interface CaseNode {
  arms: CaseArm[];
  span: Span;
  subject: Word;
  type: "case";
}
/**
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "CaseArm".
 */
export interface CaseArm {
  body?: Node | null;
  /**
   * What bash does after the arm.
   */
  end?: "break" | "next_arm" | "next_match";
  patterns: string[];
}
export interface FunctionDefNode {
  body: Node;
  name: string;
  span: Span;
  type: "function_def";
}
/**
 * `a &`: runs in the background.
 */
export interface BackgroundNode {
  body: Node;
  span: Span;
  type: "background";
}
/**
 * Something shlens could not parse (unfinished input, unsupported syntax).
 */
export interface OpaqueNode {
  span: Span;
  text: string;
  type: "opaque";
}
/**
 * Data flow between steps.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Graph".
 */
export interface Graph {
  edges: Edge[];
  nodes: GraphNode[];
}
/**
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Edge".
 */
export interface Edge {
  from: number;
  kind: EdgeKind;
  /**
   * The file for `file` edges.
   */
  label?: string | null;
  to: number;
}
/**
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "GraphNode".
 */
export interface GraphNode {
  category?: Category | null;
  group: number;
  /**
   * The step id.
   */
  id: number;
  label: string;
}
/**
 * One command of the flow, flattened.
 *
 * This interface was referenced by `Analysis`'s JSON-Schema
 * via the `definition` "Step".
 */
export interface Step {
  /**
   * The command name and arguments (after wrappers); empty for unparsed parts.
   */
  argv: string[];
  /**
   * Enclosing blocks, outermost first (loops, branches, subshells, …).
   */
  blocks: Block[];
  /**
   * How this step is reached from the step before it in the same block.
   */
  condition:
    StartCondition | NextCondition | OnSuccessCondition | OnFailureCondition | PipeCondition;
  /**
   * Working directory, relative to where the command starts (`None`: unchanged).
   */
  cwd?: string | null;
  /**
   * Embedded code (heredoc, `python -c`).
   */
  embedded?: Embedded | null;
  /**
   * Environment variables set for this command (`NODE_ENV=production cmd`, `env FOO=1`,
   * `sudo FOO=1`, `cross-env FOO=1`).
   */
  env: Assignment[];
  /**
   * Present when this step calls (or may call) a function defined in the flow.
   */
  function_call?: FunctionCall | null;
  /**
   * The numbered step it belongs to (pipeline stages share it).
   */
  group: number;
  /**
   * The command id (unique, source order); 0 for unparsed parts.
   */
  id: number;
  /**
   * `! cmd`: the exit status of this step (the last of its pipeline) is inverted.
   */
  negated: boolean;
  /**
   * What it does; `None` for unknown commands and unparsed parts.
   */
  op?: Operation | null;
  /**
   * True for a part shlens could not parse.
   */
  opaque: boolean;
  /**
   * The text to show: the operation's phrase, or "run `cmd`" for unknown commands.
   */
  phrase: string;
  /**
   * Compact form for one-line summaries.
   */
  short: string;
  span: Span;
  /**
   * The source text of the step.
   */
  text: string;
  /**
   * Wrappers removed from the front (`xargs`, `timeout`, …).
   */
  wrappers: Wrapper[];
}
/**
 * Body of a `for` / `while` / `until` loop.
 */
export interface LoopBlock {
  items?: string[] | null;
  kind: "loop";
  loop_kind: LoopKind;
  span: Span;
  variable?: string | null;
}
/**
 * The condition of a `while` / `until` loop.
 */
export interface LoopConditionBlock {
  kind: "loop_condition";
  loop_kind: LoopKind;
  span: Span;
}
/**
 * The condition of an `if` (branch 0) or `elif` (branch 1, 2, …).
 */
export interface IfConditionBlock {
  branch: number;
  kind: "if_condition";
  span: Span;
}
/**
 * The body run when that condition succeeded.
 */
export interface IfBodyBlock {
  branch: number;
  kind: "if_body";
  span: Span;
}
export interface ElseBlock {
  kind: "else";
  span: Span;
}
export interface CaseArmBlock {
  /**
   * How an arm above may lead here: `next_arm` when the one directly above goes on
   * with this one (`;&`), `next_match` when one goes on testing patterns (`;;&`).
   */
  after?: "break" | "next_arm" | "next_match";
  kind: "case_arm";
  patterns: string[];
  span: Span;
  subject: string;
}
export interface SubshellBlock {
  kind: "subshell";
  span: Span;
}
export interface BackgroundBlock {
  kind: "background";
  span: Span;
}
/**
 * A function body (runs when called).
 */
export interface FunctionBlock {
  kind: "function";
  name: string;
  span: Span;
}
/**
 * `$(…)` / `<(…)` whose output the command `of` uses.
 */
export interface SubstitutionBlock {
  kind: "substitution";
  of: number;
  span: Span;
}
/**
 * Code a command runs: `sh -c`, `bash <<EOF`, `find -exec`.
 */
export interface InnerBlock {
  /**
   * "each found file" for `find -exec`.
   */
  each?: string | null;
  kind: "inner";
  of: number;
  span: Span;
}
/**
 * The first step of its block.
 */
export interface StartCondition {
  kind: "start";
}
/**
 * After the previous step, whatever its result (`;`, newline).
 */
export interface NextCondition {
  kind: "next";
}
/**
 * Only if the given steps (groups) succeeded (`&&`).
 */
export interface OnSuccessCondition {
  after: number[];
  kind: "on_success";
}
/**
 * Only if the given steps (groups) failed (`||`).
 */
export interface OnFailureCondition {
  after: number[];
  kind: "on_failure";
}
/**
 * Reads the output of the given step (by id) (`|`).
 */
export interface PipeCondition {
  from: number;
  kind: "pipe";
}
