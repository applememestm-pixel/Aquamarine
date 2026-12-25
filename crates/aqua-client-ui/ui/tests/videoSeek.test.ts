import assert from "node:assert/strict";
import { formatMediaTime, seekTargetAt } from "../src/lib/videoSeek.js";

for (const duration of [28.4, 10.1]) {
  const video = { currentTime: 0 };
  for (const [x, expected] of [[40, 0], [140, duration / 2], [240, duration]] as const) {
    const target = seekTargetAt(x, 40, 200, duration);
    assert.ok(target !== null);
    video.currentTime = target;
    assert.equal(video.currentTime, expected);
  }
  assert.equal(seekTargetAt(-20, 40, 200, duration), 0);
  assert.equal(seekTargetAt(400, 40, 200, duration), duration);
}

assert.equal(seekTargetAt(10, 0, 0, 10), null);
assert.equal(seekTargetAt(10, 0, 10, 0), null);
assert.equal(formatMediaTime(0), "0:00");
assert.equal(formatMediaTime(28.4), "0:28");
assert.equal(formatMediaTime(70), "1:10");
console.log("video seek targets: 2 durations, start/middle/end/clamp/repeat passed");
