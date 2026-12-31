# Simulating games

`tools/simulate` plays whole games with no browser. Every player makes random legal moves, a seed always plays out the same way, and a scenario file can fix as much of the game as you like and say what should come of it. It is the quickest way to try one haunt, and to check that a change to a haunt has not broken it.

```bash
cargo run --profile simulate -p simulate -- scenarios/mummy.toml            # the file's seeds, then a summary
cargo run --profile simulate -p simulate -- scenarios/mummy.toml --seed 7   # one game, with its full log
cargo run --profile simulate -p simulate -- --haunt 12 --players 4 --count 20   # no file needed
```

Use `--profile simulate`. It is optimized but still panics on overflow and failed debug assertions, which `--release` would let through. A game of the haunt takes a second or so of one core, and one played from the first turn about ten.

Games are played in parallel, on every core, and reported in seed order, so a sweep of 40 takes seconds. `AUTOPLAY_THREADS=N` limits that (`1` plays one at a time, for a profiler or a readable `RUST_LOG`). Once built, `target/simulate/simulate …` runs the same thing without cargo's checks.

| Option | |
|---|---|
| `--haunt N` | Start haunt N, with everything else from the seed. Not with a file. |
| `--players P` | 3 to 6. Not with a file. With no `--haunt`, games are played from the start. |
| `--seed S` | Play only this seed and print its log. |
| `--count C` | Play C seeds, starting at the scenario's `seed`. |
| `--max-moves M` | Instead of the scenario's `max_moves`. |
| `--log` | Print the log of every game. |
| `--save-profile CSV` | Play each game's journal over again and measure what a save would cost with a snapshot every X turns, for X from 1 to 100 and three policies of what to keep: one row per turn of every game in `CSV`, a summary by game length in `CSV` with `.summary.csv`, and a table on stdout. Use `--max-moves 30000` to let games run to hundreds of turns. This is how `SNAPSHOT_EVERY_TURNS` was chosen. |
| `--data PATH` | Read another `data.toml`. |

The log goes to stdout. Warnings from the rules go to stderr; `RUST_LOG` changes what is shown; `RUST_LOG=client=info,server=debug,rules=info,house=info` shows every command and what came of it.

The exit code is non-zero if any game panics or stalls, an expectation is missed, or the scenario is wrong.

## Changed a haunt?

1. Run its scenario, if it has one in `scenarios/`.
2. Sweep it: `cargo run --profile simulate -p simulate -- --haunt N --players 3 --count 50`, and again with 6 players. Look at who wins and why. A side that never wins, or a reason you expected and do not see, is worth reading a log for.
3. `cargo test`, which runs every haunt at every player count and every committed scenario.

If you added something a haunt depends on, commit a scenario for it: it will be checked from then on.

## What a pass tells you, and what it does not

It tells you the haunt starts as the scenario says, that no game panics or gets stuck, and that the endings you asked for can still be reached.

It does not tell you that each ruling is right. The players move at random: they do not head for their goals, so a haunt that needs several steps in order may rarely be won by the side that has to take them, and win rates say nothing about balance. Rules are checked one at a time by the tests in `crates/rules/tests/`. Nothing on screen is covered either.

## Scenario files

TOML, shaped by `schemas/scenario.schema.json` (the `#:schema` line gives editors completion). [scenarios/mummy.toml](scenarios/mummy.toml) is the commented example and [scenarios/natural.toml](scenarios/natural.toml) a short one. Everything is optional, except that the file must give a haunt number or say who or how many play. What is left out comes from the seed.

| Field | | Default |
|---|---|---|
| `name` | What the scenario is for. | |
| `seed`, `seeds` | The first seed, and how many consecutive ones are played. | 1, 1 |
| `max_moves` | Moves of the haunt before a game is given up on. With no `[haunt]`, the game before the haunt is limited by it too. | 2000 |
| `warm_up` | Moves of exploring before the haunt is started. | 40 to 200, by seed |
| `players` | 3 to 6. Those not named are picked by the seed. | the number named, at least 3 |
| `manual_monsters` | The traitor's player moves the monsters, not the game. | on even seeds |
| `rooms` | Room ids to build before play. | none |
| `tokens` | `{ token, room }`: tokens to put in rooms. | none |

### `[haunt]`

With it, the haunt is started after the warm-up. Without it, the game is played from the first turn and the haunt roll decides which begins.

| Field | | Default |
|---|---|---|
| `number` | 1 to 50. Required. | |
| `revealer` | A character named below, who starts the haunt and is given the omen. | whoever's turn it is |
| `omen`, `room` | The omen card and room it started in. The revealer stands in the room. | the first on the haunt chart |
| `counters` | `{ id = value }`, set once the haunt has begun. | |
| `monsters` | `{ id, room, count }`: more of the haunt's monsters. | |

The traitor cannot be chosen directly, as each haunt has its own rule for picking them. Steer it with `revealer` and `stats`, and check it with `expect.start.traitor`.

### `[[characters]]`

In the order they sit.

| Field | |
|---|---|
| `id` | A character in `data.toml`. Required. |
| `items` | Ids of item or omen cards, which are taken out of their decks, or of the haunt's own items. |
| `stats` | `{ might, speed, sanity, knowledge }`, any of them. Each must be a value on that character's track. |
| `at` | A room id, built if need be. |

### Order of setup

1. The party is made, and every room named anywhere is built.
2. The cards in `items` (and the omen) are taken out of their decks, so nobody draws them.
3. The warm-up is played, with the house's own haunt held off, and turns pass until it is the revealer's.
4. Items are given, then stats set, then characters placed. They therefore hold exactly as the haunt starts.
5. The haunt begins. Once its opening questions have been answered, `expect.start` is taken, and then `tokens`, `counters` and `monsters` are applied.

With no `[haunt]`, items, stats, places and tokens are applied before the first turn.

A mistake is refused with the field it is in: an unknown id, a room that does not fit, a card given twice, or a stat value that is not on the track (the error lists those that are).

### `[expect]`

Without it, a scenario still fails on a panic or a stall.

| Field | Holds when |
|---|---|
| `finished` | at least this percentage of games end with a winner |
| `heroes_win`, `traitor_wins` | that side wins at least this many games |
| `reasons` | each of these happens at least once, worded as the summary words them |
| `counters_reached` | `{ id = n }`: each counter reaches `n` in some game |
| `start.traitor`, `start.monsters`, `start.counters` | every haunt begins with this traitor, these numbers of monsters and these counter values |

The `start` checks hold of each game. The others are about all the games together, so they are skipped with `--seed` or `--count`.

Ask for things that happen comfortably often. A change to how dice or choices are used reshuffles every game, so an ending seen once in forty seeds will sooner or later go missing for no fault of the haunt.

## Reading a log

`== Name's turn, in the Room (stats 5/4/3/3)` gives Might, Speed, Sanity and Knowledge. Lines at the margin are what a player chose to do; indented lines are the game's own event log (`rules::game::LogEntry`, the same one the screen's log shows with `L`): cards drawn, dice with their faces, total and what the chart made of it, `gained 1 might (2 -> 3) [Card]`, items gained and lost, deaths, a haunt's counters (`Clues: 1 -> 2 of 4`), its track and where its monsters go, and everything the rules said. `***` marks the haunt beginning and ending.

## A stuck or panicked game

The summary prints the seed and the command that replays it. `stuck` means 80 moves in a row changed nothing: look at the last lines of the log for the move being repeated, and at the state printed after `stuck:`. It is either a game bug (something open that no legal move answers) or a gap in the players (`crates/autoplay/src/player.rs`), which have to know how to answer everything the screen can.

## The code

`crates/autoplay` holds the players (`player.rs`), the scenario types and checks (`scenario.rs`), playing a seed (`run.rs`, which writes the players' moves and prints the game's event log between them) and the expectations (`expect.rs`); `tools/simulate` is the command line. A new kind of action in the game needs a move in `player.rs`, or the simulator will never try it.

A seed repeating depends on nothing in the rules going through a `HashMap` or `HashSet` in an order that matters. `crates/autoplay/tests/simulator.rs` plays every haunt twice to catch that.
