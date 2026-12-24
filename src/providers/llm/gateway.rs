//! Gateways por assinatura (OpenCode Go e Command Code): um só provedor com várias APIs. A rota
//! é decidida por modelo, porque o principal e os de `fallback_models` podem usar APIs
//! diferentes (decisão 0037).

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{
    Anthropic, Endpoint, Gemini, LlmClient, LlmError, LlmRequest, LlmResponse, OpenAiCompatible,
    OpenAiResponses, get_json,
};

const CATALOG_TTL: Duration = Duration::from_secs(3600);
const CATALOG_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    ChatCompletions,
    Responses,
    Messages,
    GenerateContent,
}

/// Nomes das APIs no catálogo do OpenCode Go, na ordem de preferência.
const GO_ROUTES: [(&str, Route); 4] = [
    ("chat-completions", Route::ChatCompletions),
    ("responses", Route::Responses),
    ("messages", Route::Messages),
    ("generate-content", Route::GenerateContent),
];

type Catalog = HashMap<String, Route>;

static CATALOGS: LazyLock<Mutex<HashMap<String, (Instant, Catalog)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Rota pelo nome, quando o catálogo não respondeu ou não traz o modelo.
fn guess_go_route(model: &str) -> Route {
    if model.starts_with("claude-") {
        Route::Messages
    } else if model.starts_with("gpt-") {
        Route::Responses
    } else if model.starts_with("gemini-") {
        Route::GenerateContent
    } else {
        Route::ChatCompletions
    }
}

fn parse_go_catalog(body: &Value) -> Catalog {
    body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|model| {
            let id = model["id"].as_str()?;
            let (_, route) = GO_ROUTES
                .iter()
                .find(|(name, _)| model["api"][*name].is_object())?;
            Some((id.to_owned(), *route))
        })
        .collect()
}

fn cached_route(base_url: &str, model: &str) -> Option<Option<Route>> {
    let catalogs = CATALOGS.lock().ok()?;
    let (at, catalog) = catalogs.get(base_url)?;
    (at.elapsed() < CATALOG_TTL).then(|| catalog.get(model).copied())
}

/// Só a API vem do catálogo; o endereço é sempre o configurado, para a chave não ir a outro host.
async fn go_route(endpoint: &Endpoint, model: &str) -> Route {
    if let Some(route) = cached_route(&endpoint.base_url, model) {
        return route.unwrap_or_else(|| guess_go_route(model));
    }
    let mut public = endpoint.clone();
    public.api_key = None;
    public.timeout = endpoint.timeout.min(CATALOG_TIMEOUT);
    let url = format!("{}/openai/v1/models", endpoint.base_url);
    let catalog = match get_json(&public, &url, &[]).await {
        Ok(body) => parse_go_catalog(&body),
        Err(_) => Catalog::new(),
    };
    if catalog.is_empty() {
        tracing::warn!(
            event = "llm.catalog_unavailable",
            provider = "opencode_go",
            model,
            "catalogo do OpenCode Go indisponivel; rota decidida pelo nome do modelo"
        );
        return guess_go_route(model);
    }
    let route = catalog.get(model).copied();
    if let Ok(mut catalogs) = CATALOGS.lock() {
        catalogs.insert(endpoint.base_url.clone(), (Instant::now(), catalog));
    }
    route.unwrap_or_else(|| guess_go_route(model))
}

/// OpenCode Go: exige `x-opencode-session` em toda chamada.
#[derive(Clone)]
pub struct OpencodeGo {
    endpoint: Endpoint,
}

impl OpencodeGo {
    pub fn new(endpoint: Endpoint) -> Self {
        Self { endpoint }
    }
}

impl LlmClient for OpencodeGo {
    async fn complete_json(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let route = go_route(&self.endpoint, &request.model).await;
        let endpoint = self
            .endpoint
            .clone()
            .with_header("x-opencode-session", session_id(&request));
        match route {
            Route::ChatCompletions => {
                OpenAiCompatible::new(endpoint.under("/openai/v1"))
                    .complete_json(request)
                    .await
            }
            Route::Responses => {
                OpenAiResponses::new(endpoint.under("/openai/v1"))
                    .complete_json(request)
                    .await
            }
            Route::Messages => {
                Anthropic::new(endpoint.under("/anthropic").with_bearer())
                    .complete_json(request)
                    .await
            }
            Route::GenerateContent => {
                Gemini::new(endpoint.under("/google").with_bearer())
                    .complete_json(request)
                    .await
            }
        }
    }
}

/// Command Code: Messages para os modelos `claude-*`, Chat Completions para os demais.
#[derive(Clone)]
pub struct CommandCode {
    endpoint: Endpoint,
}

impl CommandCode {
    pub fn new(endpoint: Endpoint) -> Self {
        Self { endpoint }
    }
}

impl LlmClient for CommandCode {
    async fn complete_json(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let endpoint = self
            .endpoint
            .clone()
            .with_header("commandcode-session-id", session_id(&request));
        if request.model.starts_with("claude-") {
            Anthropic::new(endpoint.with_bearer())
                .complete_json(request)
                .await
        } else {
            OpenAiCompatible::new(endpoint.under("/v1"))
                .complete_json(request)
                .await
        }
    }
}

/// Sessão estável por tipo de chamada: o prompt do sistema se repete e aproveita o cache.
fn session_id(request: &LlmRequest) -> String {
    format!("engramind-{}", request.schema_name)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_catalog_defines_the_route_and_prefers_chat_completions() {
        let catalog = parse_go_catalog(&json!({ "data": [
            { "id": "a", "api": { "messages": {}, "chat-completions": {} } },
            { "id": "b", "api": { "responses": {} } },
            { "id": "c", "api": { "embeddings": {} } },
            { "id": "d", "api": { "generate-content": {}, "interactions": {} } },
        ] }));
        assert_eq!(catalog.get("a"), Some(&Route::ChatCompletions));
        assert_eq!(catalog.get("b"), Some(&Route::Responses));
        assert_eq!(catalog.get("c"), None);
        assert_eq!(catalog.get("d"), Some(&Route::GenerateContent));
    }

    #[test]
    fn without_the_catalog_the_name_decides() {
        assert_eq!(guess_go_route("claude-haiku-5-5"), Route::Messages);
        assert_eq!(guess_go_route("gpt-6-luna"), Route::Responses);
        assert_eq!(guess_go_route("gemini-4-argon"), Route::GenerateContent);
        assert_eq!(
            guess_go_route("deepseek-v4.1-flash"),
            Route::ChatCompletions
        );
    }
}
