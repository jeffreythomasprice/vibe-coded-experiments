//! The event log: a readable account of everything that happens in a game, kept by the
//! rules and shown by the screen's log dialog and the simulator alike.
//!
//! Two things write to it. [`Game::emit`] is how a rule tells the screen something: it logs
//! what the event says as it pushes it, so the entries come in the order things happened.
//! And [`Game::observe_log`] compares the game with how it stood the last time anyone
//! looked, and logs what differs: stats, items, a haunt's counters and track, monsters.
//! Many rules change those (and some haunts do it directly), so noticing is surer than
//! instrumenting each one. It runs before every entry and when events are taken, which puts
//! a change before whatever came next.
//!
//! Names are written into the entries when they are made, so [`LogEntry::text`] needs no
//! game, and a client that only has a copy of one can show them.

use std::collections::BTreeMap;

use data::{CardKind, Stat};

use super::{Event, Game};

/// One thing that happened.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LogEntry {
    /// How many turns had begun, counting from 1 for the first. 0 before any.
    pub turn: u32,
    /// Whose turn it was, as a place in the party.
    pub turn_of: Option<usize>,
    /// Those the entry is about, as places in the party, for filtering.
    pub members: Vec<usize>,
    pub kind: LogKind,
}

/// What happened.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum LogKind {
    /// A turn began. `stats` are Might, Speed, Sanity and Knowledge.
    TurnStarted {
        name: String,
        room: String,
        stats: [u32; 4],
    },
    /// A room was put down.
    RoomPlaced {
        name: String,
        room: String,
        area: String,
    },
    /// A room was found that has no card to draw.
    NothingDrawn {
        room: String,
    },
    CardDrawn {
        name: String,
        card: String,
        kind: CardKind,
        room: String,
    },
    /// Dice were rolled. `what` is what for, `result` what the chart made of the total.
    Rolled {
        who: Option<String>,
        what: String,
        faces: Vec<u8>,
        result: Option<String>,
    },
    Fought {
        attacker: String,
        defender: String,
        attacker_faces: Vec<u8>,
        defender_faces: Vec<u8>,
    },
    StatChanged {
        name: String,
        stat: Stat,
        from: u32,
        to: u32,
        cause: Option<String>,
    },
    ItemGained {
        name: String,
        item: String,
        omen: bool,
        cause: Option<String>,
    },
    ItemLost {
        name: String,
        item: String,
        omen: bool,
        cause: Option<String>,
    },
    Moved {
        name: String,
        room: String,
    },
    Died {
        text: String,
    },
    HauntBegan {
        number: u32,
        name: String,
    },
    HauntOutcome {
        winners: String,
        reason: String,
    },
    /// One of a haunt's counters.
    Counter {
        name: String,
        from: i64,
        to: i64,
        max: Option<i64>,
    },
    /// The haunt's turn track.
    Track {
        name: String,
        from: i64,
        to: i64,
    },
    MonsterSpawned {
        name: String,
        token: u32,
        room: String,
    },
    MonsterMoved {
        name: String,
        token: u32,
        room: String,
    },
    MonsterGone {
        name: String,
        token: u32,
    },
    /// Anything else a rule told the players, a haunt's own doings among it.
    Said(String),
    /// Something done with the debug cheats: dice forced, or play taken back.
    Cheat(String),
}

impl LogEntry {
    /// The entry as a sentence.
    pub fn text(&self) -> String {
        match &self.kind {
            LogKind::TurnStarted { name, room, stats } => format!(
                "{name}'s turn, in the {room} (stats {})",
                stats.map(|each| each.to_string()).join("/")
            ),
            LogKind::RoomPlaced { name, room, area } => {
                format!("{name} placed the {room} on the {area}")
            }
            LogKind::NothingDrawn { room } => format!("Nothing in the {room}"),
            LogKind::CardDrawn {
                name,
                card,
                kind,
                room,
            } => {
                let kind = match kind {
                    CardKind::Event => "event",
                    CardKind::Item => "item",
                    CardKind::Omen => "omen",
                };
                format!("{name} drew the {kind} card {card} in the {room}")
            }
            LogKind::Rolled {
                who,
                what,
                faces,
                result,
            } => {
                let total: u32 = faces.iter().map(|&face| u32::from(face)).sum();
                let who = who
                    .as_ref()
                    .map_or_else(String::new, |who| format!("{who} "));
                let result = result
                    .as_ref()
                    .map_or_else(String::new, |result| format!(": {result}"));
                format!("{who}rolled for {what}: {faces:?} = {total}{result}")
            }
            LogKind::Fought {
                attacker,
                defender,
                attacker_faces,
                defender_faces,
            } => {
                let total = |faces: &[u8]| faces.iter().map(|&face| u32::from(face)).sum::<u32>();
                if defender_faces.is_empty() {
                    format!(
                        "{attacker} rolled {attacker_faces:?} = {} against {defender}",
                        total(attacker_faces)
                    )
                } else {
                    format!(
                        "{attacker} {attacker_faces:?} = {} against {defender} \
                         {defender_faces:?} = {}",
                        total(attacker_faces),
                        total(defender_faces)
                    )
                }
            }
            LogKind::StatChanged {
                name,
                stat,
                from,
                to,
                cause,
            } => {
                let (word, by) = if to >= from {
                    ("gained", to - from)
                } else {
                    ("lost", from - to)
                };
                format!(
                    "{name} {word} {by} {} ({from} -> {to}){}",
                    stat.name().to_lowercase(),
                    because(cause)
                )
            }
            LogKind::ItemGained {
                name,
                item,
                omen,
                cause,
            } => format!(
                "{name} gained the {} {item}{}",
                if *omen { "omen" } else { "item" },
                because(cause)
            ),
            LogKind::ItemLost {
                name,
                item,
                omen,
                cause,
            } => format!(
                "{name} lost the {} {item}{}",
                if *omen { "omen" } else { "item" },
                because(cause)
            ),
            LogKind::Moved { name, room } => format!("{name} is moved to the {room}"),
            LogKind::Died { text } => text.clone(),
            LogKind::HauntBegan { number, name } => format!("The haunt begins: {number}, {name}"),
            LogKind::HauntOutcome { winners, reason } => {
                format!("The {winners} won: {reason}")
            }
            LogKind::Counter {
                name,
                from,
                to,
                max,
            } => {
                let of = max.map_or_else(String::new, |max| format!(" of {max}"));
                format!("{name}: {from} -> {to}{of}")
            }
            LogKind::Track { name, from, to } => format!("{name}: {from} -> {to}"),
            LogKind::MonsterSpawned { name, token, room } => {
                format!("{name} {token} appears in the {room}")
            }
            LogKind::MonsterMoved { name, token, room } => {
                format!("{name} {token} is in the {room}")
            }
            LogKind::MonsterGone { name, token } => format!("{name} {token} is gone"),
            LogKind::Said(text) => text.clone(),
            LogKind::Cheat(text) => format!("[cheat] {text}"),
        }
    }
}

fn because(cause: &Option<String>) -> String {
    cause
        .as_ref()
        .map_or_else(String::new, |cause| format!(" [{cause}]"))
}

/// How the game stood when it was last looked at.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct LogSnapshot {
    members: Vec<MemberSnap>,
    counters: Vec<(String, i64)>,
    track: Option<i64>,
    monsters: BTreeMap<u32, (String, String, bool)>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct MemberSnap {
    stats: [u32; 4],
    items: Vec<(String, String, bool)>,
}

impl Game {
    /// Tells the screen something, and logs it.
    pub(super) fn emit(&mut self, event: Event) {
        self.observe_log();
        self.log_event(&event);
        self.events.push(event);
    }

    /// Writes an entry, stamped with the turn.
    pub(super) fn push_log(&mut self, members: Vec<usize>, kind: LogKind) {
        self.log.push(LogEntry {
            turn: self.turns_started,
            turn_of: (self.turns_started > 0).then_some(self.active),
            members,
            kind,
        });
    }

    /// Writes down something done with the cheats, so that it is never silent.
    pub fn note_cheat(&mut self, text: impl Into<String>) {
        self.push_log(Vec::new(), LogKind::Cheat(text.into()));
    }

    /// The members whose names a text mentions.
    pub(super) fn mentioned(&self, text: &str) -> Vec<usize> {
        self.party
            .iter()
            .enumerate()
            .filter(|(_, member)| text.contains(&member.name))
            .map(|(index, _)| index)
            .collect()
    }

    fn where_is(&self, member: usize) -> String {
        self.room_of(member)
            .map_or_else(String::new, |(area, pos)| self.room_title(area, pos))
    }

    /// What the open card is, if one is, as the cause of what comes of it.
    fn cause(&self) -> Option<String> {
        self.card
            .as_ref()
            .map(|card| card.resolution.face().name.clone())
            .filter(|name| !name.is_empty())
    }

    fn log_event(&mut self, event: &Event) {
        match event {
            Event::TurnStarted(member) => {
                self.turns_started += 1;
                let stats = Stat::ALL.map(|stat| {
                    self.party
                        .get(*member)
                        .and_then(|each| each.stats.get(stat).value())
                        .unwrap_or(0)
                });
                let kind = LogKind::TurnStarted {
                    name: self.name_of(*member),
                    room: self.where_is(*member),
                    stats,
                };
                self.push_log(vec![*member], kind);
            }
            Event::RoomPlaced { area, pos } => {
                let kind = LogKind::RoomPlaced {
                    name: self.name_of(self.active),
                    room: self.room_title(*area, *pos),
                    area: area.title().to_owned(),
                };
                self.push_log(vec![self.active], kind);
            }
            Event::NothingDrawn { room } => {
                let title = self
                    .data
                    .rooms
                    .iter()
                    .find(|each| each.id == *room)
                    .map_or_else(|| room.clone(), |each| each.name.clone());
                self.push_log(vec![self.active], LogKind::NothingDrawn { room: title });
            }
            Event::AttackThrown(faces) => {
                let what = self.card.as_ref().map_or_else(
                    || "an attack".to_owned(),
                    |card| format!("the attack of {}", card.resolution.face().name),
                );
                let kind = LogKind::Rolled {
                    who: None,
                    what,
                    faces: faces.clone(),
                    result: None,
                };
                self.push_log(Vec::new(), kind);
            }
            Event::Thrown(faces) => {
                let (who, what, result) = match &self.card {
                    Some(card) => {
                        let face = card.resolution.face();
                        let result = card
                            .resolution
                            .rolled()
                            .and_then(|rolled| rolled.outcome)
                            .and_then(|row| face.outcomes.get(row))
                            .map(cards::outcome_text)
                            // A script's own name says nothing to a player.
                            .filter(|text| !text.starts_with("A special effect"));
                        (
                            card.resolution.rolled().map(|rolled| rolled.member),
                            face.name.clone(),
                            result,
                        )
                    }
                    None => (None, "something".to_owned(), None),
                };
                let kind = LogKind::Rolled {
                    who: who.map(|member| self.name_of(member)),
                    what,
                    faces: faces.clone(),
                    result,
                };
                self.push_log(who.into_iter().collect(), kind);
            }
            Event::Fought {
                attacker,
                defender,
                attacker_name,
                defender_name,
            } => {
                let members = self.mentioned(&format!("{attacker_name} {defender_name}"));
                let kind = LogKind::Fought {
                    attacker: attacker_name.clone(),
                    defender: defender_name.clone(),
                    attacker_faces: attacker.clone(),
                    defender_faces: defender.clone(),
                };
                self.push_log(members, kind);
            }
            Event::Moved(member) | Event::MovedWith(member) => {
                let kind = LogKind::Moved {
                    name: self.name_of(*member),
                    room: self.where_is(*member),
                };
                self.push_log(vec![*member], kind);
            }
            Event::Died(deaths) => {
                for death in deaths {
                    let members = self.mentioned(death);
                    self.push_log(
                        members,
                        LogKind::Died {
                            text: death.clone(),
                        },
                    );
                }
            }
            Event::HauntBegan { number, name } => self.push_log(
                Vec::new(),
                LogKind::HauntBegan {
                    number: *number,
                    name: name.clone(),
                },
            ),
            Event::HauntOutcome { winners, reason } => {
                let winners = match winners {
                    data::Winner::Heroes => "heroes",
                    data::Winner::Traitor => "traitor",
                };
                self.push_log(
                    Vec::new(),
                    LogKind::HauntOutcome {
                        winners: winners.to_owned(),
                        reason: reason.clone(),
                    },
                );
            }
            Event::Notice(text) => {
                let members = self.mentioned(text);
                self.push_log(members, LogKind::Said(text.clone()));
            }
            Event::CardOpened
            | Event::CardClosed
            | Event::RoomsChanged(_)
            | Event::FallingDrawn { .. }
            | Event::ItemUsed
            | Event::MonstersChanged
            | Event::Logged(_) => {}
        }
    }

    /// Notes that a card was drawn.
    pub(super) fn log_draw(&mut self, member: usize, card: &str, kind: CardKind, room: &str) {
        self.observe_log();
        let title = |id: &str| {
            self.data
                .rooms
                .iter()
                .find(|each| each.id == id)
                .map_or_else(|| id.to_owned(), |each| each.name.clone())
        };
        let kind = LogKind::CardDrawn {
            name: self.name_of(member),
            card: self
                .data
                .card(card)
                .map_or_else(|| card.to_owned(), |each| each.name().to_owned()),
            kind,
            room: title(room),
        };
        self.push_log(vec![member], kind);
    }

    fn snapshot_for_log(&self) -> LogSnapshot {
        let members = self
            .party
            .iter()
            .map(|member| MemberSnap {
                stats: Stat::ALL.map(|stat| member.stats.get(stat).value().unwrap_or(0)),
                items: member
                    .inventory
                    .items()
                    .iter()
                    .map(|item| (item.id.clone(), item.name.clone(), item.omen))
                    .collect(),
            })
            .collect();
        let (counters, track) = self.rt.as_ref().map_or((Vec::new(), None), |rt| {
            (
                rt.counters
                    .entries()
                    .into_iter()
                    .map(|entry| (entry.id, entry.value))
                    .collect(),
                rt.track.as_ref().map(crate::framework::Track::position),
            )
        });
        let monsters = self
            .monsters
            .iter()
            .map(|token| {
                (
                    token.monster.token,
                    (
                        token.kind.name.clone(),
                        self.room_title(token.at.0, token.at.1),
                        token.monster.dead,
                    ),
                )
            })
            .collect();
        LogSnapshot {
            members,
            counters,
            track,
            monsters,
        }
    }

    /// Logs whatever differs from how the game stood when this last ran. The first time it
    /// only takes note of how things are.
    pub fn observe_log(&mut self) {
        let now = self.snapshot_for_log();
        let Some(before) = self.log_seen.replace(now.clone()) else {
            return;
        };
        let cause = self.cause();
        // A card that is the item gained is not its own reason.
        let cause_for = |item: &str| cause.clone().filter(|cause| cause != item);
        for (index, member) in now.members.iter().enumerate() {
            let Some(was) = before.members.get(index) else {
                continue;
            };
            let name = self.name_of(index);
            for (place, stat) in Stat::ALL.into_iter().enumerate() {
                if was.stats[place] != member.stats[place] {
                    let kind = LogKind::StatChanged {
                        name: name.clone(),
                        stat,
                        from: was.stats[place],
                        to: member.stats[place],
                        cause: cause.clone(),
                    };
                    self.push_log(vec![index], kind);
                }
            }
            for (id, item, omen) in &member.items {
                if !was.items.iter().any(|(each, ..)| each == id) {
                    let kind = LogKind::ItemGained {
                        name: name.clone(),
                        item: item.clone(),
                        omen: *omen,
                        cause: cause_for(item),
                    };
                    self.push_log(vec![index], kind);
                }
            }
            for (id, item, omen) in &was.items {
                if !member.items.iter().any(|(each, ..)| each == id) {
                    let kind = LogKind::ItemLost {
                        name: name.clone(),
                        item: item.clone(),
                        omen: *omen,
                        cause: cause_for(item),
                    };
                    self.push_log(vec![index], kind);
                }
            }
        }
        let entries = self
            .rt
            .as_ref()
            .map(|rt| rt.counters.entries())
            .unwrap_or_default();
        for entry in entries {
            let from = before
                .counters
                .iter()
                .find(|(id, _)| *id == entry.id)
                .map(|(_, value)| *value);
            // A counter the haunt has only just made starts as it starts, unannounced.
            if let Some(from) = from
                && from != entry.value
            {
                self.push_log(
                    Vec::new(),
                    LogKind::Counter {
                        name: entry.name,
                        from,
                        to: entry.value,
                        max: entry.max,
                    },
                );
            }
        }
        if let (Some(from), Some(to)) = (before.track, now.track)
            && from != to
        {
            let name = self
                .rt
                .as_ref()
                .and_then(|rt| rt.track.as_ref())
                .map_or_else(String::new, |track| track.name.clone());
            self.push_log(Vec::new(), LogKind::Track { name, from, to });
        }
        for (token, (name, room, dead)) in &now.monsters {
            match before.monsters.get(token) {
                None if !dead => self.push_log(
                    Vec::new(),
                    LogKind::MonsterSpawned {
                        name: name.clone(),
                        token: *token,
                        room: room.clone(),
                    },
                ),
                Some((_, _, false)) if *dead => self.push_log(
                    Vec::new(),
                    LogKind::MonsterGone {
                        name: name.clone(),
                        token: *token,
                    },
                ),
                Some((_, was, false)) if was != room && !dead => self.push_log(
                    Vec::new(),
                    LogKind::MonsterMoved {
                        name: name.clone(),
                        token: *token,
                        room: room.clone(),
                    },
                ),
                _ => {}
            }
        }
    }

    /// The entries made since this was last called, for the seats to be sent.
    pub fn take_log(&mut self) -> Vec<LogEntry> {
        self.observe_log();
        let new = self.log[self.log_taken..].to_vec();
        self.log_taken = self.log.len();
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: LogKind) -> String {
        LogEntry {
            turn: 1,
            turn_of: Some(0),
            members: Vec::new(),
            kind,
        }
        .text()
    }

    #[test]
    fn a_stat_change_says_how_much_and_from_where() {
        let gained = entry(LogKind::StatChanged {
            name: "Ox Bellows".into(),
            stat: Stat::Might,
            from: 2,
            to: 3,
            cause: None,
        });
        assert_eq!(gained, "Ox Bellows gained 1 might (2 -> 3)");
        let lost = entry(LogKind::StatChanged {
            name: "Ox Bellows".into(),
            stat: Stat::Sanity,
            from: 4,
            to: 2,
            cause: Some("Creepy Crawlies".into()),
        });
        assert_eq!(lost, "Ox Bellows lost 2 sanity (4 -> 2) [Creepy Crawlies]");
    }

    #[test]
    fn dice_show_faces_total_and_what_came_of_them() {
        let rolled = entry(LogKind::Rolled {
            who: Some("Ox Bellows".into()),
            what: "A Moment of Hope".into(),
            faces: vec![1, 2, 0],
            result: Some("Gain 1 Sanity".into()),
        });
        assert_eq!(
            rolled,
            "Ox Bellows rolled for A Moment of Hope: [1, 2, 0] = 3: Gain 1 Sanity"
        );
    }

    #[test]
    fn a_counter_shows_its_limit() {
        let counter = entry(LogKind::Counter {
            name: "Clues".into(),
            from: 1,
            to: 2,
            max: Some(4),
        });
        assert_eq!(counter, "Clues: 1 -> 2 of 4");
    }
}
