//! Rules in words, made from the data so that they cannot disagree with it.

use data::{
    Bonus, CardKind, Condition, DamageKind, Destination, Effect, Fixture, Hindrance, ItemUse,
    LinkKind, LinkTo, Other, Outcome, Prevents, Pulled, RaiseTarget, RollAid, RollAidDice,
    RollKind, StackKind, Stat, Test, Trigger,
};

use crate::Item;

fn list(stats: &[Stat]) -> String {
    let names: Vec<&str> = stats.iter().map(|stat| stat.name()).collect();
    names.join("/")
}

/// One effect, in a few words.
pub fn describe(effect: &Effect) -> String {
    match effect {
        Effect::Gain { stat, amount } => format!("+{amount} {}", stat.name()),
        Effect::Lose { stat, amount } => format!("-{amount} {}", stat.name()),
        Effect::Damage { kind, amount, dice } => {
            let kind = match kind {
                DamageKind::Physical => "physical",
                DamageKind::Mental => "mental",
            };
            match (amount, dice) {
                (Some(amount), _) => format!("{amount} {kind} damage"),
                (None, Some(1)) => format!("1 die of {kind} damage"),
                (None, dice) => format!("{} dice of {kind} damage", dice.unwrap_or(0)),
            }
        }
        Effect::Heal { stats } => format!("heal {}", list(stats)),
        Effect::HealLowest => "heal your most hurt stat".to_owned(),
        Effect::Draw {
            card: CardKind::Item,
        } => "draw an item".to_owned(),
        Effect::Draw {
            card: CardKind::Event,
        } => "draw an event".to_owned(),
        Effect::Draw {
            card: CardKind::Omen,
        } => "draw an omen".to_owned(),
        Effect::LoseItem => "lose an item".to_owned(),
        Effect::Move { to } => match to {
            Destination::RandomRoom => "go to another room on this floor",
            Destination::Basement => "fall to a room of your choice in the basement",
            Destination::Choose => "go to any room on this floor",
            Destination::AnyRoom => "go to any room in the house",
            Destination::Below => "go to a room on a floor below",
        }
        .to_owned(),
        Effect::EndTurn => "your turn ends".to_owned(),
        Effect::Choose { options, amount } => {
            let of = if options.len() == Stat::ALL.len() {
                "a stat of your choice".to_owned()
            } else {
                list(options)
            };
            format!("{amount:+} to {of}")
        }
        Effect::Moves { amount } => format!("{amount} more moves this turn"),
        Effect::OpenDoor => "open a blocked doorway in your room".to_owned(),
        Effect::StopMoving => "you stop moving".to_owned(),
        Effect::MoveToRoom { room } => format!("go to the {}", room.replace('_', " ")),
        Effect::Fall { area } => {
            format!("fall to a new room in the {}", area.title().to_lowercase())
        }
        Effect::MoveRoom { areas } => match areas[..] {
            [area] => format!("move this room to the {}", area.title().to_lowercase()),
            _ => "move this room to any floor".to_owned(),
        },
        Effect::RemoveFixture => "it is used up".to_owned(),
        Effect::Cure => "you shake it off".to_owned(),
        other => describe_more(other),
    }
}

fn who(other: Other) -> &'static str {
    match other {
        Other::Nearest => "the nearest explorer",
        Other::LeftOf => "the explorer to your left",
        Other::RightOf => "the explorer to your right",
        Other::NextLeftWithItem => "the next explorer to your left with an item",
        Other::Everyone => "each explorer",
        Other::OthersHere => "the others in the room",
    }
}

fn stack(stack: StackKind) -> &'static str {
    match stack {
        StackKind::Any => "a stack of your choice",
        StackKind::ItemOrEvent => "the item or event stack",
        StackKind::Room => "the room stack",
        StackKind::Event => "the event stack",
        StackKind::Item => "the item stack",
        StackKind::Omen => "the omen stack",
    }
}

fn link(kind: LinkKind) -> &'static str {
    match kind {
        LinkKind::SecretStairs => "secret stairs",
        LinkKind::SecretPassage => "a secret passage",
        LinkKind::WallSwitch => "a wall switch",
        LinkKind::Slide => "a slide",
    }
}

fn token(id: &str) -> String {
    id.trim_end_matches("_token").replace('_', " ")
}

/// A test, in words.
pub fn describe_test(test: &Test) -> String {
    match test {
        Test::RoomSymbol { symbol } => {
            format!("the room has the {} symbol", describe_kind(*symbol))
        }
        Test::RoomInHouse { room } => format!("the {} is in the house", room.replace('_', " ")),
        Test::HoldsItem { item } => format!("you hold the {}", item.replace('_', " ")),
        Test::AnyoneHolds { item } => format!("an explorer holds the {}", item.replace('_', " ")),
        Test::InRooms { rooms } => {
            format!("you are in the {}", rooms.join(" or ").replace('_', " "))
        }
        Test::HasCompanion => "you have a companion".to_owned(),
        Test::HauntStarted => "the haunt has begun".to_owned(),
        Test::RollBeatsOmens { dice } => {
            format!("a roll of {dice} dice is at least the omens revealed")
        }
    }
}

fn describe_kind(kind: CardKind) -> &'static str {
    match kind {
        CardKind::Event => "event",
        CardKind::Item => "item",
        CardKind::Omen => "omen",
    }
}

/// The effects that are more than a stat change, in a few words.
fn describe_more(effect: &Effect) -> String {
    match effect {
        Effect::Attack { strength, stat } => {
            format!(
                "attacked with {strength} dice, defended with {}",
                stat.name()
            )
        }
        Effect::MustAttack => "you must attack someone near you".to_owned(),
        Effect::SetLowest { stat } => format!("{} drops to its lowest value", stat.name()),
        Effect::AllLowest => "every trait drops to its lowest value".to_owned(),
        Effect::LowestChosen => "the chosen trait drops to its lowest value".to_owned(),
        Effect::RaiseToStart {
            stats,
            max_points,
            target,
        } => {
            let up_to =
                max_points.map_or_else(String::new, |points| format!("up to {points} points of "));
            let whom = match target {
                Some(RaiseTarget::OtherInRoom) => " of another explorer in the room",
                Some(RaiseTarget::SelfOrOther) => " of you or another explorer in the room",
                _ => "",
            };
            format!("raise {up_to}{}{whom} back to the start", list(stats))
        }
        Effect::RollEachTrait {
            at_least,
            fail,
            all_pass,
        } => format!(
            "roll each trait: below {at_least}, {}; all {at_least}+: {}",
            describe_all(fail).to_lowercase(),
            describe_all(all_pass).to_lowercase()
        ),
        Effect::GainChecked { amount } => format!("+{amount} in the trait you rolled"),
        Effect::LoseChecked { amount } => format!("-{amount} in the trait you rolled"),
        Effect::RollChart { dice, .. } => format!("roll {dice} dice and read the chart"),
        Effect::MoveAdjacent => "move to an adjacent room".to_owned(),
        Effect::MoveOtherAdjacent => "move another explorer here to an adjacent room".to_owned(),
        Effect::MoveToExplorer => "go to the room of any explorer".to_owned(),
        Effect::MoveToAnyOf { rooms } => {
            format!(
                "go to the {} if found",
                rooms.join(" or ").replace('_', " ")
            )
        }
        Effect::PullCloser { who } => match who {
            Pulled::Heroes => "heroes move 1 space closer to you".to_owned(),
            Pulled::Monsters => "monsters move 1 space closer to you".to_owned(),
        },
        Effect::PlaceRoom { room } => format!(
            "go to the {}, finding it if need be",
            room.replace('_', " ")
        ),
        Effect::DrawRoomUntil { area } => match area {
            Some(area) => format!(
                "draw rooms until one for the {}",
                area.title().to_lowercase()
            ),
            None => "draw rooms until one for this floor".to_owned(),
        },
        Effect::PlaceNextRoom => "draw the next room and go there".to_owned(),
        Effect::RelocateRoom => "move this room elsewhere".to_owned(),
        Effect::AddLink { kind, to } => {
            let to = match to {
                LinkTo::Any => "any room",
                LinkTo::OtherFloor => "a room on another floor",
                LinkTo::Upper => "an upper floor room",
                LinkTo::Ground => "a ground floor room",
                LinkTo::Basement => "a basement room",
                LinkTo::OtherSide => "the other side of a wall",
            };
            format!("{} from this room to {to}", link(*kind))
        }
        Effect::CrossLink { kind } => format!("go through {}", link(*kind)),
        Effect::PeekStack { stack: of, count } => {
            format!("look at the top {count} of {}", stack(*of))
        }
        Effect::ArrangeStack { stack: of, count } => {
            format!("look at and rearrange the top {count} of {}", stack(*of))
        }
        Effect::SearchStack { stack: of } => {
            format!("search {} for a card and put it on top", stack(*of))
        }
        Effect::ReturnItemToDeck => "put one of your items back on the stack".to_owned(),
        Effect::DiscardRandomItemByRight => "an item of yours is discarded at random".to_owned(),
        Effect::GiveItem { to } => format!("give an item to {}", who(*to)),
        Effect::StealItem => "take an item from another explorer here".to_owned(),
        Effect::DiscardSelf => "discard this".to_owned(),
        Effect::DropItemIn { room } => format!("put an item in the {}", room.replace('_', " ")),
        Effect::ReplaceItem { item } => format!(
            "whoever has the {} swaps it for a new item",
            item.replace('_', " ")
        ),
        Effect::PlaceToken { token: id } => format!("put the {} token here", token(id)),
        Effect::RemoveToken { token: id } => format!("remove the {} token", token(id)),
        Effect::UseToken { token: id } => format!("use the {} token", token(id)),
        Effect::For {
            who: other,
            effects,
        } => {
            format!("{}: {}", who(*other), describe_all(effects).to_lowercase())
        }
        Effect::Either { options } => {
            let labels: Vec<&str> = options.iter().map(|option| option.label.as_str()).collect();
            format!("choose: {}", labels.join(" / "))
        }
        Effect::If { test, then, else_ } => {
            let otherwise = if else_.is_empty() {
                String::new()
            } else {
                format!(", otherwise {}", describe_all(else_).to_lowercase())
            };
            format!(
                "if {}: {}{otherwise}",
                describe_test(test),
                describe_all(then).to_lowercase()
            )
        }
        Effect::StoreRoll { dice } => format!("roll {dice} dice and write the total down"),
        Effect::Script { id } => format!("a special effect ({})", id.replace('_', " ")),
        Effect::KeepCondition => "keep this card".to_owned(),
        Effect::AreaRoll {
            stat,
            adjacent,
            outcomes,
        } => {
            let place = if *adjacent {
                "an adjacent room"
            } else {
                "this room"
            };
            let rows: Vec<String> = (0..outcomes.len())
                .map(|row| {
                    format!(
                        "{}: {}",
                        outcome_range(outcomes, row),
                        outcome_text(&outcomes[row])
                    )
                })
                .collect();
            format!(
                "everyone in {place} rolls {} ({})",
                stat.name(),
                rows.join("; ")
            )
        }
        // Everything else has a line of its own in `describe`.
        _ => "something happens".to_owned(),
    }
}

/// Several effects as a sentence.
pub fn describe_all(effects: &[Effect]) -> String {
    let parts: Vec<String> = effects
        .iter()
        .filter(|&effect| *effect != Effect::RemoveFixture)
        .map(describe)
        .collect();
    let text = parts.join(", ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Nothing happens".to_owned(),
    }
}

/// The totals the row at `index` of a chart covers, as `4+`, `2-3` or `0`.
pub fn outcome_range(outcomes: &[Outcome], index: usize) -> String {
    let Some(row) = outcomes.get(index) else {
        return String::new();
    };
    let above = index.checked_sub(1).and_then(|i| outcomes.get(i));
    match above.map(|above| above.at_least.saturating_sub(1)) {
        None => format!("{}+", row.at_least),
        Some(most) if most <= row.at_least => row.at_least.to_string(),
        Some(most) => format!("{}-{most}", row.at_least),
    }
}

/// What a row says happens.
pub fn outcome_text(outcome: &Outcome) -> String {
    let written = outcome.text.clone();
    written.unwrap_or_else(|| describe_all(&outcome.effects))
}

fn signed(bonus: &Bonus) -> String {
    format!("{:+} {}", bonus.amount, bonus.stat.name())
}

/// What a fixture does, apart from its chart.
pub fn fixture_rules(fixture: &Fixture) -> String {
    if fixture.extra_cost > 0 {
        return format!(
            "Moving into this room costs {} more speed.",
            fixture.extra_cost
        );
    }
    let when = match fixture.trigger {
        Some(Trigger::Enter) => "Whoever enters this room",
        Some(Trigger::Exit) => "Whoever leaves this room",
        Some(Trigger::Cross) => "Whoever crosses this room",
        Some(Trigger::EndTurn) => "Whoever ends their turn here",
        Some(Trigger::Use) | None => "Once a turn, someone here may",
    };
    let once = if fixture.limit.is_some() {
        " Each character only once."
    } else {
        ""
    };
    match (fixture.trigger, fixture.check) {
        (Some(Trigger::Enter | Trigger::Exit | Trigger::Cross | Trigger::EndTurn), Some(stat)) => {
            format!("{when} checks {}.{once}", stat.name())
        }
        (Some(Trigger::Enter | Trigger::Exit | Trigger::Cross | Trigger::EndTurn), None) => {
            format!("{when}: {}.{once}", describe_all(&fixture.effects))
        }
        (_, Some(stat)) => format!("{when} try a {} check.", stat.name()),
        (_, None) => format!("{when} use it: {}.", describe_all(&fixture.effects)),
    }
}

/// All there is to know about a fixture, a line at a time.
pub fn fixture_details(fixture: &Fixture) -> Vec<String> {
    let usable = fixture.trigger == Some(Trigger::Use);
    if usable && fixture.check.is_none() {
        return vec![describe_all(&fixture.effects)];
    }
    let chart = &fixture.outcomes;
    let rows = chart
        .iter()
        .enumerate()
        .map(|(index, row)| format!("{}: {}", outcome_range(chart, index), outcome_text(row)));
    std::iter::once(fixture_rules(fixture))
        .chain(rows)
        .collect()
}

/// What a condition does and how it ends.
pub fn condition_rules(condition: &Condition) -> String {
    let movement = match condition.movement {
        Some(Hindrance::Stuck) => Some("You cannot move"),
        Some(Hindrance::Halved) => Some("Your speed is halved"),
        Some(Hindrance::Slowed) => Some("You have 1 less speed"),
        Some(Hindrance::OneRoom) => Some("You can move only 1 space a turn"),
        None => None,
    };
    let harm = (!condition.each_turn.is_empty()).then(|| describe_all(&condition.each_turn));
    let while_it_lasts: Vec<String> = movement
        .map(str::to_owned)
        .into_iter()
        .chain(harm.map(|harm| format!("{harm} each turn")))
        .collect();
    let mut parts: Vec<String> = while_it_lasts;
    if condition.prevents.contains(&Prevents::Act) {
        parts.push("You can do nothing".to_owned());
    }
    let mut ends = Vec::new();
    if let Some((check, at_least)) = condition.check.zip(condition.at_least) {
        ends.push(format!(
            "a {} check of {at_least}+ at the start of your turn",
            check.name()
        ));
    }
    if let Some(freeing) = &condition.freeable_by_others {
        ends.push(format!(
            "a {} check of {}+ by any explorer, once a turn ({} failures free you on your next turn)",
            freeing.check.name(),
            freeing.at_least,
            freeing.max_attempts
        ));
    }
    if let Some(cure) = &condition.cured_by {
        if !cure.rooms.is_empty() {
            let rooms: Vec<String> = cure
                .rooms
                .iter()
                .map(|room| room.replace('_', " "))
                .collect();
            ends.push(format!("ending your turn in the {}", rooms.join(", ")));
        }
        if cure.item_raises_trait {
            ends.push("an item raising one of your traits".to_owned());
        }
        if let Some(item) = &cure.holds_item {
            ends.push(format!("holding the {}", item.replace('_', " ")));
        }
        if cure.ends_turn_with_explorer {
            ends.push("ending your turn with another explorer".to_owned());
        }
    }
    let ends = if ends.is_empty() {
        "it goes".to_owned()
    } else {
        format!("until {}", ends.join(", or "))
    };
    format!(
        "{}{}{ends}.",
        parts.join(". "),
        if parts.is_empty() { "" } else { " " }
    )
}

/// What holding or using an item does, apart from its chart.
pub fn item_rules(item: &Item) -> String {
    let mut parts = Vec::new();
    if !item.bonus.is_empty() {
        let bonuses: Vec<String> = item.bonus.iter().map(signed).collect();
        parts.push(format!("{} while held.", bonuses.join(", ")));
    }
    if let Some(extra) = &item.extra_dice {
        let count = extra.count;
        let dice = if count == 1 { "die" } else { "dice" };
        parts.push(format!("+{count} {dice} on {} checks.", list(&extra.stats)));
    }
    for aid in &item.roll_aids {
        parts.push(describe_aid(aid));
    }
    if let Some(weapon) = &item.weapon {
        let ranged = if weapon.ranged {
            ", from a distance"
        } else {
            ""
        };
        parts.push(format!(
            "Weapon: attack with {}, +{} dice{ranged}.",
            weapon.stat.name(),
            weapon.extra_dice
        ));
    }
    if item.companion {
        parts.push("Companion.".to_owned());
    }
    if let Some(reduction) = &item.damage_reduction {
        parts.push(format!(
            "Takes {} off each {} damage.",
            reduction.amount,
            match reduction.kind {
                DamageKind::Physical => "physical",
                DamageKind::Mental => "mental",
            }
        ));
    }
    if item.mental_as_physical {
        parts.push("Mental damage may be taken as physical.".to_owned());
    }
    if !item.immune_in.is_empty() {
        let rooms: Vec<String> = item
            .immune_in
            .iter()
            .map(|room| room.replace('_', " "))
            .collect();
        parts.push(format!("Immune to the {}.", rooms.join(", ")));
    }
    if item.after_haunt_only {
        parts.push("After the haunt only.".to_owned());
    }
    if item.moves > 0 {
        parts.push(format!("+{} speed each turn.", item.moves));
    }
    if !item.each_turn.is_empty() {
        parts.push(format!("Each turn: {}.", describe_all(&item.each_turn)));
    }
    let effects = describe_all(&item.effects);
    let rolled = match (item.check.first(), item.roll) {
        (Some(_), _) => Some(format!("a {} check", list(&item.check))),
        (None, Some(dice)) => Some(format!("roll {dice} dice")),
        (None, None) => None,
    };
    match item.use_ {
        ItemUse::OnDemand => parts.push(format!("Use once: {effects}.")),
        ItemUse::Reusable => {
            let what = rolled.unwrap_or(effects);
            parts.push(format!("Once a turn: {what}."));
        }
        ItemUse::Passive | ItemUse::Pickup => {}
    }
    let mut cannot = Vec::new();
    if !item.tradable {
        cannot.push("traded");
    }
    if !item.droppable {
        cannot.push("dropped");
    }
    if !item.stealable {
        cannot.push("stolen");
    }
    if !cannot.is_empty() {
        parts.push(format!("It can't be {}.", cannot.join(", ")));
    }
    parts.join(" ")
}

fn kinds(kinds: &[RollKind]) -> String {
    if kinds.is_empty() {
        return "any roll".to_owned();
    }
    let names: Vec<&str> = kinds
        .iter()
        .map(|kind| match kind {
            RollKind::Trait => "trait",
            RollKind::Combat => "combat",
            RollKind::Event => "event",
        })
        .collect();
    format!("a {} roll", names.join(" or "))
}

/// What a roll aid does.
pub fn describe_aid(aid: &RollAid) -> String {
    match aid {
        RollAid::AddToResult {
            amount, kinds: of, ..
        } => {
            format!("Before {}, add {amount} to the result.", kinds(of))
        }
        RollAid::CallNumber { kinds: of, .. } => {
            format!(
                "On {}, call a number from 0 to 8 instead of rolling.",
                kinds(of)
            )
        }
        RollAid::Reroll {
            dice, kinds: of, ..
        } => match dice {
            RollAidDice::One => format!("After {}, reroll 1 die.", kinds(of)),
            RollAidDice::Any => format!("After {}, reroll any of the dice.", kinds(of)),
        },
        RollAid::AddDice {
            count,
            cost,
            kinds: of,
            ..
        } => {
            let cost = if cost.is_empty() {
                String::new()
            } else {
                format!(" at a cost: {}", describe_all(cost).to_lowercase())
            };
            format!("Before {}, add {count} dice{cost}.", kinds(of))
        }
    }
}
