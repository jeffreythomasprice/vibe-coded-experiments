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
            stats: &mut one.stats,
            inventory: &mut one.inventory,
        })
    }
}

fn data() -> Result<GameData, data::ParseError> {
    include_str!("../../../data.toml").parse()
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
        Step::Reroll { .. } => rng
            .choice([Answer::Keep, Answer::Reroll])
            .unwrap_or(Answer::Keep),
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
    let face = Face::drawn(card(&data, "rats_in_the_walls")?);
    let might = party.0[0].stats.might.value().ok_or("dead")?;
    let (mut resolution, _) = Resolution::new(face, [0], &mut party, &mut rng);
    let roll = Step::Roll {
        stat: Some(Stat::Might),
        dice: might,
    };
    assert_eq!(*resolution.step(), roll);
    resolution.answer(Answer::Roll, &mut party, &mut rng);
    let rolled = resolution.rolled().ok_or("nothing rolled")?;
    assert_eq!(rolled.faces.len() as u32, might);
    let total = dice::total(&rolled.faces);
    let row = match total {
        4.. => 0,
        2.. => 1,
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
    let mut face = Face::drawn(card(&data, "family_likeness")?);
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
    let face = Face::drawn(card(&data, "dinner_gong")?);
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
    let face = Face::drawn(card(&data, "dinner_gong")?);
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
    let mut face = Face::drawn(card(&data, "family_likeness")?);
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
fn an_items_bonus_goes_with_it_and_a_cursed_one_stays() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut party = party(&data, 1, &mut rng);
    let before = party.0[0].stats.clone();
    for id in ["iron_charm", "grinning_mask"] {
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
    let mut face = rule_face(&data, "chasm")?;
    face.outcomes[0].at_least = 99;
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
    assert!(matches!(resolution.step(), Step::Split { .. }));

    let face = rule_face(&data, "gallery")?;
    let (resolution, commands) = Resolution::new(face, [0], &mut party, &mut rng);
    let to = CommandKind::MoveToRoom("ballroom".to_owned());
    assert_eq!(commands.first().map(|c| c.kind.clone()), Some(to));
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
    assert!(matches!(resolution.step(), Step::Split { .. }));
    Ok(())
}

#[test]
fn omens_are_not_dealt_yet() -> TestResult {
    let data = data()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut decks = Decks::new(&data, &mut rng);
    assert!(decks.draw(CardKind::Omen, &mut rng).is_none());
    assert_eq!(decks.len(CardKind::Omen), 0);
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
    let Card::Event { outcomes, .. } = card(&data, "rats_in_the_walls")? else {
        return Err("not an event".into());
    };
    let ranges: Vec<String> = (0..3).map(|i| outcome_range(outcomes, i)).collect();
    assert_eq!(ranges, ["4+", "2-3", "0-1"]);
    assert_eq!(outcome_text(&outcomes[2]), "2 physical damage");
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
