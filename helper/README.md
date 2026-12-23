# BongoDJ helper

Small Rust MIDI-to-SSE bridge for the DDJ-FLX4. It serves the project files from the repository root and listens on `127.0.0.1:7777` by default.

## Build

Install the `stable-x86_64-pc-windows-gnu` Rust toolchain, then from this directory:

```powershell
cargo build --release --offline
cargo test --offline
```

WinMM is the default MIDI backend. If opening the controller fails, try a Windows MIDI Services backend:

```powershell
cargo build --release --offline --features winrt
cargo build --release --offline --features winmidi2
```

## Run

```powershell
./target/release/bongodj.exe --list
./target/release/bongodj.exe --device DDJ-FLX4 --port 7777 --root <repo folder>
```

The helper retries MIDI discovery every two seconds. `--root` is optional when the executable or current directory is below the project root. Open `/overlay`, `/monitor`, or `/events` on the local server.

Useful options: `--device <substring>` selects a MIDI input name, `--port <number>` changes the HTTP port, `--root <path>` sets the static-file root, `--log-raw` logs incoming MIDI bytes, `--record <file.jsonl>` records the JSON events broadcast to clients, and `--replay <file.jsonl> [--loop]` replays a JSONL capture without opening MIDI.

For an SSE smoke check, start `./target/release/bongodj.exe --root <repo folder> --replay replay-smoke.jsonl --loop`, then connect to `http://127.0.0.1:7777/events` with `curl -N`. The stream begins with a snapshot and then emits the replayed controls.
