in flight:


todo:

currently we have a client-server architecture, but we only support one client and the server is local
we should also support a proper server and multiple clients at once
each client (or seat) can should be able to support 0 or more characters, as long as the restrictions on number of total characters are met across all clients
we'll need to make sure that hidden information is preserved in multi-seat mode the same as it is for single seat mode
e.g. if a particular seat has no traitor characters, and we're presenting private information for traitors we can display something on screen like "traitors are receiving information, please wait"
when information is being displayed that relates to another seat taking action that won't be dismissable, and it will dismiss automatically when the other seat completes their action
we don't need to be robust to disconnects yet, if a seat disconnects we can just warn everybody and prevent the game from continuing


we have a replay mechanism that is used for both moving to specific places on the event log timeline with cheat mode, and for reloading a saved game
theoretically this slows down when the event log grows big enough
let's see if we can mitigate that by having the option to take a bigger or more complete snapshot periodically at some events
the goal would be that we start from the most recent snapshot and only replay events after that
we'll take such a snapshot every X turns, where X is a constant somewhere
this will obviously need more storage space to hold the whole save game, because we have to take these snapshots
let's do some experiments first to see if we can determine a good value for X
we can run a bunch of simulated games using the simulate tool, of various numbers of total simulated turns, and using various values for X, and then measure how big the resulting save file would be when stored as a save file in the browser
we can then graph the results and try to guess a good value for X
we should make sure the number of simulated turns covers a good range, e.g. some games are just a few turns, some games are hundreds of turns
once we have this in place, moving to an event on the log or reloading a save game should be very quick in all cases, because we'll always by max X turns worth of events to replay from a snapshot