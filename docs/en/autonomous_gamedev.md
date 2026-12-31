<!-- source-sha256: 12f79265ac6511034fc6c87130d35941e39a2f6a74f54b805c9f2b6bfc2fc914 -->
# Usakame Autonomous Game Development Guide for AI Agents

Built on Ruby (mrubyedge) and text-embedded resources in a single-file layout, Usakame (`uk`) includes a built-in verification infrastructure so AI agents can autonomously iterate through game design, implementation, balance tuning, and asset inspection. This document systematically summarizes the engine features, CLI commands, and skill structure developed across Phase 5.5 through Phase 7.

---

## 1. Why an Autonomous Iteration Loop Needs Engine-Side Verification

If the only goal is having an agent produce a script that compiles, syntax checks and a few seconds of boot testing are enough. However, static code review alone cannot verify whether doing nothing or button-mashing becomes an optimal strategy, whether a jump attack physically reaches a boss's weak point, whether all 10 puzzle stages have valid solutions without exploits, or whether hitstop and screen shake trigger at the right moments.

Failure modes a human notices within minutes of real play are invisible to an agent without a screen or gamepad. Usakame therefore embeds a closed CLI loop directly in the engine—**fast headless simulation, automated structural invariant checks, statistical aggregation, and visual capture of decisive moments**—without polluting game code with test-only boilerplate.

---

## 2. Five Pillars of the Autonomous Development Foundation

Usakame's autonomous development features are designed as five interlocking layers:

### 2.1 Testability via Runtime Arguments and Class-Based Scenes

Structure your game with class-based scenes (`TitleScene` / `GameScene` / `EffectSystem`, launched via `run Scene.new`) and a configuration hash `$cfg`. CLI arguments like `stage=4` or `phase=boss` are automatically type-converted by `arg(key, default)` based on the default value's type, letting you jump straight into late stages, boss encounters, or specific bot behaviors without editing code.

Combined with `current_scene` and instance variable tracing via `--trace-vars @px,@py,@hp`, you no longer need duplicate global variables like `$px` or `$hp` solely for instrumentation. `uk check --stats` also automatically groups `scenes_frames` by scene class name.

### 2.2 Built-in Invariants and Static Diagnostics (`uk_verify_once` / `uk_verify` / `--strict`)

Define verification hook functions in your script and `uk check` automatically executes them. Each hook supports a 1-argument form (e.g., `def uk_verify_once(scene)`) receiving the active `current_scene`.

| Hook Function | Execution Timing | Primary Use Cases |
| :--- | :--- | :--- |
| `uk_verify_once(scene)` | Runs **once** on the first seed even under `--seeds` | Rule unit tests (hand evaluation, pathfinding), BFS solvability proofs across all stages, jump-apex reachability math, map layout constraint checks |
| `uk_verify(scene)` | Runs at the end of every seed simulation | Detecting broken states such as out-of-bounds coordinates, invalid HP, or missing required objects (return `false` or `raise` to fail) |
| `check_balance(scene)` | Runs at the end of every seed simulation | Returns a Hash of numeric metrics (score, survival frames, defeats, etc.); `--seeds` automatically aggregates mean / min / max / median across all seeds |

In addition, `uk check --strict` promotes static and dynamic headless warnings into failures. It detects `print_text` overflowing the virtual screen or `clip` rect, unused `@SPRITE` / `@OBJECTS`, undefined `btn` / `btnp` symbols, undefined `sfx` / `music` references, and oversized external `@BG` images relative to the virtual resolution.

### 2.3 Deterministic Replay and Multi-Seed Parallel Statistics

Judging balance from a single randomized run makes tuning vulnerable to lucky or unlucky seeds. Usakame provides deterministic PRNG (`--seed` / `srand`) and multi-seed batch runs (`--seeds`) to support controlled ablation testing where you adjust one parameter at a time.

* **Fast Parallel Simulation**: Combine flags such as `uk check game.rb scene=play bot=human --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead`. Compilation, tail resource parsing, and static sound checks run only once; `--no-draw` skips rendering and external `@BG` pixel decoding while executing seeds across parallel threads.
* **Early Event Termination & First-Death Tracking**: Passing `--stop-on-event clear,dead` immediately halts a seed on the frame `trace_event(:clear)` or `trace_event(:dead)` fires. `time_to_first_death` is also tracked automatically, letting you compare survival distributions even in games with auto-restart without extra boilerplate.
* **Progress Visibility**: Multi-seed runs print progress to stderr in the format `[uk check --seeds] 4/20 seeds done (1.2s)` (suppressible via `-q` / `--quiet`).
* **Calibration Against Human Recordings**: Record real human play (inputs + seed) as RLE-compressed JSON with `uk run game.rb --record play.json`, then replay deterministically with `uk check --inputs play.json --trace trace.json --stats`. Calibrate `bot=human` (reaction delay, decision interval, miss rate) to approximate real human measurements.

### 2.4 Non-Interactive Visual & Audio Inspection and Mobile Checks

Game feel and visual polish cannot be verified by numbers alone, so Usakame provides non-interactive image and audio inspection commands that agents can read directly:

| Command | Output & Verification |
| :--- | :--- |
| `uk run game.rb --strip --frames 1..120 --step 10` | Composites sequential frames with frame-number labels into a single contact-sheet PNG |
| `uk run game.rb --capture-on parry,clear --strip --capture-pad 2` | Automatically captures frames before and after `trace_event` triggers without guesswork |
| `uk spr game.rb -s` | Exports all sprites onto a checkerboard sheet PNG with labels |
| `uk map game.rb -s --grid 3x2` | Composites multiple maps into a grid PNG and warns on `@OBJECTS` embedded in walls or invalid alias characters |
| `uk sfx game.rb --check-only -q` | Verifies all `@SFX` / `@MUSIC` for silence, clipping, and 4-channel beat alignment (`-s` for waveform PNG, `--wav` for WAV export) |

To make human review easy even without a physical gamepad, Usakame also supports the mobile virtual pad via `uk browser --pad` (with slide-press and multi-touch support) and an `[ AUTO DEMO ]` pattern playable directly from the title screen.

### 2.5 Bundled Skills and Documentation

CLI tools only deliver repeatable results when agents know the workflow and engine constraints. Usakame bundles the following skills and docs via `.agents/skills/PROJECT_SKILLS` in `uk new` and `uk update-docs` so every new project starts ready to go:

* `usakame-gamedev`: 3-phase autonomous development loop, invariant design, `BotInput` pattern, and final gate checklist.
* `usakame-sprite` / `usakame-sprite-fast`: Detailed pixel art with custom `@PALETTE` vs. rapid bulk sprite generation for prototypes.
* `docs/api.md` / `docs/mrubyedge_api.md`: Engine API reference and mrubyedge v2.2.0 (`ruby-compat`) compatibility guide.

Games with custom background artwork (`@BG`) can also be packed into a single `.rb` file while resizing images using `uk pack game.rb --resize-bg`, preserving both visual richness and single-file distribution.

---

## 3. The 3-Phase Autonomous Development Cycle

Production follows the three phases defined in the `usakame-gamedev` skill:

```mermaid
flowchart LR
    P1["Phase 1: Concept & Invariant Design"] --> P2["Phase 2: Implementation & Multi-Seed Tuning"]
    P2 --> P3["Phase 3: Feel, Visuals & Audio Polish"]
    P3 --> Gate["Final Gate (strict / seeds / sfx / strip)"]
    Gate -->|Failure or skew detected| P2
```

1. **Phase 1 (Concept Selection & Encoding Invariants)**: Compare 2–3 concepts built around 4 directional keys + 2 buttons, ensuring idling, button mashing, or safe-spot camping cannot win. In parallel, encode rule unit tests and physical reachability checks in `uk_verify_once(scene)`, and state invariants plus evaluation metrics in `uk_verify(scene)` / `check_balance(scene)`.
2. **Phase 2 (First Playable & Data-Driven Tuning)**: Build an end-to-end playable version with minimal visuals, then compare `bot=human`, `bot=idle`, and `bot=mash` using `--seeds 1..20 --jobs auto --no-draw --stats --stop-on-event clear,dead`. Change only 1–2 parameters per iteration until `bot=human` decisively outperforms `idle` and `mash` without extreme RNG swings or dead downtime.
3. **Phase 3 (Game Feel, Readability & Sound Polish)**: Add hitstop, screen shake, input buffering, coyote time, and particles, inspecting key moments visually with `--capture-on` and `--strip`. Finish only when `uk check --strict`, `uk sfx --check-only`, `uk spr -s`, and `uk map -s` all pass with zero warnings.

---

## 4. Battle-Tested Patterns and Operational Notes

Patterns and pitfalls validated across continuous game production in Phases 6 and 7:

* **Embed Physical Reachability & Rule Unit Tests in `uk_verify_once(scene)`**: For action games, verify mathematically that a jump slash reaches a weak point while a grounded swing does not; for puzzles and board games, put hand-scoring, pathfinding, and all-stage solvability tests inside `uk_verify_once`. Any parameter edit that breaks reachability or rules fails immediately on the first `uk check`.
* **Add Direct Phase Jumps (`phase`) and Time Scaling (`time_scale`)**: Exposing `arg(:phase, :start)` to jump straight to tutorial, shop, or boss phases—and `arg(:time_scale, 1.0)` to compress rare-event intervals—lets you run `--capture-on` and statistical checks quickly without disturbing normal game balance.
* **Avoid Thread Contention with `--jobs auto`**: Because `--jobs auto` uses all available CPU threads, running multiple 20-seed verification commands concurrently on heavy search-based games causes severe contention. Run `--jobs auto` commands serially one at a time, or cap concurrency to `--jobs 2`–`4` when running processes in parallel.
* **Prevent Missed Captures on Blinking UI**: Instead of blinking title prompts at a 50% fully-off duty cycle, use a high duty cycle (`(@tick % 40) < 30`) or brightness contrast, and verify over a full cycle with `--strip --frames 1..60 --step 10` rather than a single frame.
* **Respect mrubyedge Compatibility Boundaries**: Although Usakame uses mrubyedge v2.2.0 (`ruby-compat`) and polyfills `Array#[start, len]` / `Array#slice`, constructs like `compact!` / `shuffle!`, `hash.include?`, array destructuring in block parameters, multi-line `attr_reader`, and implicit hashes passed to positional `opts = {}` (`f(x, k: v)`) are not supported. Check `docs/en/mrubyedge_api.md` before introducing unfamiliar Ruby idioms.

---

## 5. Related Documentation

* Engine Drawing, Input, Map & Sound API Specification: [docs/en/api.md](api.md)
* mrubyedge v2.2.0 Compatible Classes, Methods & Constraints: [docs/en/mrubyedge_api.md](mrubyedge_api.md)
* Autonomous Game Development Workflow Skill: [.agents/skills/usakame-gamedev/SKILL.md](../../.agents/skills/usakame-gamedev/SKILL.md)
* Phase-by-Phase Production Feedback Logs (Japanese): [docs/feedback/engine_feedback_phase5_5.md](../feedback/engine_feedback_phase5_5.md), [engine_feedback_phase6.md](../feedback/engine_feedback_phase6.md), [engine_feedback_phase6_1.md](../feedback/engine_feedback_phase6_1.md), [engine_feedback_phase7.md](../feedback/engine_feedback_phase7.md)
