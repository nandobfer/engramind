//! OpenAI Responses: `POST {base_url}/responses` com `text.format: json_schema`. Usado pelo
//! `opencode_go` nos modelos que o gateway só atende por esta API.

use serde_json::{Value, json};

use super::{
    Endpoint, LlmClient, LlmError, LlmRequest, LlmResponse, parse_object, post_json, token_count,
};

#[derive(Clone)]
pub struct OpenAiResponses {
    endpoint: Endpoint,
}

impl OpenAiResponses {
    pub fn new(endpoint: Endpoint) -> Self {
        Self { endpoint }
    }
}

/// Texto dos blocos `output_text` das mensagens; os itens de raciocínio ficam de fora.
fn output_text(response: &Value) -> Option<String> {
    let text = response["output"]
        .as_array()?
        .iter()
        .filter(|item| item["type"] == "message")
        .filter_map(|item| item["content"].as_array())
        .flatten()
        .filter(|part| part["type"] == "output_text")
        .filter_map(|part| part["text"].as_str())
        .collect::<String>();
    (!text.is_empty()).then_some(text)
}

impl LlmClient for OpenAiResponses {
    async fn complete_json(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let url = format!("{}/responses", self.endpoint.base_url);
        let mut body = json!({
            "model": request.model,
            "instructions": request.system,
            "input": request.user,
            "max_output_tokens": request.max_output_tokens,
            "store": false,
            "text": { "format": {
                "type": "json_schema",
                "name": request.schema_name,
                "strict": true,
                "schema": request.schema,
            } },
        });
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(effort) = &request.reasoning_effort {
            body["reasoning"] = json!({ "effort": effort });
        }
        let authorization = self
            .endpoint
            .api_key
            .as_ref()
            .map(|key| format!("Bearer {}", key.as_str()))
            .unwrap_or_default();
        let headers = [("authorization", authorization.as_str())];
        let response = post_json(&self.endpoint, &url, &headers, &body).await?;
        let text = output_text(&response).ok_or(LlmError::InvalidResponse)?;
        Ok(LlmResponse {
            content: parse_object(&text)?,
            input_tokens: token_count(&response["usage"]["input_tokens"]),
            output_tokens: token_count(&response["usage"]["output_tokens"]),
            cost_usd: response["usage"]["cost"]
                .as_f64()
                .filter(|cost| *cost >= 0.0),
        })
    }
}
