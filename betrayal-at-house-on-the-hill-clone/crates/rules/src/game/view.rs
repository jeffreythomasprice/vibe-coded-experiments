//! A seat's copy of the game: everything the screen draws from, with what that seat must
//! not see taken out. The server makes one with [`Game::view_for`] for each seat, and the
//! client turns what it is sent back into a read-only [`Game`] with [`Game::from_view`], so
//! that the questions the screen asks (`targeting`, `reachable_rooms`, ...) are answered
//! from what it was told and nothing else.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use cards::Decks;
use data::{Area, CardKind, Fixture, GameData};
use house::{House, Pos};
use serde::{Deserialize, Serialize};

use super::haunt_play::RuntimeView;
use super::*;

/// Who a view is for: the characters their seat plays, as places in the party.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Viewer {
    pub members: Vec<usize>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct GameView {
    pub(crate) house: House,
    pub(crate) party: Vec<Explorer>,
    pub(crate) active: usize,
    pub(crate) moves_left: u32,
    #[serde(with = "data::pairs")]
    pub(crate) reach: HashMap<(Area, Pos), u32>,
    #[serde(with = "data::pairs")]
    pub(crate) hops: HashMap<(Area, Pos), u32>,
    pub(crate) stepped: bool,
    pub(crate) turns: u8,
    pub(crate) reveal: Option<Reveal>,
    pub(crate) falling: Option<Falling>,
    pub(crate) decks: Decks,
    pub(crate) room_cards: HashMap<String, Option<CardKind>>,
    pub(crate) card: Option<OpenCard>,
    pub(crate) queue: VecDeque<Source>,
    #[serde(with = "data::pairs")]
    pub(crate) fixtures: HashMap<(Area, Pos), Vec<Lasting<Fixture>>>,
    pub(crate) used_fixtures: HashSet<u32>,
    pub(crate) spent: HashSet<(u32, usize)>,
    pub(crate) walk: Option<Walk>,
    pub(crate) end_rules_done: bool,
    pub(crate) undrawn_rooms: Vec<(Area, Pos)>,
    pub(crate) passing: Option<turn::Passing>,
    pub(crate) next_id: u32,
    pub(crate) turn_over: bool,
    pub(crate) lingering: bool,
    pub(crate) grant_due: bool,
    #[serde(with = "data::pairs")]
    pub(crate) tokens: BTreeMap<(Area, Pos), Vec<String>>,
    pub(crate) figures: Vec<TokenFigure>,
    pub(crate) history: Vec<CardRecord>,
    pub(crate) omens_drawn: u32,
    pub(crate) haunt: Option<HauntState>,
    pub(crate) revealed_omen: Option<RevealedOmen>,
    pub(crate) chart: Option<crate::haunt::Chart>,
    pub(crate) attempts: crate::roll::Attempts,
    pub(crate) ledger: crate::piles::ItemLedger,
    pub(crate) drew_card: bool,
    pub(crate) pushed_on: bool,
    pub(crate) attacked: bool,
    pub(crate) attack_barred: bool,
    pub(crate) pending_attack: Option<(Foe, data::Stat, Option<u32>)>,
    pub(crate) strike_due: Option<(Foe, data::Stat, Option<u32>, Vec<u8>)>,
    pub(crate) prerolled: Option<Vec<u8>>,
    pub(crate) floors: crate::piles::Floors<(Area, Pos), cards::Item>,
    pub(crate) monsters: Vec<MonsterToken>,
    pub(crate) villains: crate::monsters::VillainRound,
    #[serde(with = "data::pairs")]
    pub(crate) discoverers: HashMap<(Area, Pos), usize>,
    pub(crate) links: Vec<Link>,
    pub(crate) using: Option<u32>,
    pub(crate) must_attack: bool,
    pub(crate) attacking: Option<Attacking>,
    pub(crate) errand_due: Option<usize>,
    pub(crate) part_due: Option<usize>,
    pub(crate) fight: Option<combat::Fight>,
    pub(crate) due: Option<combat::DueRoll>,
    pub(crate) rearrange_due: Option<Area>,
    pub(crate) stack_due: Option<(cards::StackOp, data::StackKind, u32)>,
    pub(crate) rt: Option<RuntimeView>,
    pub(crate) asks: VecDeque<Ask>,
    pub(crate) asking: Option<Ask>,
    pub(crate) chosen_turn: Option<u8>,
    pub(crate) phase: Option<MonsterPhase>,
    pub(crate) manual_monsters: bool,
    pub(crate) pulling: Option<(Vec<u32>, (Area, Pos))>,
    pub(crate) restart_order: Option<usize>,
    pub(crate) extra_turn: Option<usize>,
    #[serde(with = "data::pairs")]
    pub(crate) closed: HashMap<(Area, Pos), String>,
    /// The tokens the game knows of: those of the data and those a haunt added.
    pub(crate) token_defs: Option<Vec<data::Token>>,
}

impl Game {
    /// The game as `viewer` may see it. Every field is copied the same way, `Copy` or not,
    /// so that the list reads the same as the struct's.
    #[allow(clippy::clone_on_copy)]
    pub fn view_for(&self, viewer: &Viewer) -> GameView {
        let mut view = GameView {
            house: self.house.clone(),
            party: self.party.clone(),
            active: self.active.clone(),
            moves_left: self.moves_left.clone(),
            reach: self.reach.clone(),
            hops: self.hops.clone(),
            stepped: self.stepped.clone(),
            turns: self.turns.clone(),
            reveal: self.reveal.clone(),
            falling: self.falling.clone(),
            decks: self.decks.clone(),
            room_cards: self.room_cards.clone(),
            card: self.card.clone(),
            queue: self.queue.clone(),
            fixtures: self.fixtures.clone(),
            used_fixtures: self.used_fixtures.clone(),
            spent: self.spent.clone(),
            walk: self.walk.clone(),
            end_rules_done: self.end_rules_done.clone(),
            undrawn_rooms: self.undrawn_rooms.clone(),
            passing: self.passing.clone(),
            next_id: self.next_id.clone(),
            turn_over: self.turn_over.clone(),
            lingering: self.lingering.clone(),
            grant_due: self.grant_due.clone(),
            tokens: self.tokens.clone(),
            figures: self.figures.clone(),
            history: self.history.clone(),
            omens_drawn: self.omens_drawn.clone(),
            haunt: self.haunt.clone(),
            revealed_omen: self.revealed_omen.clone(),
            chart: self.chart.clone(),
            attempts: self.attempts.clone(),
            ledger: self.ledger.clone(),
            drew_card: self.drew_card.clone(),
            pushed_on: self.pushed_on.clone(),
            attacked: self.attacked.clone(),
            attack_barred: self.attack_barred.clone(),
            pending_attack: self.pending_attack.clone(),
            strike_due: self.strike_due.clone(),
            prerolled: self.prerolled.clone(),
            floors: self.floors.clone(),
            monsters: self.monsters.clone(),
            villains: self.villains.clone(),
            discoverers: self.discoverers.clone(),
            links: self.links.clone(),
            using: self.using.clone(),
            must_attack: self.must_attack.clone(),
            attacking: self.attacking.clone(),
            errand_due: self.errand_due.clone(),
            part_due: self.part_due.clone(),
            fight: self.fight.clone(),
            due: self.due.clone(),
            rearrange_due: self.rearrange_due.clone(),
            stack_due: self.stack_due.clone(),
            rt: self.rt.as_ref().map(HauntRuntime::view),
            asks: self.asks.clone(),
            asking: self.asking.clone(),
            chosen_turn: self.chosen_turn.clone(),
            phase: self.phase.clone(),
            manual_monsters: self.manual_monsters.clone(),
            pulling: self.pulling.clone(),
            restart_order: self.restart_order.clone(),
            extra_turn: self.extra_turn.clone(),
            closed: self.closed.clone(),
            token_defs: self.rt.is_some().then(|| self.data.tokens.clone()),
        };
        view.hide_from(viewer);
        view
    }

    /// A read-only game made of what a seat was sent. `data` is the game data the server
    /// started with; the tokens a haunt adds to it come with the view.
    pub fn from_view(data: &Arc<GameData>, view: GameView) -> Self {
        let mut data = Arc::clone(data);
        if let Some(tokens) = view.token_defs {
            Arc::make_mut(&mut data).tokens = tokens;
        }
        let number = view.haunt.as_ref().map(|haunt| haunt.number);
        Self {
            data,
            house: view.house,
            party: view.party,
            active: view.active,
            moves_left: view.moves_left,
            reach: view.reach,
            hops: view.hops,
            stepped: view.stepped,
            turns: view.turns,
            reveal: view.reveal,
            falling: view.falling,
            decks: view.decks,
            room_cards: view.room_cards,
            card: view.card,
            queue: view.queue,
            fixtures: view.fixtures,
            used_fixtures: view.used_fixtures,
            spent: view.spent,
            walk: view.walk,
            end_rules_done: view.end_rules_done,
            undrawn_rooms: view.undrawn_rooms,
            passing: view.passing,
            next_id: view.next_id,
            turn_over: view.turn_over,
            lingering: view.lingering,
            grant_due: view.grant_due,
            tokens: view.tokens,
            figures: view.figures,
            history: view.history,
            omens_drawn: view.omens_drawn,
            haunt: view.haunt,
            revealed_omen: view.revealed_omen,
            chart: view.chart,
            attempts: view.attempts,
            ledger: view.ledger,
            drew_card: view.drew_card,
            pushed_on: view.pushed_on,
            attacked: view.attacked,
            attack_barred: view.attack_barred,
            pending_attack: view.pending_attack,
            strike_due: view.strike_due,
            prerolled: view.prerolled,
            floors: view.floors,
            monsters: view.monsters,
            villains: view.villains,
            discoverers: view.discoverers,
            links: view.links,
            using: view.using,
            must_attack: view.must_attack,
            attacking: view.attacking,
            errand_due: view.errand_due,
            part_due: view.part_due,
            fight: view.fight,
            due: view.due,
            forced: VecDeque::new(),
            rearrange_due: view.rearrange_due,
            stack_due: view.stack_due,
            rt: view.rt.map(|rt| rt.restore(number)),
            scripts: HashMap::new(),
            events: Vec::new(),
            asks: view.asks,
            asking: view.asking,
            chosen_turn: view.chosen_turn,
            phase: view.phase,
            manual_monsters: view.manual_monsters,
            pulling: view.pulling,
            restart_order: view.restart_order,
            extra_turn: view.extra_turn,
            closed: view.closed,
            log: Vec::new(),
            log_taken: 0,
            log_seen: None,
            turns_started: 0,
        }
    }
}

/// The few things about a state worth a line in a log. It has no positions, which change
/// every frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateSummary {
    pub active: String,
    pub moves_left: u32,
    pub card_open: bool,
    pub asking: bool,
    pub haunt: Option<u32>,
    pub monsters: usize,
    pub monsters_alive: usize,
}

impl std::fmt::Debug for GameView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GameView").finish_non_exhaustive()
    }
}

impl GameView {
    pub fn summary(&self) -> StateSummary {
        StateSummary {
            active: self
                .party
                .get(self.active)
                .map(|member| member.name.clone())
                .unwrap_or_default(),
            moves_left: self.moves_left,
            card_open: self.card.is_some(),
            asking: self.asking.is_some(),
            haunt: self.haunt.as_ref().map(|haunt| haunt.number),
            monsters: self.monsters.len(),
            monsters_alive: self
                .monsters
                .iter()
                .filter(|token| !token.monster.dead)
                .count(),
        }
    }

    /// Takes out what `viewer` may not see: which cards come next, tokens that are not
    /// theirs, who the hidden traitor is, and what is asked of someone else in secret.
    fn hide_from(&mut self, viewer: &Viewer) {
        self.decks = self.decks.hidden();
        if let Some(secrets) = self.rt.as_mut().and_then(|rt| rt.secrets.as_mut()) {
            secrets.hide_from_all_but(&viewer.members);
        }
        if let Some(haunt) = &mut self.haunt {
            for (member, role) in haunt.roles.iter_mut().enumerate() {
                if *role == crate::haunt::Role::HiddenTraitor && !viewer.members.contains(&member) {
                    *role = crate::haunt::Role::Hero;
                }
            }
        }
        let secret = |ask: &mut Ask| {
            if ask.secret && !viewer.members.contains(&ask.chooser) {
                ask.prompt = "Someone is choosing in secret".to_owned();
                ask.options.clear();
                ask.rooms.clear();
                ask.build = None;
                ask.placing = None;
            }
        };
        self.asking.iter_mut().for_each(secret);
        self.asks.iter_mut().for_each(secret);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn game() -> Result<(GameData, Game), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../../data.toml").parse()?;
        let game = Game::new(&data, &[0, 1, 2], 1, &mut fastrand::Rng::with_seed(4))?;
        Ok((data, game))
    }

    #[test]
    fn a_summary_changes_with_the_turn_and_not_with_time() -> TestResult {
        let (_, mut game) = game()?;
        let mut rng = fastrand::Rng::with_seed(2);
        let everyone = Viewer {
            members: vec![0, 1, 2],
        };
        let before = game.view_for(&everyone).summary();
        for _ in 0..100 {
            game.tick(0.1, &mut rng);
        }
        assert_eq!(game.view_for(&everyone).summary(), before);
        game.end_turn(&mut rng);
        assert_ne!(game.view_for(&everyone).summary(), before);
        Ok(())
    }

    #[test]
    fn a_view_goes_through_json_and_makes_the_same_game() -> TestResult {
        let (data, game) = game()?;
        let everyone = Viewer {
            members: vec![0, 1, 2],
        };
        let sent = serde_json::to_string(&game.view_for(&everyone))?;
        let copy = Game::from_view(
            &std::sync::Arc::new(data.clone()),
            serde_json::from_str(&sent)?,
        );
        assert_eq!(copy.active, game.active);
        assert_eq!(copy.moves_left, game.moves_left);
        assert_eq!(copy.party.len(), game.party.len());
        assert_eq!(copy.reachable_rooms(), game.reachable_rooms());
        for (area, pos) in game.reachable_rooms() {
            assert_eq!(copy.room_name(area, pos), game.room_name(area, pos));
        }
        assert_eq!(copy.house.boards().len(), game.house.boards().len());
        Ok(())
    }

    #[test]
    fn a_seat_is_not_shown_the_tokens_or_the_hidden_traitor_of_others() -> TestResult {
        let (data, mut game) = game()?;
        let mut rng = fastrand::Rng::with_seed(2);
        game.begin_haunt(43, 0, "bite", "entrance_hall", &mut rng);
        game.step(&mut rng);
        let data = Arc::new(data);
        let traitor = game
            .haunt
            .as_ref()
            .and_then(|haunt| {
                haunt
                    .roles
                    .iter()
                    .position(|role| *role == crate::haunt::Role::HiddenTraitor)
            })
            .ok_or("no hidden traitor")?;
        assert!(!game.tokens_held(traitor).is_empty());
        for own in 0..3 {
            let viewer = Viewer { members: vec![own] };
            let copy = Game::from_view(&data, game.view_for(&viewer));
            for member in 0..3 {
                let held = copy.tokens_held(member);
                if member == own {
                    assert_eq!(held, game.tokens_held(member));
                } else {
                    assert!(held.is_empty(), "{own} sees the tokens of {member}");
                }
                let role = copy.role(member);
                if member != own || member != traitor {
                    assert_ne!(
                        role,
                        crate::haunt::Role::HiddenTraitor,
                        "{own} sees {member}"
                    );
                }
            }
            assert_eq!(
                copy.role(traitor) == crate::haunt::Role::HiddenTraitor,
                own == traitor
            );
        }
        // Whoever plays the traitor, and everyone at once, see the truth.
        let everyone = Game::from_view(
            &data,
            game.view_for(&Viewer {
                members: vec![0, 1, 2],
            }),
        );
        assert_eq!(everyone.role(traitor), crate::haunt::Role::HiddenTraitor);
        assert_eq!(everyone.tokens_held(traitor), game.tokens_held(traitor));
        Ok(())
    }

    #[test]
    fn a_seat_is_not_shown_which_cards_come_next() -> TestResult {
        let (data, game) = game()?;
        let data = Arc::new(data);
        let everyone = Viewer {
            members: vec![0, 1, 2],
        };
        let mut copy = Game::from_view(&data, game.view_for(&everyone));
        let mut original = game;
        let mut rng = fastrand::Rng::with_seed(9);
        let real: Vec<_> = (0..4)
            .filter_map(|_| original.decks.draw(CardKind::Event, &mut rng))
            .collect();
        let shown: Vec<_> = (0..4)
            .filter_map(|_| copy.decks.draw(CardKind::Event, &mut rng))
            .collect();
        assert_eq!(real.len(), shown.len());
        assert_ne!(real, shown);
        Ok(())
    }
}
