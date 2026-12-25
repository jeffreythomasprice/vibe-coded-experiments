//! Where in a room its tokens and item pile stand, and the figures of the tokens that
//! walk. Haunts go on moving the tokens in `Game::tokens`; the figures follow them.

use std::collections::{HashMap, HashSet};

use data::{Area, Placement, TokenShown};
use house::{Location, Pos};
use mobs::{Mob, MobKind};
use rooms::{ROOM_SIZE, Side};

use super::Game;

/// Something that stands on the floor of a room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Object {
    /// A token, by its id.
    Token(String),
    /// The items lying in the room.
    Pile,
}

/// An object, how many of it there are, and the cell they stand on.
#[derive(Debug, Clone)]
pub struct Standing {
    pub object: Object,
    pub count: usize,
    pub cell: Location,
}

/// The figure of one token that walks and idles.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct TokenFigure {
    /// The id of the token it is.
    pub token: String,
    /// The room it is in, or on the way to.
    pub at: (Area, Pos),
    pub mob: Mob,
}

impl Game {
    /// How the map shows a token.
    pub fn token_shown(&self, id: &str) -> TokenShown {
        self.data
            .token(id)
            .map_or(TokenShown::Wall, |token| token.shown)
    }

    /// The floor tokens of a room in the order they were put there, then its item pile,
    /// each with its cell: near the middle, clear of doorways and of each other.
    pub fn objects_in(&self, at: (Area, Pos)) -> Vec<Standing> {
        let mut objects: Vec<(Object, usize)> = Vec::new();
        for id in self.tokens.get(&at).into_iter().flatten() {
            if self.token_shown(id) != TokenShown::Floor {
                continue;
            }
            let object = Object::Token(id.clone());
            match objects.iter_mut().find(|(each, _)| *each == object) {
                Some((_, count)) => *count += 1,
                None => objects.push((object, 1)),
            }
        }
        let pile = self.pile_at(at.0, at.1).len();
        if pile > 0 {
            objects.push((Object::Pile, pile));
        }
        if objects.is_empty() {
            return Vec::new();
        }
        let cells = self.object_spots(at, objects.len());
        objects
            .into_iter()
            .zip(cells)
            .map(|((object, count), cell)| Standing {
                object,
                count,
                cell,
            })
            .collect()
    }

    /// Up to `wanted` cells of a room for objects to stand on.
    fn object_spots(&self, at: (Area, Pos), wanted: usize) -> Vec<Location> {
        let thresholds: HashSet<(u32, u32)> = [Side::North, Side::East, Side::South, Side::West]
            .into_iter()
            .flat_map(Side::threshold_cells)
            .collect();
        let mut cells: Vec<Location> = self.house.standable_cells(at.0, at.1).collect();
        let hidden = self.hidden_cells(at);
        // Twice the distance from the middle of the room, to stay in whole numbers.
        let from_middle = |cell: &Location| {
            let dx = (2 * cell.col + 1).abs_diff(ROOM_SIZE);
            let dy = (2 * cell.row + 1).abs_diff(ROOM_SIZE);
            let in_way = thresholds.contains(&(cell.col, cell.row)) || self.house.is_door(*cell);
            let covered = hidden.contains(&(cell.col, cell.row));
            (in_way, covered, dx * dx + dy * dy, cell.row, cell.col)
        };
        cells.sort_by_key(from_middle);
        let apart = |a: &Location, b: &Location| a.col.abs_diff(b.col).max(a.row.abs_diff(b.row));
        let mut chosen: Vec<Location> = Vec::new();
        // Spread out if the room allows, then wherever is left.
        for space in [2, 1] {
            for cell in &cells {
                if chosen.len() < wanted && chosen.iter().all(|other| apart(cell, other) >= space) {
                    chosen.push(*cell);
                }
            }
        }
        chosen
    }

    /// The cells of a room that furniture standing in front of them, or hanging over them,
    /// hides a fair part of. A tall thing is drawn well above the cells it takes up.
    fn hidden_cells(&self, at: (Area, Pos)) -> HashSet<(u32, u32)> {
        let Some(placed) = self.house.board(at.0).and_then(|board| board.room(at.1)) else {
            return HashSet::new();
        };
        let mut hidden = HashSet::new();
        for thing in &placed.plan.things {
            let Some(made) = self.data.things.iter().find(|each| each.id == thing.id) else {
                continue;
            };
            let hanging = thing.placement == Placement::Ceiling;
            if !hanging && thing.placement != Placement::Floor {
                continue;
            }
            // Its sprite stands on the bottom of its footprint, in the middle of it.
            let [width, height] = made.size.map(|side| side as f32);
            let right = thing.col as f32 + thing.footprint[0] as f32 / 2.0 + width / 2.0;
            let bottom = (thing.row + thing.footprint[1]) as f32;
            let (left, top) = (right - width, bottom - height);
            let overlap = |start: f32, end: f32, cell: u32| {
                (end.min(cell as f32 + 1.0) - start.max(cell as f32)).max(0.0)
            };
            let cells = (0..ROOM_SIZE).flat_map(|row| (0..ROOM_SIZE).map(move |col| (col, row)));
            hidden.extend(cells.filter(|&(col, row)| {
                let in_front = hanging || bottom > row as f32 + 1.0;
                in_front && overlap(left, right, col) * overlap(top, bottom, row) >= 0.25
            }));
        }
        hidden
    }

    /// Every cell that an object stands on. Those wandering keep off them.
    pub(super) fn object_cells(&self) -> HashSet<Location> {
        self.house
            .boards()
            .iter()
            .flat_map(|board| board.rooms().map(|(pos, _)| (board.area(), pos)))
            .flat_map(|at| self.objects_in(at))
            .map(|standing| standing.cell)
            .collect()
    }

    /// Brings the figures into line with the tokens, walking those whose token has moved,
    /// and lets them drift about their rooms.
    pub(super) fn tick_figures(&mut self, dt: f32, rng: &mut fastrand::Rng) {
        let mut wanted: HashMap<(String, (Area, Pos)), usize> = HashMap::new();
        for (&at, ids) in &self.tokens {
            for id in ids {
                if self.token_shown(id) == TokenShown::Figure {
                    *wanted.entry((id.clone(), at)).or_default() += 1;
                }
            }
        }
        if wanted.is_empty() && self.figures.is_empty() {
            return;
        }
        let mut spare = Vec::new();
        let mut kept = Vec::new();
        for figure in std::mem::take(&mut self.figures) {
            match wanted.get_mut(&(figure.token.clone(), figure.at)) {
                Some(count) if *count > 0 => {
                    *count -= 1;
                    kept.push(figure);
                }
                _ => spare.push(figure),
            }
        }
        self.figures = kept;

        let mut taken = self.object_cells();
        taken.extend(
            self.party
                .iter()
                .filter(|member| !member.dead)
                .map(|member| member.mob.destination()),
        );
        taken.extend(
            self.monsters
                .iter()
                .filter_map(|each| each.mob.as_ref().map(Mob::destination)),
        );
        taken.extend(self.figures.iter().map(|figure| figure.mob.destination()));

        let mut missing: Vec<_> = wanted.into_iter().filter(|&(_, count)| count > 0).collect();
        // So that a seeded generator always picks the same.
        missing.sort_by(|((a, at), _), ((b, bt), _)| {
            (a, at.0, at.1.x, at.1.y).cmp(&(b, bt.0, bt.1.x, bt.1.y))
        });
        for ((token, at), count) in missing {
            for _ in 0..count {
                let free: Vec<Location> = self
                    .house
                    .standable_cells(at.0, at.1)
                    .filter(|cell| !taken.contains(cell))
                    .collect();
                let cell = rng
                    .choice(free)
                    .or_else(|| self.house.standable_cells(at.0, at.1).next());
                let Some(cell) = cell else {
                    continue;
                };
                taken.insert(cell);
                let moved = spare.iter().position(|figure| figure.token == token);
                let figure = match moved {
                    Some(place) => {
                        let mut figure = spare.swap_remove(place);
                        figure.at = at;
                        if !figure.mob.go(&self.house, cell) {
                            figure.mob.teleport(cell);
                        }
                        figure
                    }
                    None => TokenFigure {
                        token: token.clone(),
                        at,
                        mob: Mob::new(MobKind::Monster, cell),
                    },
                };
                self.figures.push(figure);
            }
        }

        for figure in &mut self.figures {
            figure.mob.update(&self.house, dt);
            figure.mob.wander(&self.house, dt, &taken, rng);
        }
    }
}

#[cfg(test)]
mod tests {
    use data::GameData;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A game, its randomness and two of the rooms it starts with.
    type Start = (Game, fastrand::Rng, [(Area, Pos); 2]);

    /// A new game, knowing every haunt's tokens.
    fn game() -> Result<Start, Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../../data.toml").parse()?;
        let mut rng = fastrand::Rng::with_seed(7);
        let mut game = Game::new(&data, &[0, 1, 2], 1, &mut rng)?;
        std::sync::Arc::make_mut(&mut game.data).tokens = data.every_token().cloned().collect();
        let hall = game.house.find("entrance_hall").ok_or("no entrance hall")?;
        let foyer = game.house.find("foyer").ok_or("no foyer")?;
        Ok((game, rng, [hall, foyer]))
    }

    fn rooms_of_figures(game: &Game) -> Vec<(Area, Pos)> {
        let mut rooms: Vec<_> = game
            .figures
            .iter()
            .map(|figure| {
                let to = figure.mob.destination();
                (to.area, to.pos)
            })
            .collect();
        rooms.sort_by_key(|&(area, pos)| (area, pos.x, pos.y));
        rooms
    }

    #[test]
    fn a_figure_walks_after_its_token_and_goes_with_it() -> TestResult {
        let (mut game, mut rng, [hall, foyer]) = game()?;
        let victim = "victim_token".to_owned();
        game.tokens
            .insert(hall, vec![victim.clone(), victim.clone()]);
        game.tick(0.0, &mut rng);
        assert_eq!(rooms_of_figures(&game), [hall, hall]);

        game.tokens.insert(hall, vec![victim.clone()]);
        game.tokens.insert(foyer, vec![victim]);
        game.tick(0.0, &mut rng);
        let mut expected = [hall, foyer];
        expected.sort_by_key(|&(area, pos)| (area, pos.x, pos.y));
        assert_eq!(rooms_of_figures(&game), expected);
        // It walks there, rather than appearing there.
        let walking = game
            .figures
            .iter()
            .filter(|figure| !figure.mob.is_idle())
            .count();
        assert_eq!(walking, 1);

        game.tokens.clear();
        game.tick(0.0, &mut rng);
        assert!(game.figures.is_empty());
        Ok(())
    }

    #[test]
    fn floor_tokens_and_piles_stand_apart_where_they_are_kept_off() -> TestResult {
        let (mut game, _, [hall, _]) = game()?;
        assert!(game.objects_in(hall).is_empty());
        let ids = [
            "safe_token",
            "blessing_token",
            "safe_token",
            "skeletons_token",
        ];
        game.tokens.insert(hall, ids.map(str::to_owned).to_vec());
        game.drop_at(hall, "girl");

        let standing = game.objects_in(hall);
        let objects: Vec<(Object, usize)> = standing
            .iter()
            .map(|each| (each.object.clone(), each.count))
            .collect();
        // The blessing goes on the wall, not the floor.
        assert_eq!(
            objects,
            [
                (Object::Token("safe_token".to_owned()), 2),
                (Object::Token("skeletons_token".to_owned()), 1),
                (Object::Pile, 1),
            ]
        );
        let taken = game.taken(0);
        for (i, each) in standing.iter().enumerate() {
            assert!(game.house.is_standable(each.cell) && !game.house.is_door(each.cell));
            assert!(taken.contains(&each.cell));
            assert!(standing[..i].iter().all(|other| other.cell != each.cell));
        }
        let cells = |standing: &[Standing]| standing.iter().map(|s| s.cell).collect::<Vec<_>>();
        assert_eq!(cells(&standing), cells(&game.objects_in(hall)));
        Ok(())
    }
}
