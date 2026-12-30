import assert from "node:assert/strict";
import { formatMediaTime, seekTargetOnRing } from "../src/lib/videoSeek.js";

for (const duration of [28.4, 10.1]) {
  for (const [x, y, expected] of [[120, 0, 0], [240, 120, duration / 4], [120, 240, duration / 2], [0, 120, duration * 3 / 4]] as const) {
    const target = seekTargetOnRing(x, y, 0, 0, 240, 240, duration);
    assert.ok(target !== null);
    assert.ok(Math.abs(target - expected) < 1e-9);
  }
  assert.equal(seekTargetOnRing(120, 0, 0, 0, 240, 240, duration), 0);
}

assert.equal(seekTargetOnRing(10, 10, 0, 0, 0, 10, 10), null);
assert.equal(seekTargetOnRing(10, 10, 0, 0, 10, 10, 0), null);
assert.equal(seekTargetOnRing(120, 120, 0, 0, 240, 240, 10), null);
assert.equal(formatMediaTime(0), "0:00");
assert.equal(formatMediaTime(28.4), "0:28");
assert.equal(formatMediaTime(70), "1:10");
console.log("video seek ring: two durations, clockwise quarter points, start, invalid bounds passed");
