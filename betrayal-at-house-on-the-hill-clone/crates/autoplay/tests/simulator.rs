//! The simulator itself: a seed repeats, a scenario sets up what it says, and mistakes in
//! one are refused.

use autoplay::{Scenario, ScenarioError, check, par_map, play};
use data::GameData;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn data() -> Result<GameData, Box<dyn std::error::Error>> {
    Ok(include_str!("../../../data.toml").parse()?)
}

/// Every haunt, twice over. Each hash map is ordered differently, so anything that leaks
/// that order into play shows up as two different logs.
#[test]
fn a_seed_always_plays_out_the_same_way() -> TestResult {
    let data = data()?;
    let numbers: Vec<u32> = data.haunt_defs.iter().map(|def| def.number).collect();
    let results = par_map(&numbers, |&number| {
        let mut scenario = Scenario::quick(Some(number), 4)?;
        scenario.warm_up = Some(40);
        scenario.max_moves = Some(100);
        let first = play(&data, &scenario, u64::from(number))?;
        let second = play(&data, &scenario, u64::from(number))?;
        Ok::<_, ScenarioError>((first.log != second.log).then(|| {
            let line = first
                .log
                .iter()
                .zip(&second.log)
                .position(|(one, other)| one != other);
            format!("haunt {number}: from line {line:?}")
        }))
    });
    let mut differ = Vec::new();
    for result in results {
        differ.extend(result?);
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    Ok(())
}

const PARTY: &str = r#"
warm_up = 0
[haunt]
number = 1
revealer = "ox_bellows"
[[characters]]
id = "ox_bellows"
items = ["axe"]
stats = { might = 8 }
[[characters]]
id = "zoe_ingstrom"
at = "library"
[[characters]]
id = "father_rhinehardt"
"#;

#[test]
fn what_a_scenario_gives_is_there_as_the_haunt_begins() -> TestResult {
    let data = data()?;
    let report = play(&data, &Scenario::parse(PARTY)?, 1)?;
    let start = report.start.ok_or("no haunt")?;
    assert_eq!(start.number, 1);
    assert_eq!(start.traitor.as_deref(), Some("ox_bellows"));
    assert_eq!(start.monsters.get("mummy"), Some(&1));
    let line = |who: &str| {
        report
            .log
            .iter()
            .find(|line| line.starts_with(&format!("   {who}: in the ")))
            .cloned()
            .ok_or_else(|| format!("nothing on {who}:\n{}", report.log.join("\n")))
    };
    let ox = line("Ox Bellows")?;
    assert!(ox.contains("stats 8/") && ox.contains("Axe"), "{ox}");
    assert!(line("Zoe Ingstrom")?.contains("in the Library"));
    Ok(())
}

/// The error from playing a scenario.
fn refusal(data: &GameData, text: &str) -> Result<ScenarioError, Box<dyn std::error::Error>> {
    let played = Scenario::parse(text).and_then(|scenario| play(data, &scenario, 1));
    match played {
        Ok(_) => Err(format!("accepted:\n{text}").into()),
        Err(error) => Ok(error),
    }
}

#[test]
fn mistakes_are_refused_and_named() -> TestResult {
    let data = data()?;
    let ox = "[[characters]]\nid = \"ox_bellows\"\n";
    for (text, says) in [
        ("", "needs a haunt number or a player count"),
        ("players = 7", "can play, not 7"),
        ("players = 3\nsurprise = true", "unknown field"),
        ("players = 3\nrooms = [\"attick\"]", "no room `attick`"),
        ("[[characters]]\nid = \"nobody\"", "no character `nobody`"),
        (&format!("{ox}{ox}"), "named twice"),
        (&format!("{ox}items = [\"sandwich\"]"), "no item `sandwich`"),
        (
            &format!("{ox}stats = {{ might = 3 }}"),
            "Might track has no 3",
        ),
        (
            &format!(
                "{ox}items = [\"axe\"]\n[[characters]]\nid = \"zoe_ingstrom\"\nitems = [\"axe\"]"
            ),
            "`axe` cannot be had",
        ),
        (
            "[haunt]\nnumber = 1\nrevealer = \"ox_bellows\"",
            "not one of the characters",
        ),
        (
            "[haunt]\nnumber = 1\ncounters = { nope = 1 }",
            "no counter of this haunt `nope`",
        ),
        (
            "[haunt]\nnumber = 1\nmonsters = [{ id = \"nope\", room = \"foyer\" }]",
            "no monster of this haunt `nope`",
        ),
        (
            "players = 3\ntokens = [{ token = \"nope\", room = \"foyer\" }]",
            "no token `nope`",
        ),
    ] {
        let error = refusal(&data, text)?.to_string();
        assert!(error.contains(says), "{text}\nsaid: {error}");
    }
    Ok(())
}

#[test]
fn a_missed_expectation_is_reported() -> TestResult {
    let data = data()?;
    let text = format!(
        "{PARTY}\n[expect]\nheroes_win = 5\nreasons = [\"of boredom\"]\n\
         [expect.start]\ntraitor = \"zoe_ingstrom\"\nmonsters = {{ mummy = 2 }}"
    );
    let scenario = Scenario::parse(&text)?;
    let reports = vec![play(&data, &scenario, 1)?];
    let missed: Vec<String> = check(&scenario, &reports, true)
        .into_iter()
        .filter(|check| !check.met)
        .map(|check| check.what)
        .collect();
    assert_eq!(missed.len(), 3, "{missed:?}");
    // With one seed of several, only what holds of each game is checked.
    let each = check(&scenario, &reports, false);
    assert_eq!(each.iter().filter(|check| !check.met).count(), 1);
    Ok(())
}
