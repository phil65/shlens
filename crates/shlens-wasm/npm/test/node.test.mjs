// The package under plain Node (no Bun): ESM import, sync init from the embedded bytes.
import assert from "node:assert/strict";
import { test } from "node:test";
import { parse } from "../dist/index.js";

test("parse under node", () => {
  const flow = parse("jq '.items[].name' data.json");
  assert.equal(flow.steps()[0].phrase, "query JSON in data.json: `.items[].name`");
});
