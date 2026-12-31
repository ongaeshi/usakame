---
title: AI Agent Development Guide
description: Practical guide to autonomously building, verifying, and balancing Usakame games with AI coding agents like Claude Code, Codex, Antigravity, and Cursor.
sourceSha256: 43df523cb0db0ea3aa4bdaeffb32536a9ee49bbd63d9fb50d098f5f803e4edca
---

# AI Agent Development Guide

Usakame is designed from the ground up not only for writing Ruby by hand, but also for iterative development alongside AI coding agents such as Claude Code, Codex, Antigravity, and Cursor.

Because gameplay logic, pixel-art sprites, tilemaps, and chiptune audio live as plain text inside a single `.rb` file, an agent can read the entire project at once and edit assets directly without external binary pipelines.

::: tip Try generating your first prompt automatically
Use **[AI Game Prompt Maker](/en/prompt/)** to pick your genre, theme, and features and generate a tailored prompt grounded in Usakame's latest specs and verification commands—supporting both local AI agents and web chat apps.
:::

---

## 1. What `uk new` Scaffolds Automatically

Creating a new project generates `game.rb` together with agent specifications and workflow skills:

```bash
uk new my_game
# Optional: also extract all example games into refs/examples/
uk new my_game --with-refs
```

Key generated files:

| Path | Purpose |
| :--- | :--- |
| `AGENTS.md` | Agent operating rules: mrubyedge compatibility boundaries, `mget` / `btn` conventions, and headless verification commands |
| `docs/api.md` | Usakame engine specification for drawing, input, tilemaps, backgrounds, sound, and save data |
| `docs/mrubyedge_api.md` | Complete mrubyedge v2.2.0 (`ruby-compat`) Ruby class/method list and workaround patterns |
| `.agents/skills/usakame-gamedev/` | 3-phase autonomous dev loop, invariant design, `BotInput` architecture, and final gate checklist |
| `.agents/skills/usakame-sprite/` | Detailed pixel-art authoring workflow with custom `@PALETTE` definitions |
| `.agents/skills/usakame-sprite-fast/` | Fast bulk sprite generation for prototypes, enemies, and items |

After upgrading `uk`, run `uk update-docs` inside any existing project to refresh its `AGENTS.md`, `docs/`, and bundled skills to the latest version.

---

## 2. A 4-Stage Workflow That Prevents Broken Games

Simply telling an AI agent *"make an action game"* often yields something that boots cleanly yet hides subtle flaws: standing still never kills the player, a platform is unreachable by jump, or HUD text overflows the screen edge.

Usakame lets agents converge on solid quality through a 4-stage CLI loop without requiring a human to eyeball every frame:

### Stage 1: Encode Your Concept & Invariants (`uk_verify`) Early

Right as you start coding, encode the rules that must never break as Ruby hook functions. `uk check` detects and executes these three hooks automatically:

- `uk_verify_once(scene)`: Runs once on the first seed even under `--seeds`. Put BFS puzzle solvability proofs, jump-apex reachability math, and rule unit tests here.
- `uk_verify(scene)`: Runs at the end of every seed. Return `false` or `raise` when detecting out-of-bounds coordinates, invalid HP, or missing entities.
- `check_balance(scene)`: Return a Hash of numeric metrics (score, survival frames, defeats, etc.) at seed end; `--seeds` automatically computes mean / min / max / median across all seeds.

```ruby
def uk_verify(scene)
  return true unless scene.is_a?(GameScene)
  raise "player out of bounds" if scene.px < 0 || scene.px > 400
  true
end

def check_balance(scene)
  { score: scene.score, cleared: scene.cleared? ? 1 : 0 }
end
```

### Stage 2: Verify Balance Statistically Across Multiple Seeds

Tuning an RNG-driven game on a single run risks mistaking a lucky seed for good balance. Combine `--seeds`, `--jobs`, and `--no-draw` to run parallel headless simulations at full speed:

```bash
# Compare a human-like bot against idle and button-mashing bots
uk check game.rb scene=play bot=human --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead
uk check game.rb scene=play bot=idle  --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead
uk check game.rb scene=play bot=mash  --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead
```

Adjust only 1–2 parameters per iteration until `bot=human` decisively beats both `bot=idle` and `bot=mash`, with healthy `time_to_first_death` and clear-rate distributions.

### Stage 3: Inspect Visuals & Audio Non-Interactively

Once numeric checks pass, verify presentation and sound using non-interactive CLI exports that the agent can inspect directly:

```bash
# Fail on text overflow, unused sprites, or undefined SFX references
uk check game.rb --strict -g --frames 180

# Composite sequential frames into a single labeled contact-sheet PNG
uk run game.rb --strip --frames 30..210 --step 15

# Auto-capture frames before and after trace_event(:clear) / (:dead)
uk run game.rb --capture-on clear,dead --strip --capture-pad 2

# Inspect sprite sheet, tilemap, and audio (silence, clipping, 4ch beat sync)
uk spr game.rb -s
uk map game.rb -s
uk sfx game.rb --check-only -q
```

### Stage 4: Human Playtest & Fine-Tuning

Final game feel and fun are always best judged by a human player. Record your real play session into a JSON replay with `--record` and hand it straight to the agent for deterministic reproduction:

```bash
# Record human inputs & seed into RLE-compressed JSON (saved on exit or F10)
uk run game.rb --record play.json

# Replay deterministically in headless mode and dump variable trace
uk check game.rb --inputs play.json --trace trace.json --trace-vars @x,@y,@score --stats
```

If you want to touch up pixel-art outlines or colors by hand, open `uk edit game.rb` to edit and non-destructively save individual `@SPRITE` blocks inside your single `.rb` file.

---

## Related References

- Generate a ready-to-use prompt interactively with [AI Game Prompt Maker](/en/prompt/).
- Dive deeper into architecture and production lessons in the [Autonomous Game Dev Guide](/en/reference/autonomous-gamedev).
- Check Ruby runtime boundaries in [mrubyedge Ruby Compatibility](/en/reference/mrubyedge-api).
