in flight:




todo:

needs testing:
- starting the haunt should clearly identify who is the traitor, and the "Pass to X" screens should clearly identify which characters are involved
- end game screen
- various non-stat-check rolls also present dice, e.g. random haunt nonsense, attacks
- big dialogs with scrollbars, e.g. maybe haunt text
- spirit board should show the room preview too
- item button next to end turn, clicking on items in portrait shows the same item menu; can use, drop, or give items
- space ends turn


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