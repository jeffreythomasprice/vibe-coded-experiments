in flight:

previous attempt to fix all of HAUNT_FIXES.md
● All the items in HAUNT_FIXES.md are done. I re-ran the tests myself at the end: 603 passed, none failed. The last batch also reported clean fmt and clippy, a successful trunk build, and
  600 simulated games across all 50 haunts with no panics or stalls.

  Nothing has been tried in a browser. That's the main gap, especially for the invisible traitor's hold-P peek and the many new buttons and prompts. Some new behaviour also has no test, so
  passing tests don't show every fix is right.

  Calls worth checking, where the book was silent or I had to approximate:
  - Invisible traitor: they no longer slow heroes, and are shown only while P is held.
  - 35, Small Change: leaving a room costs small explorers one extra move, instead of halving Speed.
  - 39, The Heir: asking the traitor about an Assassin puts up a pass-the-screen cover, so the heroes learn one is there.
  - 43, Star-Sickness: a willing traitor who takes the Serum dies.
  - 46, The Feast: you can lead a Victim only before moving, and it costs no Speed.
  - 49, You Wear It Well: Souls pass through walls with a button rather than by walking.
  - Every haunt: a computer-moved monster with several possible targets now picks one at random.

  Still different from the books: some smaller gaps remain, noted in RULES.md. For example, the Demon fights in 28 and the domination rolls in 30 can't use roll aids.

  Balance: heroes won only 48 of the 600 simulated games, and none in 34 haunts. The simulated players move at random and there's no earlier run to compare with, so this may mean nothing.
  Playing a few of those haunts yourself would tell you more.


todo:

remove HAUNT_FIXES.md


event log
view all cards drawn, dice rolls and their results, items or omens gained or lost, etc.
if a person gained or lost stats the previouis, delta, and new values should all be part of the event log (e.g. "<Character> gained 1 might (2 -> 3)")
if a person died that's an event too
haunt effects should be in the event log, some of which may be specific to that kind of haunt (e.g. "The dragon did X" or "The players found 1 of 4 clues")
this may overlap with out the haunt simulator tool records it's log, if possible we should make a very thorough event log system and use it for both purposes: in game and haunt simulator


debug/cheat mode, turn it on when starting a new game via a checkbox
if enabled lets you:
- force any option on a dice roll instead of rolling
- undo/redo from the event log, or go directly back to a particular event


keep track of players as well as characters
different players control different characters?
shared-screen, multiple players on one computer
network play, multiple players across multiple computers
when multiple players are at the same screen give a warning before giving private info, like haunt details to others can look away