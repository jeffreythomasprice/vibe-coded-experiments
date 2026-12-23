in flight:


todo:

assets/scans/ocr/rooms.toml
replace or augment our existing
flag existing with a type = "custom" and ignore them for now


assets/scans/ocr/characters.toml
replace or augment our existing
flag existing with a type = "custom" and ignore them for now
generate new portraits and sprites for all characters
make sure our stat tracks are sufficiently flexible to accomodate the fixed stat tracks used by all the base game characters


assets/scans/ocr/cards-event.toml
replace or augment our existing
flag existing with a type = "custom" and ignore them for now

assets/scans/ocr/cards-item.toml
replace or augment our existing
flag existing with a type = "custom" and ignore them for now
we need to support combat and weapons here


assets/scans/ocr/cards-omen.toml
implement the haunt, add omen cards


scan the books
OCR the books


event log
view all cards drawn, dice rolls and their results, items gained or lost, etc.
if a person gained or lost stats the previouis, delta, and new values should all be part of the event log (e.g. "<Character> gained 1 might (2 -> 3)")
if a person died that's an event too


combat


weapons and combat cards
this means we probably have more item cards than the original game, because we generated a bunch and then added weapons on top
if there are now very similar items we can merge or de-duplicate


several event cards should move somebody to the basement
we can ignore the basement at the start and only put it's first room down when a card is drawn the teleports the user to the basement
some of this events leave a stair or secret passage behind that connects the two rooms, some are one-way teleports
some cards leave the one-way teleport behind in the other room, some are one-time use
