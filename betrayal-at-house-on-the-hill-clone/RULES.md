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
| …and when every remaining tile would, the player rearranges the floor | ❌ | The position is boarded up instead. That can leave a floor with no way to add rooms. Not done: the player's pick of which room to move |
| Doors are always open; the front door is locked | ✅ | `Link::Exit` |
| Windows, and false windows that don't count | ✅ | `windows` on the five rooms the book lists, turned with the tile; `Board::has_outside_window` is false for a window facing a room or a boarded-up place (house tests) |
| Stairs: the Grand Staircase joins the Upper Landing; the Stairs From Basement join the Foyer once found | ✅ | `StairLink` |
| A room's symbol: the first explorer to discover it draws that card | ✅ for event and item | |
| …omen symbol | ✅ | The omen is drawn and held, and the haunt roll follows at the end of the turn (`the_haunt_roll_is_made_as_the_turn_ends_and_begins_the_haunt`) |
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
| Task rolls: one a turn, even when different traits could do it | ✅ | `game::TASK` is written down by a fixture that rolls and by freeing someone (`only_one_task_roll_a_turn`) |
| Roll aids: add to the result (Adrenaline Shot), reroll any dice (Lucky Stone), call a number (Angel Feather), reroll 1 die (Rabbit's Foot), stored roll (It Is Meant to Be) | ✅ | `roll_aids` on items, offered before and after a roll as a `Step::Choose`; the stored number is `Inventory::store`. `rules::roll::Roll` is the same rule as pure logic |

## Attacking (pp. 13–14)

| Rule | | Where |
|---|---|---|
| No attacks until the haunt; once a turn after | ✅ | `Game::can_attack`, an Attack button (`nobody_can_attack_before_the_haunt`, `an_attack_rolls_both_sides_once_a_turn_and_stuns_a_monster`) |
| Both roll the stat; the higher wins and deals the difference as physical (Might, Speed) or mental (Sanity, Knowledge) damage; a tie hurts no one | ✅ | `Game::make_attack`; the damage is a card that asks how it is split (`a_strong_attacker_deals_damage_as_a_card_that_asks_how_to_split_it`). The dice are not shown: the totals are said on the status line. The attacker is offered roll aids that add to the result or reroll dice (`an_attacker_may_use_a_roll_aid_on_the_roll_before_it_is_settled`); the defender's aids and the Angel Feather's called number are not offered. The screen draws both sides' dice with their totals at the bottom of the screen for a few seconds (`Map::fight`, `the_dice_of_a_fight_show_with_who_rolled_and_go_after_a_while`); the rules raise `Event::Fought` when the dice are thrown and again after an aid |
| You can't use a trait on an opponent who lacks it | ✅ | Only the stats the foe has are offered (`defence_stats`) |
| Monsters are stunned, not killed; a stunned monster still defends, but the hero takes no damage if they lose | ✅ | `an_attack_rolls_both_sides_once_a_turn_and_stuns_a_monster` |
| Distance attacks: the Revolver, through a straight line of doors; no damage to you if you lose | ⚠️ | `Game::foes` offers those in line of sight to someone with a ranged weapon, and `combat::resolve` spares the loser; no test plays one |
| Steal an item instead of dealing 2 or more physical damage; not by distance; monsters can't | ✅ | `a_winner_of_2_or_more_physical_may_steal_a_tradable_item_instead`. What can be stolen is what is `stealable`, tradable or not, so the Blood Dagger can be, and the one it is taken from takes its `steal_penalty` (`the_blood_dagger_can_be_stolen_though_not_traded_and_hurts_who_loses_it`) |
| An attack and a haunt-specific action can both be made | ✅ | Attacking is its own flag (`Game::attacked`); nothing else uses it up |
| Anonymous attacks ("the player on your right rolls a Might 4 attack") | ✅ | `Effect::Attack`, resolved inside `Resolution`: the defender rolls the stat, the attacker rolls `strength` dice, the difference is the damage |

## The haunt (pp. 15–19)

| Rule | | Where |
|---|---|---|
| Haunt roll: 6 dice at the end of the turn that drew an omen; the haunt starts if the total is less than the omens drawn | ✅ (`the_haunt_roll_is_made_as_the_turn_ends_and_begins_the_haunt`, `a_haunt_roll_that_reaches_the_omens_leaves_the_haunt_for_later`) | `rules::haunt::{HAUNT_DICE, starts}`. The glossary (p. 22) says "dice equal to the number of omen cards"; the example on p. 15 and the rule agree on 6, which is what is used |
| Haunt chart: omen × room → haunt number; the revealer's room is the one they were in when they drew the omen | ✅ | `haunt::Chart::from_data`, used by `Game::start_haunt` (`the_chart_and_the_traitor_rule_choose_the_haunt_and_the_traitor`); an omen from a room not on the chart takes the first haunt of its column. The 13 × 13 chart is in `data.toml` and the rulebook's example (girl, Catacombs → haunt 1) is a test |
| Optional rule: skip haunts already played | 🧩 | `Chart::first_unplayed` |
| Traitor from the haunt's own rule: revealer, left of revealer, highest or lowest trait, a named character, oldest or youngest, none, hidden; ties go to the revealer, else the closest on the left | ✅ | `haunt::{TraitorRule, traitor}`, used by `Game::start_haunt`; the traitor is freed of what held them (`the_traitor_is_freed_of_what_held_them`) |
| Hidden traitor: numbered tokens dealt face down; 1 is the traitor; they may turn it over at any time; a dead explorer turns theirs over | ✅ | `Secrets` (`framework.rs`) and `Game::{reveal_traitor, haunt_death}`, with buttons in the screen (`a_hidden_traitor_is_dealt_a_token_and_the_others_do_not_know`, `revealing_the_hidden_traitor_gives_a_free_attack_beyond_the_usual_one`, `a_dying_hidden_traitor_turns_the_token_over_and_the_heroes_can_win`, in `crates/rules/tests/haunts.rs`). The play order of a hidden traitor haunt counts from the revealer |
| The haunts themselves, their "Right Now" setup, monsters, goals and win text | ⚠️ | The framework is there (`HauntDef`, see "What a haunt needs"); none of the 50 is written yet, so a haunt without a `HauntDef` keeps the placeholder rule |
| Turn order after the haunt: each hero from the traitor's left, the traitor, then the monsters | ✅ | `Game::next_in_haunt` (`the_haunt_turn_order_is_each_hero_from_the_traitors_left_then_the_traitor`, `the_monsters_take_their_turn_after_the_traitor_in_each_round`) |
| Explorers can die after the haunt starts | ✅ | `Party::lethal` is `Game::haunt_started()`; the dead leave the board and the turn order |
| Moving past opponents: 1 extra space to leave a room per opponent; you can always move at least 1; stunned monsters don't count | ✅ | Every room left on the way costs its opponents (`House::room_costs_leaving`; `an_opponent_in_the_room_makes_leaving_it_cost_an_extra_space`, `opponents_in_a_room_passed_through_slow_the_walk_too`). The first single-room step of a turn can be made with whatever moving is left, and uses it up (`you_can_always_move_one_room_however_slowed_but_only_the_first`) |
| Traitor's powers: ignore harmful room text, decline an event or the Bite, choose the elevator's destination | ✅ | Ignoring harmful text (`the_traitor_ignores_harmful_room_text_but_a_hero_does_not`) and declining before a roll, by a button (`the_traitor_can_ignore_an_event_before_rolling`, `a_hero_cannot_ignore_an_event`). When a hero moves the elevator the traitor, once known, picks where it goes: `Game::pick_by` refuses a hero's pick (`once_the_traitor_is_known_they_choose_where_a_heros_elevator_goes`, `the_traitor_moving_the_elevator_chooses_for_themselves`); a hidden traitor does not until revealed (`a_hidden_traitor_does_not_choose_the_elevator_until_known`). The screen does not ask whose click it is: `Game::pick` takes it as the right person's |
| Monsters: roll Speed for moves, once per group; stunned; one attack; ignore harmful text; no trait gains from rooms; can't explore or carry items | ⚠️ | `Game::spawn_monster` and `monsters_take_turns`: roll Speed once per kind (or each, `group_moves`, or a fixed number), move toward the nearest hero, by stairs and chutes if none is on its floor (through walls if `passes_walls`; `monsters_go_after_the_heroes_and_not_the_traitor`, `a_monster_follows_the_heroes_up_and_down_the_stairs`), one attack on a hero, and never on the traitor who controls it (`monsters_do_not_attack_the_traitor_who_controls_them`), with the trait its victim is weakest in among those it has (`a_monster_attacks_with_the_trait_its_victim_is_weakest_in`), a stunned one misses its turn (`a_monster_takes_its_turn_attacks_once_and_a_stunned_one_misses_it`). Anything that hurts a monster, a blast too, goes through what its kind does when beaten, so a kind that dies is killed by Dynamite (`a_blast_kills_a_monster_that_dies_when_beaten_instead_of_only_stunning_it`). An open Music Box holds a monster with Sanity. Monsters from a `MonsterDef` take stats from the player count, the track or a counter (`a_monster_is_made_from_counters_the_track_hit_points_and_immunities`). A kind that `carries` picks up the pile in its room at the end of its turn, keeps it apart from any inventory (so it gives no bonuses), drops it when stunned or killed, and a hero who wins by 2 or more physical may take a carried item instead of dealing damage (`a_monster_that_carries_things_takes_the_pile_in_its_room`, `what_a_monster_carries_gives_it_nothing_and_drops_when_it_is_stunned`, `a_hero_who_wins_by_two_may_take_what_a_monster_carries`); which items it takes, stealing and trading by monsters (the Poltergeist) and bodies are left to G13 and G4. `explores` is carried on the kind but nothing uses it yet (the traitor's player cannot move a monster either: see G2 below); monsters are numbered markers, `S` when stunned, with no art |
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

## What a haunt needs

From reading both haunt books: the engine must be able to say each of these, and which of them exist today. A haunt is a `HauntDef` in `data.toml` (`[[haunt_defs]]`, shape in `schemas/data.schema.json`) for the number of one of the 50 `haunts` rows; none is written yet, and the tests in `crates/rules/tests/haunts.rs` use made-up ones.

| Need | | Where |
|---|---|---|
| The haunt chart and a traitor rule per haunt | ✅ | Data (`haunt_chart`, 50 `haunts`), typed by `Chart::from_data` and `TraitorRule::from_data`; a `HauntDef` may override the name and the traitor rule (`traitor`) |
| What a haunt does: setup, monsters, tokens, counters, track, goals, texts | ✅ | `data::HauntDef`, parsed and checked against the data (`a_written_haunt_matches_its_schema`, `haunts_with_mistakes_do_not_match_the_schema`, `a_written_haunt_is_checked_against_the_game_data`, `every_step_and_goal_has_a_schema_that_accepts_it` in `crates/data/tests/schemas.rs`). None of the 50 is written |
| Tokens in rooms: placed by rule (a named room, a random one by floor or symbol, the revealer's or the traitor's room, each room with a symbol, every room, farthest from the heroes); numbers of them by amount | ✅ | `SetupStep::PlaceToken` / `RemoveToken` with a `Place` (`every_kind_of_step_and_goal_parses_and_the_steps_run`, `a_written_haunt_sets_itself_up_with_monsters_counters_and_tokens`); a haunt's own tokens are `tokens` of its def. A step naming a room that is not in the house waits until it is discovered (`a_step_waits_for_a_room_that_is_not_in_the_house_yet`) |
| Tokens that are face down and numbered, pools of tokens, tokens carried on a character card, tokens that are monsters | ⚠️ | Only the hidden traitor's numbered tokens (`Secrets`). Other face-down or numbered tokens, and tokens held by a character, are not modelled |
| Searching and placing tiles by name, rebuilding the house, collapsing and flooding rooms, removing rooms | ⚠️ | `SetupStep::SearchAndPlaceTile` searches the stack and puts the room where it fits, or as far from the revealer as possible (`every_kind_of_step_and_goal_parses_and_the_steps_run`); connecting it as the players like, collapsing, flooding and removing rooms are not done |
| Monster definitions: any subset of stats, values that depend on the turn track or player count, killed vs stunned vs hit points, immunities by trait or item, movement rules, spawning | ✅ | `MonsterDef` and `Game::monster_kind` (`a_monster_is_made_from_counters_the_track_hit_points_and_immunities`); results of a lost fight (`losing_a_fight_stuns_kills_wounds_or_does_nothing_by_the_monsters_kind`, `a_stun_only_monster_is_stunned_however_often_it_loses_and_never_dies`); spawning by `spawn` steps and track events (`the_track_moves_each_round_spawns_monsters_and_the_traitor_wins_at_its_end`). Movement is toward the nearest explorer only |
| The Turn/Damage track: a counter with an owner, advanced at the start or end of a turn, rolled against, or counted as damage | ⚠️ | `TrackDef` / `Track`: moves each round or at the traitor's or each hero's turn, up or down, with events at numbers, a `track_end` goal and an amount that reads it (`the_track_moves_each_round_spawns_monsters_and_the_traitor_wins_at_its_end`). Not done: a track with an owner, rolling against the track number, advancing at the end of one particular explorer's turn |
| Counters and task rolls: "N successes of a trait roll in a room or with an item", in order or any order, sources spent once | ⚠️ | Named counters with limits, player-count targets and the `counter_at_least` goal work (`the_heroes_win_when_the_counter_reaches_its_target_for_this_many_players`, `a_counter_asks_four_players_for_more_than_three`), changed by steps, track events or `Game::change_counter`. Not done: the task roll itself (a roll that adds to a counter, from a room or an item, spent once); there is no card `Effect` that changes a counter |
| Win and loss conditions per side, kill / escape / deliver an item / reach a counter / survive | ✅ | `Goal`: `kill_all`, `escape`, `bring_item_to_room`, `counter_at_least`, `survive_turns`, `track_end`, `destroy_item`, `all_of`, `any_of` (`every_kind_of_step_and_goal_parses_and_the_steps_run`, `heroes_who_all_leave_through_the_escape_room_win`, `destroying_an_item_and_surviving_rounds_are_goals_too`, `killing_all_the_monsters_of_a_kind_is_a_goal`) |
| Roles and conversion: a hero becoming a traitor, a monster or a zombie; a traitor whose player controls monsters | ✅ | `Game::{become_traitor, become_monster}` and the `set_role` / `become_monster` steps (`a_hero_turned_monster_leaves_the_turn_order_and_a_hero_can_turn_traitor`, `a_hero_who_turns_traitor_stops_being_a_hero`). A monster does not remember who it was; a traitor does not control monsters other than by the usual monsters' turn |
| Secret information: notes the traitor writes, an heir, face-down tokens | ⚠️ | Face-down tokens, their exchange once a turn, whoever gets the 1 turning traitor for good, and the reveal with a free attack (`exchanging_tokens_once_a_turn_makes_whoever_gets_the_one_a_traitor`, `revealing_the_hidden_traitor_gives_a_free_attack_beyond_the_usual_one`). Notes and an heir written on paper are not modelled; the screen shows nobody's tokens |
| Items that are haunt tokens: carry limits, heavy, unique, used up | ❌ | Items given by a haunt are ordinary items (`give_item`). No carry limits, heavy or unique items |
| Other combat: any trait, area attacks, no-defence attacks, grabs, mind control, knock-back, damage types | ⚠️ | Other traits and a haunt adding or taking dice from either side (`HauntScript::attack_modifiers`); the rest is not done |
| Per-haunt hooks that data cannot express (turn start/end, death, discovery, item gained or lost, win check) | ✅ | `HauntScript` with no-op hooks, `DataScript` for a def, and `Game::register_script` for a haunt with code (`a_registered_script_takes_the_place_of_the_data_and_its_hooks_are_called`, `a_script_can_hold_the_data_script_and_pass_hooks_on`). While a hook runs the script is out of the game, so what it does does not call hooks again |

Still not done from the core rules: the defender's roll aids and the called number in combat; monsters that `explore` are left for a haunt that needs them, and monsters that take, steal or trade items by choice for the haunts that use them. (The Spirit Board's "before you move" limit is done: `the_spirit_board_is_only_used_before_moving`.)

## The 50 haunts

Both haunt books (`assets/scans/ocr/book-traitors-tome.md` and `book-secrets-of-survival.md`) were read, a haunt at a time, against the framework above. **No haunt can be written as data alone.** What data can say today: monster stat blocks, setup placing, counters and the usual goals. Nearly every haunt also needs a player action that the haunt defines (a task roll), tokens carried like items, or a monster that a player controls. The gaps are numbered; the table after the per-haunt list says which engine part each one is.

### Per haunt

| # | Haunt | Beyond what data says today (gap numbers) |
|---|---|---|
| 1 | The Mummy Walks | ordered task rolls in rooms or with the Book (G1); the Girl as a token and a Mummy that carries items (G4); steal on a win by 2, banish only by Sanity with the Book there (G5); teleport on a low move roll (G2); a room at least 5 away (G9); a goal of three things in one room (G7) |
| 2 | The Séance | séance rolls with the Spirit Board or Pentagram Chamber, bones found and buried (G1, G4); the track at the end of the summoner's turn (G8); no attacks until done, the Ghost hit only by some things (G5); collapse that kills (G10) |
| 3 | Frog-Leg Stew | the Frog state (G6, G3); the Cat hunts only Frogs (G2); the Witch unharmable until a form change (G5); dig, cast, un-frog (G1) |
| 4 | Web of Destiny | the track at the end of the traitor's turn (G8); a trapped revealer who cannot reach the skull (G6, G3); the web as the thing attacked (G5); reroll blanks (G17); the front door opened by a roll (G14) |
| 5 | I Was a Teenage Lycanthrope | bitten, then a roll to turn (G6); Werewolves cannot reach the skull and take half damage (G3); killed only by Revolver and Bullets (G5, G4); a shared win (G7); +1 Might or Speed by choice (G16) |
| 6 | The Floating Eye | the traitor's figure removed but their seat still plays (G11); mind control instead of damage (G3, G6); the ship roll (G1); goal "dead or on the ship" (G7) |
| 7 | Carnivorous Ivy | paired Root and Tip (G13, G2); the Tip grabs and drags a hero (G3, G6); Plant Spray crafting (G1, G4); destroy an item as the goal (G7) |
| 8 | Wail of the Banshee | movement by a roll table (G2); the wail on passing through (G13); unattackable (G5); exorcism rolls, sources spent once (G1) |
| 9 | The Dance of Death | tiles connected as the players choose (G10); a Sanity roll each turn, forced moves (G6); a Sanity skull makes a traitor, not a death (G3); a Speed attack (G5); the Holy Symbol cannot be given (G4); rolls with it in the room (G1) |
| 10 | Family Gathering | zombies in distinct rooms (G9); the traitor's figure removed (G11); trapped zombies (G13, G2); goal "all trapped" (G7) |
| 11 | Let Them In | face-down Specters (G13); opening a window or the front door for a move (G14); the Madman's own movement (G2); no attacks until done (G5); exorcism (G1) |
| 12 | Fleshwalkers | one Twin per hero with that hero's stats (G13); a dead hero's player plays the Twin (G11, G2); -1 to every trait against your own Twin (G3); stunned Twins that can be attacked (G5); a win for each player (G7) |
| 13 | Perchance to Dream | a sleeping body (G6, G11); a secret escape-room count (G12, G9); a Might attack that deals mental damage (G3); a kill only when the hero began it (G5); wake rolls (G1) |
| 14 | The Stars Are Right | sacrifices by kind, corpses that are heavy, Paint with a carry limit (G4); throwing from the next room (G1); Cultists that carry and steal (G2) |
| 15 | Here There Be Dragons | fire in an area with tables, two attacks a turn, typed damage (G13, G3); Antique Armor heavy and unique (G4); +4 to the total (G17); either/or room placement (G9) |
| 16 | The Phantom's Embrace | a roll against the track (G8); an appearance in place of the card on a basement discovery (G15); a Phantom that never attacks (G5); a defuse roll (G1); the front door (G14) |
| 17 | A Breath of Wind | a monster that carries, steals and gains a track from it (G13, G8); a steal that replaces damage (G3); Candle searches (G1, G4) |
| 18 | United We Stand | the traitor's Speed from the players, immune to physical damage (G3, G6); fire that spreads and kills, sub-rooms of the Entrance Hall (G10); the front door (G14); Furnace task (G1); a kill count goal (G7) |
| 19 | A Friend for the Ages | Paint as a carried token (G4); immune to all but one source (G3); the traitor places any tile (G10); destroy 3 Paint (G7); Gallery task (G1) |
| 20 | Ghost Bride | the traitor moves the Bride, a groom picked by the Ring (G2, G11, G13); the wedding as a track (G8); the Corpse is heavy (G4); ordered steps (G1); goal with two items (G7) |
| 21 | House of the Living Dead | a dead hero plays a Zombie (G2, G11); the Lord harmed only by the Medallion's holder (G5); Zombies placed in a cycle (G9); draw 3 keep 1 (G15); goal "Lord or all Zombies" (G7) |
| 22 | The Abyss Gazes Back | rooms collapse each turn at a rate by the track (G10, G8); a dead traitor still takes turns (G11); exorcism (G1); a room chosen by a player (G9); an event redirected (G15) |
| 23 | Tentacled Horror | paired Arm and Sucker with stats by the track (G13, G8); a grab that replaces damage (G3, G6); the Head found by a roll table (G1) |
| 24 | Fly Away Home | bats spawned by a roll up to a cap, attached to a hero (G13, G6); an organ (G1); the bats' damage at turn start (G6) |
| 25 | Voodoo | a secret choice of doll for each room (G12); the track at the end of the traitor's turn (G8); explore without stopping (G15); a search that must be answered truthfully (G1, G12); goal over half (G7) |
| 26 | Pay the Piper | Rats in each unoccupied symbol room (G9); a group attack (G5); the Pentagram Chamber barred to heroes (G6); a ritual roll (G1) |
| 27 | Amok Flesh | a Blob that spreads through doors and specials (G10); entering it makes a Blob-person with a turn of its own (G6, G11); ingredients (G1) |
| 28 | Ring of King Solomon | a portal at least 4 away (G9); numbered Demons (D); Demons that steal and are hero-controlled once won (G4, G2); +2 Sanity vs the Lord (G17) |
| 29 | Frankenstein's Legacy | +2 to an attack's result (G17); Torches as carried tokens (G4); ranged attacks on a monster with a custom defeat (G5); a push roll (G1) |
| 30 | Tomb of Dracula | Dracula active from a track value (G13, G8); Domination: a Sanity attack dealing Speed damage that pulls (G5, G3); a hero converts at the Speed skull (G3); a Chapel entry roll (G6); daily -1 to monsters (G13) |
| 31 | Airborne | basement tiles removed, the elevator filled (G10); the basement barred (G6); parachutes as items (G4); a search per omen room (G1); individual winners (G7) |
| 32 | Lost | the house rebuilt around the start (G10); an organ roll with additive bonuses (G17, G1); tokens placed by roll (G1) |
| 33 | An Invocation of Darkness | an extra turn now (G11); rolls that each cost a move (G1); an Elder God the player controls (G2, G11); goal "kill the traitor before" (G7) |
| 34 | Guillotines | public numbered collars beside hidden tokens (G12); Keys as carried tokens (G4); a track with an owner (G8); a forced reveal before a death (G3); collar rolls (G1) |
| 35 | Small Change | doorways as spaces, a roll to use stairs, no card draws, room effects off (G6, G15); a capture instead of damage (G3); the Toy Airplane carries heroes (G4); half escape (G7); the traitor may not attack (G5) |
| 36 | Better with Friends | the Rowboat is heavy (G4); flooding by the track (G6, G8, G3); the Rowboat attacked (G5); half escape with it (G7) |
| 37 | Checkmate | Death placed by choice (G9); hidden Seals (G12); Seals carried and broken (G4, G1); the traitor barred from Death's room (G6); chess at the monster turn (D with a script) |
| 38 | Hellbeasts | new bats as many as the move roll, no attacks (G13, G2); a burn with a cap on reduction (G3); exorcism (G1) |
| 39 | The Heir | a secret heir, secret placements (G12); the track at the end of the traitor's turn (G8); a 2-dice attack with no defence (G5); a goal about one explorer (G7) |
| 40 | Buried Alive | a secret room (G12); the track (G8); search and dig rolls (G1); the Spirit Board locked, with a chart (G4, G16) |
| 41 | Invisible Traitor | a hidden position, not slowed (G6, G12); attacks on a room and with no defence (G5); a steal by Speed chart (G1) |
| 42 | Comes the Hero | setup that runs card effects (G16); an immortal traitor (G3); bodies as heavy tokens (G4); a Statue the heroes move (G13, G2); rolls (G1) |
| 43 | The Star-Sickness | two tokens each from 1..2N (G12); a track owned by one explorer (G8); an area attack with more than 8 dice (G17); an inject that replaces damage (G3, G5); the Alien the traitor returns as (G11); the most recent traitor loses (G7) |
| 44 | Death Doth Find Us All | ages per explorer (G1); acts even when dead (G11); the Medallion barred from the traitor (G4); a choice of traits (G16) |
| 45 | Tick, Tick, Tick | the track (G8); the traitor cannot move (G6); a defuse roll with a failure chart (G1); the Dynamite carried (G4) |
| 46 | The Feast | Victims on the heroes' side that walk by a rule (G2, G13); the front door opened by a roll (G14); slowing by side (G6); conditional goals (G7) |
| 47 | Worm Ouroboros | two Heads one player controls (G11, G2); a Body left in each room, slowing heroes (G13, G5); not drawing cards (G15) |
| 48 | Stacked Like Cordwood | a monster back with +1 each time (G13); a cursed weapon found by rolls (G1, G16); the Vault open (D) |
| 49 | You Wear It Well | heroes as Souls: through walls, mental only, physical taken as mental (G6, G3, G5); rolls for the ritual (G1) |
| 50 | Treasure Hunt | twenty numbered face-down Clues (G4, G12); collapsing rooms (G10); a trait cannot reach the skull (G3); one hero wins (G7) |

### The gaps

| # | Gap | Haunts that need it (about) |
|---|---|---|
| G1 | **Haunt actions and task rolls.** A player-chosen action offered by condition (a room in a set, an item or token held, someone present), a roll N+ or a chart, once a turn, once per source, or costing movement, with ordered steps. Effects: change a counter, place, give or destroy a token. A card `Effect` that changes a counter. | 37 |
| G2 | **Monster control.** The traitor (or a hero, or a dead player) moves a monster and picks its attack; monsters on the heroes' side; scripted movement (facing walkers, roll tables, standing still, teleporting); monsters that never attack. | 25 |
| G3 | **A hook before damage or death for explorers**: immunity, conversion, halving, a floor above the skull, a skull that makes a traitor or monster, a forced reveal. A combat result other than damage (capture, grab, mind control, inject, knock-back). | 22 |
| G4 | **Tokens carried as items**: picked up, traded, stolen, heavy (2 spaces a room), a carry limit, who may carry, locked, unique; bodies and companions as tokens; numbered face-down pools. | 20 |
| G5 | **A hook on attack legality**: who may attack whom, when, with which trait; immunity only by a named item; attacking a token, an object or a room; attacks with no defence; a defeat that knows the attacker and who began. | 20 |
| G6 | **States on an explorer that a haunt sets**: trapped, Frog, asleep, soul, invisible, controlled, bitten, compelled to move, and what each forbids; per-explorer movement changes (dice for Speed, -1 per attached monster, forbidden rooms or floors, a roll to enter or to use stairs, not slowed). | 18 |
| G7 | **Goals**: thresholds (half escaped, over half dead), cause of death, one particular explorer, switching or negated goals, escape through a set of rooms or the outside edge with items, **winners per player**, a dead traitor's monsters still winning. | 15 |
| G8 | **The track**: advanced at the end of the traitor's turn (very common) or another's, with an owner, a start from an `Amount`, a vetoed advance, stats from a table keyed by the track. | 12 |
| G9 | **A richer `Place`**: a list of rooms, either/or, unoccupied, any symbol, adjacent, at least N away, distinct rooms, cycling in order, chosen by a player, secret. | 12 |
| G10 | **Changes to the house**: collapse or flood rooms (killing those in them), remove tiles, rebuild the house, place tiles where the player chooses, adjacency without doors, the three rooms of the Entrance Hall tile. | 8 |
| G11 | **Seats that still play**: a traitor taken off the board, dead or turned into a monster who keeps a turn; an extra turn; turn order from the revealer's left. | 8 |
| G12 | **Secret information**: traitor choices hidden from heroes, an heir hidden from the traitor, private notices, truthful answers, public numbered tokens, two tokens each. | 7 |
| G13 | **Monster runtime**: change stats while playing, active only from a track value, paired monsters, stats copied from an explorer, a rolled number spawned up to a cap, carrying items and explorers, hooks when a monster leaves a room and when the monsters' turn ends. | 10 |
| G14 | **Gated exits**: open the front door or a window by a roll or a move, leave and come back. | 6 |
| G15 | **Card and deck overrides**: replace the card a discovery draws, no draws, draw 3 keep 1, search a deck in a setup step, room effects off. | 6 |
| G16 | **Choices from scripts and setup steps**: which trait to lower, a room, an item; setup steps that run card `Effect`s. | 6 |
| G17 | **Roll changes beyond the dice count**: reroll blanks, +N to a total or to an attack's result, more than 8 dice. | 5 |

### Engine rules the books contradict

Four were wrong and are fixed (each with a test, named in the monsters row above): monsters moved toward and attacked the traitor who controls them; a blast stunned a monster instead of going through what its kind does when beaten; monsters never left their floor; and a monster always attacked with its first trait. What is left is part of the gaps above:

- Monster movement is only the AI's (G2); a monster attacks the first hero in its room, with no say for the traitor.
- The turn order of a haunt with no traitor is seat order from 0, not from the revealer (G11).
- `Winner` is only the heroes or the traitor, so an individual win (Airborne, Treasure Hunt, Star-Sickness) cannot be said (G7).
- The front door is always locked and the `escape` goal takes every living hero at once (G14, G7).
- The track moves only at the end of a round or the start of a turn (G8); `Secrets::deal` gives one token each (G12).
- Explorer damage has no hook, so nothing can give an explorer immunity (G3).

### The order to build the gaps in

1. G1, a task action and a counter `Effect`; 2. G3 and G5, the damage and attack hooks; 3. G2, monster control; 4. G4, carried tokens; 5. G8, the track's timings; 6. G9, the `Place` variants; 7. G6, explorer states; 8. G7, goals and winners per player; then the rest, as the haunts that need them are written. Each gap is an engine capability and a schema addition, tested by a made-up haunt in `crates/rules/tests/haunts.rs`.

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
- **Tokens** (`tokens[]`): placed and removed by `Game::place_token` and `remove_token`, with a button for those that can be used (`a_token_with_a_use_leaves_a_button_that_goes_with_it`).
- **Items**: `tradable`, `droppable`, `stealable`, `weapon`, `companion`, `roll_aids`, `once_per_turn`, `after_haunt_only`, `on_gain`, `on_lose`, `immune_in` (a holder skips what a room prints), `set_bonus` (the Candle), `damage_reduction`, `mental_as_physical`.
- **Rooms**: `windows`, `outside`, `barrier`, `harmful` and `beneficial` on a room's rules, `first_discoverer_only`, `no_end_turn` and `lands_outside` (data only, but checked on load).

Wired in this step (each with a test in `crates/rules/src/game/tests.rs`): token roll modifiers (`a_roll_token_changes_the_dice_of_those_in_the_room`), other explorers' freeing rolls (`others_can_try_to_free_you_from_debris_or_webs`), `first_discoverer_only`, a traitor ignoring harmful text, `prevents: act` (`a_condition_that_prevents_acting_stops_items_attacks_and_gifts`), `no_end_turn` (`a_room_nobody_may_end_a_turn_in_sends_them_on`), `lands_outside`, `place_room`, `draw_room_until` and `place_next_room` (`place_room_the_walls_and_the_lost_one_put_rooms_in_the_house`; when the table can say the floor, the player picks the place and turn as for a fall: `a_room_a_card_puts_in_the_house_goes_where_the_player_picks`, `the_next_room_a_card_draws_is_put_where_the_player_picks`), `relocate_room` (the moving room's pick, as the elevator's), `add_link` and `cross_link` (`a_secret_passage_links_two_rooms_and_costs_one_space`; the wall switch is a token with a roll that crosses), `peek_stack` (`peeking_at_a_stack_says_what_is_on_top`), `area_roll` (`dynamite_makes_everyone_in_the_room_and_next_door_roll_and_stuns_monsters`), `pull_closer` (`the_bell_pulls_monsters_one_room_closer`) and `must_attack` (`bloody_vision_forces_an_attack_once_the_card_is_put_away`).

A floor with no free doorway and rooms left is rearranged by the active player, a room and then a place from prompts (`game/rearrange.rs`, `a_room_moved_while_rearranging_a_floor_goes_where_it_is_chosen`, `a_floor_with_no_free_doorway_and_rooms_left_is_asked_to_be_rearranged`; there is no test that the elevator won't seal a floor). The scripted effects (`creepy_puppet_spear`, `no_attack_this_turn`, `music_box_toggle`, `dog_errand`, `mask_toggle`) are in `game/scripts.rs` and `game/errand.rs`, and the stack effects (`arrange_stack`, `search_stack`) in `game/stacks.rs`, each with tests.

## Next

1. The rest of "Still not wired" above, with its tests.
2. Build the gaps in "The 50 haunts" in the order given there, then write the haunts as `HauntDef`s with a script for each that data cannot say.
