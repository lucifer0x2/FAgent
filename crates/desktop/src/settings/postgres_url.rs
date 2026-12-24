//! A PostgreSQL connection URL as it may be saved and shown: without its password.
use fagent_storage::is_redacted_postgres_url;

const EXAMPLE: &str = "Enter a URL such as postgresql://user:password@host/database";
const ENCODE: &str = "Percent-encode special characters in the URL's password: \
                      # as %23, / as %2F, ? as %3F, @ as %40, % as %25";
const UNREADABLE: &str =
    "The database driver cannot read this URL: check its port and the options after “?”";

/// `url` without its password, and whether it had one. Only the URL form is accepted.
///
/// The driver and the URL syntax disagree about where a login ends when it holds a raw `/`,
/// `?`, `#` or a second `@`. What one of them takes for a host or a path may then be a piece of
/// the password, so such a URL is refused. The rest is cut as the driver reads it, and the
/// driver confirms that no password is left.
pub fn redact_postgres(url: &str) -> Result<(String, bool), String> {
    let url = url.trim();
    let (scheme, rest) = url
        .split_once("://")
        .filter(|(scheme, _)| matches!(*scheme, "postgresql" | "postgres"))
        .ok_or(EXAMPLE)?;
    let (login, place) = match rest.split_once('@') {
        Some((login, place)) => (Some(login), place),
        None => (None, rest),
    };
    let misread = login.is_some_and(|login| login.contains(['/', '?', '#']));
    if misread || place.contains(['@', '#']) || place.contains(char::is_whitespace) {
        return Err(ENCODE.into());
    }

    let mut redacted = format!("{scheme}://");
    let mut secret = false;
    if let Some(login) = login {
        let (user, password) = login
            .split_once(':')
            .map_or((login, None), |(user, password)| (user, Some(password)));
        secret |= password.is_some();
        redacted.push_str(user);
        redacted.push('@');
    }
    let (place, options) = place.split_once('?').unwrap_or((place, ""));
    redacted.push_str(place);
    let mut mark = '?';
    for option in options.split('&').filter(|option| !option.is_empty()) {
        if option.starts_with("password=") {
            secret = true;
            continue;
        }
        redacted.push(mark);
        redacted.push_str(option);
        mark = '&';
    }
    match is_redacted_postgres_url(url, &redacted) {
        Ok(true) => Ok((redacted, secret)),
        Ok(false) => Err(ENCODE.into()),
        Err(_) => Err(UNREADABLE.into()),
    }
}

/// The host of a PostgreSQL URL for display, with its port; never credentials.
pub fn postgres_host(url: &str) -> String {
    let Ok((url, _)) = redact_postgres(url) else {
        return "?".into();
    };
    let place = url.split_once("://").map_or("", |(_, rest)| rest);
    let place = place.split_once('@').map_or(place, |(_, place)| place);
    match place.split(['/', '?']).next() {
        Some("") | None => "local socket".into(),
        Some(host) => host.into(),
    }
}
