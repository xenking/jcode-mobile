# Direct connection to your own Jcode daemon (Tailscale)

Fork feature (`xenking/jcode-mobile`). The upstream app only reaches a daemon through a Jcode Cloud
account. This path pairs the phone with your own Mac's Harness gateway over HTTPS and needs no
account, relay or SSH hop. Traffic goes phone → tailnet → `tailscale serve` (TLS) → loopback gateway
→ daemon.

## What the phone connects to

An HTTPS origin, for example `https://my-mac.tailnet-name.ts.net:8443`, served by `tailscale serve`.
The Rust client (`jcode-sdk`, `pair_harness` and `connect_paired_harness`) accepts only an HTTPS
origin, or `http://` to a literal loopback address. A plain `http://100.x.y.z:port` tailnet address
is refused by design, so there is no Android cleartext question: the app never speaks cleartext
HTTP, and Android's network-security rules do not apply to its native sockets anyway.

The gateway only enables the Harness route on a loopback listener, so `tailscale serve` (or any
local TLS terminator) in front of it is required, not optional. Phone-scope tokens from the older
`jcode pair` QR flow cannot authorize the Harness route.

Android has no root store the Rust TLS stack can read, so the app bundles the Mozilla roots
(`crates/jcode-mobile-core/Cargo.toml`, Android-only feature unification). Tailscale certificates
are Let's Encrypt, which they cover.

## Owner steps on the Mac

1. In the daemon's `config.toml` (the `JCODE_HOME` of the daemon you want to control):

   ```toml
   [gateway]
   enabled = true
   bind_addr = "127.0.0.1"
   port = 7643                    # any free loopback port
   harness_enabled = true
   max_harness_connections = 16   # one WebSocket per open tab; 16 is the default
   ```

   Restart that daemon. `curl http://127.0.0.1:7643/health` must show `"harness_v1":true`.
2. `tailscale serve status`, then add one unused HTTPS port without touching existing mappings:
   `tailscale serve --bg --https=8443 http://127.0.0.1:7643`.
   Remove it later with `tailscale serve --https=8443 off`.
3. `jcode pair --harness` (same `JCODE_HOME`). It prints a code valid for 5 minutes, usable once.
   Treat it as a credential.
4. Revoke a phone: `jcode pair --list`, then `jcode pair --revoke <device-id>`. A revoked phone stops
   at once with "The gateway no longer accepts this device's token".

## On the phone

1. Tailscale Android app connected to the same tailnet.
2. Open Jcode. On the sign-in screen tap **Connect to your own computer (Tailscale)**.
3. Address: `my-mac.tailnet-name.ts.net:8443` (the `https://` prefix is optional). Code: the one from
   step 3. Tap **Pair this phone**.
4. The token is stored like a cloud login (Android Keystore, iOS Keychain). **Sign out** in Settings
   forgets it. Cloud-only features (cloud machine, synced sessions, git panel over cloud SSH, account
   deletion, push) are off for a direct pairing.

## Failure messages

| Message | Meaning |
| --- | --- |
| The gateway's name did not resolve | Tailscale is off on the phone, or the name is wrong. Retries. |
| The gateway refused the connection / did not answer | Nothing listens on that serve port, or the Mac sleeps. Retries. |
| The secure connection to the gateway failed | Wrong name for the certificate, or HTTPS serve is not on. Stops. |
| The gateway no longer accepts this device's token | Revoked. Pair again. Stops. |
| This address does not serve a Harness gateway | Wrong port. Stops. |
| The gateway rejected the Harness connection | Usually the connection limit (`max_harness_connections`). Retries. |

## Compatibility with the fork's daemon (jcode `be5c7bf87`, Harness API 1.26)

Upstream app pin: jcode `4caa8b4` (API 1.11). Now pinned to `xenking/jcode` `be5c7bf87`.

| Feature | App expectation | Fork reality | Status |
| --- | --- | --- | --- |
| Connection | Cloud account over SSH; legacy `ws://host/ws` code unused by the UI | `/harness/v1` WebSocket, HTTPS or loopback origin, `[gateway]` loopback bind | Missing in app; added (direct pairing) |
| Pairing | `POST /pair` without scope (phone token) | Needs `scope: "harness"`, 32-hex one-use code from `jcode pair --harness`, 10 attempts/min | Added; legacy phone flow cannot authorize Harness |
| Token storage | Account store | Bearer token, revocable per device | Works (same secure store) |
| SDK build | API 1.11 types | API 1.25 types (new fields and error kinds) | Broken at compile time; fixed |
| Session list / create / reopen | `ListSessions`, `CreateSession`, `AttachSession`, history | Same; new session is listed at once; history on reattach | Works |
| Streaming | text, reasoning, tools events | Same | Works (first text about 50 ms on loopback) |
| Stop | `Cancel` and `TurnStopped` | Acknowledged within about 100 ms | Works |
| Queued prompts | Prompt typed during a turn goes as a soft interrupt | Soft interrupt still queues and then runs as its own turn. New `QueuePrompt` family unused | Works; edit and reorder queue missing in app |
| Ask cards | Not handled | `AskRequest` is sent to the client; no auto-answer, so the turn parks until answered | Was broken (session stuck); card added: choices, multi-select, typed "Other", skip, decline; replayed after reconnect |
| MCP approvals | Not handled | Same `AskRequest`, kind `mcp_approval`, options "Allow once / Deny / Always allow this tool / ...". The daemon refuses after 30 s without a client | Card handles it (one tap); not run against a real MCP server |
| Model picker / catalog | Routes from `RuntimeInfo`, `route_spec` for `SetModel` | Catalog pushed after attach (50 models, 67 routes in the test); new route fields (`account`, `icon`, `speed_options`, `reasoning_efforts`, `usage`) | Works for the tested route; new fields unused; other providers' route specs not run live |
| Usage and limits | Not shown | `UsageLimit`, `RequestUsage`, speed and routing events | Missing in app |
| Voice | Cloud Nari relay (needs a Jcode account) | `TranscribeAudio` request (capability `transcribe_v1`, API 1.26): audio goes to the daemon, which transcribes with its own `[dictation]` backend and keys | Works with a daemon that advertises the capability; older daemon: plain "needs a newer jcode" message. Tap-to-record mic button added (the pull gesture has no rubber band on Android) |
| Notifications / push | APNs through Jcode Cloud (iOS) | No cloud in a direct pairing | Not available directly; Android turn notifications are local |
| Cloud-only panels | Account API | n/a | Off for direct pairing |
| Connection limit | n/a | One WebSocket per tab, default 16, 503 beyond | Message shown after retries |
| `desktop_state_v1` | Not used | Desktop only | n/a |

Exercised against a private daemon built from `13fced43c`, with the app's own `Connection` and
`SessionState` (`crates/jcode-mobile-core/examples/direct_probe.rs`), over loopback and over HTTPS to
this Mac's MagicDNS name, and in the app on an Android 36 emulator. Not exercised: a physical phone,
a real model provider, a real MCP server.

## Voice

The mic button in the composer records a voice message, sends it over the Harness connection to your
computer's jcode (`transcribe_audio`), and puts the transcript in the composer for you to review. It is
never sent automatically. The computer needs a jcode that advertises `transcribe_v1` and a transcription
backend in `[dictation]` of its `config.toml` (a key for the selected backend, or `backend = "subscription"`
with a signed-in Jcode account). Keys never leave the computer. Android asks for the microphone permission
the first time. An older daemon, or a missing backend key, produces a plain message saying so.

## Opening sessions

- A session's whole history comes back as one message (about 19 MB for a 600-message session with big tool output). The paired client accepts messages up to 256 MiB and waits up to 5 minutes for a history reply (xenking/jcode `8252d68f5`, `edae83ad7`); before that, any session over 16 MiB dropped the connection on every open and the app reconnected forever behind a blank start screen.
- While history is loading the session shows "Loading conversation…". A connection that drops three times before delivering history ends in "This conversation could not be loaded…" with tap-to-retry.
- A session whose working folder has been deleted on the computer cannot be resumed (the daemon refuses with `unknown_session`). It is about one in five of recent sessions on a busy machine. The app now says so at once: "This session's folder no longer exists on your computer: <path>".
- A daemon restart (or `tailscale serve` with no backend for a few seconds) is a transient failure once the link has worked; before the first success a wrong address stays fatal.
- Not done: bounded history for phones. The daemon only sends a recent window to `jcode-desktop-*` clients (`history_base`); a mobile client gets everything, so a 20 MB session costs 20 MB and about 170 MB of app memory per open. Allowing `jcode-android`/`jcode-ios` clients the same window, or paging with `GetHistoryPage`, is the next improvement.
