//! The settings page, served to a browser on this computer and nobody else.
//!
//! It listens only on this computer's own address. Every question must carry
//! a key that only the page we opened was given, so other programs' pages and
//! other websites can neither read the settings nor change them.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use crate::engine::{self, Engine};
use crate::now;
use crate::settings::Settings;

const PATIENCE: Duration = Duration::from_secs(5);
const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;

pub struct Page {
    host: String,
    key: String,
    engine: Arc<Engine>,
    /// When an open page last asked something.
    seen: AtomicU64,
}

struct Question {
    method: String,
    path: String,
    host: String,
    key: String,
    body: Vec<u8>,
}

#[derive(Debug, PartialEq)]
struct Answer {
    status: &'static str,
    kind: &'static str,
    body: Vec<u8>,
}

impl Page {
    pub async fn open(engine: Arc<Engine>) -> io::Result<Arc<Self>> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let mut key = [0; 16];
        getrandom::fill(&mut key).map_err(io::Error::other)?;
        let page = Arc::new(Page {
            host: listener.local_addr()?.to_string(),
            key: key.iter().map(|byte| format!("{byte:02x}")).collect(),
            engine,
            seen: AtomicU64::new(0),
        });
        let served = page.clone();
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((browser, _)) => {
                        let page = served.clone();
                        tokio::spawn(async move { page.serve(browser).await });
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        });
        Ok(page)
    }

    /// Browsers do not send the part after `#` anywhere.
    pub fn address(&self) -> String {
        format!("http://{}/#{}", self.host, self.key)
    }

    pub fn seen(&self) -> u64 {
        self.seen.load(Ordering::Relaxed)
    }

    async fn serve(&self, mut browser: TcpStream) {
        let answer = match timeout(PATIENCE, read(&mut browser)).await {
            Ok(Ok(question)) => self.answer(&question),
            Ok(Err(_)) => Answer::plain("400 Bad Request", "That request made no sense."),
            Err(_) => return,
        };
        let head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
             Content-Security-Policy: default-src 'self'; img-src https:; \
             frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\
             X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n",
            answer.status,
            answer.kind,
            answer.body.len()
        );
        let reply = [head.into_bytes(), answer.body].concat();
        let _ = timeout(PATIENCE, async {
            browser.write_all(&reply).await?;
            browser.shutdown().await
        })
        .await;
    }

    fn answer(&self, question: &Question) -> Answer {
        // A website can point a name of its own at this computer. The browser
        // then still says which name it used.
        if question.host != self.host {
            return Answer::plain("403 Forbidden", "This page has another address.");
        }
        let get = question.method == "GET";
        let file = |kind, text: &str| Answer {
            status: "200 OK",
            kind,
            body: text.as_bytes().to_vec(),
        };
        // These hold nothing personal.
        match question.path.as_str() {
            "/" if get => {
                return file("text/html; charset=utf-8", include_str!("../ui/index.html"));
            }
            "/app.js" if get => {
                return file(
                    "text/javascript; charset=utf-8",
                    include_str!("../ui/app.js"),
                );
            }
            "/style.css" if get => {
                return file("text/css; charset=utf-8", include_str!("../ui/style.css"));
            }
            _ => {}
        }
        if question.key != self.key {
            return Answer::plain("403 Forbidden", "Open the settings again from your agent.");
        }
        self.seen.store(now(), Ordering::Relaxed);
        match (question.method.as_str(), question.path.as_str()) {
            ("GET", "/facts") => Answer::json(&engine::facts()),
            ("GET", "/view") => Answer::json(&self.engine.view()),
            ("POST", "/save") => {
                change(question, |settings: Settings| self.engine.change(settings))
            }
            ("POST", "/share") => change(question, |on: bool| self.engine.share(on)),
            ("POST", "/pause") => change(question, |minutes: u64| self.engine.pause(minutes)),
            _ => Answer::plain("404 Not Found", "There is nothing here."),
        }
    }
}

fn change<'a, T: Deserialize<'a>>(
    question: &'a Question,
    apply: impl FnOnce(T) -> Result<(), String>,
) -> Answer {
    match serde_json::from_slice(&question.body) {
        Ok(input) => match apply(input) {
            Ok(()) => Answer::json(&()),
            Err(why) => Answer::plain("500 Internal Server Error", &why),
        },
        Err(why) => Answer::plain("400 Bad Request", &format!("That could not be read: {why}")),
    }
}

impl Answer {
    fn plain(status: &'static str, text: &str) -> Self {
        Answer {
            status,
            kind: "text/plain; charset=utf-8",
            body: text.as_bytes().to_vec(),
        }
    }

    fn json(value: &impl Serialize) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => Answer {
                status: "200 OK",
                kind: "application/json",
                body,
            },
            Err(why) => Answer::plain("500 Internal Server Error", &why.to_string()),
        }
    }
}

async fn read(browser: &mut (impl AsyncReadExt + Unpin)) -> io::Result<Question> {
    let bad = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why);
    let mut bytes = Vec::new();
    loop {
        if browser.read_buf(&mut bytes).await? == 0 {
            return Err(bad("it stopped early"));
        }
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut head = httparse::Request::new(&mut headers);
        let parsed = head.parse(&bytes).map_err(|_| bad("not a request"))?;
        let httparse::Status::Complete(end) = parsed else {
            if bytes.len() > MAX_HEAD {
                return Err(bad("too long"));
            }
            continue;
        };
        let header = |name: &str| {
            let mut found = head
                .headers
                .iter()
                .filter(|h| h.name.eq_ignore_ascii_case(name));
            found.next().and_then(|h| std::str::from_utf8(h.value).ok())
        };
        let length = header("content-length").map_or(Ok(0), str::parse);
        let length: usize = length.map_err(|_| bad("no length"))?;
        if length > MAX_BODY {
            return Err(bad("too long"));
        }
        let text = |value: Option<&str>| value.unwrap_or_default().to_owned();
        let mut question = Question {
            method: text(head.method),
            path: text(head.path),
            host: text(header("host")),
            key: text(header("authorization")),
            body: bytes[end..].to_vec(),
        };
        while question.body.len() < length {
            if browser.read_buf(&mut question.body).await? == 0 {
                return Err(bad("it stopped early"));
            }
        }
        question.body.truncate(length);
        return Ok(question);
    }
}

#[cfg(test)]
mod tests {
    use presence_discord::Status;
    use tokio::sync::watch;

    use super::*;

    fn page(test: &str) -> Page {
        let name = format!("agent-presence-page-{}-{test}", std::process::id());
        let (wanted, _) = watch::channel(None);
        let (_, status) = watch::channel(Status::Off);
        let folder = std::env::temp_dir().join(name);
        let engine = Engine::new(Settings::default(), folder, wanted, status);
        Page {
            host: "127.0.0.1:5000".into(),
            key: "right".into(),
            engine: Arc::new(engine),
            seen: AtomicU64::new(0),
        }
    }

    fn ask(page: &Page, host: &str, key: &str, line: &str, body: &str) -> Answer {
        let (method, path) = line.split_once(' ').unwrap();
        page.answer(&Question {
            method: method.into(),
            path: path.into(),
            host: host.into(),
            key: key.into(),
            body: body.into(),
        })
    }

    #[test]
    fn only_the_page_we_opened_gets_answers() {
        let page = page("key");
        let here = "127.0.0.1:5000";
        for key in ["", "wrong", "right "] {
            for line in [
                "GET /view",
                "GET /facts",
                "POST /share",
                "POST /save",
                "GET /x",
            ] {
                let answer = ask(&page, here, key, line, "true");
                assert_eq!(answer.status, "403 Forbidden", "{line} with {key:?}");
            }
        }
        let elsewhere = ask(&page, "evil.example:5000", "right", "GET /view", "");
        assert_eq!(elsewhere.status, "403 Forbidden");
        assert!(!page.engine.settings().share);
        assert_eq!(page.seen(), 0, "strangers do not keep the helper awake");

        assert_eq!(ask(&page, here, "right", "GET /view", "").status, "200 OK");
        assert!(page.seen() > 0);
        assert_eq!(ask(&page, here, "", "GET /", "").status, "200 OK");
        assert_eq!(
            ask(&page, here, "right", "GET /share", "").status,
            "404 Not Found"
        );
    }

    #[test]
    fn changes_arrive_and_nonsense_is_refused() {
        let page = page("changes");
        let post = |path: &str, body: &str| {
            ask(
                &page,
                "127.0.0.1:5000",
                "right",
                &format!("POST /{path}"),
                body,
            )
            .status
        };
        assert_eq!(post("share", "true"), "200 OK");
        assert!(page.engine.settings().share);
        assert_eq!(
            post("save", r#"{ "card": { "mode": "rotate" } }"#),
            "200 OK"
        );
        assert_eq!(post("save", "nonsense"), "400 Bad Request");
        let settings = page.engine.settings();
        assert_eq!(settings.card.mode, presence_core::Mode::Rotate);
        assert!(settings.share);
        let name = format!("agent-presence-page-{}-changes", std::process::id());
        std::fs::remove_dir_all(std::env::temp_dir().join(name)).unwrap();
    }

    #[tokio::test]
    async fn requests_are_read_in_pieces() {
        let (mut browser, mut helper) = tokio::io::duplex(16);
        let sender = tokio::spawn(async move {
            let head =
                "POST /save HTTP/1.1\r\nHost: h\r\nauthorization: k\r\nContent-Length: 40\r\n\r\n";
            browser.write_all(head.as_bytes()).await.unwrap();
            browser.write_all(&[b'x'; 40]).await.unwrap();
            browser
        });
        let question = read(&mut helper).await.unwrap();
        assert_eq!((question.host.as_str(), question.key.as_str()), ("h", "k"));
        assert_eq!(question.body, [b'x'; 40]);
        drop(sender.await.unwrap());

        for head in [
            "nonsense\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n",
            "GET / HTTP/1.1\r\nHost",
        ] {
            assert!(read(&mut head.as_bytes()).await.is_err(), "{head}");
        }
    }
}
