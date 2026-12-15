# Jcode Mobile

A native mobile client for Jcode, built in Rust with GPUI. Follow coding sessions, send messages, and work with your agents from your phone. Android support is being implemented using the same GPUI application, not a separate widget UI.

The GPUI app also runs in a phone-sized desktop window for development. Both mobile clients connect to a Jcode backend rather than running the coding agent locally on the phone.

**Try it:** join the public TestFlight beta at https://testflight.apple.com/join/ZHSYwcyf (needs a Jcode account).

**Release notes:** [attach notes to each TestFlight build and announce them on Discord](docs/RELEASE_NOTES.md).

> **Status:** Active development. Platform tooling, account setup, and iOS signing are not yet a one-command onboarding experience.

## What's here

- Chat transcripts with Markdown rendering and tool-call summaries.
- Photos and videos from **+ → Photos & Videos**. On iOS, **Video File** also opens Files. Choose MP4, MOV or WebM clips up to 16 MiB each and a model that accepts video. Computer-synced chats allow 1 MiB total across up to four attachments and require a compatible live computer and sync service.
- On startup, session tabs include live sessions reported by your linked computers and non-archived cloud chats active in the past 24 hours, including chats started on mobile. Background tabs load their conversations when selected. Older chats remain available in the sidebar.
- Model and provider selection.
- Cloud account and SSH connection support, plus paired-server connections.
  Cloud inference uses the shared serverless runtime through a workspace relay.
  See [the runtime boundary and rollout requirements](docs/CLOUD_RUNTIME.md).
- Mobile session synchronization and continuation.
- iOS integrations for notifications, sharing, deep links, and extensions.
- A desktop preview for iterating on the mobile interface.

Some capabilities require a configured account, a compatible Jcode server, or platform-specific provisioning. See the focused guides below for setup details and limitations.

Startup uses the signed-in account's live catalogs, not cached sidebar entries. It resumes the newest eligible cloud chat, or opens a fresh chat if there isn't one. Local computers must have mobile sync enabled and be reporting live presence. To include live sessions older than the sync service's normal 500-row history window, the `subscription-api` Worker must support `include_live=1` (backend commit `daa63e1`). Older Workers still return the normal list.

## Development

### Requirements

- A Rust toolchain with Rust 2024 edition support.
- The native build dependencies required by the pinned GPUI fork for your platform.
- `justrust` for the development commands and helper scripts below.
- A graphical desktop session for the preview. The touch-preview helper specifically requires Linux and an existing Wayland session.

Dependencies on GPUI and the Jcode SDK are pinned in the Cargo manifests. A separate GPUI checkout is optional for the pinned-dependency workflows below.

### Desktop preview

```sh
git clone https://github.com/1jehuang/jcode-mobile.git
cd jcode-mobile
justrust run
```

The desktop app opens a phone-sized window and can connect to a real backend. Launching it is not an offline test.

For the native Wayland touch-preview workflow using pinned dependencies:

```sh
GPUI_LOCAL=0 ./scripts/touch-preview.sh
```

The helper defaults to a local `~/gpui` checkout when `GPUI_LOCAL=0` is omitted. See [Touch preview](docs/TOUCH_PREVIEW.md) for configuration and input limitations.

### Checks and tests

```sh
justrust check
justrust test -p jcode-mobile-core
GPUI_LOCAL=0 ./scripts/mobile-fuzz.sh
```

The mobile fuzz launcher runs the app's widget tests headlessly and serially rather than launching the application. Its dependency resolution is offline, so the required dependencies must already be cached.

To exercise the theme, motion, and text-scale matrix:

```sh
GPUI_LOCAL=0 ./scripts/mobile-fuzz.sh --matrix
```

See [Mobile fuzzing](docs/MOBILE_FUZZING.md) for replay controls, environment requirements, and coverage limits.

### iPhone builds

`scripts/ios-bundle.sh` builds and packages an iPhone app into `target/ios/JcodeMobile.ipa`.

This is a specialized workflow, not a standalone bootstrap script. It expects Apple SDK and cross-compilation tooling on Linux, or Xcode tooling on macOS. Device installation also needs signing and provisioning configuration. The Linux path currently selects Rust `1.98.1` and expects an SDK under `~/.swiftpm/swift-sdks/darwin.artifactbundle`.

```sh
CARGO=justrust ./scripts/ios-bundle.sh
```

For simulator packaging, the script supports `SIM=1`. The device development helper, `scripts/ios-dev.sh`, additionally expects a local `~/gpui` checkout, `xtool`, and `pymobiledevice3`.

For the managed Linux VM, see [Cloud iOS builds](docs/CLOUD_IOS_BUILD.md). The isolated cloud runner builds and signs an IPA without uploading another TestFlight release.

### Android builds and emulators

Android is being rebuilt around the same GPUI application used by iOS, with a new Android platform backend in the shared GPUI fork. The separate Java widget interface and its JNI session adapter have been withdrawn. Earlier Java-shell test results are not validation of the replacement GPUI application.

The Android SDK, NDK, JDK, and API 30/35 emulator images remain installed for development. Release readiness and publication require fresh validation of the actual shared GPUI application.

## Repository layout

| Path | Purpose |
| --- | --- |
| `src/` | GPUI application, mobile interface, and platform integration |
| `crates/jcode-mobile-core/` | UI-independent connection, account, session, and synchronization logic |
| `assets/` | Bundled fonts and icons |
| `ios-res/` | iOS resources and privacy manifest |
| `ios-ext/` | iOS extension sources |
| `android/` | Android native application packaging and platform services |
| `scripts/` | Preview, testing, packaging, and device tooling |
| `docs/` | Focused development and integration guides |
| `appstore/` | App Store assets and metadata |

## Further reading

- [Cloud machine and GitHub access](docs/CLOUD_MACHINE.md)
- [Touch preview](docs/TOUCH_PREVIEW.md)
- [Mobile fuzzing](docs/MOBILE_FUZZING.md)
- [Synced continuation](docs/SYNCED_CONTINUATION.md)
- [Push notifications](docs/PUSH.md)
- [iOS extensions](docs/IOS_EXTENSIONS.md)
- [Connection latency](docs/CONNECTION_LATENCY.md)

## Contributing

Small, focused changes are welcome. Include reproduction steps for bugs, describe any backend or device prerequisites, and run the relevant checks before submitting a pull request. Never commit account tokens, SSH private keys, signing credentials, or provisioning secrets.

## Fork notes (xenking/jcode-mobile, keep at end for clean upstream merges)

- Upstream: `1jehuang/jcode-mobile` (remote `upstream`). Jcode crates (`jcode-sdk`, `jcode-harness-api`, `jcode-voice`) are pinned to `xenking/jcode` (Harness API 1.25) instead of `1jehuang/jcode`; bump the `rev` in `Cargo.toml` and `crates/jcode-mobile-core/Cargo.toml` together and refresh `Cargo.lock`.
- Direct connection: pair with your own daemon's Harness gateway over HTTPS (Tailscale Serve), without a Jcode Cloud account. See [Direct connection](docs/DIRECT_CONNECTION.md) for owner steps, failure messages and the compatibility table. Code: `crates/jcode-mobile-core/src/direct.rs`, `src/app/ask_card.rs`, `Endpoint::Cloud` branch in `connection.rs`.
- Ask and approval cards (`AskRequest`): the fork's daemon never answers for the user, so the app renders the card and sends `AnswerAsk`.
- Live probe against a private daemon: `JCODE_PROBE_ORIGIN=... JCODE_PROBE_CODE=... cargo run -p jcode-mobile-core --example direct_probe`.
- macOS builds: `scripts/android-build.sh` picks the NDK's `darwin-x86_64` toolchain (Rosetta on Apple silicon) and needs bash 4+ (`brew install bash`) and JDK 17 (`javac --release 8`).
- UI audit (Android): chrome glyphs are vector icons (`src/icons.rs`, `assets/icons`), never text glyphs, because phones without a matching fallback font drew empty boxes. Truncated labels need a definite width (`.w_full()` or `.flex_1()`) for GPUI's ellipsis to apply. The start screen is one scroll surface. Voice for direct pairings goes through the daemon's `transcribe_audio` (`src/voice_stream.rs`, `Recording::start_direct`).
- Device test (one command): `tests/device/run.sh` boots the `jm-tall` AVD headless (or uses an attached device / `ANDROID_SERIAL`), builds and installs a **debug** APK (it carries a test hook that release builds do not: `src/app/e2e.rs`, enabled only by the `jcode_e2e` intent extra), starts a private daemon (own `JCODE_HOME`, socket and gateway port, stub model and transcription backends, seeded sessions incl. one with a >16 MiB history, `JCODE_TEST_SESSION=1`; nothing of your real setup) and runs `tests/device/driver.py`: pair, list, open small and large session (history must load), send/stream/stop, ask-card answer, voice with microphone audio injected into the emulator (stub backend), reconnect after a daemon restart. Assertions are on app state read from the device; a failure saves a screenshot and the state JSON in `tests/device/artifacts/`. Needs `jcode` >= the pinned version on PATH (or `JCODE_BIN`), the Android SDK + emulator, python3; the voice step bootstraps a small venv (`tests/device/.venv`) for the emulator's gRPC audio API and is skipped on a physical device. About 3-5 minutes once built.
- Session open: the daemon sends a session's whole history as one WebSocket message (about 19 MB for a 600-message session). The SDK's default 16 MiB frame limit dropped that connection silently and the app reconnected forever; the pinned `jcode-sdk` raises the limit (xenking/jcode `8252d68f5`), and `Connection` now fails visibly after three connections that die before delivering history. The UI shows "Loading conversation…" until history arrives.
