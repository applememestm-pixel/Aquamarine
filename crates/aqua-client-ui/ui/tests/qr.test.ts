import assert from "node:assert/strict";
import { parseQr, qrMatrix, userQr } from "../src/lib/qr.js";

const payload = userQr("alice_42", "https://relay.example/a?x=1");
assert.deepEqual(parseQr(payload), { kind: "user", username: "alice_42", server: "https://relay.example/a?x=1" });
assert.deepEqual(parseQr(userQr("bob")), { kind: "user", username: "bob", server: "" });
const matrix = qrMatrix(payload, "Q");
assert.ok(matrix.length >= 21);
assert.ok(matrix.every((row) => row.length === matrix.length));
assert.ok(matrix.some((row) => row.some(Boolean)));
assert.equal(parseQr("aqua:@a!"), null);
console.log("QR profile: encoded URL payload round-trip and matrix passed");
