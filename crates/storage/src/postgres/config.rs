use super::*;

/// Blocking-operation limits. The connection string is deliberately not Debug.
#[derive(Clone)]
pub struct PostgresConfig {
    pub(crate) url: String,
    pub connect_timeout: Duration,
    pub statement_timeout: Duration,
    pub lock_timeout: Duration,
    pub operation_timeout: Duration,
    pub pool_size: usize,
    /// Schema holding the runtime tables; first on every session's `search_path`.
    pub schema: super::DatabaseSchema,
}

impl PostgresConfig {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            connect_timeout: Duration::from_secs(3),
            statement_timeout: Duration::from_secs(15),
            lock_timeout: Duration::from_secs(3),
            operation_timeout: Duration::from_secs(30),
            pool_size: 4,
            schema: super::DatabaseSchema::default(),
        }
    }

    pub(super) fn driver(&self) -> Result<::postgres::Config> {
        self.async_driver().map(Into::into)
    }

    /// The same settings for the async driver, which the probe bounds with one deadline.
    pub(super) fn async_driver(&self) -> Result<tokio_postgres::Config> {
        if self.pool_size == 0
            || self.pool_size > 32
            || [
                self.connect_timeout,
                self.statement_timeout,
                self.lock_timeout,
                self.operation_timeout,
            ]
            .iter()
            .any(Duration::is_zero)
        {
            return Err(crate::StorageError::validation(
                "postgres",
                "Invalid database limits",
            ));
        }
        let mut config: tokio_postgres::Config = self.url.parse().map_err(|_| {
            crate::StorageError::validation("postgres", "Invalid database configuration")
        })?;
        config.connect_timeout(self.connect_timeout)
            .tcp_user_timeout(self.operation_timeout)
            .keepalives(true)
            .keepalives_idle(Duration::from_secs(3))
            .keepalives_interval(Duration::from_secs(1))
            .keepalives_retries(3)
            .application_name("fagent-runtime")
            .options(format!(
                "-c search_path={},pg_catalog -c statement_timeout={} -c lock_timeout={} -c idle_in_transaction_session_timeout={} -c synchronous_commit=on",
                self.schema.quoted(), milliseconds(self.statement_timeout), milliseconds(self.lock_timeout), milliseconds(self.operation_timeout),
            ));
        Ok(config)
    }
}

/// Whether `redacted` names the same connection as `url` and holds no password, both as the
/// driver reads them. It is for a host that saves connection URLs where no password may be:
/// the driver is no strict URL parser (a login goes on to the first `@`, over any `/`, `?` or
/// `#`), so only its own reading tells. An error means that the driver cannot read `url`; it
/// never echoes it.
pub fn is_redacted_postgres_url(url: &str, redacted: &str) -> Result<bool> {
    let full: tokio_postgres::Config = url.parse().map_err(|_| {
        crate::StorageError::validation("postgres", "Invalid database configuration")
    })?;
    let Ok(mut rest) = redacted.parse::<tokio_postgres::Config>() else {
        return Ok(false);
    };
    if rest.get_password().is_some() {
        return Ok(false);
    }
    if let Some(password) = full.get_password() {
        rest.password(password);
    }
    Ok(rest == full)
}
