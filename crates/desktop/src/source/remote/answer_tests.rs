//! What the app makes of answers that are slow, endless, or refused because the session ended.
use super::*;
use futures_util::future::join_all;
use std::future::Future;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

/// How long a server of these tests may stay silent.
const SILENCE: Duration = Duration::from_millis(400);

/// A source whose server answers every request, given up to the end of its head, with `answer`,
/// which closes the connection.
async fn served<F>(answer: impl Fn(String, TcpStream) -> F + Send + Sync + 'static) -> RemoteSource
where
    F: Future<Output = std::io::Result<()>> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let answer = Arc::new(answer);
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let answer = answer.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.windows(4).any(|end| end == b"\r\n\r\n") {
                    head.push(stream.read_u8().await?);
                }
                answer(String::from_utf8_lossy(&head).into_owned(), stream).await
            });
        }
    });
    let client = Client::builder().no_proxy().read_timeout(SILENCE);
    RemoteSource {
        inner: Arc::new(Inner {
            client: client.build().unwrap(),
            origin: parse_origin(&origin).unwrap(),
            password: Some("typed".into()),
            session: Mutex::new(None),
            signing_in: Default::default(),
            stream_open: STREAM_OPEN,
        }),
    }
}

/// A whole answer; `head` is its status, and more header lines when there are any.
fn answer(head: &str, body: &str) -> String {
    let length = body.len();
    format!("HTTP/1.1 {head}\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n{body}")
}

fn refusal(status: &str, code: &str) -> String {
    let error = json!({"error":{"code":code,"message":"No"}});
    answer(status, &error.to_string())
}

/// The start of an answer whose length nobody knows.
const OPEN_END: &[u8] = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n";

#[tokio::test]
async fn a_download_may_take_long_but_not_stand_still() {
    let source = served(|request, mut stream| async move {
        stream.write_all(OPEN_END).await?;
        for _ in 0..12 {
            stream.write_all(&[7; 1000]).await?;
            tokio::time::sleep(SILENCE / 4).await;
        }
        if request.contains("/assets/stuck ") {
            std::future::pending::<()>().await;
        }
        Ok(())
    })
    .await;
    let (whole, stuck) = tokio::join!(source.asset("p", "whole"), source.asset("p", "stuck"));
    assert_eq!(whole.map(|bytes| bytes.len()), Ok(12_000));
    assert_eq!(stuck.unwrap_err().code, "SERVER_UNREACHABLE");
}

#[tokio::test]
async fn an_answer_without_an_end_is_given_up() {
    let source = served(|request, mut stream| async move {
        let refused = b"HTTP/1.1 500 Oh\r\nconnection: close\r\n\r\n";
        let is_refused = request.contains("/snapshot ");
        let start = if is_refused { &refused[..] } else { OPEN_END };
        stream.write_all(start).await?;
        let block = vec![b' '; 1 << 20];
        loop {
            stream.write_all(&block).await?;
        }
    })
    .await;
    let asset = source.asset("p", "a").await.unwrap_err();
    assert_eq!(asset.code, "INVALID_RESPONSE");
    let font = source.font("p", "f").await.unwrap_err();
    assert_eq!(font.code, "INVALID_RESPONSE");
    let list = source.projects().await.unwrap_err();
    assert_eq!(list.code, "INVALID_RESPONSE");
    // What is wrong is still told by the status.
    let refused = source.snapshot("p", None).await.unwrap_err();
    assert_eq!(refused.code, "HTTP_ERROR");
}

#[tokio::test]
async fn an_answer_that_is_too_long_is_refused_before_it_is_read() {
    let source = served(|_, mut stream| async move {
        let length = MAX_ASSET_BYTES + 1;
        let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {length}\r\n\r\n");
        stream.write_all(head.as_bytes()).await?;
        std::future::pending().await
    })
    .await;
    let error = source.asset("p", "a").await.unwrap_err();
    assert_eq!(error.code, "INVALID_RESPONSE");
}

#[tokio::test]
async fn a_project_list_without_an_end_is_cut_off() {
    let source = served(|request, mut stream| async move {
        let after = request.split_once("cursor=").map_or("", |(_, rest)| rest);
        let last: String = after.chars().take_while(char::is_ascii_digit).collect();
        let next = last.parse::<u32>().unwrap_or(10_000) + 1;
        let id = next.to_string();
        let project = json!({"projectId":id,"slug":id,"name":id,"revision":1});
        let page = json!({"projects":[project],"nextCursor":id});
        let answer = answer("200 OK", &page.to_string());
        stream.write_all(answer.as_bytes()).await
    })
    .await;
    let list = tokio::time::timeout(Duration::from_secs(20), source.projects()).await;
    let list = list.expect("it ends").unwrap();
    assert_eq!(list.len(), MAX_PAGES);
    assert_eq!(list[1].project_id, "10002", "each page was another one");
}

#[tokio::test]
async fn requests_that_meet_the_end_of_a_session_sign_in_once() {
    // As the public viewer: a second sign-in on top of this one is turned away.
    let sign_ins = Arc::new(Mutex::new(0));
    let count = sign_ins.clone();
    let source = served(move |request, mut stream| {
        let count = count.clone();
        async move {
            let answer = if request.starts_with("POST ") {
                *count.lock().unwrap() += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
                let first = *count.lock().unwrap() == 1;
                match first {
                    true => answer(&format!("200 OK\r\nset-cookie: {COOKIE}=new; Path=/"), "{}"),
                    false => refusal("429 Too Many Requests", "LOGIN_THROTTLED"),
                }
            } else if request.contains(&format!("{COOKIE}=new")) {
                answer("200 OK", "{}")
            } else {
                refusal("401 Unauthorized", AUTH_REQUIRED)
            };
            stream.write_all(answer.as_bytes()).await
        }
    })
    .await;
    *source.inner.session.lock().unwrap() = Some("old".into());
    let assets = ["a", "b", "c", "d", "e", "f"].map(|asset| source.asset("p", asset));
    let mut changes = source.follow("p", 1);
    let (assets, snapshot, change) =
        tokio::join!(join_all(assets), source.snapshot("p", None), changes.next());
    for asset in assets {
        assert_eq!(asset, Ok(b"{}".to_vec()));
    }
    assert!(snapshot.is_ok(), "{snapshot:?}");
    assert_eq!(change, Some(Change::Connected));
    assert_eq!(*sign_ins.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_sign_in_without_an_answer_does_not_hold_the_others_up() {
    let mut source = served(|request, mut stream| async move {
        if request.starts_with("POST ") {
            std::future::pending::<()>().await;
        }
        let answer = refusal("401 Unauthorized", AUTH_REQUIRED);
        stream.write_all(answer.as_bytes()).await
    })
    .await;
    let inner = Arc::get_mut(&mut source.inner).unwrap();
    inner.stream_open = SILENCE / 8;
    let started = std::time::Instant::now();
    let (first, second) = tokio::join!(source.asset("p", "a"), source.asset("p", "b"));
    for answer in [first, second] {
        assert!(answer.unwrap_err().is_temporary());
    }
    assert!(started.elapsed() < 2 * SILENCE, "one after the other");
}

#[tokio::test]
async fn a_stream_ends_only_when_the_server_itself_refuses_it() {
    let source = served(|request, mut stream| async move {
        let answer = match request.contains("/projects/gone/") {
            true => refusal("404 Not Found", "PROJECT_NOT_FOUND"),
            // The proxy before a server that restarts.
            false => answer("404 Not Found", "<html>no such page</html>"),
        };
        stream.write_all(answer.as_bytes()).await
    })
    .await;
    let first = |project| {
        let mut changes = source.follow(project, 1);
        async move { changes.next().await }
    };
    assert_eq!(first("p").await, Some(Change::Reconnecting));
    let Some(Change::Gone(error)) = first("gone").await else {
        panic!("nobody has it")
    };
    assert_eq!(error.code, "PROJECT_NOT_FOUND");
}

#[test]
fn a_sign_in_that_is_put_off_can_be_tried_again() {
    assert!(SourceError::new("LOGIN_THROTTLED", "Try later").is_temporary());
    assert!(!SourceError::new(AUTH_REQUIRED, "Wrong").is_temporary());
}
