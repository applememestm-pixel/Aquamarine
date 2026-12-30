import assert from "node:assert/strict";
import { nextCirclePlayback } from "../src/lib/circlePlayback";

const a = {}, b = {};
assert.deepEqual(nextCirclePlayback(undefined, a, true, false), {previous:undefined, active:a, play:true, reset:false});
assert.deepEqual(nextCirclePlayback(a, a, false, false), {previous:a, active:undefined, play:false, reset:false}, "tap pauses current note");
assert.deepEqual(nextCirclePlayback(a, a, true, false), {previous:undefined, active:a, play:true, reset:false}, "tap resumes without rewinding");
assert.deepEqual(nextCirclePlayback(a, b, false, false), {previous:a, active:b, play:true, reset:false}, "starting another note replaces active one");
assert.equal(nextCirclePlayback(a, a, true, true).reset, true, "replay after end starts at zero");
console.log("circle playback: explicit play/pause/resume, single active note and end reset passed");
