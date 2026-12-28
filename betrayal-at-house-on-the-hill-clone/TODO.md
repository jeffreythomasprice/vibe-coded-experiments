in flight:

things like "ask the spirit board" or "grope for the traitor" when dealing with the invisible traitor haunt should be dice rolls, but it looks like we just skip the dice roll graphics and just show "there is nothing here" or similar
we should always show dice rolls whenever that is being used for random chance in all circumstances, including giving the player a button to press to roll dice


todo:

sometimes development of new features take a very long time
I suspect a lot of time is taken up by long runs of stuff like `cargo run -q --profile simulate -p simulate -- ...`, but it could be general rust compile speed slowness too.
Anything we can do to cut down on overhead and make future modifications quicker? This may involve changes to our build process, or tools, or just advice for future development work we can save in CLAUDE.md.


needs testing:
- starting the haunt should clearly identify who is the traitor, and the "Pass to X" screens should clearly identify which characters are involved
- end game screen
- various non-stat-check rolls also present dice, e.g. random haunt nonsense, attacks


when a dialog is really long we currently put a "more" and "back" button
it would be nice instead if we supported a scrollbar and had the text be scrollable, either either clicking or dragging on the scrollbar in the right place, or via the mouse wheel
then we can get rid of the "more" and "back" buttons


when automatically panning the camera we should double the pan speed


when using the spirit board it shows the item card (good) and the name of the room on top (also good), but doesn't give the full details of that room
we should also show the room on top as another modal dialog
maybe we can show spirit board and the next room side by side, spirit board on the left and the next room on the right, in one big modal, with a single "Continue" button below


when we have items we could potentially use, we should show a "Use Item" button next to the "End Turn" button
this could present a modal dialog with all the items we have that are usable and we could click on them
this modal could also have the "drop item" button next to each
currently when you hover over a portrait you see the list of items, clicking on items here enters an item interaction mode where they can either use or drop an item; let's replace this mechanic with a link to the new item modal
now, clicking on an item sprite in the character portrait hover actually just trigger the item interaction modal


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


currently we have a client-server architecture, but we only support one client and the server is local
we should also support a proper server and multiple clients at once
each client (or seat) can should be able to support 0 or more characters, as long as the restrictions on number of total characters are met across all clients
we'll need to make sure that hidden information is preserved in multi-seat mode the same as it is for single seat mode
e.g. if a particular seat has no traitor characters, and we're presenting private information for traitors we can display something on screen like "traitors are receiving information, please wait"
when information is being displayed that relates to another seat taking action that won't be dismissable, and it will dismiss automatically when the other seat completes their action
we don't need to be robust to disconnects yet, if a seat disconnects we can just warn everybody and prevent the game from continuing


hosting