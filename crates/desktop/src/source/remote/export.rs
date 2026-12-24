//! An export over HTTP, as `web/src/nodeExport.ts` does it: request it, wait for its job, read
//! its file.
use super::{unreachable, Inner, REQUEST_TIMEOUT};
use crate::source::{Export, Result, SourceError};
use reqwest::{Method, RequestBuilder};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::Instant;

/// How long the server may hold the first answer until the file is ready.
const WAIT_MS: u64 = 10_000;
const POLL: Duration = Duration::from_millis(500);

impl Inner {
    pub(super) async fn export(&self, export: &Export) -> Result<Vec<u8>> {
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        let url = self.url(&["projects", &export.project, "exports"]);
        let body = json!({"nodeIds":[export.node],"revision":export.revision,
            "settings":[{"format":export.format.extension()}],"waitMs":WAIT_MS});
        let mut answer = self
            .json(|| self.request(Method::POST, url.clone()).json(&body))
            .await?;
        // One node and one format were asked for. An answer without them is no job at all.
        let mut job = answer
            .pointer_mut("/exports/0")
            .map(Value::take)
            .unwrap_or_default();
        let id = job["jobId"].as_str().unwrap_or_default().to_owned();
        while job["status"] == "pending" {
            if Instant::now() >= deadline {
                return Err(SourceError::new("JOB_TIMEOUT", "The export takes too long"));
            }
            tokio::time::sleep(POLL).await;
            job = self
                .json(|| self.request(Method::GET, self.url(&["jobs", &id])))
                .await?;
        }
        if job["status"] != "ready" {
            let text = |key: &str| job["error"][key].as_str();
            return Err(SourceError::new(
                text("code").unwrap_or("INVALID_RESPONSE"),
                text("message").unwrap_or("The server gave no export"),
            ));
        }
        // The address follows from the job; one the answer names is never requested.
        self.bytes(&["jobs", &id, "files", "0"]).await
    }

    async fn json(&self, request: impl Fn() -> RequestBuilder) -> Result<Value> {
        let text = self
            .send(request)
            .await?
            .text()
            .await
            .map_err(unreachable)?;
        serde_json::from_str(&text)
            .map_err(|_| SourceError::new("INVALID_RESPONSE", "Invalid export answer"))
    }
}
