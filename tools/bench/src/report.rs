use std::time::Duration;

use serde_json::{Value, json};

#[derive(Default)]
pub struct Report {
    timings: Vec<Timing>,
    facts: Vec<(String, String)>,
    failures: Vec<String>,
}

struct Timing {
    name: String,
    sorted: Vec<f64>,
    limit: Option<f64>,
}

impl Timing {
    fn percentile(&self, share: f64) -> f64 {
        let rank = (self.sorted.len() as f64 * share).ceil() as usize;
        self.sorted[rank.max(1) - 1]
    }

    fn verdict(&self) -> &'static str {
        match self.limit {
            None => "-",
            Some(limit) if self.percentile(0.95) < limit => "pass",
            Some(_) => "MISS",
        }
    }
}

impl Report {
    pub fn time(&mut self, name: &str, samples: &[Duration], limit_ms: Option<f64>) {
        assert!(!samples.is_empty(), "{name} has no samples");
        let mut sorted: Vec<_> = samples
            .iter()
            .map(|sample| sample.as_secs_f64() * 1000.0)
            .collect();
        sorted.sort_by(f64::total_cmp);
        self.timings.push(Timing {
            name: name.to_owned(),
            sorted,
            limit: limit_ms,
        });
    }

    pub fn fact(&mut self, name: &str, value: impl ToString) {
        self.facts.push((name.to_owned(), value.to_string()));
    }

    pub fn fail(&mut self, reason: String) {
        self.failures.push(reason);
    }

    pub fn passed(&self) -> bool {
        self.failures.is_empty() && self.timings.iter().all(|timing| timing.verdict() != "MISS")
    }

    pub fn print(&self) {
        println!("| Measure | Runs | p50 | p95 | p99 | Worst | Limit | Result |");
        println!("|---|---|---|---|---|---|---|---|");
        for timing in &self.timings {
            let limit = timing
                .limit
                .map_or("-".to_owned(), |limit| format!("{limit} ms"));
            println!(
                "| {} | {} | {:.1} ms | {:.1} ms | {:.1} ms | {:.1} ms | {limit} | {} |",
                timing.name,
                timing.sorted.len(),
                timing.percentile(0.5),
                timing.percentile(0.95),
                timing.percentile(0.99),
                timing.percentile(1.0),
                timing.verdict(),
            );
        }
        for (name, value) in &self.facts {
            println!("{name}: {value}");
        }
        for reason in &self.failures {
            println!("FAILED: {reason}");
        }
    }

    pub fn to_json(&self) -> String {
        let timings: Vec<_> = self
            .timings
            .iter()
            .map(|timing| {
                json!({
                    "name": timing.name,
                    "p50": timing.percentile(0.5),
                    "p95": timing.percentile(0.95),
                    "p99": timing.percentile(0.99),
                    "worst": timing.percentile(1.0),
                    "limit": timing.limit,
                    "result": timing.verdict(),
                })
            })
            .collect();
        let facts: serde_json::Map<_, _> = self
            .facts
            .iter()
            .map(|(name, value)| (name.clone(), Value::from(value.as_str())))
            .collect();
        json!({ "timings": timings, "facts": facts }).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(samples: &[u64]) -> Report {
        let samples: Vec<_> = samples.iter().copied().map(Duration::from_millis).collect();
        let mut report = Report::default();
        report.time("redraw", &samples, Some(16.0));
        report
    }

    #[test]
    fn the_95th_percentile_decides() {
        let mut samples = vec![10; 95];
        samples.extend([500; 5]);
        assert!(report(&samples).passed());

        samples[0] = 500;
        assert!(!report(&samples).passed());
    }

    #[test]
    fn exactly_the_limit_is_a_miss() {
        assert!(!report(&[16]).passed());
    }
}
