in flight:



todo:

currently we have a client-server architecture, but we only support one client and the server is local
we should also support a proper server and multiple clients at once
each client (or seat) can should be able to support 0 or more characters, as long as the restrictions on number of total characters are met across all clients
we'll need to make sure that hidden information is preserved in multi-seat mode the same as it is for single seat mode
e.g. if a particular seat has no traitor characters, and we're presenting private information for traitors we can display something on screen like "traitors are receiving information, please wait"
when information is being displayed that relates to another seat taking action that won't be dismissable, and it will dismiss automatically when the other seat completes their action
we don't need to be robust to disconnects yet, if a seat disconnects we can just warn everybody and prevent the game from continuing


I have the omen card "mask"
I open up my items menu
the mask shows up with only the text "Once a turn: a sanity check."
when I click on "use" I now get the full item card, with a description of the full item
however, now that I can see the full text of the item, I can't change my mind and not use it, I must roll
there needs to be some way to see the item (or omen in this case) card without using it
I want hovering over the "mask" entry in the item list to produce hover text identical to the item card text
this hover should appear anywhere on that line, the item sprite, or the text, or over the buttons like "use" or "drop"


replace local storage with something that doesn't have as tight of a storage limit
indexeddb?