//! Checking the games of a scenario against what it says should come of them.

use data::Winner;

use crate::run::{Ending, Report};
use crate::scenario::{Expect, Scenario, StartExpect};

/// One thing a scenario expects, and whether it came about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub what: String,
    pub met: bool,
}

fn met(what: impl Into<String>, met: bool) -> Check {
    Check {
        what: what.into(),
        met,
    }
}

/// What the report's haunt did not begin as it should have, if anything.
fn start_fault(wanted: &StartExpect, report: &Report) -> Option<String> {
    let Some(start) = &report.start else {
        return Some("no haunt began".to_owned());
    };
    if let Some(traitor) = &wanted.traitor
        && start.traitor.as_ref() != Some(traitor)
    {
        return Some(format!("the traitor was {:?}", start.traitor));
    }
    for (kind, &count) in &wanted.monsters {
        let found = start.monsters.get(kind).copied().unwrap_or(0);
        if found != count {
            return Some(format!("there were {found} of `{kind}`"));
        }
    }
    for (id, &value) in &wanted.counters {
        let found = start.counters.get(id).copied();
        if found != Some(value) {
            return Some(format!("counter `{id}` was {found:?}"));
        }
    }
    None
}

fn wins(reports: &[Report], wanted: Winner) -> usize {
    reports
        .iter()
        .filter(|report| matches!(&report.ending, Ending::Won { side, .. } if *side == wanted))
        .count()
}

/// Checks what holds of the games taken together, which needs all the scenario's seeds.
fn totals(expect: &Expect, reports: &[Report], checks: &mut Vec<Check>) {
    if let Some(percent) = expect.finished {
        let done = reports
            .iter()
            .filter(|report| matches!(report.ending, Ending::Won { .. }))
            .count();
        checks.push(met(
            format!(
                "at least {percent}% of games end ({done} of {})",
                reports.len()
            ),
            done * 100 >= percent as usize * reports.len(),
        ));
    }
    for (side, label, wanted) in [
        (Winner::Heroes, "heroes win", expect.heroes_win),
        (Winner::Traitor, "traitor wins", expect.traitor_wins),
    ] {
        if let Some(wanted) = wanted {
            let got = wins(reports, side);
            checks.push(met(
                format!("{label} at least {wanted} times ({got})"),
                got >= wanted as usize,
            ));
        }
    }
    for wanted in &expect.reasons {
        let seen = reports
            .iter()
            .any(|report| matches!(&report.ending, Ending::Won { reason, .. } if reason == wanted));
        checks.push(met(format!("won by: {wanted}"), seen));
    }
    let mut counters: Vec<_> = expect.counters_reached.iter().collect();
    counters.sort();
    for (id, &wanted) in counters {
        let best = reports
            .iter()
            .filter_map(|report| report.counters.get(id).copied())
            .max();
        checks.push(met(
            format!("counter `{id}` reaches {wanted} (best {best:?})"),
            best.is_some_and(|best| best >= wanted),
        ));
    }
}

/// What the scenario expects of these games. No game may panic or stall. With `all`, the
/// reports are of all its seeds, and what holds of them together is checked too.
pub fn check(scenario: &Scenario, reports: &[Report], all: bool) -> Vec<Check> {
    let broken: Vec<u64> = reports
        .iter()
        .filter(|report| report.ending.is_broken())
        .map(|report| report.seed)
        .collect();
    let mut checks = vec![met(
        if broken.is_empty() {
            "no game panics or stalls".to_owned()
        } else {
            format!("no game panics or stalls (seeds {broken:?} did)")
        },
        broken.is_empty(),
    )];
    let Some(expect) = &scenario.expect else {
        return checks;
    };
    if let Some(start) = &expect.start {
        let fault = reports
            .iter()
            .find_map(|report| Some((report.seed, start_fault(start, report)?)));
        checks.push(match fault {
            Some((seed, fault)) => met(
                format!("the haunt begins as expected (seed {seed}: {fault})"),
                false,
            ),
            None => met("the haunt begins as expected", true),
        });
    }
    if all {
        totals(expect, reports, &mut checks);
    }
    checks
}
