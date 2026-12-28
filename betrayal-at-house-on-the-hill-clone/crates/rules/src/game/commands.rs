//! What cards ask the game to do with rooms, links between rooms, stacks and monsters.

use crate::haunt::Role;
use cards::Target;
use data::{Area, CardKind, LinkKind, LinkTo, Outcome, Pulled, Stat};
use house::{Placement, Pos};

use super::{Event, Game, Origin, Source};

use super::{Ask, Foe};

const PULL: &str = "spirit_board_pull";

/// A way from one room to another that is not by doors or stairs: secret stairs, a secret
/// passage, a wall switch. Each end has a token of its kind.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Link {
    pub kind: LinkKind,
    pub a: (Area, Pos),
    pub b: (Area, Pos),
    /// Who has not yet crossed it for free: whoever made it can use it at once, even with no
    /// movement left.
    pub free_for: Option<usize>,
}

impl Link {
    /// The token that marks each end.
    pub fn token(kind: LinkKind) -> &'static str {
        match kind {
            LinkKind::SecretStairs => "secret_stairs_token",
            LinkKind::SecretPassage => "secret_passage_token",
            LinkKind::WallSwitch => "wall_switch_token",
            LinkKind::Slide => "slide_token",
        }
    }

    pub fn name(&self) -> &'static str {
        match self.kind {
            LinkKind::SecretStairs => "secret stairs",
            LinkKind::SecretPassage => "secret passage",
            LinkKind::WallSwitch => "wall switch",
            LinkKind::Slide => "slide",
        }
    }

    /// The other end, if `at` is one of them.
    pub fn other(&self, at: (Area, Pos)) -> Option<(Area, Pos)> {
        if at == self.a {
            Some(self.b)
        } else if at == self.b {
            Some(self.a)
        } else {
            None
        }
    }
}

impl Game {
    fn rooms_on(&self, area: Area) -> Vec<(Area, Pos)> {
        self.house
            .board(area)
            .map(|board| board.rooms().map(|(pos, _)| (area, pos)).collect())
            .unwrap_or_default()
    }

    /// Puts a room that has been taken from the stack in the first place it fits, and the
    /// member in it.
    fn put_and_enter(
        &mut self,
        member: usize,
        tile: house::Tile,
        area: Area,
        rng: &mut fastrand::Rng,
    ) -> bool {
        let spots = self.house.spots_in(&tile, area);
        let Some(&(pos, turns)) = spots.first() else {
            self.house.return_tile(tile);
            return false;
        };
        match self
            .house
            .place_in(&self.data, &tile, Placement { area, pos, turns }, rng)
        {
            Ok(changed) => {
                self.made_again(&changed, rng);
                self.add_rules(area, pos);
                self.discoverers.insert((area, pos), member);
                self.events.push(Event::RoomPlaced { area, pos });
                self.drop_into(member, area, pos, rng);
                true
            }
            Err(error) => {
                tracing::warn!(%error, "cannot put the room there");
                self.house.return_tile(tile);
                false
            }
        }
    }

    /// Puts the room with this id in the house if it is not there (searching the stack for
    /// it), and the member in it.
    pub(super) fn place_room(&mut self, member: usize, room: &str, rng: &mut fastrand::Rng) {
        if self.house.find(room).is_some() {
            self.move_to_room(member, room, rng);
            return;
        }
        let Some(tile) = self.house.take_tile(room, rng) else {
            return;
        };
        let area = tile.areas.first().copied().unwrap_or(Area::GroundFloor);
        if !self.put_and_enter(member, tile, area, rng) {
            self.not_yet(&format!("Nowhere to put the {room}"));
        }
    }

    /// Draws tiles until one is for the floor (the member's own if none is named), puts it in
    /// the house and the member in it. With none left, the member goes to the Entrance Hall.
    pub(super) fn draw_room_until(
        &mut self,
        member: usize,
        area: Option<Area>,
        rng: &mut fastrand::Rng,
    ) {
        let Some(area) = area.or_else(|| self.room_of(member).map(|at| at.0)) else {
            return;
        };
        let placed = self
            .house
            .draw_anywhere(area, rng)
            .is_some_and(|tile| self.put_and_enter(member, tile, area, rng));
        if !placed {
            self.move_to_room(member, "entrance_hall", rng);
        }
    }

    /// Where a link of this kind from the room `from` could lead.
    pub(super) fn link_ends(
        &self,
        kind: LinkKind,
        to: LinkTo,
        from: (Area, Pos),
    ) -> Vec<(Area, Pos)> {
        let wanted: Vec<Area> = match to {
            LinkTo::Any => house::AREAS.to_vec(),
            LinkTo::OtherFloor => house::AREAS
                .into_iter()
                .filter(|&area| area != from.0)
                .collect(),
            LinkTo::Upper => vec![Area::SecondFloor],
            LinkTo::Ground => vec![Area::GroundFloor],
            LinkTo::Basement => vec![Area::Basement],
            LinkTo::OtherSide => Vec::new(),
        };
        if kind == LinkKind::WallSwitch || to == LinkTo::OtherSide {
            // A room next to this one, through a wall: no door between them.
            let Some(board) = self.house.board(from.0) else {
                return Vec::new();
            };
            let doors = board.adjacent(from.1, true);
            return board
                .adjacent(from.1, false)
                .into_iter()
                .filter(|pos| !doors.contains(pos))
                .map(|pos| (from.0, pos))
                .collect();
        }
        wanted
            .into_iter()
            .flat_map(|area| self.rooms_on(area))
            .filter(|&at| at != from)
            .collect()
    }

    /// The rooms that can be picked for the target the open card is waiting on, when it is
    /// one of rooms that follow from the board: where a link's other end goes, the rooms
    /// that can be gone to, and the room beside the one who moves. Nothing for any other.
    pub fn target_rooms(&self) -> Vec<(Area, Pos)> {
        let Some(card) = &self.card else {
            return Vec::new();
        };
        let mover = card.resolution.acting();
        let open = |at: &(Area, Pos)| self.haunt_area_open(at.0);
        match self.targeting() {
            Some(Target::Link { kind, to }) => self
                .room_of(mover)
                .map(|from| self.link_ends(kind, to, from))
                .unwrap_or_default(),
            Some(Target::OneOf(rooms)) => rooms
                .iter()
                .filter_map(|room| self.house.find(room))
                .filter(open)
                .collect(),
            Some(Target::Explorer) => {
                let mut rooms: Vec<(Area, Pos)> = Vec::new();
                for other in 0..self.party.len() {
                    if other == mover || self.party[other].dead || self.role(other) == Role::Traitor
                    {
                        continue;
                    }
                    if let Some(at) = self.room_of(other)
                        && open(&at)
                        && !rooms.contains(&at)
                    {
                        rooms.push(at);
                    }
                }
                rooms
            }
            Some(Target::Adjacent { who }) => {
                let Some((area, pos)) = self.room_of(who.unwrap_or(mover)) else {
                    return Vec::new();
                };
                self.house
                    .board(area)
                    .map(|board| board.adjacent(pos, true))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|pos| (area, pos))
                    .filter(open)
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Carries out the pick of a room for a target that [`Game::target_rooms`] lists, if it
    /// is one of them. Whether it was.
    pub(super) fn pick_listed(
        &mut self,
        (area, pos): (Area, Pos),
        rng: &mut fastrand::Rng,
    ) -> Option<bool> {
        let target = self.targeting()?;
        let mover = self.card.as_ref()?.resolution.acting();
        if !matches!(
            target,
            Target::Link { .. } | Target::OneOf(_) | Target::Explorer | Target::Adjacent { .. }
        ) {
            return None;
        }
        if !self.target_rooms().contains(&(area, pos)) {
            return Some(false);
        }
        match target {
            Target::Link { kind, .. } => {
                let from = self.room_of(mover)?;
                self.add_link_to(mover, kind, from, (area, pos));
            }
            Target::Adjacent { who } => self.drop_into(who.unwrap_or(mover), area, pos, rng),
            _ => self.drop_into(mover, area, pos, rng),
        }
        Some(true)
    }

    /// Makes a link from one room to another, with a token at each end.
    pub(super) fn add_link_to(
        &mut self,
        member: usize,
        kind: LinkKind,
        from: (Area, Pos),
        end: (Area, Pos),
    ) {
        let token = Link::token(kind);
        self.place_token(from, token);
        self.place_token(end, token);
        self.links.push(Link {
            kind,
            a: from,
            b: end,
            free_for: Some(member),
        });
        let name = self.links.last().map_or("link", Link::name);
        self.events.push(Event::Notice(format!(
            "A {name} joins {} and {}",
            self.room_name(from.0, from.1),
            self.room_name(end.0, end.1)
        )));
        self.events.push(Event::RoomsChanged(vec![from, end]));
    }

    /// The links the active character could take from their room, with where each goes.
    pub fn links_here(&self) -> Vec<(usize, (Area, Pos))> {
        if !self.idle() || self.prevented_from_acting(self.active) {
            return Vec::new();
        }
        let Some(here) = self.room_of(self.active) else {
            return Vec::new();
        };
        self.links
            .iter()
            .enumerate()
            // A wall switch is used by rolling, with its token's button.
            .filter(|(_, link)| link.kind != LinkKind::WallSwitch)
            .filter(|(_, link)| link.free_for == Some(self.active) || self.moves_left >= 1)
            .filter_map(|(place, link)| link.other(here).map(|there| (place, there)))
            .collect()
    }

    /// Takes the link at this place from the active character's room: one space of movement,
    /// unless they made it just now.
    pub fn take_link(&mut self, place: usize, rng: &mut fastrand::Rng) {
        let Some(&(_, there)) = self.links_here().iter().find(|(each, _)| *each == place) else {
            return;
        };
        let active = self.active;
        let free = self.links[place].free_for == Some(active);
        if free {
            self.links[place].free_for = None;
        } else {
            self.moves_left -= 1;
        }
        let kind = self.links[place].kind;
        self.drop_into(active, there.0, there.1, rng);
        if kind == LinkKind::SecretStairs && free {
            // Following the stairs right away draws an event in the new room.
            self.queue.push_back(Source::Draw {
                kind: CardKind::Event,
                member: active,
                room: None,
            });
        }
        self.refresh_reach();
        self.advance(rng);
    }

    /// A wall switch was worked: the member goes through to the other room, which does not
    /// count as a space.
    pub(super) fn cross_link(&mut self, member: usize, kind: LinkKind, rng: &mut fastrand::Rng) {
        let Some(here) = self.room_of(member) else {
            return;
        };
        let there = self
            .links
            .iter()
            .filter(|link| link.kind == kind)
            .find_map(|link| link.other(here));
        if let Some((area, pos)) = there {
            self.drop_into(member, area, pos, rng);
        }
    }

    /// Everyone with the stats in the member's room, and in those next to it through doors
    /// if `adjacent`, rolls `stat` against the outcomes.
    pub(super) fn area_roll(
        &mut self,
        member: usize,
        stat: Stat,
        adjacent: bool,
        outcomes: Vec<Outcome>,
    ) {
        let Some(here) = self.room_of(member) else {
            return;
        };
        let mut rooms = vec![here];
        if adjacent && let Some(board) = self.house.board(here.0) {
            rooms.extend(
                board
                    .adjacent(here.1, true)
                    .into_iter()
                    .map(|pos| (here.0, pos)),
            );
        }
        let blown: Vec<(data::Area, house::Pos)> = rooms.iter().map(|&(a, p)| (a, p)).collect();
        self.haunt_blast(&blown);
        // The explorers roll as a card of their own, one after another.
        let hit: Vec<usize> = (0..self.party.len())
            .filter(|&other| !self.party[other].dead)
            .filter(|&other| self.room_of(other).is_some_and(|at| rooms.contains(&at)))
            .collect();
        for other in hit.into_iter().rev() {
            let face = cards::check_face("Blast", "Everyone nearby rolls.", stat, outcomes.clone());
            self.queue.push_front(Source::Face {
                face: Box::new(face),
                member: other,
                origin: Origin::Other,
            });
        }
        // The monsters roll their own dice, and are beaten by what would hurt.
        let source = self
            .card
            .as_ref()
            .and_then(|card| card.resolution.face().icon.clone());
        let monsters: Vec<u32> = self
            .monsters
            .iter()
            .filter(|each| !each.monster.dead && rooms.contains(&each.at))
            .filter(|each| each.kind.stat(stat).is_some())
            .map(|each| each.monster.token)
            .collect();
        // Each monster rolls its own dice on a card, and is beaten by what would hurt.
        let hurting: u32 = outcomes
            .iter()
            .enumerate()
            .filter(|(_, outcome)| {
                outcome
                    .effects
                    .iter()
                    .any(|effect| matches!(effect, data::Effect::Damage { .. }))
            })
            .fold(0, |mask, (row, _)| mask | 1 << row.min(31));
        let roller = self.villain_roller();
        for token in monsters {
            let dice = self
                .monsters
                .iter()
                .find(|each| each.monster.token == token)
                .and_then(|each| each.kind.stat(stat))
                .unwrap_or(0);
            let name = self.foe_name(super::Foe::Monster(token));
            let key = format!(
                "{}area:{token}:{hurting}:{}",
                super::ENGINE,
                source.as_deref().unwrap_or("-")
            );
            let mut card = super::RollCard::new(key, roller, "Blast", super::RollDice::Fixed(dice))
                .text(format!("{name} rolls its {}.", stat.name()))
                .aidless();
            for outcome in &outcomes {
                card = card.row(outcome.at_least, cards::outcome_text(outcome));
            }
            self.roll_card(card);
        }
    }

    /// Moves the monster a room toward the target.
    fn pull_monster(&mut self, token: u32, target: (Area, Pos)) {
        let Some(at) = self.monster_room(token) else {
            return;
        };
        if let Some(to) = self.step_towards(at, &[target]) {
            self.move_monster(token, to);
        }
        self.events.push(Event::MonstersChanged);
    }

    /// Asks the traitor which monster the Spirit Board brings closer next.
    fn ask_pull(&mut self, traitor: usize) {
        let Some((tokens, _)) = &self.pulling else {
            return;
        };
        if tokens.is_empty() {
            self.pulling = None;
            return;
        }
        let mut options: Vec<String> = tokens
            .iter()
            .map(|&token| {
                let room = self
                    .monster_room(token)
                    .map(|(area, pos)| self.room_title(area, pos))
                    .unwrap_or_default();
                format!("{} in the {room}", self.foe_name(Foe::Monster(token)))
            })
            .collect();
        options.push("All of them".to_owned());
        options.push("No more".to_owned());
        self.ask(traitor, PULL, "Which monster comes closer?", options);
    }

    /// Takes the answer to that question. `false` if it was another.
    pub(super) fn pull_answer(&mut self, ask: &Ask, option: usize) -> bool {
        if ask.key != PULL {
            return false;
        }
        let Some((mut tokens, target)) = self.pulling.take() else {
            return true;
        };
        if option < tokens.len() {
            let token = tokens.remove(option);
            self.pull_monster(token, target);
            self.pulling = Some((tokens, target));
            self.ask_pull(ask.chooser);
        } else if option == tokens.len() {
            for token in tokens {
                self.pull_monster(token, target);
            }
        }
        true
    }

    /// Moves heroes or monsters one room closer to the member.
    pub(super) fn pull_closer(&mut self, member: usize, who: Pulled) {
        let Some(target) = self.room_of(member) else {
            return;
        };
        match who {
            Pulled::Heroes => {
                for other in 0..self.party.len() {
                    let hero = !self.party[other].dead
                        && other != member
                        && self.role(other) == crate::haunt::Role::Hero;
                    let impeded = self.party[other]
                        .conditions
                        .iter()
                        .any(|condition| condition.rule.movement.is_some());
                    if !hero || impeded {
                        continue;
                    }
                    let Some(at) = self.room_of(other) else {
                        continue;
                    };
                    if let Some((area, pos)) = self.step_towards(at, &[target])
                        && let Some(mob) = self.party.get(other)
                    {
                        let _ = mob;
                        self.pull_member(other, area, pos);
                    }
                }
            }
            Pulled::Monsters => {
                let tokens: Vec<u32> = self
                    .monsters
                    .iter()
                    .filter(|each| !each.monster.dead)
                    .map(|each| each.monster.token)
                    .collect();
                // With a traitor, they say which of the monsters come.
                let traitor = self.traitor().filter(|&traitor| !self.party[traitor].dead);
                match traitor {
                    Some(traitor) => {
                        self.pulling = Some((tokens, target));
                        self.ask_pull(traitor);
                    }
                    None => {
                        for token in tokens {
                            self.pull_monster(token, target);
                        }
                    }
                }
            }
        }
    }

    /// Moves an explorer into a neighbouring room at once.
    fn pull_member(&mut self, member: usize, area: Area, pos: Pos) {
        let mut rng = fastrand::Rng::with_seed(member as u64 + 1);
        self.drop_into(member, area, pos, &mut rng);
    }

    /// Looks at the top cards of a stack, saying what they are.
    pub(super) fn peek_stack(&mut self, stack: data::StackKind, count: u32) {
        let count = count as usize;
        let mut seen: Vec<String> = Vec::new();
        let kinds = match stack {
            data::StackKind::Event => vec![CardKind::Event],
            data::StackKind::Item => vec![CardKind::Item],
            data::StackKind::Omen => vec![CardKind::Omen],
            data::StackKind::Any => vec![CardKind::Event, CardKind::Item, CardKind::Omen],
            data::StackKind::ItemOrEvent => vec![CardKind::Event, CardKind::Item],
            data::StackKind::Room => Vec::new(),
        };
        for kind in kinds {
            let top = self.decks.peek(kind, count);
            let names: Vec<String> = top
                .into_iter()
                .filter_map(|id| self.data.card(id).map(|card| card.name().to_owned()))
                .collect();
            if !names.is_empty() {
                seen.push(format!("{kind:?}s: {}", names.join(", ")));
            }
        }
        if matches!(stack, data::StackKind::Room | data::StackKind::Any) {
            let tiles: Vec<(String, String)> = self
                .house
                .peek_tiles(count)
                .map(|tile| (tile.room.clone(), tile.name.clone()))
                .collect();
            if !tiles.is_empty() {
                let names: Vec<&str> = tiles.iter().map(|(_, name)| name.as_str()).collect();
                seen.push(format!("Rooms: {}", names.join(", ")));
            }
            if let Some(card) = &mut self.card {
                for (id, _) in tiles {
                    card.resolution.peek_room(id);
                }
            }
        }
        let text = format!("You see, on top: {}", seen.join("; "));
        if let Some(card) = &mut self.card {
            card.resolution.note(text);
        }
    }
}
