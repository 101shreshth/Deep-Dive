//! How long each command took, from the end of the request to the finished task. Never holds what was asked.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The newest measurements kept of each kind.
const KEPT: usize = 400;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoopTiming {
    /// Unix seconds when the command finished.
    pub at: i64,
    pub provider: String,
    pub model: String,
    pub effort: String,
    /// Measured by the benchmark, not by a task of the user's.
    pub benchmark: bool,
    pub spoken: bool,
    pub success: bool,
    pub steps: usize,
    pub model_calls: usize,
    /// From the last spoken word until the command was understood.
    pub hearing_ms: u64,
    /// Reading the screen and reaching the model.
    pub ready_ms: u64,
    pub actions_ms: u64,
    /// Looking at what the actions changed.
    pub checks_ms: u64,
    pub total_ms: u64,
    /// From the end of the request until the first action on screen.
    pub first_action_ms: Option<u64>,
}

impl LoopTiming {
    /// Hearing, getting ready, waiting for the model, acting, checking. They add up to the whole loop.
    pub fn stages(&self) -> [u64; 5] {
        let mut left = self.total_ms;
        let mut take = |ms: u64| { let ms = ms.min(left); left -= ms; ms };
        let [hearing, ready, actions, checks] = [self.hearing_ms, self.ready_ms, self.actions_ms, self.checks_ms].map(&mut take);
        [hearing, ready, left, actions, checks]
    }
}

/// One model at one effort, across every run of the benchmark.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// The run in the middle. Its stages are one real run, not a blend of several.
    pub median: LoopTiming,
    /// Every passed run, fastest first.
    pub passed_ms: Vec<u64>,
    pub runs: usize,
}

/// Fastest first. A failed run has no meaningful time, so it only lowers the pass count.
pub fn compare(timings: &[LoopTiming]) -> Vec<Comparison> {
    let mut groups: Vec<Vec<&LoopTiming>> = Vec::new();
    for t in timings.iter().filter(|t| t.benchmark) {
        let same = |g: &&mut Vec<&LoopTiming>| (&g[0].provider, &g[0].model, &g[0].effort) == (&t.provider, &t.model, &t.effort);
        match groups.iter_mut().find(same) {
            Some(group) => group.push(t),
            None => groups.push(vec![t]),
        }
    }
    let mut rows: Vec<_> = groups.into_iter().map(|group| {
        let mut passed: Vec<_> = group.iter().copied().filter(|t| t.success).collect();
        passed.sort_by_key(|t| t.total_ms);
        Comparison {
            median: median(&passed).unwrap_or(group[0]).clone(),
            passed_ms: passed.iter().map(|t| t.total_ms).collect(),
            runs: group.len(),
        }
    }).collect();
    rows.sort_by_key(|r| (r.passed_ms.is_empty(), r.median.total_ms));
    rows
}

/// The middle of a list already sorted by time. An even count takes the slower of the middle two.
fn median<'a>(sorted: &[&'a LoopTiming]) -> Option<&'a LoopTiming> {
    sorted.get(sorted.len() / 2).copied()
}

/// The typical time of the user's own finished tasks.
pub fn typical(timings: &[LoopTiming]) -> Option<&LoopTiming> {
    let mut own: Vec<_> = timings.iter().filter(|t| !t.benchmark && t.success).collect();
    own.sort_by_key(|t| t.total_ms);
    median(&own)
}

pub fn path() -> PathBuf {
    buadive_core::AppConfig::config_path().with_file_name("loop-times.json")
}

pub fn load(path: &Path) -> Vec<LoopTiming> {
    std::fs::read(path).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
}

pub fn append(path: &Path, timing: LoopTiming) -> std::io::Result<()> {
    let mut all = load(path);
    all.push(timing);
    let extra = |benchmark| all.iter().filter(|t| t.benchmark == benchmark).count().saturating_sub(KEPT);
    let mut drop = [extra(false), extra(true)];
    all.retain(|t| {
        let drop = &mut drop[usize::from(t.benchmark)];
        let keep = *drop == 0;
        *drop = drop.saturating_sub(1);
        keep
    });
    save(path, &all)
}

/// Forgets the benchmark's runs, or the times of the user's own tasks.
pub fn clear(path: &Path, benchmark: bool) -> std::io::Result<()> {
    let mut all = load(path);
    all.retain(|t| t.benchmark != benchmark);
    save(path, &all)
}

fn save(path: &Path, all: &[LoopTiming]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, serde_json::to_vec(all)?)?;
    std::fs::rename(temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(model: &str, total_ms: u64, success: bool) -> LoopTiming {
        LoopTiming { model: model.into(), total_ms, success, benchmark: true, ..Default::default() }
    }

    #[test]
    fn stages_always_add_up_to_the_whole_loop() {
        let t = LoopTiming { total_ms: 5000, hearing_ms: 800, ready_ms: 300, actions_ms: 900, checks_ms: 400, ..Default::default() };
        assert_eq!(t.stages(), [800, 300, 2600, 900, 400]);
        // Work that overlapped the speech cannot make a stage longer than the loop.
        let t = LoopTiming { total_ms: 1000, actions_ms: 1500, checks_ms: 200, ..Default::default() };
        assert_eq!(t.stages(), [0, 0, 0, 1000, 0]);
    }

    #[test]
    fn models_rank_by_their_median_passed_run() {
        let runs = [run("a", 9000, true), run("b", 4000, true), run("a", 3000, true), run("b", 100, false),
            run("a", 3500, true), run("b", 5000, true), run("c", 50, false),
            LoopTiming { benchmark: false, ..run("a", 1, true) }];
        let rows = compare(&runs);
        assert_eq!(rows.iter().map(|r| (r.median.model.as_str(), r.median.total_ms, r.passed_ms.len(), r.runs)).collect::<Vec<_>>(),
            [("a", 3500, 3, 3), ("b", 5000, 2, 3), ("c", 50, 0, 1)]);
        assert_eq!(typical(&runs).unwrap().total_ms, 1);
    }

    #[test]
    fn the_newest_runs_of_each_kind_are_kept() {
        let path = std::env::temp_dir().join(format!("deep-dive-loop-{}", std::process::id())).join("loop-times.json");
        let own = LoopTiming { total_ms: 7, ..Default::default() };
        append(&path, own.clone()).unwrap();
        save(&path, &[vec![own.clone()], (0..KEPT as u64).map(|i| run("a", i, true)).collect()].concat()).unwrap();
        append(&path, run("a", 999, true)).unwrap();
        let all = load(&path);
        assert_eq!((all.len(), &all[0], all[1].total_ms, all[KEPT].total_ms), (KEPT + 1, &own, 1, 999));
        clear(&path, true).unwrap();
        assert_eq!(load(&path), [own]);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
