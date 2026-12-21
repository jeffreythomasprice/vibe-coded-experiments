in flight:

I want to introduce a turn-based gameplay mechanism. There will be two phases.

When the program first launches it's in phase 1: character selection. We should present a grid of the possible characters via their portraits. The user should be required to select at least one portrait. Selected portraits can be highlighted. Clicking again unselects. There will be a button to start the game, beginning phase 2.

At the start of phase 2 the order of the characters is randomized. The portraits playing are shown at the top of the screen. The current character acting will be on the left, the next character with be to their right, and so on. When the turn advances the portraits will update to indicate the new current, next, etc. The current character will get a bit of text below it saying "Active". The action to take will be to place the next room. The current character will then move to a random location in that new room automatically. A character is allowed to move to an existing placed room, but again this moves to a random location in that room, not the specific location the player clicked. The turn only advances when the player places a new room for that character.

We should remove the left-click-to-move mechanism. The only way to move is to click on rooms, or to place new rooms, and you always get a random valid location in that room.

We can still end when there are no viable rooms to place.


todo:

proper ui with focus, tab focus, keyboard input in text boxes, buttons
make sure existing code uses these elements whenever relevant, e.g. the character selection screen start button should be a proper UI button


idle movement, wander around the room they're in


mark characters positions on the minimap
click on a character's portrait to go directly to them


event and item cards


stats
