/**
 * Builds the npm package:
 *   1. the Rust crate `shlens-wasm` for wasm32-unknown-unknown
 *   2. wasm-bindgen (--target web) and wasm-opt into src/wasm/ (git-ignored)
 *   3. the wasm bytes as a base64 module (sync init everywhere: Node, Bun, Deno, browsers)
 *   4. src/types.ts from the Rust JSON Schema (committed; `--check-types` fails when stale)
 *   5. tsc into dist/
 *
 * Needs: rustup target wasm32-unknown-unknown, clang with the wasm32 backend,
 * wasm-bindgen-cli matching the crate's wasm-bindgen version (wasm-opt comes from npm).
 */
import { $ } from "bun";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { compile, type JSONSchema } from "json-schema-to-typescript";

const npmDir = resolve(import.meta.dir, "..");
const crateDir = resolve(npmDir, "..");
const root = resolve(crateDir, "../..");
const wasmOut = join(npmDir, "src", "wasm");
const typesPath = join(npmDir, "src", "types.ts");
const checkTypesOnly = process.argv.includes("--check-types");

/** tree-sitter's minimal libc headers for wasm32 (shipped by the tree-sitter-language crate). */
async function wasmHeaders(): Promise<string> {
  const meta = JSON.parse(await $`cargo metadata --format-version 1`.cwd(root).quiet().text());
  const pkg = meta.packages.find((p: { name: string }) => p.name === "tree-sitter-language");
  if (!pkg) throw new Error("tree-sitter-language not in the dependency graph");
  return join(dirname(pkg.manifest_path), "wasm", "include");
}

async function buildWasm(): Promise<string> {
  const headers = await wasmHeaders();
  const shim = join(crateDir, "csrc", "shim.h");
  await $`cargo build -p shlens-wasm --target wasm32-unknown-unknown --release`
    .cwd(root)
    .env({ ...process.env, CFLAGS_wasm32_unknown_unknown: `-I${headers} -include ${shim}` });
  const wasm = join(root, "target", "wasm32-unknown-unknown", "release", "shlens_wasm.wasm");
  rmSync(wasmOut, { recursive: true, force: true });
  mkdirSync(wasmOut, { recursive: true });
  // The wasm is embedded (bytes.js): no default `new URL("…_bg.wasm", import.meta.url)`,
  // which bundlers (Turbopack, webpack) try to resolve and fail on, as the file isn't shipped.
  await $`wasm-bindgen --target web --omit-default-module-path --out-dir ${wasmOut} ${wasm}`;
  const bg = join(wasmOut, "shlens_wasm_bg.wasm");
  // wasm-opt from the `binaryen` dev dependency (no system install needed).
  const wasmOpt = join(npmDir, "node_modules", ".bin", "wasm-opt");
  await $`${wasmOpt} -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-reference-types --enable-multivalue ${bg} -o ${bg}`;
  const b64 = readFileSync(bg).toString("base64");
  writeFileSync(join(wasmOut, "bytes.js"), `export const wasmBase64 = "${b64}";\n`);
  writeFileSync(join(wasmOut, "bytes.d.ts"), "export declare const wasmBase64: string;\n");
  rmSync(bg);
  return wasm;
}

/** Rewrite schemars shapes that json-schema-to-typescript handles badly. */
function normalize(node: unknown): unknown {
  if (Array.isArray(node)) return node.map(normalize);
  if (!node || typeof node !== "object") return node;
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(node)) {
    if (k === "format" || k === "minimum") continue;
    out[k] = normalize(v);
  }
  const variants = out.oneOf as Record<string, unknown>[] | undefined;
  if (variants?.every((v) => v.type === "string" && ("const" in v || "enum" in v))) {
    const values = variants.flatMap((v) => ("const" in v ? [v.const] : (v.enum as unknown[])));
    const docs = variants.flatMap((v) =>
      v.description ? ("const" in v ? [v.const] : (v.enum as unknown[])).map((x) => `- \`${x}\`: ${v.description}`) : [],
    );
    delete out.oneOf;
    out.type = "string";
    out.enum = values;
    if (docs.length) out.description = [out.description, ...docs].filter(Boolean).join("\n");
  }
  if ("$ref" in out && "properties" in out) {
    out.allOf = [{ $ref: out.$ref }];
    delete out.$ref;
  }
  return out;
}

async function generateTypes(): Promise<string> {
  const raw = await $`cargo run -q -p shlens-cli -- schema`.cwd(root).quiet().text();
  const schema = normalize(JSON.parse(raw)) as JSONSchema;
  schema.title = "Analysis";
  const ts = await compile(schema, "Analysis", {
    bannerComment:
      "/** Types of the shlens flow (generated from the Rust JSON Schema by scripts/build.ts: do not edit). */",
    additionalProperties: false,
    unreachableDefinitions: true,
    format: true,
    style: { printWidth: 100 },
  });
  return ts;
}

/** package.json follows the workspace version in Cargo.toml. */
function checkVersion(): void {
  const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
  const cargoVersion = /\[workspace\.package\][^[]*?\nversion = "([^"]+)"/s.exec(cargo)?.[1];
  const pkg = JSON.parse(readFileSync(join(npmDir, "package.json"), "utf8"));
  if (pkg.version !== cargoVersion) {
    console.error(`package.json version ${pkg.version} != Cargo.toml ${cargoVersion}`);
    process.exit(1);
  }
}

checkVersion();
const types = await generateTypes();
if (checkTypesOnly) {
  const old = existsSync(typesPath) ? readFileSync(typesPath, "utf8") : "";
  if (old !== types) {
    console.error("src/types.ts is out of date: run `bun run build`");
    process.exit(1);
  }
  process.exit(0);
}
writeFileSync(typesPath, types);
await buildWasm();
rmSync(join(npmDir, "dist"), { recursive: true, force: true });
await $`bunx tsc -p tsconfig.json`.cwd(npmDir);
cpSync(wasmOut, join(npmDir, "dist", "wasm"), { recursive: true });
cpSync(join(root, "LICENSE"), join(npmDir, "LICENSE"));
console.log("built dist/");
