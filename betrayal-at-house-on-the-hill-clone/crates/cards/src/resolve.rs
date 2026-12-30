//! Carrying a face out, a step at a time, asking for whatever the players must decide.

use std::collections::VecDeque;

use data::{
    Area, CardKind, Condition, DamageKind, Destination, Effect, Fixture, ItemUse, LinkKind, LinkTo,
    Other, Outcome, Pulled, RaiseTarget, RollAid, RollAidDice, RollKind, StackKind, Stat, Test,
};
use stats::{Stats, damaged, kind_of};

use crate::inventory::{AidOffer, MOST_DICE};
use crate::{Face, Inventory, Item, describe, dice};

/// One of those a card can act on.
pub struct Holder<'a> {
    pub stats: &'a mut Stats,
    pub inventory: &'a mut Inventory,
    /// Whether a stat that runs out kills. Before the haunt, "no trait can go below its
    /// lowest number" and nobody dies. It also says that the haunt has started.
    pub lethal: bool,
    /// What a haunt shields them from.
    pub guard: Guard,
}

/// What a haunt shields an explorer from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Guard {
    pub no_physical: bool,
    pub no_mental: bool,
    /// Nothing takes a trait to the skull.
    pub floor: bool,
    /// All damage is halved, rounded up.
    pub halved: bool,
    /// Items cannot be stolen from them.
    pub keeps_items: bool,
    /// Physical damage to them is mental damage instead.
    pub physical_as_mental: bool,
}

impl Guard {
    pub fn blocks(self, kind: DamageKind) -> bool {
        match kind {
            DamageKind::Physical => self.no_physical,
            DamageKind::Mental => self.no_mental,
        }
    }
}

impl Holder<'_> {
    /// Moves a stat up or down its track. Down, it stops at the lowest value unless the
    /// holder can die.
    pub fn shift(&mut self, stat: Stat, delta: i32) {
        let track = self.stats.get_mut(stat);
        if (self.lethal && !self.guard.floor) || delta >= 0 {
            track.adjust(delta);
        } else {
            track.adjust_alive(delta);
        }
    }
}

/// Where the characters are kept, by number. Everything but [`Table::holder`] says how the
/// characters stand to each other, which effects that reach others need; the defaults say
/// nothing is known, and those effects do nothing.
pub trait Table {
    fn holder(&mut self, member: usize) -> Option<Holder<'_>>;

    /// How many seats there are.
    fn len(&self) -> usize {
        0
    }

    /// The floor a room that the player puts in the house goes on, or nothing if the
    /// game should put it where it fits.
    fn placing_area(&self, _member: usize, _placing: &Placing) -> Option<Area> {
        None
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// What the explorer is called.
    fn label(&self, member: usize) -> String {
        format!("Explorer {}", member + 1)
    }

    /// The other living explorers in the same room.
    fn here(&self, _member: usize) -> Vec<usize> {
        Vec::new()
    }

    /// The nearest other living explorer, by rooms to walk.
    fn nearest(&self, _member: usize) -> Option<usize> {
        None
    }

    /// The next living explorer to the left, and to the right, at the table.
    fn left_of(&self, _member: usize) -> Option<usize> {
        None
    }

    fn right_of(&self, _member: usize) -> Option<usize> {
        None
    }

    /// The next living explorer to the left who holds an item card (not an omen).
    fn next_left_with_item(&self, _member: usize) -> Option<usize> {
        None
    }

    /// Every living explorer.
    fn everyone(&self) -> Vec<usize> {
        Vec::new()
    }

    /// The id of the room the explorer is in.
    fn room_id(&self, _member: usize) -> Option<String> {
        None
    }

    /// The symbol on the room the explorer is in.
    fn room_symbol(&self, _member: usize) -> Option<CardKind> {
        None
    }

    /// Whether the room has been found.
    fn room_found(&self, _room: &str) -> bool {
        false
    }

    /// How many omens have been revealed.
    fn omens_revealed(&self) -> u32 {
        0
    }

    /// The floor the explorer is on.
    fn area_of(&self, _member: usize) -> Option<Area> {
        None
    }

    /// What the tokens in the member's room do to the dice of their rolls.
    fn dice_mods(&self, _member: usize) -> Vec<DiceMod> {
        Vec::new()
    }
}

/// What a token in a room does to the dice of the rolls of one who is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiceMod {
    pub kinds: Vec<RollKind>,
    pub dice: i32,
}

/// Something the players pick on the map.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Target {
    /// A placed room to move to, on this board or else the member's own. With `optional`
    /// it can be given up on.
    Room { area: Option<Area>, optional: bool },
    /// A placed room on any floor.
    AnyRoom,
    /// A place on this board for a room that has been drawn, to fall into.
    NewRoom(Area),
    /// A blocked doorway to open.
    Doorway,
    /// A place on one of these boards for the room being used to move to.
    Spot(Vec<Area>),
    /// The room that the other end of a link goes in, for the player who made the first.
    Link { kind: LinkKind, to: LinkTo },
    /// One of these rooms (by id) that is in the house, to go to.
    OneOf(Vec<String>),
    /// The room of another explorer who is not revealed as the traitor, to go to.
    Explorer,
    /// A room next to the mover's, through a door: the acting explorer's own, or this one's.
    Adjacent { who: Option<usize> },
}

/// Which room a card has the player put in the house.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Placing {
    /// The room with this id, taken out of the stack.
    Named(String),
    /// The next room drawn for this floor, or for the member's own.
    Until(Option<Area>),
}

/// What the resolution is waiting for.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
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
    /// One of several things, each with a label to put on its button. This asks about
    /// options, explorers, items, aids to a roll and numbers.
    Choose {
        prompt: String,
        options: Vec<String>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Answer {
    Accept,
    Decline,
    Stat(Stat),
    Roll,
    /// The place of one of the options of a [`Step::Choose`].
    Option(usize),
    /// The share of the first stat.
    Split(u32),
    /// The target was picked and dealt with.
    Targeted,
    /// The target will not be picked.
    Cancel,
    /// There is nothing to pick, so what was to be done with it is skipped.
    Nowhere,
    /// The traitor chooses not to be affected, after reading the card but before any roll.
    Ignore,
}

/// What a stack operation does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum StackOp {
    Peek,
    Arrange,
    Search,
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
    /// The explorer must attack someone near, if they can.
    MustAttack,
    PullCloser(Pulled),
    /// Put this room in the house, searching the stack for it, and move there.
    PlaceRoom(String),
    /// Draw tiles until one is for the floor (the explorer's own if `None`), place it and
    /// move there.
    DrawRoomUntil(Option<Area>),
    PlaceNextRoom,
    CrossLink(LinkKind),
    Stack {
        op: StackOp,
        stack: StackKind,
        count: u32,
    },
    /// An item card goes back on the stack, shuffled in.
    ReturnToDeck(String),
    /// An item is left in the room with this id.
    DropItem {
        item: String,
        room: String,
    },
    PlaceToken(String),
    RemoveToken(String),
    UseToken(String),
    /// Everyone with this stat in the room or an adjacent one rolls it.
    AreaRoll {
        stat: Stat,
        adjacent: bool,
        outcomes: Vec<Outcome>,
    },
    /// A scripted effect the game looks up by id.
    Script(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Whom it is for.
    pub member: usize,
    pub kind: CommandKind,
}

/// The last roll of a check.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Rolled {
    pub member: usize,
    pub faces: Vec<u8>,
    /// The row of the chart it came to.
    pub outcome: Option<usize>,
}

/// What a throw of the dice is for.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
enum Purpose {
    /// The face's own chart.
    Chart,
    /// A chart inside an effect.
    Nested(Vec<Outcome>),
    /// One of the rolls of `roll_each_trait`.
    Each,
    /// Defending against an attack of this strength.
    Defend { strength: u32, stat: Stat },
    /// A roll against the number of omens revealed.
    Branch {
        then: Vec<Effect>,
        else_: Vec<Effect>,
    },
    /// A total to write down.
    Store,
    /// Dice of damage, which are what is dealt.
    Damage { kind: DamageKind },
}

/// The state of `roll_each_trait`.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
struct Each {
    remaining: VecDeque<Stat>,
    at_least: u32,
    fail: Vec<Effect>,
    all_pass: Vec<Effect>,
    passed: bool,
}

/// What to do with the answer to a [`Step::Choose`].
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
enum Then {
    /// Before a roll: use one of these, write-down number or roll.
    PreRoll {
        offers: Vec<AidOffer>,
        stored: bool,
    },
    /// After a roll: use one of these or keep it.
    PostRoll(Vec<AidOffer>),
    /// A number from 0 to 8 for a roll.
    Call,
    Either(Vec<Vec<Effect>>),
    LowerOther(Vec<Stat>),
    Raise {
        members: Vec<usize>,
        stats: Vec<Stat>,
        max: Option<u32>,
    },
    /// Which of these explorers is moved into an adjacent room.
    MoveOther(Vec<usize>),
    ReturnItem(Vec<u32>),
    Give {
        serials: Vec<u32>,
        to: usize,
    },
    Victim(Vec<usize>),
    Steal {
        victim: usize,
        serials: Vec<u32>,
    },
    DropItem {
        serials: Vec<u32>,
        room: String,
    },
    /// Mental damage of this amount, as it is or as physical (the Skull).
    Skull(u32),
}

/// One thing still to do, to one member.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
struct Todo {
    who: usize,
    job: Job,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
enum Job {
    Do(Effect),
    /// The next roll of `roll_each_trait`, or its end.
    Each,
}

/// One face being carried out for one or more members in turn.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Resolution {
    face: Face,
    /// The one being resolved for is at the front.
    members: VecDeque<usize>,
    step: Step,
    /// Still to happen.
    effects: VecDeque<Todo>,
    /// Who the effect being carried out is for: the member at the front, or someone else
    /// that an effect reaches.
    acting: usize,
    /// The stat being checked.
    stat: Option<Stat>,
    rolled: Option<Rolled>,
    purpose: Purpose,
    each: Option<Each>,
    then: Option<Then>,
    /// More dice, and more on the result, from aids used before the roll.
    dice_bonus: u32,
    result_bonus: u32,
    /// The number the dice are to show, written down or called.
    forced: Option<u32>,
    /// The number the attacker's dice are to show, when a defence is rolled.
    #[serde(default)]
    forced_attack: Option<u32>,
    /// The faces the attack of the last defence rolled, to be shown beside the defender's.
    #[serde(default)]
    attack_faces: Option<Vec<u8>>,
    /// The dice last thrown, and how many throws there have been.
    thrown: (u32, Vec<u8>),
    /// The held item being used.
    using: Option<u32>,
    /// What happened that the chart does not say.
    notes: Vec<String>,
    /// The ids of the rooms on top of the room stack that the card showed, to be shown.
    #[serde(default)]
    peeked_rooms: Vec<String>,
    /// What came of it for each member already done with, when it reached several.
    log: Vec<(usize, String)>,
    /// Whether it reached more than one member.
    shared: bool,
    cancelled: bool,
    /// The item being used has already been thrown away.
    spent: bool,
    /// The dice of the present roll when no stat sets them.
    base_dice: u32,
    /// Whether an attack made on the card's behalf has hurt the one it was made on.
    attack_hurt: bool,
    /// The room being put in the house by the target step, when it is.
    placing: Option<Placing>,
}

/// The faces of dice that add up to `total`, as few dice as that takes.
fn faces_for(total: u32) -> Vec<u8> {
    let mut faces = vec![dice::MOST; (total / 2) as usize];
    if total % 2 == 1 {
        faces.push(1);
    }
    faces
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
            acting: members.front().copied().unwrap_or(0),
            members,
            step: Step::Done,
            effects: VecDeque::new(),
            stat: None,
            rolled: None,
            purpose: Purpose::Chart,
            each: None,
            then: None,
            dice_bonus: 0,
            result_bonus: 0,
            forced: None,
            forced_attack: None,
            attack_faces: None,
            thrown: (0, Vec::new()),
            using: None,
            notes: Vec::new(),
            peeked_rooms: Vec::new(),
            log: Vec::new(),
            cancelled: false,
            spent: false,
            base_dice: 0,
            attack_hurt: false,
            placing: None,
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
        Self::use_item_as(member, serial, false, table, rng)
    }

    /// Makes the check a weapon asks for before it is used, which is not using it as an
    /// item: it need not be one that can be used on demand.
    pub fn check_item(
        member: usize,
        serial: u32,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
    ) -> Option<(Self, Vec<Command>)> {
        Self::use_item_as(member, serial, true, table, rng)
    }

    fn use_item_as(
        member: usize,
        serial: u32,
        whatever_it_is: bool,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
    ) -> Option<(Self, Vec<Command>)> {
        let holder = table.holder(member)?;
        let lethal = holder.lethal;
        let item = holder
            .inventory
            .get(serial)
            .filter(|item| whatever_it_is || item.can_use_now(lethal))?;
        let face = Face::using(item);
        let (mut this, mut commands) = Self::new(face, [], table, rng);
        this.members.push_back(member);
        this.acting = member;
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

    /// Whom the effect now being carried out is for, which is not always the one the card
    /// is being resolved for.
    pub fn acting(&self) -> usize {
        self.acting
    }

    pub fn rolled(&self) -> Option<&Rolled> {
        self.rolled.as_ref()
    }

    /// The dice last thrown, numbered so that a new throw can be told from the last.
    pub fn thrown(&self) -> (u32, &[u8]) {
        (self.thrown.0, &self.thrown.1)
    }

    /// How many dice the attack rolls, while a defence against it is waited for.
    pub fn defending_against(&self) -> Option<u32> {
        match self.purpose {
            Purpose::Defend { strength, .. } => Some(strength),
            _ => None,
        }
    }

    /// The dice the attack rolled in the defence just thrown, if it was one, once.
    pub fn take_attack_faces(&mut self) -> Option<Vec<u8>> {
        self.attack_faces.take()
    }

    /// Whether the card's attack hurt its target, for what the card does after it.
    pub fn attack_hurt(&self) -> bool {
        self.attack_hurt
    }

    /// The room that the player is putting in the house, when the card has them pick where.
    pub fn placing(&self) -> Option<&Placing> {
        self.placing.as_ref()
    }

    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Adds something that happened, for the card to say.
    pub fn note(&mut self, note: String) {
        self.notes.push(note);
    }

    /// Says that the card showed the room with this id on top of the room stack.
    pub fn peek_room(&mut self, id: String) {
        self.peeked_rooms.push(id);
    }

    /// The rooms on top of the room stack that the card showed, the top one first.
    pub fn peeked_rooms(&self) -> &[String] {
        &self.peeked_rooms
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
        if self.member().is_none() {
            return commands;
        }
        match (self.step.clone(), answer) {
            (Step::Offer, Answer::Accept) => self.begin(table, rng, &mut commands),
            (Step::Offer, Answer::Decline) => self.finish(table, &mut commands),
            (Step::ChooseStat(options), Answer::Stat(stat)) if options.contains(&stat) => {
                self.ask_to_roll(Some(stat), table);
            }
            (Step::Roll { dice, .. }, Answer::Roll) => {
                self.throw(dice, rng);
                self.after_throw(table, rng, &mut commands);
            }
            (Step::Choose { options, .. }, Answer::Option(chosen)) if chosen < options.len() => {
                self.chosen(chosen, table, rng, &mut commands);
            }
            (Step::PickStat { options, amount }, Answer::Stat(stat)) if options.contains(&stat) => {
                if let Some(mut holder) = table.holder(self.acting) {
                    holder.shift(stat, amount);
                }
                self.run(table, rng, &mut commands);
            }
            (Step::Split { amount, stats, .. }, Answer::Split(first)) if first <= amount => {
                if let Some(mut holder) = table.holder(self.acting) {
                    holder.guard.floor |= self.face.spares;
                    for (stat, share) in stats.into_iter().zip([first, amount - first]) {
                        holder.shift(stat, -(share as i32));
                    }
                }
                self.run(table, rng, &mut commands);
            }
            (Step::Target(_), Answer::Targeted) => self.run(table, rng, &mut commands),
            // No room left to draw: one that is in play will do.
            (Step::Target(Target::NewRoom(_)), Answer::Nowhere)
                if matches!(self.placing, Some(Placing::Named(_))) =>
            {
                self.notes.push("Nowhere to put it".to_owned());
                self.placing = None;
                self.run(table, rng, &mut commands);
            }
            (Step::Target(Target::NewRoom(area)), Answer::Nowhere) => {
                self.placing = None;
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
            (step, Answer::Ignore) if self.thrown.0 == 0 && step != Step::Done => {
                self.cancelled = true;
                self.effects.clear();
                self.finish(table, &mut commands);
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
        self.acting = member;
        self.effects.clear();
        self.stat = None;
        match self.face.check[..] {
            [] if self.face.roll.is_none() => {
                let gained = self.face.item.as_ref().map(|item| item.on_gain.clone());
                let all = gained
                    .into_iter()
                    .flatten()
                    .chain(self.face.effects.clone());
                self.effects = all
                    .map(|effect| Todo {
                        who: member,
                        job: Job::Do(effect),
                    })
                    .collect();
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
        if let Some(condition) = &self.face.condition
            && self.face.outcomes.is_empty()
        {
            let kind = CommandKind::AddCondition(condition.clone());
            commands.push(Command { member, kind });
        }
        if let Some(item) = &self.face.item
            && let Some(holder) = table.holder(member)
        {
            holder.inventory.add(item.clone(), holder.stats);
        }
    }

    /// What kinds of roll the present one is.
    fn kinds(&self) -> Vec<RollKind> {
        let mut kinds = Vec::new();
        if matches!(self.purpose, Purpose::Damage { .. }) {
            return kinds;
        }
        if self.stat.is_some() {
            kinds.push(RollKind::Trait);
        }
        if matches!(self.purpose, Purpose::Defend { .. }) {
            kinds.push(RollKind::Combat);
        }
        if self.face.banner == crate::Banner::Event {
            kinds.push(RollKind::Event);
        }
        kinds
    }

    /// How many dice the present roll is, counting everything that adds to or takes from
    /// them. `base` is the number rolled when no stat is.
    fn dice_now(&self, base: u32, table: &mut impl Table) -> u32 {
        let member = self.acting;
        let kinds = self.kinds();
        let kind = if kinds.contains(&RollKind::Event) {
            RollKind::Event
        } else {
            RollKind::Trait
        };
        let room = table.room_id(member);
        let modifier: i32 = self
            .face
            .dice_modifiers
            .iter()
            .filter(|(id, _)| room.as_deref() == Some(id.as_str()))
            .map(|(_, dice)| dice)
            .sum();
        let holder = table.holder(member);
        let (value, extra) = match (self.stat, holder) {
            (Some(stat), Some(holder)) => (
                holder.stats.get(stat).value().unwrap_or(0),
                holder.inventory.extra_dice(stat, kind),
            ),
            _ => (base, 0),
        };
        let tokens: i32 = table
            .dice_mods(member)
            .iter()
            .filter(|each| each.kinds.iter().any(|wanted| kinds.contains(wanted)))
            .map(|each| each.dice)
            .sum();
        let change = modifier + tokens + extra as i32 + self.dice_bonus as i32;
        crate::dice::Pool::new(value).with(change).dice()
    }

    fn ask_to_roll(&mut self, stat: Option<Stat>, table: &mut impl Table) {
        self.stat = stat;
        self.purpose = Purpose::Chart;
        let base = self.face.roll.unwrap_or(0);
        self.offer_roll(base, table);
    }

    /// Asks for the roll, after offering what can be used before it.
    fn offer_roll(&mut self, base: u32, table: &mut impl Table) {
        self.dice_bonus = 0;
        self.result_bonus = 0;
        self.forced = None;
        self.forced_attack = None;
        self.attack_faces = None;
        self.base_dice = base;
        self.reoffer(table);
    }

    /// The step before a roll: the aids that can be used first, or else the roll itself.
    fn reoffer(&mut self, table: &mut impl Table) {
        let dice = self.dice_now(self.base_dice, table);
        let kinds = self.kinds();
        let member = self.acting;
        let (offers, stored) = match table.holder(member).filter(|_| !self.face.aidless) {
            Some(holder) => (
                holder.inventory.aids(&kinds, true),
                holder.inventory.stored().filter(|_| self.forced.is_none()),
            ),
            None => (Vec::new(), None),
        };
        if offers.is_empty() && stored.is_none() {
            self.step = Step::Roll {
                stat: self.stat,
                dice,
            };
            return;
        }
        let mut options: Vec<String> = offers.iter().map(AidOffer::label).collect();
        if let Some(total) = stored {
            options.push(format!("Use the number you wrote down ({total})"));
        }
        options.push(format!("Roll {dice} dice"));
        self.step = Step::Choose {
            prompt: "Use something before you roll?".to_owned(),
            options,
        };
        self.then = Some(Then::PreRoll {
            offers,
            stored: stored.is_some(),
        });
    }

    fn throw(&mut self, count: u32, rng: &mut fastrand::Rng) {
        let faces = match self.forced.take() {
            Some(total) => dice::forced(count, total),
            None => dice::roll(count, rng),
        };
        self.set_faces(faces);
    }

    /// Makes the roll that is waited for come to these totals instead of being thrown: the
    /// first is the number the dice show, and the second, for a defence, the attacker's.
    /// Nothing happens unless a roll is waited for.
    pub fn force(&mut self, totals: &[u32]) {
        if matches!(self.step, Step::Roll { .. }) {
            self.forced = totals.first().copied().filter(|&total| total != u32::MAX);
            self.forced_attack = totals.get(1).copied().filter(|&total| total != u32::MAX);
        }
    }

    fn set_faces(&mut self, faces: Vec<u8>) {
        self.thrown = (self.thrown.0 + 1, faces);
        self.refresh_rolled();
    }

    /// The total of the roll, counting what was added to the result.
    fn total(&self) -> u32 {
        dice::total(&self.thrown.1) + self.result_bonus
    }

    fn refresh_rolled(&mut self) {
        let total = self.total();
        let outcomes = match &self.purpose {
            Purpose::Chart => &self.face.outcomes,
            Purpose::Nested(outcomes) => outcomes,
            _ => &Vec::new(),
        };
        let outcome = outcomes.iter().position(|row| total >= row.at_least);
        self.rolled = Some(Rolled {
            member: self.acting,
            faces: self.thrown.1.clone(),
            outcome,
        });
    }

    /// After dice are thrown: offers what can be used on the result, or goes on.
    fn after_throw(
        &mut self,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
        commands: &mut Vec<Command>,
    ) {
        let kinds = self.kinds();
        let offers = table
            .holder(self.acting)
            .map(|holder| holder.inventory.aids(&kinds, false))
            .unwrap_or_default();
        if offers.is_empty() {
            self.apply_outcome(table, rng, commands);
            return;
        }
        let mut options: Vec<String> = offers.iter().map(AidOffer::label).collect();
        options.push("Keep the roll".to_owned());
        self.step = Step::Choose {
            prompt: "Use something on the roll?".to_owned(),
            options,
        };
        self.then = Some(Then::PostRoll(offers));
    }

    /// Takes the choice made at a [`Step::Choose`].
    fn chosen(
        &mut self,
        chosen: usize,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
        commands: &mut Vec<Command>,
    ) {
        let member = self.acting;
        let Some(then) = self.then.take() else {
            return;
        };
        match then {
            Then::PreRoll { offers, stored } => {
                if let Some(offer) = offers.get(chosen) {
                    self.use_aid(offer.clone(), table, commands);
                    self.reoffer(table);
                } else if stored && chosen == offers.len() {
                    let total = table
                        .holder(member)
                        .and_then(|holder| holder.inventory.take_stored());
                    self.forced = total;
                    self.reoffer(table);
                } else {
                    let dice = self.dice_now(self.base_dice, table);
                    self.step = Step::Roll {
                        stat: self.stat,
                        dice,
                    };
                }
            }
            Then::PostRoll(offers) => match offers.get(chosen) {
                None => self.apply_outcome(table, rng, commands),
                Some(offer) => {
                    self.use_aid(offer.clone(), table, commands);
                    match &offer.aid {
                        RollAid::Reroll { dice, .. } => {
                            let mut faces = self.thrown.1.clone();
                            let rerolled: Vec<usize> = match dice {
                                RollAidDice::One => faces
                                    .iter()
                                    .enumerate()
                                    .min_by_key(|&(_, &face)| face)
                                    .map(|(place, _)| place)
                                    .into_iter()
                                    .collect(),
                                RollAidDice::Any => faces
                                    .iter()
                                    .enumerate()
                                    .filter(|&(_, &face)| face == 0)
                                    .map(|(place, _)| place)
                                    .collect(),
                            };
                            for place in rerolled {
                                if let Some(face) = faces.get_mut(place) {
                                    *face = rng.u8(0..=dice::MOST);
                                }
                            }
                            self.set_faces(faces);
                            self.after_throw(table, rng, commands);
                        }
                        RollAid::CallNumber { .. } => {
                            self.step = Step::Choose {
                                prompt: "Call a number".to_owned(),
                                options: (0..=MOST_DICE).map(|n| n.to_string()).collect(),
                            };
                            self.then = Some(Then::Call);
                        }
                        _ => self.after_throw(table, rng, commands),
                    }
                }
            },
            Then::Call => {
                self.result_bonus = 0;
                self.set_faces(faces_for(chosen as u32));
                self.apply_outcome(table, rng, commands);
            }
            Then::Either(branches) => {
                if let Some(effects) = branches.into_iter().nth(chosen) {
                    self.push_effects(member, effects);
                }
                self.run(table, rng, commands);
            }
            Then::LowerOther(stats) => {
                if let (Some(stat), Some(holder)) =
                    (stats.get(chosen).copied(), table.holder(member))
                {
                    holder.stats.get_mut(stat).to_lowest();
                }
                self.run(table, rng, commands);
            }
            Then::Raise {
                members,
                stats,
                max,
            } => {
                if let Some(&target) = members.get(chosen) {
                    self.raise(target, &stats, max, table);
                }
                self.run(table, rng, commands);
            }
            Then::MoveOther(members) => match members.get(chosen) {
                Some(&mover) => {
                    self.step = Step::Target(Target::Adjacent { who: Some(mover) });
                }
                None => self.run(table, rng, commands),
            },
            Then::ReturnItem(serials) => {
                if let (Some(&serial), Some(holder)) = (serials.get(chosen), table.holder(member))
                    && let Some(item) = holder.inventory.remove(serial, holder.stats)
                {
                    self.notes.push(format!("Put back: {}", item.name));
                    commands.push(Command {
                        member,
                        kind: CommandKind::ReturnToDeck(item.id),
                    });
                }
                self.run(table, rng, commands);
            }
            Then::Give { serials, to } => {
                if let Some(&serial) = serials.get(chosen) {
                    self.transfer(member, to, serial, table);
                }
                self.run(table, rng, commands);
            }
            Then::Victim(victims) => {
                if let Some(&victim) = victims.get(chosen) {
                    let items: Vec<(u32, String)> = table
                        .holder(victim)
                        .map(|holder| {
                            holder
                                .inventory
                                .items()
                                .iter()
                                .filter(|item| item.stealable)
                                .map(|item| (item.serial(), item.name.clone()))
                                .collect()
                        })
                        .unwrap_or_default();
                    self.step = Step::Choose {
                        prompt: format!("Take which of {}'s items?", table.label(victim)),
                        options: items.iter().map(|(_, name)| name.clone()).collect(),
                    };
                    self.then = Some(Then::Steal {
                        victim,
                        serials: items.into_iter().map(|(serial, _)| serial).collect(),
                    });
                } else {
                    self.run(table, rng, commands);
                }
            }
            Then::Steal { victim, serials } => {
                if let Some(&serial) = serials.get(chosen) {
                    let penalty = table
                        .holder(victim)
                        .and_then(|holder| holder.inventory.get(serial))
                        .map(|item| item.steal_penalty.clone())
                        .unwrap_or_default();
                    self.transfer(victim, member, serial, table);
                    self.push_effects(victim, penalty);
                }
                self.run(table, rng, commands);
            }
            Then::DropItem { serials, room } => {
                if let (Some(&serial), Some(holder)) = (serials.get(chosen), table.holder(member))
                    && let Some(item) = holder.inventory.lose(serial, holder.stats)
                {
                    self.notes.push(format!("Dropped: {}", item.name));
                    commands.push(Command {
                        member,
                        kind: CommandKind::DropItem {
                            item: item.id,
                            room,
                        },
                    });
                }
                self.run(table, rng, commands);
            }
            Then::Skull(amount) => {
                let kind = if chosen == 0 {
                    DamageKind::Mental
                } else {
                    DamageKind::Physical
                };
                if !self.deal(kind, amount, table, false) {
                    self.run(table, rng, commands);
                }
            }
        }
    }

    /// Uses up an aid: what it costs, its once a turn, its discard.
    fn use_aid(&mut self, offer: AidOffer, table: &mut impl Table, commands: &mut Vec<Command>) {
        let member = self.acting;
        let discard = table
            .holder(member)
            .map(|holder| holder.inventory.use_aid(offer.serial, offer.index))
            .unwrap_or(false);
        match &offer.aid {
            RollAid::AddToResult { amount, .. } => self.result_bonus += amount,
            RollAid::AddDice { count, cost, .. } => {
                self.dice_bonus += count;
                for effect in cost {
                    match effect {
                        Effect::Gain { stat, amount } => {
                            if let Some(mut holder) = table.holder(member) {
                                holder.shift(*stat, *amount as i32);
                            }
                        }
                        Effect::Lose { stat, amount } => {
                            if let Some(mut holder) = table.holder(member) {
                                holder.shift(*stat, -(*amount as i32));
                            }
                        }
                        _ => tracing::warn!(?effect, "a roll aid cost that is not a stat change"),
                    }
                }
            }
            RollAid::CallNumber { .. } | RollAid::Reroll { .. } => {}
        }
        self.notes.push(format!("Used {}", offer.name));
        if discard
            && let Some(holder) = table.holder(member)
            && let Some(item) = holder.inventory.remove(offer.serial, holder.stats)
        {
            if self.using == Some(offer.serial) {
                self.spent = true;
            }
            commands.push(Command {
                member,
                kind: CommandKind::Discard(item.id),
            });
        }
    }

    /// Moves an item from one explorer to another.
    fn transfer(&mut self, from: usize, to: usize, serial: u32, table: &mut impl Table) {
        let item = table
            .holder(from)
            .and_then(|holder| holder.inventory.remove(serial, holder.stats));
        if let Some(item) = item {
            self.notes.push(format!(
                "{} goes from {} to {}",
                item.name,
                table.label(from),
                table.label(to)
            ));
            if let Some(holder) = table.holder(to) {
                holder.inventory.add(item, holder.stats);
            }
        }
    }

    /// Reads the roll that was thrown for what it was for.
    fn apply_outcome(
        &mut self,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
        commands: &mut Vec<Command>,
    ) {
        let member = self.acting;
        let total = self.total();
        match std::mem::replace(&mut self.purpose, Purpose::Chart) {
            Purpose::Chart => {
                let row = self.rolled.as_ref().and_then(|rolled| rolled.outcome);
                let row = row.and_then(|row| self.face.outcomes.get(row));
                let effects = row.map(|row| row.effects.clone()).unwrap_or_default();
                self.effects.clear();
                self.push_effects(member, effects);
            }
            Purpose::Nested(outcomes) => {
                let row = outcomes.iter().find(|row| total >= row.at_least);
                let effects = row.map(|row| row.effects.clone()).unwrap_or_default();
                self.push_effects(member, effects);
            }
            Purpose::Each => {
                if let Some(each) = &mut self.each {
                    let mut jobs: Vec<Job> = Vec::new();
                    if total < each.at_least {
                        each.passed = false;
                        jobs.extend(each.fail.iter().cloned().map(Job::Do));
                    }
                    jobs.push(Job::Each);
                    for job in jobs.into_iter().rev() {
                        self.effects.push_front(Todo { who: member, job });
                    }
                }
            }
            Purpose::Defend { strength, stat } => {
                let attack = match self.forced_attack.take() {
                    Some(total) => dice::forced(strength, total),
                    None => dice::roll(strength, rng),
                };
                let attack_total = dice::total(&attack);
                self.attack_faces = Some(attack);
                self.notes.push(format!(
                    "The attack rolled {attack_total}; {} rolled {total}",
                    table.label(member)
                ));
                if attack_total > total {
                    self.attack_hurt = true;
                    let kind = kind_of(stat);
                    let effect = Effect::Damage {
                        kind,
                        amount: Some(attack_total - total),
                        dice: None,
                    };
                    self.push_effects(member, vec![effect]);
                }
            }
            Purpose::Branch { then, else_ } => {
                let omens = table.omens_revealed();
                let effects = if total >= omens { then } else { else_ };
                self.notes
                    .push(format!("Rolled {total} against {omens} omens"));
                self.push_effects(member, effects);
            }
            Purpose::Damage { kind } => {
                self.notes.push(format!("Rolled {total} of damage"));
                let effect = Effect::Damage {
                    kind,
                    amount: Some(total),
                    dice: None,
                };
                self.push_effects(member, vec![effect]);
            }
            Purpose::Store => {
                if let Some(holder) = table.holder(member) {
                    holder.inventory.store(total);
                }
                self.notes
                    .push(format!("You write down {total} to use on a later roll"));
            }
        }
        self.run(table, rng, commands);
    }

    /// Puts effects for `who` ahead of whatever else is to be done.
    fn push_effects(&mut self, who: usize, effects: Vec<Effect>) {
        for effect in effects.into_iter().rev() {
            self.effects.push_front(Todo {
                who,
                job: Job::Do(effect),
            });
        }
    }

    /// Raises stats of `target` that are below where they started, by at most `max`
    /// steps in all, the most hurt first.
    fn raise(&mut self, target: usize, stats: &[Stat], max: Option<u32>, table: &mut impl Table) {
        let Some(holder) = table.holder(target) else {
            return;
        };
        let mut left = max.unwrap_or(u32::MAX);
        while left > 0 {
            let worst = stats
                .iter()
                .copied()
                .max_by_key(|&stat| holder.stats.get(stat).hurt());
            match worst {
                Some(stat) if holder.stats.get(stat).hurt() > 0 => {
                    holder.stats.get_mut(stat).adjust(1);
                    left -= 1;
                }
                _ => break,
            }
        }
    }

    /// Takes damage: the card's armor off it, and the Skull's choice of kind. Returns whether
    /// there is something to wait for.
    fn deal(
        &mut self,
        kind: DamageKind,
        amount: u32,
        table: &mut impl Table,
        offer_skull: bool,
    ) -> bool {
        let member = self.acting;
        let Some(holder) = table.holder(member) else {
            return false;
        };
        let kind = if holder.guard.physical_as_mental {
            DamageKind::Mental
        } else {
            kind
        };
        let skull = kind == DamageKind::Mental
            && !holder.guard.physical_as_mental
            && holder.inventory.mental_as_physical();
        if skull && offer_skull {
            self.step = Step::Choose {
                prompt: format!("Take {amount} points of mental damage how?"),
                options: vec![
                    "Take it as mental damage".to_owned(),
                    "Take it as physical damage (Skull)".to_owned(),
                ],
            };
            self.then = Some(Then::Skull(amount));
            return true;
        }
        if holder.guard.blocks(kind) {
            self.notes.push("Nothing can hurt them that way".to_owned());
            return false;
        }
        let card = self.face.icon.as_deref();
        if card.is_some_and(|card| holder.inventory.immune_in(card)) {
            self.notes.push("It does not touch them".to_owned());
            return false;
        }
        let mut reduced = amount.saturating_sub(holder.inventory.damage_reduction(kind));
        if reduced < amount {
            self.notes
                .push(format!("Armor takes {} off the damage", amount - reduced));
        }
        if holder.guard.halved && reduced > 1 {
            reduced = reduced.div_ceil(2);
            self.notes
                .push(format!("Only {reduced} of the damage tells"));
        }
        if reduced > 0 {
            self.step = Step::Split {
                kind,
                amount: reduced,
                stats: damaged(kind),
            };
            return true;
        }
        false
    }

    /// The explorers an `Other` means, for `member`.
    fn others(table: &impl Table, member: usize, who: Other) -> Vec<usize> {
        match who {
            Other::Nearest => table.nearest(member).into_iter().collect(),
            Other::LeftOf => table.left_of(member).into_iter().collect(),
            Other::RightOf => table.right_of(member).into_iter().collect(),
            Other::NextLeftWithItem => table.next_left_with_item(member).into_iter().collect(),
            Other::Everyone => table.everyone(),
            Other::OthersHere => table.here(member),
        }
    }

    /// Whether a test holds for `member`. `None` if it needs a roll first.
    fn test(&self, test: &Test, member: usize, table: &mut impl Table) -> Option<bool> {
        Some(match test {
            Test::RoomSymbol { symbol } => table.room_symbol(member) == Some(*symbol),
            Test::RoomInHouse { room } => table.room_found(room),
            Test::HoldsItem { item } => table
                .holder(member)
                .is_some_and(|holder| holder.inventory.holds(item)),
            Test::AnyoneHolds { item } => (0..table.len().max(self.acting + 1)).any(|other| {
                table
                    .holder(other)
                    .is_some_and(|holder| holder.inventory.holds(item))
            }),
            Test::InRooms { rooms } => table.room_id(member).is_some_and(|id| rooms.contains(&id)),
            Test::HasCompanion => table
                .holder(member)
                .is_some_and(|holder| holder.inventory.has_companion()),
            Test::HauntStarted => table.holder(member).is_some_and(|holder| holder.lethal),
            Test::RollBeatsOmens { .. } => return None,
        })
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
            let front_dead = table
                .holder(member)
                .is_none_or(|holder| holder.stats.is_dead());
            let Some(todo) = self.effects.pop_front().filter(|_| !front_dead) else {
                break;
            };
            let who = todo.who;
            self.acting = who;
            if table
                .holder(who)
                .is_none_or(|holder| holder.stats.is_dead())
            {
                continue;
            }
            let effect = match todo.job {
                Job::Do(effect) => effect,
                Job::Each => {
                    let next = self
                        .each
                        .as_mut()
                        .and_then(|each| each.remaining.pop_front());
                    match next {
                        Some(stat) => {
                            self.stat = Some(stat);
                            self.purpose = Purpose::Each;
                            self.offer_roll(0, table);
                            return;
                        }
                        None => {
                            if let Some(each) = self.each.take()
                                && each.passed
                            {
                                self.push_effects(who, each.all_pass);
                            }
                            continue;
                        }
                    }
                }
            };
            if self.effect(effect, who, table, rng, commands) {
                return;
            }
        }
        self.effects.clear();
        self.acting = member;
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

    /// Carries out one effect for `who`. Returns whether the resolution has to wait now.
    /// Has the player pick where a room goes, if the table can say which floor it is for;
    /// otherwise the game puts it where it fits. Whether the effect stops for the pick.
    fn place_by_player(
        &mut self,
        placing: Placing,
        who: usize,
        table: &mut impl Table,
        commands: &mut Vec<Command>,
    ) -> bool {
        if let Some(area) = table.placing_area(who, &placing) {
            self.placing = Some(placing);
            self.step = Step::Target(Target::NewRoom(area));
            return true;
        }
        let kind = match placing {
            Placing::Named(room) => CommandKind::PlaceRoom(room),
            Placing::Until(area) => CommandKind::DrawRoomUntil(area),
        };
        commands.push(Command { member: who, kind });
        false
    }

    fn effect(
        &mut self,
        effect: Effect,
        who: usize,
        table: &mut impl Table,
        rng: &mut fastrand::Rng,
        commands: &mut Vec<Command>,
    ) -> bool {
        macro_rules! command {
            ($kind:expr) => {
                commands.push(Command {
                    member: who,
                    kind: $kind,
                })
            };
        }
        match effect {
            Effect::Gain { stat, amount } => {
                if let Some(mut holder) = table.holder(who) {
                    holder.shift(stat, amount as i32);
                }
            }
            Effect::Lose { stat, amount } => {
                if let Some(mut holder) = table.holder(who) {
                    holder.shift(stat, -(amount as i32));
                }
            }
            Effect::Damage { kind, amount, dice } => {
                let amount = match amount {
                    Some(amount) => amount,
                    // Dice of damage are rolled, on a roll of their own.
                    None if dice.unwrap_or(0) > 0 => {
                        self.stat = None;
                        self.purpose = Purpose::Damage { kind };
                        self.dice_bonus = 0;
                        self.result_bonus = 0;
                        self.forced = None;
                        self.forced_attack = None;
                        self.step = Step::Roll {
                            stat: None,
                            dice: dice.unwrap_or(0),
                        };
                        return true;
                    }
                    None => 0,
                };
                if amount > 0 {
                    return self.deal(kind, amount, table, true);
                }
            }
            Effect::Heal { stats } => {
                if let Some(holder) = table.holder(who) {
                    for stat in stats {
                        holder.stats.get_mut(stat).heal();
                    }
                }
            }
            Effect::HealLowest => {
                if let Some(holder) = table.holder(who) {
                    let hurt = |stat: &Stat| holder.stats.get(*stat).hurt();
                    // The first of equals, in the order they are shown.
                    let worst = Stat::ALL.into_iter().rev().max_by_key(hurt);
                    if let Some(stat) = worst {
                        holder.stats.get_mut(stat).heal();
                    }
                }
            }
            Effect::Draw { card } => command!(CommandKind::Draw(card)),
            Effect::LoseItem => {
                let lost = table
                    .holder(who)
                    .and_then(|holder| holder.inventory.lose_random(holder.stats, rng));
                match lost {
                    Some(item) => {
                        self.notes.push(format!("Lost: {}", item.name));
                        command!(CommandKind::Discard(item.id));
                    }
                    None => self.notes.push("Nothing to lose".to_owned()),
                }
            }
            Effect::Move {
                to: Destination::Choose,
            } => {
                self.step = Step::Target(Target::Room {
                    area: None,
                    optional: true,
                });
                return true;
            }
            Effect::Move {
                to: Destination::Basement | Destination::Below,
            } => {
                self.step = Step::Target(Target::Room {
                    area: Some(Area::Basement),
                    optional: false,
                });
                return true;
            }
            Effect::Move {
                to: Destination::AnyRoom,
            } => {
                self.step = Step::Target(Target::AnyRoom);
                return true;
            }
            Effect::Move { to } => command!(CommandKind::Move(to)),
            Effect::EndTurn => command!(CommandKind::EndTurn),
            Effect::Choose { options, amount } => {
                self.step = Step::PickStat { options, amount };
                return true;
            }
            Effect::Moves { amount } => command!(CommandKind::Moves(amount)),
            Effect::OpenDoor => {
                self.step = Step::Target(Target::Doorway);
                return true;
            }
            Effect::StopMoving => command!(CommandKind::StopMoving),
            Effect::MoveToRoom { room } => command!(CommandKind::MoveToRoom(room)),
            Effect::Fall { area } => {
                self.step = Step::Target(Target::NewRoom(area));
                return true;
            }
            Effect::MoveRoom { areas } => {
                self.step = Step::Target(Target::Spot(areas));
                return true;
            }
            Effect::RemoveFixture => command!(CommandKind::RemoveFixture),
            Effect::Cure => command!(CommandKind::Cure),
            Effect::Attack { strength, stat } => {
                self.stat = Some(stat);
                self.purpose = Purpose::Defend { strength, stat };
                self.notes.push(format!(
                    "Attacked with {strength} dice; you defend with {}",
                    stat.name()
                ));
                self.offer_roll(0, table);
                return true;
            }
            Effect::MustAttack => command!(CommandKind::MustAttack),
            Effect::SetLowest { stat } => {
                if let Some(holder) = table.holder(who) {
                    holder.stats.get_mut(stat).to_lowest();
                }
            }
            Effect::AllLowest => {
                if let Some(holder) = table.holder(who) {
                    for stat in Stat::ALL {
                        holder.stats.get_mut(stat).to_lowest();
                    }
                }
            }
            Effect::LowestChosen => {
                let Some(chosen) = self.stat else {
                    self.notes.push("No trait was chosen".to_owned());
                    return false;
                };
                let Some(holder) = table.holder(who) else {
                    return false;
                };
                if holder.stats.get(chosen).at_lowest() {
                    let others: Vec<Stat> = Stat::ALL
                        .into_iter()
                        .filter(|&stat| {
                            let track = holder.stats.get(stat);
                            stat != chosen && !track.at_lowest() && !track.is_dead()
                        })
                        .collect();
                    match others[..] {
                        [] => {}
                        [only] => holder.stats.get_mut(only).to_lowest(),
                        _ => {
                            self.step = Step::Choose {
                                prompt: "That trait is already at its lowest: lower which other?"
                                    .to_owned(),
                                options: others.iter().map(|stat| stat.name().to_owned()).collect(),
                            };
                            self.then = Some(Then::LowerOther(others));
                            return true;
                        }
                    }
                } else {
                    holder.stats.get_mut(chosen).to_lowest();
                }
            }
            Effect::RaiseToStart {
                stats,
                max_points,
                target,
            } => {
                let target = target.unwrap_or(RaiseTarget::Self_);
                let mut members = Vec::new();
                if matches!(target, RaiseTarget::Self_ | RaiseTarget::SelfOrOther) {
                    members.push(who);
                }
                if matches!(target, RaiseTarget::OtherInRoom | RaiseTarget::SelfOrOther) {
                    members.extend(table.here(who));
                }
                match members[..] {
                    [] => self.notes.push("Nobody here to help".to_owned()),
                    [only] => self.raise(only, &stats, max_points, table),
                    _ => {
                        let options = members
                            .iter()
                            .map(|&member| {
                                if member == who {
                                    "Yourself".to_owned()
                                } else {
                                    table.label(member)
                                }
                            })
                            .collect();
                        self.step = Step::Choose {
                            prompt: "Who is helped?".to_owned(),
                            options,
                        };
                        self.then = Some(Then::Raise {
                            members,
                            stats,
                            max: max_points,
                        });
                        return true;
                    }
                }
            }
            Effect::RollEachTrait {
                at_least,
                fail,
                all_pass,
            } => {
                self.each = Some(Each {
                    remaining: Stat::ALL.into_iter().collect(),
                    at_least,
                    fail,
                    all_pass,
                    passed: true,
                });
                self.effects.push_front(Todo {
                    who,
                    job: Job::Each,
                });
            }
            Effect::GainChecked { amount } => {
                if let (Some(stat), Some(mut holder)) = (self.stat, table.holder(who)) {
                    holder.shift(stat, amount as i32);
                }
            }
            Effect::LoseChecked { amount } => {
                if let (Some(stat), Some(mut holder)) = (self.stat, table.holder(who)) {
                    holder.shift(stat, -(amount as i32));
                }
            }
            Effect::RollChart { dice, outcomes } => {
                self.purpose = Purpose::Nested(outcomes);
                // Plain dice, not those of the trait the card first asked about.
                self.stat = None;
                self.offer_roll(dice, table);
                return true;
            }
            Effect::MoveAdjacent => {
                self.step = Step::Target(Target::Adjacent { who: None });
                return true;
            }
            Effect::MoveOtherAdjacent => {
                let others = table.here(who);
                match others[..] {
                    [] => self.notes.push("Nobody else is here".to_owned()),
                    [only] => {
                        self.step = Step::Target(Target::Adjacent { who: Some(only) });
                        return true;
                    }
                    _ => {
                        let options = others.iter().map(|&other| table.label(other)).collect();
                        self.step = Step::Choose {
                            prompt: "Who is moved?".to_owned(),
                            options,
                        };
                        self.then = Some(Then::MoveOther(others));
                        return true;
                    }
                }
            }
            Effect::MoveToExplorer => {
                self.step = Step::Target(Target::Explorer);
                return true;
            }
            Effect::MoveToAnyOf { rooms } => {
                self.step = Step::Target(Target::OneOf(rooms));
                return true;
            }
            Effect::PullCloser { who: pulled } => command!(CommandKind::PullCloser(pulled)),
            Effect::PlaceRoom { room } => {
                if self.place_by_player(Placing::Named(room), who, table, commands) {
                    return true;
                }
            }
            Effect::DrawRoomUntil { area } => {
                if self.place_by_player(Placing::Until(area), who, table, commands) {
                    return true;
                }
            }
            Effect::PlaceNextRoom => {
                if self.place_by_player(Placing::Until(None), who, table, commands) {
                    return true;
                }
            }
            Effect::RelocateRoom => {
                // The room being left is moved to another place on the same floor, or
                // else another floor: no floors named says so.
                let area = table.area_of(self.acting);
                self.step = Step::Target(Target::Spot(area.into_iter().collect()));
                return true;
            }
            Effect::AddLink { kind, to } => {
                self.step = Step::Target(Target::Link { kind, to });
                return true;
            }
            Effect::CrossLink { kind } => command!(CommandKind::CrossLink(kind)),
            Effect::PeekStack { stack, count } => command!(CommandKind::Stack {
                op: StackOp::Peek,
                stack,
                count,
            }),
            Effect::ArrangeStack { stack, count } => command!(CommandKind::Stack {
                op: StackOp::Arrange,
                stack,
                count,
            }),
            Effect::SearchStack { stack } => command!(CommandKind::Stack {
                op: StackOp::Search,
                stack,
                count: 0,
            }),
            Effect::ReturnItemToDeck => {
                let items = Self::item_choices(table, who, |item| !item.omen);
                if items.is_empty() {
                    self.notes.push("No item to put back".to_owned());
                } else {
                    self.ask_items("Put which item back on the stack?", items, |serials| {
                        Then::ReturnItem(serials)
                    });
                    return true;
                }
            }
            Effect::DiscardRandomItemByRight => {
                let discarded = table
                    .holder(who)
                    .and_then(|holder| holder.inventory.discard_random_item(holder.stats, rng));
                match discarded {
                    Some(item) => {
                        self.notes.push(format!("Discarded: {}", item.name));
                        command!(CommandKind::Discard(item.id));
                    }
                    None => self.notes.push("No item to discard".to_owned()),
                }
            }
            Effect::GiveItem { to } => {
                let items = Self::item_choices(table, who, |item| item.tradable);
                let to = Self::others(table, who, to).first().copied();
                match to {
                    Some(to) if !items.is_empty() => {
                        self.ask_items("Give which item?", items, |serials| Then::Give {
                            serials,
                            to,
                        });
                        return true;
                    }
                    _ => self
                        .notes
                        .push("Nothing to give, or nobody to give it to".to_owned()),
                }
            }
            Effect::StealItem => {
                let victims: Vec<usize> = table
                    .here(who)
                    .into_iter()
                    .filter(|&other| {
                        table.holder(other).is_some_and(|holder| {
                            !holder.guard.keeps_items
                                && holder.inventory.items().iter().any(|item| item.stealable)
                        })
                    })
                    .collect();
                if victims.is_empty() {
                    self.notes
                        .push("Nobody here has anything to take".to_owned());
                } else {
                    self.step = Step::Choose {
                        prompt: "Take from whom?".to_owned(),
                        options: victims.iter().map(|&victim| table.label(victim)).collect(),
                    };
                    self.then = Some(Then::Victim(victims));
                    return true;
                }
            }
            Effect::DiscardSelf => {
                if let Some(serial) = self.using
                    && let Some(holder) = table.holder(who)
                    && let Some(item) = holder.inventory.remove(serial, holder.stats)
                {
                    self.spent = true;
                    command!(CommandKind::Discard(item.id));
                }
            }
            Effect::DropItemIn { room } => {
                let items = Self::item_choices(table, who, |item| item.droppable);
                if items.is_empty() {
                    self.notes.push("No item to drop".to_owned());
                } else {
                    self.ask_items("Drop which item?", items, |serials| Then::DropItem {
                        serials,
                        room,
                    });
                    return true;
                }
            }
            Effect::ReplaceItem { item } => {
                let seats = table.len().max(who + 1);
                let holder = (0..seats).find(|&seat| {
                    table
                        .holder(seat)
                        .is_some_and(|holder| holder.inventory.holds(&item))
                });
                match holder {
                    Some(seat) => {
                        let removed = table.holder(seat).and_then(|holder| {
                            let serial = holder
                                .inventory
                                .items()
                                .iter()
                                .find(|held| held.id == item)?
                                .serial();
                            holder.inventory.remove(serial, holder.stats)
                        });
                        if let Some(removed) = removed {
                            self.notes.push(format!(
                                "{} discards the {} and draws another item",
                                table.label(seat),
                                removed.name
                            ));
                            commands.push(Command {
                                member: seat,
                                kind: CommandKind::Discard(removed.id),
                            });
                            commands.push(Command {
                                member: seat,
                                kind: CommandKind::Draw(CardKind::Item),
                            });
                        }
                    }
                    None => self.notes.push("Nobody has it".to_owned()),
                }
            }
            Effect::PlaceToken { token } => command!(CommandKind::PlaceToken(token)),
            Effect::RemoveToken { token } => command!(CommandKind::RemoveToken(token)),
            Effect::UseToken { token } => command!(CommandKind::UseToken(token)),
            Effect::For {
                who: other,
                effects,
            } => {
                let targets = Self::others(table, who, other);
                if targets.is_empty() {
                    self.notes.push("There is nobody to reach".to_owned());
                }
                for target in targets.into_iter().rev() {
                    self.push_effects(target, effects.clone());
                }
            }
            Effect::Either { options } => {
                self.step = Step::Choose {
                    prompt: "Choose one".to_owned(),
                    options: options.iter().map(|option| option.label.clone()).collect(),
                };
                self.then = Some(Then::Either(
                    options.into_iter().map(|option| option.effects).collect(),
                ));
                return true;
            }
            Effect::If { test, then, else_ } => {
                if let Test::RollBeatsOmens { dice } = test {
                    self.purpose = Purpose::Branch { then, else_ };
                    self.stat = None;
                    self.offer_roll(dice, table);
                    return true;
                }
                let holds = self.test(&test, who, table).unwrap_or(false);
                self.push_effects(who, if holds { then } else { else_ });
            }
            Effect::StoreRoll { dice } => {
                self.purpose = Purpose::Store;
                self.stat = None;
                self.offer_roll(dice, table);
                return true;
            }
            Effect::Script { id } => command!(CommandKind::Script(id)),
            Effect::KeepCondition => {
                if let Some(condition) = &self.face.condition {
                    command!(CommandKind::AddCondition(condition.clone()));
                }
            }
            Effect::AreaRoll {
                stat,
                adjacent,
                outcomes,
            } => command!(CommandKind::AreaRoll {
                stat,
                adjacent,
                outcomes,
            }),
        }
        false
    }

    /// The items of a member that `keep` accepts, as serials and names.
    fn item_choices(
        table: &mut impl Table,
        member: usize,
        keep: impl Fn(&Item) -> bool,
    ) -> Vec<(u32, String)> {
        table
            .holder(member)
            .map(|holder| {
                holder
                    .inventory
                    .items()
                    .iter()
                    .filter(|item| keep(item))
                    .map(|item| (item.serial(), item.name.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Asks which of some items.
    fn ask_items(
        &mut self,
        prompt: &str,
        items: Vec<(u32, String)>,
        then: impl FnOnce(Vec<u32>) -> Then,
    ) {
        self.step = Step::Choose {
            prompt: prompt.to_owned(),
            options: items.iter().map(|(_, name)| name.clone()).collect(),
        };
        self.then = Some(then(items.into_iter().map(|(serial, _)| serial).collect()));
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
                let total = dice::total(&rolled.faces) + self.result_bonus;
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
        let used = self.using.take().filter(|_| !self.cancelled && !self.spent);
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
