import assert from "node:assert/strict";
import {rtcAvailable} from "../src/lib/rtcAvailable";
assert.equal(rtcAvailable({}),false);
assert.equal(rtcAvailable({RTCPeerConnection:null}),false);
assert.equal(rtcAvailable({RTCPeerConnection:{}}),false);
assert.equal(rtcAvailable({RTCPeerConnection:class FakePeer{}}),true);
console.log("WebRTC capability feature detection: absent and supported engines PASS");
