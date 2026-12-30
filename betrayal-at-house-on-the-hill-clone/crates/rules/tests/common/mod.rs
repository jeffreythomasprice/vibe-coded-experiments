//! A table to play the written haunts at.

#![allow(dead_code)]

use cards::{Answer, Step};
use data::{Area, GameData, Stat, Winner};
use house::Pos;
use rules::game::{Choice, Foe, Game};

pub type TestResult = Result<(), Box<dyn std::error::Error>>;

pub struct Table {
    pub game: Game,
    pub rng: fastrand::Rng,
}

/// A game of `players` with these rooms built besides the starting ones, in the haunt, which
/// the first to play revealed in the entrance hall.
pub fn table(
    number: u32,
    players: usize,
    rooms: &[&str],
) -> Result<Table, Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../../data.toml").parse()?;
    let mut rng = fastrand::Rng::with_seed(u64::from(number) * 31 + players as u64);
    let chosen: Vec<usize> = (0..players).collect();
    let mut game = Game::new(&data, &chosen, 1, &mut rng)?;
    game.tick(0.0, &mut rng);
    for room in rooms {
        game.build_room(room, &mut rng)
            .ok_or_else(|| format!("{room} does not fit"))?;
    }
    let omen = data.haunt_chart.omens.first().cloned().unwrap_or_default();
    game.begin_haunt(number, 0, &omen, "entrance_hall", &mut rng);
    // Which is when what the setup asks is put.
    game.step(&mut rng);
    let mut table = Table { game, rng };
    table.clear();
    Ok(table)
}

impl Table {
    pub fn traitor(&self) -> Result<usize, Box<dyn std::error::Error>> {
        Ok(self.game.traitor().ok_or("no traitor")?)
    }

    pub fn hero(&self, place: usize) -> Result<usize, Box<dyn std::error::Error>> {
        Ok(*self.game.heroes().get(place).ok_or("no such hero")?)
    }

    pub fn place(&mut self, member: usize, at: (Area, Pos)) {
        self.game.place_explorer(member, at, &mut self.rng);
        // As the screen does each frame, which is when the haunt notices.
        self.game.step(&mut self.rng);
        self.clear();
    }

    /// Puts the member in the room, building it if it is not there.
    pub fn stand(&mut self, member: usize, room: &str) -> TestResult {
        let at = self
            .game
            .build_room(room, &mut self.rng)
            .ok_or_else(|| format!("{room} does not fit"))?;
        self.place(member, at);
        Ok(())
    }

    /// Answers whatever card or question is open until there is none.
    pub fn clear(&mut self) {
        for _ in 0..60 {
            let (game, rng) = (&mut self.game, &mut self.rng);
            if let Some(card) = &game.card {
                match card.resolution.step().clone() {
                    Step::Roll { .. } => game.answer(Answer::Roll, rng),
                    Step::Offer => game.answer(Answer::Accept, rng),
                    Step::Done => game.dismiss(rng),
                    Step::Split { amount, .. } => game.answer(Answer::Split(amount / 2), rng),
                    Step::Choose { .. } => game.answer(Answer::Option(0), rng),
                    _ => game.answer(Answer::Nowhere, rng),
                }
            } else if game.due_roller().is_some() {
                // The dice of a fight or strike wait for their Roll button.
                game.attack_choose(0, rng);
            } else if let Some(ask) = game.asking().cloned() {
                match ask.rooms.first() {
                    Some(&(area, pos)) => game.pick_haunt_room(area, pos, rng),
                    None => game.attack_choose(0, rng),
                }
            } else {
                return;
            }
        }
    }

    pub fn end_turn_of(&mut self, member: usize) {
        self.game.active = member;
        self.game.end_turn(&mut self.rng);
        self.clear();
    }

    /// Makes it the member's turn, fresh, and well.
    fn ready(&mut self, member: usize) {
        for stat in Stat::ALL {
            self.game.party[member].stats.get_mut(stat).adjust(8);
        }
        self.game.active = member;
        self.game.moves_left = 4;
        self.game.attacked = false;
        self.game.attempts.new_turn();
        self.game.ledger.new_turn();
        if let Some(rt) = &mut self.game.rt {
            rt.acted_this_turn.clear();
        }
    }

    /// Takes the haunt's action once.
    pub fn act(&mut self, member: usize, id: &str) -> TestResult {
        self.ready(member);
        if !self.game.haunt_actions().iter().any(|each| each.id == id) {
            return Err(format!("{id} is not offered: {:?}", self.game.haunt_actions()).into());
        }
        self.game.do_haunt_action(id, &mut self.rng);
        self.clear();
        Ok(())
    }

    /// Takes the action if it is on offer.
    pub fn try_act(&mut self, member: usize, id: &str) {
        if !self.game.is_over() {
            // Not being offered is an answer too.
            let _ = self.act(member, id);
        }
    }

    /// Takes the action, turn after turn, until `done`.
    pub fn until(&mut self, member: usize, id: &str, done: impl Fn(&Game) -> bool) -> TestResult {
        for _ in 0..200 {
            if done(&self.game) {
                return Ok(());
            }
            self.act(member, id)?;
        }
        Err(format!("{id} never came off").into())
    }

    pub fn until_counter(&mut self, member: usize, id: &str, counter: &str) -> TestResult {
        self.until(member, id, |game| game.counter(counter) > 0)
    }

    /// Attacks the monster with the trait, turn after turn, until `done`.
    pub fn fight_until(
        &mut self,
        member: usize,
        monster: u32,
        stat: Stat,
        done: impl Fn(&Game) -> bool,
    ) -> TestResult {
        for _ in 0..400 {
            if done(&self.game) {
                return Ok(());
            }
            self.ready(member);
            self.game.begin_attack();
            self.choose(|choice| choice == Choice::Foe(Foe::Monster(monster)));
            // With no weapon to choose, or bare hands.
            self.choose(|choice| choice == Choice::Weapon(None));
            self.choose(|choice| choice == Choice::Stat(stat));
            self.clear();
        }
        Err("the fight never came off".into())
    }

    pub fn fight_until_over(&mut self, member: usize, monster: u32, stat: Stat) -> TestResult {
        self.fight_until(member, monster, stat, Game::is_over)
    }

    /// One attack with the weapon, on the monster or on the explorer.
    pub fn shoot(
        &mut self,
        member: usize,
        monster: Option<u32>,
        explorer: usize,
        weapon: &str,
    ) -> TestResult {
        self.ready(member);
        let serial = self.game.party[member]
            .inventory
            .items()
            .iter()
            .find(|item| item.id == weapon)
            .map(cards::Item::serial)
            .ok_or("no weapon")?;
        let foe = monster.map_or(Foe::Explorer(explorer), Foe::Monster);
        self.game.begin_attack();
        self.choose(|choice| choice == Choice::Foe(foe));
        self.choose(|choice| choice == Choice::Weapon(Some(serial)));
        self.choose(|choice| matches!(choice, Choice::Stat(_)));
        self.clear();
        Ok(())
    }

    fn choose(&mut self, wanted: impl Fn(Choice) -> bool) {
        let Some(attacking) = &self.game.attacking else {
            return;
        };
        if let Some(place) = attacking.choices.iter().position(|&choice| wanted(choice)) {
            self.game.attack_choose(place, &mut self.rng);
        }
    }

    pub fn expect_winner(&self, side: Winner) -> TestResult {
        match self.game.outcome() {
            Some(outcome) if outcome.winners == side => Ok(()),
            other => Err(format!("expected {side:?} to win, got {other:?}").into()),
        }
    }
}
