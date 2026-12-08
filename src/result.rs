use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{bail, Context, Result};
use chrono::Datelike;

use crate::puller::{Race, RaceResult};
use crate::score;

pub struct RaceResults {
    race: Race,
}

impl RaceResults {
    fn new(race: &Race, driver_order: &[String]) -> Result<Self> {
        let mut race = race.clone();

        race.results = order_results(&race.results, driver_order)?;

        if !race.sprint_results.is_empty() {
            race.sprint_results = order_results(&race.sprint_results, driver_order)?;
        }
        Ok(Self { race })
    }

    fn print_results(results: &[RaceResult]) {
        println!("Driver     \tPosition\tScore\tP10");
        println!("-------------------------------------------");
        for result in results {
            println!(
                "{driver:12}\t{position:8}\t{score}\t{p10}",
                driver = result.driver.get_name(),
                position = result
                    .get_position()
                    .map(|p| p.to_string())
                    .unwrap_or(format!("\t{}({})", result.position, result.position_text)),
                score = score::to_score(result),
                p10 = score::tenth_score(result),
            );
        }
    }

    pub fn print_race_results(&self) {
        if !self.race.sprint_results.is_empty() {
            println!("Sprint Results");
            RaceResults::print_results(&self.race.sprint_results);
            println!();
        }

        println!("Race Results");
        RaceResults::print_results(&self.race.results);
    }
}

pub fn print_results(race: &Race) -> Result<()> {
    let year = race.date.year();
    let state_path = format!("state/{year}.txt");
    let driver_order = ensure_driver_state(
        Path::new(&state_path),
        &[&race.results, &race.sprint_results],
    )?;
    let result = RaceResults::new(race, &driver_order)?;
    result.print_race_results();
    Ok(())
}

fn ensure_driver_state(state_path: &Path, result_sets: &[&[RaceResult]]) -> Result<Vec<String>> {
    if let Some(parent) = state_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create state directory {}", parent.display()))?;
    }

    let (state, mut changed) = match fs::read_to_string(state_path) {
        Ok(state) => (state, false),
        Err(error) if error.kind() == ErrorKind::NotFound => (String::new(), true),
        Err(error) => {
            return Err(error).with_context(|| {
                format!("Failed to read driver order from {}", state_path.display())
            })
        }
    };

    let mut driver_order: Vec<String> = state
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    let mut known_drivers: HashSet<String> = driver_order.iter().cloned().collect();

    for result in result_sets.iter().flat_map(|results| results.iter()) {
        let name = result.driver.get_name();
        if !name.is_empty() && known_drivers.insert(name.clone()) {
            driver_order.push(name);
            changed = true;
        }
    }

    if changed {
        let mut state = driver_order.join("\n");
        if !state.is_empty() {
            state.push('\n');
        }
        fs::write(state_path, state)
            .with_context(|| format!("Failed to write driver order to {}", state_path.display()))?;
    }

    Ok(driver_order)
}

fn order_results(results: &[RaceResult], driver_order: &[String]) -> Result<Vec<RaceResult>> {
    let ordered_names: HashSet<&str> = driver_order.iter().map(String::as_str).collect();
    let mut unexpected: Vec<String> = results
        .iter()
        .map(|result| result.driver.get_name())
        .filter(|name| !ordered_names.contains(name.as_str()))
        .collect();
    unexpected.sort_unstable();
    unexpected.dedup();
    if !unexpected.is_empty() {
        bail!(
            "Driver(s) missing from the year state file: {}",
            unexpected.join(", ")
        );
    }

    Ok(driver_order
        .iter()
        .map(|name| {
            results
                .iter()
                .find(|result| result.driver.get_name() == *name)
                .cloned()
                .unwrap_or_else(|| RaceResult::retired(name))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn orders_results_and_fills_missing_drivers() {
        let driver_order = vec!["Piastri".to_owned(), "Norris".to_owned()];
        let mut norris = RaceResult::retired("Norris");
        norris.position = "1".to_owned();
        norris.position_text = "1".to_owned();

        let ordered = order_results(&[norris], &driver_order).unwrap();

        assert_eq!(ordered[0].driver.get_name(), "Piastri");
        assert_eq!(ordered[0].constructor.name, "Retired");
        assert_eq!(ordered[1].driver.get_name(), "Norris");
        assert_eq!(ordered[1].get_position(), Some(1));
    }

    #[test]
    fn creates_state_and_appends_new_drivers() {
        let test_dir = std::env::temp_dir().join(format!(
            "fantasyf1-state-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let state_path = test_dir.join("state/2026.txt");
        let first_results = [
            RaceResult::retired("Norris"),
            RaceResult::retired("Piastri"),
        ];

        let initial_order = ensure_driver_state(&state_path, &[&first_results]).unwrap();
        assert_eq!(initial_order, ["Norris", "Piastri"]);

        let race_results = [
            RaceResult::retired("Piastri"),
            RaceResult::retired("Bearman"),
        ];
        let sprint_results = [RaceResult::retired("Antonelli")];
        let updated_order =
            ensure_driver_state(&state_path, &[&race_results, &sprint_results]).unwrap();

        assert_eq!(updated_order, ["Norris", "Piastri", "Bearman", "Antonelli"]);
        assert_eq!(
            fs::read_to_string(&state_path).unwrap(),
            "Norris\nPiastri\nBearman\nAntonelli\n"
        );
        fs::remove_dir_all(test_dir).unwrap();
    }
}
