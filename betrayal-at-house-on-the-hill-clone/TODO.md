in flight:


todo:

read and make sure we support all game mechanics
assets/scans/ocr/book-core.md
assets/scans/ocr/book-secrets-of-survival.md
assets/scans/ocr/book-traitors-tome.md


I'd like to replace all the existing events in data.toml with assets/scans/ocr/cards-event.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used


I'd like to replace all the existing items in data.toml with assets/scans/ocr/cards-item.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used
we need to support combat and weapons here so the weapon cards make sense


assets/scans/ocr/cards-omen.toml
implement the haunt, add omen cards


event log
view all cards drawn, dice rolls and their results, items gained or lost, etc.
if a person gained or lost stats the previouis, delta, and new values should all be part of the event log (e.g. "<Character> gained 1 might (2 -> 3)")
if a person died that's an event too


debug/cheat mode that lets you force any particular option on a dice roll


need the ability to re-read room text, or previous event card text
e.g. click on a room and see all the cards that came from it, events, items, or omens, and review them
for items or omens show what character got those things, and where they are now


undo/redo on top of the event log
only if debug/cheat mode is enabled?


keep track of players as well as characters
different players control different characters?
shared-screen, multiple players on one computer
network play, multiple players across multiple computers
when multiple players are at the same screen give a warning before giving private info, like haunt details to others can look away