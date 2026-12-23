in flight:



todo:

I'd like to replace all of our characters with assets/scans/ocr/characters.toml

We need to make sure that we acomodate the original game's fixed stat tracks in our system. Our characters should use the original stat tracks instead of randomizing. We can keep our existing randomization code for future expansion, but no data will use.

This means we should regenerate all portrait and sprite images for these characters. Use the existing image gen pipelines, e.g. to get good idle and walk animations and the preserve the style. The existing reference images can be kept and re-used. We can throw out old portraits and sprites that won't be used any more. Deleting some files as part of this task is fine.


I'd like to replace all the existing events in data.toml with assets/scans/ocr/cards-event.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used


I'd like to replace all the existing items in data.toml with assets/scans/ocr/cards-item.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used
we need to support combat and weapons here so the weapon cards make sense


assets/scans/ocr/cards-omen.toml
implement the haunt, add omen cards


scan rule book
OCR rule book
scan secrets of survival
OCR secrets of survival
scan traitor's tome
OCR traitor's tome


event log
view all cards drawn, dice rolls and their results, items gained or lost, etc.
if a person gained or lost stats the previouis, delta, and new values should all be part of the event log (e.g. "<Character> gained 1 might (2 -> 3)")
if a person died that's an event too


debug mode that lets you force any particular option on a dice roll


need the ability to re-read room text, or previous event card text
e.g. click on a room and see all the cards that came from it, events, items, or omens, and review them
for items or omens show what character got those things, and where they are now