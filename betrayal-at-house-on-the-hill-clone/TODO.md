in flight:



todo:

to test:
- placing a room as part of a haunt or when a monster discovers a room should show the placeholder and use Q and E to rotate instead of buttons by the end turn button
- heroes that have escaped should have a special escaped status and icon instead of looking dead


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