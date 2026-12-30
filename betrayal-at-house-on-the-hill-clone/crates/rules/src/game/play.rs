//! Cards being drawn and resolved, items used, things left in rooms and on characters,
//! death, and what a pick on the map does.

use cards::{Answer, Command, CommandKind, Face, Item, Resolution, Step, Target, fixture_face};
use data::{Area, CardKind, Effect, ItemUse, Redirect};
use house::{Placement, Pos};

use super::types::Party;

/// The id of the token that marks where the Collapsed Room's hole comes out.
pub(super) const BELOW_COLLAPSED_ROOM: &str = "below_collapsed_room_token";

use super::{Event, Falling, Game, Lasting, OpenCard, Origin, Pick, Source};

impl Game {
    /// What the open card wants picked on the map, if anything.
    pub fn targeting(&self) -> Option<Target> {
        match self.card.as_ref()?.resolution.step() {
            Step::Target(target) => Some(target.clone()),
            _ => None,
        }
    }

    pub(super) fn open(&mut self, source: Source, rng: &mut fastrand::Rng) {
        let (mut face, mut member, origin) = match source {
            Source::Draw { kind, member, room } => {
                if self.effects_of(member).no_draw || self.haunt_before_draw(member, kind, rng) {
                    return;
                }
                let Some(card) = self.decks.draw(kind, rng) else {
                    tracing::warn!(?kind, "no cards left to draw");
                    return;
                };
                self.drew_card |= member == self.active;
                self.record_draw(card.id(), kind, member, room);
                if kind == CardKind::Omen {
                    self.omen_drawn(member, card.id());
                }
                let origin = Origin::Card(card.id().to_owned());
                (Face::drawn(&card), member, origin)
            }
            Source::Face {
                face,
                member,
                origin,
            } => (*face, member, origin),
        };
        // Someone who died since a roll was put to them is replaced: what waits on the
        // roll would wait for good.
        if self.party.get(member).is_none_or(|member| member.dead)
            && super::rolls::is_roll_card(&face)
        {
            member = self.villain_roller();
            face.aidless = true;
        }
        if self.party.get(member).is_none_or(|member| member.dead) {
            tracing::warn!(card = %face.name, member, "a card for someone dead is dropped");
            if let Origin::Card(id) = &origin {
                self.decks.discard(id);
            }
            return;
        }
        let Some(member) = self.redirected(face.redirect, member) else {
            if let Origin::Card(id) = &origin {
                self.decks.discard(id);
            }
            tracing::info!("nobody for the card to affect");
            return;
        };
        let members = self.reached_by(face.who, member, &face.who_rooms);
        self.item_cures(&face, member);
        let (lethal, mods) = (self.haunt_started(), self.dice_mods_all());
        let (resolution, commands) = Resolution::new(
            face,
            members,
            &mut Party {
                members: &mut self.party,
                lethal,
                house: &self.house,
                room_cards: &self.room_cards,
                omens: self.omens_drawn,
                mods: &mods,
            },
            rng,
        );
        tracing::info!(
            name = self.party.get(member).map(|member| member.name.as_str()),
            card = %resolution.face().name,
            "card opened"
        );
        self.card = Some(OpenCard {
            resolution,
            origin,
            thrown: 0,
        });
        self.emit(Event::CardOpened);
        self.follow_up(member, commands, rng);
    }

    /// Whom a card that cannot affect the one who drew it is for instead, if anyone.
    pub(super) fn redirected(&self, redirect: Option<Redirect>, member: usize) -> Option<usize> {
        let count = self.party.len();
        let others = (1..count).map(|step| (member + step) % count);
        let alive = |&other: &usize| self.party.get(other).is_some_and(|other| !other.dead);
        match redirect {
            None => Some(member),
            Some(Redirect::NextLeftWithItemIfNone) => {
                let has_item = |other: usize| {
                    self.party
                        .get(other)
                        .is_some_and(|other| other.inventory.item_cards().next().is_some())
                };
                if has_item(member) {
                    Some(member)
                } else {
                    others.filter(alive).find(|&other| has_item(other))
                }
            }
            Some(Redirect::NextLeftOutOfBasementIfIn) => {
                let below = |other: usize| {
                    self.room_of(other)
                        .is_some_and(|(area, _)| area == Area::Basement)
                };
                if below(member) {
                    others.filter(alive).find(|&other| !below(other))
                } else {
                    Some(member)
                }
            }
        }
    }

    /// An item that raises a trait of its holder shakes off what that cures.
    fn item_cures(&mut self, face: &Face, member: usize) {
        let raises = face.item.as_ref().is_some_and(|item| {
            item.bonus.iter().any(|bonus| bonus.amount > 0)
                || item
                    .on_gain
                    .iter()
                    .any(|effect| matches!(effect, Effect::Gain { .. }))
        });
        if raises && let Some(member) = self.party.get_mut(member) {
            member.conditions.retain(|condition| {
                !condition
                    .rule
                    .cured_by
                    .as_ref()
                    .is_some_and(|cure| cure.item_raises_trait)
            });
        }
    }

    /// Shows any new dice, carries out what the card asked for, and buries the dead.
    fn follow_up(&mut self, drawer: usize, commands: Vec<Command>, rng: &mut fastrand::Rng) {
        let thrown = self.card.as_mut().and_then(|card| {
            let (number, faces) = card.resolution.thrown();
            (number != card.thrown).then(|| {
                let faces = faces.to_vec();
                card.thrown = number;
                faces
            })
        });
        if let Some(faces) = thrown {
            if let Some(attack) = self
                .card
                .as_mut()
                .and_then(|card| card.resolution.take_attack_faces())
            {
                self.emit(Event::AttackThrown(attack));
            }
            self.emit(Event::Thrown(faces));
        }
        for command in commands {
            self.carry_out(command, drawer, rng);
        }
        self.bury();
        self.prepare_pick(rng);
    }

    /// Gets ready for what the open card wants picked. A room that was to move, with
    /// nowhere that it can: it stays, and the card says so. A fall into a new room draws
    /// it, and says where it can go; with none left to draw, the card asks for a room
    /// that is there instead.
    fn prepare_pick(&mut self, rng: &mut fastrand::Rng) {
        let member = self.card.as_ref().and_then(|card| card.resolution.member());
        match self.targeting() {
            Some(Target::Spot(areas)) => {
                let Some(here) = member.and_then(|member| self.room_of(member)) else {
                    return;
                };
                let from = self.spot_source(here);
                let areas = self.spot_areas(&areas, from);
                // After the haunt the elevator moves once a round of villains' turns.
                let spent = self.haunt_started() && !self.villains.move_elevator_allowed();
                if spent || self.house.spots_for(from, &areas).is_empty() {
                    self.answer(Answer::Nowhere, rng);
                } else if let Some(chooser) =
                    member.and_then(|member| self.elevator_chooser(member))
                {
                    let name = self.party[chooser].name.clone();
                    self.emit(Event::Notice(format!(
                        "{name}, the traitor, chooses where the elevator goes"
                    )));
                }
            }
            Some(
                Target::Link { .. } | Target::OneOf(_) | Target::Explorer | Target::Adjacent { .. },
            ) => {
                // A single place is taken without asking, and none says so.
                let rooms = self.target_rooms();
                match rooms[..] {
                    [] => self.answer(Answer::Nowhere, rng),
                    [only] => self.pick_target(Pick::Room(only.0, only.1), rng),
                    _ => {}
                }
            }
            Some(Target::NewRoom(area)) if self.falling.is_none() => {
                // Those who fall after the first land where it did.
                if let Some(member) = member
                    && self.in_the_collapsed_room(member)
                    && let Some(landing) = self.token_room(BELOW_COLLAPSED_ROOM)
                    && landing.0 == area
                {
                    self.drop_into(member, landing.0, landing.1, rng);
                    self.answer(Answer::Targeted, rng);
                    return;
                }
                let named = self
                    .card
                    .as_ref()
                    .and_then(|card| match card.resolution.placing() {
                        Some(cards::Placing::Named(room)) => Some(room.clone()),
                        _ => None,
                    });
                if !self.haunt_area_open(area) {
                    self.answer(Answer::Nowhere, rng);
                    return;
                }
                let tile = match named {
                    Some(room) => self.house.take_tile(&room, rng),
                    None => self.house.draw_anywhere(area, rng),
                };
                let Some(tile) = tile else {
                    self.answer(Answer::Nowhere, rng);
                    return;
                };
                let spots = self.house.spots_in(&tile, area);
                if spots.is_empty() {
                    self.house.return_tile(tile);
                    self.answer(Answer::Nowhere, rng);
                    return;
                }
                let turns = spots.first().map_or(0, |&(_, turns)| turns);
                self.emit(Event::FallingDrawn { area, spots });
                self.falling = Some(Falling { tile, turns });
            }
            _ => {}
        }
    }

    /// Turns the room just drawn, or the one that is to be fallen into. `hovered` is the
    /// place on the map the pointer is over, if it is over one.
    pub fn turn(&mut self, quarter_turns: u8, hovered: Option<(Area, Pos)>) {
        if self.falling.is_some() {
            self.turn_falling(quarter_turns, hovered);
        } else if self
            .asking
            .as_ref()
            .is_some_and(|ask| ask.placing.is_some())
        {
            self.turn_asked(quarter_turns, hovered);
        } else {
            self.turn_drawn(quarter_turns);
        }
    }

    /// Turns the room to be fallen into to the next way that fits where the pointer is,
    /// or else anywhere.
    pub fn turn_falling(&mut self, quarter_turns: u8, hovered: Option<(Area, Pos)>) {
        let (Some(Target::NewRoom(area)), Some(falling)) = (self.targeting(), &self.falling) else {
            return;
        };
        let over = hovered
            .filter(|&(on, _)| on == area)
            .map(|(_, pos)| self.house.fitting_turns(&falling.tile, area, pos))
            .filter(|fitting| !fitting.is_empty());
        let fitting = over.unwrap_or_else(|| {
            let openings = self.house.board(area).map(|board| board.openings());
            openings
                .into_iter()
                .flatten()
                .flat_map(|pos| self.house.fitting_turns(&falling.tile, area, pos))
                .collect()
        });
        let next = (1..4)
            .map(|step| (falling.turns + quarter_turns * step) % 4)
            .find(|turns| fitting.contains(turns));
        if let (Some(turns), Some(falling)) = (next, &mut self.falling) {
            falling.turns = turns;
        }
    }

    /// How the room to be fallen into would lie at `pos`: as it is turned if it fits
    /// so, else the first way that does.
    pub fn falling_turns_at(&self, area: Area, pos: Pos) -> Option<u8> {
        let falling = self.falling.as_ref()?;
        let fitting = self.house.fitting_turns(&falling.tile, area, pos);
        if fitting.contains(&falling.turns) {
            Some(falling.turns)
        } else {
            fitting.first().copied()
        }
    }

    /// Passes a player's decision to the open card.
    pub fn answer(&mut self, answer: Answer, rng: &mut fastrand::Rng) {
        let (lethal, mods) = (self.haunt_started(), self.dice_mods_all());
        let Some(card) = &mut self.card else {
            return;
        };
        let member = card.resolution.member();
        let commands = card.resolution.answer(
            answer,
            &mut Party {
                members: &mut self.party,
                lethal,
                house: &self.house,
                room_cards: &self.room_cards,
                omens: self.omens_drawn,
                mods: &mods,
            },
            rng,
        );
        // Using an item that only points at the map leaves nothing to read.
        let face = card.resolution.face();
        let nothing_to_show = card.resolution.is_cancelled()
            || (answer == Answer::Targeted
                && card.resolution.is_done()
                && face.check.is_empty()
                && face.roll.is_none()
                && matches!(card.origin, Origin::Other));
        self.follow_up(member.unwrap_or(self.active), commands, rng);
        if nothing_to_show {
            self.close(rng);
        }
    }

    /// Puts away the open card, if it has been resolved. Whoever shows the dice sees to it
    /// that they have been seen first.
    pub fn dismiss(&mut self, rng: &mut fastrand::Rng) {
        let done = self
            .card
            .as_ref()
            .is_some_and(|card| card.resolution.is_done());
        if done {
            self.close(rng);
        }
    }

    fn close(&mut self, rng: &mut fastrand::Rng) {
        let Some(card) = self.card.take() else {
            return;
        };
        self.emit(Event::CardClosed);
        if let Origin::Card(id) = &card.origin {
            self.record_outcome(id, card.resolution.clone());
        }
        // An item is used up for the turn once it has been used, not when it was backed out of.
        if let Some(serial) = self.using.take()
            && !card.resolution.is_cancelled()
        {
            self.ledger.record(crate::piles::Act::Use, &[serial]);
        }
        if let Origin::Card(id) = &card.origin
            && card.resolution.face().item.is_none()
        {
            self.decks.discard(id);
        }
        // The haunt roll comes last in a turn, which passes on once it is put away.
        if let Origin::HauntRoll(omen) = &card.origin {
            self.finish_haunt_roll(omen, &card.resolution, rng);
            self.next_turn(rng);
        }
        self.advance(rng);
    }

    fn lasting<T>(&mut self, rule: T) -> Option<Lasting<T>> {
        let face = self.card.as_ref()?.resolution.face();
        let (name, text) = (face.name.clone(), face.text.clone());
        let icon = face.icon.clone();
        self.next_id += 1;
        Some(Lasting {
            id: self.next_id,
            name,
            text,
            icon,
            printed: false,
            token: None,
            attempts: 0,
            rule,
        })
    }

    fn carry_out(&mut self, command: Command, drawer: usize, rng: &mut fastrand::Rng) {
        let Command { member, kind } = command;
        let origin = self.card.as_ref().map(|card| card.origin.clone());
        match kind {
            CommandKind::Move(to) => self.move_member(member, to, rng),
            CommandKind::Moves(amount) => {
                if member == self.active {
                    self.moves_left += amount;
                    self.refresh_reach();
                }
            }
            CommandKind::EndTurn => self.turn_over |= member == self.active,
            CommandKind::Draw(kind) => {
                // Ahead of anything else that is waiting.
                self.queue.push_front(Source::Draw {
                    kind,
                    member,
                    room: None,
                });
            }
            CommandKind::AddFixture(rule) => {
                if let Some((at, fixture)) = self.room_of(drawer).zip(self.lasting(rule)) {
                    self.fixtures.entry(at).or_default().push(fixture);
                    self.refresh_reach();
                }
            }
            CommandKind::AddCondition(rule) => {
                if let Some(condition) = self.lasting(rule)
                    && let Some(member) = self.party.get_mut(member)
                {
                    member.conditions.push(condition);
                }
            }
            CommandKind::Cure => {
                if let Some(Origin::Condition { id }) = origin
                    && let Some(member) = self.party.get_mut(member)
                {
                    member.conditions.retain(|condition| condition.id != id);
                }
            }
            CommandKind::RemoveFixture => {
                if let Some(Origin::Fixture { at, id }) = origin
                    && let Some(fixtures) = self.fixtures.get_mut(&at)
                {
                    fixtures.retain(|fixture| fixture.id != id);
                    self.refresh_reach();
                }
            }
            CommandKind::Discard(id) => self.decks.discard(&id),
            CommandKind::ReturnToDeck(id) => self.decks.put_back(&id, rng),
            CommandKind::DropItem { item, room } => {
                // Left in the room named, if it is in the house, else where they stand.
                let at = self.house.find(&room).or_else(|| self.room_of(member));
                let dropped = self.data.card(&item).and_then(Item::from_card);
                match (at, dropped) {
                    (Some(at), Some(dropped)) => self.floors.drop_items(&at, [dropped]),
                    _ => self.decks.discard(&item),
                }
            }
            CommandKind::PlaceToken(id) => {
                if let Some(at) = self.room_of(drawer) {
                    self.place_token(at, &id);
                }
            }
            CommandKind::RemoveToken(id) => {
                let at = match origin {
                    Some(Origin::Fixture { at, .. }) => Some(at),
                    _ => self.room_of(drawer),
                };
                if let Some(at) = at {
                    self.remove_token(at, &id);
                }
            }
            CommandKind::UseToken(id) => self.use_token(member, &id),
            CommandKind::MustAttack => {
                self.must_attack |= member == self.active;
            }
            CommandKind::PullCloser(who) => self.pull_closer(member, who),
            CommandKind::PlaceRoom(room) => self.place_room(member, &room, rng),
            CommandKind::DrawRoomUntil(area) => self.draw_room_until(member, area, rng),
            CommandKind::PlaceNextRoom => self.draw_room_until(member, None, rng),
            CommandKind::CrossLink(kind) => self.cross_link(member, kind, rng),
            CommandKind::Stack {
                op: cards::StackOp::Peek,
                stack,
                count,
            } => self.peek_stack(stack, count),
            CommandKind::Stack { op, stack, count } => {
                self.stack_due = Some((op, stack, count));
            }
            CommandKind::AreaRoll {
                stat,
                adjacent,
                outcomes,
            } => self.area_roll(member, stat, adjacent, outcomes),
            CommandKind::Script(id) => {
                if let Some(rest) = id.strip_prefix(super::actions::ROLLED) {
                    self.action_rolled(rest, member, rng);
                } else if let Some(rest) = id.strip_prefix(super::rolls::ROLLED) {
                    self.script_rolled(rest, member, rng);
                } else {
                    self.card_script(&id, member, rng);
                }
            }
            CommandKind::StopMoving => {
                if member == self.active {
                    self.stop_moving();
                }
            }
            CommandKind::MoveToRoom(room) => self.move_to_room(member, &room, rng),
        }
    }

    /// Says that something a card asked for cannot be carried out yet. The game goes on
    /// without it.
    pub(super) fn not_yet(&mut self, what: &str) {
        tracing::warn!(what, "not implemented yet");
        if let Some(card) = &mut self.card {
            card.resolution.note(format!("{what}: not implemented yet"));
        }
    }

    /// Puts a token in a room, with whatever someone there can do with it.
    pub fn place_token(&mut self, at: (Area, Pos), id: &str) {
        let Some(token) = self.data.token(id).cloned() else {
            tracing::warn!(id, "no such token");
            return;
        };
        self.tokens.entry(at).or_default().push(id.to_owned());
        if let Some(rule) = token.use_ {
            self.next_id += 1;
            let lasting = Lasting {
                id: self.next_id,
                name: token.name.clone(),
                text: token.text.clone().unwrap_or_default(),
                icon: Some(token.id.clone()),
                printed: false,
                token: Some(token.id.clone()),
                attempts: 0,
                rule,
            };
            self.fixtures.entry(at).or_default().push(lasting);
        }
        self.refresh_reach();
    }

    /// Takes a token away from a room, with what it let people do.
    pub fn remove_token(&mut self, at: (Area, Pos), id: &str) {
        if let Some(tokens) = self.tokens.get_mut(&at)
            && let Some(place) = tokens.iter().position(|token| token == id)
        {
            tokens.remove(place);
        }
        if let Some(fixtures) = self.fixtures.get_mut(&at) {
            fixtures.retain(|fixture| fixture.token.as_deref() != Some(id));
        }
        self.refresh_reach();
    }

    /// Sets off what the token in the member's room lets them do, ahead of anything else.
    fn use_token(&mut self, member: usize, id: &str) {
        let Some(at) = self.room_of(member) else {
            return;
        };
        let fixture = self.fixtures.get(&at).and_then(|fixtures| {
            fixtures
                .iter()
                .find(|fixture| fixture.token.as_deref() == Some(id))
        });
        let Some(fixture) = fixture else {
            return;
        };
        let face = fixture_face(&fixture.name, &fixture.text, &fixture.rule);
        let fixture_id = fixture.id;
        self.used_fixtures.insert(fixture_id);
        self.queue.push_front(Source::Face {
            face: Box::new(face),
            member,
            origin: Origin::Fixture { at, id: fixture_id },
        });
    }

    /// Puts the member in a random room next to this one that can be walked to.
    pub(super) fn drop_adjacent(
        &mut self,
        member: usize,
        area: Area,
        pos: Pos,
        rng: &mut fastrand::Rng,
    ) {
        let next = self
            .house
            .board(area)
            .map(|board| board.adjacent(pos, true))
            .unwrap_or_default();
        if let Some(to) = rng.choice(next) {
            self.drop_into(member, area, to, rng);
        }
    }

    /// Marks as dead anyone whose stats have run out. They leave the board and the turn
    /// order, but what they had can still be looked at.
    pub fn bury(&mut self) {
        self.haunt_rescue();
        let died_before: Vec<bool> = self.party.iter().map(|member| member.dead).collect();
        let mut deaths = Vec::new();
        for index in 0..self.party.len() {
            let Some(member) = self.party.get_mut(index) else {
                continue;
            };
            if member.dead || !member.stats.is_dead() {
                continue;
            }
            tracing::info!(name = %member.name, "has died");
            let name = &member.name;
            deaths.push(match member.stats.dead_stat() {
                Some(stat) => format!("{name} has died: {} ran out", stat.name()),
                None => format!("{name} has died"),
            });
            member.dead = true;
            member.conditions.clear();
            self.leave_belongings(index);
            self.turn_over |= index == self.active;
            // What they were to draw is lost with them; a roll that something waits on is
            // made by someone else, as `open` sees to.
            self.queue.retain(|source| match source {
                Source::Draw { member, .. } => *member != index,
                Source::Face { member, face, .. } => {
                    *member != index || super::rolls::is_roll_card(face)
                }
            });
        }
        // Said on the card, and after it is put away, on the status line.
        for death in &deaths {
            if let Some(card) = &mut self.card {
                card.resolution.note(death.clone());
            }
        }
        if !deaths.is_empty() {
            self.emit(Event::Died(deaths));
            let died: Vec<usize> = (0..self.party.len())
                .filter(|&index| self.party[index].dead && !died_before[index])
                .collect();
            for index in died {
                self.haunt_death(index);
            }
            self.check_haunt_over();
        }
    }

    /// Whether the active character can set off this item of theirs right now.
    pub fn can_use(&self, item: &Item) -> bool {
        if !self.idle()
            || !item.can_use_now(self.haunt_started())
            || self.everyone_dead()
            || self.prevented_from_acting(self.active)
            || self.effects_of(self.active).no_items
            || self
                .ledger
                .allows(crate::piles::Act::Use, &[item.serial()])
                .is_err()
        {
            return false;
        }
        let opens = item.effects.contains(&Effect::OpenDoor);
        let room = self.room_of(self.active);
        !opens || room.is_some_and(|(area, pos)| !self.house.openable_doors(area, pos).is_empty())
    }

    pub fn use_item(&mut self, serial: u32, rng: &mut fastrand::Rng) {
        let member = self.active;
        let item = self
            .party
            .get(member)
            .and_then(|member| member.inventory.get(serial));
        if !item.is_some_and(|item| item.use_ != ItemUse::Passive && self.can_use(item)) {
            return;
        }
        // The Spirit Board is only used before moving during a turn.
        if self.stepped && item.is_some_and(|item| item.id == "spirit_board_card") {
            self.emit(Event::Notice(
                "The Spirit Board can only be used before you move.".to_owned(),
            ));
            return;
        }
        self.open_item(serial, false, rng);
    }

    /// Opens the card of a held item, as when it is used, or with `check_only` just the
    /// check a weapon makes before an attack.
    pub(super) fn open_item(&mut self, serial: u32, check_only: bool, rng: &mut fastrand::Rng) {
        let member = self.active;
        let (lethal, mods) = (self.haunt_started(), self.dice_mods_all());
        let mut party = Party {
            members: &mut self.party,
            lethal,
            house: &self.house,
            room_cards: &self.room_cards,
            omens: self.omens_drawn,
            mods: &mods,
        };
        let opened = if check_only {
            Resolution::check_item(member, serial, &mut party, rng)
        } else {
            Resolution::use_item(member, serial, &mut party, rng)
        };
        let Some((resolution, commands)) = opened else {
            return;
        };
        tracing::info!(
            name = self.party.get(member).map(|member| member.name.as_str()),
            card = %resolution.face().name,
            "card opened"
        );
        self.using = Some(serial);
        self.card = Some(OpenCard {
            resolution,
            origin: Origin::Other,
            thrown: 0,
        });
        self.emit(Event::ItemUsed);
        self.emit(Event::CardOpened);
        self.follow_up(member, commands, rng);
    }

    /// Takes a pick on the map as the one the open card is waiting for. Anything else
    /// is ignored.
    /// Takes a pick made by this explorer's player. Where the elevator goes is the traitor's
    /// to pick when a hero moves it (see [`Game::elevator_chooser`]); anyone else's pick
    /// of that is refused.
    pub fn pick_by(&mut self, chooser: usize, pick: Pick, rng: &mut fastrand::Rng) {
        if matches!(pick, Pick::Spot(..))
            && let Some(expected) = self.who_picks()
            && expected != chooser
        {
            let name = self
                .party
                .get(expected)
                .map_or("The traitor", |m| m.name.as_str());
            self.emit(Event::Notice(format!(
                "Only {name}, the traitor, chooses where the elevator goes"
            )));
            return;
        }
        self.pick_target(pick, rng);
    }

    pub(super) fn pick_target(&mut self, pick: Pick, rng: &mut fastrand::Rng) {
        // Rooms the board decides on, which are for whoever the card is acting on.
        if let Pick::Room(area, pos) = pick {
            match self.pick_listed((area, pos), rng) {
                Some(true) => return self.answer(Answer::Targeted, rng),
                Some(false) => return,
                None => {}
            }
        }
        let member = self.card.as_ref().and_then(|card| card.resolution.member());
        let Some((index, here)) = member.and_then(|index| Some((index, self.room_of(index)?)))
        else {
            return;
        };
        match (self.targeting(), pick) {
            (Some(Target::Room { area: onto, .. }), Pick::Room(area, pos)) => {
                let on = onto.unwrap_or(here.0);
                let board = self.house.board(area);
                if area != on || board.is_none_or(|board| board.room(pos).is_none()) {
                    return;
                }
                if onto.is_some() {
                    // Another floor is fallen to, not walked to.
                    self.drop_into(index, area, pos, rng);
                } else if let Some(target) = self.cell_in(index, area, pos, rng) {
                    self.send(index, target);
                    self.arrive(index, area, pos);
                }
            }
            (Some(Target::AnyRoom), Pick::Room(area, pos)) => {
                let placed = self
                    .house
                    .board(area)
                    .is_some_and(|board| board.room(pos).is_some());
                if !placed {
                    return;
                }
                self.drop_into(index, area, pos, rng);
            }
            (Some(Target::NewRoom(area)), Pick::NewRoom(on, pos)) => {
                let Some(turns) = Some(on)
                    .filter(|&on| on == area)
                    .and_then(|_| self.falling_turns_at(area, pos))
                else {
                    return;
                };
                let Some(falling) = self.falling.clone() else {
                    return;
                };
                let placement = Placement { area, pos, turns };
                match self
                    .house
                    .place_in(&self.data, &falling.tile, placement, rng)
                {
                    Ok(changed) => {
                        self.falling = None;
                        self.landed(index, area, pos, &changed, rng);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "cannot put the room there");
                        return;
                    }
                }
            }
            (Some(Target::Doorway), Pick::Doorway(side)) => {
                match self.house.open_door(&self.data, here.0, here.1, side, rng) {
                    Ok(changed) => {
                        self.emit(Event::RoomsChanged(vec![(here.0, changed)]));
                        self.resettle((here.0, changed), rng);
                        self.refresh_reach();
                    }
                    Err(error) => {
                        tracing::warn!(%error, "cannot open the door");
                        self.answer(Answer::Cancel, rng);
                        return;
                    }
                }
            }
            (Some(Target::Spot(areas)), Pick::Spot(area, pos)) => {
                let from = self.spot_source(here);
                let areas = self.spot_areas(&areas, from);
                let spots = self.house.spots_for(from, &areas);
                let Some(&(area, pos, turns)) = spots
                    .iter()
                    .find(|&&(spot_area, spot_pos, _)| (spot_area, spot_pos) == (area, pos))
                else {
                    return;
                };
                match self
                    .house
                    .move_room(&self.data, from, (area, pos, turns), rng)
                {
                    Ok(changed) => {
                        if self.haunt_started() {
                            self.villains.move_elevator();
                        }
                        self.moved_room(from, (area, pos), &changed, rng);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "cannot move the room");
                        self.answer(Answer::Cancel, rng);
                        return;
                    }
                }
            }
            _ => return,
        }
        self.answer(Answer::Targeted, rng);
    }

    /// The floors a room can be moved to. A card that moves a room on its own floor (What
    /// the ...?) goes to another floor if there is no place left on this one.
    pub fn spot_areas(&self, areas: &[Area], from: (Area, Pos)) -> Vec<Area> {
        let relocates = self.card.as_ref().is_some_and(|card| {
            card.resolution
                .face()
                .effects
                .contains(&Effect::RelocateRoom)
        });
        if relocates && self.house.spots_for(from, areas).is_empty() {
            return house::AREAS
                .into_iter()
                .filter(|&area| area != from.0 && self.haunt_area_open(area))
                .collect();
        }
        areas
            .iter()
            .copied()
            .filter(|&area| self.haunt_area_open(area))
            .collect()
    }

    /// The room that the open card is about moving: the one with the fixture being used,
    /// or else the room `here`.
    pub fn spot_source(&self, here: (Area, Pos)) -> (Area, Pos) {
        match self.card.as_ref().map(|card| &card.origin) {
            Some(Origin::Fixture { at, .. }) => *at,
            _ => here,
        }
    }
}
