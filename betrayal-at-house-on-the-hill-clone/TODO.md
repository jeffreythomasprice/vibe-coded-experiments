in flight:

I want to OCR assets/scans/raw/book-core.pdf
We should do this in two stages:
1. clip and re-save a version of this pdf that cleanly has one properly rotated page per page of the pdf; currently the scan has a front cover, then each page with a portion of it's opposite page in the same image, then finally the back cover; we should clip one page out of each graphic and rotate as needed to get a clean pdf
2. OCR each page of the pdf and produce a markdown file with the content

We should preserve the methodology into a new markdown file in this repo to help describe the process when we have to do this again for the other rulebooks in the set.


todo:

I'd like to replace all the existing events in data.toml with assets/scans/ocr/cards-event.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used


I'd like to replace all the existing items in data.toml with assets/scans/ocr/cards-item.toml
this means generating new images for any new graphics needed
we can throw out any old data, or any images that are no longer used
we need to support combat and weapons here so the weapon cards make sense


assets/scans/ocr/cards-omen.toml
implement the haunt, add omen cards


scan secrets of survival
OCR secrets of survival
scan traitor's tome
OCR traitor's tome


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