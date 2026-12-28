//! What a few cards do that the data cannot say: the `script` effects, by id. Each is
//! named by a card in `data.toml` and carried out here once the card has been resolved
//! as far as it can be.

use cards::{check_face, combat_face};
use data::{Area, Effect, Outcome, Stat};
use house::Pos;

use super::{Event, Game, Origin, Source};

/// The id of the card for the Music Box.
const MUSIC_BOX: &str = "music_box_card";
/// The id of the card for the Spear.
const SPEAR: &str = "spear";

impl Game {
    /// Carries out the script a card names, for the member it was drawn for.
    pub(super) fn card_script(&mut self, id: &str, member: usize, rng: &mut fastrand::Rng) {
        match id {
            "creepy_puppet_spear" => self.puppet_spear(member),
            "no_attack_this_turn" => self.no_attack_this_turn(member),
            "mask_toggle" => self.toggle_mask(member),
            "music_box_toggle" => self.toggle_music_box(member),
            "music_box_drop" => self.drop_open_music_box(member),
            "dog_errand" => self.begin_dog_errand(member, rng),
            other => self.not_yet(&format!("The scripted effect {other}")),
        }
    }

    /// Queues a face that does `effects` to the member, once whatever is open is done.
    fn queue_effects(&mut self, member: usize, name: &str, text: &str, effects: Vec<Effect>) {
        let face = combat_face(name, text, effects);
        self.queue.push_front(Source::Face {
            face: Box::new(face),
            member,
            origin: Origin::Other,
        });
    }

    /// The Creepy Puppet: if its attack hurt the one it was made on, whoever else has the
    /// Spear gains 2 Might.
    fn puppet_spear(&mut self, member: usize) {
        let hurt = self
            .card
            .as_ref()
            .is_some_and(|card| card.resolution.attack_hurt());
        if !hurt
            || self
                .party
                .get(member)
                .is_some_and(|m| m.inventory.holds(SPEAR))
        {
            return;
        }
        let holder = (0..self.party.len())
            .find(|&other| !self.party[other].dead && self.party[other].inventory.holds(SPEAR));
        if let Some(holder) = holder {
            self.queue_effects(
                holder,
                "The Spear answers",
                "The puppet's strings go taut: gain 2 Might.",
                vec![Effect::Gain {
                    stat: Stat::Might,
                    amount: 2,
                }],
            );
        }
    }

    /// The Sacrificial Dagger twisting in the hand: no attack this turn.
    fn no_attack_this_turn(&mut self, member: usize) {
        if member == self.active {
            self.attacked = true;
            self.attack_barred = true;
            self.attacking = None;
            self.must_attack = false;
        }
    }

    /// The Mask, put on or taken off: Knowledge and Sanity trade places by two.
    fn toggle_mask(&mut self, member: usize) {
        let Some(serial) = self.using else {
            return;
        };
        let Some(worn) = self
            .party
            .get_mut(member)
            .and_then(|each| each.inventory.toggle(serial))
        else {
            return;
        };
        let (up, down) = if worn {
            (Stat::Knowledge, Stat::Sanity)
        } else {
            (Stat::Sanity, Stat::Knowledge)
        };
        let text = if worn {
            "You put on the Mask: gain 2 Knowledge and lose 2 Sanity."
        } else {
            "You take off the Mask: gain 2 Sanity and lose 2 Knowledge."
        };
        self.queue_effects(
            member,
            "Mask",
            text,
            vec![
                Effect::Gain {
                    stat: up,
                    amount: 2,
                },
                Effect::Lose {
                    stat: down,
                    amount: 2,
                },
            ],
        );
    }

    /// The Music Box, opened or closed.
    fn toggle_music_box(&mut self, member: usize) {
        let Some(serial) = self.using else {
            return;
        };
        let Some(open) = self
            .party
            .get_mut(member)
            .and_then(|each| each.inventory.toggle(serial))
        else {
            return;
        };
        self.events.push(Event::Notice(format!(
            "The Music Box is {}",
            if open { "open" } else { "closed" }
        )));
        // Everyone in its room, the one who opened it too, now hears it.
        if open && let Some(at) = self.room_of(member) {
            let sources: Vec<Source> = (0..self.party.len())
                .filter(|&other| !self.party[other].dead && self.room_of(other) == Some(at))
                .map(|other| self.mesmerize_source(other))
                .collect();
            self.queue.extend(sources);
        }
    }

    /// Whether an open Music Box is playing in the room, held by someone there or lying
    /// in a pile.
    pub(super) fn music_box_playing(&self, at: (Area, Pos)) -> bool {
        let held = (0..self.party.len()).any(|index| {
            !self.party[index].dead
                && self.room_of(index) == Some(at)
                && self.party[index]
                    .inventory
                    .items()
                    .iter()
                    .any(|item| item.id == MUSIC_BOX && item.toggled)
        });
        held || self
            .floors
            .pile(&at)
            .iter()
            .any(|item| item.id == MUSIC_BOX && item.toggled)
    }

    /// The Sanity roll that anyone in the room of an open Music Box makes: failing ends
    /// their turn, and whoever has the box drops it, still open.
    fn mesmerize_source(&self, member: usize) -> Source {
        let outcomes = vec![
            Outcome {
                at_least: 4,
                effects: Vec::new(),
                text: None,
            },
            Outcome {
                at_least: 0,
                effects: vec![
                    Effect::Script {
                        id: "music_box_drop".to_owned(),
                    },
                    Effect::EndTurn,
                ],
                text: Some("Mesmerized: your turn ends.".to_owned()),
            },
        ];
        Source::Face {
            face: Box::new(check_face(
                "Music Box",
                "The Music Box is open. Make a Sanity roll of 4+ or be mesmerized by the music.",
                Stat::Sanity,
                outcomes,
            )),
            member,
            origin: Origin::Other,
        }
    }

    /// What the Music Box asks of a member who has just come into a room, or who starts
    /// a turn in one.
    pub(super) fn mesmerize_sources(&self, member: usize) -> Vec<Source> {
        match self.room_of(member) {
            Some(at) if self.music_box_playing(at) => vec![self.mesmerize_source(member)],
            _ => Vec::new(),
        }
    }

    /// An explorer mesmerized by the Music Box lets go of it, if they had it open.
    fn drop_open_music_box(&mut self, member: usize) {
        let Some(at) = self.room_of(member) else {
            return;
        };
        let Some(each) = self.party.get_mut(member) else {
            return;
        };
        let Some(serial) = each
            .inventory
            .items()
            .iter()
            .find(|item| item.id == MUSIC_BOX && item.toggled)
            .map(|item| item.serial())
        else {
            return;
        };
        if let Some(item) = each.inventory.lose(serial, &mut each.stats) {
            self.floors.drop_items(&at, [item]);
            self.events.push(Event::MonstersChanged);
            self.events.push(Event::Notice(
                "The Music Box is dropped, still open".to_owned(),
            ));
        }
    }

    /// Whether an open Music Box is playing where a monster with Sanity stands, so that
    /// it may be held.
    pub fn hears_music_box(&self, token: u32) -> bool {
        self.monsters.iter().any(|each| {
            each.monster.token == token
                && each.kind.stat(Stat::Sanity).is_some()
                && self.music_box_playing(each.at)
        })
    }

    /// The dice a monster with Sanity rolls against an open Music Box where it stands, if
    /// there is one: a roll under 4 holds it.
    pub(super) fn mesmerize_dice(&self, index: usize) -> Option<u32> {
        let at = self.monsters[index].at;
        let dice = self.monsters[index].kind.stat(Stat::Sanity)?;
        self.music_box_playing(at).then_some(dice)
    }

    /// Whether a monster with Sanity is held by an open Music Box where it stands: the
    /// game rolls for it, shows the dice, and a failure ends its turn.
    pub(super) fn monster_mesmerized(&mut self, index: usize, rng: &mut fastrand::Rng) -> bool {
        let Some(dice) = self.mesmerize_dice(index) else {
            return false;
        };
        let name = self.foe_name(super::Foe::Monster(self.monsters[index].monster.token));
        let label = format!("{name} resists the music");
        self.throw_shown(&label, dice, rng).total() < 4
    }

    /// The Dog's errand: once the card is put away, the player is asked where it runs.
    fn begin_dog_errand(&mut self, member: usize, _rng: &mut fastrand::Rng) {
        self.errand_due = Some(member);
    }
}
