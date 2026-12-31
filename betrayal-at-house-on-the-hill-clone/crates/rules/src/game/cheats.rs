//! What the debug cheats do to the rules: a roll that comes to a total somebody chose.
//! Everything done here is written in the event log.

use cards::{Answer, Step};

use super::Game;

impl Game {
    /// Whether dice wait for a Roll button that the totals of a cheat can be put to: those
    /// of the open card, or of a fight or strike.
    pub fn roll_waits(&self) -> bool {
        self.due.is_some()
            || self
                .card
                .as_ref()
                .is_some_and(|card| matches!(card.resolution.step(), Step::Roll { .. }))
    }

    /// Rolls the dice that wait, having them come to these totals: the first is the number
    /// the dice (the attacker's, in a fight) show, and the second the defender's, or the
    /// attacker's on a card that rolls a defence. A total the dice cannot make is cut down
    /// to the most they can. Does nothing, and says so, if no roll waits.
    pub fn roll_forced(&mut self, totals: &[u32], rng: &mut fastrand::Rng) -> bool {
        if !self.roll_waits() {
            return false;
        }
        let who = self
            .due_roller()
            .or_else(|| self.card_owner())
            .map_or_else(|| "A roll".to_owned(), |member| self.name_of(member));
        let shown: Vec<String> = totals
            .iter()
            .map(|&total| {
                if total == super::rolls::UNFORCED {
                    "?".to_owned()
                } else {
                    total.to_string()
                }
            })
            .collect();
        self.note_cheat(format!(
            "{who}'s roll forced to {}",
            shown.join(" against ")
        ));
        if self.due.is_some() {
            self.forced = totals.iter().copied().take(2).collect();
            // The one thing to choose is to roll.
            self.attack_choose(0, rng);
            self.forced.clear();
        } else {
            if let Some(card) = &mut self.card {
                card.resolution.force(totals);
            }
            self.answer(Answer::Roll, rng);
        }
        true
    }
}

impl Game {
    /// How many turns have begun, counting the first from 1.
    pub fn turns_begun(&self) -> u32 {
        self.turns_started
    }

    /// What is about to happen, in words anyone at the table may be told: for the timeline
    /// of the cheats. It names no secret, and says only "a secret choice" of one.
    pub fn moment(&self) -> String {
        let who = self.name_of(self.active);
        if let Some(card) = &self.card {
            let title = card.resolution.face().name.clone();
            let roller = self.card_owner().map(|member| self.name_of(member));
            return match card.resolution.step() {
                Step::Roll { .. } => {
                    format!("Before {} rolls for {title}", roller.unwrap_or(who))
                }
                Step::Offer => format!("{title} is offered"),
                Step::Done => format!("{title} is done"),
                Step::Choose { prompt, .. } => format!("{title}: {prompt}"),
                _ => format!("{title} is open"),
            };
        }
        if let Some(roller) = self.due_roller() {
            return format!("Before {} rolls for a fight", self.name_of(roller));
        }
        if let Some(ask) = &self.asking {
            return if ask.secret {
                "A secret choice".to_owned()
            } else {
                ask.prompt.clone()
            };
        }
        if let Some(attacking) = &self.attacking {
            return attacking.prompt.clone();
        }
        if self.reveal.is_some() {
            return format!("{who} is discovering a room");
        }
        let started = self
            .log
            .last()
            .is_some_and(|entry| matches!(entry.kind, super::LogKind::TurnStarted { .. }));
        if started {
            format!("Start of {who}'s turn")
        } else {
            format!("{who}'s turn, {} to move", self.moves_left)
        }
    }

    /// Forgets what was waiting to be told, once a game is brought back to an earlier
    /// point: the seats are sent the whole of it.
    pub fn brought_back(&mut self) {
        self.events.clear();
        self.log_taken = self.log.len();
    }
}

/// Where everyone stands, walks and drifts, and nothing else: what a replay of the game's
/// journal puts back before each entry, since time is not replayed.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct MobSet {
    party: Vec<mobs::Mob>,
    monsters: Vec<Option<mobs::Mob>>,
    figures: Vec<mobs::Mob>,
}

/// A small account of how far the game has got, to tell whether a step of time changed
/// anything the rules care about, and whether a replay came to the same place.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    counts: [usize; 9],
    active: usize,
    moves_left: u32,
    /// What is being walked, discovered or done by the monsters, hashed.
    work: [u64; 4],
}

impl Progress {
    /// Whether two come to the same place in what the rules go by: what a step of time adds
    /// outside the rules (events for the screen, the figures that follow tokens, which are
    /// made on a tick) is not counted.
    pub fn same_as(&self, other: &Self) -> bool {
        let mut a = self.clone();
        let mut b = other.clone();
        for each in [&mut a, &mut b] {
            each.counts[1] = 0;
            each.counts[8] = 0;
        }
        a == b
    }
}

impl Game {
    /// The mobs, as they stand.
    pub fn mobs(&self) -> MobSet {
        MobSet {
            party: self.party.iter().map(|member| member.mob.clone()).collect(),
            monsters: self.monsters.iter().map(|each| each.mob.clone()).collect(),
            figures: self.figures.iter().map(|each| each.mob.clone()).collect(),
        }
    }

    /// Puts mobs back where they were: as far as there are those they were taken from.
    pub fn put_mobs(&mut self, set: &MobSet) {
        for (member, mob) in self.party.iter_mut().zip(&set.party) {
            member.mob = mob.clone();
        }
        for (each, mob) in self.monsters.iter_mut().zip(&set.monsters) {
            each.mob.clone_from(mob);
        }
        for (each, mob) in self.figures.iter_mut().zip(&set.figures) {
            each.mob = mob.clone();
        }
    }

    /// How far the game has got, in what the rules go by.
    pub fn progress(&self) -> Progress {
        use std::hash::{Hash, Hasher};
        let hash = |text: Option<String>| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            text.hash(&mut hasher);
            hasher.finish()
        };
        let work = [
            hash(self.reveal.as_ref().map(|each| format!("{each:?}"))),
            hash(self.walk.as_ref().map(|each| format!("{each:?}"))),
            hash(self.phase.as_ref().map(|each| each.describe())),
            hash(
                self.card
                    .as_ref()
                    .map(|card| format!("{:?}", card.resolution.step())),
            ),
        ];
        Progress {
            counts: [
                self.log.len(),
                self.events.len(),
                usize::from(self.card.is_some()),
                self.queue.len(),
                self.asks.len(),
                usize::from(self.attacking.is_some()),
                usize::from(self.due.is_some()),
                self.monsters.len(),
                self.figures.len(),
            ],
            active: self.active,
            moves_left: self.moves_left,
            work,
        }
    }
}
