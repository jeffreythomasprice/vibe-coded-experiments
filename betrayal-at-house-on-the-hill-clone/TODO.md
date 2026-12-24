in flight:




todo:

common UI elements
make sure we have common UI code for all places that use it, and don't duplicate UI code as much as possible
e.g. dice rolls (both the final results and animations), dialog boxes with various buttons on the bottom, etc.
if we do end up with multiple ways to draw similar things we should de-duplicate as much as possible


make sure all items, events, and omens have art
make sure in general that there are no missing sprites for anything


I'd like to replace all the existing events in data.toml with assets/scans/ocr/cards-event.toml, and all the existing items in data.toml with assets/scans/ocr/cards-item.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used
note that previous tasks may have already done this, or done most of this, we should check and see what remains to be done


I'd like to implement all the omens, and all the haunts. We'll need to add to data.toml, and/or any new code required to implement haunt mechanics. See the list of omen cards in assets/scans/ocr/cards-omen.toml, and the 2 books that deal with the various rules for each haunt in assets/scans/ocr/book-secrets-of-survival.md and assets/scans/ocr/book-traitors-tome.md


event log
view all cards drawn, dice rolls and their results, items gained or lost, etc.
if a person gained or lost stats the previouis, delta, and new values should all be part of the event log (e.g. "<Character> gained 1 might (2 -> 3)")
if a person died that's an event too


debug/cheat mode that lets you force any particular option on a dice roll


need the ability to re-read room text, or previous event card text
e.g. click on a room and see all the cards that came from it, events, items, or omens, and review them
for items or omens show what character got those things, and where they are now


rooms that have no effect should still say that with a popup, e.g. "Nothing in this room"


undo/redo on top of the event log
only if debug/cheat mode is enabled?


keep track of players as well as characters
different players control different characters?
shared-screen, multiple players on one computer
network play, multiple players across multiple computers
when multiple players are at the same screen give a warning before giving private info, like haunt details to others can look away