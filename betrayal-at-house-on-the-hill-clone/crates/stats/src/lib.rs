//! A character's four stats. Each is a track of values running up from death, not
//! necessarily evenly: values may repeat or be skipped.

use data::{Bounds, CharacterStats, FixedTrack, Quality, StatRange, StatRules, StatTrack};

pub use data::Stat;

use data::DamageKind;

/// The two stats that damage of this kind is split between.
pub fn damaged(kind: DamageKind) -> [Stat; 2] {
    match kind {
        DamageKind::Physical => [Stat::Might, Stat::Speed],
        DamageKind::Mental => [Stat::Sanity, Stat::Knowledge],
    }
}

/// Whether a stat is a physical or a mental one (Might and Speed, or Sanity and Knowledge).
pub fn kind_of(stat: Stat) -> DamageKind {
    match stat {
        Stat::Might | Stat::Speed => DamageKind::Physical,
        Stat::Sanity | Stat::Knowledge => DamageKind::Mental,
    }
}

/// The values a stat can take, and where on them it is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Track {
    /// Above death, never decreasing.
    values: Vec<u32>,
    /// 0 is death; `n` is the `n`th of `values`.
    level: usize,
    /// Where it was rolled, which healing goes back to.
    start: usize,
    /// Nothing moves it but [`Track::force`].
    frozen: bool,
}

fn draw(Bounds([min, max]): &Bounds, rng: &mut fastrand::Rng) -> u32 {
    // The data is checked to have these in order.
    rng.u32(*min..=(*max).max(*min))
}

impl Track {
    /// A track of `length` values, starting at about the middle.
    pub fn roll(range: &StatRange, length: u32, rng: &mut fastrand::Rng) -> Self {
        let length = length.max(2) as usize;
        let low = draw(&range.lowest, rng);
        let high = draw(&range.highest, rng).max(low);
        let mut values = vec![low, high];
        values.extend((2..length).map(|_| rng.u32(low..=high)));
        values.sort_unstable();
        let level = length / 2 + rng.usize(0..2);
        Self {
            level,
            start: level,
            values,
            frozen: false,
        }
    }

    /// A printed track, starting on the value at index `start` (clamped to the track).
    pub fn fixed(FixedTrack { track, start }: &FixedTrack) -> Self {
        let mut values = track.clone();
        values.sort_unstable();
        let start = (*start as usize).min(values.len().saturating_sub(1)) + 1;
        Self {
            values,
            level: start,
            start,
            frozen: false,
        }
    }

    /// The present value, or `None` if this stat has run out: death.
    pub fn value(&self) -> Option<u32> {
        let index = self.level.checked_sub(1)?;
        self.values.get(index).copied()
    }

    /// The value it started on.
    pub fn start_value(&self) -> Option<u32> {
        let index = self.start.checked_sub(1)?;
        self.values.get(index).copied()
    }

    pub fn level(&self) -> usize {
        self.level
    }

    pub fn values(&self) -> &[u32] {
        &self.values
    }

    pub fn is_dead(&self) -> bool {
        self.level == 0
    }

    /// Holds the track where it is, or lets it go.
    pub fn freeze(&mut self, frozen: bool) {
        self.frozen = frozen;
    }

    /// As [`Self::adjust`], even while held: for the one thing that can move it.
    pub fn force(&mut self, delta: i32) {
        let level = self.level.saturating_add_signed(delta as isize);
        self.level = level.min(self.values.len());
    }

    /// Moves up or down the track, stopping at either end.
    pub fn adjust(&mut self, delta: i32) {
        if self.frozen {
            return;
        }
        let level = self.level.saturating_add_signed(delta as isize);
        self.level = level.min(self.values.len());
    }

    /// Drops to the lowest value above death, if it is alive; "to its lowest value" on a card
    /// never means the skull.
    pub fn to_lowest(&mut self) {
        if self.level > 0 && !self.frozen {
            self.level = 1;
        }
    }

    /// Whether it is on the lowest value above death.
    pub fn at_lowest(&self) -> bool {
        self.level == 1
    }

    /// How far below where it started this is.
    pub fn hurt(&self) -> usize {
        self.start.saturating_sub(self.level)
    }

    /// Goes back up to where it started, if it is below that.
    pub fn heal(&mut self) {
        if self.frozen {
            return;
        }
        self.level = self.level.max(self.start);
    }

    /// Like [`Self::adjust`], but never down to death. Returns the steps really moved.
    pub fn adjust_alive(&mut self, delta: i32) -> i32 {
        let before = self.level;
        self.adjust(delta);
        if delta < 0 && !self.frozen {
            self.level = self.level.max(before.min(1));
        }
        self.level as i32 - before as i32
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Stats {
    pub might: Track,
    pub speed: Track,
    pub sanity: Track,
    pub knowledge: Track,
}

impl Stats {
    /// Printed tracks are copied as they are; the rest are rolled.
    pub fn new(spec: &CharacterStats, rules: &StatRules, rng: &mut fastrand::Rng) -> Self {
        let mut track = |track: &StatTrack| match track {
            StatTrack::FixedTrack(fixed) => Track::fixed(fixed),
            StatTrack::Quality(quality) => {
                let range = match quality {
                    Quality::Good => &rules.good,
                    Quality::Average => &rules.average,
                    Quality::Poor => &rules.poor,
                };
                Track::roll(range, rules.length, rng)
            }
        };
        Self {
            might: track(&spec.might),
            speed: track(&spec.speed),
            sanity: track(&spec.sanity),
            knowledge: track(&spec.knowledge),
        }
    }

    pub fn get(&self, stat: Stat) -> &Track {
        match stat {
            Stat::Might => &self.might,
            Stat::Speed => &self.speed,
            Stat::Sanity => &self.sanity,
            Stat::Knowledge => &self.knowledge,
        }
    }

    pub fn get_mut(&mut self, stat: Stat) -> &mut Track {
        match stat {
            Stat::Might => &mut self.might,
            Stat::Speed => &mut self.speed,
            Stat::Sanity => &mut self.sanity,
            Stat::Knowledge => &mut self.knowledge,
        }
    }

    /// Whether any stat has run out.
    pub fn is_dead(&self) -> bool {
        self.dead_stat().is_some()
    }

    /// The first stat that has run out, if any.
    pub fn dead_stat(&self) -> Option<Stat> {
        Stat::ALL.into_iter().find(|&stat| self.get(stat).is_dead())
    }
}

#[cfg(test)]
mod tests {
    use data::GameData;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn rules() -> Result<StatRules, Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        Ok(data.stats)
    }

    fn rolls(range: &StatRange, length: u32) -> Vec<Track> {
        let mut rng = fastrand::Rng::with_seed(9);
        (0..1000)
            .map(|_| Track::roll(range, length, &mut rng))
            .collect()
    }

    #[test]
    fn tracks_climb_between_their_bounds_and_start_midway() -> TestResult {
        let rules = rules()?;
        let length = rules.length as usize;
        for range in [&rules.good, &rules.average, &rules.poor] {
            for track in rolls(range, rules.length) {
                let values = track.values();
                assert_eq!(values.len(), length);
                assert!(values.is_sorted(), "{values:?}");
                let (Bounds([a, b]), Bounds([c, d])) = (&range.lowest, &range.highest);
                assert!((*a..=*b).contains(&values[0]), "{values:?}");
                assert!((*c..=*d).contains(&values[length - 1]), "{values:?}");
                assert!((length / 2..=length / 2 + 1).contains(&track.level()));
                assert!(track.value().is_some());
            }
        }
        Ok(())
    }

    #[test]
    fn good_tracks_run_higher_and_poor_ones_repeat_more() -> TestResult {
        let rules = rules()?;
        let tops =
            |tracks: &[Track]| -> u32 { tracks.iter().filter_map(|t| t.values().last()).sum() };
        let repeats = |tracks: &[Track]| -> usize {
            let pairs = |t: &Track| t.values().windows(2).filter(|p| p[0] == p[1]).count();
            tracks.iter().map(pairs).sum()
        };
        let good = rolls(&rules.good, rules.length);
        let poor = rolls(&rules.poor, rules.length);
        assert!(tops(&good) > tops(&poor));
        assert!(repeats(&poor) > repeats(&good));
        Ok(())
    }

    #[test]
    fn a_printed_track_keeps_its_values_and_starts_where_marked() {
        let fixed = FixedTrack {
            track: vec![2, 3, 3, 4, 5, 6, 6, 7],
            start: 3,
        };
        let track = Track::fixed(&fixed);
        assert_eq!(track.values(), fixed.track.as_slice());
        assert_eq!(track.value(), Some(4));
        assert_eq!(track.hurt(), 0);
    }

    #[test]
    fn printed_and_rolled_tracks_mix() -> TestResult {
        let rules = rules()?;
        let fixed = FixedTrack {
            track: vec![1, 2, 3, 4],
            start: 0,
        };
        let spec = CharacterStats {
            might: StatTrack::FixedTrack(fixed.clone()),
            speed: StatTrack::Quality(Quality::Good),
            sanity: StatTrack::Quality(Quality::Poor),
            knowledge: StatTrack::FixedTrack(fixed),
        };
        let stats = Stats::new(&spec, &rules, &mut fastrand::Rng::with_seed(9));
        assert_eq!(stats.might.values(), &[1, 2, 3, 4]);
        assert_eq!(stats.might.value(), Some(1));
        assert_eq!(stats.speed.values().len() as u32, rules.length);
        Ok(())
    }

    #[test]
    fn adjusting_stops_at_death_and_the_top() -> TestResult {
        let rules = rules()?;
        let mut rng = fastrand::Rng::with_seed(9);
        let mut track = Track::roll(&rules.average, rules.length, &mut rng);
        track.adjust(100);
        assert_eq!(track.level(), track.values().len());
        track.adjust(-100);
        assert!(track.is_dead());
        assert_eq!(track.value(), None);
        track.adjust(1);
        assert_eq!(track.value(), track.values().first().copied());
        Ok(())
    }

    #[test]
    fn healing_goes_back_to_the_start_and_no_further() -> TestResult {
        let rules = rules()?;
        let mut rng = fastrand::Rng::with_seed(9);
        let mut track = Track::roll(&rules.average, rules.length, &mut rng);
        let start = track.level();
        track.adjust(-2);
        assert_eq!(track.hurt(), 2);
        track.heal();
        assert_eq!((track.level(), track.hurt()), (start, 0));
        track.adjust(1);
        track.heal();
        assert_eq!(track.level(), start + 1);
        Ok(())
    }

    #[test]
    fn losing_an_item_does_not_kill() -> TestResult {
        let rules = rules()?;
        let mut rng = fastrand::Rng::with_seed(9);
        let mut track = Track::roll(&rules.average, rules.length, &mut rng);
        let start = track.level() as i32;
        assert_eq!(track.adjust_alive(-100), 1 - start);
        assert_eq!(track.level(), 1);
        assert_eq!(track.adjust_alive(100), track.values().len() as i32 - 1);
        Ok(())
    }
}
