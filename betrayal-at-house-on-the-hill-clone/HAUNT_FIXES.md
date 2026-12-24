# Haunt fixes for review

A working list, not committed. All of it comes from reading the code against `haunt_pages`;
nothing was run. Sizes: S, M, L. **?** marks a decision for you. *(inferred)* marks a
finding not traced to the end.

## Framework (affects several haunts)

| ID | Problem | Size |
|---|---|---|
| F1 | A monster that attacks and loses is never stunned, and haunts are not told of the fight (`game/combat.rs` `monster_attacks`). Affects 1, 12, 15, 21, 23, 28 at least | S-M DONE |
| F2 | Dead players get no turns (`game/haunt.rs`), so timers on their turn stop: 43 disease, 44 aging, 22 collapse, 30 sun *(34, 16, 18 inferred)* | M DONE |
| F3 | A hero can make several different task rolls in one turn: `once = "game"` actions never check the limit (8, 22, 38) | S DONE |
| F4 | An auto-moved monster sharing a room with a hero never moves; it should always get 1 space (10, 12, 47) | S-M DONE |
| F5 | The front door is hardcoded to 6+ (`haunts/door.rs`). Book: 18 is 4+, 46 is 5+. Check the other users | S DONE |
| F6 | **?** Monsters attack with the victim's weakest trait (deliberate, tested). The book says Might for the Mummy and the Dragon bite. Set a trait per monster; decide those where the book is silent | S DONE |

## Invisible traitor (41) and general UI

| ID | Problem | Size |
|---|---|---|
| 41a | Reach outlines and figure show on the traitor's turn. Show only while a "peek" key is held DONE | M |
| 41b | Clicking their portrait centers on them, even on a hero's turn DONE | S |
| 41c | The view is left where they ended their turn. Restore it behind a cover DONE | S |
| 41d | **?** Heroes pay extra movement to leave the traitor's room, giving it away. Proposed: don't count them DONE | S |
| 41e | No weapon attacks either way, including the Revolver DONE | S-M |
| 41f | Heroes slow the traitor; the book says they don't DONE | S |
| 41g | Skull and Spirit Board tracking missing; the Knowledge roll doesn't give the exit used DONE | M |
| UI1 | Monster hover lacks other effects, such as being held by the Music Box DONE | S |

## By haunt

### 1, The Mummy Walks
- 1a (M) The secret passage on a 0-1 roll is missing entirely (the note implies it is only limited). DONE
- 1b (S) "Must attack" not enforced. (Attack trait: F6.) DONE
- 1c (S) Banishing requires the attacker to hold the Book; any hero in the room with it should do. DONE
- 1d (S) The Girl drops as a pile item instead of being taken on entry *(inferred)*. DONE
- 1e (S) The traitor can only hand over the Girl, Ring and Holy Symbol; a 2+ steal is automatic, not a choice. DONE

### 5, Teenage Lycanthrope
- 5a (M) Halved Werewolf damage missing. DONE
- 5b (S) Werewolf explorers can use the elevator. DONE
- 5c (S) Bonus points are dealt round-robin, not chosen. DONE
- Note is partly wrong: the skull protection is done; the "shared win" is only naming. DONE

### 8, Wail of the Banshee
- 8a (S) Any Spirit Board holder is immune; only the traitor should be. DONE
- 8b (S) Mode 2 with only left or right always goes left, not random. DONE
- 8c (M-L) The game makes the traitor's choices: first room, placement, steering, stairs and facing. DONE

### 10, Family Gathering
- 10a (S) A zombie trapped mid-move keeps walking and may attack. DONE
- 10b (M) Zombies are fully automatic; the traitor should move each until it sees a hero. DONE
- Note is wrong: neither book has dead heroes becoming zombies. Remove it. DONE

### 12, Fleshwalkers
- 12a (M) A dead player doesn't control their twin. DONE
- 12b (S) The revealer appears to go first; should be the player to their left *(inferred)*. DONE
- 12c (S) Trait drain skipped on ties, distance losses and fights the twin starts and loses. DONE
- 12d (S) Twins pick the first eligible hero, not a random one. DONE
- 12e (S) You can't take the Crystal Ball on your own turn. DONE

### 15, Here There Be Dragons
- 15a (M) Can't discard items to reduce fire damage. DONE
- 15b (M) Antique Armor: no full turn to put on, remove or pass; can also wear Armor *(inferred)*. DONE
- 15c **?** Does the Shield's fire immunity cover room and card fire, or only the breath (as now)? DONE (Furnace Room, Burning Man and the breath)

### 16, The Phantom's Embrace
- 16a (M) The hero isn't made to fight at once. DONE
- 16b (S) A tied attack doesn't make the Phantom flee. DONE
- 16c (S) With the basement explored, the room is random; the traitor should choose. DONE
- 16d (S) The "no repeat room until each has a token" list never resets. DONE
- 16e **?** (S) The bomb track stops if the traitor dies. DONE (the track now moves; with F2)

### 18, United We Stand
- 18a (M) The game chooses which room burns. **?** The book doesn't say who; proposed: the player ending their turn (the traitor for their own). DONE
- 18b (M) The Ring attack should move the traitor instead of damaging them. DONE
- 18c (S) Dynamite should stun the traitor for a turn *(inferred that no generic rule does)*. DONE
- 18d (S) The Balcony is missing from the places to pull heroes back in. DONE
- 18e (S) Traitor's Might is raised to 5 but never lowered to it. DONE
- 18f (S) If the hero who set the furnace dies, it never explodes. (Door 4+: F5.) DONE (with F2)

### 21, House of the Living Dead
- 21a (M-L) Dead heroes do rise (the note is wrong), but their player neither controls the zombie nor shares the win. DONE (moved by their player in the monster turn, not on their own turn)
- 21b (M) Drawing 3 items and keeping 1 is missing. DONE
- 21c (S) The Medallion check uses the active player, not who is fighting the Lord. DONE
- 21d (S-M) The Zombie Lord can't use the elevator *(inferred)*. DONE

### 22, The Abyss Gazes Back
- 22a (M) The game chooses which rooms collapse. **?** The traitor page says the player ending their turn, the heroes' page says the traitor tells them. Proposed: the player. DONE
- 22b (S) The traitor should choose the starting room. DONE
- 22c (M) The traitor, drawing an event in the basement, can't search for Secret Stairs or Passage. DONE
- 22d (S) Sacrificing the Holy Symbol should need a connecting door. DONE
- 22e (S) The next floor should start at an unoccupied room with an unexplored door. (Dead traitor: F2.) DONE

### 23, Tentacled Horror
- 23a (S) A grabbed hero who ties or loses should have their turn end. DONE
- 23b (S-M) A freed hero should pay 2 per room for the rest of the turn. DONE
- 23c (S) Dynamite stuns a Sucker but doesn't free the hero. DONE
- 23d (S) A grabbed hero can still use items *(inferred)*. DONE
- 23e (M) The game chooses the Head and Arm rooms, not the traitor. DONE
- 23f (S) A Sucker in the Elevator should stop it. DONE
- 23g **?** Invented rule: an omen draw gives the Crystal Ball while the Head is unfound. Keep or remove. DONE (removed: haunt 23 starts from the Crystal Ball, so a hero holds it or it is on the floor)

### 24, Fly Away Home
- 24a (M) The game moves the bats. DONE
- 24b (S) New bats can't move the turn they arrive. DONE
- 24c (S-M) The traitor should choose starting and extra-bat rooms. DONE
- 24d (S) Swatting ignores weapons. DONE
- 24e (S) Music hobby bonus missing. DONE
- 24f **?** Does a failed swat hurt the hero? Do unattached bats die when beaten (as now)? DONE (a failed swat hurts as a lost attack does; bats still die when beaten)

### 25, Voodoo
- 25a (M-L) Explorers shouldn't stop at new symbol rooms; they draw where they end their move. DONE
- 25b (S) You can only search the ten doll rooms, not any room. DONE
- 25c (M) The game picks the dolls and rooms. DONE
- 25d (S) Clues can't be heard again; effect quotes are never shown. DONE
- 25e **?** Do dolls stop acting when the traitor dies (as now)? DONE (the dolls keep working)
- Note is partly wrong: clues are meant to be read aloud. DONE

### 28, Ring of King Solomon
- 28a (L) Controlled Demons should move and fight Demons or the traitor. DONE
- 28b (S) A Demon takes the Ring on any win; should need 2+ physical. DONE
- 28c (S) A Demon drops the Ring when stunned; only a 2+ steal should recover it. DONE
- 28d (S) Demons pick up every item pile. DONE
- 28e (S) Revolver and Dynamite can defeat or stun the Lord despite immunity. DONE
- 28f (S) The traitor should choose the portal room. DONE
- 28g (S) Once F1 is done, a Demon's own lost attack must not make it controlled. DONE
- 28h **?** Demons roll to move; the book says full speed. DONE

### 30, Tomb of Dracula
- 30a (M) Holy Symbol doesn't push Vampires back. DONE
- 30b (L) Domination is an automatic extra attack with an automatic contest. It should be an optional way of attacking, for turned Vampires and the traitor too, with an optional pull. DONE
- 30c (S-M) The ward roll uses 6 dice for both vampires (Bride should be 4), and never checks the traitor or turned Vampires. DONE
- 30d (S) Tomb distance is measured from one hero, not the closest *(inferred)*. (Sun: F2.) DONE

### 31, Airborne
- 31a (S-M) Heroes don't slow each other. DONE
- 31b (S) Jumping can be retried in the same turn. DONE
- 31c (S) A hero can pick up a second Parachute. DONE
- 31d (S-M) Falls and the elevator can still go to the removed basement *(inferred)*. DONE

### 32, Lost
- 32a (L) The house isn't rearranged. DONE
- 32b (S) Music hobby bonus missing. DONE
- 32c (S-M) Poison damage comes off the highest trait; the hero should split it. DONE

### 35, Small Change (note badly understates it)
- 35a (L) No plane Speed 5 flight, pick-up roll or crash. DONE
- 35b (S) Passengers can walk off and still count as aboard. DONE
- 35c (S) Cats can't attack those aboard even on the ground. DONE
- 35d (M) The plane can't be knocked down. DONE
- 35e (S) Flying heroes can use any weapon. DONE
- 35f (S) The traitor isn't shrunk. DONE
- 35g (M) Small-size rules missing: stairs roll, no Collapsed Room or elevator, no Gallery, Gymnasium or Vault effects. DONE
- 35h **?** "A doorway is a space" is done by halving Speed. Keep, or charge 2 per door? DONE

### 38, Hellbeasts
- 38a (S) Breeding uses a separate roll from movement. DONE
- 38b (S) Damage is rolled per hero, not once per room. DONE
- 38c (S) The traitor should move the Firebats *(inferred)*. (Task rolls: F3.) DONE

### 39, The Heir
- 39a (S-M) Assassins strike by themselves. DONE
- 39b (M) The other heroes are never shown who the heir is. DONE
- 39c (M) The traitor should place the Statuary Corridor; it is random. DONE
- 39d **?** Do new Assassins arrive after the traitor dies (currently not)? DONE

### 42, Comes the Hero
- 42a (S) Explorers slow the traitor. DONE
- 42b (M) Traits can still rise or fall from gains and card losses. DONE
- 42c (M) Any hero death leaves a corpse; it should be the traitor's weapon sacrifice. DONE
- 42d (M) The Statue strike ignores weapons and roll aids. DONE
- 42e (S) Cards can still steal items *(inferred)*. DONE
- 42f **?** Can heroes pick up the corpse? DONE

### 43, The Star-Sickness
- 43a (S) The hidden traitor never rolls for herbs, which also gives them away. DONE
- 43b (S) Heroes win with a living uninoculated traitor. DONE
- 43c (M) Token exchange is optional and open to the inoculated; it should be mandatory and not. DONE
- 43d (M) Injection needs no consent and kills a hidden traitor (a free test). No forced injection by Speed attack; Aliens can't be injected. **?** What does a willing traitor's injection do? DONE
- 43e (M) A dead traitor becomes the Alien at once; should skip a turn and be injectable. DONE
- 43f (S) The Book helps only if the brewer holds it. DONE
- 43g (S) "Most recent traitor loses" missing. (Disease: F2.) DONE
- Note is partly wrong: "highest trait is lost" belongs to 44 only. DONE

### 44, Death Doth Find Us All
- 44a (M) Trait losses come off the highest automatically. DONE
- 44b (M) The traitor's 3 dice on a death are dealt round-robin; uses its own seeded RNG. DONE
- 44c (S) The traitor can still steal the Medallion off a hero. (Aging: F2.) DONE

### 46, The Feast (note badly understates it)
- 46a (M) Victims move randomly at round end, not at the start of the turn left of the traitor, 2 rooms ahead then left. DONE
- 46b (M) Feasting: freaks can't, dead heroes can't be eaten, and it doesn't take the whole turn. DONE
- 46c (M) Escape: the Victim leaves but the hero stays; an escaped hero can't return. DONE
- 46d (S-M) Freaks attack before moving, and can also hit a hero that turn. (Door 5+: F5.) DONE
- 46e **?** Leading works any time in the turn. Start only? Do the 2 rooms cost Speed? DONE

### 47, Worm Ouroboros
- 47a (L) Heads can't discover rooms, so 16 body tokens may be out of reach. DONE
- 47b (S) Heads spawn in the traitor's room, not the reveal room. DONE
- 47c (S) Body tokens don't slow heroes. DONE
- 47d (S) Heads can probably use stairs, passages and the elevator *(inferred)*. (Stuck heads: F4.) DONE

### 49, You Wear It Well
- 49a (S) Bug: a body strike checks for death before the damage lands, so a destroyed Soul's body stays usable. DONE
- 49b (S-M) Souls can give and pick up items; a destroyed Soul's items drop. DONE
- 49c (M) Physical room text affects Souls; physical damage isn't turned mental. DONE
- 49d (M) Souls can't pass through walls or use the Coal Chute, Collapsed Room and Gallery freely. DONE
- 49e (S) The traitor isn't stunned by a Soul's mental win. DONE
- 49f **?** "Starting Sanity" is the value when the haunt began, not the printed one. DONE

### 50, Treasure Hunt
- 50a (S) Clue 15 skips outside-window rooms. DONE
- 50b (S) The basement should collapse as soon as the ground floor is gone. DONE
- 50c (S-M) Traps 17-20 are forced physical with no choice; 20 should be optional. DONE
- 50d (S) Extra clues from 20 never trigger traps, and don't come from rooms. DONE
- 50e (M) Clues can't be traded or stolen. DONE
- 50f (S) Combat can reduce a trait to the skull. DONE
- 50g (S) The end screen says "the heroes win" though one hero wins. DONE
- 50h **?** Who picks the collapsing room (random now)? DONE

## Guillotines (34)

The note's "invented roll table" is wrong: the rolls match the book, and using 2 keys is right.
- 34a (S) A failed Attic, Junk Room or Pentagram Chamber roll should cost the stat. DONE
- 34b (S) The Gallery key needs the jump to the Ballroom. DONE
- 34c (S) The Vault key needs the vault open. DONE

## Docs

- D1 (S) Correct the `RULES.md` notes for 1, 5, 10, 21, 25, 34, 35, 43, 46, and update the rest as fixes land. DONE
- D2 (S) `RULES.md` still says monsters are numbered markers with no art that the traitor can't move. DONE
