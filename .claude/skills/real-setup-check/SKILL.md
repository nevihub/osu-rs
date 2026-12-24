---
name: real-setup-check
description: Use before merging or releasing a change that draws gameplay or loads skins (playfield, HUD, skin loading, renderer, presentation switch). Renders play frames with the player's own skin in both presentations and catches crashes and quiet fallbacks that tests on the default skins miss.
---

# Real-setup check

Helper tests run on lazer's default skins. The player plays with their own lazer skin, which can hold pieces the tests never meet (on 2026-12-06 an animated follow point in the player's skin would have stopped every play at a `todo!`). This check renders real frames with that skin before the merge, with no window and no sound.

## Steps

1. **Run the script** in the checkout that holds the change (main after `merge-helper.sh`, before the commit):
   `bash tools/check/real-setup.sh`
   It builds `--profile fasttest`, renders 5 maps (circles, repeat sliders, ticks, a spinner, stacks) in the Lazer and the Stable presentation with the skin lazer has selected, and prints `ok <png>` or `PROBLEM ...` per picture, then the skin it used and a summary line. Done when the summary line is printed.
2. **Read every PROBLEM line.** A panic or `todo!` blocks the merge: fix it or make the skin fall back with an error before committing. A "cannot draw" or "not available" line means the player sees the older painter instead of the change: decide whether that is intended and say so in the commit message.
3. **Look at the pictures** of the presentation the change touches: open each PNG and compare it with what the change should draw. Done when every picture of that presentation was viewed and anything odd is either explained or fixed. For a menu or UI change, give the before and after picture paths. Say "not watched in motion" when only still pictures were checked.
   For a renderer change that reorders, batches or reshapes draws (meshes, shader splits, swapchain or depth changes), also run the script on the commit before the change and compare the two sets picture by picture; "pixel-identical" on the default skins does not cover the player's skin (2026-12-07: d274ed9's ring mesh and batch split, identical on test maps, left glowing dots with Aristia(Edit)). The script renders play only: when menu draw order may change (the same commit put the cursor under the toolbar tooltip), say in the commit message that menus were not checked.
4. **Report** the summary line and the skin name in the merge's report to the user, with anything step 3 found.

The script builds and renders offscreen. Follow the machine rules in the repository AGENTS.md. Use an eligible dev machine with the required skin and maps.
