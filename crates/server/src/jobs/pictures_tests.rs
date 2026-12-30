use super::*;
use crate::{jobs::Entry, state::Config};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::sync::{mpsc, watch, Mutex};

fn jobs(ids: &[&str]) -> Jobs {
    let entries = ids.iter().map(|id| Entry {
        key: (*id).into(),
        scene: (*id).into(),
        value: json!({"jobId":id,"status":"ready","scene":{"nodes":[]}}),
        png: None,
        requested: true,
        files: Vec::new(),
        overflow: Vec::new(),
        warnings: None,
        pictures: Pictures::default(),
    });
    Jobs {
        table: Mutex::new(Table {
            entries: entries.collect(),
            ..Table::default()
        }),
        doorbell: mpsc::channel(1).0,
        config: Arc::new(Config::new(PathBuf::new(), 0)),
        done: watch::channel(0).0,
        stopping: Default::default(),
        runner_exit: watch::channel(true).1,
    }
}

fn answer(bytes: Vec<u8>) -> Result<Answer> {
    Ok(Answer {
        bytes: bytes.into(),
        is_passing: false,
    })
}

#[tokio::test]
async fn an_answer_is_made_once_for_all_who_ask() {
    let jobs = jobs(&["one", "two"]);
    let made = AtomicUsize::new(0);
    let ask = |id: &'static str| {
        jobs.pictures(id, |_| async {
            tokio::task::yield_now().await;
            answer(vec![made.fetch_add(1, Ordering::Relaxed) as u8])
        })
    };
    let (a, b, c) = tokio::join!(ask("one"), ask("one"), ask("two"));
    assert_eq!(a.unwrap(), b.unwrap());
    let later = ask("one").await.unwrap();
    assert_eq!(made.load(Ordering::Relaxed), 2);
    assert_ne!(later, c.unwrap());
    // One that failed is made again.
    let failed = |_| async { Err(ApiError::new("JOB_TIMEOUT", "late")) };
    let other = self::jobs(&["one"]);
    assert!(other.pictures("one", failed).await.is_err());
    // So is one with a placeholder for what could not be read for the moment.
    let passing = |_| async {
        answer(vec![8]).map(|answer| Answer {
            is_passing: true,
            ..answer
        })
    };
    assert_eq!(other.pictures("one", passing).await.unwrap(), vec![8]);
    for bytes in [9, 10] {
        let again = other.pictures("one", |_| async { answer(vec![bytes]) });
        assert_eq!(again.await.unwrap(), vec![9]);
    }
}

#[test]
fn an_asset_that_is_gone_stays_gone() {
    for (code, gone) in [
        ("ASSET_NOT_FOUND", true),
        ("ASSET_MISSING", true),
        ("ASSET_INVALID", true),
        ("STORAGE_BUSY", false),
        ("STORAGE_IO", false),
    ] {
        assert_eq!(is_gone(code), gone, "{code}");
    }
}

#[tokio::test]
async fn a_job_without_a_scene_has_none() {
    let jobs = jobs(&["one"]);
    jobs.table.lock().await.entries[0].value = json!({"jobId":"one","status":"pending"});
    for (id, code) in [("one", "IMAGE_NOT_READY"), ("gone", "JOB_NOT_FOUND")] {
        let answer = jobs.pictures(id, |_| async { answer(Vec::new()) }).await;
        assert_eq!(answer.unwrap_err().0.code, code);
    }
}

#[tokio::test]
async fn the_oldest_answers_go_first() {
    let jobs = jobs(&["a", "b", "c", "d"]);
    for (id, bytes) in [("a", 5), ("b", 6), ("c", 1), ("d", 3)] {
        let make = |_| async move { answer(vec![0; bytes]) };
        jobs.pictures(id, make).await.unwrap();
    }
    let mut table = jobs.table.lock().await;
    let mut kept = |most: usize| {
        table.keep_pictures(most);
        let sizes = table
            .entries
            .iter()
            .map(|e| e.pictures.get().map(Bytes::len));
        sizes.collect::<Vec<_>>()
    };
    assert_eq!(kept(15), [Some(5), Some(6), Some(1), Some(3)]);
    assert_eq!(kept(9), [Some(5), None, Some(1), Some(3)]);
    assert_eq!(kept(2), [None, None, Some(1), None]);
}

#[test]
fn the_largest_answer_can_be_kept() {
    // Base64, and what is around it.
    assert!(FILES / 3 * 4 + (1 << 20) < KEPT);
}
