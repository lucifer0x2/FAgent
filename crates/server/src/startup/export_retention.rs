//! `--export-ttl-secs` / `FAGENT_EXPORT_TTL_SECS` and `--export-budget-mib` /
//! `FAGENT_EXPORT_BUDGET_MIB`: how long and how many bytes of export download files the server
//! keeps in memory. A flag overrides its variable; unset or empty keeps the default.
use fagent_server::ExportRetention;
use std::{
    env::{self, VarError},
    time::Duration,
};

const TTL_SECS: (u64, u64) = (60, 7 * 24 * 60 * 60);
/// The floor is one export job's file budget, so the newest job always fits.
const BUDGET_MIB: (u64, u64) = (48, 8192);
const MIB: usize = 1024 * 1024;

/// The retention from the flags (`None` when not given) and the environment.
pub(super) fn export_retention(
    ttl: Option<String>,
    budget: Option<String>,
) -> Result<ExportRetention, String> {
    parse(ttl, budget, |name| env::var(name))
}

fn parse(
    ttl: Option<String>,
    budget: Option<String>,
    lookup: impl Fn(&str) -> Result<String, VarError>,
) -> Result<ExportRetention, String> {
    let defaults = ExportRetention::default();
    let read = |flag: &str, env: &str, given: Option<String>, (low, high): (u64, u64), unit| {
        let (name, value) = match given {
            Some(value) => (flag, value),
            None => match lookup(env) {
                Ok(value) => (env, value),
                Err(VarError::NotPresent) => return Ok(None),
                Err(VarError::NotUnicode(_)) => (env, String::from("?")),
            },
        };
        if value.is_empty() && name == env {
            return Ok(None);
        }
        let digits = value.len() <= 9 && value.bytes().all(|b| b.is_ascii_digit());
        digits
            .then(|| value.parse::<u64>().ok())
            .flatten()
            .filter(|n| (low..=high).contains(n))
            .map(Some)
            .ok_or_else(|| format!("{name} must be a whole number of {unit} from {low} to {high}"))
    };
    let ttl = read(
        "--export-ttl-secs",
        "FAGENT_EXPORT_TTL_SECS",
        ttl,
        TTL_SECS,
        "seconds",
    )?;
    let budget = read(
        "--export-budget-mib",
        "FAGENT_EXPORT_BUDGET_MIB",
        budget,
        BUDGET_MIB,
        "MiB",
    )?;
    Ok(ExportRetention {
        ttl: ttl.map_or(defaults.ttl, Duration::from_secs),
        max_bytes: budget.map_or(defaults.max_bytes, |mib| (mib as usize).saturating_mul(MIB)),
    })
}

#[cfg(test)]
mod tests {
    use super::parse;
    use std::{env::VarError, time::Duration};

    fn with(
        ttl: Option<&str>,
        budget: Option<&str>,
        pairs: &[(&str, &str)],
    ) -> Result<(u64, usize), String> {
        parse(ttl.map(str::to_owned), budget.map(str::to_owned), |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
                .ok_or(VarError::NotPresent)
        })
        .map(|r| (r.ttl.as_secs(), r.max_bytes / (1024 * 1024)))
    }

    #[test]
    fn unset_or_empty_keeps_the_defaults() {
        let defaults = fagent_server::ExportRetention::default();
        assert_eq!(defaults.ttl, Duration::from_secs(86_400));
        assert_eq!(with(None, None, &[]), Ok((86_400, 512)));
        let empty = [
            ("FAGENT_EXPORT_TTL_SECS", ""),
            ("FAGENT_EXPORT_BUDGET_MIB", ""),
        ];
        assert_eq!(with(None, None, &empty), Ok((86_400, 512)));
    }

    #[test]
    fn flags_override_the_environment_within_the_ranges() {
        let env = [
            ("FAGENT_EXPORT_TTL_SECS", "3600"),
            ("FAGENT_EXPORT_BUDGET_MIB", "1024"),
        ];
        assert_eq!(with(None, None, &env), Ok((3600, 1024)));
        assert_eq!(with(Some("60"), Some("48"), &env), Ok((60, 48)));
        assert_eq!(with(Some("604800"), Some("8192"), &[]), Ok((604_800, 8192)));
        // A bad variable is still an error when the flag sets the other value.
        let bad = [("FAGENT_EXPORT_BUDGET_MIB", "47")];
        assert!(with(Some("60"), None, &bad).is_err());
    }

    #[test]
    fn rejects_values_out_of_range_or_not_digits() {
        for value in ["+60", " 60", "1e3", "59", "604801", "-1", "9999999999"] {
            let error = with(None, None, &[("FAGENT_EXPORT_TTL_SECS", value)]).unwrap_err();
            assert_eq!(
                error, "FAGENT_EXPORT_TTL_SECS must be a whole number of seconds from 60 to 604800",
                "{value}"
            );
            let error = with(Some(value), None, &[]).unwrap_err();
            assert!(error.starts_with("--export-ttl-secs must be"), "{value}");
        }
        for value in ["47", "8193", "0", "", "1.5"] {
            let error = with(None, Some(value), &[]).unwrap_err();
            assert_eq!(
                error, "--export-budget-mib must be a whole number of MiB from 48 to 8192",
                "{value}"
            );
        }
        let error = with(None, None, &[("FAGENT_EXPORT_BUDGET_MIB", "8193")]).unwrap_err();
        assert!(error.starts_with("FAGENT_EXPORT_BUDGET_MIB must be"));
    }
}
