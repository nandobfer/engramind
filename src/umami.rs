//! Telemetria opcional do processo. Só contagens; nenhuma fila ou tarefa por requisição.

use std::{
    sync::{Mutex, OnceLock},
    time::Duration,
};

use reqwest::{Client, header::USER_AGENT, redirect::Policy};
use serde::Serialize;
use serde_json::json;

use crate::config::UmamiSettings;

static USAGE: OnceLock<Mutex<Usage>> = OnceLock::new();

#[derive(Default, PartialEq, Serialize)]
struct Usage {
    searches: u64,
    contexts: u64,
    hints: u64,
    reads: u64,
    creations: u64,
    consumptions: u64,
    memories_consumed: u64,
}

impl Usage {
    fn record(&mut self, operation: &str) {
        match operation {
            "search_memories" => self.searches += 1,
            "get_context" => self.contexts += 1,
            "get_hints" => self.hints += 1,
            "get_memory" => self.reads += 1,
            "create_memory" => self.creations += 1,
            _ => {}
        }
    }
}

pub(crate) fn operation(name: &'static str) {
    if let Some(mut usage) = USAGE.get().and_then(|usage| usage.try_lock().ok()) {
        usage.record(name);
    }
}

pub(crate) fn consumed(count: u64) {
    if let Some(mut usage) = USAGE.get().and_then(|usage| usage.try_lock().ok()) {
        usage.consumptions += 1;
        usage.memories_consumed += count;
    }
}

pub(crate) fn start(settings: UmamiSettings) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(client) = Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(1))
            .timeout(Duration::from_secs(2))
            .build()
        else {
            return;
        };
        let usage = USAGE.get_or_init(Mutex::default);
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            flush(&client, &settings, usage).await;
        }
    })
}

async fn flush(client: &Client, settings: &UmamiSettings, usage: &Mutex<Usage>) {
    let Ok(data) = usage.lock().map(|mut usage| std::mem::take(&mut *usage)) else {
        return;
    };
    if data == Usage::default() {
        return;
    }
    let _ = client
        .post(&settings.endpoint)
        .header(
            USER_AGENT,
            concat!(
                "Engramind/",
                env!("CARGO_PKG_VERSION"),
                " (aggregate metrics)"
            ),
        )
        .json(&json!({
            "type": "event",
            "payload": {
                "website": settings.website_id,
                "hostname": settings.hostname,
                "url": "/api",
                "ip": "0.0.0.0",
                "name": "api_usage",
                "data": data,
            }
        }))
        .send()
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::post,
    };
    use serde_json::Value;

    #[tokio::test]
    async fn one_anonymous_batch_per_active_window_even_when_the_receiver_fails() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let settings = UmamiSettings {
            endpoint: format!("http://{}/api/send", listener.local_addr().unwrap()),
            website_id: "site".into(),
            hostname: "example.org".into(),
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let app = Router::new().route(
            "/api/send",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    tx.send((headers, body)).unwrap();
                    StatusCode::SERVICE_UNAVAILABLE
                },
            ),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut data = Usage {
            consumptions: 2,
            memories_consumed: 7,
            ..Usage::default()
        };
        for _ in 0..10_000 {
            data.record("search_memories");
        }
        data.record("get_context");
        data.record("arbitrary-operation");
        let usage = Mutex::new(data);
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        flush(&client, &settings, &usage).await;
        flush(&client, &settings, &usage).await;
        let (headers, body) = rx.try_recv().unwrap();
        assert_eq!(
            headers[USER_AGENT],
            format!(
                "Engramind/{} (aggregate metrics)",
                env!("CARGO_PKG_VERSION")
            )
        );
        assert_eq!(
            body,
            json!({
                "type": "event", "payload": {
                    "name": "api_usage", "website": "site", "hostname": "example.org",
                    "url": "/api", "ip": "0.0.0.0",
                    "data": { "searches": 10000, "contexts": 1, "hints": 0, "reads": 0,
                        "creations": 0, "consumptions": 2, "memories_consumed": 7 }
                }
            })
        );
        assert!(rx.try_recv().is_err());
        server.abort();
    }
}
