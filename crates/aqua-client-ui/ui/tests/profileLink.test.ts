import assert from "node:assert/strict";
import { profileShareUrl, parseProfileLink, looksLikeProfileLink, profileScopeAllowed, profileIdentityMatches, profileRelayKey } from "../src/lib/profileLink.js";
import { parseQr, userQr, qrMatrix } from "../src/lib/qr.js";

const localRelay = "http://192.168.1.42:8317";
const link = await profileShareUrl("Alice_42", localRelay, "1234567890");
assert.ok(link);
assert.ok(link.startsWith("https://aquamarinemessenger.pw/profile.html?u=alice_42#"));
assert.ok(!link.includes("192.168") && !link.includes(encodeURIComponent(localRelay)));
const target = parseProfileLink(link);
assert.ok(target);
assert.equal(target.username, "alice_42");
assert.equal(target.uid, "1234567890");
assert.equal(target.relayKey, await profileRelayKey(localRelay + "/"));
assert.deepEqual(parseQr(link), { kind: "user", server: "", ...target });
assert.ok(qrMatrix(link).length >= 21);
assert.equal(await profileShareUrl("a!", localRelay), null);
assert.equal(await profileShareUrl("alice_42"), null);
assert.equal(await profileShareUrl("alice_42", "https://user:secret@example.com/path?token=private"), null);
assert.equal(await profileShareUrl("alice_42", "https://user:secret@example.com/path?token=private", "1234567890"), "https://aquamarinemessenger.pw/profile.html?u=alice_42#i=1234567890");
assert.ok(await profileScopeAllowed(target, localRelay + "/"));
assert.ok(await profileScopeAllowed(target, "https://different.example")); // only if exact UID matches below
assert.ok(profileIdentityMatches(target, { username: "alice_42", uid: "1234567890" }));
assert.equal(profileIdentityMatches(target, { username: "alice_42", uid: "9999999999" }), false);
assert.equal(profileIdentityMatches(target, { username: "alice_42" }), false);
assert.equal(profileIdentityMatches(target, { username: "other", uid: "1234567890" }), false);
const scoped = parseProfileLink((await profileShareUrl("alice_42", localRelay))!)!;
assert.equal(await profileScopeAllowed(scoped, "https://other.example"), false);
assert.equal(await profileScopeAllowed({ username: "alice_42", server: localRelay }, "https://other.example"), false);
assert.equal(await profileScopeAllowed({ username: "alice_42", server: localRelay }, localRelay + "/"), true);
assert.deepEqual(parseQr(userQr("alice_42", "https://relay.example/a?x=1")), { kind: "user", username: "alice_42", server: "https://relay.example/a?x=1" });
assert.deepEqual(parseQr(userQr("bob")), { kind: "user", username: "bob", server: "" });
for (const bad of [
 "https://aquamarinemessenger.pw/profile.html?u=alice_42",
 "https://aquamarinemessenger.pw/profile.html?u=alice_42&u=bob#i=123",
 "https://aquamarinemessenger.pw/profile.html?u=alice_42#i=123&i=456",
 "https://aquamarinemessenger.pw/profile.html?u=alice_42#r=abc",
 "https://aquamarinemessenger.pw/profile.html?u=alice_42#s=192.168.1.42",
 "https://aquamarinemessenger.pw/profile.html?u=%3Cscript%3E#i=123",
 "http://aquamarinemessenger.pw/profile.html?u=alice_42#i=123",
 "https://aquamarinemessenger.pw:999/profile.html?u=alice_42#i=123",
 "https://aquamarinemessenger.pw.evil.example/profile.html?u=alice_42#i=123",
 "https://aquamarinemessenger.pw/@alice_42#i=123",
]) {
  assert.equal(parseProfileLink(bad), null, bad);
  if (looksLikeProfileLink(bad)) assert.equal(parseQr(bad), null, "Malformed official profile cannot be mistaken for a server URL");
}
console.log("Profile share: privacy, strict grammar/legacy QR, scope and federation UID match passed; sample", link);
