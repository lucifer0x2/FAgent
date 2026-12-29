//! File and inline mutation requests converge before candidate validation/commit.
//! A staged `.ocd` file becomes inline `source`; any other staged file is JSON operations.
//! Once all operations are together, the `svg` of new vectors becomes their `path` and paint.
use super::changed::Summary;
use super::*;
use crate::failures;
use crate::vector::input::{self, Taken};
use fagent_storage::{BatchFile, BatchFileRequest, BatchRequest};
use std::cell::OnceCell;

/// Replaces the `svg` of new vectors in `args["operations"]`, off the async reactor since it
/// reads files and markup. The values' own errors are in `Taken`.
async fn take_svg(state: &AppState, args: &mut Value) -> Result<Taken> {
    let project = args["projectId"].as_str().unwrap_or_default().to_owned();
    let operations = args["operations"].as_array_mut();
    let Some(operations) = operations.filter(|operations| input::any(operations)) else {
        return Ok(Taken::default());
    };
    let mut taking = std::mem::take(operations);
    let (done, taken) = state
        .project(project, move |p| {
            // Inline markup needs no inbox: it is looked up for the first file.
            let files = OnceCell::new();
            let read = |name: &str| match files.get_or_init(|| p.svg_files()) {
                Ok(read) => read(name),
                Err(error) => Err(error.clone()),
            };
            let taken = input::take(&mut taking, read);
            Ok((taking, taken))
        })
        .await?;
    *operations = done;
    Ok(taken)
}

/// The error of a source that did not compile. The lines that did are previewed, never
/// written, to find references to what neither the project nor any line has.
async fn explain(
    state: &AppState,
    mut args: Value,
    mut rejected: Box<crate::ocd::Rejected>,
) -> ApiError {
    let mut found = None;
    if let Some(partial) = &mut rejected.partial {
        if let Some(inline) = args["operations"].as_array_mut() {
            partial.operations.append(inline);
        }
        let operations = &partial.operations;
        // Of a batch that is too long only a part could be previewed, or was compiled: what
        // that part refers to may be created by the rest.
        let whole = operations.len() <= fagent_storage::MAX_BATCH_OPS;
        let mut request = json!({"projectId":args["projectId"],
            "idempotencyKey":args["idempotencyKey"],"operations":operations});
        if whole {
            if let Ok(taken) = take_svg(state, &mut request).await {
                rejected.also(taken.errors);
                found = preview(state, request).await;
            }
        }
    }
    rejected.report(found)
}

/// What storage says against `request`.
async fn preview(state: &AppState, request: Value) -> Option<ApiError> {
    let request = serde_json::from_value::<BatchRequest>(request).ok()?;
    let project = request.project_id.clone();
    let preview = move |p: &fagent_storage::ProjectHandle| p.dry_run_batch(request);
    state.project(project, preview).await.err()
}

/// A batch as storage answered it, with what else its caller needs of the request.
pub(super) struct Batch {
    pub result: Value,
    pub notes_only: bool,
    pub summary: Summary,
}

pub(super) async fn run(state: &AppState, name: &str, mut args: Value) -> Result<Batch> {
    // The public schema checked this boolean; remove it before decoding the legacy
    // BatchRequest so Rust callers can keep constructing that struct unchanged.
    let dry_run = args.as_object_mut().unwrap().remove("dryRun") == Some(json!(true));
    let page_ids = args.as_object_mut().unwrap().remove("pageIds");
    if name == "apply_batch_file" {
        let file: BatchFileRequest = serde_json::from_value(args)?;
        let to_read = file.clone();
        let content = state
            .project(file.project_id.clone(), move |p| {
                p.read_batch_file(&to_read)
            })
            .await?;
        args = json!({"projectId":file.project_id,"idempotencyKey":file.idempotency_key});
        if let Some(expected) = file.expected_revision {
            args["expectedRevision"] = json!(expected);
        }
        if file.strict {
            args["strict"] = json!(true);
        }
        match content {
            BatchFile::Operations(operations) => {
                args["operations"] = operations;
                // Validate original JSON, before deserializing optional operation fields.
                crate::schemas::validate("apply_batch", &args)
                    .map_err(|e| failures::of_arguments("apply_batch", &args, e))?;
            }
            // Compiled below exactly like inline source: lines and columns are the
            // file's, and the idempotency hash covers the compiled operations, never
            // the filename.
            BatchFile::Source(source) => args["source"] = json!(source),
        }
    }
    // OCD source compiles to the same operations (ahead of any JSON operations sent with it),
    // then follows the inline path unchanged; storage errors naming an operation also get its
    // source line and column, and results list generated IDs.
    let mut positions = None;
    if let Some(source) = args.as_object_mut().unwrap().remove("source") {
        let source = source.as_str().unwrap_or_default();
        positions = match crate::ocd::compile_into(&mut args, source, page_ids.as_ref()) {
            Ok(positions) => Some(positions),
            Err(rejected) => return Err(explain(state, args, rejected).await),
        };
    }
    let place = |error| match &positions {
        Some(positions) => positions.locate(error),
        None => error,
    };
    // Ahead of all that looks at the operations: the hash of the request, the keys a strict
    // batch names and what is stored are those of the converted props.
    let taken = take_svg(state, &mut args).await?.checked();
    let icons = taken.map_err(|error| failures::of_storage(error.into(), place))?;
    let locate = |error| failures::of_storage(error, |error| place(icons.blame(error)));
    let report = |result: &mut Value| {
        if let Some(positions) = &positions {
            positions.report(result);
        }
        icons.report(result);
    };
    let notes_only = fagent_storage::is_note_batch(&args["operations"]);
    // Only a strict batch is rejected for later commits; its operations name the conflict keys.
    let requested = (args["strict"] == json!(true)).then(|| args["operations"].clone());
    if let Some(pages) = &page_ids {
        args["pageIds"] = pages.clone();
    }
    if page_ids.is_some() {
        let request: fagent_storage::ScopedBatchRequest = serde_json::from_value(args)?;
        let (project, expected, pages, strict) = (
            request.project_id.clone(),
            request.expected_revision.unwrap_or_default(),
            request.page_ids.clone(),
            request.strict,
        );
        let result = state
            .project(project.clone(), move |p| {
                if dry_run {
                    serde_json::to_value(p.dry_run_scoped_batch(request)?).map_err(Into::into)
                } else {
                    serde_json::to_value(p.apply_scoped_batch(request)?).map_err(Into::into)
                }
            })
            .await
            .map_err(locate);
        let mut result =
            conflict::checked(state, &project, expected, requested.as_ref(), result).await?;
        let revision = if dry_run {
            result["baseRevision"].clone()
        } else {
            result["committedRevision"].clone()
        };
        // `strict` says whether the page guards were enforced: without it a scoped batch
        // is last-writer-wins, and a client replaying the guard must keep the mode.
        result["editGuard"] = json!({"projectId":project,"expectedRevision":revision,
            "pageIds":pages,"strict":strict});
        report(&mut result);
        return Ok(Batch {
            summary: Summary::take(&mut result),
            result,
            notes_only,
        });
    }
    let request: BatchRequest = serde_json::from_value(args)?;
    let (project, expected) = (
        request.project_id.clone(),
        request.expected_revision.unwrap_or_default(),
    );
    let result = state
        .project(project.clone(), move |p| {
            if dry_run {
                serde_json::to_value(p.dry_run_batch(request)?).map_err(Into::into)
            } else {
                serde_json::to_value(p.apply_batch(request)?).map_err(Into::into)
            }
        })
        .await
        .map_err(locate);
    let mut result =
        conflict::checked(state, &project, expected, requested.as_ref(), result).await?;
    report(&mut result);
    Ok(Batch {
        summary: Summary::take(&mut result),
        result,
        notes_only,
    })
}

#[cfg(test)]
#[path = "batches_tests.rs"]
mod tests;
