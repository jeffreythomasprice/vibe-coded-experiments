//! Haunt 8, Wail of the Banshee. The Banshee goes by the dice; the traitor makes the
//! choices the book leaves to them, a question at a time.

use data::{Area, DamageKind, Stat};
use house::Pos;
use rooms::Side;

use super::{Room, by_distance};
use crate::game::{Game, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

const GO: &str = "banshee_go";
const ASIDE: &str = "banshee_aside";
const FACE: &str = "banshee_face";
const MOVES: &str = "banshee_moves:";
const HOW: &str = "banshee_how:";
const WAIL: &str = "banshee_wail:";
const HURT: &str = "banshee_hurt:";
const BELOW: &str = "below_collapsed_room_token";
const SIDES: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

/// The Banshee part of the way through its move.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Walk {
    token: u32,
    left: u32,
    mode: u32,
    heading: Option<Side>,
    /// Where it has already been asked about another way on.
    asked: Option<Room>,
    /// Whom its wail has reached this move.
    wailed: Vec<usize>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Banshee {
    walk: Option<Walk>,
}

/// The sides a turn to the left, straight on and a turn to the right of a heading.
fn turns(heading: Side) -> [Side; 4] {
    let at = SIDES.iter().position(|&side| side == heading).unwrap_or(0);
    let turned = |by: usize| SIDES[(at + by) % 4];
    // Left, straight, right and back.
    [turned(3), turned(0), turned(1), turned(2)]
}

fn side_to(from: Room, to: Room) -> Option<Side> {
    SIDES
        .into_iter()
        .find(|&side| from.0 == to.0 && from.1.neighbor(side) == to.1)
}

impl Banshee {
    /// The way it goes on, keeping to the turn it rolled.
    fn next(
        game: &Game,
        from: Room,
        heading: Side,
        mode: u32,
        rng: &mut fastrand::Rng,
    ) -> Option<(Room, Side)> {
        let [left, straight, right, back] = turns(heading);
        let order = match mode {
            1 => [left, straight, right, back],
            3 => [right, straight, left, back],
            // Straight on, and with only a turn to make it is left to chance.
            _ if rng.bool() => [straight, left, right, back],
            _ => [straight, right, left, back],
        };
        let beside = game.rooms_beside(from, false);
        order.into_iter().find_map(|side| {
            beside
                .iter()
                .copied()
                .find(|&(area, pos): &(Area, Pos)| area == from.0 && pos == from.1.neighbor(side))
                .map(|room| (room, side))
        })
    }

    /// The rooms it can be sent to from here that do not lie beside it: by stairs, chutes,
    /// passages, and down from the Gallery.
    fn other_ways(game: &Game, from: Room) -> Vec<Room> {
        let mut ways: Vec<Room> = game
            .rooms_beside(from, false)
            .into_iter()
            .filter(|&room| side_to(from, room).is_none())
            .collect();
        match game.room_name(from.0, from.1).as_str() {
            "gallery" => ways.extend(game.house.find("ballroom")),
            // Where someone has fallen to, once anyone has.
            "collapsed_room" => ways.extend(
                game.tokens
                    .iter()
                    .filter(|(_, tokens)| tokens.iter().any(|token| token == BELOW))
                    .map(|(&room, _)| room),
            ),
            _ => {}
        }
        ways
    }

    fn wail(game: &mut Game, room: Room, walk: &mut Walk) {
        for member in 0..game.party.len() {
            let spared =
                game.role(member) != Role::Hero && game.held(member, "spirit_board_card") > 0;
            if game.party[member].dead
                || game.room_of(member) != Some(room)
                || spared
                // While the traitor steers it, its wail reaches each only once.
                || (walk.mode == 4 && walk.wailed.contains(&member))
            {
                continue;
            }
            walk.wailed.push(member);
            game.roll_card(
                RollCard::new(
                    format!("{WAIL}{member}"),
                    member,
                    "The Banshee wails",
                    RollDice::Trait(Stat::Sanity, 0),
                )
                .text("A high roll drowns out the wail: 6+ and you hear it with 1 die of mental damage, 3-5 with 2 dice, less with 4 dice.")
                .row(6, "A faint wail (1 die)")
                .row(3, "A piercing wail (2 dice)")
                .row(0, "A deafening wail (4 dice)"),
            );
        }
    }

    /// Someone's Sanity roll against the wail is in: the damage dice are rolled next.
    fn wailed(game: &mut Game, member: usize, row: usize) {
        let dice = match row {
            0 => 1,
            1 => 2,
            _ => 4,
        };
        let roller = game.villain_roller();
        let name = game.name_of(member);
        game.roll_card(
            RollCard::new(
                format!("{HURT}{member}"),
                roller,
                "The wail's damage",
                RollDice::Fixed(dice),
            )
            .text(format!("{name} takes the total as mental damage."))
            .total(),
        );
    }

    fn enter(game: &mut Game, walk: &mut Walk, to: Room) {
        game.move_monster(walk.token, to);
        walk.left = walk.left.saturating_sub(1);
        Self::wail(game, to, walk);
    }

    /// Goes on until the move is done or the traitor has a choice to make.
    fn carry_on(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let Some(traitor) = game.traitor() else {
            self.walk = None;
            return;
        };
        while let Some(walk) = self.walk.as_mut() {
            let Some(at) = game.monster_room(walk.token).filter(|_| walk.left > 0) else {
                break;
            };
            if walk.mode == 0 {
                let rooms = by_distance(game, at, None)
                    .into_iter()
                    .filter(|&(distance, _)| distance <= 8)
                    .map(|(_, room)| room)
                    .collect();
                game.ask_room(traitor, GO, "Put the Banshee where?", rooms, Vec::new());
                return;
            }
            let Some(heading) = walk.heading.filter(|_| walk.mode != 4) else {
                let rooms = game.rooms_beside(at, false);
                if rooms.is_empty() {
                    break;
                }
                let prompt = format!("Where does the Banshee go? ({} to move)", walk.left);
                game.ask_room(traitor, GO, &prompt, rooms, Vec::new());
                return;
            };
            let ways = Self::other_ways(game, at);
            if !ways.is_empty() && walk.asked != Some(at) {
                walk.asked = Some(at);
                let mut options = vec!["Keep on".to_owned()];
                options.extend(
                    ways.iter()
                        .map(|&(area, pos)| format!("Go to the {}", game.room_title(area, pos))),
                );
                game.ask(traitor, ASIDE, "The Banshee may go another way", options);
                return;
            }
            let Some((to, side)) = Self::next(game, at, heading, walk.mode, rng) else {
                break;
            };
            walk.heading = Some(side);
            Self::enter(game, walk, to);
        }
        self.walk = None;
    }

    /// Asks which way it faces where a stair or passage has brought it out.
    fn ask_facing(game: &mut Game) {
        if let Some(traitor) = game.traitor() {
            let options = ["North", "East", "South", "West"].map(str::to_owned);
            game.ask(
                traitor,
                FACE,
                "Which way does the Banshee face?",
                options.to_vec(),
            );
        }
    }
}

impl HauntScript for Banshee {
    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        let roller = game.villain_roller();
        game.roll_card(
            RollCard::new(
                format!("{MOVES}{token}"),
                roller,
                "The Banshee's move",
                RollDice::Fixed(8),
            )
            .text("The total is how many rooms the Banshee moves.")
            .total(),
        );
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if let Some(token) = key.strip_prefix(MOVES).and_then(|s| s.parse::<u32>().ok()) {
            if total == 0 {
                return;
            }
            let roller = game.villain_roller();
            game.roll_card(
                RollCard::new(
                    format!("{HOW}{token}:{total}"),
                    roller,
                    "How it moves",
                    RollDice::Fixed(2),
                )
                .text("The total says how the Banshee moves: 0 it goes anywhere within 8 rooms, 1-3 it is steered by the traitor's player, 4 it flies straight through.")
                .total(),
            );
        } else if let Some(rest) = key.strip_prefix(HOW) {
            let mut parts = rest.split(':').map(|part| part.parse::<u32>().ok());
            if let (Some(Some(token)), Some(Some(left))) = (parts.next(), parts.next()) {
                self.walk = Some(Walk {
                    token,
                    left,
                    mode: total,
                    heading: None,
                    asked: None,
                    wailed: Vec::new(),
                });
                self.carry_on(game, rng);
            }
        } else if let Some(member) = key.strip_prefix(WAIL).and_then(|s| s.parse::<usize>().ok()) {
            Self::wailed(game, member, row);
        } else if let Some(member) = key.strip_prefix(HURT).and_then(|s| s.parse::<usize>().ok()) {
            game.damage(member, DamageKind::Mental, total);
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        to: (Area, Pos),
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        let Some(walk) = self.walk.as_mut().filter(|_| key == GO) else {
            return;
        };
        let Some(from) = game.monster_room(walk.token) else {
            return;
        };
        if walk.mode == 0 {
            // It passes through nothing on the way.
            walk.left = 1;
            Self::enter(game, walk, to);
        } else {
            walk.heading = side_to(from, to);
            walk.asked = None;
            let aside = walk.heading.is_none();
            if aside {
                walk.asked = Some(to);
                walk.heading = Some(Side::North);
            }
            Self::enter(game, walk, to);
            if aside && walk.left > 0 && walk.mode != 4 {
                Self::ask_facing(game);
                return;
            }
        }
        self.carry_on(game, rng);
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        let Some(walk) = self.walk.as_mut() else {
            return;
        };
        match key {
            ASIDE => {
                let way = option.checked_sub(1).and_then(|place| {
                    let at = game.monster_room(walk.token)?;
                    Self::other_ways(game, at).get(place).copied()
                });
                if let Some(to) = way {
                    walk.asked = Some(to);
                    Self::enter(game, walk, to);
                    if walk.left > 0 {
                        Self::ask_facing(game);
                        return;
                    }
                }
            }
            FACE => walk.heading = SIDES.get(option).copied(),
            _ => return,
        }
        self.carry_on(game, rng);
    }
}
