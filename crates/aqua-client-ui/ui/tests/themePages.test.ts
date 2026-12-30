import assert from "node:assert/strict";
import { paginateThemeOptions, THEME_CARDS_PER_PAGE } from "../src/lib/themePages";

const options = Array.from({ length: 30 }, (_, i) => `theme-${i}`);
const pages = paginateThemeOptions(options);
assert.equal(THEME_CARDS_PER_PAGE, 6);
assert.equal(pages.length, 5);
assert.ok(pages.every((page) => page.length === 6));
assert.deepEqual(pages.flat(), options);
assert.deepEqual(paginateThemeOptions([]), []);
console.log("theme pages: 5 full 3x2 pages, order preserved");
