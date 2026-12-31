---
title: CLI Command Cheat Sheet
description: Quick reference for all subcommands and key flags of the Usakame CLI tool `uk`.
sourceSha256: de0458c7991d64571a70c9d9be3ec5d7224e50796d7dd12145c32e99bdcc54bf
---

# CLI Command Cheat Sheet

`uk` is a single binary covering project scaffolding, native execution, live asset previews, headless verification, and Web / standalone binary distribution.

## Project Creation & Documentation

| Command | Description |
| :--- | :--- |
| `uk new <dir>` | Create a new project (`game.rb`, `AGENTS.md`, `docs/`, and bundled AI skills) |
| `uk new <dir> --split` | Create a project with split `game.rb` + `.spr` / `.map` / `.sfx` files |
| `uk new <dir> --with-refs` | Include all bundled example scripts under `refs/examples/` |
| `uk new <dir> --minimal` | Minimal setup without `AGENTS.md` or `docs/` |
| `uk new <dir> -t <sample>` | Start from a built-in example (e.g., `demo`) |
| `uk new <dir> -p "<prompt>"` | Generate an initial prototype via an LLM API (with auto-check & self-repair) |
| `uk examples [dir]` | Extract all built-in sample games into a directory |
| `uk update-docs` | Update `AGENTS.md`, `docs/`, and bundled skills in an existing project |

## Run, Live Preview & Editor

| Command | Description |
| :--- | :--- |
| `uk run [game.rb] [key=val]` | Run in a native window with state-preserving hot reload; accepts runtime args like `stage=4` |
| `uk run game.rb -s [out.png] -f 60` | Auto-capture a PNG screenshot after N frames and exit |
| `uk run game.rb --gif [out.gif] -f 180` | Record an animated GIF over the frame range and exit (supports `--start-frame`, `-g`) |
| `uk run game.rb --strip --frames 60..240 --step 15` | Composite sequential frames into a labeled contact-sheet PNG |
| `uk run game.rb --capture-on ev1,ev2 --strip` | Automatically capture frames around `trace_event(:ev1)` triggers |
| `uk run game.rb --record [play.json]` | Record human inputs and PRNG seed as `--inputs`-compatible JSON (on exit or `F10`) |
| `uk preview [spr\|sfx\|map] [game.rb]` | Launch hot-reloading integrated live preview (`Ctrl+Tab` to switch tabs, `[ > RUN ]` to play) |
| `uk spr [game.rb] [target] [-s]` | Preview sprites live, or pass `-s` for a headless labeled checkerboard PNG |
| `uk sfx [game.rb] [target] [-s\|--wav\|--check-only]` | Audition audio, export waveform/piano-roll PNG or WAV, or check silence/clipping/beat sync |
| `uk map [game.rb] [:name] [-s] [--grid CxR]` | Preview tilemaps live, or pass `-s` for a headless PNG with rulers & `@OBJECTS` |
| `uk edit [game.rb]` | Launch the built-in sprite editor (non-destructive save to `@SPRITE` inside `game.rb`) |

## Headless Verification & Testing

| Command | Description |
| :--- | :--- |
| `uk check <game.rb>` | Verify syntax and 60 frames of execution headlessly without opening a GUI window |
| `uk check <game.rb> -g --frames 120` | Stress-test input branches with simulated gacha directional/button mashing |
| `uk check <game.rb> --strict` | Treat `[WARNING]` diagnostics (text overflow, unused resources, undefined refs) as failures |
| `uk check <game.rb> --stats` | Report scene frames, `spr` draws, SFX triggers, `time_to_first_death`, and verification hook results |
| `uk check <game.rb> --seeds 1..20 --jobs auto --no-draw --stats` | Run multiple seeds in parallel and aggregate mean / min / max / median (supports `--stop-on-event`) |
| `uk check <game.rb> --inputs play.json --seed 42 --trace trace.json` | Deterministic replay with `--trace-vars @x,@y` state history JSON export |

## Distribution, Packaging & Utilities

| Command | Description |
| :--- | :--- |
| `uk browser [game.rb]` | Start a local web server and run in your browser via WASM (with live reload & `--pad`) |
| `uk export web <out_dir> <target> [--base-url URL] [--release]` | Export a static HTML / WASM site or multi-game portal (auto-includes `THIRD_PARTY_NOTICES.txt`) |
| `uk build <game.rb> -o <out_bin>` | Build a standalone single executable with no external assets (auto-generates `THIRD_PARTY_NOTICES.txt`) |
| `uk pack <game.rb> -o <out.rb>` | Merge split `.spr` / `.map` / `.sfx` / `@BG` into a single `.rb` file (supports `--resize-bg`) |
| `uk unpack <game.rb>` | Extract embedded resources from a single `.rb` file into `.spr` / `.map` / `.sfx` |
| `uk encode <file.png\|.wav\|.ogg> --id <N>` | Encode external images or audio into `__END__` Base64 blocks (`@PNG` / `@SHEET` / `@WAV` / `@OGG`) |
| `uk save-init <game.rb>` | Automatically append persistent save `save_id` / `save_salt` to `config(...)` |
| `uk licenses -o THIRD_PARTY_NOTICES.txt` | Output third-party copyright and attribution notices for distribution |

## Detailed Specifications

- [Engine API Specification](/en/reference/api)
- [mrubyedge Ruby Compatibility](/en/reference/mrubyedge-api)
- [Autonomous Game Dev Guide](/en/reference/autonomous-gamedev)
- [Licenses & Attributions](/en/reference/licenses)
