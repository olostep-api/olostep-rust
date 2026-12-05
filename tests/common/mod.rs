//! A local HTTP/1.1 server for tests. It records each request and answers
//! with a reply from the test's handler. Connections stay open between
//! requests, so tests can check reused connections.
#![allow(dead_code)]

use olostep::{Client, Config};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

pub const KEY: &str = "fixture-key";

#[derive(Clone, Debug)]
pub struct Recorded {
    pub method: String,
    pub target: String,
    pub version: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    pub connection: usize,
}

impl Recorded {
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap()
    }

    /// The query pairs, sorted, with repeated keys kept.
    pub fn query(&self) -> Vec<(String, String)> {
        query(&self.target)
    }

    /// The JSON body, or `None` when the request has no body.
    pub fn json(&self) -> Option<Value> {
        (!self.body.is_empty()).then(|| serde_json::from_slice(&self.body).unwrap())
    }
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// A pause before the status line.
    pub delay: Duration,
    /// A pause after the headers, before the body.
    pub body_delay: Duration,
    /// Close the connection without an answer.
    pub hang_up: bool,
    /// Send the body with chunked transfer encoding, without Content-Length.
    pub chunked: bool,
    /// Announce the whole body, send only this many bytes, then close.
    pub cut_body: Option<usize>,
}

impl Reply {
    pub fn json(value: Value) -> Self {
        Self::bytes(200, serde_json::to_vec(&value).unwrap())
    }

    pub fn bytes(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.into(),
            delay: Duration::ZERO,
            body_delay: Duration::ZERO,
            hang_up: false,
            chunked: false,
            cut_body: None,
        }
    }

    pub fn hang_up() -> Self {
        Self {
            hang_up: true,
            ..Self::bytes(200, Vec::new())
        }
    }

    pub fn delayed(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    pub fn chunked(mut self) -> Self {
        self.chunked = true;
        self
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

type Handler = dyn Fn(usize, &Recorded) -> Reply + Send + Sync;

pub struct Mock {
    pub url: String,
    requests: Arc<Mutex<Vec<Recorded>>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Mock {
    pub fn new<F>(handler: F) -> Self
    where
        F: Fn(usize, &Recorded) -> Reply + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let handler: Arc<Handler> = Arc::new(handler);
        let (collected, stopping) = (requests.clone(), stop.clone());
        let connections = Arc::new(AtomicUsize::new(0));
        let worker = thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let connection = connections.fetch_add(1, Ordering::SeqCst);
                        let (handler, collected) = (handler.clone(), collected.clone());
                        thread::spawn(move || serve(stream, connection, &*handler, &collected));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => panic!("mock accept failed: {e}"),
                };
            }
        });
        Self {
            url,
            requests,
            stop,
            worker: Some(worker),
        }
    }

    pub fn config(&self) -> Config {
        Config::default().api_key(KEY).base_url(self.url.clone())
    }

    pub fn client(&self) -> Client {
        Client::with_config(self.config()).unwrap()
    }

    pub fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    pub fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().unwrap().clone()
    }

    pub fn last(&self) -> Recorded {
        self.requests().pop().expect("the mock got no request")
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// A mock that fails the test if any request reaches it.
pub fn refusing() -> Mock {
    Mock::new(|_, request| panic!("unexpected request: {} {}", request.method, request.target))
}

fn serve(
    mut stream: TcpStream,
    connection: usize,
    handler: &Handler,
    collected: &Mutex<Vec<Recorded>>,
) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.set_nodelay(true).unwrap();
    while let Some(mut request) = read_request(&mut stream) {
        request.connection = connection;
        let index = {
            let mut list = collected.lock().unwrap();
            list.push(request.clone());
            list.len() - 1
        };
        let reply = handler(index, &request);
        if reply.hang_up {
            return;
        }
        thread::sleep(reply.delay);
        let mut head = format!("HTTP/1.1 {} Fixture\r\n", reply.status);
        if reply.chunked {
            head.push_str("Transfer-Encoding: chunked\r\n");
        } else {
            head.push_str(&format!("Content-Length: {}\r\n", reply.body.len()));
        }
        for (k, v) in &reply.headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        if stream.write_all(head.as_bytes()).is_err() {
            return;
        }
        let _ = stream.flush();
        thread::sleep(reply.body_delay);
        if request.method == "HEAD" {
            continue;
        }
        if let Some(cut) = reply.cut_body {
            let _ = stream.write_all(&reply.body[..cut]);
            let _ = stream.flush();
            return;
        }
        let written = if reply.chunked {
            write_chunked(&mut stream, &reply.body)
        } else {
            stream.write_all(&reply.body)
        };
        if written.is_err() {
            return;
        }
    }
}

fn write_chunked(stream: &mut TcpStream, body: &[u8]) -> std::io::Result<()> {
    for chunk in body.chunks(4) {
        stream.write_all(format!("{:x}\r\n", chunk.len()).as_bytes())?;
        stream.write_all(chunk)?;
        stream.write_all(b"\r\n")?;
        stream.flush()?;
    }
    stream.write_all(b"0\r\n\r\n")
}

fn read_request(stream: &mut TcpStream) -> Option<Recorded> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(i) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
    };
    let header = String::from_utf8(buffer[..end].to_vec()).unwrap();
    let mut lines = header.lines();
    let mut start = lines.next().unwrap().split_whitespace();
    let method = start.next().unwrap().to_owned();
    let target = start.next().unwrap().to_owned();
    let version = start.next().unwrap_or("").to_owned();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let length = headers
        .get("content-length")
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(0);
    while buffer.len() - end < length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
    }
    Some(Recorded {
        method,
        target,
        version,
        headers,
        body: buffer[end..end + length].to_vec(),
        connection: 0,
    })
}

pub fn query(target: &str) -> Vec<(String, String)> {
    let url = reqwest::Url::parse(&format!("http://localhost{target}")).unwrap();
    let mut values: Vec<_> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    values.sort();
    values
}

/// A minimal scrape response with every field that the specification requires.
pub fn scrape() -> Value {
    json!({
        "id": "scrape_x", "object": "scrape", "created": 1, "url": "https://example.com",
        "retrieve_id": "r", "result": {}
    })
}

/// A minimal batch response with every field that the specification requires.
pub fn batch(status: &str) -> Value {
    json!({
        "id": "batch_x", "object": "batch", "status": status, "created": 1,
        "total_urls": 1, "completed_urls": 0
    })
}

/// A minimal crawl response with every field that the specification requires.
pub fn crawl(status: &str) -> Value {
    json!({
        "id": "crawl_x", "object": "crawl", "status": status, "created": 1,
        "start_url": "https://example.com"
    })
}

/// A minimal map response with every field that the specification requires.
pub fn map() -> Value {
    json!({"id": "map_x", "urls_count": 0, "urls": []})
}

/// A minimal answer response with every field that the specification requires.
pub fn answer() -> Value {
    json!({"id": "answer_x", "object": "answer", "created": 1, "task": "t"})
}

/// A minimal search response with every field that the specification requires.
pub fn search() -> Value {
    json!({"id": "search_x", "created": 1, "query": "q"})
}

/// A gzip-compressed body: {"id":"gzip-body"}.
pub const GZIP_BODY: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 171, 86, 202, 76, 81, 178, 82, 74, 175, 202, 44, 208, 77,
    202, 79, 169, 84, 170, 5, 0, 170, 5, 39, 50, 18, 0, 0, 0,
];
