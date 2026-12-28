//! What the projects in node memory take, in the amounts the app shows. The total is the sum of
//! the projects' amounts as they are shown, not of their bytes: so the numbers on screen always
//! add up, and unloading a project takes off what its row said.
use fagent_server::embed::ResidentMemory;
use std::fmt;

const MB: u64 = 1024 * 1024;
/// From here on, in tenths of a MB, amounts are in GB.
const GB: u64 = 10 * 1024;

/// RAM as it is shown: whole MB, and from 1024 MB on GB with one decimal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Amount {
    /// A tenth of a GB is 102.4 MB, so tenths of a MB hold both without a rest.
    tenths: u64,
}

impl Amount {
    /// 1 MB at least: no row of a project in memory says that it takes nothing.
    pub fn of_project(bytes: u64) -> Self {
        let whole = (bytes + MB / 2) / MB;
        Self::shown(10 * whole.max(1))
    }

    fn shown(tenths: u64) -> Self {
        let tenths = match tenths {
            0..GB => tenths,
            // Tenths of a GB.
            _ => (tenths + 512) / 1024 * 1024,
        };
        Self { tenths }
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.tenths {
            tenths @ 0..GB => write!(f, "{} MB", tenths / 10),
            tenths => write!(f, "{}.{} GB", tenths / GB, tenths % GB / 1024),
        }
    }
}

/// One project in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resident {
    pub project: String,
    pub amount: Amount,
}

/// All of them, the largest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usage {
    pub projects: Vec<Resident>,
    pub total: Amount,
}

impl Usage {
    pub fn new(memory: ResidentMemory) -> Self {
        let mut projects: Vec<_> = memory
            .projects
            .into_iter()
            .map(|project| Resident {
                amount: Amount::of_project(project.bytes),
                project: project.project_id,
            })
            .collect();
        // By what is shown: rows that say the same do not change places.
        projects.sort_by(|a, b| {
            let largest_first = b.amount.cmp(&a.amount);
            largest_first.then_with(|| a.project.cmp(&b.project))
        });
        let sum = projects.iter().map(|project| project.amount.tenths).sum();
        Self {
            total: Amount::shown(sum),
            projects,
        }
    }
}

/// How much of it is on screen, and so what is worth telling.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Watched {
    /// The window is hidden.
    #[default]
    Nothing,
    /// The status bar.
    Total,
    /// The popover as well.
    Projects,
}

impl Watched {
    /// `now` looks different from what the screen has.
    pub fn differs(self, shown: Option<&Usage>, now: &Usage) -> bool {
        match self {
            Self::Nothing => false,
            Self::Total => shown.is_none_or(|shown| shown.total != now.total),
            Self::Projects => shown != Some(now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fagent_server::embed::ResidentProject;

    fn usage(megabytes: &[f64]) -> Usage {
        let projects = megabytes.iter().enumerate();
        let projects: Vec<_> = projects
            .map(|(index, megabytes)| ResidentProject {
                project_id: format!("p{index}"),
                bytes: (megabytes * MB as f64) as u64,
            })
            .collect();
        Usage::new(ResidentMemory {
            total_bytes: projects.iter().map(|project| project.bytes).sum(),
            projects,
        })
    }

    /// The rows and the total as they are read.
    fn read(megabytes: &[f64]) -> (Vec<String>, String) {
        let usage = usage(megabytes);
        let rows = usage.projects.iter().map(|row| row.amount.to_string());
        (rows.collect(), usage.total.to_string())
    }

    #[test]
    fn amounts_are_whole_megabytes_and_then_gigabytes_with_a_decimal() {
        let shown = [0.0, 0.01, 1.49, 1.5, 356.2, 1023.4, 1023.5, 1024.0, 1228.0]
            .map(|megabytes| Amount::of_project((megabytes * MB as f64) as u64).to_string());
        assert_eq!(
            shown,
            ["1 MB", "1 MB", "1 MB", "2 MB", "356 MB", "1023 MB", "1.0 GB", "1.0 GB", "1.2 GB"]
        );
        let large = Amount::of_project(20 * 1024 * MB - MB);
        assert_eq!(large.to_string(), "20.0 GB");
        assert_eq!(Usage::default().total.to_string(), "0 MB");
    }

    #[test]
    fn the_rows_add_up_to_the_total_after_rounding() {
        // Their bytes are 4 MB and 1.6 MB.
        let (rows, total) = read(&[1.4, 1.4, 1.2]);
        assert_eq!(
            (rows.join(" + "), total.as_str()),
            ("1 MB + 1 MB + 1 MB".into(), "3 MB")
        );
        let (rows, total) = read(&[0.6, 0.5, 0.5]);
        assert_eq!((rows.len(), total.as_str()), (3, "3 MB"));
        // Their bytes are 2.7 GB.
        let (rows, total) = read(&[1.34 * 1024.0, 1.34 * 1024.0]);
        assert_eq!(
            (rows.join(" + "), total.as_str()),
            ("1.3 GB + 1.3 GB".into(), "2.6 GB")
        );
        let (rows, total) = read(&[1.2 * 1024.0, 148.0, 96.0]);
        assert_eq!(rows, ["1.2 GB", "148 MB", "96 MB"]);
        assert_eq!(total, "1.4 GB");
        assert_eq!(read(&[600.0, 423.0]).1, "1023 MB");
        assert_eq!(read(&[600.0, 424.0]).1, "1.0 GB");
    }

    /// What a reader gets who adds the rows, with 1024 MB to a GB, in any mix of sizes.
    #[test]
    fn any_rows_add_up() {
        let number = |text: &str| -> f64 {
            let (number, unit) = text.split_once(' ').unwrap();
            let number: f64 = number.parse().unwrap();
            if unit == "GB" {
                number * 1024.0
            } else {
                number
            }
        };
        let mut seed = 7u64;
        for count in 1..200 {
            let sizes: Vec<f64> = (0..count % 12)
                .map(|_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    let share = (seed >> 40) as f64 / (1u64 << 24) as f64;
                    share.powi(6) * 3000.0
                })
                .collect();
            let (rows, total) = read(&sizes);
            let sum = rows.iter().fold(0.0, |sum, row| sum + number(row));
            let expected = if sum < 1024.0 {
                format!("{sum:.0} MB")
            } else {
                format!("{:.1} GB", ((sum / 102.4) + 1e-6).round() / 10.0)
            };
            assert_eq!(total, expected, "{rows:?}");
        }
    }

    #[test]
    fn the_largest_is_first_and_equal_rows_keep_their_places() {
        let ids = |megabytes: &[f64]| -> Vec<String> {
            let rows = usage(megabytes).projects.into_iter();
            rows.map(|row| row.project).collect()
        };
        assert_eq!(ids(&[38.0, 148.0, 74.0]), ["p1", "p2", "p0"]);
        assert_eq!(ids(&[10.1, 10.2, 9.0]), ids(&[10.2, 10.1, 9.0]));
    }

    #[test]
    fn only_a_change_that_can_be_seen_is_one() {
        let before = usage(&[20.0, 10.0]);
        let same = usage(&[20.2, 9.8]);
        let moved = usage(&[21.0, 9.0]);
        let more = usage(&[21.0, 10.0]);
        let differs = |watched: Watched, now| watched.differs(Some(&before), now);
        for watched in [Watched::Nothing, Watched::Total, Watched::Projects] {
            assert!(!differs(watched, &same));
        }
        assert!(!differs(Watched::Total, &moved) && differs(Watched::Projects, &moved));
        assert!(!differs(Watched::Nothing, &more) && differs(Watched::Total, &more));
        assert!(
            Watched::Total.differs(None, &Usage::default()),
            "0 MB is news at first"
        );
        assert!(!Watched::Nothing.differs(None, &more));
    }
}
