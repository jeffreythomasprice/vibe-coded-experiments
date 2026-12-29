//! Omens, the haunt roll and what the haunt changes: who is the traitor, the order of
//! turns, what the traitor may do and who has won.

use cards::{Answer, DiceMod, Resolution, haunt_roll_face};
use data::{Area, TokenWho};
use house::Pos;

use super::{Event, Game, Origin, Source};
use crate::framework::Secrets;
use crate::haunt::{self, Role, Seat, Traitor};

/// Where the omens stand, for the screen's tracker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmenTracker {
    /// Omens drawn so far.
    pub drawn: u32,
    /// Omens left in the pile.
    pub left: usize,
    /// What a haunt roll still to be made this turn has to total to hold the haunt off.
    pub due: Option<u32>,
    /// What the roll for the next omen drawn will have to total.
    pub next: u32,
    /// Each omen drawn, in order: its card id, who drew it (a place in the party) and the
    /// id of the room it was drawn in.
    pub found: Vec<(String, usize, String)>,
    /// The haunt has begun, so there are no more haunt rolls.
    pub haunted: bool,
}

/// An omen drawn, whose haunt roll comes at the end of the turn.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct RevealedOmen {
    /// Who drew it.
    pub member: usize,
    /// The omen card's id.
    pub omen: String,
    /// The room they were in.
    pub room: String,
}

/// The haunt, once it has begun.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct HauntState {
    /// The number in the Traitor's Tome, and its name.
    pub number: u32,
    pub name: String,
    /// The traitor's place in the party, if there is one that everyone knows.
    pub traitor: Option<usize>,
    /// The traitor is not known: a hidden traitor haunt.
    pub hidden: bool,
    /// Who drew the omen that started it, the omen and the room.
    pub revealer: usize,
    pub omen: String,
    pub room: String,
    /// What each member of the party is, in the party's order.
    pub roles: Vec<Role>,
    /// Said once the haunt is won, and by whom.
    pub over: Option<String>,
    /// What the haunt asks of the players, as the banner says it.
    pub goal: String,
    /// The seat the turn order is counted from: the traitor's, or, while the traitor is
    /// hidden, the revealer's.
    pub anchor: usize,
    /// The order starts with whoever sits left of the anchor, rather than the first seat.
    pub from_left: bool,
}

impl Game {
    /// What the member is: a hero until the haunt says otherwise.
    pub fn role(&self, member: usize) -> Role {
        self.haunt
            .as_ref()
            .and_then(|haunt| haunt.roles.get(member))
            .copied()
            .unwrap_or(Role::Hero)
    }

    /// Whether the member is the traitor, known or not.
    pub fn is_traitor(&self, member: usize) -> bool {
        self.role(member) != Role::Hero
    }

    /// The line to put up once the haunt has begun.
    pub fn haunt_banner(&self) -> Option<String> {
        let haunt = self.haunt.as_ref()?;
        let who = match (haunt.traitor, haunt.hidden) {
            (_, true) => "the traitor is hidden".to_owned(),
            (Some(traitor), _) => format!(
                "the traitor is {}",
                self.party.get(traitor).map_or("?", |m| m.name.as_str())
            ),
            (None, _) => "there is no traitor".to_owned(),
        };
        Some(format!(
            "Haunt {}: {} ({who}). {}",
            haunt.number, haunt.name, haunt.goal
        ))
    }

    /// What the tokens in each member's room do to their dice.
    pub(super) fn dice_mods_all(&self) -> Vec<Vec<DiceMod>> {
        (0..self.party.len())
            .map(|member| {
                let tokens = self
                    .room_of(member)
                    .and_then(|at| self.tokens.get(&at))
                    .into_iter()
                    .flatten();
                let hero = self.role(member) == Role::Hero;
                tokens
                    .filter_map(|id| self.data.token(id))
                    .filter_map(|token| token.roll_modifier.as_ref())
                    .filter(|modifier| {
                        hero || modifier.who.unwrap_or_default() == TokenWho::Everyone
                    })
                    .map(|modifier| DiceMod {
                        kinds: modifier.kinds.clone(),
                        dice: modifier.dice,
                    })
                    .collect()
            })
            .collect()
    }

    /// How the omens stand: how many are out and what the haunt roll has to reach.
    pub fn omen_tracker(&self) -> OmenTracker {
        let haunted = self.haunt.is_some();
        // The roll's card, once it is up, has taken the omen from `revealed_omen`.
        let rolling = self
            .card
            .as_ref()
            .is_some_and(|card| matches!(card.origin, Origin::HauntRoll(_)));
        OmenTracker {
            drawn: self.omens_drawn,
            left: self.decks.len(data::CardKind::Omen),
            due: (!haunted && (self.revealed_omen.is_some() || rolling))
                .then(|| haunt::hold_off_at(self.omens_drawn)),
            next: haunt::hold_off_at(self.omens_drawn + 1),
            found: self
                .history
                .iter()
                .filter(|record| record.kind == data::CardKind::Omen)
                .map(|record| (record.card.clone(), record.drawer, record.room.clone()))
                .collect(),
            haunted,
        }
    }

    /// An omen was drawn by the member: its haunt roll is made as the turn ends, unless the
    /// haunt has begun already.
    pub(super) fn omen_drawn(&mut self, member: usize, omen: &str) {
        self.omens_drawn += 1;
        if self.haunt.is_some() {
            return;
        }
        let room = self
            .room_of(member)
            .map(|(area, pos)| self.room_name(area, pos))
            .unwrap_or_default();
        self.revealed_omen = Some(RevealedOmen {
            member,
            omen: omen.to_owned(),
            room,
        });
    }

    /// Puts up the haunt roll for an omen drawn this turn, for whoever drew it to make.
    pub(super) fn open_haunt_roll(&mut self, rng: &mut fastrand::Rng) {
        let Some(omen) = self.revealed_omen.take() else {
            return;
        };
        let face = haunt_roll_face(&omen.omen, self.omens_drawn, haunt::HAUNT_DICE);
        let source = Source::Face {
            face: Box::new(face),
            member: omen.member,
            origin: Origin::HauntRoll(omen),
        };
        self.open(source, rng);
    }

    /// Starts the haunt if the roll that was made came to less than the omens drawn.
    pub(super) fn finish_haunt_roll(
        &mut self,
        omen: &RevealedOmen,
        resolution: &Resolution,
        rng: &mut fastrand::Rng,
    ) {
        // By the row that came up, so that it is what the card showed.
        let row = resolution.rolled().and_then(|rolled| rolled.outcome);
        let row = row.and_then(|row| resolution.face().outcomes.get(row));
        if row.is_some_and(|row| haunt::starts(row.at_least, self.omens_drawn)) {
            self.start_haunt(omen.member, &omen.omen, &omen.room, rng);
        }
    }

    /// Begins the haunt the chart gives for the omen and the room it was drawn in.
    pub fn start_haunt(
        &mut self,
        revealer: usize,
        omen: &str,
        room: &str,
        rng: &mut fastrand::Rng,
    ) {
        if self.haunt.is_some() {
            return;
        }
        let number = self
            .chart
            .as_ref()
            .and_then(|chart| chart.haunt(omen, room).or_else(|| chart.for_omen(omen)));
        let Some(number) = number else {
            tracing::error!(omen, room, "the chart names no haunt");
            return;
        };
        self.begin_haunt(number, revealer, omen, room, rng);
    }

    /// Begins the haunt with this number, as if the chart had named it.
    pub fn begin_haunt(
        &mut self,
        number: u32,
        revealer: usize,
        omen: &str,
        room: &str,
        rng: &mut fastrand::Rng,
    ) {
        if self.haunt.is_some() {
            return;
        }
        let Some(haunt) = self.data.haunt(number).cloned() else {
            tracing::error!(number, "there is no such haunt");
            return;
        };
        let def = self.data.haunt_def(haunt.number).cloned();
        let rule = haunt::TraitorRule::from_data(
            def.as_ref()
                .and_then(|def| def.traitor.as_ref())
                .unwrap_or(&haunt.traitor),
        );
        let seats: Vec<Seat> = self
            .party
            .iter()
            .map(|member| {
                let character = self.data.characters.iter().find(|c| c.id == member.id);
                Seat {
                    character: member.id.clone(),
                    age: character.map_or(0, |character| character.age),
                    stats: data::Stat::ALL.map(|stat| member.stats.get(stat).value().unwrap_or(0)),
                }
            })
            .collect();
        let mut roles = vec![Role::Hero; self.party.len()];
        let mut hidden = false;
        let mut secrets = None;
        let mut picked = haunt::traitor(&rule, &seats, revealer);
        if def.as_ref().is_some_and(|def| def.hidden_traitor.is_some()) {
            picked = Traitor::Hidden;
        }
        let traitor = match picked {
            Traitor::Player(seat) => Some(seat),
            Traitor::Nobody => None,
            Traitor::Hidden => {
                hidden = true;
                let dealt = Secrets::deal(self.party.len(), rng);
                let seat = dealt.holder_of_one();
                secrets = Some(dealt);
                seat
            }
        };
        if let Some(seat) = traitor.and_then(|seat| roles.get_mut(seat)) {
            *seat = if hidden {
                Role::HiddenTraitor
            } else {
                Role::Traitor
            };
        }
        // The traitor is free of whatever held them.
        if let Some(member) = traitor.and_then(|seat| self.party.get_mut(seat)) {
            member.conditions.retain(|condition| {
                condition.rule.movement.is_none()
                    && condition.rule.prevents.is_empty()
                    && condition.rule.freeable_by_others.is_none()
            });
        }
        let name = def
            .as_ref()
            .and_then(|def| def.name.clone())
            .unwrap_or_else(|| haunt.name.clone());
        let left_of_revealer = def
            .as_ref()
            .is_some_and(|def| def.order == data::HauntDefOrder::LeftOfRevealer);
        let goal = match &def {
            Some(def) => Self::goal_line(def),
            None => "The haunt itself is not in the game yet: the traitor wins when every hero \
                   is dead; the heroes have no goal, so play goes on."
                .to_owned(),
        };
        let state = HauntState {
            number: haunt.number,
            name: name.clone(),
            traitor,
            hidden,
            revealer,
            omen: omen.to_owned(),
            room: room.to_owned(),
            roles,
            over: None,
            goal,
            anchor: if hidden || left_of_revealer {
                revealer
            } else {
                traitor.unwrap_or(revealer)
            },
            from_left: traitor.is_some() || left_of_revealer,
        };
        tracing::info!(number = state.number, name = %state.name, ?traitor, "the haunt begins");
        self.haunt = Some(state);
        self.restart_order = Some(self.active);
        self.emit(Event::HauntBegan {
            number: haunt.number,
            name,
        });
        self.begin_runtime(super::haunt_play::Beginning { def, secrets }, rng);
        // After what the setup had to say, so that the banner is what stays up.
        if !self.is_over()
            && let Some(banner) = self.haunt_banner()
        {
            self.emit(Event::Notice(banner));
        }
        self.refresh_reach();
    }

    /// Starts the haunt at once, for tests: omens and a chart
    /// room are made up, and the revealer is this member.
    pub fn force_haunt(&mut self, revealer: usize) {
        let mut rng = fastrand::Rng::with_seed(revealer as u64);
        let room = self
            .room_of(revealer)
            .map(|(area, pos)| self.room_name(area, pos))
            .unwrap_or_default();
        let omen = self
            .data
            .haunt_chart
            .omens
            .first()
            .cloned()
            .unwrap_or_default();
        self.start_haunt(revealer, &omen, &room, &mut rng);
    }

    /// Starts haunt `number` at once with this member as the revealer, for looking at a
    /// haunt without playing up to it.
    pub fn force_haunt_number(&mut self, number: u32, revealer: usize, rng: &mut fastrand::Rng) {
        let room = self
            .room_of(revealer)
            .map(|(area, pos)| self.room_name(area, pos))
            .unwrap_or_default();
        let omen = self
            .data
            .haunt_chart
            .omens
            .first()
            .cloned()
            .unwrap_or_default();
        self.begin_haunt(number, revealer, &omen, &room, rng);
    }

    /// Makes the next omen the last one needed: puts the omen count so far at one under
    /// `count` and stacks `omen` on top, for tests.
    pub fn force_omens(&mut self, count: u32, omen: &str) {
        self.omens_drawn = count.saturating_sub(1);
        self.decks.stack(omen);
    }

    /// Whether the active character may decline the open card: the traitor, before any
    /// roll, on an event or the Bite.
    pub fn can_decline(&self) -> bool {
        let Some(card) = &self.card else {
            return false;
        };
        let Some(member) = card.resolution.member() else {
            return false;
        };
        let powers = self.role(member).powers();
        let face = card.resolution.face();
        let is_event = face.banner == cards::Banner::Event
            || face.item.as_ref().is_some_and(|item| item.id == "bite");
        let started = matches!(card.origin, Origin::Card(_));
        powers.may_decline_events
            && is_event
            && started
            && card.resolution.thrown().0 == 0
            && !card.resolution.is_done()
    }

    /// The traitor chooses not to be affected.
    pub fn decline_card(&mut self, rng: &mut fastrand::Rng) {
        if self.can_decline() {
            // A room the card had drawn, and was waiting to have put down, goes back.
            if let Some(falling) = self.falling.take() {
                self.house.return_tile(falling.tile);
            }
            self.answer(Answer::Ignore, rng);
        }
    }

    /// Whether the traitor ignores this fixture of a room: harmful text printed on it.
    pub(super) fn ignores(&self, member: usize, harmful: bool, printed: bool) -> bool {
        harmful && printed && self.role(member).powers().ignores_harmful_room_text
    }

    /// Whom the turn goes to once the active character's is over, once the haunt has
    /// begun: each hero from the traitor's left, the traitor, then the monsters. Without a
    /// traitor everyone takes their seats' turns.
    /// The seat that takes the next turn, and whether a round ends on the way to it.
    pub(super) fn next_in_haunt(&mut self) -> Option<(usize, bool)> {
        let count = self.party.len();
        let order = self.haunt_order();
        let alive = |seat: usize| self.party.get(seat).is_some_and(|member| !member.dead);
        // The first turn of the haunt is that of whoever starts the order.
        if self.restart_order.take() == Some(self.active) {
            return order
                .into_iter()
                .find(|&seat| alive(seat))
                .map(|seat| (seat, false));
        }
        let at = order.iter().position(|&seat| seat == self.active)?;
        let mut round_over = false;
        for step in 1..=count {
            round_over |= at + step == count;
            let seat = order[(at + step) % count];
            if alive(seat) {
                return Some((seat, round_over));
            }
        }
        None
    }

    /// The seats in the order of their turns.
    fn haunt_order(&self) -> Vec<usize> {
        let count = self.party.len();
        match self.haunt.as_ref() {
            Some(haunt) if haunt.from_left => (1..=count)
                .map(|step| (haunt.anchor + step) % count)
                .collect(),
            _ => (0..count).collect(),
        }
    }

    /// The dead seats passed over between the active one's turn and that of `next`.
    pub(super) fn dead_before(&self, next: usize) -> Vec<usize> {
        let order = self.haunt_order();
        let Some(at) = order.iter().position(|&seat| seat == self.active) else {
            return Vec::new();
        };
        (1..order.len())
            .map(|step| order[(at + step) % order.len()])
            .take_while(|&seat| seat != next)
            .filter(|&seat| self.party.get(seat).is_some_and(|member| member.dead))
            .collect()
    }

    /// Sees whether the haunt is over, by its script and the rule that goes for all.
    pub(super) fn check_haunt_over(&mut self) {
        self.check_outcome();
    }

    /// The banner's line about what the haunt asks.
    fn goal_line(def: &data::HauntDef) -> String {
        if let Some(text) = def
            .text
            .as_ref()
            .map(|text| text.heroes.clone())
            .filter(|text| !text.is_empty())
        {
            return text;
        }
        // The goals of a haunt from the books are on the pages each side reads.
        if def.script {
            return "Open the haunt in the options menu (Esc) to see what each side must do."
                .to_owned();
        }
        let goals = def.goals.as_ref();
        let say = |goal: Option<&data::Goal>| goal.map(crate::framework::describe);
        let heroes = say(goals.and_then(|goals| goals.heroes.as_ref()));
        let traitor = say(goals.and_then(|goals| goals.traitor.as_ref()));
        match (heroes, traitor) {
            (Some(heroes), Some(traitor)) => {
                format!("Heroes win when {heroes}. The traitor wins when {traitor}.")
            }
            (Some(heroes), None) => {
                format!("Heroes win when {heroes}. The traitor wins when every hero is dead.")
            }
            (None, Some(traitor)) => format!("The traitor wins when {traitor}."),
            (None, None) => "The traitor wins when every hero is dead.".to_owned(),
        }
    }

    /// What dying leaves behind: the items go into a pile in the room, and companions
    /// wait there for whoever comes in next.
    pub(super) fn leave_belongings(&mut self, index: usize) {
        let Some(at) = self.room_of(index) else {
            return;
        };
        let Some(member) = self.party.get_mut(index) else {
            return;
        };
        let serials: Vec<u32> = member
            .inventory
            .items()
            .iter()
            .map(cards::Item::serial)
            .collect();
        let mut items = Vec::new();
        for serial in serials {
            if let Some(item) = member.inventory.remove(serial, &mut member.stats) {
                items.push(item);
            }
        }
        if !self.effects_of(index).items_die {
            self.floors.leave_behind(&at, items, |item| item.companion);
        }
    }

    /// The area and place for a room's id, for the haunt's rooms.
    pub fn room_place(&self, room: &str) -> Option<(Area, Pos)> {
        self.house.find(room)
    }
}
