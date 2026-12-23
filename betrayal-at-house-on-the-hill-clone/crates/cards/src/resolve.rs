//! Carrying a face out, a step at a time, asking for whatever the players must decide.

use std::collections::VecDeque;

use data::{Area, CardKind, Condition, DamageKind, Destination, Effect, Fixture, ItemUse, Stat};
use stats::{Stats, damaged};

use crate::{Face, Inventory, Item, describe, dice};

/// One of those a card can act on.
pub struct Holder<'a> {
    pub stats: &'a mut Stats,
    pub inventory: &'a mut Inventory,
}

/// Where the characters are kept, by number.
pub trait Table {
    fn holder(&mut self, member: usize) -> Option<Holder<'_>>;
}

/// Something the players pick on the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A placed room to move to, on this board or else the member's own. With `optional`
    /// it can be given up on.
    Room { area: Option<Area>, optional: bool },
    /// A place on this board for a room that has been drawn, to fall into.
    NewRoom(Area),
    /// A blocked doorway to open.
    Doorway,
    /// A place on one of these boards for the room being used to move to.
    Spot(Vec<Area>),
}

/// What the resolution is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// To take the card up or leave it.
    Offer,
    /// Which stat to check.
    ChooseStat(Vec<Stat>),
    /// To roll this many dice.
    Roll {
        stat: Option<Stat>,
        dice: u32,
    },
    /// Whether to keep the roll, or to use `with` to roll again.
    Reroll {
        with: String,
    },
    /// Which stat to move by `amount`.
    PickStat {
        options: Vec<Stat>,
        amount: i32,
    },
    /// How much of the damage the first of the two stats takes.
    Split {
        kind: DamageKind,
        amount: u32,
        stats: [Stat; 2],
    },
    /// Something on the map, which the caller carries out before answering.
    Target(Target),
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Accept,
    Decline,
    Stat(Stat),
    Roll,
    Keep,
    Reroll,
    /// The share of the first stat.
    Split(u32),
    /// The target was picked and dealt with.
    Targeted,
    /// The target will not be picked.
    Cancel,
    /// There is nothing to pick, so what was to be done with it is skipped.
    Nowhere,
}

/// Something a card does that is the caller's to carry out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    Move(Destination),
    /// More rooms that can be entered this turn.
    Moves(u32),
    EndTurn,
    Draw(CardKind),
    AddFixture(Fixture),
    AddCondition(Condition),
    /// The condition being resolved is over.
    Cure,
    /// The fixture being resolved is used up.
    RemoveFixture,
    /// An item card is out of play.
    Discard(String),
    /// No more moving this turn, and the walk in progress is over.
    StopMoving,
    /// To the room with this id, if it is in the house.
    MoveToRoom(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Whom it is for.
    pub member: usize,
    pub kind: CommandKind,
}

/// The last roll of a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rolled {
    pub member: usize,
    pub faces: Vec<u8>,
    /// The row of the chart it came to.
    pub outcome: Option<usize>,
}

/// One face being carried out for one or more members in turn.
#[derive(Debug, Clone)]
pub struct Resolution {
    face: Face,
    /// The one being resolved for is at the front.
    members: VecDeque<usize>,
    step: Step,
    /// Still to happen to the one at the front.
    effects: VecDeque<Effect>,
    /// The stat being checked.
    stat: Option<Stat>,
    rolled: Option<Rolled>,
    /// The dice last thrown, and how many throws there have been.
    thrown: (u32, Vec<u8>),
    /// The held item being used.
    using: Option<u32>,
    /// What happened that the chart does not say.
    notes: Vec<String>,
    /// What came of it for each member already done with, when it reached several.
    log: Vec<(usize, String)>,
    /// Whether it reached more than one member.
    shared: bool,
    cancelled: bool,
}

impl Resolution {
    /// Starts on a face for `members`, the first being whose card it is.
    pub fn new(
        face: Face,
        members: impl IntoIterator<Item = usize>,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
    ) -> (Self, Vec<Command>) {
        let members: VecDeque<usize> = members.into_iter().collect();
        let mut this = Self {
            face,
            shared: members.len() > 1,
            members,
            step: Step::Done,
            effects: VecDeque::new(),
            stat: None,
            rolled: None,
            thrown: (0, Vec::new()),
            using: None,
            notes: Vec::new(),
            log: Vec::new(),
            cancelled: false,
        };
        let mut commands = Vec::new();
        if this.face.prompt.is_some() {
            this.step = Step::Offer;
        } else {
            this.begin(table, rng, &mut commands);
        }
        (this, commands)
    }

    /// Uses the item `serial` of `member`, if they hold it and it can be used now.
    pub fn use_item(
        member: usize,
        serial: u32,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
    ) -> Option<(Self, Vec<Command>)> {
        let holder = table.holder(member)?;
        let item = holder
            .inventory
            .get(serial)
            .filter(|item| item.is_usable())?;
        let face = Face::using(item);
        let (mut this, mut commands) = Self::new(face, [], table, rng);
        this.members.push_back(member);
        this.using = Some(serial);
        this.begin(table, rng, &mut commands);
        Some((this, commands))
    }

    pub fn face(&self) -> &Face {
        &self.face
    }

    pub fn step(&self) -> &Step {
        &self.step
    }

    pub fn is_done(&self) -> bool {
        self.step == Step::Done
    }

    /// Whether it was given up on at a target, so that nothing came of it.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    /// Whom it is being resolved for; `None` once done.
    pub fn member(&self) -> Option<usize> {
        self.members.front().copied()
    }

    pub fn rolled(&self) -> Option<&Rolled> {
        self.rolled.as_ref()
    }

    /// The dice last thrown, numbered so that a new throw can be told from the last.
    pub fn thrown(&self) -> (u32, &[u8]) {
        (self.thrown.0, &self.thrown.1)
    }

    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Adds something that happened, for the card to say.
    pub fn note(&mut self, note: String) {
        self.notes.push(note);
    }

    /// What came of the card for each member already done with, if it reached several.
    pub fn log(&self) -> &[(usize, String)] {
        &self.log
    }

    /// Takes the players' decision, if it is the one being waited for.
    pub fn answer(
        &mut self,
        answer: Answer,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
    ) -> Vec<Command> {
        let mut commands = Vec::new();
        let Some(member) = self.member() else {
            return commands;
        };
        match (self.step.clone(), answer) {
            (Step::Offer, Answer::Accept) => self.begin(table, rng, &mut commands),
            (Step::Offer, Answer::Decline) => self.finish(table, &mut commands),
            (Step::ChooseStat(options), Answer::Stat(stat)) if options.contains(&stat) => {
                self.ask_to_roll(Some(stat), table);
            }
            (Step::Roll { stat, dice }, Answer::Roll) => {
                self.throw(dice, rng);
                let reroller = stat.and_then(|stat| {
                    let holder = table.holder(member)?;
                    Some(holder.inventory.reroller(stat)?.name.clone())
                });
                match reroller {
                    Some(with) => self.step = Step::Reroll { with },
                    None => self.apply_outcome(table, rng, &mut commands),
                }
            }
            (Step::Reroll { .. }, Answer::Keep) => self.apply_outcome(table, rng, &mut commands),
            (Step::Reroll { .. }, Answer::Reroll) => {
                let again = self.stat.is_some_and(|stat| {
                    table
                        .holder(member)
                        .is_some_and(|holder| holder.inventory.use_reroll(stat))
                });
                if again {
                    let count = self.thrown.1.len() as u32;
                    self.throw(count, rng);
                }
                self.apply_outcome(table, rng, &mut commands);
            }
            (Step::PickStat { options, amount }, Answer::Stat(stat)) if options.contains(&stat) => {
                if let Some(holder) = table.holder(member) {
                    holder.stats.get_mut(stat).adjust(amount);
                }
                self.run(table, rng, &mut commands);
            }
            (Step::Split { amount, stats, .. }, Answer::Split(first)) if first <= amount => {
                if let Some(holder) = table.holder(member) {
                    for (stat, share) in stats.into_iter().zip([first, amount - first]) {
                        holder.stats.get_mut(stat).adjust(-(share as i32));
                    }
                }
                self.run(table, rng, &mut commands);
            }
            (Step::Target(_), Answer::Targeted) => self.run(table, rng, &mut commands),
            // No room left to draw: one that is in play will do.
            (Step::Target(Target::NewRoom(area)), Answer::Nowhere) => {
                self.notes
                    .push("No room left to draw: pick one in play".to_owned());
                self.step = Step::Target(Target::Room {
                    area: Some(area),
                    optional: false,
                });
            }
            (Step::Target(_), Answer::Nowhere) => {
                self.notes.push("Nowhere for it to go".to_owned());
                self.run(table, rng, &mut commands);
            }
            (Step::Target(_), Answer::Cancel) => {
                self.cancelled = true;
                self.effects.clear();
                self.finish(table, &mut commands);
            }
            _ => {}
        }
        commands
    }

    /// Starts on the member at the front.
    fn begin(
        &mut self,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
        commands: &mut Vec<Command>,
    ) {
        let Some(member) = self.member() else {
            self.step = Step::Done;
            return;
        };
        match self.face.check[..] {
            [] if self.face.roll.is_none() => {
                self.effects = self.face.effects.clone().into();
                self.leave_behind(member, table, commands);
                self.run(table, rng, commands);
            }
            [] => self.ask_to_roll(None, table),
            [stat] => self.ask_to_roll(Some(stat), table),
            _ => self.step = Step::ChooseStat(self.face.check.clone()),
        }
    }

    /// Gives the member what the card leaves with them or around them.
    fn leave_behind(&self, member: usize, table: &mut impl Table, commands: &mut Vec<Command>) {
        if let Some(fixture) = &self.face.fixture {
            let kind = CommandKind::AddFixture(fixture.clone());
            commands.push(Command { member, kind });
        }
        if let Some(condition) = &self.face.condition {
            let kind = CommandKind::AddCondition(condition.clone());
            commands.push(Command { member, kind });
        }
        if let Some(item) = &self.face.item
            && let Some(holder) = table.holder(member)
        {
            holder.inventory.add(item.clone(), holder.stats);
        }
    }

    fn ask_to_roll(&mut self, stat: Option<Stat>, table: &mut impl Table) {
        self.stat = stat;
        let holder = self.member().and_then(|member| table.holder(member));
        let dice = match (stat, holder) {
            (Some(stat), Some(holder)) => {
                let value = holder.stats.get(stat).value().unwrap_or(0);
                value + holder.inventory.extra_dice(stat)
            }
            _ => self.face.roll.unwrap_or(0),
        };
        self.step = Step::Roll { stat, dice };
    }

    fn throw(&mut self, count: u32, rng: &mut fastrand::Rng) {
        self.thrown = (self.thrown.0 + 1, dice::roll(count, rng));
        let total = dice::total(&self.thrown.1);
        let outcomes = &self.face.outcomes;
        self.rolled = self.member().map(|member| Rolled {
            member,
            faces: self.thrown.1.clone(),
            outcome: outcomes.iter().position(|row| total >= row.at_least),
        });
    }

    fn apply_outcome(
        &mut self,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
        commands: &mut Vec<Command>,
    ) {
        let row = self.rolled.as_ref().and_then(|rolled| rolled.outcome);
        let row = row.and_then(|row| self.face.outcomes.get(row));
        self.effects = row.map_or_else(VecDeque::new, |row| row.effects.clone().into());
        self.run(table, rng, commands);
    }

    /// Carries out effects until one needs a decision, then moves to the next member.
    fn run(
        &mut self,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
        commands: &mut Vec<Command>,
    ) {
        let Some(member) = self.member() else {
            self.step = Step::Done;
            return;
        };
        loop {
            let dead = table
                .holder(member)
                .is_none_or(|holder| holder.stats.is_dead());
            let Some(effect) = self.effects.pop_front().filter(|_| !dead) else {
                break;
            };
            let Some(holder) = table.holder(member) else {
                break;
            };
            let mut command = |kind| commands.push(Command { member, kind });
            match effect {
                Effect::Gain { stat, amount } => holder.stats.get_mut(stat).adjust(amount as i32),
                Effect::Lose { stat, amount } => {
                    holder.stats.get_mut(stat).adjust(-(amount as i32));
                }
                Effect::Damage { kind, amount, dice } => {
                    let amount = amount.unwrap_or_else(|| {
                        self.thrown = (self.thrown.0 + 1, dice::roll(dice.unwrap_or(0), rng));
                        dice::total(&self.thrown.1)
                    });
                    if amount > 0 {
                        let stats = damaged(kind);
                        self.step = Step::Split {
                            kind,
                            amount,
                            stats,
                        };
                        return;
                    }
                }
                Effect::Heal { stats } => {
                    for stat in stats {
                        holder.stats.get_mut(stat).heal();
                    }
                }
                Effect::HealLowest => {
                    let hurt = |stat: &Stat| holder.stats.get(*stat).hurt();
                    // The first of equals, in the order they are shown.
                    let worst = Stat::ALL.into_iter().rev().max_by_key(hurt);
                    if let Some(stat) = worst {
                        holder.stats.get_mut(stat).heal();
                    }
                }
                Effect::Draw { card } => command(CommandKind::Draw(card)),
                Effect::LoseItem => match holder.inventory.lose_random(holder.stats, rng) {
                    Some(item) => {
                        self.notes.push(format!("Lost: {}", item.name));
                        command(CommandKind::Discard(item.id));
                    }
                    None => self.notes.push("Nothing to lose".to_owned()),
                },
                Effect::Move {
                    to: Destination::Choose,
                } => {
                    self.step = Step::Target(Target::Room {
                        area: None,
                        optional: true,
                    });
                    return;
                }
                Effect::Move {
                    to: Destination::Basement,
                } => {
                    self.step = Step::Target(Target::Room {
                        area: Some(Area::Basement),
                        optional: false,
                    });
                    return;
                }
                Effect::Move { to } => command(CommandKind::Move(to)),
                Effect::EndTurn => command(CommandKind::EndTurn),
                Effect::Choose { options, amount } => {
                    self.step = Step::PickStat { options, amount };
                    return;
                }
                Effect::Moves { amount } => command(CommandKind::Moves(amount)),
                Effect::OpenDoor => {
                    self.step = Step::Target(Target::Doorway);
                    return;
                }
                Effect::StopMoving => command(CommandKind::StopMoving),
                Effect::MoveToRoom { room } => command(CommandKind::MoveToRoom(room)),
                Effect::Fall { area } => {
                    self.step = Step::Target(Target::NewRoom(area));
                    return;
                }
                Effect::MoveRoom { areas } => {
                    self.step = Step::Target(Target::Spot(areas));
                    return;
                }
                Effect::RemoveFixture => command(CommandKind::RemoveFixture),
                Effect::Cure => command(CommandKind::Cure),
            }
        }
        self.effects.clear();
        if self.shared {
            let summary = self.summary(member);
            self.log.push((member, summary));
        }
        self.members.pop_front();
        if self.members.is_empty() {
            // Put back for `finish`, which wants to know whose card this was.
            self.members.push_back(member);
            self.finish(table, commands);
        } else {
            // The last member's dice stay up until the next throws; the log says the rest.
            self.notes.clear();
            self.begin(table, rng, commands);
        }
    }

    /// What came of the card for `member`, in a few words.
    fn summary(&self, member: usize) -> String {
        let mut parts = Vec::new();
        match self
            .rolled
            .as_ref()
            .filter(|rolled| rolled.member == member)
        {
            Some(rolled) => {
                let total = dice::total(&rolled.faces);
                let row = rolled.outcome.and_then(|row| self.face.outcomes.get(row));
                let said = row.map_or_else(|| "nothing happens".to_owned(), describe::outcome_text);
                parts.push(format!("rolled {total}: {said}"));
            }
            None if self.face.check.is_empty() && self.face.roll.is_none() => {
                parts.push(describe::describe_all(&self.face.effects));
            }
            None => {}
        }
        parts.extend(self.notes.iter().cloned());
        parts.join("; ")
    }

    /// Ends the resolution, using up the item that set it off.
    fn finish(&mut self, table: &mut impl Table, commands: &mut Vec<Command>) {
        let used = self.using.take().filter(|_| !self.cancelled);
        if let Some((serial, member)) = used.zip(self.member())
            && let Some(holder) = table.holder(member)
        {
            match holder.inventory.get(serial).map(|item: &Item| item.use_) {
                Some(ItemUse::OnDemand) => {
                    if let Some(item) = holder.inventory.remove(serial, holder.stats) {
                        let kind = CommandKind::Discard(item.id);
                        commands.push(Command { member, kind });
                    }
                }
                Some(ItemUse::Reusable) => holder.inventory.mark_used(serial),
                _ => {}
            }
        }
        self.members.clear();
        self.effects.clear();
        self.step = Step::Done;
    }
}
