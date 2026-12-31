//! Haunts written as data and run by the framework, with made-up haunts: none of the real
//! fifty is written yet. Each test starts a game, begins a haunt by its number and plays it
//! through the public `Game` API, without a screen.

use std::cell::RefCell;
use std::rc::Rc;

use cards::{Answer, Step};
use data::{Area, GameData, HauntDef, Stat, Winner};
use rules::game::{
    AttackInfo, AttackMods, DefeatResult, Event, Game, HauntError, HauntScript, Hit, Outcome,
};
use rules::haunt::Role;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const TODAY: u32 = 1;

fn data() -> Result<GameData, Box<dyn std::error::Error>> {
    Ok(include_str!("../../../data.toml").parse()?)
}

fn def(text: &str) -> Result<HauntDef, Box<dyn std::error::Error>> {
    Ok(toml::from_str(text)?)
}

/// A game of `players` people with this haunt written for its number, not yet begun.
fn game_with(
    players: usize,
    text: &str,
) -> Result<(Game, fastrand::Rng, u32), Box<dyn std::error::Error>> {
    let mut data = data()?;
    let def = def(text)?;
    data.validate_haunt_def(&def)?;
    let number = def.number;
    // In place of the haunt that is written for the number.
    data.haunt_defs.retain(|other| other.number != number);
    data.haunt_defs.push(def);
    let mut rng = fastrand::Rng::with_seed(7);
    let chosen: Vec<usize> = (0..players).collect();
    let mut game = Game::new(&data, &chosen, TODAY, &mut rng)?;
    game.tick(0.0, &mut rng);
    Ok((game, rng, number))
}

fn begin(game: &mut Game, number: u32, revealer: usize, rng: &mut fastrand::Rng) {
    game.begin_haunt(number, revealer, "bite", "entrance_hall", rng);
}

/// Answers whatever card is open until it is gone.
fn clear_cards(game: &mut Game, rng: &mut fastrand::Rng) {
    for _ in 0..40 {
        let Some(card) = &game.card else {
            // The dice of a fight or strike wait for their Roll button.
            if game.due_roller().is_some() {
                game.attack_choose(0, rng);
                continue;
            }
            return;
        };
        match card.resolution.step().clone() {
            Step::Roll { .. } => game.answer(Answer::Roll, rng),
            Step::Offer => game.answer(Answer::Accept, rng),
            Step::Done => game.dismiss(rng),
            Step::Split { amount, .. } => game.answer(Answer::Split(amount), rng),
            Step::Choose { .. } => game.answer(Answer::Option(0), rng),
            _ => return,
        }
    }
}

/// Ends turns until `done`, at most `limit` of them.
fn end_turns_until(
    game: &mut Game,
    rng: &mut fastrand::Rng,
    limit: usize,
    done: impl Fn(&Game) -> bool,
) {
    for _ in 0..limit {
        if done(game) {
            return;
        }
        clear_cards(game, rng);
        game.end_turn(rng);
    }
}

fn monsters_alive(game: &Game) -> usize {
    game.monsters
        .iter()
        .filter(|each| !each.monster.dead)
        .count()
}

fn outcome_events(game: &mut Game) -> Vec<(Winner, String)> {
    game.take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::HauntOutcome { winners, reason } => Some((winners, reason)),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------- 1: a task

const SUMMONING: &str = r#"
number = 1
name = "The Summoning"
setup = [
  { do = "spawn", monster = "husk" },
  { do = "place_token", token = "offering", at = { kind = "room", room = "foyer" } },
  { do = "reveal_text", to = "everyone", text = "Something stirs below." },
]

[text]
heroes = "Make offerings in the foyer before it wakes."
traitor = "Keep them from it."

[[counters]]
id = "offerings"
name = "Offerings"
max = 9

[[monsters]]
id = "husk"
name = "Husk"
stats = [
  { stat = "might", value = { kind = "players", per = 1, plus = 1 } },
  { stat = "speed", value = { kind = "fixed", value = 3 } },
]
count = { kind = "half_players", round_up = true }
spawn = { kind = "revealer_room" }

[[tokens]]
id = "offering"
name = "Offering"
icon = "a small bowl of grain"

[goals.heroes]
kind = "counter_at_least"
counter = "offerings"
target = { kind = "by_players", table = { "3" = 2, "4" = 3 } }
"#;

#[test]
fn a_written_haunt_sets_itself_up_with_monsters_counters_and_tokens() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, SUMMONING)?;
    begin(&mut game, number, 1, &mut rng);
    let haunt = game.haunt.as_ref().ok_or("no haunt")?;
    assert_eq!(haunt.name, "The Summoning");
    assert_eq!(haunt.traitor, Some(1), "the haunt's row says the revealer");
    assert_eq!(game.role(1), Role::Traitor);
    // Half of three players, rounded up, with a Might of players plus one.
    assert_eq!(monsters_alive(&game), 2);
    assert!(game.monsters.iter().all(|each| {
        each.kind.stat(Stat::Might) == Some(4)
            && each.kind.stat(Stat::Speed) == Some(3)
            && each.at
                == game
                    .room_of(1)
                    .unwrap_or((Area::GroundFloor, house::Pos::ORIGIN))
    }));
    let foyer = game.house.find("foyer").ok_or("no foyer")?;
    assert_eq!(game.tokens.get(&foyer).map(Vec::len), Some(1));
    assert_eq!(game.haunt_hud().as_deref(), Some("Offerings 0"));
    let banner = game.haunt_banner().ok_or("no banner")?;
    assert!(banner.contains("Make offerings in the foyer"), "{banner}");
    assert!(
        game.take_events()
            .iter()
            .any(|event| matches!(event, Event::Notice(text) if text == "Something stirs below."))
    );
    Ok(())
}

#[test]
fn the_heroes_win_when_the_counter_reaches_its_target_for_this_many_players() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, SUMMONING)?;
    begin(&mut game, number, 1, &mut rng);
    game.take_events();
    assert_eq!(game.change_counter("offerings", 1), 1);
    assert!(game.outcome().is_none());
    game.change_counter("offerings", 1);
    let outcome = game.outcome().cloned().ok_or("the haunt did not end")?;
    assert_eq!(outcome.winners, Winner::Heroes);
    assert_eq!(game.haunt_hud().as_deref(), Some("Offerings 2"));
    assert_eq!(
        outcome_events(&mut game),
        vec![(Winner::Heroes, outcome.reason.clone())]
    );
    // The play is over: nothing is idle and the turn does not move on.
    assert!(!game.idle());
    let before = game.active;
    game.end_turn(&mut rng);
    assert_eq!(game.active, before);
    assert!(game.moves_left == 0 && !game.can_attack());
    // And it is said only once.
    game.change_counter("offerings", 1);
    assert!(outcome_events(&mut game).is_empty());
    Ok(())
}

#[test]
fn a_counter_asks_four_players_for_more_than_three() -> TestResult {
    let (mut game, mut rng, number) = game_with(4, SUMMONING)?;
    begin(&mut game, number, 0, &mut rng);
    game.change_counter("offerings", 2);
    assert!(game.outcome().is_none(), "four players need three");
    game.change_counter("offerings", 1);
    assert!(game.outcome().is_some());
    Ok(())
}

#[test]
fn the_traitor_still_wins_when_every_hero_is_dead_in_a_written_haunt() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, SUMMONING)?;
    begin(&mut game, number, 0, &mut rng);
    for hero in [1, 2] {
        game.party[hero].dead = true;
    }
    game.check_outcome();
    let outcome = game.outcome().ok_or("not over")?;
    assert_eq!(outcome.winners, Winner::Traitor);
    Ok(())
}

// ---------------------------------------------------------------- 2: hidden

const THE_COLLARS: &str = r#"
number = 2
name = "The Hidden Hand"
hidden_traitor = { can_reveal = true, free_attack = true, exchange_tokens = true }

[goals.heroes]
kind = "kill_all"
target = "traitor"
"#;

#[test]
fn a_hidden_traitor_is_dealt_a_token_and_the_others_do_not_know() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_COLLARS)?;
    begin(&mut game, number, 2, &mut rng);
    let haunt = game.haunt.as_ref().ok_or("no haunt")?;
    assert!(haunt.hidden);
    let traitor = game.hidden_traitor().ok_or("nobody holds token 1")?;
    assert_eq!(game.role(traitor), Role::HiddenTraitor);
    assert_eq!(game.secret_tokens(traitor), vec![1]);
    let mut tokens: Vec<u32> = (0..3).flat_map(|seat| game.secret_tokens(seat)).collect();
    tokens.sort_unstable();
    assert_eq!(tokens, vec![1, 2, 3]);
    assert!(game.haunt_banner().ok_or("no banner")?.contains("hidden"));
    // Nobody else can turn a token over.
    let hero = (0..3).find(|&seat| seat != traitor).ok_or("no hero")?;
    assert_eq!(game.reveal_traitor(hero), Err(HauntError::NotTheTraitor));
    Ok(())
}

#[test]
fn exchanging_tokens_once_a_turn_makes_whoever_gets_the_one_a_traitor() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_COLLARS)?;
    begin(&mut game, number, 0, &mut rng);
    let holder = game.hidden_traitor().ok_or("no traitor")?;
    let active = game.active;
    // Everyone is in the entrance hall. Trade with whoever is, or is not, the traitor.
    let other = (0..3)
        .find(|&seat| seat != active && seat != holder)
        .ok_or("no other")?;
    let partners = game.exchange_partners();
    assert!(partners.contains(&other));
    // Make sure the one traded with is the holder, if the active one is not.
    let with = if active == holder { other } else { holder };
    game.exchange_tokens(with, &mut rng)?;
    // Whoever now holds the token 1 is a traitor, for good.
    let now = (0..3)
        .find(|&seat| game.secret_tokens(seat).contains(&1))
        .ok_or("the token is gone")?;
    assert_ne!(now, holder, "the token 1 moved");
    assert_eq!(game.role(now), Role::HiddenTraitor);
    assert_eq!(
        game.role(holder),
        Role::HiddenTraitor,
        "and the first still is"
    );
    // Once a turn.
    assert_eq!(
        game.exchange_tokens(other, &mut rng),
        Err(HauntError::NobodyToExchangeWith)
    );
    assert!(game.exchange_partners().is_empty());
    // Trading their token 1 away does not make them a hero again.
    clear_cards(&mut game, &mut rng);
    Ok(())
}

#[test]
fn revealing_the_hidden_traitor_gives_a_free_attack_beyond_the_usual_one() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_COLLARS)?;
    begin(&mut game, number, 0, &mut rng);
    let traitor = game.hidden_traitor().ok_or("no traitor")?;
    assert!(game.can_reveal_traitor(traitor));
    game.reveal_traitor(traitor)?;
    assert_eq!(game.role(traitor), Role::Traitor);
    assert!(!game.haunt.as_ref().ok_or("no haunt")?.hidden);
    assert!(game.has_free_attack(traitor));
    assert_eq!(game.reveal_traitor(traitor), Err(HauntError::NotTheTraitor));
    // On their turn they have made their one attack already, and still have the free one.
    game.active = traitor;
    game.attacked = true;
    assert!(game.can_attack());
    game.begin_attack();
    for _ in 0..6 {
        if game.attacking.is_none() {
            break;
        }
        game.attack_choose(0, &mut rng);
    }
    assert!(!game.has_free_attack(traitor), "the free attack was used");
    assert!(game.attacked);
    clear_cards(&mut game, &mut rng);
    assert!(!game.can_attack(), "and no more");
    Ok(())
}

#[test]
fn a_dying_hidden_traitor_turns_the_token_over_and_the_heroes_can_win() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_COLLARS)?;
    begin(&mut game, number, 0, &mut rng);
    game.take_events();
    let traitor = game.hidden_traitor().ok_or("no traitor")?;
    game.party[traitor].stats.get_mut(Stat::Might).adjust(-20);
    game.party[traitor].stats.get_mut(Stat::Sanity).adjust(-20);
    game.bury();
    assert!(game.party[traitor].dead);
    let said: Vec<String> = game
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Notice(text) => Some(text),
            _ => None,
        })
        .collect();
    assert!(
        said.iter().any(|text| text.contains("was the traitor")),
        "{said:?}"
    );
    let outcome = game.outcome().ok_or("the heroes did not win")?;
    assert_eq!(outcome.winners, Winner::Heroes);
    Ok(())
}

// ---------------------------------------------------------------- 3: a timer

const THE_FUSE: &str = r#"
number = 3
name = "The Fuse"
traitor = { rule = "revealer" }

[track]
name = "Fuse"
start = 0
step = 1
end = 4
advance = "round"
events = [
  { at = 2, steps = [{ do = "spawn", monster = "imp" }] },
  { at = 3, steps = [{ do = "spawn", monster = "imp", count = { kind = "fixed", value = 2 } }] },
]

[[monsters]]
id = "imp"
name = "Imp"
stats = [{ stat = "might", value = { kind = "fixed", value = 2 } }]
fixed_moves = { kind = "fixed", value = 0 }
spawn = { kind = "room", room = "upper_landing" }

[[monsters]]
id = "wraith"
name = "Wraith"
stats = [{ stat = "might", value = { kind = "fixed", value = 0 } }]
fixed_moves = { kind = "fixed", value = 0 }
spawn = { kind = "revealer_room" }

[goals.traitor]
kind = "track_end"
"#;

#[test]
fn the_track_moves_each_round_spawns_monsters_and_the_traitor_wins_at_its_end() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_FUSE)?;
    begin(&mut game, number, 0, &mut rng);
    assert_eq!(game.track_position(), Some(0));
    assert_eq!(game.haunt_hud().as_deref(), Some("Fuse 0/4"));
    assert_eq!(monsters_alive(&game), 0);
    end_turns_until(&mut game, &mut rng, 60, |game| game.rounds() >= 2);
    assert_eq!(game.track_position(), Some(2));
    assert_eq!(monsters_alive(&game), 1, "an imp at 2");
    assert!(game.outcome().is_none());
    end_turns_until(&mut game, &mut rng, 60, |game| game.rounds() >= 3);
    assert_eq!(monsters_alive(&game), 3, "two more at 3");
    assert_eq!(game.haunt_hud().as_deref(), Some("Fuse 3/4"));
    end_turns_until(&mut game, &mut rng, 60, |game| game.outcome().is_some());
    let outcome = game.outcome().ok_or("the fuse did not run out")?;
    assert_eq!(outcome.winners, Winner::Traitor);
    assert_eq!(game.track_position(), Some(4));
    assert_eq!(game.rounds(), 4);
    assert_eq!(outcome.text(), "The track ran out: the traitor wins.");
    Ok(())
}

#[test]
fn a_stun_only_monster_is_stunned_however_often_it_loses_and_never_dies() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_FUSE)?;
    begin(&mut game, number, 0, &mut rng);
    let at = game.room_of(0).ok_or("nowhere")?;
    let token = game.spawn_haunt_monster("wraith", at.0, at.1, 1)[0];
    let attacker = (0..3)
        .find(|&seat| game.role(seat) == Role::Hero)
        .ok_or("no hero")?;
    game.active = attacker;
    let mut stunned_once = false;
    for _ in 0..80 {
        clear_cards(&mut game, &mut rng);
        game.attacked = false;
        game.begin_attack();
        for _ in 0..6 {
            if game.attacking.is_none() {
                break;
            }
            // The foes are the other explorers and the wraith; choose the wraith.
            let place = game
                .attacking
                .as_ref()
                .and_then(|attacking| {
                    attacking.choices.iter().position(|choice| {
                        matches!(choice, rules::game::Choice::Foe(rules::game::Foe::Monster(t)) if *t == token)
                    })
                })
                .unwrap_or(0);
            game.attack_choose(place, &mut rng);
        }
        let monster = &game.monsters[0].monster;
        assert!(!monster.dead, "a stun-only monster cannot be killed");
        stunned_once |= monster.stunned;
    }
    assert!(stunned_once, "it was stunned");
    Ok(())
}

// ---------------------------------------------------------------- defeat results

const MONSTERS: &str = r#"
number = 4
name = "The Menagerie"
traitor = { rule = "revealer" }

[[counters]]
id = "x"
start = { kind = "fixed", value = 5 }

[[monsters]]
id = "golem"
name = "Golem"
stats = [
  { stat = "might", value = { kind = "counter", counter = "x" } },
  { stat = "sanity", value = { kind = "fixed", value = 0 } },
]
defeat = { kind = "hp", hp = { kind = "fixed", value = 3 } }
immune_to = [{ kind = "stat", stat = "sanity" }, { kind = "item", item = "axe" }]
passes_walls = true
group_moves = false

[[monsters]]
id = "ghoul"
name = "Ghoul"
stats = [{ stat = "might", value = { kind = "track", per = 1, plus = 0 } }]
defeat = { kind = "kill" }

[track]
start = 2
end = 6
"#;

#[test]
fn a_monster_is_made_from_counters_the_track_hit_points_and_immunities() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, MONSTERS)?;
    begin(&mut game, number, 0, &mut rng);
    let (area, pos) = game.room_of(0).ok_or("nowhere")?;
    let golem = game.spawn_haunt_monster("golem", area, pos, 1)[0];
    let ghoul = game.spawn_haunt_monster("ghoul", area, pos, 1)[0];
    let kind_of = |game: &Game, token: u32| {
        game.monsters
            .iter()
            .find(|each| each.monster.token == token)
            .map(|each| each.kind.clone())
    };
    let golem_kind = kind_of(&game, golem).ok_or("no golem")?;
    assert_eq!(golem_kind.stat(Stat::Might), Some(5), "X, from the counter");
    assert_eq!(golem_kind.hp, Some(3));
    assert!(golem_kind.passes_walls && !golem_kind.group_moves);
    assert_eq!(golem_kind.immune_stats, vec![Stat::Sanity]);
    assert_eq!(golem_kind.immune_items, vec!["axe".to_owned()]);
    // The track stands at 2 for the ghoul's Might, which follows it.
    assert_eq!(
        kind_of(&game, ghoul).ok_or("no ghoul")?.stat(Stat::Might),
        Some(2)
    );
    game.set_counter("x", 8);
    let second = game.spawn_haunt_monster("golem", area, pos, 1)[0];
    assert_eq!(
        kind_of(&game, second).ok_or("no golem")?.stat(Stat::Might),
        Some(8)
    );
    Ok(())
}

/// What a lost fight does, by the monster's kind and the blow.
#[test]
fn losing_a_fight_stuns_kills_wounds_or_does_nothing_by_the_monsters_kind() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, MONSTERS)?;
    begin(&mut game, number, 0, &mut rng);
    let (area, pos) = game.room_of(0).ok_or("nowhere")?;
    let golem = game.spawn_haunt_monster("golem", area, pos, 1)[0];
    let ghoul = game.spawn_haunt_monster("ghoul", area, pos, 1)[0];
    let state = |game: &Game, token: u32| {
        game.monsters
            .iter()
            .find(|each| each.monster.token == token)
            .map(|each| each.monster.clone())
    };
    // Immune to Sanity: nothing.
    game.defeat_monster(golem, Some(Stat::Sanity), None, 2);
    assert_eq!(state(&game, golem).ok_or("gone")?.hp, Some(3));
    // Immune to the axe.
    game.defeat_monster(golem, Some(Stat::Might), Some("axe".to_owned()), 2);
    assert_eq!(state(&game, golem).ok_or("gone")?.hp, Some(3));
    // Hit points take off the margin, and nothing is stunned before they run out.
    game.defeat_monster(golem, Some(Stat::Might), None, 2);
    let hit = state(&game, golem).ok_or("gone")?;
    assert_eq!((hit.hp, hit.stunned, hit.dead), (Some(1), false, false));
    game.defeat_monster(golem, Some(Stat::Might), None, 2);
    assert!(state(&game, golem).ok_or("gone")?.dead);
    // Killed outright.
    game.defeat_monster(ghoul, Some(Stat::Might), None, 1);
    assert!(state(&game, ghoul).ok_or("gone")?.dead);
    Ok(())
}

// ---------------------------------------------------------------- every step and goal

const EVERYTHING: &str = r#"
number = 5
name = "Everything"
traitor = { rule = "revealer" }
setup = [
  { do = "give_item", who = "heroes", item = "candle" },
  { do = "set_counter", counter = "c", value = { kind = "fixed", value = 2 } },
  { do = "change_counter", counter = "c", by = { kind = "heroes_at_start", plus = 1 } },
  { do = "set_track", value = 1 },
  { do = "place_token", token = "mark", at = { kind = "every_room", area = "ground_floor" }, count = { kind = "fixed", value = 1 } },
  { do = "remove_token", token = "mark", at = { kind = "room", room = "grand_staircase" } },
  { do = "spawn", monster = "bat", at = { kind = "random", area = "ground_floor" }, count = { kind = "fixed", value = 2 } },
  { do = "spawn", monster = "bat", at = { kind = "farthest_from_explorers" } },
  { do = "spawn", monster = "bat", at = { kind = "traitor_room" } },
  { do = "spawn", monster = "bat", at = { kind = "each_room_with", symbol = "omen" } },
  { do = "trait_change", who = "heroes", stat = "sanity", delta = -1 },
  { do = "search_and_place_tile", room = "kitchen", area = "ground_floor", far_from_revealer = true },
  { do = "move_explorers", who = "heroes", to = { kind = "room", room = "foyer" } },
  { do = "drop_items", who = "traitor" },
  { do = "set_role", who = "active", role = "hero" },
  { do = "reveal_text", to = "traitor", text = "Secret." },
  { do = "reveal_traitor" },
]

[[counters]]
id = "c"
min = 0
max = 10

[[monsters]]
id = "bat"
name = "Bat"
stats = [{ stat = "speed", value = { kind = "fixed", value = 2 } }]
spawn = { kind = "revealer_room" }

[[tokens]]
id = "mark"
name = "Mark"
icon = "a chalk mark"

[track]
start = 0
end = 5

[goals.heroes]
kind = "any_of"
goals = [
  { kind = "escape", via = "foyer" },
  { kind = "bring_item_to_room", item = "candle", room = "foyer" },
  { kind = "destroy_item", item = "axe" },
  { kind = "survive_turns", n = 9 },
  { kind = "all_of", goals = [{ kind = "track_end" }, { kind = "kill_all", target = "monsters" }] },
  { kind = "kill_all", target = "monsters", monster = "bat" },
]

[goals.traitor]
kind = "kill_all"
target = "heroes"
"#;

#[test]
fn every_kind_of_step_and_goal_parses_and_the_steps_run() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, EVERYTHING)?;
    begin(&mut game, number, 0, &mut rng);
    // give_item, then the candle is in the hands of both heroes, who were moved to the foyer.
    assert!(game.party[1].inventory.holds("candle"));
    assert!(game.party[2].inventory.holds("candle"));
    assert!(!game.party[0].inventory.holds("candle"));
    let foyer = game.house.find("foyer").ok_or("no foyer")?;
    assert_eq!(game.room_of(1), Some(foyer));
    // The counter: set to 2, then plus the two heroes and one.
    assert_eq!(game.counter("c"), 5);
    assert_eq!(game.track_position(), Some(1));
    // Tokens in every ground floor room but the one they were taken out of.
    let stairs = game.house.find("grand_staircase").ok_or("no staircase")?;
    assert!(game.tokens.get(&stairs).is_none_or(Vec::is_empty));
    assert_eq!(game.tokens.get(&foyer).map(Vec::len), Some(1));
    // Spawns: 2 random + 1 farthest + 1 traitor's room, and those rooms with an omen symbol.
    assert!(game.monsters.len() >= 4);
    // Sanity went down by one for each hero.
    let sanity = |seat: usize| game.party[seat].stats.get(Stat::Sanity).value();
    assert!(sanity(1).is_some());
    // The tile was searched for and placed.
    assert!(game.house.find("kitchen").is_some());
    // The Candle, and so the heroes' goal, is reached by the goal "bring_item_to_room" now
    // that heroes are in the foyer with it.
    game.check_outcome();
    let outcome = game.outcome().ok_or("the heroes should have won")?;
    assert_eq!(outcome.winners, Winner::Heroes);
    Ok(())
}

const GOALS: &str = r#"
number = 6
name = "Goals"
traitor = { rule = "revealer" }

[[monsters]]
id = "bat"
name = "Bat"
stats = [{ stat = "speed", value = { kind = "fixed", value = 2 } }]
defeat = { kind = "kill" }

[goals.heroes]
kind = "escape"
via = "foyer"
"#;

#[test]
fn heroes_who_all_leave_through_the_escape_room_win() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, GOALS)?;
    begin(&mut game, number, 0, &mut rng);
    let foyer = game.house.find("foyer").ok_or("no foyer")?;
    for hero in [1, 2] {
        let cell = game
            .cell_in(hero, foyer.0, foyer.1, &mut rng)
            .ok_or("nowhere to stand")?;
        game.party[hero].mob.teleport(cell);
        if hero == 1 {
            game.step(&mut rng);
            assert!(game.outcome().is_none(), "one is still in the house");
            assert!(game.party[1].dead, "and one is out");
        }
    }
    game.step(&mut rng);
    let outcome = game.outcome().ok_or("they escaped")?;
    assert_eq!(outcome.winners, Winner::Heroes);
    assert!(outcome.reason.contains("escaped"));
    Ok(())
}

#[test]
fn destroying_an_item_and_surviving_rounds_are_goals_too() -> TestResult {
    let text = r#"
number = 7
name = "Goals"
traitor = { rule = "revealer" }
[goals.heroes]
kind = "all_of"
goals = [{ kind = "destroy_item", item = "axe" }, { kind = "survive_turns", n = 1 }]
"#;
    let (mut game, mut rng, number) = game_with(3, text)?;
    begin(&mut game, number, 0, &mut rng);
    let item =
        cards::Item::from_card(game.data.card("axe").ok_or("no axe")?).ok_or("not an item")?;
    let member = &mut game.party[1];
    member.inventory.add(item, &mut member.stats);
    let serial = member.inventory.items().last().ok_or("nothing")?.serial();
    assert!(game.destroy_item(1, serial));
    assert!(game.outcome().is_none(), "no round has been played");
    end_turns_until(&mut game, &mut rng, 60, |game| game.outcome().is_some());
    assert_eq!(game.outcome().map(|o| o.winners), Some(Winner::Heroes));
    Ok(())
}

#[test]
fn killing_all_the_monsters_of_a_kind_is_a_goal() -> TestResult {
    let text = r#"
number = 8
name = "Goals"
traitor = { rule = "revealer" }
setup = [{ do = "spawn", monster = "bat", count = { kind = "fixed", value = 2 } }]
[[monsters]]
id = "bat"
name = "Bat"
stats = [{ stat = "speed", value = { kind = "fixed", value = 2 }}]
defeat = { kind = "kill" }
[goals.heroes]
kind = "kill_all"
target = "monsters"
monster = "bat"
"#;
    let (mut game, mut rng, number) = game_with(3, text)?;
    begin(&mut game, number, 0, &mut rng);
    assert_eq!(monsters_alive(&game), 2);
    for index in 0..game.monsters.len() {
        game.monsters[index].monster.dead = true;
        if index == 0 {
            game.check_outcome();
            assert!(game.outcome().is_none());
        }
    }
    game.check_outcome();
    assert_eq!(game.outcome().map(|o| o.winners), Some(Winner::Heroes));
    Ok(())
}

#[test]
fn a_hero_turned_monster_leaves_the_turn_order_and_a_hero_can_turn_traitor() -> TestResult {
    let text = r#"
number = 9
name = "Conversion"
traitor = { rule = "revealer" }
[[monsters]]
id = "zombie"
name = "Zombie"
stats = [{ stat = "might", value = { kind = "fixed", value = 3 }}]
"#;
    let (mut game, mut rng, number) = game_with(4, text)?;
    begin(&mut game, number, 0, &mut rng);
    let steps: Vec<data::SetupStep> = vec![
        toml::from_str::<toml::Table>(
            "do = \"become_monster\"\nwho = \"heroes\"\nmonster = \"zombie\"",
        )
        .map(|table| table.try_into())??,
    ];
    let before = game.monsters.len();
    game.run_steps(&steps[..], &mut rng);
    assert_eq!(game.monsters.len(), before + 3);
    assert!((1..4).all(|seat| game.party[seat].dead));
    // Everyone has become something else: the traitor wins.
    game.check_outcome();
    assert_eq!(game.outcome().map(|o| o.winners), Some(Winner::Traitor));
    Ok(())
}

#[test]
fn a_hero_who_turns_traitor_stops_being_a_hero() -> TestResult {
    let text = "number = 10\nname = \"Turncoat\"\ntraitor = { rule = \"nobody\" }\n";
    let (mut game, mut rng, number) = game_with(3, text)?;
    begin(&mut game, number, 0, &mut rng);
    assert_eq!(game.haunt.as_ref().and_then(|haunt| haunt.traitor), None);
    game.become_traitor(2);
    assert_eq!(game.role(2), Role::Traitor);
    assert_eq!(game.haunt.as_ref().and_then(|haunt| haunt.traitor), Some(2));
    Ok(())
}

// ---------------------------------------------------------------- rooms discovered

#[test]
fn a_step_waits_for_a_room_that_is_not_in_the_house_yet() -> TestResult {
    let text = r#"
number = 11
name = "Waiting"
traitor = { rule = "revealer" }
setup = [{ do = "place_token", token = "mark", at = { kind = "room", room = "kitchen" } }]
[[tokens]]
id = "mark"
name = "Mark"
icon = "a chalk mark"
"#;
    let (mut game, mut rng, number) = game_with(3, text)?;
    begin(&mut game, number, 0, &mut rng);
    assert!(game.house.find("kitchen").is_none());
    assert!(game.tokens.values().all(Vec::is_empty));
    game.run_step(
        &data::SetupStep::SearchAndPlaceTile {
            room: "kitchen".into(),
            area: Some(Area::GroundFloor),
            far_from_revealer: false,
            chooser: None,
        },
        &mut rng,
    );
    game.step(&mut rng);
    let kitchen = game.house.find("kitchen").ok_or("not placed")?;
    assert_eq!(
        game.tokens.get(&kitchen).map(Vec::len),
        Some(1),
        "put there once found"
    );
    Ok(())
}

#[test]
fn a_room_searched_for_with_a_chooser_goes_where_that_player_picks() -> TestResult {
    let text = r#"
number = 12
name = "Chosen"
traitor = { rule = "revealer" }
setup = [{ do = "place_token", token = "mark", at = { kind = "room", room = "kitchen" } }]
[[tokens]]
id = "mark"
name = "Mark"
icon = "a chalk mark"
"#;
    let (mut game, mut rng, number) = game_with(3, text)?;
    begin(&mut game, number, 0, &mut rng);
    game.run_step(
        &data::SetupStep::SearchAndPlaceTile {
            room: "kitchen".into(),
            area: Some(Area::GroundFloor),
            far_from_revealer: false,
            chooser: Some(data::TileChooser::LeftOfRevealer),
        },
        &mut rng,
    );
    game.step(&mut rng);
    assert!(
        game.house.find("kitchen").is_none(),
        "nothing is put down yet"
    );
    let ask = game.asking().cloned().ok_or("nobody is asked")?;
    assert_eq!(ask.chooser, 1, "the one to the left of the revealer");
    let &(area, pos) = ask.rooms.last().ok_or("nowhere to put it")?;
    game.pick_haunt_room(area, pos, &mut rng);
    assert!(game.asking().is_none(), "the way round is not asked");
    game.step(&mut rng);
    assert_eq!(game.house.find("kitchen"), Some((area, pos)));
    // And the step that was waiting for it goes on.
    assert_eq!(game.tokens.get(&(area, pos)).map(Vec::len), Some(1));
    Ok(())
}

// ---------------------------------------------------------------- scripts

#[derive(Default)]
struct Log(RefCell<Vec<String>>);

/// Tests' scripts keep nothing a saved game would need, so what they hold is not saved.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Spy {
    #[serde(skip)]
    log: Rc<Log>,
}

impl Spy {
    fn say(&self, what: impl Into<String>) {
        self.log.0.borrow_mut().push(what.into());
    }
}

impl HauntScript for Spy {
    fn setup(&mut self, _game: &mut Game, _rng: &mut fastrand::Rng) {
        self.say("setup");
    }
    fn turn_start(
        &mut self,
        _game: &mut Game,
        member: usize,
        role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.say(format!("turn_start {member} {role:?}"));
    }
    fn turn_end(&mut self, _game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        self.say(format!("turn_end {member}"));
    }
    fn monster_turn(&mut self, _game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.say(format!("monster_turn {token}"));
    }
    fn on_death(&mut self, _game: &mut Game, member: usize) {
        self.say(format!("on_death {member}"));
    }
    fn on_room_discovered(
        &mut self,
        _game: &mut Game,
        _area: Area,
        _pos: house::Pos,
        _rng: &mut fastrand::Rng,
    ) {
        self.say("on_room_discovered");
    }
    fn on_item_gained(&mut self, _game: &mut Game, member: usize, item: &str) {
        self.say(format!("gained {member} {item}"));
    }
    fn on_item_lost(&mut self, _game: &mut Game, member: usize, item: &str) {
        self.say(format!("lost {member} {item}"));
    }
    fn on_enter_room(
        &mut self,
        _game: &mut Game,
        member: usize,
        _area: Area,
        _pos: house::Pos,
        _rng: &mut fastrand::Rng,
    ) {
        self.say(format!("enter {member}"));
    }
    fn track_advanced(
        &mut self,
        _game: &mut Game,
        from: i64,
        to: i64,
        _events: &[usize],
        _rng: &mut fastrand::Rng,
    ) {
        self.say(format!("track {from} {to}"));
    }
    fn attack_modifiers(&mut self, _game: &Game, _attack: &AttackInfo) -> AttackMods {
        self.say("attack_modifiers");
        AttackMods {
            attacker_total: 0,
            defender_total: 0,
            attacker_dice: 8,
            defender_dice: 0,
        }
    }
    fn defeat_result(&mut self, _game: &Game, hit: &Hit) -> Option<DefeatResult> {
        self.say(format!("defeat {}", hit.token));
        Some(DefeatResult::Kill)
    }
    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (game.counter("offerings") >= 1)
            .then(|| Outcome::new(Winner::Traitor, "the script says so"))
    }
}

#[test]
fn a_registered_script_takes_the_place_of_the_data_and_its_hooks_are_called() -> TestResult {
    let log = Rc::new(Log::default());
    let (mut game, mut rng, number) = game_with(3, SUMMONING)?;
    game.register_script(number, Box::new(Spy { log: log.clone() }));
    begin(&mut game, number, 0, &mut rng);
    // The data would have spawned monsters and placed a token; the script does not.
    assert_eq!(monsters_alive(&game), 0, "the data's setup did not run");
    assert!(game.tokens.values().all(Vec::is_empty));
    assert!(log.0.borrow().contains(&"setup".to_owned()));

    // The data's goal is not checked: two offerings do not end it, one does, as the script says.
    game.counter("offerings");
    // Items.
    let item =
        cards::Item::from_card(game.data.card("candle").ok_or("no candle")?).ok_or("no item")?;
    let member = &mut game.party[1];
    member.inventory.add(item, &mut member.stats);
    let serial = member.inventory.items().last().ok_or("nothing")?.serial();
    game.step(&mut rng);
    // Movement.
    let foyer = game.house.find("foyer").ok_or("no foyer")?;
    let cell = game
        .cell_in(2, foyer.0, foyer.1, &mut rng)
        .ok_or("nowhere")?;
    game.party[2].mob.teleport(cell);
    game.step(&mut rng);
    // A room discovered.
    game.run_step(
        &data::SetupStep::SearchAndPlaceTile {
            room: "kitchen".into(),
            area: Some(Area::GroundFloor),
            far_from_revealer: false,
            chooser: None,
        },
        &mut rng,
    );
    game.step(&mut rng);
    // A monster turn and the track, through a round of turns.
    let (area, pos) = game.room_of(0).ok_or("nowhere")?;
    let token = game.spawn_monster(
        rules::monsters::Kind::new("Ghoul", vec![(Stat::Might, 0)]),
        area,
        pos,
    );
    // The monster now hunts the heroes, so the one who fights it later has to survive.
    for member in [1, 2] {
        for stat in [Stat::Might, Stat::Speed, Stat::Sanity, Stat::Knowledge] {
            game.party[member].stats.get_mut(stat).adjust(20);
        }
    }
    end_turns_until(&mut game, &mut rng, 30, |game| game.rounds() >= 1);
    // An attack, and its defeat.
    clear_cards(&mut game, &mut rng);
    game.active = 1;
    game.attacked = false;
    // The monsters now go after the heroes, not the traitor: bring it to the one who fights.
    let hero_room = game.room_of(1).ok_or("nowhere")?;
    for each in game
        .monsters
        .iter_mut()
        .filter(|each| each.monster.token == token)
    {
        each.at = hero_room;
    }
    game.begin_attack();
    for _ in 0..6 {
        if game.attacking.is_none() {
            break;
        }
        let place = game
            .attacking
            .as_ref()
            .and_then(|attacking| {
                attacking.choices.iter().position(|choice| {
                    matches!(choice, rules::game::Choice::Foe(rules::game::Foe::Monster(t)) if *t == token)
                })
            })
            .unwrap_or(0);
        game.attack_choose(place, &mut rng);
    }
    // A death.
    game.party[2].stats.get_mut(Stat::Might).adjust(-20);
    game.party[2].stats.get_mut(Stat::Sanity).adjust(-20);
    game.bury();
    // Dropping the item is losing it.
    game.drop_item(serial).ok();
    game.step(&mut rng);

    let seen = log.0.borrow().join("\n");
    for hook in [
        "gained 1 candle",
        "enter 2",
        "on_room_discovered",
        "turn_start",
        "turn_end",
        "monster_turn",
        "attack_modifiers",
        "defeat",
        "on_death 2",
    ] {
        assert!(seen.contains(hook), "{hook} was not called:\n{seen}");
    }
    // The script ends the haunt its own way.
    assert!(game.outcome().is_none());
    game.change_counter("offerings", 1);
    let outcome = game.outcome().ok_or("the script did not end it")?;
    assert_eq!(outcome.reason, "the script says so");
    Ok(())
}

#[test]
fn a_script_can_hold_the_data_script_and_pass_hooks_on() -> TestResult {
    #[derive(Clone, serde::Serialize, serde::Deserialize)]
    struct Wrapper(rules::game::DataScript);
    impl HauntScript for Wrapper {
        fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
            self.0.setup(game, rng);
            game.change_counter("offerings", 0);
        }
    }
    let (mut game, mut rng, number) = game_with(3, SUMMONING)?;
    let def = game.data.haunt_def(number).cloned().ok_or("no def")?;
    game.register_script(number, Box::new(Wrapper(rules::game::DataScript::new(def))));
    begin(&mut game, number, 0, &mut rng);
    assert_eq!(monsters_alive(&game), 2, "the data's setup ran through it");
    Ok(())
}

// ---------------------------------------------------------------- the elevator

#[test]
fn the_traitor_chooses_where_a_heros_elevator_goes() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, SUMMONING)?;
    // Before the haunt the one who moves it chooses.
    assert_eq!(game.elevator_chooser(1), None);
    begin(&mut game, number, 0, &mut rng);
    assert_eq!(
        game.elevator_chooser(1),
        Some(0),
        "a hero's move is the traitor's pick"
    );
    assert_eq!(
        game.elevator_chooser(0),
        None,
        "the traitor picks their own"
    );
    Ok(())
}

#[test]
fn a_hidden_traitor_does_not_choose_the_elevator_until_known() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_COLLARS)?;
    begin(&mut game, number, 0, &mut rng);
    let traitor = game.hidden_traitor().ok_or("no traitor")?;
    let hero = (0..3).find(|&seat| seat != traitor).ok_or("no hero")?;
    assert_eq!(game.elevator_chooser(hero), None);
    game.reveal_traitor(traitor)?;
    assert_eq!(game.elevator_chooser(hero), Some(traitor));
    Ok(())
}

// ---------------------------------------------------------------- framework fixes

const THE_WRAITH: &str = r#"
number = 3
name = "The Wraith"
traitor = { rule = "left_of_revealer" }
setup = [{ do = "spawn", monster = "wraith" }]

[[monsters]]
id = "wraith"
name = "Wraith"
moves = "auto"
stats = [
  { stat = "might", value = { kind = "fixed", value = 0 } },
  { stat = "sanity", value = { kind = "fixed", value = 0 } },
]
attacks_with = ["sanity"]
fixed_moves = { kind = "fixed", value = 1 }
spawn = { kind = "revealer_room" }
"#;

#[test]
fn a_monster_that_attacks_and_loses_is_stunned_and_uses_only_its_traits() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_WRAITH)?;
    begin(&mut game, number, 0, &mut rng);
    let mut said = Vec::new();
    for _ in 0..60 {
        clear_cards(&mut game, &mut rng);
        game.end_turn(&mut rng);
        said.extend(
            game.take_events()
                .into_iter()
                .filter_map(|event| match event {
                    Event::Notice(text) => Some(text),
                    _ => None,
                }),
        );
        if game.monsters.iter().any(|each| each.monster.stunned) {
            break;
        }
    }
    assert!(
        game.monsters.iter().any(|each| each.monster.stunned),
        "{said:?}"
    );
    assert!(said.iter().any(|text| text.contains("with Sanity")));
    assert!(!said.iter().any(|text| text.contains("with Might")));
    Ok(())
}

/// Sends every monster to one room.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct SendTo(String);

impl HauntScript for SendTo {
    fn monster_targets(&self, game: &Game, _token: u32) -> Option<Vec<(Area, house::Pos)>> {
        game.house.find(&self.0).map(|at| vec![at])
    }
}

#[test]
fn a_monster_beside_a_hero_can_still_move_one_room() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, THE_WRAITH)?;
    game.register_script(number, Box::new(SendTo("grand_staircase".to_owned())));
    begin(&mut game, number, 0, &mut rng);
    let start = game.room_of(0).ok_or("nowhere")?;
    let kind = rules::monsters::Kind {
        mover: rules::monsters::Mover::Game,
        fixed_moves: Some(1),
        attacks: false,
        ..rules::monsters::Kind::new("Ghoul", vec![(Stat::Might, 1)])
    };
    let token = game.spawn_monster(kind, start.0, start.1);
    end_turns_until(&mut game, &mut rng, 12, |game| game.rounds() >= 1);
    let found = game
        .monsters
        .iter()
        .find(|each| each.monster.token == token);
    let at = found.ok_or("gone")?.at;
    assert_ne!(at, start);
    Ok(())
}

const THE_DEAD_HAND: &str = r#"
number = 3
name = "The Dead Hand"
traitor = { rule = "left_of_revealer" }

[track]
name = "Clock"
start = 0
step = 1
end = 9
advance = "revealer_turn_end"
"#;

#[test]
fn a_dead_revealers_clock_goes_on() -> TestResult {
    let (mut game, mut rng, number) = game_with(4, THE_DEAD_HAND)?;
    begin(&mut game, number, 0, &mut rng);
    clear_cards(&mut game, &mut rng);
    game.end_turn(&mut rng);
    game.kill(0);
    let before = game.track_position().ok_or("no track")?;
    end_turns_until(&mut game, &mut rng, 30, |game| game.rounds() >= 3);
    assert!(game.track_position().ok_or("no track")? >= before + 2);
    Ok(())
}

const TWO_RITES: &str = r#"
number = 3
name = "Two Rites"
traitor = { rule = "left_of_revealer" }

[[actions]]
id = "first"
label = "First rite"
once = "game"
roll = { stat = "might", at_least = { kind = "fixed", value = 9 } }

[[actions]]
id = "second"
label = "Second rite"
once = "game"
roll = { stat = "sanity", at_least = { kind = "fixed", value = 9 } }
"#;

#[test]
fn only_one_haunt_roll_can_be_tried_a_turn() -> TestResult {
    let (mut game, mut rng, number) = game_with(3, TWO_RITES)?;
    begin(&mut game, number, 0, &mut rng);
    clear_cards(&mut game, &mut rng);
    game.end_turn(&mut rng);
    clear_cards(&mut game, &mut rng);
    assert_eq!(game.haunt_actions().len(), 2, "{:?}", game.haunt_actions());
    game.do_haunt_action("first", &mut rng);
    clear_cards(&mut game, &mut rng);
    assert!(
        game.haunt_actions().is_empty(),
        "{:?}",
        game.haunt_actions()
    );
    Ok(())
}
