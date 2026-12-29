# BongoDJ

**English** | [Tiếng Việt](README.vi.md)

An OBS overlay for Windows: a Bongo Cat that DJs along with your **Pioneer DDJ-FLX4**, while rekordbox keeps running as usual.

## Getting started

1. Download `bongodj.exe` from the [latest release](https://github.com/renoloty/BongoDJ/releases/latest). It is a single file: nothing to install, keep it anywhere.
2. Plug in the DDJ-FLX4 and open rekordbox as usual. The order does not matter.
3. Run `bongodj.exe`. Pick the character, white background, head bob and audio source in the window.
4. In OBS: **Sources → + → Browser**
   - URL: `http://127.0.0.1:7777/overlay` (press **Copy** in the app)
   - Width × Height: `1600 × 900` (or `800 × 450`)
   - The background is already transparent: no custom CSS or chroma key.
5. Closing the window quits the app. Minimized, the overlay keeps running.

The cat reacts to: jog wheels (touch and turn, both decks), the 8 pads of each deck, Play, Cue, EQ Hi/Mid/Low and Filter. It closes its eyes when the connection to the app is lost.

**Language:** English by default. Use the **EN / VI** switch at the top right of the app or of `/setup`. The choice is remembered.

**Updates:** the app looks for a new version when it opens. If there is one, the **Updates** card moves to the top of the right column. One click downloads it, checks its SHA-256, replaces the exe and reopens the app with your settings kept.

Settings are stored in `%APPDATA%\BongoDJ\settings.json` (defaults < file < command-line flags).

## Options

| Usage | Effect |
|---|---|
| `http://127.0.0.1:7777/setup` | Setup page in the browser: overlay preview, all settings, OBS URL, MIDI diagnostics |
| `…/overlay?debug=1` | Show connection state, FPS, pose and last event |
| `…/overlay?white=card` / `sticker` / `1` / `0` | Pin the white background for that source only |
| `…/overlay?skin=hutao` | Pin the character for that source only |
| `bongodj.exe --lang vi` | Start in Vietnamese (`en` or `vi`) |
| `bongodj.exe --skin miku` | Start with a character: `default` (Bongo Cat), `miku`, `hutao`, `cheems` |
| `bongodj.exe --white --white-style card` | Start with the white background on (`card` or `sticker`) |
| `bongodj.exe --head music --music-strength 1.5` | Bob to the music at 150% sensitivity (`--idle-strength` for the normal bob; 0–3) |
| `bongodj.exe --port 7790` | Use another port. Change the URL in OBS too |
| `bongodj.exe --no-gui` | Run in the console, without a window |
| `bongodj.exe --list` | List the MIDI ports |
| `bongodj.exe --record x.jsonl` | Record a session |
| `bongodj.exe --replay x.jsonl --loop` | Play a recording back, no deck needed |
| `bongodj.exe --root <repo folder>` | Dev: read `web/` and `skins/` from disk instead of the copies inside the exe |

## Troubleshooting

- **Bobbing to music does nothing, BPM is empty:** Windows cannot capture rekordbox when it plays through **ASIO4ALL**. In the head bob card, pick a source under the input devices: a microphone near the speakers, or a virtual cable (VB-Cable, VoiceMeeter) added to ASIO4ALL. If the microphone is silent, allow desktop apps in Windows Settings > Privacy > Microphone.
- **The deck is never found:** check the cable and the driver, then run `bongodj.exe --list`.
- **Port 7777 is in use:** another BongoDJ is running. Close it and press **Retry**, or use `--port`.
- **Nothing in OBS:** start the app and wait about 10 seconds. If the overlay is still missing, press **Refresh** on the source.

## Build

Needs Rust `stable-x86_64-pc-windows-gnu` and a MinGW-w64 GCC (for example WinLibs) on `PATH`.

```powershell
cd helper
cargo build --release
```

`build.rs` embeds `web/overlay`, `web/monitor` and `skins/` in the exe, so rebuild after changing art or JavaScript.

Event and `skin.json` formats: [CONTRACTS.md](CONTRACTS.md) (Vietnamese).

BongoDJ is a fan project and is not affiliated with AlphaTheta / Pioneer DJ or the owners of the characters.
