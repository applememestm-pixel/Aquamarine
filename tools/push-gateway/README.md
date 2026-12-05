# Aquamarine FCM gateway

The relay sends an authenticated `POST /v1/wake` to this gateway. The
gateway sends only the fixed wake data to Firebase. It needs Google
Application Default Credentials authorized to send FCM messages for
`AQUA_FCM_PROJECT`.

Install `requirements.txt` and run `python3 gateway.py` with
`AQUA_FCM_PROJECT` and `AQUA_PUSH_GATEWAY_KEYS` set. The latter is a
space-separated list of bearer keys for the relays. Serve the listener
(default `127.0.0.1:8974`) through an HTTPS reverse proxy. Set
`AQUA_PUSH_GATEWAY` to its HTTPS URL and `AQUA_PUSH_GATEWAY_KEY` to
the corresponding bearer key on each relay.

## Android build and relay

Register `app.aquamarine.messenger` in the same Firebase project. For a
local build, place its `google-services.json` in
`crates/aqua-client-ui/gen/android/app/` before running the Android patch
script. For GitHub releases, set `AQUA_FIREBASE_ANDROID_JSON` to that JSON
in Actions secrets. Keep the gateway's service-account credentials on
the gateway host.

The relay must include the push inbox endpoint. Once the client
registers a Firebase token and the relay confirms support for push
previews, the Android client stops its persistent connection service.
The gateway only receives a device token and sends a wake signal.
The client obtains the encrypted inbox from its own relay on demand.
