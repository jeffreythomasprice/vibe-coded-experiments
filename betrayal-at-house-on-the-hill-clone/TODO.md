in flight:



todo:

to test:
- placing a room as part of a haunt or when a monster discovers a room should show the placeholder and use Q and E to rotate instead of buttons by the end turn button
- heroes that have escaped should have a special escaped status and icon instead of looking dead


debug/cheat mode
togglable via a checkbox in the options menu, defaults to off, turning it on presents a confirmation modal asking are you sure
if enabled lets you:
- force any option on a dice roll instead of rolling
- undo/redo from the event log, or go directly back to a particular event
	- this could be the beginning of a turn
	- it could also be a particular decision made in a modal, or right before some dice roll looking at the modal that presented the options


currently we have a client-server architecture, but we only support one client and the server is local
we should also support a proper server and multiple clients at once
each client (or seat) can should be able to support 0 or more characters, as long as the restrictions on number of total characters are met across all clients
we'll need to make sure that hidden information is preserved in multi-seat mode the same as it is for single seat mode
e.g. if a particular seat has no traitor characters, and we're presenting private information for traitors we can display something on screen like "traitors are receiving information, please wait"
when information is being displayed that relates to another seat taking action that won't be dismissable, and it will dismiss automatically when the other seat completes their action
we don't need to be robust to disconnects yet, if a seat disconnects we can just warn everybody and prevent the game from continuing


I want to host this in an s3 bucket, and put a cloudfront distribution in front of it with a new subdomain on a domain I own.

This should look similar to how this gets hosted: ../exalted-battle-wheel/
I want a similar deployment scripts and README.md instructions to how that project worked. However, that other project included a backend so it's deployment process is more complicated. This project will only involve the frontend parts.

The domain name should be: betrayal.jeffrey.lol
