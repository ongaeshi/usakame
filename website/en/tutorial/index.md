---
title: Hands-On Tutorial
description: Write Ruby by hand from scratch to build and publish "Carrot Dash", a complete mini action game where a rabbit collects carrots and dodges turtles—in 5 steps.
sourceSha256: fc91a90ea2d20d6cd3ded6a889d186183426b0e68fe4bfd606884b31e7ef993e
---

# Hands-On Tutorial

In this 5-step tutorial, you will build **"Carrot Dash"** from scratch—a mini action game where a rabbit collects carrots while dodging patrolling turtles—and publish it as both a playable static website and a standalone desktop executable.

All game logic, pixel art, tilemaps, sound effects, and BGM live inside a single `game.rb` file, so you can learn every layer of the engine step by step without wrestling with project configuration.

![Title screen of the finished Carrot Dash game](/images/tutorial/step4_title.png)

## What You Will Learn

| Step | Topic | Key APIs & Tools |
| :--- | :--- | :--- |
| [Step 1: Minimal Game Loop & Input](/en/tutorial/step1-loop-and-input) | Set screen resolution and move a built-in emoji rabbit with keyboard controls | `config`, `run`, `cls`, `spr`, `btn`, `btnp` |
| [Step 2: Pixel Art & Animation](/en/tutorial/step2-sprites-and-animation) | Define a custom palette and 2-frame walk animation after `__END__` | `@PALETTE`, `@SPRITE`, `spr_id`, `uk preview`, `uk edit` |
| [Step 3: Tilemaps & Parallax Backgrounds](/en/tutorial/step3-tilemap-and-camera) | Build stage collisions, spawn enemies & carrots, and add camera + parallax | `@MAP`, `mget`, `@OBJECTS`, `map_objects`, `bg`, `camera` |
| [Step 4: Sound, BGM, UI & Save Data](/en/tutorial/step4-sound-ui-and-save) | Add SFX, 4ch MML BGM, title screen, clear/over states, and persistent high score | `sfx`, `@SFX`, `@MUSIC`, `print_text`, `uk save-init`, `save_set` |
| [Step 5: Export to Web & Desktop](/en/tutorial/step5-export-and-publish) | Test in browser, export a static site (GitHub Pages), and build a single binary | `uk browser`, `uk export web`, `uk build`, `THIRD_PARTY_NOTICES.txt` |

## Prerequisites

If you haven't installed `uk` yet, follow [Install & Quick Start](/en/guide/getting-started) first.

Create a working folder with an empty `game.rb` to get started:

```bash
mkdir carrot_dash
cd carrot_dash
```

When you're ready, head to [Step 1: Minimal Game Loop & Input](/en/tutorial/step1-loop-and-input).
