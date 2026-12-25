//! Looking into a stack and changing it: putting the top few cards or rooms in the order
//! the player likes, or searching a card stack for the one they want.

use cards::StackOp;
use data::{CardKind, StackKind};

use super::combat::{Attacking, Choice};
use super::{Event, Game};

/// How many answers one page of a long list has.
const PAGE: usize = 9;

/// Which stack is being worked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub(super) enum Which {
    Cards(CardKind),
    Rooms,
}

/// A stack effect being carried out, a question at a time.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct StackJob {
    op: StackOp,
    count: usize,
    which: Option<Which>,
    /// What can be picked now, as a label and an id: a stack, a card or a room's place
    /// from the top.
    options: Vec<(String, String)>,
    /// What has been picked to go on top so far, the first being the top.
    order: Vec<String>,
    page: usize,
}

fn which_name(which: Which) -> &'static str {
    match which {
        Which::Cards(CardKind::Event) => "event",
        Which::Cards(CardKind::Item) => "item",
        Which::Cards(CardKind::Omen) => "omen",
        Which::Rooms => "room",
    }
}

impl Game {
    /// The stacks an effect may work on.
    fn stack_choices(&self, stack: StackKind, op: StackOp) -> Vec<Which> {
        let all = match stack {
            StackKind::Event => vec![Which::Cards(CardKind::Event)],
            StackKind::Item => vec![Which::Cards(CardKind::Item)],
            StackKind::Omen => vec![Which::Cards(CardKind::Omen)],
            StackKind::Room => vec![Which::Rooms],
            StackKind::ItemOrEvent => {
                vec![Which::Cards(CardKind::Event), Which::Cards(CardKind::Item)]
            }
            StackKind::Any => vec![
                Which::Cards(CardKind::Event),
                Which::Cards(CardKind::Item),
                Which::Cards(CardKind::Omen),
                Which::Rooms,
            ],
        };
        all.into_iter()
            .filter(|&which| op != StackOp::Search || which != Which::Rooms)
            .filter(|&which| self.stack_size(which) > 0)
            .collect()
    }

    fn stack_size(&self, which: Which) -> usize {
        match which {
            Which::Cards(kind) => self.decks.len(kind),
            Which::Rooms => self.house.deck_len(),
        }
    }

    /// Begins an arranging or a search, asking the active character what they want.
    pub(super) fn start_stack(&mut self, op: StackOp, stack: StackKind, count: u32) {
        let choices = self.stack_choices(stack, op);
        let mut job = StackJob {
            op,
            count: count as usize,
            which: None,
            options: Vec::new(),
            order: Vec::new(),
            page: 0,
        };
        match choices[..] {
            [] => {
                self.events
                    .push(Event::Notice("There is nothing in that stack".to_owned()));
            }
            [only] => {
                self.stack_open(&mut job, only);
                self.stack_ask(job);
            }
            _ => {
                job.options = choices
                    .into_iter()
                    .map(|which| {
                        let name = format!("The {} stack", which_name(which));
                        (name, which_name(which).to_owned())
                    })
                    .collect();
                self.stack_ask(job);
            }
        }
    }

    /// Fills the options with what is in the stack that can be picked.
    fn stack_open(&self, job: &mut StackJob, which: Which) {
        job.which = Some(which);
        job.page = 0;
        job.order.clear();
        job.options = match (which, job.op) {
            (Which::Cards(kind), StackOp::Search) => {
                let mut cards: Vec<(String, String)> = self
                    .decks
                    .undrawn(kind)
                    .into_iter()
                    .map(|id| (self.card_name(id), id.to_owned()))
                    .collect();
                cards.sort();
                cards
            }
            (Which::Cards(kind), _) => self
                .decks
                .peek(kind, job.count)
                .into_iter()
                .map(|id| (self.card_name(id), id.to_owned()))
                .collect(),
            (Which::Rooms, _) => self
                .house
                .peek_deck(job.count)
                .into_iter()
                .enumerate()
                .map(|(place, name)| (name.to_owned(), place.to_string()))
                .collect(),
        };
    }

    fn card_name(&self, id: &str) -> String {
        self.data
            .card(id)
            .map_or_else(|| id.to_owned(), |card| card.name().to_owned())
    }

    /// Shows the question for the job as it stands.
    fn stack_ask(&mut self, job: StackJob) {
        let mut prompt = Attacking::blank();
        let start = job.page * PAGE;
        let mut options: Vec<(Choice, String)> = job
            .options
            .iter()
            .enumerate()
            .skip(start)
            .take(PAGE)
            .map(|(place, (label, _))| (Choice::StackPick(place), label.clone()))
            .collect();
        if start + PAGE < job.options.len() {
            options.push((Choice::StackMore, "More...".to_owned()));
        }
        options.push((Choice::Cancel, "Never mind".to_owned()));
        let text = match (job.which, job.op) {
            (None, _) => "Which stack?",
            (_, StackOp::Search) => "Search for which card? It goes on top.",
            _ => "Which goes on top of the rest?",
        };
        prompt.ask(text, options);
        prompt.stack = Some(job);
        self.attacking = Some(prompt);
    }

    /// An answer to a question about a stack.
    pub(super) fn stack_choose(
        &mut self,
        mut next: Attacking,
        choice: Choice,
        rng: &mut fastrand::Rng,
    ) {
        let Some(mut job) = next.stack.take() else {
            return;
        };
        self.attacking = None;
        match choice {
            Choice::StackMore => {
                job.page += 1;
                self.stack_ask(job);
            }
            Choice::StackPick(place) => {
                let Some((_, id)) = job.options.get(place).cloned() else {
                    return;
                };
                let Some(which) = job.which else {
                    let which = match id.as_str() {
                        "event" => Which::Cards(CardKind::Event),
                        "item" => Which::Cards(CardKind::Item),
                        "omen" => Which::Cards(CardKind::Omen),
                        _ => Which::Rooms,
                    };
                    self.stack_open(&mut job, which);
                    self.stack_ask(job);
                    return;
                };
                if job.op == StackOp::Search {
                    if let Which::Cards(_) = which
                        && self.decks.search(&id, rng)
                    {
                        let name = self.card_name(&id);
                        self.events
                            .push(Event::Notice(format!("The {name} is on top of the stack")));
                    }
                    return;
                }
                job.order.push(id);
                job.options.remove(place);
                job.page = 0;
                if job.options.len() == 1 {
                    // The last one goes where it is left.
                    let (_, last) = job.options.remove(0);
                    job.order.push(last);
                }
                if job.options.is_empty() {
                    self.stack_arranged(which, &job.order);
                } else {
                    self.stack_ask(job);
                }
            }
            _ => {}
        }
    }

    /// Puts the stack's top in the order chosen.
    fn stack_arranged(&mut self, which: Which, order: &[String]) {
        match which {
            Which::Cards(kind) => self.decks.arrange(kind, order),
            Which::Rooms => {
                let places: Vec<usize> = order.iter().filter_map(|id| id.parse().ok()).collect();
                self.house.arrange_top(&places);
            }
        }
        self.events.push(Event::Notice(
            "The top of the stack is rearranged".to_owned(),
        ));
    }
}
