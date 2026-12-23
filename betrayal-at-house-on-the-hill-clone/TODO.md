in flight:

it's not obvious what just happened when a dialog dismisses
e.g. we ride the mystic elevator, we roll, and then the dialog dismisses
the user is now expected to click on a location to place the elevator, but we don't get to see the roll or what option was selected
it does say at the bottom of the screen now "Click a lit place for the room to move to (esc: cancel)", which helps, and once we select we get the card dialog and dice rolls back, but while selecting it's confusing
how about we show the dice roll and the option that this selected next the the text prompting the user to "Click a lit place..."

related, once you've rolled for mystic elevator you have to move it
the only way you could ignore the roll would be if it required you to move to a floor and there are no valid locations to move to
even if you roll the same floor you're on, you have to move the elevator unless there are literally no valid locations on that floor
so "esc: cancel" shouldn't be an option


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