//! Which projects the library shows, in which order, and the line under a name.
use crate::{recent::Opened, source::ProjectRef};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
    /// The one opened last here comes first; projects never opened follow by name.
    #[default]
    Opened,
    Name,
}

impl Order {
    pub const ALL: [Self; 2] = [Self::Opened, Self::Name];

    pub fn text(self) -> &'static str {
        match self {
            Self::Opened => "Last opened",
            Self::Name => "Name",
        }
    }
}

/// The projects whose name or slug contains `search`, in `order`.
pub fn select<'a>(
    projects: &'a [ProjectRef],
    search: &str,
    order: Order,
    opened: &Opened,
) -> Vec<&'a ProjectRef> {
    let wanted = search.trim().to_lowercase();
    let mut found: Vec<(u64, String, &ProjectRef)> = projects
        .iter()
        .map(|project| (project, project.name.to_lowercase()))
        .filter(|(project, name)| name.contains(&wanted) || project.slug.contains(&wanted))
        .map(|(project, name)| {
            let at = match order {
                Order::Opened => opened.get(&project.project_id).copied().unwrap_or(0),
                Order::Name => 0,
            };
            (at, name, project)
        })
        .collect();
    found.sort_by(|(a_at, a, a_project), (b_at, b, b_project)| {
        let ids = || a_project.project_id.cmp(&b_project.project_id);
        b_at.cmp(a_at).then_with(|| a.cmp(b)).then_with(ids)
    });
    found.into_iter().map(|(_, _, project)| project).collect()
}

/// `3 pages · r128 · Just now`, without what is not known.
pub fn detail(pages: Option<usize>, revision: u64, opened: Option<String>) -> String {
    let pages = pages.map(|pages| match pages {
        1 => "1 page".into(),
        _ => format!("{pages} pages"),
    });
    let parts = [pages, Some(format!("r{revision}")), opened];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    parts.join(" · ")
}

/// How long ago the Unix second `at` was, by the time passed: a day is 24 hours, not a date.
pub fn ago(now: u64, at: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let passed = now.saturating_sub(at);
    let days = passed / DAY;
    match passed {
        0..MINUTE => "Just now".into(),
        MINUTE..HOUR => format!("{} min ago", passed / MINUTE),
        HOUR..DAY => match passed / HOUR {
            1 => "1 hour ago".into(),
            hours => format!("{hours} hours ago"),
        },
        _ => match days {
            1 => "Yesterday".into(),
            2..=6 => format!("{days} days ago"),
            7..=13 => "Last week".into(),
            14..=29 => format!("{} weeks ago", days / 7),
            30..=59 => "Last month".into(),
            60..=364 => format!("{} months ago", days / 30),
            365..=729 => "Last year".into(),
            _ => format!("{} years ago", days / 365),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projects() -> Vec<ProjectRef> {
        [
            ("1", "alpha", "Tide clock"),
            ("2", "beta", "harbor"),
            ("3", "gamma", "Café Kit"),
        ]
        .map(|(id, slug, name)| ProjectRef {
            project_id: id.into(),
            slug: slug.into(),
            name: name.into(),
            revision: 1,
        })
        .to_vec()
    }

    fn ids(search: &str, order: Order, opened: &[(&str, u64)]) -> String {
        let opened = opened.iter().map(|(id, at)| ((*id).into(), *at)).collect();
        select(&projects(), search, order, &opened)
            .into_iter()
            .map(|project| project.project_id.as_str())
            .collect()
    }

    #[test]
    fn projects_are_ordered_by_name_or_by_the_last_time_they_were_opened() {
        assert_eq!(ids("", Order::Name, &[("1", 5)]), "321");
        assert_eq!(ids("", Order::Opened, &[("1", 5), ("2", 9)]), "213");
        assert_eq!(ids("", Order::Opened, &[]), "321", "never opened: by name");
    }

    #[test]
    fn the_search_finds_names_and_slugs_in_any_case() {
        assert_eq!(ids(" HARB ", Order::Name, &[]), "2");
        assert_eq!(ids("CAFÉ", Order::Name, &[]), "3");
        assert_eq!(ids("alp", Order::Name, &[]), "1");
        assert_eq!(ids("nothing", Order::Name, &[]), "");
    }

    #[test]
    fn the_line_leaves_out_what_is_not_known() {
        let opened = Some("Yesterday".into());
        assert_eq!(detail(Some(3), 128, opened), "3 pages · r128 · Yesterday");
        assert_eq!(detail(Some(1), 2, None), "1 page · r2");
        assert_eq!(detail(None, 2, None), "r2");
    }

    #[test]
    fn time_is_told_in_the_largest_unit_that_fits() {
        let (minute, hour, day) = (60, 3600, 86_400);
        for (passed, text) in [
            (0, "Just now"),
            (minute - 1, "Just now"),
            (minute, "1 min ago"),
            (hour - 1, "59 min ago"),
            (hour, "1 hour ago"),
            (day - 1, "23 hours ago"),
            (day, "Yesterday"),
            (2 * day, "2 days ago"),
            (7 * day - 1, "6 days ago"),
            (7 * day, "Last week"),
            (14 * day, "2 weeks ago"),
            (30 * day, "Last month"),
            (60 * day, "2 months ago"),
            (364 * day, "12 months ago"),
            (365 * day, "Last year"),
            (800 * day, "2 years ago"),
        ] {
            assert_eq!(ago(1_000_000_000, 1_000_000_000 - passed), text);
        }
        assert_eq!(ago(10, 20), "Just now", "the clock was set back");
    }
}
