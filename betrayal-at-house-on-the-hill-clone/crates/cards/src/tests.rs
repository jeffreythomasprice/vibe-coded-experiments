use std::collections::BTreeSet;

use data::{Card, CardKind, GameData, Stat};
use stats::Stats;

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct One {
    stats: Stats,
    inventory: Inventory,
}

struct Party(Vec<One>);

impl Table for Party {
    fn holder(&mut self, member: usize) -> Option<Holder<'_>> {
        self.0.get_mut(member).map(|one| Holder {
            guard: Default::default(),
            stats: &mut one.stats,
            inventory: &mut one.inventory,
            lethal: true,
        })
    }
}

/// Cards that only these tests need: the real deck has nothing that does exactly this.
const SYNTHETIC_CARDS: &str = r#"
[[cards]]
kind = "item"
id = "skeleton_key"
name = "Skeleton Key"
text = "It fits locks that are not there yet."
icon = "A long old iron skeleton key with a skull-shaped bow."
use = "on_demand"
effects = [{ do = "open_door" }]

[[cards]]
kind = "event"
id = "laundry_chute"
name = "Laundry Chute"
text = "You lean on a panel. It was not a panel."
icon = "An open square metal laundry chute hatch with a white sheet hanging in."
effects = [{ do = "move", to = "basement" }]

[[cards]]
kind = "event"
id = "candle_shrine"
name = "Candle Shrine"
text = "A ring of candles around a faded photograph. Kneeling here steadies the nerves."
icon = "Three lit white candles around a small framed photograph."
fixture = { trigger = "use", effects = [
  { do = "gain", stat = "sanity", amount = 1 },
  { do = "end_turn" },
] }

[[cards]]
kind = "event"
id = "fallen_beams"
name = "Fallen Beams"
text = "Half the ceiling lies across the floor."
icon = "Two thick broken wooden beams lying crossed."
fixture = { extra_cost = 1 }

[[cards]]
kind = "event"
id = "hidden_safe"
name = "Wall Safe"
text = "Behind a crooked picture, a dial waits for the right numbers."
icon = "A small grey steel wall safe with a round brass dial."
fixture = { trigger = "use", check = "knowledge", outcomes = [
  { at_least = 5, effects = [
    { do = "draw", card = "item" },
    { do = "remove_fixture" },
  ] },
  { at_least = 2 },
  { at_least = 0, effects = [
    { do = "damage", kind = "physical", amount = 1 },
  ], text = "The dial shocks you: 1 physical damage." },
] }
"#;

/// The real data, and the synthetic cards besides.
fn data() -> Result<GameData, data::ParseError> {
    format!("{}\n{SYNTHETIC_CARDS}", include_str!("../../../data.toml")).parse()
}

fn party(data: &GameData, size: usize, rng: &mut fastrand::Rng) -> Party {
    let one = |i: usize| One {
        stats: Stats::new(
            &data.characters[i % data.characters.len()].stats,
            &data.stats,
            rng,
        ),
        inventory: Inventory::default(),
    };
    Party((0..size).map(one).collect())
}

fn card<'a>(data: &'a GameData, id: &str) -> Result<&'a Card, String> {
    data.card(id).ok_or_else(|| format!("no card {id}"))
}

/// Some answer that the step will take.
fn any_answer(step: &Step, rng: &mut fastrand::Rng) -> Option<Answer> {
    Some(match step {
        Step::Offer => rng
            .choice([Answer::Accept, Answer::Decline])
            .unwrap_or(Answer::Accept),
        Step::ChooseStat(options) | Step::PickStat { options, .. } => {
            Answer::Stat(*rng.choice(options)?)
        }
        Step::Roll { .. } => Answer::Roll,
        Step::Choose { options, .. } => Answer::Option(rng.usize(0..options.len().max(1))),
        Step::Split { amount, .. } => Answer::Split(rng.u32(0..=*amount)),
        Step::Target(_) => rng
            .choice([Answer::Targeted, Answer::Cancel])
            .unwrap_or(Answer::Cancel),
        Step::Done => return None,
    })
}

fn play(resolution: &mut Resolution, party: &mut Party, rng: &mut fastrand::Rng) -> Vec<Command> {
    let mut commands = Vec::new();
    for _ in 0..50 {
        let Some(answer) = any_answer(resolution.step(), rng) else {
            break;
        };
        commands.extend(resolution.answer(answer, party, rng));
    }
    commands
}

#[test]
fn every_card_resolves_however_it_is_answered() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(3);
    for _ in 0..40 {
        let mut party = party(&data, 3, &mut rng);
        for card in &data.cards {
            let (mut resolution, _) =
                Resolution::new(Face::drawn(card), [0, 1, 2], &mut party, &mut rng);
            play(&mut resolution, &mut party, &mut rng);
            assert!(
                resolution.is_done(),
                "{}: {:?}",
                card.id(),
                resolution.step()
            );
        }
        // And every item that ended up held can be used.
        let serials: Vec<u32> = party.0[0]
            .inventory
            .items()
            .iter()
            .map(Item::serial)
            .collect();
        for serial in serials {
            if let Some((mut resolution, _)) = Resolution::use_item(0, serial, &mut party, &mut rng)
            {
                play(&mut resolution, &mut party, &mut rng);
                assert!(resolution.is_done(), "item {serial}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_check_rolls_the_stat_in_dice_and_reads_the_chart() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let face = Face::drawn(card(&data, "something_slimy")?);
    let might = party.0[0].stats.speed.value().ok_or("dead")?;
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    let roll = Step::Roll {
        stat: Some(Stat::Speed),
        dice: might,
    };
    assert_eq!(*resolution.step(), roll);
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    let rolled = resolution.rolled().ok_or("nothing rolled")?;
    assert_eq!(rolled.faces.len() as u32, might);
    let total = dice::total(&rolled.faces);
    let row = match total {
        4.. => 0,
        1.. => 1,
        _ => 2,
    };
    assert_eq!(rolled.outcome, Some(row));
    Ok(())
}

#[test]
fn damage_is_split_as_chosen() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let mut face = Face::drawn(card(&data, "rotten")?);
    face.check.clear();
    face.outcomes.clear();
    face.effects = vec![data::Effect::Damage {
        kind: data::DamageKind::Physical,
        amount: Some(3),
        dice: None,
    }];
    let before = party.0[0].stats.clone();
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    assert!(matches!(resolution.step(), Step::Split { amount: 3, .. }));
    // More than there is to share out is not an answer.
    resolution.answer(Answer::Split(4), &mut party, &mut rng);
    assert!(!resolution.is_done());
    resolution.answer(Answer::Split(1), &mut party, &mut rng);
    assert!(resolution.is_done());
    let after = &party.0[0].stats;
    assert_eq!(after.might.level(), before.might.level() - 1);
    assert_eq!(after.speed.level(), before.speed.level() - 2);
    Ok(())
}

#[test]
fn a_card_for_the_house_is_resolved_by_each_in_turn() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 3, &mut rng);
    let face = Face::drawn(card(&data, "hideous_shriek")?);
    let (mut resolution, _) = Resolution::new(face, [2, 0, 1], &mut party, &mut rng);
    for member in [2, 0, 1] {
        assert_eq!(resolution.member(), Some(member));
        resolution.answer(Answer::Roll, &mut party, &mut rng);
        assert_eq!(resolution.rolled().map(|r| r.member), Some(member));
    }
    assert!(resolution.is_done());
    // What came of it for each is kept, in the order they went.
    let log: Vec<usize> = resolution.log().iter().map(|(member, _)| *member).collect();
    assert_eq!(log, [2, 0, 1]);
    assert!(
        resolution
            .log()
            .iter()
            .all(|(_, said)| said.starts_with("rolled "))
    );
    Ok(())
}

#[test]
fn a_card_for_one_keeps_no_log() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let face = Face::drawn(card(&data, "hideous_shriek")?);
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    assert!(resolution.is_done());
    assert!(resolution.log().is_empty());
    Ok(())
}

#[test]
fn nowhere_to_go_skips_the_move_without_cancelling() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let mut face = Face::drawn(card(&data, "rotten")?);
    face.check.clear();
    face.outcomes.clear();
    face.effects = vec![
        data::Effect::MoveRoom { areas: Vec::new() },
        data::Effect::Gain {
            stat: Stat::Might,
            amount: 1,
        },
    ];
    let before = party.0[0].stats.might.level();
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    assert!(matches!(resolution.step(), Step::Target(Target::Spot(_))));
    resolution.answer(Answer::Nowhere, &mut party, &mut rng);
    assert!(resolution.is_done());
    assert!(!resolution.is_cancelled());
    assert_eq!(resolution.notes(), ["Nowhere for it to go"]);
    // What came after it still happens.
    assert_eq!(
        party.0[0].stats.might.level(),
        (before + 1).min(party.0[0].stats.might.values().len())
    );
    Ok(())
}

#[test]
fn an_items_bonus_goes_with_it_and_one_that_cannot_be_dropped_stays() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let before = party.0[0].stats.clone();
    for id in ["holy_symbol", "dog"] {
        let face = Face::drawn(card(&data, id)?);
        let (resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
        assert!(resolution.is_done());
    }
    let one = &mut party.0[0];
    let serials: Vec<u32> = one.inventory.items().iter().map(Item::serial).collect();
    let [charm, mask] = serials[..] else {
        return Err("two items".into());
    };
    assert!(one.inventory.lose(mask, &mut one.stats).is_none());
    assert!(one.inventory.lose(charm, &mut one.stats).is_some());
    assert!(one.inventory.remove(mask, &mut one.stats).is_some());
    assert_eq!(one.stats, before);
    Ok(())
}

#[test]
fn an_item_is_used_up_only_if_something_comes_of_it() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let face = Face::drawn(card(&data, "skeleton_key")?);
    Resolution::new(face, [0], &mut party, &mut rng);
    let serial = party.0[0].inventory.items()[0].serial();

    let (mut resolution, _) =
        Resolution::use_item(0, serial, &mut party, &mut rng).ok_or("not usable")?;
    assert_eq!(*resolution.step(), Step::Target(Target::Doorway));
    resolution.answer(Answer::Cancel, &mut party, &mut rng);
    assert!(resolution.is_cancelled());
    assert_eq!(party.0[0].inventory.items().len(), 1);

    let (mut resolution, _) =
        Resolution::use_item(0, serial, &mut party, &mut rng).ok_or("not usable")?;
    let commands = resolution.answer(Answer::Targeted, &mut party, &mut rng);
    assert!(party.0[0].inventory.items().is_empty());
    let discard = CommandKind::Discard("skeleton_key".to_owned());
    assert_eq!(
        commands.iter().map(|c| &c.kind).collect::<Vec<_>>(),
        [&discard]
    );
    Ok(())
}

#[test]
fn falling_to_the_basement_asks_which_room() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let face = Face::drawn(card(&data, "laundry_chute")?);
    let (mut resolution, commands) = Resolution::new(face, [0], &mut party, &mut rng);
    assert!(commands.is_empty());
    let basement = Target::Room {
        area: Some(data::Area::Basement),
        optional: false,
    };
    assert_eq!(*resolution.step(), Step::Target(basement));
    resolution.answer(Answer::Targeted, &mut party, &mut rng);
    assert!(resolution.is_done());
    Ok(())
}

/// A fixture's chart as a face, with a fixed roll of dice or none.
fn rule_face(data: &GameData, room: &str) -> Result<Face, String> {
    let room = data.rooms.iter().find(|r| r.id == room);
    let rule = room.and_then(|room| room.rules.first()).ok_or("no rule")?;
    Ok(fixture_face("Room", "", rule))
}

#[test]
fn what_a_room_prints_that_moves_people_is_left_to_the_caller() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    // A check nobody can pass, so the chart's last row is the one that is read.
    let barrier: data::Fixture = toml::from_str(
        r#"
        trigger = "cross"
        check = "speed"
        outcomes = [{ at_least = 99 }, { at_least = 0, effects = [{ do = "stop_moving" }] }]
        "#,
    )?;
    let face = fixture_face("Chasm", "", &barrier);
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    let commands = resolution.answer(Answer::Roll, &mut party, &mut rng);
    let stop = Command {
        member: 0,
        kind: CommandKind::StopMoving,
    };
    assert_eq!(commands, [stop]);

    let mut face = rule_face(&data, "collapsed_room")?;
    face.outcomes[0].at_least = 99;
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    let commands = resolution.answer(Answer::Roll, &mut party, &mut rng);
    // The player puts the room that was drawn where they like, and then comes the damage,
    // which is split as they like.
    assert!(commands.is_empty());
    let new_room = Target::NewRoom(data::Area::Basement);
    assert_eq!(*resolution.step(), Step::Target(new_room));
    resolution.answer(Answer::Targeted, &mut party, &mut rng);
    // The damage is dice, rolled on a roll of their own.
    assert!(matches!(resolution.step(), Step::Roll { stat: None, .. }));
    resolution.force(&[2]);
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    assert!(matches!(resolution.step(), Step::Split { .. }));

    let face = rule_face(&data, "gallery")?;
    let (resolution, commands) = Resolution::new(face, [0], &mut party, &mut rng);
    let to = CommandKind::MoveToRoom("ballroom".to_owned());
    assert_eq!(commands.first().map(|c| c.kind.clone()), Some(to));
    let mut resolution = resolution;
    resolution.force(&[2]);
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    assert!(matches!(resolution.step(), Step::Split { .. }));
    Ok(())
}

#[test]
fn moving_a_room_asks_where_and_then_goes_on() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let mut face = rule_face(&data, "mystic_elevator")?;
    // Whatever is rolled, a move to the basement and then damage.
    face.outcomes.retain(|row| row.at_least == 0);
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    assert_eq!(resolution.face().roll, Some(2));
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    let basement = Target::Spot(vec![data::Area::Basement]);
    assert_eq!(*resolution.step(), Step::Target(basement));
    resolution.answer(Answer::Targeted, &mut party, &mut rng);
    // The damage is dice, rolled on a roll of their own.
    assert!(matches!(resolution.step(), Step::Roll { stat: None, .. }));
    resolution.force(&[2]);
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    assert!(matches!(resolution.step(), Step::Split { .. }));
    Ok(())
}

#[test]
fn with_no_room_left_to_draw_one_in_play_is_picked() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let mut face = rule_face(&data, "collapsed_room")?;
    face.outcomes[0].at_least = 99;
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    resolution.answer(Answer::Nowhere, &mut party, &mut rng);
    let basement = Target::Room {
        area: Some(data::Area::Basement),
        optional: false,
    };
    assert_eq!(*resolution.step(), Step::Target(basement));
    resolution.answer(Answer::Targeted, &mut party, &mut rng);
    // The damage is dice, rolled on a roll of their own.
    assert!(matches!(resolution.step(), Step::Roll { stat: None, .. }));
    resolution.force(&[2]);
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    assert!(matches!(resolution.step(), Step::Split { .. }));
    Ok(())
}

#[test]
fn omens_are_dealt_from_their_own_pile() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut decks = Decks::new(&data, &mut rng);
    assert_eq!(decks.len(CardKind::Omen), 13);
    let omen = decks.draw(CardKind::Omen, &mut rng).ok_or("no omen")?;
    assert!(matches!(omen, Card::Omen { .. }));
    assert_eq!(decks.len(CardKind::Omen), 12);
    Ok(())
}

#[test]
fn the_discards_come_back_when_a_pile_runs_out() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut decks = Decks::new(&data, &mut rng);
    let total = decks.len(CardKind::Item);
    let drawn: Vec<Card> = std::iter::from_fn(|| decks.draw(CardKind::Item, &mut rng)).collect();
    assert_eq!(drawn.len(), total);
    decks.discard(drawn[0].id());
    let again = decks.draw(CardKind::Item, &mut rng).ok_or("no card")?;
    assert_eq!(again.id(), drawn[0].id());
    Ok(())
}

#[test]
fn charts_name_the_totals_of_their_rows() -> TestResult {
    let data = data()?;
    let Card::Event { outcomes, .. } = card(&data, "something_slimy")? else {
        return Err("not an event".into());
    };
    let ranges: Vec<String> = (0..3).map(|i| outcome_range(outcomes, i)).collect();
    assert_eq!(ranges, ["4+", "1-3", "0"]);
    assert_eq!(outcome_text(&outcomes[2]), "-1 Might, -1 Speed");
    Ok(())
}

#[test]
fn a_fixture_says_all_it_does() -> TestResult {
    let data = data()?;
    let details = |id: &str| -> Result<Vec<String>, String> {
        match card(&data, id)? {
            Card::Event {
                fixture: Some(fixture),
                ..
            } => Ok(fixture_details(fixture)),
            _ => Err(format!("{id} leaves no fixture")),
        }
    };
    assert_eq!(details("candle_shrine")?, ["+1 Sanity, your turn ends"]);
    assert_eq!(
        details("fallen_beams")?,
        ["Moving into this room costs 1 more speed."]
    );
    let safe = details("hidden_safe")?;
    assert_eq!(safe.len(), 4, "{safe:?}");
    assert!(safe[1].starts_with("5+: "), "{safe:?}");
    Ok(())
}

/// A party that also knows where it is and how many omens have been revealed.
struct Scene {
    party: Party,
    room: Option<&'static str>,
    omens: u32,
}

impl Table for Scene {
    fn holder(&mut self, member: usize) -> Option<Holder<'_>> {
        self.party.holder(member)
    }

    fn len(&self) -> usize {
        self.party.0.len()
    }

    fn room_id(&self, _member: usize) -> Option<String> {
        self.room.map(str::to_owned)
    }

    fn omens_revealed(&self) -> u32 {
        self.omens
    }

    fn everyone(&self) -> Vec<usize> {
        (0..self.party.0.len()).collect()
    }

    /// Everyone is in the one room.
    fn here(&self, member: usize) -> Vec<usize> {
        (0..self.party.0.len())
            .filter(|&other| other != member)
            .collect()
    }
}

fn scene(data: &GameData, size: usize, rng: &mut fastrand::Rng) -> Scene {
    Scene {
        party: party(data, size, rng),
        room: None,
        omens: 0,
    }
}

/// The kinds of the commands, in order.
fn kinds(commands: &[Command]) -> Vec<&CommandKind> {
    commands.iter().map(|command| &command.kind).collect()
}

/// Rolls whatever is asked until the card is done or something else is asked, and keeps
/// every command that came of it.
fn roll_through(
    resolution: &mut Resolution,
    scene: &mut impl Table,
    rng: &mut fastrand::Rng,
) -> Vec<Command> {
    let mut commands = Vec::new();
    for _ in 0..30 {
        if !matches!(resolution.step(), Step::Roll { .. }) {
            break;
        }
        commands.extend(resolution.answer(Answer::Roll, scene, rng));
    }
    commands
}

#[test]
fn possession_lowers_the_chosen_trait_or_else_another() -> TestResult {
    let data = data()?;
    let (mut resisted, mut drained) = (0, 0);
    for seed in 0..120 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut scene = scene(&data, 1, &mut rng);
        // Whichever is asked for, the Might one is chosen; some seeds start with it low.
        if seed % 3 == 0 {
            scene.party.0[0].stats.might.to_lowest();
        }
        let before = scene.party.0[0].stats.clone();
        let face = Face::drawn(card(&data, "possession")?);
        let (mut resolution, _) = Resolution::new(face, [0], &mut scene, &mut rng);
        assert!(matches!(resolution.step(), Step::ChooseStat(_)));
        resolution.answer(Answer::Stat(Stat::Might), &mut scene, &mut rng);
        resolution.answer(Answer::Roll, &mut scene, &mut rng);
        let total = dice::total(&resolution.rolled().ok_or("no roll")?.faces);
        if matches!(resolution.step(), Step::Choose { .. }) {
            // Already as low as it goes: the player picks which other one drops.
            assert!(total < 4 && before.might.at_lowest(), "{seed}");
            resolution.answer(Answer::Option(0), &mut scene, &mut rng);
        }
        let after = &scene.party.0[0].stats;
        if total >= 4 {
            // A trait of the player's choice is raised.
            assert!(matches!(
                resolution.step(),
                Step::PickStat { amount: 1, .. } | Step::Choose { .. }
            ));
            resisted += 1;
        } else {
            assert!(resolution.is_done(), "{:?}", resolution.step());
            assert!(
                after.might.at_lowest(),
                "the chosen trait drops to its lowest"
            );
            if before.might.at_lowest() {
                // Already as low as it goes: a different one drops instead.
                let lowered = [Stat::Speed, Stat::Sanity, Stat::Knowledge]
                    .into_iter()
                    .filter(|&stat| after.get(stat).at_lowest())
                    .count();
                let already = [Stat::Speed, Stat::Sanity, Stat::Knowledge]
                    .into_iter()
                    .filter(|&stat| before.get(stat).at_lowest())
                    .count();
                assert!(lowered > already || already == 3, "{seed}");
            }
            // It never goes to the skull.
            assert!(!after.is_dead());
            drained += 1;
        }
    }
    assert!(resisted > 0 && drained > 0, "{resisted} {drained}");
    Ok(())
}

#[test]
fn what_holds_a_character_is_kept_on_a_failed_roll_and_can_be_freed_by_others() -> TestResult {
    let data = data()?;
    for id in ["debris", "webs"] {
        let (mut kept, mut passed) = (0, 0);
        for seed in 0..60 {
            let mut rng = fastrand::Rng::with_seed(seed);
            let mut scene = scene(&data, 2, &mut rng);
            let face = Face::drawn(card(&data, id)?);
            let (mut resolution, mut commands) = Resolution::new(face, [0], &mut scene, &mut rng);
            commands.extend(roll_through(&mut resolution, &mut scene, &mut rng));
            while !resolution.is_done() {
                let Some(answer) = any_answer(resolution.step(), &mut rng) else {
                    break;
                };
                commands.extend(resolution.answer(answer, &mut scene, &mut rng));
            }
            let held: Vec<&data::Condition> = commands
                .iter()
                .filter_map(|command| match &command.kind {
                    CommandKind::AddCondition(condition) => Some(condition),
                    _ => None,
                })
                .collect();
            match held.as_slice() {
                [] => passed += 1,
                [condition] => {
                    kept += 1;
                    // Others can free them with a Might roll, a few goes each turn.
                    let freeing = condition
                        .freeable_by_others
                        .as_ref()
                        .ok_or("nobody can free them")?;
                    assert_eq!(freeing.check, Stat::Might);
                    assert!(freeing.max_attempts > 0);
                    assert!(condition.prevents.contains(&data::Prevents::Move));
                }
                _ => return Err(format!("{id}: two conditions").into()),
            }
        }
        assert!(kept > 0 && passed > 0, "{id}: {kept} kept, {passed} passed");
    }
    Ok(())
}

#[test]
fn hanged_men_rolls_each_trait_in_turn() -> TestResult {
    let data = data()?;
    let (mut all_passed, mut some_failed) = (0, 0);
    for seed in 0..200 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut scene = scene(&data, 1, &mut rng);
        let before = scene.party.0[0].stats.clone();
        let face = Face::drawn(card(&data, "hanged_men")?);
        let (mut resolution, _) = Resolution::new(face, [0], &mut scene, &mut rng);
        let mut rolls = 0;
        while let Step::Roll { stat, .. } = resolution.step().clone() {
            assert!(stat.is_some(), "each roll is for a trait");
            rolls += 1;
            resolution.answer(Answer::Roll, &mut scene, &mut rng);
        }
        assert_eq!(rolls, 4, "one for each trait");
        let after = &scene.party.0[0].stats;
        let level = |stats: &Stats| -> i32 {
            [Stat::Might, Stat::Speed, Stat::Sanity, Stat::Knowledge]
                .into_iter()
                .map(|stat| stats.get(stat).level() as i32)
                .sum()
        };
        if matches!(
            resolution.step(),
            Step::PickStat { .. } | Step::Choose { .. }
        ) {
            // Every trait passed: one is raised, as chosen.
            all_passed += 1;
            assert_eq!(level(after), level(&before));
            resolution.answer(Answer::Option(0), &mut scene, &mut rng);
            resolution.answer(Answer::Stat(Stat::Might), &mut scene, &mut rng);
        } else {
            assert!(resolution.is_done());
            // Each trait that failed lost one (a trait stops at its lowest).
            assert!(level(after) <= level(&before));
            if level(after) < level(&before) {
                some_failed += 1;
            }
        }
    }
    assert!(some_failed > 0, "{all_passed} {some_failed}");
    Ok(())
}

#[test]
fn footsteps_roll_an_extra_die_in_the_chapel() -> TestResult {
    let data = data()?;
    for (room, dice) in [(None, 1), (Some("library"), 1), (Some("chapel"), 2)] {
        let mut rng = fastrand::Rng::with_seed(9);
        let mut scene = scene(&data, 2, &mut rng);
        scene.room = room;
        let face = Face::drawn(card(&data, "footsteps")?);
        let (mut resolution, _) = Resolution::new(face, [0], &mut scene, &mut rng);
        assert_eq!(
            *resolution.step(),
            Step::Roll { stat: None, dice },
            "{room:?}"
        );
        resolution.answer(Answer::Roll, &mut scene, &mut rng);
        assert_eq!(
            resolution.rolled().map(|r| r.faces.len() as u32),
            Some(dice)
        );
    }
    Ok(())
}

#[test]
fn disquieting_sounds_roll_six_dice_against_the_omens() -> TestResult {
    let data = data()?;
    // With no omens revealed the roll cannot fall short: sanity is gained.
    let mut rng = fastrand::Rng::with_seed(4);
    let mut scene = scene(&data, 1, &mut rng);
    scene.party.0[0].stats.sanity.adjust(-1);
    let before = scene.party.0[0].stats.sanity.level();
    let face = Face::drawn(card(&data, "disquieting_sounds")?);
    let (mut resolution, _) = Resolution::new(face, [0], &mut scene, &mut rng);
    assert_eq!(
        *resolution.step(),
        Step::Roll {
            stat: None,
            dice: 6
        }
    );
    resolution.answer(Answer::Roll, &mut scene, &mut rng);
    assert!(resolution.is_done());
    assert_eq!(scene.party.0[0].stats.sanity.level(), before + 1);

    // With more omens than six dice can come to, it always falls short: 1 die of mental
    // damage, which is split between Sanity and Knowledge.
    let mut rng = fastrand::Rng::with_seed(4);
    let mut scene = scene_with_omens(&data, 100, &mut rng);
    let face = Face::drawn(card(&data, "disquieting_sounds")?);
    let (mut resolution, _) = Resolution::new(face, [0], &mut scene, &mut rng);
    resolution.answer(Answer::Roll, &mut scene, &mut rng);
    // The damage is dice, rolled on a roll of their own.
    assert!(matches!(
        resolution.step(),
        Step::Roll {
            stat: None,
            dice: 1
        }
    ));
    resolution.force(&[2]);
    resolution.answer(Answer::Roll, &mut scene, &mut rng);
    assert!(
        matches!(
            resolution.step(),
            Step::Split {
                kind: data::DamageKind::Mental,
                ..
            }
        ) || resolution.is_done(),
        "{:?}",
        resolution.step()
    );
    Ok(())
}

fn scene_with_omens(data: &GameData, omens: u32, rng: &mut fastrand::Rng) -> Scene {
    Scene {
        omens,
        ..scene(data, 1, rng)
    }
}

#[test]
fn the_dark_dice_table_gives_each_total_its_own_result() -> TestResult {
    let data = data()?;
    let mut seen = BTreeSet::new();
    for seed in 0..400 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut scene = scene(&data, 2, &mut rng);
        Resolution::new(
            Face::drawn(card(&data, "dark_dice")?),
            [0],
            &mut scene,
            &mut rng,
        );
        let serial = scene.party.0[0].inventory.items()[0].serial();
        let (mut resolution, mut commands) =
            Resolution::use_item(0, serial, &mut scene, &mut rng).ok_or("cannot be used")?;
        assert_eq!(
            *resolution.step(),
            Step::Roll {
                stat: None,
                dice: 3
            }
        );
        commands.extend(resolution.answer(Answer::Roll, &mut scene, &mut rng));
        let row = resolution.rolled().and_then(|rolled| rolled.outcome);
        let total = dice::total(&resolution.rolled().ok_or("no roll")?.faces);
        // The room to go to is the player's to pick.
        let picked = match total {
            6.. => Some(Target::Explorer),
            5 => Some(Target::Adjacent { who: Some(1) }),
            3 => Some(Target::Adjacent { who: None }),
            _ => None,
        };
        if let Some(target) = &picked {
            assert_eq!(*resolution.step(), Step::Target(target.clone()), "{total}");
        }
        let wanted = match total {
            1 => Some(CommandKind::Draw(CardKind::Event)),
            0 => Some(CommandKind::Discard("dark_dice".to_owned())),
            _ => None,
        };
        if let Some(wanted) = wanted {
            assert!(kinds(&commands).contains(&&wanted), "{total}: {commands:?}");
        } else if picked.is_none() {
            // 4 and 2 let the player raise one of two traits.
            assert!(
                matches!(
                    resolution.step(),
                    Step::PickStat { amount: 1, .. } | Step::Choose { .. }
                ),
                "{total}: {:?}",
                resolution.step()
            );
        }
        if total == 0 {
            // Everything drops to its lowest, and the dice are gone.
            let stats = &scene.party.0[0].stats;
            assert!(stats.might.at_lowest() && stats.sanity.at_lowest());
            assert!(scene.party.0[0].inventory.items().is_empty());
        }
        seen.insert((total.min(6), row));
    }
    assert!(seen.len() >= 6, "{seen:?}");
    Ok(())
}

#[test]
fn the_lost_one_rolls_again_on_a_failure() -> TestResult {
    let data = data()?;
    let (mut again, mut moved) = (0, 0);
    for seed in 0..200 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut scene = scene(&data, 1, &mut rng);
        let face = Face::drawn(card(&data, "the_lost_one")?);
        let (mut resolution, _) = Resolution::new(face, [0], &mut scene, &mut rng);
        resolution.answer(Answer::Roll, &mut scene, &mut rng);
        if resolution.is_done() {
            continue;
        }
        // A fail asks for 3 dice, and the second roll decides where they wake up.
        assert_eq!(
            *resolution.step(),
            Step::Roll {
                stat: None,
                dice: 3
            },
            "{seed}"
        );
        again += 1;
        let commands = resolution.answer(Answer::Roll, &mut scene, &mut rng);
        let total = dice::total(&resolution.rolled().ok_or("no roll")?.faces);
        let wanted = match total {
            6.. => CommandKind::MoveToRoom("entrance_hall".to_owned()),
            4..=5 => CommandKind::MoveToRoom("upper_landing".to_owned()),
            2..=3 => CommandKind::DrawRoomUntil(Some(data::Area::SecondFloor)),
            _ => CommandKind::DrawRoomUntil(Some(data::Area::Basement)),
        };
        assert!(kinds(&commands).contains(&&wanted), "{total}: {commands:?}");
        moved += 1;
    }
    assert!(again > 10 && moved == again);
    Ok(())
}

#[test]
fn armor_takes_a_point_off_physical_damage() -> TestResult {
    let data = data()?;
    let hit = |armor: bool| -> Result<usize, Box<dyn std::error::Error>> {
        let mut rng = fastrand::Rng::with_seed(5);
        let mut scene = scene(&data, 1, &mut rng);
        if armor {
            Resolution::new(
                Face::drawn(card(&data, "armor")?),
                [0],
                &mut scene,
                &mut rng,
            );
            assert_eq!(scene.party.0[0].inventory.items().len(), 1);
        }
        let mut face = Face::drawn(card(&data, "rotten")?);
        face.check.clear();
        face.outcomes.clear();
        face.effects = vec![data::Effect::Damage {
            kind: data::DamageKind::Physical,
            amount: Some(3),
            dice: None,
        }];
        let before = scene.party.0[0].stats.clone();
        let (mut resolution, _) = Resolution::new(face, [0], &mut scene, &mut rng);
        // The damage is split between Might and Speed, all of it on Might.
        let Step::Split { amount, .. } = resolution.step().clone() else {
            return Err(format!("{:?}", resolution.step()).into());
        };
        resolution.answer(Answer::Split(amount), &mut scene, &mut rng);
        let after = &scene.party.0[0].stats;
        Ok(before.might.level() - after.might.level() + before.speed.level() - after.speed.level())
    };
    assert_eq!(hit(false)?, 3);
    assert_eq!(hit(true)?, 2);
    Ok(())
}

#[test]
fn the_skull_lets_mental_damage_be_taken_as_physical() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut scene = scene(&data, 1, &mut rng);
    Resolution::new(
        Face::drawn(card(&data, "skull_card")?),
        [0],
        &mut scene,
        &mut rng,
    );
    let mut face = Face::drawn(card(&data, "rotten")?);
    face.check.clear();
    face.outcomes.clear();
    face.effects = vec![data::Effect::Damage {
        kind: data::DamageKind::Mental,
        amount: Some(2),
        dice: None,
    }];
    let (mut resolution, _) = Resolution::new(face, [0], &mut scene, &mut rng);
    // First it asks whether to take it as physical damage.
    let Step::Choose { options, .. } = resolution.step().clone() else {
        return Err(format!("{:?}", resolution.step()).into());
    };
    assert_eq!(options.len(), 2, "{options:?}");
    let physical = options
        .iter()
        .position(|option| option.to_lowercase().contains("physical"))
        .ok_or("no physical option")?;
    resolution.answer(Answer::Option(physical), &mut scene, &mut rng);
    assert!(
        matches!(
            resolution.step(),
            Step::Split {
                kind: data::DamageKind::Physical,
                amount: 2,
                ..
            }
        ),
        "{:?}",
        resolution.step()
    );
    Ok(())
}

#[test]
fn the_candle_with_the_bell_and_the_book_gives_two_of_everything() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut scene = scene(&data, 1, &mut rng);
    // Room to go up on every track.
    for stat in [Stat::Might, Stat::Speed, Stat::Sanity, Stat::Knowledge] {
        scene.party.0[0].stats.get_mut(stat).to_lowest();
    }
    let start = scene.party.0[0].stats.clone();
    let level = |scene: &Scene| scene.party.0[0].stats.clone();
    for id in ["bell", "book"] {
        Resolution::new(Face::drawn(card(&data, id)?), [0], &mut scene, &mut rng);
    }
    let two = level(&scene);
    Resolution::new(
        Face::drawn(card(&data, "candle")?),
        [0],
        &mut scene,
        &mut rng,
    );
    let three = level(&scene);
    for stat in [Stat::Might, Stat::Speed, Stat::Sanity, Stat::Knowledge] {
        assert_eq!(
            three.get(stat).level() as i32 - two.get(stat).level() as i32,
            2,
            "{stat:?}"
        );
    }
    // Losing the candle takes the set bonus away again.
    let one = &mut scene.party.0[0];
    let serial = one
        .inventory
        .items()
        .iter()
        .find(|item| item.id == "candle")
        .map(Item::serial)
        .ok_or("no candle")?;
    one.inventory.remove(serial, &mut one.stats);
    assert_eq!(one.stats, two);
    assert_ne!(one.stats, start);
    Ok(())
}

#[test]
fn the_haunt_roll_says_how_many_omens_and_what_holds_it_off() {
    let one = crate::haunt_roll_face("girl", 1, 6);
    assert_eq!(
        one.text,
        "1 omen has been revealed so far. Roll 1 or more to hold off the haunt."
    );
    assert_eq!(crate::outcome_range(&one.outcomes, 0), "1+");
    assert_eq!(crate::outcome_range(&one.outcomes, 1), "0");

    let three = crate::haunt_roll_face("girl", 3, 6);
    assert_eq!(
        three.text,
        "3 omens have been revealed so far. Roll 3 or more to hold off the haunt."
    );
    assert_eq!(crate::outcome_range(&three.outcomes, 0), "3+");
    assert_eq!(crate::outcome_range(&three.outcomes, 1), "0-2");
    assert_eq!(three.roll, Some(6));
}

#[test]
fn a_roll_can_be_forced_to_any_total_the_dice_can_make() {
    for count in 0..=8u32 {
        for total in 0..=20u32 {
            let faces = dice::forced(count, total);
            assert_eq!(faces.len() as u32, count);
            assert_eq!(dice::total(&faces), total.min(2 * count));
        }
    }
}
