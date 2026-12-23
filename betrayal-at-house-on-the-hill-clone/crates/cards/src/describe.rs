//! Rules in words, made from the data so that they cannot disagree with it.

use data::{
    Bonus, CardKind, Condition, DamageKind, Destination, Effect, Fixture, Hindrance, ItemUse,
    Outcome, Stat, Trigger,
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
        None => None,
    };
    let harm = (!condition.each_turn.is_empty()).then(|| describe_all(&condition.each_turn));
    let while_it_lasts: Vec<String> = movement
        .map(str::to_owned)
        .into_iter()
        .chain(harm.map(|harm| format!("{harm} each turn")))
        .collect();
    format!(
        "{} until a {} check of {}+ at the start of your turn.",
        while_it_lasts.join(". "),
        condition.check.name(),
        condition.at_least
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
    if !item.reroll.is_empty() {
        let of = if item.reroll.len() == Stat::ALL.len() {
            "any".to_owned()
        } else {
            list(&item.reroll)
        };
        parts.push(format!("Once a turn, reroll {of} check."));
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
    if item.cursed {
        parts.push("Cursed: it cannot be dropped.".to_owned());
    }
    parts.join(" ")
}
