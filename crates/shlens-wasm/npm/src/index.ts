/**
 * See what a shell command does before it runs.
 *
 * ```ts
 * import { parse } from "shlens";
 *
 * const flow = parse("rg -l old src | xargs sed -i 's/old/new/g'");
 * console.log(flow.render());
 * flow.summary(); // "search for `old`, replace `old`"
 * ```
 */
import { wasmBase64 } from "./wasm/bytes.js";
import { analyze, initSync, schema as rawSchema, version as rawVersion } from "./wasm/shlens_wasm.js";
import type { ChangeTarget, Files, Flow as FlowData, Graph, Step } from "./types.js";

export type * from "./types.js";

// Available in every supported runtime (Node 16+, Bun, Deno, browsers); not in lib ES2022.
declare function atob(data: string): string;

let ready = false;

function init(): void {
  if (ready) return;
  const binary = atob(wasmBase64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  initSync({ module: bytes });
  ready = true;
}

/** A parsed command: the flow tree (`root`) plus its views. */
export interface Flow extends FlowData {
  /** The flow as a flat list of steps, each with its condition and enclosing blocks. */
  steps(): Step[];
  /** Data flow: steps as nodes, edges for pipes, files and substitutions. */
  graph(): Graph;
  /** Files and folders read, written and deleted. */
  files(): Files;
  /** Local paths steps may change, keyed by step ID; not observed changes. */
  changeTargets(): ChangeTarget[];
  /** One line: "search for `x`, replace `a`, query JSON `.items`". */
  summary(): string;
  /** The flow as an indented text tree. */
  render(): string;
  /**
   * The flow as a Mermaid flowchart (control flow, pipes, files, loops).
   *
   * @param direction Top to bottom (`"TD"`, the default: as narrow as the longest phrase)
   *   or left to right (`"LR"`, for a wide page).
   */
  mermaid(direction?: Direction): string;
}

/** The layout of a Mermaid flowchart: top to bottom or left to right. */
export type Direction = "TD" | "LR";

interface Analysis {
  flow: FlowData;
  steps: Step[];
  graph: Graph;
  files: Files;
  change_targets: ChangeTarget[];
  summary: string;
  render: string;
  mermaid: string;
}

/**
 * Parses a shell command. Never throws: unfinished input (a tool call still streaming
 * in) gives a partial flow with `complete === false`.
 *
 * @param command The command, as an agent would pass it to a shell.
 * @param cwd The directory the command starts in; used to resolve paths in `files()`.
 */
export function parse(command: string, cwd?: string): Flow {
  init();
  const a = JSON.parse(analyze(command, cwd)) as Analysis;
  // The views are plain data; methods keep the API the same as in Rust and Python.
  return Object.assign(a.flow, {
    steps: () => a.steps,
    graph: () => a.graph,
    files: () => a.files,
    changeTargets: () => a.change_targets,
    summary: () => a.summary,
    render: () => a.render,
    mermaid: (direction: Direction = "TD") => withDirection(a.mermaid, direction),
  });
}

/** The chart laid out in `direction`: Mermaid names it in the first line only. */
function withDirection(chart: string, direction: Direction): string {
  if (direction !== "TD" && direction !== "LR") {
    throw new RangeError(`direction must be "TD" or "LR", not ${JSON.stringify(direction)}`);
  }
  const first = "flowchart TD\n"; // the layout the library emits
  if (!chart.startsWith(first)) throw new Error("unexpected first line of the flowchart");
  return `flowchart ${direction}\n${chart.slice(first.length)}`;
}

/** The JSON Schema of the flow and its views. */
export function schema(): Record<string, unknown> {
  init();
  return JSON.parse(rawSchema());
}

/** The version of the Rust core. */
export function version(): string {
  init();
  return rawVersion();
}
