import assert from "node:assert/strict";
import { collageCells, firstEmptyCollageCell } from "../src/lib/storyCollage";

assert.deepEqual(collageCells(2), [
  {x:0,y:0,width:.5,height:1}, {x:.5,y:0,width:.5,height:1},
]);

const three = collageCells(3);
assert.equal(three.length, 3);
assert.deepEqual(three[0], {x:0,y:0,width:.5,height:1});
assert.equal(three[1].x, .5);
assert.equal(three[2].y, .5);

const four = collageCells(4);
assert.equal(four.length, 4);
assert.deepEqual(four.map(({x,y}) => `${x},${y}`), ["0,0", "0.5,0", "0,0.5", "0.5,0.5"]);
assert.equal(firstEmptyCollageCell(["a", null, "c", null]), 1);
assert.equal(firstEmptyCollageCell(["a", "b"]), null);
console.log("story collage: 2/3/4 layouts and ordered empty slots passed");
