# Rules coverage

The core rulebook (`assets/scans/ocr/book-core.md`), rule by rule, against the code. Page numbers are the book's.

| Mark | Meaning |
|---|---|
| ✅ | Works in the game, with a test. |
| 🧩 | Implemented as pure logic in `crates/rules` or `crates/house`, with tests, but nothing in the game calls it yet. |
| ⚠️ | In the game, but it differs from the book. Says how. |
| ❌ | Not implemented. |

The new pure rules live in `crates/rules`: `roll`, `damage`, `combat`, `haunt`, `turns`, `movement`, `piles` and `monsters`. Each takes what it needs as plain values and returns what the rules decide. The turn state lives in `rules::game::Game`, which the screen's `Map` only shows. `Game` now calls most of these modules: omens and the haunt (`game/haunt.rs`), attacks and monsters (`game/combat.rs`), items and piles (`game/items.rs`), helping others (`game/help.rs`), and rooms, links and stacks that cards ask for (`game/commands.rs`). Tests named in the rows are in `crates/rules/src/game/tests.rs` unless said otherwise.

## Setup (pp. 3–4)

| Rule | | Where |
|---|---|---|
| Each explorer has four traits on a track with a starting value and a skull | ✅ | `stats`, `data.toml` characters |
| Three decks: event, item, omen | ✅ | `Decks` has all three piles (`omens_are_dealt_from_their_own_pile`); an omen symbol draws from the omen pile and the card is held (`an_omen_card_goes_into_the_inventory_and_is_counted`) |
| The real cards | ✅ | `data.toml` holds exactly the 45 events, 22 items and 13 omens of `assets/scans/ocr/cards-*.toml`, with the printed chart thresholds (`crates/data/tests/real_cards.rs`). The invented cards are gone. See "The real deck" |
| Starting tiles: Basement Landing, Entrance Hall/Foyer/Grand Staircase, Upper Landing | ✅ | `House::new` |
| Everyone starts in the Entrance Hall | ✅ | `Game::new` |
| The explorer with the next birthday goes first, then clockwise | ✅ | `rules::turns::first_by_birthday`, used by `Game::new`. "Today" comes from the browser clock (`demo.rs`) |

## Traits and damage (p. 5)

| Rule | | Where |
|---|---|---|
| A trait stays between its lowest value and its maximum | ✅ | `stats::Track` |
| Before the haunt nobody can die: a trait stops at its lowest value | ✅ | `Holder::lethal` in `cards`; `Game::haunt_started()` is `false` until a haunt starts (`nobody_dies_before_the_haunt`) |
| After the haunt a trait at the skull kills | ✅ | `Holder::lethal`, `rules::damage::take`; `dying_on_your_own_turn_ends_it` starts a haunt first |
| Items that raise a trait past the maximum keep a note of how far "over the top" | ✅ | `Inventory`: each item remembers the steps it really moved |
| Physical damage is split between Might and Speed, mental between Sanity and Knowledge, as the player likes | ✅ | `Step::Split`, `rules::damage::shares` |
| "Take N dice of damage" rolls the dice | ✅ | `Effect::Damage` |
| Armor takes 1 off physical damage each time. The Skull lets mental damage be taken as physical | ✅ | `damage_reduction` and `mental_as_physical` on cards, applied by `Resolution` (`armor_takes_a_point_off_physical_damage`, `the_skull_lets_mental_damage_be_taken_as_physical`). `rules::damage::{reduced, kind_taken}` is the same rule as pure logic |
| "Reduce to its lowest value" never goes to the skull | 🧩 | `Track::to_lowest`, `rules::damage::lower_*` |

## On your turn (p. 6)

| Rule | | Where |
|---|---|---|
| Move up to your Speed in rooms | ✅ | `Game::grant_moves` |
| Drawing a card stops your *moving*, but you can still use items and make rolls | ✅ | `Game::drew_card`; the turn goes on while there is something left to do (an attack, an item, a fixture, `Game::can_act_still`): `drawing_a_card_stops_the_moving_but_not_the_turn_while_there_is_something_to_do`. With nothing left it still ends by itself |
| Discover a room: top tile of the stack, if it fits the floor; else set aside | ✅ | `House::draw_for` |
| Match doors where you can; where you cannot, a false feature (a blocked door) | ✅ | `Board::link`, `board_up` |
| Run out of tiles: shuffle the set-aside tiles and carry on; a floor with none left cannot be explored further | ✅ | `House::draw_for` |
| You can't place a tile so that it seals a floor off | ✅ | `Board::seals`, checked by `Board::accepts` for every placement |
| …and when every remaining tile would, the player rearranges the floor | ✅ | The active player picks a room to move and then a place, from prompts (`game/rearrange.rs`, `a_floor_with_no_free_doorway_and_rooms_left_is_asked_to_be_rearranged`) |
| Doors are always open; the front door is locked | ✅ | `Link::Exit` |
| Windows, and false windows that don't count | ✅ | `windows` on the five rooms the book lists, turned with the tile; `Board::has_outside_window` is false for a window facing a room or a boarded-up place (house tests) |
| Stairs: the Grand Staircase joins the Upper Landing; the Stairs From Basement join the Foyer once found | ✅ | `StairLink` |
| A room's symbol: the first explorer to discover it draws that card | ✅ for event and item | |
| …omen symbol | ✅ | The omen is drawn and held, and the haunt roll follows at the end of the turn (`the_haunt_roll_waits_to_be_made_and_says_what_is_needed`) |
| A room's printed text applies when you enter, or in some cases leave | ✅ | `rules/src/game/fixtures.rs`, `rules/src/game/walk.rs` |
| If a room has both a symbol and text, draw the card first | ✅ | `a_rooms_symbol_is_drawn_for_before_its_text_is_read`; a fall (`landed`) does the same |

## Special rooms (pp. 7–8)

| Rule | | Where |
|---|---|---|
| Barrier rooms (Chasm, Catacombs, Tower): a crossing roll when you pass through, and failing ends your movement | ✅ | The room's `barrier` becomes a `Trigger::Cross` rule (`fixtures::barrier_rule`, `a_barrier_room_crosses_by_a_roll_like_a_printed_rule`). Attempted once a turn, after which the way is clear (`a_barrier_is_attempted_once_a_turn_and_the_way_is_clear_after`) |
| …each explorer is on one side of the barrier; they cannot fight or interact across it; landing in one lets you choose the side | ✅ | `Game::part_of` (the door they came in by, or the side chosen on landing: `game/parts.rs`), `Game::can_interact` filters attacks, gifts, stealing and freeing (`explorers_on_the_two_sides_of_a_barrier_room_cannot_deal_with_each_other`, `landing_in_a_barrier_room_lets_the_player_choose_a_side`). Positions on a side inside the room are not tracked, and a crossing that succeeds takes you out of the room |
| Entrance Hall, Foyer and Grand Staircase are three rooms on one tile | ✅ | |
| Coal Chute: you slide to the Basement Landing, and can't end a turn on it | ✅ | One-way `StairLink` |
| Collapsed Room: only the first explorer to discover it rolls; later explorers may fall on purpose; the first to fall marks where they landed, and later falls land there | ✅ | Only the discoverer rolls (`Game::discoverers`, `only_the_first_to_discover_the_collapsed_room_rolls`). Anyone may use the room's "Jump down" rule, which falls and costs no move; the first fall puts the Below Collapsed Room token on the room it came out in and the others land in it (`anyone_may_jump_down_the_collapsed_room_and_the_first_marks_where_it_comes_out`). A monster that is the first to enter is not handled |
| Junk Room: you still make it out if your Speed drops | ✅ | The turn's moves are set when it starts, so losing Speed mid-move does not strand you |
| Mystic Elevator: roll 2 dice and move it; once a turn; anyone inside goes with it | ✅ | `Effect::MoveRoom` |
| …it is moved once per traitor-and-monster round; the traitor chooses where it goes; it will not move if that would seal a floor | ✅ | Once a round: `the_elevator_moves_once_between_the_traitors_turns`. It will not leave a floor with no open doorway left (`House::spots_for`; no test of its own). The traitor chooses where a hero's roll sends it (`Game::elevator_chooser`, tests under "Traitor's powers" above) |
| Vault: if you land inside, you arrive outside the locked door; a Vault Empty token once opened | ✅ | Landing puts you in a room next to it (`the_vault_lands_you_outside_its_door`). Opening it places the Vault Empty token (`opening_the_vault_leaves_the_empty_token`) |

## Cards and items (pp. 10–12)

Every card drawn is kept with its room, who drew it and what was rolled (`history.rs`), to
be read again from the room.

| Rule | | Where |
|---|---|---|
| Event: read, follow, discard unless ongoing | ✅ | `cards::Resolution` |
| Item: you hold it; use it once on each turn | ✅ | `Inventory`, `ItemUse` |
| Omen: you hold it, most work like items | ✅ | An omen card is an `Item` with `omen` set, and is dealt and held like one (`an_omen_card_goes_into_the_inventory_and_is_counted`) |
| Trade an item to someone in your room, once a turn | ✅ | `Game::give_item`, a button on the panel (`an_item_is_given_once_a_turn_and_only_if_it_can_be_traded`) |
| Drop any number of items into a pile in your room; anyone can pick them up | ✅ | `Game::drop_item` into `Game::floors`, shown as a `P` marker on the room (`an_item_is_dropped_into_a_pile_and_picked_up_once_a_turn`) |
| Pick up from a pile, once a turn | ✅ | `Game::pick_up`, a button for each item in the pile (same test) |
| Each item gets only one of use, trade, drop, steal or pick up per turn | ✅ | `Game::ledger`: use, give, drop and pick-up record into it (`an_item_used_cannot_also_be_traded_in_the_same_turn`), and so does a weapon used to attack. Stealing is not recorded |
| Items that cannot be traded, dropped or stolen (the Bite, Dog, Girl, Madman, Armor, Blood Dagger…) | ⚠️ | `tradable`, `droppable` and `stealable` on cards; dropping, giving and stealing honour them (✅, `a_held_item_can_be_dropped_on_its_holders_turn`, `an_item_is_given_once_a_turn_and_only_if_it_can_be_traded`) |
| Weapons: one per attack, optional, only on attacks, Axe +1 die, Spear +2… | ✅ | The weapon is chosen from a prompt and adds its `extra_dice` (`Game::make_attack`); ranged ones reach other rooms in line of sight. A weapon's `cost` is charged when it is used (`a_weapon_with_a_cost_charges_it_when_used_and_is_spent_for_the_turn`), one that checks first (the Sacrificial Dagger) makes the check before the attack and a failure bars it (`a_weapon_that_checks_first_makes_its_roll_before_the_attack`, `a_failed_check_of_the_sacrificial_dagger_bars_the_attack`), and a weapon used to attack is used for the turn |
| Companions follow whoever has custody | ⚠️ | They pass with the item (given, stolen, left by the dead and claimed by whoever next enters: `the_dead_leave_their_things_in_a_pile_and_companions_wait_to_be_claimed`). The Dog's errand is done (`game/errand.rs`, `the_dog_runs_to_a_room_and_leaves_or_fetches_an_item`); where the companions stand is not shown |
| What happens to your things if you die: companions stay in the room and go to the next explorer to enter; the rest drops in a pile | ✅ | `Game::leave_belongings` (same test) |

## Die rolls (pp. 11–13)

| Rule | | Where |
|---|---|---|
| Dice show 0, 1 or 2 | ✅ | `cards::dice` |
| A trait roll uses as many dice as the trait is now | ✅ | |
| Dice added by cards, items and tokens stop at 8; dice taken away stop at 1 | ✅ | Every pool in `Resolution` goes through `cards::dice::Pool` (re-exported as `rules::roll::Pool`), with the room's tokens (`Table::dice_mods`: `a_roll_token_changes_the_dice_of_those_in_the_room`). Attack and defence pools use it too |
| You can't attempt the same roll twice in one turn | ✅ | `Game::attempts`: a barrier crossing is tried once; a fixture is used once a turn |
| Task rolls: one a turn, even when different traits could do it | ✅ | `game::TASK` is written down by a fixture that rolls, by a haunt's action and by freeing someone (`only_one_task_roll_a_turn`, `only_one_haunt_roll_can_be_tried_a_turn`) |
| Roll aids: add to the result (Adrenaline Shot), reroll any dice (Lucky Stone), call a number (Angel Feather), reroll 1 die (Rabbit's Foot), stored roll (It Is Meant to Be) | ✅ | `roll_aids` on items, offered before and after a roll as a `Step::Choose`; the stored number is `Inventory::store`. `rules::roll::Roll` is the same rule as pure logic |

## Attacking (pp. 13–14)

| Rule | | Where |
|---|---|---|
| No attacks until the haunt; once a turn after | ✅ | `Game::can_attack`, an Attack button (`nobody_can_attack_before_the_haunt`, `an_attack_rolls_both_sides_once_a_turn_and_stuns_a_monster`) |
| Both roll the stat; the higher wins and deals the difference as physical (Might, Speed) or mental (Sanity, Knowledge) damage; a tie hurts no one | ✅ | `Game::make_attack`; the damage is a card that asks how it is split (`a_strong_attacker_deals_damage_as_a_card_that_asks_how_to_split_it`). The dice are not shown: the totals are said on the status line. The attacker is offered roll aids that add to the result or reroll dice (`an_attacker_may_use_a_roll_aid_on_the_roll_before_it_is_settled`); the defender's aids and the Angel Feather's called number are offered too (`a_defender_may_call_a_number_with_the_angel_feather`). The screen draws both sides' dice with their totals at the bottom of the screen for a few seconds (`Map::fight`, `the_dice_of_a_fight_show_with_who_rolled_and_go_after_a_while`); the rules raise `Event::Fought` when the dice are thrown and again after an aid |
| You can't use a trait on an opponent who lacks it | ✅ | Only the stats the foe has are offered (`defence_stats`) |
| Monsters are stunned, not killed; a stunned monster still defends, but the hero takes no damage if they lose | ✅ | `an_attack_rolls_both_sides_once_a_turn_and_stuns_a_monster` |
| Distance attacks: the Revolver, through a straight line of doors; no damage to you if you lose | ⚠️ | `Game::foes` offers those in line of sight to someone with a ranged weapon, and `combat::resolve` spares the loser; no test plays one |
| Steal an item instead of dealing 2 or more physical damage; not by distance; monsters can't | ✅ | `a_winner_of_2_or_more_physical_may_steal_a_tradable_item_instead`. What can be stolen is what is `stealable`, tradable or not, so the Blood Dagger can be, and the one it is taken from takes its `steal_penalty` (`the_blood_dagger_can_be_stolen_though_not_traded_and_hurts_who_loses_it`) |
| An attack and a haunt-specific action can both be made | ✅ | Attacking is its own flag (`Game::attacked`); nothing else uses it up |
| Anonymous attacks ("the player on your right rolls a Might 4 attack") | ✅ | `Effect::Attack`, resolved inside `Resolution`: the defender rolls the stat, the attacker rolls `strength` dice, the difference is the damage |

## The haunt (pp. 15–19)

| Rule | | Where |
|---|---|---|
| Haunt roll: 6 dice at the end of the turn that drew an omen; the haunt starts if the total is less than the omens drawn | ✅ (`a_haunt_roll_below_the_omens_begins_the_haunt_once_put_away`, `a_haunt_roll_that_reaches_the_omens_leaves_the_haunt_for_later`) | `rules::haunt::{HAUNT_DICE, starts}`, rolled by the player on a card. The glossary (p. 22) says "dice equal to the number of omen cards"; the example on p. 15 and the rule agree on 6, which is what is used |
| Haunt chart: omen × room → haunt number; the revealer's room is the one they were in when they drew the omen | ✅ | `haunt::Chart::from_data`, used by `Game::start_haunt` (`the_chart_and_the_traitor_rule_choose_the_haunt_and_the_traitor`); an omen from a room not on the chart takes the first haunt of its column. The 13 × 13 chart is in `data.toml` and the rulebook's example (girl, Catacombs → haunt 1) is a test |
| Optional rule: skip haunts already played | 🧩 | `Chart::first_unplayed` |
| Traitor from the haunt's own rule: revealer, left of revealer, highest or lowest trait, a named character, oldest or youngest, none, hidden; ties go to the revealer, else the closest on the left | ✅ | `haunt::{TraitorRule, traitor}`, used by `Game::start_haunt`; the traitor is freed of what held them (`the_traitor_is_freed_of_what_held_them`) |
| Hidden traitor: numbered tokens dealt face down; 1 is the traitor; they may turn it over at any time; a dead explorer turns theirs over | ✅ | `Secrets` (`framework.rs`) and `Game::{reveal_traitor, haunt_death}`, with buttons in the screen (`a_hidden_traitor_is_dealt_a_token_and_the_others_do_not_know`, `revealing_the_hidden_traitor_gives_a_free_attack_beyond_the_usual_one`, `a_dying_hidden_traitor_turns_the_token_over_and_the_heroes_can_win`, in `crates/rules/tests/haunts.rs`). The play order of a hidden traitor haunt counts from the revealer |
| The haunts themselves, their "Right Now" setup, monsters, goals and win text | ⚠️ | All 50 are written; see "The 50 haunts" for where they differ |
| Turn order after the haunt: each hero from the traitor's left, the traitor, then the monsters | ✅ | `Game::next_in_haunt` (`the_haunt_turn_order_is_each_hero_from_the_traitors_left_then_the_traitor`, `the_monsters_take_their_turn_after_the_traitor_in_each_round`). Where a dead player's turn would have come, a traitor's or revealer's track still moves, and a script that says so plays (`plays_when_dead`; `a_dead_revealers_clock_goes_on`) |
| Explorers can die after the haunt starts | ✅ | `Party::lethal` is `Game::haunt_started()`; the dead leave the board and the turn order |
| Moving past opponents: 1 extra space to leave a room per opponent; you can always move at least 1; stunned monsters don't count | ✅ | Every room left on the way costs its opponents (`House::room_costs_leaving`; `an_opponent_in_the_room_makes_leaving_it_cost_an_extra_space`, `opponents_in_a_room_passed_through_slow_the_walk_too`). The first single-room step of a turn can be made with whatever moving is left, and uses it up (`you_can_always_move_one_room_however_slowed_but_only_the_first`) |
| Traitor's powers: ignore harmful room text, decline an event or the Bite, choose the elevator's destination | ✅ | Ignoring harmful text (`the_traitor_ignores_harmful_room_text_but_a_hero_does_not`) and declining before a roll, by a button (`the_traitor_can_ignore_an_event_before_rolling`, `a_hero_cannot_ignore_an_event`). When a hero moves the elevator the traitor, once known, picks where it goes: `Game::pick_by` refuses a hero's pick (`once_the_traitor_is_known_they_choose_where_a_heros_elevator_goes`, `the_traitor_moving_the_elevator_chooses_for_themselves`); a hidden traitor does not until revealed (`a_hidden_traitor_does_not_choose_the_elevator_until_known`). The screen does not ask whose click it is: `Game::pick` takes it as the right person's |
| Monsters: roll Speed for moves, once per group; stunned; one attack; ignore harmful text; no trait gains from rooms; can't explore or carry items (unless the haunt says) | ⚠️ | `Game::spawn_monster` and the monster phase (`monster_turn.rs`, each roll a card): roll Speed once per kind (or each, `group_moves`, or a fixed number), move toward the nearest hero, by stairs and chutes if none is on its floor (through walls if `passes_walls`; `monsters_go_after_the_heroes_and_not_the_traitor`, `a_monster_follows_the_heroes_up_and_down_the_stairs`), one attack on a hero, and never on the traitor who controls it (`monsters_do_not_attack_the_traitor_who_controls_them`), with the trait its victim is weakest in among those it has (`a_monster_attacks_with_the_trait_its_victim_is_weakest_in`) and, where the book names them, those it attacks with (`attacks_with`); one that attacks and loses is stunned or otherwise beaten (`a_monster_that_attacks_and_loses_is_stunned_and_uses_only_its_traits`), opponents in its room slow it, though it can always move one (`a_monster_beside_a_hero_can_still_move_one_room`), a stunned one misses its turn (`a_monster_takes_its_turn_attacks_once_and_a_stunned_one_misses_it`). Anything that hurts a monster, a blast too, goes through what its kind does when beaten, so a kind that dies is killed by Dynamite (`a_blast_kills_a_monster_that_dies_when_beaten_instead_of_only_stunning_it`). An open Music Box holds a monster with Sanity. Monsters from a `MonsterDef` take stats from the player count, the track or a counter (`a_monster_is_made_from_counters_the_track_hit_points_and_immunities`). A kind that `carries` picks up the pile in its room at the end of its turn, keeps it apart from any inventory (so it gives no bonuses), drops it when stunned or killed, and a hero who wins by 2 or more physical may take a carried item instead of dealing damage (`a_monster_that_carries_things_takes_the_pile_in_its_room`, `what_a_monster_carries_gives_it_nothing_and_drops_when_it_is_stunned`, `a_hero_who_wins_by_two_may_take_what_a_monster_carries`); which items it takes, stealing and trading by monsters (the Poltergeist) and bodies are up to the haunt's script. A kind that `explores` (the Ouroboros Heads) opens new rooms, by hand or by the game, drawing nothing for their symbols (`the_heads_open_rooms_and_their_body_slows`), and an `unslowed` one is not held up by opponents. The traitor's player moves monsters by clicking rooms (`game/monster_turn.rs`), or lets the game. They are drawn like explorers, with their number over them (`S` when stunned); one with no art is a numbered marker |
| Monsters stuck in the basement: the traitor may place the Stairs From Basement | ✅ | `Game::basement_stuck` and `place_basement_stairs` (`game/stuck.rs`), a button on the traitor's turn; not when a monster explores (`the_traitor_may_search_for_the_basement_stairs_when_a_monster_is_cut_off`, `a_monster_that_explores_is_never_stuck_in_the_basement`). It goes at the first open doorway rather than where the traitor picks |
| Winning: the first side to complete its goals; heroes need a survivor | ✅ | `Game::outcome` after every action: the haunt's goals (`DataScript::check_win`, `the_heroes_win_when_the_counter_reaches_its_target_for_this_many_players`), else the default that the traitor wins when every hero is dead (`the_traitor_wins_when_every_hero_is_dead`, `the_traitor_still_wins_when_every_hero_is_dead_in_a_written_haunt`); a hero win needs one hero alive or escaped. The play stops (`Game::idle` is false) and the status line says who won (`a_written_haunts_end_is_on_the_status_line_and_stops_the_play`, in `crates/game`). A haunt with no `HauntDef` still says the heroes have no goal |

## Glossary (pp. 20–23)

| Term | | Where |
|---|---|---|
| adjacent: shares a side, never diagonal | ✅ | `Board::adjacent(pos, door_required: false)` |
| connected adjacent room: through doors | ✅ | `Board::adjacent(pos, true)` |
| line of sight | ✅ | `Board::line_of_sight` |
| distance in rooms | ✅ | `Pos::distance` |
| window | ✅ | See Windows above |
| outside rooms (Patio, Gardens, …) | ✅ | `outside` on the seven rooms; `Board::is_exposed` (house tests) |

## The haunt framework

A haunt is a `HauntDef` in `data.toml` (`[[haunt_defs]]`, shape in `schemas/data.schema.json`) plus, where data cannot say something, a script in `crates/rules/src/haunts/`. All 50 are written. The text each side reads is in `[[haunt_pages]]`, taken from the two books.

| Part | Where |
|---|---|
| Setup, monsters, tokens, items, counters, track, goals, states, actions with task rolls | `data::HauntDef`, `DataScript`, `game/actions.rs`, `game/states.rs` |
| Questions to a player, with buttons or a room on the map, some of them secret | `game/asks.rs` |
| The traitor's player moving the monsters, or the game doing it | `game/monster_turn.rs` |
| Hooks a script may use | `HauntScript` in `game/script.rs` |
| Pages for each side, pass-the-screen covers, monsters drawn like explorers, the end screen | `crates/game` (`map/haunt.rs`, `sheet_view.rs`) |

One screen is shared, so secrecy is by covers: nothing stops someone looking. Secret tokens (haunts 34 and 43) are shown to each player behind a cover. On an invisible explorer's turn nothing shows where they are (figure, minimap mark, reach and openings, costs, the buttons of what they can do) unless `P` is held; clicking their portrait does not go to them, the view goes back to where it was before their turn behind a cover, and they slow nobody (a state's `unseen`). The status line's count of moves left and what the dice and notices say still show.

## The 50 haunts

Each has tests in `crates/rules/tests/batch1.rs` to `batch6.rs` (finer points in `haunt_fixes.rs`, `haunt_choices.rs`, `haunt_flights.rs`, `haunt_heirs.rs` and `haunt_feasts.rs`; where the books leave a placement or a pick to a player, `haunt_picks_builds.rs`, `haunt_picks_traitor.rs`, `haunt_picks_tokens.rs` and `haunt_picks_heroes.rs`), and `crates/autoplay/tests/random_play.rs` plays every one at several player counts to catch stalls and panics. `tools/simulate` plays one from a seed or a scenario (`SIMULATE.md`). ⚠️ says where it differs from the books.

| # | Haunt | |
|---|---|---|
| 1 | The Mummy Walks | ✅ |
| 2 | The Séance | ✅ |
| 3 | Frog-Leg Stew | ✅ When the monsters are moved by hand, the Witch's player picks the room for Wings of Raven, and the Witch loses her walk that turn. |
| 4 | The Web of Destiny | ✅ |
| 5 | I Was a Teenage Lycanthrope | ⚠️ A Werewolf that shares in the win is not named apart from the traitor. |
| 6 | The Floating Eye | ✅ |
| 7 | Carnivorous Ivy | ✅ With more Creeper rooms than Roots, the traitor picks the Root rooms; rooms found while that is asked get no Root. |
| 8 | Wail of the Banshee | ✅ |
| 9 | The Dance of Death | ✅ |
| 10 | Family Gathering | ✅ |
| 11 | Let Them In | ✅ |
| 12 | Fleshwalkers | ✅ |
| 13 | Perchance to Dream | ✅ |
| 14 | The Stars Are Right | ✅ |
| 15 | Here There Be Dragons | ✅ The traitor picks which of the two rooms each of the Shield and the Armor goes in (a single room found gets it at once). The Shield turns away the Furnace Room and Burning Man as well as the breath. |
| 16 | The Phantom's Embrace | ✅ |
| 17 | A Breath of Wind | ✅ |
| 18 | United We Stand | ✅ |
| 19 | A Friend for the Ages | ✅ |
| 20 | Ghost Bride | ✅ |
| 21 | House of the Living Dead | ⚠️ A dead hero's player moves their Zombie in the monsters' turn, not on their own turn. |
| 22 | The Abyss Gazes Back | ✅ A hero who leaps clear is moved to the first open room at once, then asked where to if there is a choice. |
| 23 | Tentacled Horror | ✅ |
| 24 | Fly Away Home | ⚠️ A weapon that must pass a check first cannot swat a Bat; extra Bats are placed by the game unless the monsters are moved by hand. |
| 25 | Voodoo | ✅ |
| 26 | Pay the Piper | ✅ |
| 27 | Amok Flesh | ✅ |
| 28 | Ring of King Solomon | ⚠️ A bound Demon is sent to any room within its Speed in one go. A hero it strikes may use roll aids; the Demon has none. |
| 29 | Frankenstein's Legacy | ✅ The traitor picks the lab (or where the first to fit goes) but not which lab tile is searched for: the Research Laboratory is tried first. |
| 30 | Tomb of Dracula | ⚠️ The traitor picks the tomb in secret. The game's Vampires decide for themselves; a second player's shared win is missing. Domination rolls offer roll aids to the hero and to a turned Vampire. |
| 31 | Airborne | ✅ |
| 32 | Lost | ⚠️ The game places the occupied rooms when the house is rearranged; what lay in rooms set aside goes to the Entrance Hall. |
| 33 | An Invocation of Darkness | ✅ |
| 34 | Guillotines | ⚠️ The Chasm, Catacombs and Tower Keys take a roll of their own rather than a crossing. |
| 35 | Small Change | ⚠️ The stairs roll is made when walking, not when opening a door; the game's Cats bat at the plane by themselves. |
| 36 | Better with Friends | ✅ |
| 37 | Checkmate | ✅ |
| 38 | Hellbeasts | ✅ |
| 39 | The Heir | ⚠️ Asking the traitor about an Assassin puts up a pass-the-screen cover, which tells the heroes one is there. A dead traitor still hides and springs them. |
| 40 | Buried Alive | ✅ |
| 41 | Invisible Traitor | ⚠️ Rolls for information are announced to everyone. The unseen are never offered by the Attack button: heroes grope (bare or armed) or fire a distance weapon into a room by their own buttons; the traitor attacks openly only with a weapon. The Skull and Spirit Board are asked by button before moving. |
| 42 | Comes the Hero | ⚠️ The Statue has no figure of its own (its token stands for it). Only the traitor can carry the body. |
| 43 | The Star-Sickness | ✅ A willing traitor who takes the Serum dies. |
| 44 | Death Doth Find Us All | ✅ |
| 45 | Tick, Tick, Tick | ✅ |
| 46 | The Feast | ⚠️ A hero outside is asked each turn whether to go back in. Freaks feast by themselves, and bringing a Victim out and going back in is one button (2 moves). |
| 47 | Worm Ouroboros | ⚠️ With the monsters moved by hand, the traitor picks the door and which way round the new room turns; moved by the game, it chooses both. |
| 48 | Stacked Like Cordwood | ✅ |
| 49 | You Wear It Well | ⚠️ A Soul goes through a wall or up a shaft by a button (1 move), not by walking. Any room whose text names Might, Speed or physical damage leaves a Soul alone. |
| 50 | Treasure Hunt | ✅ |

## The real deck

All 80 cards are in `data.toml` (checked by `crates/data/tests/real_cards.rs`) and every one is resolved to the end, however it is answered, by `every_card_resolves_however_it_is_answered`. "Script" is a named effect the data cannot say; the game looks it up and, until it does, says it is not implemented. "Needs wiring" is what `Game` does not carry out yet, so that part of the card is skipped with a note on the card (`Game::not_yet`) rather than doing anything.

| Card | Kind | Data | Script | Needs wiring |
|---|---|---|---|---|
| What the ...? | event | yes | - | no |
| Rotten | event | yes | - | no |
| Possession | event | yes | - | no |
| A Moment of Hope | event | yes | - | no |
| Whoops! | event | yes | - | no |
| Mists from the Walls | event | yes | - | no |
| Debris | event | yes | - | no |
| Burning Man | event | yes | - | no |
| Creepy Crawlies | event | yes | - | no |
| Grave Dirt | event | yes | - | no |
| It Is Meant to Be | event | yes | - | no |
| Secret Stairs | event | yes | - | no |
| Drip ... Drip ... Drip ... | event | yes | - | no |
| Jonah's Turn | event | yes | - | no |
| Hideous Shriek | event | yes | - | no |
| Funeral | event | yes | - | no |
| The Beckoning | event | yes | - | no |
| Bloody Vision | event | yes | - | no |
| Image in the Mirror | event | yes | - | no |
| The Lost One | event | yes | - | no |
| Skeletons | event | yes | - | no |
| Disquieting Sounds | event | yes | - | no |
| Something Hidden | event | yes | - | no |
| Closet Door | event | yes | - | no |
| Angry Being | event | yes | - | no |
| Silence | event | yes | - | no |
| Spider | event | yes | - | no |
| Locked Safe | event | yes | - | no |
| Groundskeeper | event | yes | - | no |
| Webs | event | yes | - | no |
| Footsteps | event | yes | - | no |
| Something Slimy | event | yes | - | no |
| Image in the Mirror | event | yes | - | no |
| Lights Out | event | yes | - | no |
| Hanged Men | event | yes | - | no |
| Revolving Wall | event | yes | - | no |
| Mystic Slide | event | yes | - | no |
| Creepy Puppet | event | yes | `creepy_puppet_spear` | no |
| Phone Call | event | yes | - | no |
| The Voice | event | yes | - | no |
| Secret Passage | event | yes | - | no |
| The Walls | event | yes | - | no |
| Night View | event | yes | - | no |
| Smoke | event | yes | - | no |
| Shrieking Wind | event | yes | - | no |
| Amulet of the Ages | item | yes | - | no |
| Dark Dice | item | yes | - | no |
| Bell | item | yes | - | no |
| Sacrificial Dagger | item | yes | `no_attack_this_turn` | no |
| Rabbit's Foot | item | yes | - | no |
| Blood Dagger | item | yes | - | no |
| Adrenaline Shot | item | yes | - | no |
| Lucky Stone | item | yes | - | no |
| Puzzle Box | item | yes | - | no |
| Axe | item | yes | - | no |
| Angel Feather | item | yes | - | no |
| Idol | item | yes | - | no |
| Music Box | item | yes | `music_box_toggle` | no |
| Healing Salve | item | yes | - | no |
| Medical Kit | item | yes | - | no |
| Candle | item | yes | - | no |
| Pickpocket's Gloves | item | yes | - | no |
| Armor | item | yes | - | no |
| Revolver | item | yes | - | no |
| Smelling Salts | item | yes | - | no |
| Dynamite | item | yes | - | no |
| Bottle | item | yes | - | no |
| Medallion | omen | yes | - | no |
| Dog | omen | yes | `dog_errand` | no |
| Spirit Board | omen | yes | - | no |
| Spear | omen | yes | - | no |
| Bite | omen | yes | - | no |
| Madman | omen | yes | - | no |
| Holy Symbol | omen | yes | - | no |
| Skull | omen | yes | - | no |
| Mask | omen | yes | `mask_toggle` | no |
| Girl | omen | yes | - | no |
| Crystal Ball | omen | yes | - | no |
| Book | omen | yes | - | no |
| Ring | omen | yes | - | no |

Beyond the cards, the data and engine now have:

- **Effects**: `attack`, `must_attack`, `set_lowest`, `all_lowest`, `lowest_chosen`, `raise_to_start`, `roll_each_trait`, `gain_checked`, `lose_checked`, `roll_chart`, the moves (`move_adjacent`, `move_other_adjacent`, `move_to_explorer`, `move_to_any_of`, `pull_closer`), rooms (`place_room`, `draw_room_until`, `place_next_room`, `relocate_room`), links and stacks (`add_link`, `cross_link`, `peek_stack`, `arrange_stack`, `search_stack`), items (`return_item_to_deck`, `discard_random_item_by_right`, `give_item`, `steal_item`, `discard_self`, `drop_item_in`, `replace_item`), tokens (`place_token`, `remove_token`, `use_token`), and `for`, `either`, `if`, `store_roll`, `area_roll`, `keep_condition`, `script`.
- **Conditions**: `freeable_by_others`, `cured_by` (rooms, an item that raises a trait, holding an item, ending the turn with another explorer), `prevents` and `movement: one_room`. Wired in `Game`: the holder's own tries and letting go after `max_attempts` (`what_others_can_free_you_from_lets_go_after_its_tries`), every cure (`a_condition_is_cured_by_*`), and `one_room` (`a_condition_is_cured_by_holding_what_cures_it`).
- **Who**: `basement` and `exposed`, with `who_rooms` (`a_card_for_the_basement_or_for_the_exposed_reaches_only_those`); `redirect` passes a card to another explorer (`a_card_can_pass_to_the_next_explorer`).
- **Tokens** (`tokens[]`): placed and removed by `Game::place_token` and `remove_token`, with a button for those that can be used (`a_token_with_a_use_leaves_a_button_that_goes_with_it`). Every one is shown on the map and explained on hover: on the walls, on the floor or as a walking figure, as its `shown` says (`each_token_is_shown_once_and_says_what_it_is`, `a_figure_walks_after_its_token_and_goes_with_it`).
- **Items**: `tradable`, `droppable`, `stealable`, `weapon`, `companion`, `roll_aids`, `once_per_turn`, `after_haunt_only`, `on_gain`, `on_lose`, `immune_in` (a holder skips what a room prints), `set_bonus` (the Candle), `damage_reduction`, `mental_as_physical`.
- **Rooms**: `windows`, `outside`, `barrier`, `harmful` and `beneficial` on a room's rules, `first_discoverer_only`, `no_end_turn` and `lands_outside` (data only, but checked on load).

Wired in this step (each with a test in `crates/rules/src/game/tests.rs`): token roll modifiers (`a_roll_token_changes_the_dice_of_those_in_the_room`), other explorers' freeing rolls (`others_can_try_to_free_you_from_debris_or_webs`), `first_discoverer_only`, a traitor ignoring harmful text, `prevents: act` (`a_condition_that_prevents_acting_stops_items_attacks_and_gifts`), `no_end_turn` (`a_room_nobody_may_end_a_turn_in_sends_them_on`), `lands_outside`, `place_room`, `draw_room_until` and `place_next_room` (`place_room_the_walls_and_the_lost_one_put_rooms_in_the_house`; when the table can say the floor, the player picks the place and turn as for a fall: `a_room_a_card_puts_in_the_house_goes_where_the_player_picks`, `the_next_room_a_card_draws_is_put_where_the_player_picks`), `relocate_room` (the moving room's pick, as the elevator's), `add_link` and `cross_link` (`a_secret_passage_links_two_rooms_and_costs_one_space`; the wall switch is a token with a roll that crosses), `peek_stack` (`peeking_at_a_stack_says_what_is_on_top`), `area_roll` (`dynamite_makes_everyone_in_the_room_and_next_door_roll_and_stuns_monsters`), `pull_closer` (`the_bell_pulls_monsters_one_room_closer`) and `must_attack` (`bloody_vision_forces_an_attack_once_the_card_is_put_away`).

A floor with no free doorway and rooms left is rearranged by the active player, a room and then a place from prompts (`game/rearrange.rs`, `a_room_moved_while_rearranging_a_floor_goes_where_it_is_chosen`, `a_floor_with_no_free_doorway_and_rooms_left_is_asked_to_be_rearranged`; there is no test that the elevator won't seal a floor). The scripted effects (`creepy_puppet_spear`, `no_attack_this_turn`, `music_box_toggle`, `dog_errand`, `mask_toggle`) are in `game/scripts.rs` and `game/errand.rs`, and the stack effects (`arrange_stack`, `search_stack`) in `game/stacks.rs`, each with tests.

## Next

1. Try the haunts in a browser: nothing from the last round of fixes has been played on screen, above all the invisible traitor's hold-`P` peek and the new buttons and prompts.
2. The simplifications marked ⚠️ in "The 50 haunts". Haunt scripts that need a roll with aids use `Game::start_contest` and hear the result in `HauntScript::contested` (28's strikes, 30's domination). The biggest left is the way round a room a Head opens is turned in 47 (random).
