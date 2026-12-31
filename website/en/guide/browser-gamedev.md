---
title: Make Games in Your Browser
description: Build, play, tweak, and share complete Usakame Ruby games directly in your browser—zero installation required—using Prompt Maker, AI web chat, and Try Usakame.
sourceSha256: 37ee570614eea98d3955a6ccbf0c2611ac4c93025f1994b4208fb8962d5b1f9b
---

# Make Games in Your Browser

You don't even need to install the `uk` CLI on your computer to make, play, and share Usakame games—everything works directly inside a web browser.

This guide walks through 6 steps: generating a tailored prompt, getting code from an AI chat app, testing and tweaking live in the browser, sharing a playable URL, handling large scripts via GitHub Gist, and graduating to a local AI coding agent.

---

## 1. Build a Prompt with Prompt Maker

Open [AI Game Prompt Maker](/en/prompt/) and select **"Web Chat (ChatGPT / Claude / Gemini)"** as the output mode at the top.

While local AI agents can read specification files inside your project directory, web chat apps cannot access your local files. Selecting Web Chat mode automatically embeds Usakame's core API reference and mrubyedge rules (such as `btn(:left)` / `btn(1)` input conventions and `__END__` sprite/sound syntax) into the prompt so the AI generates clean, runnable code on the first try.

Choose your genre, theme, difficulty, and optional ideas, then click **"📋 Copy Prompt"**.

---

## 2. Generate Code in Gemini, ChatGPT, or Claude

Paste the copied prompt into your preferred AI web chat (Gemini, ChatGPT, Claude, etc.) and send it.

The AI will output a single self-contained Ruby script (`game.rb`) combining gameplay logic with `__END__` sprites, sound effects, and BGM. Click the copy button on the code block to copy the full script.

::: tip No need to strip Markdown code fences
The "Paste & Run" button in Try Usakame automatically strips leading ` ```ruby ` and trailing ` ``` ` fences if you copied them along with the code.
:::

---

## 3. Run, Edit & Tweak in Try Usakame

Open [Try Usakame](/en/try/) and click **"📋 Paste & Run"** in the top toolbar. Your code loads into the left editor, compiles in-browser via `mrbc.wasm`, and starts running immediately in the WASM player on the right.

Controls use arrow keys (move) and `Z` / `X` (Button 1 / Button 2). On smartphones or tablets, tap **"🎮 PAD"** above the player to toggle the virtual gamepad.

### Iterating and Fixing Errors

If something feels off or throws an error, you have two fast ways to iterate:

- **Tweak it yourself**: Adjust movement speed, score values, palette indices, or `@SFX` / `@MUSIC` definitions directly in the left editor. Press `Ctrl+Enter` (`Cmd+Enter` on macOS) to recompile and reload immediately.
- **Send errors or requests back to the AI**: Any syntax or runtime errors appear in the "Console / Errors" panel below the editor. Copy the error message back to your AI chat with *"Fix this error and output the complete updated script"* to get a corrected version.

---

## 4. Share a Playable URL

Once your game is running smoothly, click **"🔗 Share URL"** in the top toolbar (or **"📣 Share"** for a screenshot + social post).

Your entire script is compressed client-side using standard browser compression into a `https://usakame.ongaeshi.me/en/try/#code=...` URL and copied to your clipboard. Nothing is uploaded to a server—anyone who opens the link compiles and plays your game directly in their own browser.

Post the link on X (Twitter) or chat so friends can play instantly—and even inspect or remix your code.

---

## 5. Share Long Scripts via GitHub Gist

When your game grows to hundreds or thousands of lines with detailed pixel art and multiple stages, encoding the entire file in `#code=...` can exceed browser or social-media URL length limits (a warning appears above 8,000 characters).

In that case, host your script on **GitHub Gist** and load it with the `?src=` parameter:

1. Click **"💾 Save"** in Try Usakame (or copy all text from the editor) to prepare `game.rb`.
2. Open [GitHub Gist](https://gist.github.com/), name the file (e.g., `game.rb`), paste your code, and click **Create public gist** (or **Create secret gist**).
3. Right-click the **Raw** button at the top-right of the created Gist and copy the link address (starts with `https://gist.githubusercontent.com/...`).
4. Append that Raw URL after `?src=` to share:

```text
https://usakame.ongaeshi.me/en/try/?src=https://gist.githubusercontent.com/<username>/<gist-id>/raw/game.rb
```

::: tip Remixing long games still produces short URLs
When someone modifies a game loaded via `?src=` and clicks **"🔗 Share URL"**, Try Usakame encodes **only the line diff (`#patch=...`)** against the original Gist instead of the whole file—keeping remix links short even for multi-thousand-line games.
:::

---

## 6. Scale Up with a Local AI Coding Agent

Browser-only development is unbeatable for zero-setup prototyping. Once you want multi-stage campaigns, strict balance tuning, or standalone builds, installing `uk` alongside a local AI coding agent (Claude Code, Cursor, Antigravity, Codex, etc.) unlocks major productivity gains:

- **Automated tests & multi-seed balance stats**: Run `uk check --seeds 1..20 --stats` to measure balance and clear rates statistically, and `uk check --strict` to catch text overflow or unused assets automatically.
- **Visual inspection via contact sheets**: Run `uk run --strip` to render evenly spaced frames into a single PNG so your agent can visually verify effects and layout.
- **Web & desktop distribution**: Use `uk export web` to generate standalone HTML/WASM sites or `uk build` to compile single executables for Windows, macOS, and Linux.

Click **"💾 Save"** in Try Usakame to download `game.rb`, then drop it into a project created with `uk new my_game` to pick up seamlessly where you left off.

- Install `uk` locally: [Install & Quick Start](/en/guide/getting-started)
- Autonomous agent workflow: [AI Agent Development Guide](/en/guide/ai-agents)
- Learn Usakame Ruby by hand: [Hands-On Tutorial](/en/tutorial/)
