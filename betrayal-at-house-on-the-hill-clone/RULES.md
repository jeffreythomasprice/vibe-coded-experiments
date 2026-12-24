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
| …each explorer is on one side of the barrier; they cannot fight or interact across it; landing in one lets you choose the side | 🧩 | `rules::movement::{Part, can_interact}`. Positions on a side are not tracked |
| Entrance Hall, Foyer and Grand Staircase are three rooms on one tile | ✅ | |
| Coal Chute: you slide to the Basement Landing, and can't end a turn on it | ✅ | One-way `StairLink` |
| Collapsed Room: only the first explorer to discover it rolls; later explorers may fall on purpose | ⚠️ | Only the discoverer rolls (`Game::discoverers`, `only_the_first_to_discover_the_collapsed_room_rolls`). Falling on purpose and the Below Collapsed Room token are not modelled |
| Junk Room: you still make it out if your Speed drops | ✅ | The turn's moves are set when it starts, so losing Speed mid-move does not strand you |
| Mystic Elevator: roll 2 dice and move it; once a turn; anyone inside goes with it | ✅ | `Effect::MoveRoom` |
| …it is moved once per traitor-and-monster round; the traitor chooses where it goes; it will not move if that would seal a floor | ✅ | Once a round: `the_elevator_moves_once_between_the_traitors_turns`. It will not leave a floor with no open doorway left (`House::spots_for`; no test of its own). The traitor chooses where a hero's roll sends it (`Game::elevator_chooser`, tests under "Traitor's powers" above) |
| Vault: if you land inside, you arrive outside the locked door; a Vault Empty token once opened | ⚠️ | Landing puts you in a room next to it (`the_vault_lands_you_outside_its_door`). The Vault Empty token is not placed |

## Cards and items (pp. 10–12)

| Rule | | Where |
|---|---|---|
| Event: read, follow, discard unless ongoing | ✅ | `cards::Resolution` |
| Item: you hold it; use it once on each turn | ✅ | `Inventory`, `ItemUse` |
| Omen: you hold it, most work like items | ✅ | An omen card is an `Item` with `omen` set, and is dealt and held like one (`an_omen_card_goes_into_the_inventory_and_is_counted`) |
| Trade an item to someone in your room, once a turn | ✅ | `Game::give_item`, a button on the panel (`an_item_is_given_once_a_turn_and_only_if_it_can_be_traded`) |
| Drop any number of items into a pile in your room; anyone can pick them up | ✅ | `Game::drop_item` into `Game::floors`, shown as a `P` marker on the room (`an_item_is_dropped_into_a_pile_and_picked_up_once_a_turn`) |
| Pick up from a pile, once a turn | ✅ | `Game::pick_up`, a button for each item in the pile (same test) |
| Each item gets only one of use, trade, drop, steal or pick up per turn | ✅ | `Game::ledger`: use, give, drop and pick-up record into it (`an_item_used_cannot_also_be_traded_in_the_same_turn`). A weapon used to attack is not yet recorded as used |
| Items that cannot be traded, dropped or stolen (the Bite, Dog, Girl, Madman, Armor, Blood Dagger…) | ⚠️ | `tradable`, `droppable` and `stealable` on cards; dropping, giving and stealing honour them (✅, `a_held_item_can_be_dropped_on_its_holders_turn`, `an_item_is_given_once_a_turn_and_only_if_it_can_be_traded`) |
| Weapons: one per attack, optional, only on attacks, Axe +1 die, Spear +2… | ✅ | The weapon is chosen from a prompt and adds its `extra_dice` (`Game::make_attack`); ranged ones reach other rooms in line of sight. Weapon `cost` effects are not carried out |
| Companions follow whoever has custody | ⚠️ | They pass with the item (given, stolen, left by the dead and claimed by whoever next enters: `the_dead_leave_their_things_in_a_pile_and_companions_wait_to_be_claimed`). Their errands (`dog_errand`) and where they stand are not wired |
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
| Both roll the stat; the higher wins and deals the difference as physical (Might, Speed) or mental (Sanity, Knowledge) damage; a tie hurts no one | ✅ | `Game::make_attack`; the damage is a card that asks how it is split (`a_strong_attacker_deals_damage_as_a_card_that_asks_how_to_split_it`). The dice are not shown: the totals are said on the status line. Roll aids are not offered in combat |
| You can't use a trait on an opponent who lacks it | ✅ | Only the stats the foe has are offered (`defence_stats`) |
| Monsters are stunned, not killed; a stunned monster still defends, but the hero takes no damage if they lose | ✅ | `an_attack_rolls_both_sides_once_a_turn_and_stuns_a_monster` |
| Distance attacks: the Revolver, through a straight line of doors; no damage to you if you lose | ⚠️ | `Game::foes` offers those in line of sight to someone with a ranged weapon, and `combat::resolve` spares the loser; no test plays one |
| Steal an item instead of dealing 2 or more physical damage; not by distance; monsters can't | ✅ | `a_winner_of_2_or_more_physical_may_steal_a_tradable_item_instead` |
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
| Moving past opponents: 1 extra space to leave a room per opponent; you can always move at least 1; stunned monsters don't count | ⚠️ | The room you start in slows every move (`an_opponent_in_the_room_makes_leaving_it_cost_an_extra_space`); rooms passed through on the way do not yet |
| Traitor's powers: ignore harmful room text, decline an event or the Bite, choose the elevator's destination | ✅ | Ignoring harmful text (`the_traitor_ignores_harmful_room_text_but_a_hero_does_not`) and declining before a roll, by a button (`the_traitor_can_ignore_an_event_before_rolling`, `a_hero_cannot_ignore_an_event`). When a hero moves the elevator the traitor, once known, picks where it goes: `Game::pick_by` refuses a hero's pick (`once_the_traitor_is_known_they_choose_where_a_heros_elevator_goes`, `the_traitor_moving_the_elevator_chooses_for_themselves`); a hidden traitor does not until revealed (`a_hidden_traitor_does_not_choose_the_elevator_until_known`). The screen does not ask whose click it is: `Game::pick` takes it as the right person's |
| Monsters: roll Speed for moves, once per group; stunned; one attack; ignore harmful text; no trait gains from rooms; can't explore or carry items | ⚠️ | `Game::spawn_monster` and `monsters_take_turns`: roll Speed once per kind (or each, `group_moves`, or a fixed number), move toward the nearest explorer on the floor (through walls if `passes_walls`), one attack, a stunned one misses its turn (`a_monster_takes_its_turn_attacks_once_and_a_stunned_one_misses_it`). Monsters from a `MonsterDef` take stats from the player count, the track or a counter (`a_monster_is_made_from_counters_the_track_hit_points_and_immunities`). `explores` and `carries` are carried on the kind but nothing uses them yet; monsters are numbered markers, `S` when stunned, with no art |
| Monsters stuck in the basement: the traitor may place the Stairs From Basement | ❌ | Not done |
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

Left over from before this step, still not done: `arrange_stack` and `search_stack`, the scripted effects, the barrier's part-of-room per explorer, the floor-seal rearrangement, the Vault Empty and Below Collapsed Room tokens, falling on purpose into the Collapsed Room, roll aids in combat, a weapon's `cost`, slowing by opponents in rooms walked through, the stuck-in-the-basement rule, and an omen's own effect.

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
| It Is Meant to Be | event | yes | - | arrange stack (peeking works) |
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
| Creepy Puppet | event | yes | `creepy_puppet_spear` | script |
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
| Sacrificial Dagger | item | yes | `no_attack_this_turn` | script |
| Rabbit's Foot | item | yes | - | no |
| Blood Dagger | item | yes | - | no |
| Adrenaline Shot | item | yes | - | no |
| Lucky Stone | item | yes | - | no |
| Puzzle Box | item | yes | - | no |
| Axe | item | yes | - | no |
| Angel Feather | item | yes | - | no |
| Idol | item | yes | - | no |
| Music Box | item | yes | `music_box_toggle` | script |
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
| Dog | omen | yes | `dog_errand` | script |
| Spirit Board | omen | yes | - | no |
| Spear | omen | yes | - | no |
| Bite | omen | yes | - | no |
| Madman | omen | yes | - | no |
| Holy Symbol | omen | yes | - | no |
| Skull | omen | yes | - | no |
| Mask | omen | yes | `mask_toggle` | script |
| Girl | omen | yes | - | no |
| Crystal Ball | omen | yes | - | search stack |
| Book | omen | yes | - | no |
| Ring | omen | yes | - | no |

Beyond the cards, the data and engine now have:

- **Effects**: `attack`, `must_attack`, `set_lowest`, `all_lowest`, `lowest_chosen`, `raise_to_start`, `roll_each_trait`, `gain_checked`, `lose_checked`, `roll_chart`, the moves (`move_adjacent`, `move_other_adjacent`, `move_to_explorer`, `move_to_any_of`, `pull_closer`), rooms (`place_room`, `draw_room_until`, `place_next_room`, `relocate_room`), links and stacks (`add_link`, `cross_link`, `peek_stack`, `arrange_stack`, `search_stack`), items (`return_item_to_deck`, `discard_random_item_by_right`, `give_item`, `steal_item`, `discard_self`, `drop_item_in`, `replace_item`), tokens (`place_token`, `remove_token`, `use_token`), and `for`, `either`, `if`, `store_roll`, `area_roll`, `keep_condition`, `script`.
- **Conditions**: `freeable_by_others`, `cured_by` (rooms, an item that raises a trait, holding an item, ending the turn with another explorer), `prevents` and `movement: one_room`. Wired in `Game`: the holder's own tries and letting go after `max_attempts` (`what_others_can_free_you_from_lets_go_after_its_tries`), every cure (`a_condition_is_cured_by_*`), and `one_room` (`a_condition_is_cured_by_holding_what_cures_it`).
- **Who**: `basement` and `exposed`, with `who_rooms` (`a_card_for_the_basement_or_for_the_exposed_reaches_only_those`); `redirect` passes a card to another explorer (`a_card_can_pass_to_the_next_explorer`).
- **Tokens** (`tokens[]`): placed and removed by `Game::place_token` and `remove_token`, with a button for those that can be used (`a_token_with_a_use_leaves_a_button_that_goes_with_it`).
- **Items**: `tradable`, `droppable`, `stealable`, `weapon`, `companion`, `roll_aids`, `once_per_turn`, `after_haunt_only`, `on_gain`, `on_lose`, `immune_in` (a holder skips what a room prints), `set_bonus` (the Candle), `damage_reduction`, `mental_as_physical`.
- **Rooms**: `windows`, `outside`, `barrier`, `harmful` and `beneficial` on a room's rules, `first_discoverer_only`, `no_end_turn` and `lands_outside` (data only, but checked on load).

Wired in this step (each with a test in `crates/rules/src/game/tests.rs`): token roll modifiers (`a_roll_token_changes_the_dice_of_those_in_the_room`), other explorers' freeing rolls (`others_can_try_to_free_you_from_debris_or_webs`), `first_discoverer_only`, a traitor ignoring harmful text, `prevents: act` (`a_condition_that_prevents_acting_stops_items_attacks_and_gifts`), `no_end_turn` (`a_room_nobody_may_end_a_turn_in_sends_them_on`), `lands_outside`, `place_room`, `draw_room_until` and `place_next_room` (`place_room_the_walls_and_the_lost_one_put_rooms_in_the_house`, the room goes in the first place it fits rather than where the player picks), `relocate_room` (the moving room's pick, as the elevator's), `add_link` and `cross_link` (`a_secret_passage_links_two_rooms_and_costs_one_space`; the wall switch is a token with a roll that crosses), `peek_stack` (`peeking_at_a_stack_says_what_is_on_top`), `area_roll` (`dynamite_makes_everyone_in_the_room_and_next_door_roll_and_stuns_monsters`), `pull_closer` (`the_bell_pulls_monsters_one_room_closer`) and `must_attack` (`bloody_vision_forces_an_attack_once_the_card_is_put_away`).

Still not wired: `arrange_stack` and `search_stack` (the stack's cards are only listed in a note), the scripted effects (`creepy_puppet_spear`, `no_attack_this_turn`, `music_box_toggle`, `dog_errand`, `mask_toggle`), `harmful`/`beneficial` effects on monsters, the barrier's part-of-room per explorer, the floor-seal rearrangement, the Vault Empty and Below Collapsed Room tokens, falling on purpose into the Collapsed Room, roll aids in combat, a weapon's `cost`, slowing by opponents in rooms walked through, and the stuck-in-the-basement rule.

## Next

1. The rest of "Still not wired" above, and the tests for it.
2. Write the 50 haunts as `HauntDef`s (and a script for each that data cannot say), starting with the ones that use only what the framework has; the task roll (a roll that adds to a counter) and non-hidden face-down tokens come first.
