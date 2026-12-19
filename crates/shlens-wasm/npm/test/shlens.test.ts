import { expect, test } from "bun:test";
import { parse, schema, version } from "../dist/index.js";

test("parse returns the flow with its views", () => {
  const flow = parse("cd src && rg -l old_name | xargs sed -i 's/old_name/new_name/g'");
  expect(flow.complete).toBe(true);
  expect(flow.root.type).toBe("and");
  expect(flow.render().startsWith("in src\n")).toBe(true);
  expect(flow.summary()).toBe("search for `old_name`, replace `old_name`");
  const steps = flow.steps();
  expect(steps.map((s) => s.argv[0])).toEqual(["cd", "rg", "sed"]);
  expect(steps[2].condition).toEqual({ kind: "pipe", from: steps[1].id });
  expect(steps[2].op?.category).toBe("edit");
  expect(steps[2].op?.details).toEqual({
    kind: "replace",
    pattern: "old_name",
    replacement: "new_name",
    global: true,
  });
});

test("spans index the JavaScript string", () => {
  const src = 'echo "Grüße 🎉" && rm -rf build && sh -c "ls ö"';
  const steps = parse(src).steps();
  expect(steps.map((s) => s.argv[0])).toEqual(["echo", "rm", "sh", "ls"]);
  for (const step of steps) expect(src.slice(step.span.start, step.span.end)).toBe(step.text);
});

test("wrappers are structured", () => {
  const step = parse("sudo timeout 30 mytool status > out.txt").steps()[0];
  expect(step.wrappers.map((w) => [w.name, w.note])).toEqual([
    ["sudo", "as root"],
    ["timeout", "for at most 30 seconds"],
  ]);
  expect(step.phrase).toBe("run `mytool status`, save to out.txt, as root, for at most 30 seconds");
});

test("files and graph resolve against cwd", () => {
  const flow = parse("echo x > a.txt && sort a.txt > b.txt && rm a.txt", "/repo");
  expect(flow.files()).toEqual({
    read: ["/repo/a.txt"],
    written: ["/repo/a.txt", "/repo/b.txt"],
    deleted: ["/repo/a.txt"],
    deleted_matching: [],
  });
  expect(flow.graph().edges.map((e) => [e.kind, e.label])).toEqual([["file", "/repo/a.txt"]]);
  expect(flow.changeTargets().map((t) => [t.step_id, t.target.kind])).toEqual([
    [flow.steps()[0].id, "path"],
    [flow.steps()[1].id, "path"],
    [flow.steps()[2].id, "path"],
  ]);
});

test("entries deleted inside a folder", () => {
  const flow = parse("find out -name '*.png' -mtime +7 -delete", "/repo");
  expect(flow.files()).toEqual({
    read: [],
    written: [],
    deleted: [],
    deleted_matching: [
      {
        path: "out",
        resolved: "/repo/out",
        dynamic: false,
        patterns: ["*.png"],
        file_type: null,
        recursive: true,
        conditions: ["modified more than 7 days ago"],
      },
    ],
  });
  expect(flow.steps()[0].op?.outputs[0]?.kind).toBe("matching");
});

test("incomplete input", () => {
  const flow = parse('grep -rn foo src && echo "unfinished');
  expect(flow.complete).toBe(false);
  expect(flow.steps()[0].phrase).toBe("search src for `foo`");
});

test("deep input is cut off", () => {
  const n = 3000;
  for (const command of [
    Array.from({ length: n }, (_, i) => `c${i}`).join(" && "),
    `echo ${"$(a; echo ".repeat(n)}x${")".repeat(n)}`,
    `${"if a; then b; ".repeat(n)}x${"; fi".repeat(n)}`,
    `${"( a | ".repeat(n)}x${" )".repeat(n)}`,
  ]) {
    const flow = parse(command);
    expect(flow.complete).toBe(false);
    expect(flow.steps().some((step) => step.opaque)).toBe(true);
    expect(flow.render().length).toBeGreaterThan(0);
  }
});

test("mermaid direction", () => {
  const flow = parse("cat a.txt | wc -l && echo done");
  const down = flow.mermaid();
  const right = flow.mermaid("LR");
  expect(down.split("\n")[0]).toBe("flowchart TD");
  expect(right.split("\n")[0]).toBe("flowchart LR");
  expect(right.split("\n").slice(1)).toEqual(down.split("\n").slice(1));
  expect(flow.mermaid("TD")).toBe(down);
});

test("mermaid flowchart", () => {
  const chart = parse("cat a.txt | wc -l && echo 'done | \"ok\"'").mermaid();
  expect(chart.split("\n")).toEqual([
    "flowchart TD",
    '    s1["read a.txt"]',
    '    s2["count lines"]',
    '    s3["print #96;done #124; #quot;ok#quot;#96;"]',
    "    s1 ==> s2",
    '    s2 -->|"then"| s3',
    "",
  ]);
  expect(parse("for f in a b; do").mermaid()).toContain("(incomplete)");
});

test("schema and version", () => {
  expect(Object.keys(schema().$defs as object)).toContain("Flow");
  expect(version()).toMatch(/^\d+\.\d+\.\d+/);
});
