in flight:


todo:

make sure all items, events, omens, mob sprites, etc. have art
make sure in general that there are no missing sprites for anything
ideally monster mobs have similar movement mechanics as players, so they need idle and movement sprites too


notes from when we implemented the haunts:
  Where it differs from the books or the plan
  - Many haunts have a simplification, marked ⚠️  in RULES.md. For example, haunts 18 and 22 pick which rooms collapse or burn, and haunt 34 uses a roll table I made up for taking keys.
  - Secrecy relies on people not looking at the shared screen. An invisible traitor's figure is hidden, but the outlines of rooms they can reach still show where they are.
  - Hovering over a monster doesn't show its stats, and the only status mark on monsters is "stunned".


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