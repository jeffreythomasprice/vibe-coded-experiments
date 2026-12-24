in flight:



todo:

● Handoff: core-rules engine

  Nothing is committed. TODO.md shows as modified, as it did before this work; I never read or wrote it. All checks pass: cargo fmt --check, wasm and host clippy, and cargo test
  --workspace. trunk build --release was run by the agents and succeeded. The game has not been played in a browser beyond a page load with no console errors.

  Done

  Step 0: today tests.
  - Six added in crates/rules/src/turns.rs.
  - They cover day_of_year, the year boundaries, a lone birthday and ties.

  Step 1: extraction.
  - All rules state and logic is now rules::game::Game (crates/rules/src/game/).
  - Map in crates/game is only the view and input. It applies Game events, and Look sits parallel to Explorer.
  - The rule tests now run without pixels. UI tests stayed in map.rs.

  Step 2: data and real cards.
  - The 80 real cards (45 events, 22 items, 13 omens) replaced the invented 72.
  - The data also has:
    - 13 tokens;
    - the 13×13 haunt chart and 50 haunt rows with traitor rules;
    - room flags: windows, outside, barrier, first_discoverer_only, no_end_turn, lands_outside.
  - crates/data/tests/real_cards.rs cross-checks the OCR transcriptions.
  - Icons for the new cards draw as missing, because I did not run the paid art generator.

  Step 3: wired into play.
  - Omens are drawn and held, and the haunt roll starts the haunt with a banner.
  - Roles, the traitor rule and haunt turn order are in.
  - After the haunt, heroes can die and drop their items into piles.
  - Attacks, stun, slowing, monsters and monster turns work.
  - Give, drop, pick-up and companions work.
  - Token dice modifiers, once-per-turn state, and freeing others from Debris and Webs work.
  - The new files are haunt.rs, combat.rs, items.rs, help.rs, commands.rs and map/actions.rs.

  Step 4: haunt framework.
  - It has an optional haunt_defs schema covering HauntDef, MonsterDef, setup steps, goals, track, counters and hidden-traitor options.
  - The engine side has a HauntScript trait with a data-driven default and a registry, a runtime, and Game::outcome.
  - The hidden traitor, the free attack and the traitor-only elevator pick work.
  - Three synthetic haunts test it in crates/rules/tests/haunts.rs.

  Docs. RULES.md has the per-row status with test names and the real-deck table. CLAUDE.md is updated.

  Remains

  Needs a decision or a check first
  - A way to force a haunt in the browser, such as a ?haunt URL parameter. The banner has not been seen live.
  - A browser play-through: attack, trade, drop, pick up, a stunned monster.
  - Art for the 80 real cards (sprites run costs money).
  - Committing the work, which I haven't done.

  Step 3 leftovers
  - Rearranging a floor that would otherwise be sealed.
  - arrange_stack and search_stack (Spirit Board, Crystal Ball, It Is Meant to Be).
  - Five scripted cards: creepy_puppet_spear, no_attack_this_turn, music_box_toggle, dog_errand, mask_toggle.
  - The barrier's per-explorer side of the room.
  - The Vault Empty and Below Collapsed Room tokens, and falling on purpose into the Collapsed Room.
  - Roll aids in combat and a weapon's cost.
  - Slowing by opponents in rooms walked through.
  - An omen's own effect.
  - The stuck-in-the-basement rule.
  - The elevator's "not sealing the floor" check has no test of its own.
  - place_room, draw_room_until and place_next_room put the room in the first place it fits, not where the player picks.
  - Combat dice show only as status-line totals.

  Step 4 leftovers
  - None of the 50 real haunts is written.
  - No task roll (a stat roll that adds to a counter), and no card effect that touches a counter.
  - Not modelled: other face-down tokens, written notes and heirs, carry limits, room collapse and flooding, area attacks, grabs, mind control, and a track with an owner.
  - The carries and explores monster flags are stored but unused.
  - The screen's elevator pick (Pick::Spot) doesn't ask which player is clicking. Only pick_by enforces the traitor-only rule.

  Start with RULES.md. Its "Still not wired" and "Next" sections are the live task list.



make sure all items, events, and omens have art
make sure in general that there are no missing sprites for anything


I'd like to replace all the existing events in data.toml with assets/scans/ocr/cards-event.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used
MAYBE ALREADY DONE, CHECK FIRST


I'd like to replace all the existing items in data.toml with assets/scans/ocr/cards-item.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used
we need to support combat and weapons here so the weapon cards make sense
MAYBE ALREADY DONE, CHECK FIRST

assets/scans/ocr/cards-omen.toml
implement the haunt, add omen cards
MAYBE ALREADY DONE, AT LEAST THE OMEN CARDS, CHECK FIRST


event log
view all cards drawn, dice rolls and their results, items gained or lost, etc.
if a person gained or lost stats the previouis, delta, and new values should all be part of the event log (e.g. "<Character> gained 1 might (2 -> 3)")
if a person died that's an event too


debug/cheat mode that lets you force any particular option on a dice roll


need the ability to re-read room text, or previous event card text
e.g. click on a room and see all the cards that came from it, events, items, or omens, and review them
for items or omens show what character got those things, and where they are now


undo/redo on top of the event log
only if debug/cheat mode is enabled?


keep track of players as well as characters
different players control different characters?
shared-screen, multiple players on one computer
network play, multiple players across multiple computers
when multiple players are at the same screen give a warning before giving private info, like haunt details to others can look away