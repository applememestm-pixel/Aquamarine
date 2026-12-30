import assert from "node:assert/strict";
import { appendCapturedPhoto, resolveCapturePaths } from "../src/lib/captureSeries.js";

let paths: string[] = [];
for (const path of ["frame-a.jpg", "frame-b.jpg", "frame-c.jpg", "frame-d.jpg"]) {
  const result = appendCapturedPhoto(paths, path, 4);
  paths = result.paths;
  assert.equal(result.complete, paths.length === 4);
}
assert.deepEqual(paths, ["frame-a.jpg", "frame-b.jpg", "frame-c.jpg", "frame-d.jpg"]);
assert.deepEqual(resolveCapturePaths(paths[0], paths), paths);

const full = appendCapturedPhoto(paths, "ignored.jpg", 4);
assert.deepEqual(full.paths, paths, "extra captures must not exceed the selected limit");
assert.equal(full.complete, true);
assert.deepEqual(resolveCapturePaths("single.jpg", []), ["single.jpg"]);
assert.deepEqual(resolveCapturePaths(null, paths), [], "cancel must discard the session result");
console.log("capture series: order, limit, single capture and cancel passed");
