//! The "Test" buttons of the settings page. Each answers with [`Message::Tested`] and changes
//! nothing.
use super::{resolve, Message, Test, Worker};
use crate::{
    service::{own_server, test_database, test_external, test_port, DatabaseReport, Target},
    settings::Draft,
};
use fagent_server::embed::SqliteProbe;

impl Worker {
    pub(super) fn test_port(&self, id: u64, port: u16) {
        let own = self.service.status().listener.and_then(|origin| {
            let (_, port) = origin.rsplit_once(':')?;
            port.parse().ok()
        });
        let notify = self.notify.clone();
        tokio::spawn(async move {
            let text = test_port(port, own).await;
            let ok = text == "Free" || own == Some(port);
            let test = Test::Port { ok, text };
            notify(Message::Tested { id, test });
        });
    }

    pub(super) fn test_database(&self, id: u64, draft: Draft) {
        let open = self
            .service
            .storage()
            .map(|(options, storage)| (options.clone(), storage.clone()));
        let (notify, secrets) = (self.notify.clone(), self.secrets.clone());
        tokio::spawn(async move {
            let (ok, text) = match resolve(draft, secrets).await {
                Ok(Target::Local { database, .. }) => {
                    let report = test_database(&database, open).await;
                    let bad = matches!(
                        report,
                        DatabaseReport::Failed(_) | DatabaseReport::Sqlite(SqliteProbe::Locked)
                    );
                    (!bad, report.to_string())
                }
                Ok(Target::External { .. }) => return,
                Err(message) => (false, message),
            };
            let test = Test::Database { ok, text };
            notify(Message::Tested { id, test });
        });
    }

    pub(super) fn test_external(&self, id: u64, draft: Draft) {
        let (notify, secrets) = (self.notify.clone(), self.secrets.clone());
        let own = self.service.is_own(&draft.settings.external_url);
        tokio::spawn(async move {
            let result = match resolve(draft, secrets).await {
                Ok(Target::External { .. }) if own => Err(own_server().message),
                Ok(Target::External { url, password }) => test_external(&url, password)
                    .await
                    .map_err(|error| error.message),
                Ok(Target::Local { .. }) => return,
                Err(message) => Err(message),
            };
            let (ok, text) = match result {
                Ok(info) => {
                    let version = info.version.as_deref().unwrap_or("(older version)");
                    let access = if info.read_only { " · Read only" } else { "" };
                    let live = if info.live_updates { "on" } else { "off" };
                    let text = format!("FAgent {version}{access} · Live updates {live}");
                    (true, text)
                }
                Err(message) => (false, message),
            };
            let test = Test::External { ok, text };
            notify(Message::Tested { id, test });
        });
    }
}
