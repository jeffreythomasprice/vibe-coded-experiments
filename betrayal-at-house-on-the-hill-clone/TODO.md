in flight:


todo:

once you enable cheat mode we remember that cheat mode was enabled
even if you later turn it off the game remembers that cheat mode was enabled
whether cheat mode is enabled now, and whether it was ever enabled are shown on the info screen, and at the end of the game in the victory screen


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


movement still feels slow and hard to track when zoomed out


omen bite
"Attack rolled 5; You rolled 4"
except I only rolled once, and I only saw one set of dice
all dice rolls should be public and have a button, there should hav been two dice roll buttons involved here, and two visible sets of dice here


it's hard to see who is the active player and where they are
maybe highlight all players all the time?
maybe big arrow pointing at active player?