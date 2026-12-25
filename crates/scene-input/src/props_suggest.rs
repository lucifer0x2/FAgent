//! "Did you mean" lookup for an unsupported authored property key.
use crate::props_catalog::PROPS;

/// The catalog key an agent most likely meant: a known alias, a case-insensitive match,
/// then the closest key within two edits. `None` when nothing is plausibly close.
pub fn suggest_prop(key: &str) -> Option<&'static str> {
    suggest_from(key, PROPS.iter().map(|spec| (spec.key, spec.aliases)))
}

/// The same lookup over any table of `(key, aliases)`, such as the animation keys.
pub(crate) fn suggest_from<I>(key: &str, table: I) -> Option<&'static str>
where
    I: Iterator<Item = (&'static str, &'static [&'static str])> + Clone,
{
    if let Some((found, _)) = table.clone().find(|(candidate, aliases)| {
        candidate.eq_ignore_ascii_case(key)
            || aliases.iter().any(|alias| alias.eq_ignore_ascii_case(key))
    }) {
        return Some(found);
    }
    suggest_among(key, table.map(|(candidate, _)| candidate))
}

/// The closest of `candidates` (keys or node IDs) to `key`, ignoring case, within the edit
/// tolerance of a key.
pub fn suggest_among<'a>(
    key: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let lower = key.to_ascii_lowercase();
    // Short keys tolerate one edit so "id" does not turn into "x".
    let tolerance = (lower.len() / 3).clamp(1, 2);
    // A key may be as long as a request and the candidates very many, so it is counted once.
    let shortest = lower.chars().count().saturating_sub(tolerance);
    candidates
        .into_iter()
        .filter(|candidate| candidate.len() >= shortest)
        .filter_map(|candidate| {
            let distance = distance_within(&lower, &candidate.to_ascii_lowercase(), tolerance)?;
            Some((distance, candidate))
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, key)| key)
}

/// Insertions, deletions and substitutions between two strings, or `None` above `max`. A key
/// is whatever a caller wrote and the candidates may be a whole project's IDs, so nothing is
/// compared that cannot come close: lengths too far apart, characters more than `max` places
/// apart, and the rest of a string once every way to match its start is over `max`.
pub(crate) fn distance_within(a: &str, b: &str, max: usize) -> Option<usize> {
    let length = a.chars().count();
    if length.abs_diff(b.chars().count()) > max {
        return None;
    }
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let near = i.saturating_sub(max)..b.len().min(i.saturating_add(max).saturating_add(1));
        // Left of `near` every distance is over `max`; right of it the first row's still
        // stands, which is over it too.
        let mut previous = row[near.start];
        row[near.start] = if near.start == 0 { i + 1 } else { max + 1 };
        let mut least = row[near.start];
        for j in near {
            let substitute = previous + usize::from(ca != b[j]);
            previous = row[j + 1];
            row[j + 1] = substitute.min(row[j] + 1).min(previous + 1);
            least = least.min(row[j + 1]);
        }
        if least > max {
            return None;
        }
    }
    Some(row[b.len()]).filter(|distance| *distance <= max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_case_and_typos_map_to_catalog_keys() {
        assert_eq!(suggest_prop("cornerRadius"), Some("radius"));
        assert_eq!(suggest_prop("color"), Some("fill"));
        assert_eq!(suggest_prop("FONTSIZE"), Some("fontSize"));
        assert_eq!(suggest_prop("opacty"), Some("opacity"));
        assert_eq!(suggest_prop("padding"), Some("layout"));
        // An unsupported Figma property name gets no misleading near-match.
        assert_eq!(suggest_prop("paragraphSpacing"), None);
        assert_eq!(suggest_prop("id"), None);
    }

    #[test]
    fn a_distance_is_told_up_to_the_maximum_only() {
        for (a, b, distance) in [
            ("", "", 0),
            ("gap", "gap", 0),
            ("gpa", "gap", 2),
            ("opacty", "opacity", 1),
            ("fill", "", 4),
            ("kitten", "sitting", 3),
            ("x\u{e9}y", "xy", 1),
        ] {
            assert_eq!(distance_within(a, b, 9), Some(distance), "{a} {b}");
            assert_eq!(distance_within(b, a, distance), Some(distance), "{a} {b}");
            if distance > 0 {
                assert_eq!(distance_within(a, b, distance - 1), None, "{a} {b}");
            }
        }
        // Every pair of short words: a maximum changes no distance within it.
        let words = |n: usize| {
            (0..3_usize.pow(n as u32)).map(move |word| {
                let letters =
                    (0..n as u32).map(|at| char::from(b'a' + (word / 3_usize.pow(at) % 3) as u8));
                letters.collect::<String>()
            })
        };
        let words: Vec<String> = (0..=4).flat_map(words).collect();
        for (a, b) in words.iter().flat_map(|a| words.iter().map(move |b| (a, b))) {
            let distance = distance_within(a, b, usize::MAX).unwrap();
            for max in 0..=5 {
                let within = Some(distance).filter(|distance| *distance <= max);
                assert_eq!(distance_within(a, b, max), within, "{a} {b} {max}");
            }
        }
    }

    #[test]
    fn aliases_never_shadow_a_real_key() {
        for spec in PROPS {
            for alias in spec.aliases {
                assert!(
                    PROPS
                        .iter()
                        .all(|other| !other.key.eq_ignore_ascii_case(alias)),
                    "{alias} is both an alias and a key"
                );
            }
        }
    }
}
