in flight:

The minimum number of characters playing should be enforced based on the game rules, not just minimum 1. So at least 2 or 3?


todo:


when making a haunt roll we should show the dice and a roll button, then animate the dice, just like we do for stat checks
ideally use the same UI code for dice rolling
we should also show on screen text that describes how many omens have been revealed so far, and what the user is trying to get on the dice to avoid the haunt


We should mark rooms that have "tokens" in them. e.g. the "A moment of hope" event places a "blessing token" in a room. We can see that this happened by right clicking on the room, but it would be nice to visually see the blessing token on the perimeter of the room somewhere. We should generate sprites for all the token types and place them in or on the room as appropriate. Monster mobs that use tokens could get a mob sprite with movement and idle animation, while permanent effects (like the "blessing token") get an icon on the perimeter. Hovering over any perimeter icon, monster mob, or player mob should produce some hover text explaining what it is you're hovering over.


make sure all items, events, and omens have art
make sure in general that there are no missing sprites for anything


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


debug/cheat mode, turn it on when starting a new game via a checkbox
if enabled lets you:
- force any option on a dice roll instead of rolling
- undo/redo from the event log, or go directly back to a particular event


keep track of players as well as characters
different players control different characters?
shared-screen, multiple players on one computer
network play, multiple players across multiple computers
when multiple players are at the same screen give a warning before giving private info, like haunt details to others can look away