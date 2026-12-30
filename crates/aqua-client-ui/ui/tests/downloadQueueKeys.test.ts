import assert from "node:assert/strict";
import { pendingAccountKey, pendingEntryKey, backgroundQueueDecision } from "../src/lib/downloadQueueKeys.js";

const alice = pendingAccountKey("https://relay.example", "alice");
const bob = pendingAccountKey("https://relay.example", "bob");
const otherRelay = pendingAccountKey("https://other.example", "alice");
assert.ok(alice);
assert.notEqual(alice, bob);
assert.notEqual(alice, otherRelay);
assert.equal(pendingAccountKey("https://relay.example", null), "");
assert.equal(pendingEntryKey(alice, "chat-1"), pendingEntryKey(alice, "chat-1"));
assert.notEqual(pendingEntryKey(alice, "chat-1"), pendingEntryKey(bob, "chat-1"));
console.log("download queue keys: account and relay isolation passed");

// Incoming media in unopened chat, then foreground takes over and closes it.
assert.equal(backgroundQueueDecision(alice, alice, "chat-1", "chat-2", true), "run");
assert.equal(backgroundQueueDecision(alice, alice, "chat-1", "chat-1", true), "retain");
assert.equal(backgroundQueueDecision(alice, alice, "chat-1", null, true), "run");
assert.equal(backgroundQueueDecision(alice, bob, "chat-1", null, true), "retain");
assert.equal(backgroundQueueDecision(alice, alice, "chat-1", null, false), "retain");
