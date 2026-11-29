# PitComms

Open source race engineer for EA SPORTS F1 25 and F1 26 (the F1 25 2026 Season Pack). It reads the game's UDP telemetry, makes pit, strategy, brake bias and lap calls by rules, speaks them over a radio-style voice, and uses an AI provider of your choice for the chat box and for answering you.

Written in Rust with egui. One exe, no Electron, no runtime to install. Windows is the target.

## Build (VS Code on Windows)

1. Install Rust from https://rustup.rs and choose the default MSVC toolchain. It needs the Visual Studio Build Tools with the "Desktop development with C++" workload.
2. Open this folder in VS Code and accept the recommended extensions (rust-analyzer).
3. Press Ctrl+Shift+B to build, or run `cargo build --release`. The exe is `target\release\pitcomms.exe`.
4. `cargo test` runs the logic tests.

The code has not been compiled against the real crates yet (see Status). If the build prints errors, paste them back and they get fixed in place.

## Game settings

Settings, Telemetry Settings in the game:

| Setting            | Value                                  |
| ------------------ | -------------------------------------- |
| UDP Telemetry      | On                                     |
| UDP Broadcast Mode | Off                                    |
| UDP IP Address     | 127.0.0.1 (console: the PC's local IP) |
| UDP Port           | 20777                                  |
| UDP Send Rate      | 20 Hz or 60 Hz                         |
| UDP Format         | 2026 for F1 26, 2025 for F1 25         |

## First run

1. Connect screen: checks that the game is running and that packets arrive.
2. Setup screen: choose Claude, OpenAI, Nvidia NIM, Gemini, Ollama or a llama.cpp server, then key, address and model. The model field is always editable because model names change.
3. Main screen: live telemetry, pit advisor, lap review, radio log and chat.

## What it does

- Pit advisor: projects tyre life from recent wear per lap, gives the latest lap to box, and decides between boxing and staying out for wing damage by comparing estimated time lost per lap with the cost of a stop. Cheap stop call under safety car.
- Race calls: attack inside DRS range, defend when a car is close behind, closing rate, fuel short, low battery, tyres fading, comfortable gaps.
- Brake bias: counts front and rear lockups from wheel slip and suggests moving bias.
- Time trial, practice and qualifying: records the last one or two clean laps, finds braking zones and checks late throttle, early throttle at high steering, coasting, and brake point and throttle point consistency between two laps. Tyre temperature balance gives low confidence setup hints.
- Cue beeps for brake, steer and throttle, timed from your own best clean lap of the session.
- Two player career: team points if the race ended now, hold position calls when teammates fight, a swap call when the car behind is clearly quicker, and pit staggering to avoid a double stack.
- Overlay window: small always-on-top window. It only shows over the game in borderless windowed mode.

Radio calls come from rules, so they are instant and work with no internet. The AI provider is only used for chat and radio replies.

### Added in the second round

- Track name from the game's track id, shown in the top bar. Turns are labelled T1, T2 and so on.
- Every clean lap is saved per track under `%APPDATA%\pitcomms\laps\<track>\history`, with the personal best in `best.csv`. The newest 200 laps per track are kept.
- Lap graphs: speed, throttle, brake and steering against distance, your last lap against the personal best or an imported reference, with a time delta trace, beep markers and the offset from the reference racing line.
- Reference laps: put a CSV in `%APPDATA%\pitcomms\laps\<track>\refs\` with rows `dist,speed,throttle,brake,steer` and optionally `x,z,rx,rz`, plus a first line `# time_ms=88000`. Use this for a leaderboard or record lap from any source. The game does not send those over UDP.
- Racing line: the path of your lap is compared with the reference lap's path, giving metres off line at each apex.
- Race finish: a fixed radio message by finishing position, and a team total in a two player career.
- Overtake and DRS alert: only when the game says it is available, the car is flat out, and the run to the next braking point is long enough. Worded as DRS for F1 25 and overtake mode for F1 26.
- Pre-lap briefing: pit decision, brake bias and strategy, spoken on a straight shortly before the line.
- The engineer announces when it changes a decision ("Change of plan, stay out").
- Chat commands: mute, unmute, boost or ask for more or fewer alerts and correct values, for example the game's fuel label bug. These reset when the app restarts, and the app also computes its own fuel estimate.
- Record session: saves raw UDP packets to `%APPDATA%\pitcomms\captures`. Send one to have the parser and beeps checked against real game data.
- Clear logs button: clears the radio log, lap findings and chat. Saved laps are kept.

## Status and known gaps

- Verified here: 61 unit tests pass for the packet parser, lap analysis, comparison and racing line maths, pit advisor, strategy rules, DRS guard, fuel model, chat commands, finish messages, lap storage and cue timing. The UI (including the graphs), audio and AI client code has not been compiled here.
- Nothing has been checked against real game packets yet. The beeps, DRS alert and fuel handling in particular need a recorded session to confirm. Use Record session, then check the graph beep markers against your brake traces.
- Turn numbers count braking zones on the reference lap, so they can differ from the official turn numbers where a corner needs no braking.
- Track names come from the published id list. A track missing from the list shows as "Track N" and needs one line added in `src/telemetry/tracks.rs`.
- Push to talk: voice input is not built. Radio mode takes typed messages and answers by voice. Speech to text needs a decision: a local model (whisper.cpp) or a provider endpoint.
- F1 26 packet layouts: the parser follows the F1 25 layout and checks each packet's size. If the 2026 format changes a layout, the app shows a warning and may read wrong values. Compare against the EA 2026 Season Pack UDP specification and adjust `src/telemetry/parse.rs`.
- Lockup threshold, wing damage cost, pit loss and tyre limit are estimates. They are constants at the top of `src/engineer/strategy.rs`, `pit.rs` and `timetrial.rs`, and some are in Settings.
- Game process detection matches `f1_2` in the process list. Check it against your install.
- The API key is stored in plain text in `%APPDATA%\pitcomms\config.json`. Move it to Windows Credential Manager before a public release.

## Avoiding antivirus false positives

- It only listens on a UDP port and makes HTTPS calls to the provider you choose. No process injection, no memory reading, no admin rights, no startup entries.
- Do not pack or compress the exe (no UPX). Build with the MSVC toolchain. Version info is embedded by `build.rs`.
- Sign releases. SignPath Foundation offers free code signing for open source projects.
- Build releases in GitHub Actions and publish the SHA-256 so people can verify the download.
- If a scanner still flags a release, submit the file at https://www.microsoft.com/en-us/wdsi/filesubmission and to the other vendors.

## Layout

```
src/main.rs            start up and threads
src/telemetry/         UDP listener and packet parser
src/state.rs           shared game state
src/engineer/          pit, strategy, fuel, DRS, finish, chat controls, laps, store, compare, cues, time trial, engineer thread
src/telemetry/         also capture (raw packet recording) and track names
src/ai/                provider client
src/audio.rs           speech and beeps
src/settings.rs        saved settings
src/ui/                screens and flat dark theme
```

## Project Credits

PitComms is an independent open-source project created and maintained by me, with significant assistance from AI tools during development and implementation.

The project was designed around making race engineering telemetry, strategy analysis and radio communication accessible to everyone, without requiring paid software or subscriptions.

AI-assisted development was used for parts of the codebase, including Rust implementation, debugging and feature development. I oversee the project's direction, requirements, testing and ongoing maintenance.

Contributions, feedback and improvements are welcome.

Released under the MIT License.

**Not affiliated with EA, Codemasters, Formula 1 or the FIA. MIT license.**
